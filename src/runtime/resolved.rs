use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::registry::{NativeStateStore, SchemaElementRegistry};

use super::{
    breakpoints::BreakpointSet,
    identity::{OccurrenceHandle, SchemaIdentityIndex},
    ids::NodeId,
    layers::{LayerId, LayerStack},
};

/// How a resolved schema element reached its active placement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResolvedPlacementKind {
    /// The element is written directly at the active structural site.
    Direct,
    /// The element was materialized through a canonical `TetelestuiRef` (or
    /// through a layer/root scalar that names the same logical element).
    Ref { target: NodeId },
}

/// One materialized schema element in resolved preorder.
///
/// `source_path` points to the logical declaration. `placement_path` points to
/// the active structural location. They intentionally differ for Ref targets.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedSchemaNode {
    pub occurrence: OccurrenceHandle,
    pub id: Option<NodeId>,
    pub type_name: Option<String>,
    pub source_path: String,
    pub placement_path: String,
    pub parent: Option<OccurrenceHandle>,
    pub layer: Option<LayerId>,
    pub placement: ResolvedPlacementKind,
    #[serde(default = "default_true")]
    pub structurally_active: bool,
    #[serde(default = "default_true")]
    pub effective_visible: bool,
    #[serde(default = "default_true")]
    pub effective_enabled: bool,
    pub value: Value,
    pub children: Vec<OccurrenceHandle>,
}

/// One structurally selected document/layer root.
///
/// Phase 3C resolves structural activity (breakpoint branch + Ref placement).
/// Dynamic visibility is retained as metadata; Phase 4/10 fold it into final
/// effective visibility without changing logical parentage.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedSchemaRoot {
    pub layer: Option<LayerId>,
    pub occurrence: Option<OccurrenceHandle>,
    pub placement_path: String,
    pub layer_visible: bool,
}

/// Shared structural view of the currently selected schema.
///
/// This is deliberately independent from renderer/focus/mouse consumers until
/// Phase 3D migrates those systems. Phase 3C makes the resolved representation
/// authoritative and testable first.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ResolvedSchemaTree {
    active_breakpoint: Option<String>,
    nodes: Vec<ResolvedSchemaNode>,
    roots: Vec<ResolvedSchemaRoot>,
    by_occurrence: BTreeMap<OccurrenceHandle, usize>,
    by_id: BTreeMap<NodeId, OccurrenceHandle>,
}

impl ResolvedSchemaTree {
    pub fn resolve(
        schema: &Value,
        identity: &SchemaIdentityIndex,
        layers: &LayerStack,
        breakpoints: &BreakpointSet,
    ) -> Result<Self> {
        Resolver::new(schema, identity, layers, breakpoints).resolve()
    }

    pub fn active_breakpoint(&self) -> Option<&str> {
        self.active_breakpoint.as_deref()
    }

    pub fn nodes(&self) -> &[ResolvedSchemaNode] {
        &self.nodes
    }

    pub fn roots(&self) -> &[ResolvedSchemaRoot] {
        &self.roots
    }

    pub fn node(&self, occurrence: OccurrenceHandle) -> Option<&ResolvedSchemaNode> {
        self.by_occurrence
            .get(&occurrence)
            .and_then(|index| self.nodes.get(*index))
    }

    pub fn occurrence_for_id(&self, id: impl AsRef<str>) -> Option<OccurrenceHandle> {
        let occurrence = self.by_id.get(&NodeId::from(id.as_ref())).copied()?;
        self.node(occurrence)
            .is_some_and(|node| node.structurally_active)
            .then_some(occurrence)
    }

    pub fn by_id(&self, id: impl AsRef<str>) -> Option<&ResolvedSchemaNode> {
        let occurrence = self.occurrence_for_id(id)?;
        self.node(occurrence)
    }

    pub fn parent_of_id(&self, id: impl AsRef<str>) -> Option<&ResolvedSchemaNode> {
        let node = self.by_id(id)?;
        node.parent.and_then(|parent| self.node(parent))
    }

    pub fn contains_id(&self, id: impl AsRef<str>) -> bool {
        self.by_id(id).is_some()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Return the active parent chain for a logical ID, nearest parent first.
    ///
    /// Parentage comes from active placement, so a Ref target bubbles through
    /// the container that placed it rather than through its definition table.
    pub fn ancestor_ids(&self, id: impl AsRef<str>) -> Vec<NodeId> {
        let mut ancestors = Vec::new();
        let mut current = self.by_id(id).and_then(|node| node.parent);

        while let Some(occurrence) = current {
            let Some(node) = self.node(occurrence) else {
                break;
            };
            if let Some(id) = node.id.as_ref() {
                ancestors.push(id.clone());
            }
            current = node.parent;
        }

        ancestors
    }

    /// Read the effective-schema value that corresponds to one resolved node.
    /// `schema` may already contain expression/theme/binding projection; the
    /// structural source path remains stable across those value-only passes.
    pub fn source_value<'a>(
        &self,
        schema: &'a Value,
        occurrence: OccurrenceHandle,
    ) -> Option<&'a Value> {
        let node = self.node(occurrence)?;
        value_at_path(schema, &node.source_path)
    }

    pub fn source_value_by_id<'a>(
        &self,
        schema: &'a Value,
        id: impl AsRef<str>,
    ) -> Option<&'a Value> {
        let occurrence = self.occurrence_for_id(id)?;
        self.source_value(schema, occurrence)
    }

    /// Materialize one active subtree with structural Ref/breakpoint choices
    /// already resolved. This is the compatibility bridge used by Phase 3D
    /// consumers until the universal renderer itself becomes registry-driven
    /// for structural containers in Phase 5+.
    pub fn materialize_subtree(
        &self,
        schema: &Value,
        occurrence: OccurrenceHandle,
    ) -> Result<Value> {
        let node = self
            .node(occurrence)
            .ok_or_else(|| anyhow!("unknown resolved occurrence `{occurrence}`"))?;
        let mut value = self
            .source_value(schema, occurrence)
            .cloned()
            .ok_or_else(|| {
                anyhow!(
                    "resolved occurrence `{occurrence}` points to missing source path `{}`",
                    node.source_path
                )
            })?;

        if let Some(obj) = value.as_object_mut() {
            if obj.contains_key("children") || !node.children.is_empty() {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.materialize_subtree(schema, *child))
                    .collect::<Result<Vec<_>>>()?;
                obj.insert("children".to_string(), Value::Array(children));
            }
        }

        Ok(value)
    }

    /// Apply registry-owned active-child selection (Tabbed first in Phase 11).
    /// Nodes remain addressable by occurrence for diagnostics, but inactive
    /// container branches are absent from the runtime-active ID view and are
    /// forced ineligible for render/focus/events/bindings.
    pub fn sync_registered_active_children(
        &mut self,
        schema: &Value,
        elements: &SchemaElementRegistry,
        states: &mut NativeStateStore,
    ) -> Result<bool> {
        let before = self
            .nodes
            .iter()
            .map(|n| n.structurally_active)
            .collect::<Vec<_>>();
        for node in &mut self.nodes {
            node.structurally_active = true;
        }

        for parent_index in 0..self.nodes.len() {
            if !self.nodes[parent_index].structurally_active {
                continue;
            }
            let (ty, id, children, occurrence) = {
                let n = &self.nodes[parent_index];
                (
                    n.type_name.clone(),
                    n.id.clone(),
                    n.children.clone(),
                    n.occurrence,
                )
            };
            let (Some(ty), Some(id)) = (ty, id) else {
                continue;
            };
            if children.is_empty() {
                continue;
            }
            let Some(source) = self.source_value(schema, occurrence).cloned() else {
                continue;
            };
            let Some(registration) = elements.resolve(&ty) else {
                continue;
            };
            if !registration.capabilities().active_children {
                continue;
            }
            elements.ensure_native_state(&ty, id.as_str(), &source, states)?;
            let Some(active) =
                elements.active_child_indices(&ty, id.as_str(), children.len(), states)?
            else {
                continue;
            };
            let active = active.into_iter().collect::<BTreeSet<_>>();
            for (child_index, child) in children.into_iter().enumerate() {
                if !active.contains(&child_index) {
                    self.mark_subtree_inactive(child);
                }
            }
        }
        Ok(before
            != self
                .nodes
                .iter()
                .map(|n| n.structurally_active)
                .collect::<Vec<_>>())
    }

    fn mark_subtree_inactive(&mut self, occurrence: OccurrenceHandle) {
        let Some(index) = self.by_occurrence.get(&occurrence).copied() else {
            return;
        };
        if !self.nodes[index].structurally_active {
            return;
        }
        self.nodes[index].structurally_active = false;
        let children = self.nodes[index].children.clone();
        for child in children {
            self.mark_subtree_inactive(child);
        }
    }

    /// Recompute Phase-4 common visibility/enabled semantics on the already
    /// selected structural tree. `schema` must have expressions resolved
    /// against the current runtime state.
    pub fn sync_common_fields(&mut self, schema: &Value, state: &super::state::RuntimeState) {
        for index in 0..self.nodes.len() {
            let parent = self.nodes[index].parent;
            let parent_visible = parent
                .and_then(|occurrence| self.by_occurrence.get(&occurrence).copied())
                .map(|parent_index| self.nodes[parent_index].effective_visible)
                .unwrap_or(true);
            let parent_enabled = parent
                .and_then(|occurrence| self.by_occurrence.get(&occurrence).copied())
                .map(|parent_index| self.nodes[parent_index].effective_enabled)
                .unwrap_or(true);
            let layer_visible = self.nodes[index]
                .layer
                .as_ref()
                .and_then(|layer| {
                    self.roots
                        .iter()
                        .find(|root| root.layer.as_ref() == Some(layer))
                })
                .map(|root| root.layer_visible)
                .unwrap_or(true);

            let source = value_at_path(schema, &self.nodes[index].source_path);
            let obj = source.and_then(Value::as_object);
            let id = self.nodes[index].id.as_ref();
            let own_visible = match obj.and_then(|obj| obj.get("visible")) {
                Some(value) => common_truthy(value),
                None => id
                    .and_then(|id| state.get(&format!("$/widgets/{}/visible", id.as_str())))
                    .map(common_truthy)
                    .unwrap_or(true),
            };
            let own_enabled = match obj.and_then(|obj| obj.get("enabled")) {
                Some(value) => common_truthy(value),
                None => id
                    .and_then(|id| state.get(&format!("$/widgets/{}/enabled", id.as_str())))
                    .map(common_truthy)
                    .unwrap_or(true),
            };
            let groups = obj.map(control_groups).unwrap_or_default();
            let groups_visible = groups.iter().all(|group| {
                state
                    .get(&format!("$/runtime/groups/{group}/visible"))
                    .map(common_truthy)
                    .unwrap_or(true)
            });
            let groups_enabled = groups.iter().all(|group| {
                state
                    .get(&format!("$/runtime/groups/{group}/enabled"))
                    .map(common_truthy)
                    .unwrap_or(true)
            });

            self.nodes[index].effective_visible = self.nodes[index].structurally_active
                && layer_visible
                && parent_visible
                && own_visible
                && groups_visible;
            self.nodes[index].effective_enabled = self.nodes[index].structurally_active
                && parent_enabled
                && own_enabled
                && groups_enabled;
        }
    }

    pub fn effective_visible(&self, id: impl AsRef<str>) -> bool {
        self.by_id(id)
            .map(|node| node.effective_visible)
            .unwrap_or(false)
    }

    pub fn effective_enabled(&self, id: impl AsRef<str>) -> bool {
        self.by_id(id)
            .map(|node| node.effective_enabled)
            .unwrap_or(false)
    }

    pub fn control_group_names(&self, schema: &Value) -> Vec<String> {
        let mut names = BTreeSet::new();
        for node in &self.nodes {
            if !node.structurally_active {
                continue;
            }
            let Some(obj) = self
                .source_value(schema, node.occurrence)
                .and_then(Value::as_object)
            else {
                continue;
            };
            names.extend(control_groups(obj));
        }
        names.into_iter().collect()
    }

    pub fn group_members(
        &self,
        schema: &Value,
        group: &str,
    ) -> Vec<(OccurrenceHandle, Option<NodeId>)> {
        self.nodes
            .iter()
            .filter_map(|node| {
                if !node.structurally_active {
                    return None;
                }
                let obj = self.source_value(schema, node.occurrence)?.as_object()?;
                control_groups(obj)
                    .iter()
                    .any(|candidate| candidate == group)
                    .then(|| (node.occurrence, node.id.clone()))
            })
            .collect()
    }

    pub fn group_member_ids(&self, schema: &Value, group: &str) -> Vec<NodeId> {
        self.group_members(schema, group)
            .into_iter()
            .filter_map(|(_, id)| id)
            .collect()
    }

    /// Materialize only effectively visible content. Hidden children disappear
    /// from the structural child list, so they consume no ordinary layout slot.
    pub fn materialize_visible_subtree(
        &self,
        schema: &Value,
        occurrence: OccurrenceHandle,
    ) -> Result<Option<Value>> {
        let node = self
            .node(occurrence)
            .ok_or_else(|| anyhow!("unknown resolved occurrence `{occurrence}`"))?;
        if !node.effective_visible {
            return Ok(None);
        }

        let mut value = self
            .source_value(schema, occurrence)
            .cloned()
            .ok_or_else(|| {
                anyhow!(
                    "resolved occurrence `{occurrence}` points to missing source path `{}`",
                    node.source_path
                )
            })?;
        if let Some(obj) = value.as_object_mut() {
            if obj.contains_key("children") || !node.children.is_empty() {
                let visibility = node
                    .children
                    .iter()
                    .map(|child| {
                        self.node(*child)
                            .map(|child| child.effective_visible)
                            .unwrap_or(false)
                    })
                    .collect::<Vec<_>>();
                filter_ratatui_layout_constraints(obj, &visibility);

                let mut children = Vec::new();
                for child in &node.children {
                    if let Some(child) = self.materialize_visible_subtree(schema, *child)? {
                        children.push(child);
                    }
                }
                obj.insert("children".to_string(), Value::Array(children));
            }
        }
        Ok(Some(value))
    }

    pub fn sync_layer_visibility(&mut self, layers: &LayerStack) {
        for root in &mut self.roots {
            let Some(layer) = root.layer.as_ref() else {
                root.layer_visible = true;
                continue;
            };
            if let Some(current) = layers.get(layer.as_str()) {
                root.layer_visible = current.visible;
            }
        }
    }
}

fn filter_ratatui_layout_constraints(obj: &mut Map<String, Value>, child_visibility: &[bool]) {
    let filters_constraints = obj
        .get("type")
        .and_then(Value::as_str)
        .map(normalize_type_name)
        .is_some_and(|ty| {
            matches!(
                ty.as_str(),
                "rlayout" | "ratatuilayout" | "rwsplitter" | "ratwidgetsplitter"
            )
        });
    if !filters_constraints {
        return;
    }
    let Some(constraints) = obj
        .get_mut("props")
        .and_then(Value::as_object_mut)
        .and_then(|props| props.get_mut("constraints"))
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    if constraints.len() != child_visibility.len() {
        return;
    }
    let filtered = constraints
        .iter()
        .cloned()
        .zip(child_visibility.iter().copied())
        .filter_map(|(constraint, visible)| visible.then_some(constraint))
        .collect();
    *constraints = filtered;
}

fn normalize_type_name(value: &str) -> String {
    value
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn default_true() -> bool {
    true
}

fn control_groups(obj: &Map<String, Value>) -> Vec<String> {
    match obj.get("groups") {
        Some(Value::String(group)) if !group.is_empty() => vec![group.clone()],
        Some(Value::Array(groups)) => groups
            .iter()
            .filter_map(Value::as_str)
            .filter(|group| !group.is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

fn common_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_f64().map(|n| n != 0.0).unwrap_or(false),
        Value::String(value) => !value.is_empty(),
        Value::Array(value) => !value.is_empty(),
        Value::Object(value) => !value.is_empty(),
    }
}

struct Resolver<'a> {
    schema: &'a Value,
    identity: &'a SchemaIdentityIndex,
    layers: &'a LayerStack,
    active_breakpoint: Option<&'a str>,
    nodes: Vec<ResolvedSchemaNode>,
    roots: Vec<ResolvedSchemaRoot>,
    by_occurrence: BTreeMap<OccurrenceHandle, usize>,
    by_id: BTreeMap<NodeId, OccurrenceHandle>,
    resolving_refs: BTreeSet<NodeId>,
}

impl<'a> Resolver<'a> {
    fn new(
        schema: &'a Value,
        identity: &'a SchemaIdentityIndex,
        layers: &'a LayerStack,
        breakpoints: &'a BreakpointSet,
    ) -> Self {
        Self {
            schema,
            identity,
            layers,
            active_breakpoint: breakpoints.active(),
            nodes: Vec::new(),
            roots: Vec::new(),
            by_occurrence: BTreeMap::new(),
            by_id: BTreeMap::new(),
            resolving_refs: BTreeSet::new(),
        }
    }

    fn resolve(mut self) -> Result<ResolvedSchemaTree> {
        if self.has_layer_declarations() {
            self.resolve_layers()?;
        } else {
            self.resolve_document_roots()?;
        }

        Ok(ResolvedSchemaTree {
            active_breakpoint: self.active_breakpoint.map(str::to_string),
            nodes: self.nodes,
            roots: self.roots,
            by_occurrence: self.by_occurrence,
            by_id: self.by_id,
        })
    }

    fn has_layer_declarations(&self) -> bool {
        self.schema
            .as_object()
            .and_then(|obj| obj.get("layers"))
            .and_then(Value::as_array)
            .is_some_and(|layers| !layers.is_empty())
    }

    fn resolve_layers(&mut self) -> Result<()> {
        let layers = self
            .schema
            .as_object()
            .and_then(|obj| obj.get("layers"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        for (index, layer) in layers.iter().enumerate() {
            let layer_path = pointer_index("/layers", index);
            let Some(obj) = layer.as_object() else {
                bail!("layer `{layer_path}` must be an object");
            };

            let layer_id = obj
                .get("id")
                .and_then(Value::as_str)
                .map(LayerId::from)
                .unwrap_or_else(|| LayerId::from(format!("layer_{index}")));
            let layer_visible = self
                .layers
                .get(layer_id.as_str())
                .map(|layer| layer.visible)
                .unwrap_or(true);

            let (root_value, root_path) = self.layer_root_value(obj, &layer_id, &layer_path)?;
            let mut selected_path = root_path.clone();
            let occurrence = match root_value {
                None => None,
                Some((value, path, scalar_id)) => {
                    selected_path = path.clone();
                    if let Some(target) = scalar_id {
                        Some(self.resolve_ref_target(
                            &target,
                            None,
                            Some(layer_id.clone()),
                            &path,
                        )?)
                    } else {
                        let roots = self.resolve_structural_value(
                            &value,
                            None,
                            Some(layer_id.clone()),
                            &path,
                            &path,
                        )?;
                        if roots.len() > 1 {
                            bail!(
                                "layer root `{}` materialized {} root elements; exactly one is required",
                                root_path,
                                roots.len()
                            );
                        }
                        roots.into_iter().next()
                    }
                }
            };

            self.roots.push(ResolvedSchemaRoot {
                layer: Some(layer_id),
                occurrence,
                placement_path: selected_path,
                layer_visible,
            });
        }

        Ok(())
    }

    /// Resolve the final frozen `layer.root` grammar.
    fn layer_root_value(
        &self,
        obj: &Map<String, Value>,
        layer_id: &LayerId,
        layer_path: &str,
    ) -> Result<(Option<(Value, String, Option<String>)>, String)> {
        let root_path = pointer(layer_path, "root");

        if let Some(root) = obj.get("root") {
            return self
                .resolve_root_form(root, &root_path, layer_id.as_str())
                .map(|value| (value, root_path));
        }

        // Frozen layer semantics: omitted root means same-ID schema node.
        Ok((
            Some((
                Value::String(layer_id.as_str().to_string()),
                root_path.clone(),
                Some(layer_id.as_str().to_string()),
            )),
            root_path,
        ))
    }

    /// Returns an owned selected root value, its actual branch path, and an
    /// optional scalar logical-ID target.
    fn resolve_root_form(
        &self,
        value: &Value,
        path: &str,
        same_id: &str,
    ) -> Result<Option<(Value, String, Option<String>)>> {
        match value {
            Value::Null => Ok(None),
            Value::Bool(false) => Ok(None),
            Value::Bool(true) => Ok(Some((
                Value::String(same_id.to_string()),
                path.to_string(),
                Some(same_id.to_string()),
            ))),
            Value::Number(number) => {
                if number.as_f64() == Some(0.0) {
                    Ok(None)
                } else {
                    Ok(Some((
                        Value::String(same_id.to_string()),
                        path.to_string(),
                        Some(same_id.to_string()),
                    )))
                }
            }
            Value::String(value) if value.eq_ignore_ascii_case("false") => Ok(None),
            Value::String(value) if value.eq_ignore_ascii_case("true") => Ok(Some((
                Value::String(same_id.to_string()),
                path.to_string(),
                Some(same_id.to_string()),
            ))),
            Value::String(id) => Ok(Some((
                Value::String(id.clone()),
                path.to_string(),
                Some(id.clone()),
            ))),
            Value::Object(_) if is_schema_element(value) => {
                Ok(Some((value.clone(), path.to_string(), None)))
            }
            Value::Object(obj) => {
                let (selected, branch) = self.select_breakpoint_branch(obj, path)?;
                self.resolve_root_form(selected, &pointer(path, branch), same_id)
            }
            Value::Array(_) => bail!("layer root `{path}` must not be an array"),
        }
    }

    fn resolve_document_roots(&mut self) -> Result<()> {
        if is_schema_element(self.schema) {
            let roots = self.resolve_structural_value(self.schema, None, None, "/", "/")?;
            for occurrence in roots {
                self.roots.push(ResolvedSchemaRoot {
                    layer: None,
                    occurrence: Some(occurrence),
                    placement_path: "/".to_string(),
                    layer_visible: true,
                });
            }
            return Ok(());
        }

        let Some(obj) = self.schema.as_object() else {
            return Ok(());
        };

        if let Some(root) = obj.get("root") {
            let roots = self.resolve_structural_value(root, None, None, "/root", "/root")?;
            for occurrence in roots {
                self.roots.push(ResolvedSchemaRoot {
                    layer: None,
                    occurrence: Some(occurrence),
                    placement_path: "/root".to_string(),
                    layer_visible: true,
                });
            }
            return Ok(());
        }

        if let Some(children) = obj.get("children") {
            let roots =
                self.resolve_structural_value(children, None, None, "/children", "/children")?;
            for occurrence in roots {
                let placement_path = self
                    .node_by_occurrence(occurrence)
                    .map(|node| node.placement_path.clone())
                    .unwrap_or_else(|| "/children".to_string());
                self.roots.push(ResolvedSchemaRoot {
                    layer: None,
                    occurrence: Some(occurrence),
                    placement_path,
                    layer_visible: true,
                });
            }
        }

        Ok(())
    }

    fn resolve_structural_value(
        &mut self,
        value: &Value,
        parent: Option<OccurrenceHandle>,
        layer: Option<LayerId>,
        source_path: &str,
        placement_path: &str,
    ) -> Result<Vec<OccurrenceHandle>> {
        match value {
            Value::Array(items) => {
                let mut resolved = Vec::new();
                for (index, item) in items.iter().enumerate() {
                    resolved.extend(self.resolve_structural_value(
                        item,
                        parent,
                        layer.clone(),
                        &pointer_index(source_path, index),
                        &pointer_index(placement_path, index),
                    )?);
                }
                Ok(resolved)
            }
            Value::Object(obj) if is_ref(obj) => {
                let target = obj
                    .get("ref")
                    .and_then(Value::as_str)
                    .ok_or_else(|| anyhow!("Ref `{placement_path}` requires string `ref`"))?;
                Ok(vec![self.resolve_ref_target(
                    target,
                    parent,
                    layer,
                    placement_path,
                )?])
            }
            Value::Object(_) if is_schema_element(value) => Ok(vec![self.resolve_element(
                value,
                parent,
                layer,
                source_path,
                placement_path,
                ResolvedPlacementKind::Direct,
            )?]),
            Value::Object(obj) => {
                let (selected, branch) = self.select_breakpoint_branch(obj, placement_path)?;
                self.resolve_structural_value(
                    selected,
                    parent,
                    layer,
                    &pointer(source_path, branch),
                    &pointer(placement_path, branch),
                )
            }
            Value::Null => Ok(Vec::new()),
            _ => bail!(
                "structural value `{placement_path}` must be a schema element, array, or breakpoint map"
            ),
        }
    }

    fn resolve_element(
        &mut self,
        value: &Value,
        parent: Option<OccurrenceHandle>,
        layer: Option<LayerId>,
        source_path: &str,
        placement_path: &str,
        placement: ResolvedPlacementKind,
    ) -> Result<OccurrenceHandle> {
        let obj = value
            .as_object()
            .ok_or_else(|| anyhow!("schema element `{source_path}` must be an object"))?;

        if is_ref(obj) {
            let target = obj
                .get("ref")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("Ref `{source_path}` requires string `ref`"))?;
            return self.resolve_ref_target(target, parent, layer, placement_path);
        }

        let site = self.identity.by_path(source_path).ok_or_else(|| {
            anyhow!("resolved schema element `{source_path}` has no Phase-3A occurrence handle")
        })?;
        let occurrence = site.occurrence;
        let id = site.id.clone();

        if self.by_occurrence.contains_key(&occurrence) {
            let previous = self
                .node_by_occurrence(occurrence)
                .map(|node| node.placement_path.as_str())
                .unwrap_or("<unknown>");
            let label = id
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_else(|| occurrence.to_string());
            bail!(
                "schema element `{label}` is materialized more than once in the active resolved tree: `{previous}` and `{placement_path}`"
            );
        }

        if let Some(id) = id.as_ref() {
            if let Some(previous_occurrence) = self.by_id.get(id).copied() {
                let previous = self
                    .node_by_occurrence(previous_occurrence)
                    .map(|node| node.placement_path.as_str())
                    .unwrap_or("<unknown>");
                bail!(
                    "logical element `{id}` is materialized more than once in the active resolved tree: `{previous}` and `{placement_path}`"
                );
            }
        }

        let type_name = obj.get("type").and_then(Value::as_str).map(str::to_string);
        let index = self.nodes.len();
        self.by_occurrence.insert(occurrence, index);
        if let Some(id) = id.as_ref() {
            self.by_id.insert(id.clone(), occurrence);
        }
        self.nodes.push(ResolvedSchemaNode {
            occurrence,
            id,
            type_name,
            source_path: source_path.to_string(),
            placement_path: placement_path.to_string(),
            parent,
            layer: layer.clone(),
            placement,
            structurally_active: true,
            effective_visible: true,
            effective_enabled: true,
            value: value.clone(),
            children: Vec::new(),
        });

        let mut children = Vec::new();
        if let Some(child_value) = obj.get("children") {
            children.extend(self.resolve_structural_value(
                child_value,
                Some(occurrence),
                layer,
                &pointer(source_path, "children"),
                &pointer(placement_path, "children"),
            )?);
        }
        self.nodes[index].children = children;

        Ok(occurrence)
    }

    fn resolve_ref_target(
        &mut self,
        target: &str,
        parent: Option<OccurrenceHandle>,
        layer: Option<LayerId>,
        placement_path: &str,
    ) -> Result<OccurrenceHandle> {
        let target_id = NodeId::from(target);
        if !self.resolving_refs.insert(target_id.clone()) {
            bail!("cyclic Ref resolution detected at `{placement_path}` for `{target}`");
        }

        let resolved = (|| {
            let site = self.identity.by_id(target).ok_or_else(|| {
                anyhow!(
                    "Ref target `{target}` at `{placement_path}` has no stable schema declaration"
                )
            })?;
            let source_path = site.path.clone();
            let value = value_at_path(self.schema, &source_path)
                .ok_or_else(|| {
                    anyhow!("Ref target `{target}` points to missing schema path `{source_path}`")
                })?
                .clone();

            let obj = value.as_object().ok_or_else(|| {
                anyhow!("Ref target `{target}` at `{source_path}` must be a schema element")
            })?;

            if is_ref(obj) {
                let nested = obj.get("ref").and_then(Value::as_str).ok_or_else(|| {
                    anyhow!("Ref target `{target}` at `{source_path}` has no `ref`")
                })?;
                return self.resolve_ref_target(nested, parent, layer, placement_path);
            }

            self.resolve_element(
                &value,
                parent,
                layer,
                &source_path,
                placement_path,
                ResolvedPlacementKind::Ref {
                    target: target_id.clone(),
                },
            )
        })();

        self.resolving_refs.remove(&target_id);
        resolved
    }

    fn select_breakpoint_branch<'b>(
        &self,
        obj: &'b Map<String, Value>,
        path: &str,
    ) -> Result<(&'b Value, &'b str)> {
        let default = obj.get("default").ok_or_else(|| {
            anyhow!("structural breakpoint map `{path}` requires a `default` branch")
        })?;

        if let Some(active) = self.active_breakpoint {
            if let Some((branch, selected)) = obj.get_key_value(active) {
                return Ok((selected, branch.as_str()));
            }
        }

        Ok((default, "default"))
    }

    fn node_by_occurrence(&self, occurrence: OccurrenceHandle) -> Option<&ResolvedSchemaNode> {
        self.by_occurrence
            .get(&occurrence)
            .and_then(|index| self.nodes.get(*index))
    }
}

fn value_at_path<'a>(schema: &'a Value, path: &str) -> Option<&'a Value> {
    if path.is_empty() || path == "/" {
        Some(schema)
    } else {
        schema.pointer(path)
    }
}

fn is_ref(obj: &Map<String, Value>) -> bool {
    obj.get("type")
        .and_then(Value::as_str)
        .map(normalize_type_name)
        .is_some_and(|name| name == "tetelestuiref")
        || obj.contains_key("ref")
}

fn is_schema_element(value: &Value) -> bool {
    value.as_object().is_some_and(|obj| {
        obj.contains_key("type")
            || obj.contains_key("ref")
            || obj.contains_key("surface")
            || obj.get("layout").is_some_and(Value::is_string)
    })
}

fn is_legacy_root_selector(value: &Value) -> bool {
    match value {
        Value::String(_) => true,
        Value::Object(_) => !is_area_layout_object(value),
        _ => false,
    }
}

fn is_area_layout_object(value: &Value) -> bool {
    value.as_object().is_some_and(|obj| {
        obj.contains_key("anchor")
            || obj.contains_key("anchor_id")
            || obj.contains_key("anchorId")
            || obj.contains_key("target")
            || obj.contains_key("centered")
            || obj.contains_key("width")
            || obj.contains_key("height")
            || obj.contains_key("offset")
    })
}

fn pointer(parent: &str, segment: impl AsRef<str>) -> String {
    let segment = escape_pointer(segment.as_ref());
    if parent.is_empty() || parent == "/" {
        format!("/{segment}")
    } else {
        format!("{}/{}", parent.trim_end_matches('/'), segment)
    }
}

fn pointer_index(parent: &str, index: usize) -> String {
    if parent.is_empty() || parent == "/" {
        format!("/{index}")
    } else {
        format!("{}/{}", parent.trim_end_matches('/'), index)
    }
}

fn escape_pointer(segment: &str) -> String {
    segment.replace('~', "~0").replace('/', "~1")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::{
        registry::SchemaElementRegistry,
        runtime::{normalize_structural_schema, prepare_schema_identity},
    };

    use super::*;

    fn resolved(mut schema: Value, active_width: Option<u16>) -> Result<ResolvedSchemaTree> {
        let registry = SchemaElementRegistry::core();
        normalize_structural_schema(&mut schema)?;
        let identity = prepare_schema_identity(&mut schema, &registry)?;
        let layers = LayerStack::from_schema(&schema);
        let mut breakpoints = BreakpointSet::from_schema(&schema)?;
        if let Some(width) = active_width {
            breakpoints.update_size(width, 40);
        }
        ResolvedSchemaTree::resolve(&schema, &identity, &layers, &breakpoints)
    }

    #[test]
    fn same_ref_in_mutually_exclusive_breakpoint_roots_is_valid() {
        let schema = json!({
            "breakpoints": {
                "compact": { "width": { "max": 79 } },
                "wide": { "width": { "min": 80 } }
            },
            "layers": [{
                "id": "body",
                "root": {
                    "compact": "compact_root",
                    "wide": "wide_root",
                    "default": "compact_root"
                }
            }],
            "nodes": {
                "shared": { "type": "rFill" },
                "compact_root": {
                    "type": "rFill",
                    "children": [{ "ref": "shared" }]
                },
                "wide_root": {
                    "type": "rFill",
                    "children": [{ "ref": "shared" }]
                }
            }
        });

        let compact = resolved(schema.clone(), Some(60)).unwrap();
        let wide = resolved(schema, Some(120)).unwrap();

        assert!(compact.contains_id("shared"));
        assert!(wide.contains_id("shared"));
        assert!(compact.contains_id("compact_root"));
        assert!(!compact.contains_id("wide_root"));
        assert!(wide.contains_id("wide_root"));
        assert!(!wide.contains_id("compact_root"));
        assert_eq!(
            compact.occurrence_for_id("shared"),
            wide.occurrence_for_id("shared")
        );
    }

    #[test]
    fn materialized_subtree_replaces_ref_with_active_target() {
        let mut schema = json!({
            "layers": [{ "id": "body", "root": "root" }],
            "nodes": {
                "child": { "type": "rFill" },
                "root": {
                    "type": "yOverlay",
                    "children": [{ "ref": "child" }]
                }
            }
        });
        let registry = SchemaElementRegistry::core();
        normalize_structural_schema(&mut schema).unwrap();
        let identity = prepare_schema_identity(&mut schema, &registry).unwrap();
        let layers = LayerStack::from_schema(&schema);
        let breakpoints = BreakpointSet::from_schema(&schema).unwrap();
        let tree = ResolvedSchemaTree::resolve(&schema, &identity, &layers, &breakpoints).unwrap();
        let root = tree.roots()[0].occurrence.unwrap();
        let materialized = tree.materialize_subtree(&schema, root).unwrap();

        assert_eq!(materialized["children"][0]["id"], "child");
        assert_eq!(materialized["children"][0]["type"], "rFill");
        assert!(materialized["children"][0].get("ref").is_none());
    }

    #[test]
    fn same_ref_twice_in_active_tree_is_hard_error() {
        let schema = json!({
            "layers": [{ "id": "body", "root": "root" }],
            "nodes": {
                "shared": { "type": "rFill" },
                "root": {
                    "type": "rFill",
                    "children": [
                        { "ref": "shared" },
                        { "ref": "shared" }
                    ]
                }
            }
        });

        let error = resolved(schema, None).unwrap_err();
        assert!(error.to_string().contains("materialized more than once"));
        assert!(error.to_string().contains("shared"));
    }

    #[test]
    fn ref_target_effective_parent_is_placement_parent() {
        let schema = json!({
            "layers": [{ "id": "body", "root": "root" }],
            "nodes": {
                "child": { "type": "rFill" },
                "root": {
                    "type": "rFill",
                    "children": [{
                        "type": "rFill",
                        "id": "placement_parent",
                        "children": [{ "ref": "child" }]
                    }]
                }
            }
        });

        let tree = resolved(schema, None).unwrap();
        assert_eq!(
            tree.parent_of_id("child")
                .and_then(|node| node.id.as_ref())
                .map(NodeId::as_str),
            Some("placement_parent")
        );
        assert_eq!(tree.by_id("child").unwrap().source_path, "/nodes/child");
        assert!(
            tree.by_id("child")
                .unwrap()
                .placement_path
                .contains("/children/0/children/0")
        );
    }

    #[test]
    fn anonymous_named_layout_instance_is_materialized() {
        let schema = json!({
            "layouts": {
                "column": {
                    "type": "rLayout",
                    "props": { "direction": "vertical" }
                }
            },
            "children": [{
                "layout": "column",
                "children": [{ "type": "rFill" }]
            }]
        });

        let tree = resolved(schema, None).unwrap();
        let root = tree.roots().first().unwrap().occurrence.unwrap();
        let node = tree.node(root).unwrap();

        assert!(node.id.is_none());
        assert_eq!(node.type_name.as_deref(), Some("rLayout"));
        assert_eq!(node.children.len(), 1);
    }

    #[test]
    fn breakpoint_inside_referenced_definition_preserves_source_path() {
        let schema = json!({
            "breakpoints": { "wide": { "width": { "min": 80 } } },
            "layers": [{ "id": "body", "root": "root" }],
            "nodes": {
                "root": {
                    "type": "rFill",
                    "children": [{
                        "wide": { "type": "rFill", "id": "wide_child" },
                        "default": { "type": "rFill", "id": "compact_child" }
                    }]
                }
            }
        });

        let tree = resolved(schema, Some(120)).unwrap();
        let child = tree.by_id("wide_child").unwrap();
        assert_eq!(child.source_path, "/nodes/root/children/0/wide");
        assert!(
            child
                .placement_path
                .contains("/layers/0/root/children/0/wide")
        );
    }

    #[test]
    fn ref_cycle_is_rejected() {
        let schema = json!({
            "layers": [{ "id": "body", "root": "a" }],
            "nodes": {
                "a": { "type": "yRef", "ref": "b" },
                "b": { "type": "yRef", "ref": "a" }
            }
        });

        let error = resolved(schema, None).unwrap_err();
        assert!(error.to_string().contains("cyclic Ref"));
    }

    #[test]
    fn default_breakpoint_branch_is_used_before_viewport_is_known() {
        let schema = json!({
            "layers": [{
                "id": "body",
                "root": { "wide": "wide", "default": "compact" }
            }],
            "nodes": {
                "compact": { "type": "rFill" },
                "wide": { "type": "rFill" }
            }
        });

        let tree = resolved(schema, None).unwrap();
        assert!(tree.contains_id("compact"));
        assert!(!tree.contains_id("wide"));
    }

    #[test]
    fn runtime_re_resolves_when_active_breakpoint_changes() {
        let schema = json!({
            "breakpoints": {
                "compact": { "width": { "max": 79 } },
                "wide": { "width": { "min": 80 } }
            },
            "layers": [{
                "id": "body",
                "root": {
                    "compact": "compact",
                    "wide": "wide",
                    "default": "compact"
                }
            }],
            "nodes": {
                "compact": { "type": "rFill" },
                "wide": { "type": "rFill" }
            }
        });

        let mut runtime = crate::runtime::RuntimeCore::new(schema).unwrap();
        assert!(runtime.resolved.contains_id("compact"));

        runtime.set_viewport_size(120, 40).unwrap();
        assert_eq!(runtime.resolved.active_breakpoint(), Some("wide"));
        assert!(runtime.resolved.contains_id("wide"));
        assert!(!runtime.resolved.contains_id("compact"));
    }

    #[test]
    fn main_playground_resolves_each_breakpoint_root() {
        let mut runtime = crate::runtime::RuntimeCore::from_json_str(include_str!(
            "../../examples/app/interactive_adapters_breakpoints.json"
        ))
        .unwrap();

        assert!(runtime.resolved.contains_id("main_panel"));

        runtime.set_viewport_size(60, 40).unwrap();
        assert!(runtime.resolved.contains_id("main_panel_small"));
        assert!(!runtime.resolved.contains_id("main_panel"));

        runtime.set_viewport_size(100, 40).unwrap();
        assert!(runtime.resolved.contains_id("main_panel"));
        assert!(!runtime.resolved.contains_id("main_panel_small"));

        runtime.set_viewport_size(160, 40).unwrap();
        assert!(runtime.resolved.contains_id("main_panel_large"));
        assert!(!runtime.resolved.contains_id("main_panel"));
    }

    #[test]
    fn missing_default_in_structural_breakpoint_map_is_rejected() {
        let schema = json!({
            "layers": [{
                "id": "body",
                "root": { "wide": "wide" }
            }],
            "nodes": { "wide": { "type": "rFill" } }
        });

        let error = resolved(schema, Some(120)).unwrap_err();
        assert!(error.to_string().contains("requires a `default` branch"));
    }
}
