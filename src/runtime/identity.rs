use std::{collections::BTreeMap, fmt};

use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::registry::SchemaElementRegistry;

use super::ids::NodeId;

/// Opaque handle for one schema-element occurrence.
///
/// This is deliberately distinct from [`NodeId`]. Public IDs identify logical
/// elements; occurrence handles identify one concrete schema occurrence and
/// therefore also exist for anonymous elements. Phase 3C will carry these
/// handles into the resolved active tree after Ref/layout expansion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct OccurrenceHandle(u64);

impl OccurrenceHandle {
    pub fn new(index: u64) -> Self {
        Self(index)
    }

    pub fn index(self) -> u64 {
        self.0
    }
}

impl fmt::Display for OccurrenceHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "occ:{}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IdentitySiteKind {
    /// A logical element declared in a `nodes` definition table.
    Definition,
    /// An inline schema occurrence (including anonymous structural shorthand).
    Inline,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentitySite {
    pub occurrence: OccurrenceHandle,
    pub kind: IdentitySiteKind,
    pub path: String,
    pub id: Option<NodeId>,
    pub type_name: Option<String>,
}

/// Phase-3A schema identity foundation.
///
/// It records every schema-element site, including anonymous occurrences, and
/// the globally unique logical-ID declarations. It intentionally does not yet
/// represent active placement, Ref expansion, breakpoints, or effective
/// parentage; those belong to Phase 3C's resolved tree.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SchemaIdentityIndex {
    sites: Vec<IdentitySite>,
    by_id: BTreeMap<NodeId, OccurrenceHandle>,
}

impl SchemaIdentityIndex {
    pub fn sites(&self) -> &[IdentitySite] {
        &self.sites
    }

    pub fn occurrence(&self, handle: OccurrenceHandle) -> Option<&IdentitySite> {
        self.sites.iter().find(|site| site.occurrence == handle)
    }

    pub fn by_id(&self, id: impl AsRef<str>) -> Option<&IdentitySite> {
        let handle = self.by_id.get(&NodeId::from(id.as_ref()))?;
        self.occurrence(*handle)
    }

    pub fn by_path(&self, path: impl AsRef<str>) -> Option<&IdentitySite> {
        let path = path.as_ref();
        self.sites.iter().find(|site| site.path == path)
    }

    pub fn contains_id(&self, id: impl AsRef<str>) -> bool {
        self.by_id.contains_key(&NodeId::from(id.as_ref()))
    }

    pub fn anonymous_sites(&self) -> impl Iterator<Item = &IdentitySite> {
        self.sites.iter().filter(|site| site.id.is_none())
    }
}

/// Apply Phase-3A identity normalization and validation.
///
/// The returned schema is mutated in-place so legacy Phase-1/2 consumers also
/// observe the frozen rule that a `nodes` map key is the node's public ID.
pub fn prepare_schema_identity(
    schema: &mut Value,
    registry: &SchemaElementRegistry,
) -> Result<SchemaIdentityIndex> {
    // Keep rebuild transactional: a failed identity check must not leave half of
    // the `nodes` table normalized while later entries remain untouched.
    let mut normalized = schema.clone();
    normalize_schema_identity_ids(&mut normalized)?;

    let mut builder = IdentityBuilder::new(registry);
    builder.collect_document(&normalized)?;
    builder.validate_references(&normalized)?;
    let index = builder.finish();

    *schema = normalized;
    Ok(index)
}

pub(crate) fn normalize_schema_identity_ids(schema: &mut Value) -> Result<()> {
    normalize_nodes_key_ids(schema, "")
}

fn normalize_nodes_key_ids(value: &mut Value, path: &str) -> Result<()> {
    let Some(obj) = value.as_object_mut() else {
        if let Some(items) = value.as_array_mut() {
            for (index, item) in items.iter_mut().enumerate() {
                normalize_nodes_key_ids(item, &pointer_index(path, index))?;
            }
        }
        return Ok(());
    };

    if let Some(nodes) = obj.get_mut("nodes") {
        let nodes = nodes.as_object_mut().ok_or_else(|| {
            anyhow!(
                "`{}` must be an object definition table",
                pointer(path, "nodes")
            )
        })?;

        for (key, node) in nodes.iter_mut() {
            let node_path = pointer(&pointer(path, "nodes"), key);
            let node_obj = node
                .as_object_mut()
                .ok_or_else(|| anyhow!("node definition `{node_path}` must be an object"))?;

            match node_obj.get("id") {
                None => {
                    node_obj.insert("id".to_string(), Value::String(key.clone()));
                }
                Some(Value::String(explicit)) if explicit == key => {}
                Some(Value::String(explicit)) => {
                    bail!(
                        "node definition `{node_path}` has explicit id `{explicit}`, but its `nodes` key implies id `{key}`"
                    );
                }
                Some(_) => {
                    bail!(
                        "node definition `{node_path}` has a non-string `id`; the `nodes` key implies string id `{key}`"
                    );
                }
            }

            normalize_nodes_key_ids(node, &node_path)?;
        }
    }

    for key in ["children", "root"] {
        if let Some(child) = obj.get_mut(key) {
            normalize_structural_nodes(child, &pointer(path, key))?;
        }
    }

    // Layout definitions are not runtime occurrences, but nested definition
    // tables still obey the same `nodes` key => ID invariant.
    if let Some(layouts) = obj.get_mut("layouts").and_then(Value::as_object_mut) {
        for (name, layout) in layouts {
            normalize_nodes_key_ids(layout, &pointer(&pointer(path, "layouts"), name))?;
        }
    }

    if let Some(layers) = obj.get_mut("layers").and_then(Value::as_array_mut) {
        for (index, layer) in layers.iter_mut().enumerate() {
            if let Some(root) = layer.get_mut("root") {
                if root.is_object() || root.is_array() {
                    normalize_structural_nodes(
                        root,
                        &pointer(&pointer_index(&pointer(path, "layers"), index), "root"),
                    )?;
                }
            }
        }
    }

    Ok(())
}

fn normalize_structural_nodes(value: &mut Value, path: &str) -> Result<()> {
    match value {
        Value::Array(items) => {
            for (index, item) in items.iter_mut().enumerate() {
                normalize_structural_nodes(item, &pointer_index(path, index))?;
            }
        }
        Value::Object(_) => {
            if is_schema_element(value) {
                normalize_nodes_key_ids(value, path)?;
            } else if let Some(obj) = value.as_object_mut() {
                // Breakpoint maps and other structural alternative maps. This helper
                // is only called from known structural slots, so ordinary data/theme
                // objects are never traversed as schema.
                for (key, child) in obj {
                    normalize_structural_nodes(child, &pointer(path, key))?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

struct IdentityBuilder<'a> {
    registry: &'a SchemaElementRegistry,
    next_occurrence: u64,
    sites: Vec<IdentitySite>,
    by_id: BTreeMap<NodeId, OccurrenceHandle>,
}

impl<'a> IdentityBuilder<'a> {
    fn new(registry: &'a SchemaElementRegistry) -> Self {
        Self {
            registry,
            next_occurrence: 0,
            sites: Vec::new(),
            by_id: BTreeMap::new(),
        }
    }

    fn finish(self) -> SchemaIdentityIndex {
        SchemaIdentityIndex {
            sites: self.sites,
            by_id: self.by_id,
        }
    }

    fn collect_document(&mut self, schema: &Value) -> Result<()> {
        if is_schema_element(schema) {
            self.collect_element(schema, IdentitySiteKind::Inline, "/")?;
            return Ok(());
        }

        let Some(obj) = schema.as_object() else {
            return Ok(());
        };

        if let Some(children) = obj.get("children") {
            self.collect_structural_value(children, IdentitySiteKind::Inline, "/children")?;
        }

        if let Some(nodes) = obj.get("nodes").and_then(Value::as_object) {
            for (key, node) in nodes {
                self.collect_element(node, IdentitySiteKind::Definition, &pointer("/nodes", key))?;
            }
        }

        if let Some(root) = obj.get("root") {
            self.collect_structural_value(root, IdentitySiteKind::Inline, "/root")?;
        }

        if let Some(layers) = obj.get("layers").and_then(Value::as_array) {
            for (index, layer) in layers.iter().enumerate() {
                if let Some(root) = layer.get("root") {
                    if root.is_object() || root.is_array() {
                        self.collect_structural_value(
                            root,
                            IdentitySiteKind::Inline,
                            &pointer(&pointer_index("/layers", index), "root"),
                        )?;
                    }
                }
            }
        }

        Ok(())
    }

    fn collect_structural_value(
        &mut self,
        value: &Value,
        kind: IdentitySiteKind,
        path: &str,
    ) -> Result<()> {
        match value {
            Value::Array(items) => {
                for (index, item) in items.iter().enumerate() {
                    self.collect_structural_value(item, kind, &pointer_index(path, index))?;
                }
            }
            Value::Object(obj) if is_schema_element(value) => {
                self.collect_element(value, kind, path)?;
            }
            // Breakpoint maps and other structural alternatives are containers,
            // not elements themselves. Walk only this already-known structural
            // position; never recurse through arbitrary widget `props`.
            Value::Object(obj) => {
                for (key, child) in obj {
                    self.collect_structural_value(child, kind, &pointer(path, key))?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn collect_element(&mut self, value: &Value, kind: IdentitySiteKind, path: &str) -> Result<()> {
        let obj = value
            .as_object()
            .ok_or_else(|| anyhow!("schema element `{path}` must be an object"))?;

        let occurrence = OccurrenceHandle::new(self.next_occurrence);
        self.next_occurrence += 1;

        let id = match obj.get("id") {
            Some(Value::String(id)) if !id.is_empty() => Some(NodeId::from(id.as_str())),
            Some(Value::String(_)) => bail!("schema element `{path}` has an empty `id`"),
            Some(_) => bail!("schema element `{path}` has a non-string `id`"),
            None => None,
        };

        let type_name = obj.get("type").and_then(Value::as_str).map(str::to_string);

        if let Some(id) = id.as_ref() {
            if let Some(previous) = self.by_id.get(id) {
                let previous_path = self
                    .sites
                    .iter()
                    .find(|site| site.occurrence == *previous)
                    .map(|site| site.path.as_str())
                    .unwrap_or("<unknown>");
                bail!(
                    "logical schema id `{id}` is declared more than once: `{previous_path}` and `{path}`"
                );
            }
            self.by_id.insert(id.clone(), occurrence);
        }

        self.validate_stable_id_requirements(obj, id.as_ref(), path)?;

        self.sites.push(IdentitySite {
            occurrence,
            kind,
            path: path.to_string(),
            id,
            type_name,
        });

        if let Some(children) = obj.get("children") {
            self.collect_structural_value(
                children,
                IdentitySiteKind::Inline,
                &pointer(path, "children"),
            )?;
        }

        if let Some(nodes) = obj.get("nodes").and_then(Value::as_object) {
            for (key, node) in nodes {
                self.collect_element(
                    node,
                    IdentitySiteKind::Definition,
                    &pointer(&pointer(path, "nodes"), key),
                )?;
            }
        }

        if let Some(root) = obj.get("root") {
            if root.is_object() || root.is_array() {
                self.collect_structural_value(
                    root,
                    IdentitySiteKind::Inline,
                    &pointer(path, "root"),
                )?;
            }
        }

        if let Some(layers) = obj.get("layers").and_then(Value::as_array) {
            for (index, layer) in layers.iter().enumerate() {
                if let Some(root) = layer.get("root") {
                    if root.is_object() || root.is_array() {
                        self.collect_structural_value(
                            root,
                            IdentitySiteKind::Inline,
                            &pointer(&pointer_index(&pointer(path, "layers"), index), "root"),
                        )?;
                    }
                }
            }
        }

        Ok(())
    }

    fn validate_stable_id_requirements(
        &self,
        obj: &Map<String, Value>,
        id: Option<&NodeId>,
        path: &str,
    ) -> Result<()> {
        if id.is_some() {
            return Ok(());
        }

        let mut reasons = Vec::new();

        if obj.get("bind").is_some_and(|value| !value.is_null()) {
            reasons.push("bind");
        }
        if obj.get("surfaces").is_some_and(|value| !value.is_null()) {
            reasons.push("surface source");
        }
        if obj.get("state").is_some_and(|value| !value.is_null()) {
            reasons.push("public widget state");
        }

        let registration = obj
            .get("type")
            .and_then(Value::as_str)
            .and_then(|type_name| self.registry.resolve(type_name));

        if registration
            .as_ref()
            .is_some_and(|registration| registration.capabilities().stateful)
        {
            reasons.push("persistent native state");
        }

        let focusable_default = registration
            .as_ref()
            .is_some_and(|registration| registration.focusable_default_value());
        if focus_requires_stable_id(obj.get("focus"), focusable_default) {
            reasons.push("focusable element");
        }

        if !reasons.is_empty() {
            bail!(
                "anonymous schema element `{path}` requires a stable string `id` because it uses {}",
                reasons.join(", ")
            );
        }

        Ok(())
    }

    fn validate_references(&self, schema: &Value) -> Result<()> {
        self.validate_document_structural_references(schema)?;
        self.validate_schema_action_targets(schema)?;

        // Legacy Phase-1/2 layer anchors are still accepted until Phase 10,
        // but their referenced elements already obey the frozen stable-ID rule.
        if let Some(layers) = schema.get("layers").and_then(Value::as_array) {
            for (index, layer) in layers.iter().enumerate() {
                let layer_path = pointer_index("/layers", index);
                if let Some(root_id) = layer.get("root").and_then(Value::as_str) {
                    self.require_declared_id(root_id, &pointer(&layer_path, "root"), "layer root")?;
                }
                if let Some(anchor) = layer
                    .get("layout")
                    .and_then(Value::as_object)
                    .and_then(|layout| layout.get("anchor"))
                    .and_then(Value::as_str)
                {
                    self.require_declared_id(
                        anchor,
                        &pointer(&pointer(&layer_path, "layout"), "anchor"),
                        "anchor",
                    )?;
                }
            }
        }

        Ok(())
    }

    fn validate_document_structural_references(&self, schema: &Value) -> Result<()> {
        if is_schema_element(schema) {
            return self.validate_structural_reference_value(schema, "/");
        }

        let Some(obj) = schema.as_object() else {
            return Ok(());
        };

        if let Some(children) = obj.get("children") {
            self.validate_structural_reference_value(children, "/children")?;
        }
        if let Some(nodes) = obj.get("nodes").and_then(Value::as_object) {
            for (key, node) in nodes {
                self.validate_structural_reference_value(node, &pointer("/nodes", key))?;
            }
        }
        if let Some(root) = obj.get("root") {
            self.validate_structural_reference_value(root, "/root")?;
        }
        if let Some(layers) = obj.get("layers").and_then(Value::as_array) {
            for (index, layer) in layers.iter().enumerate() {
                if let Some(root) = layer.get("root") {
                    if root.is_object() || root.is_array() {
                        self.validate_structural_reference_value(
                            root,
                            &pointer(&pointer_index("/layers", index), "root"),
                        )?;
                    }
                }
            }
        }

        Ok(())
    }

    fn validate_structural_reference_value(&self, value: &Value, path: &str) -> Result<()> {
        match value {
            Value::Array(items) => {
                for (index, item) in items.iter().enumerate() {
                    self.validate_structural_reference_value(item, &pointer_index(path, index))?;
                }
            }
            Value::Object(obj) if is_schema_element(value) => {
                if let Some(target) = obj.get("ref").and_then(Value::as_str) {
                    self.require_declared_id(target, &pointer(path, "ref"), "Ref target")?;
                }

                if let Some(surface) = obj.get("surface").and_then(Value::as_str) {
                    let (source, name) = surface.rsplit_once('.').ok_or_else(|| {
                        anyhow!(
                            "surface reference `{}` at `{}` must use `source.surface` syntax",
                            surface,
                            pointer(path, "surface")
                        )
                    })?;
                    if source.is_empty() || name.is_empty() {
                        bail!(
                            "surface reference `{}` at `{}` must use non-empty `source.surface` syntax",
                            surface,
                            pointer(path, "surface")
                        );
                    }
                    self.require_declared_id(source, &pointer(path, "surface"), "surface source")?;
                }

                if is_surface_ref(obj) {
                    if let Some(source) = obj.get("source").and_then(Value::as_str) {
                        self.require_declared_id(
                            source,
                            &pointer(path, "source"),
                            "surface source",
                        )?;
                    }
                }

                if let Some(children) = obj.get("children") {
                    self.validate_structural_reference_value(children, &pointer(path, "children"))?;
                }
                if let Some(nodes) = obj.get("nodes").and_then(Value::as_object) {
                    for (key, node) in nodes {
                        self.validate_structural_reference_value(
                            node,
                            &pointer(&pointer(path, "nodes"), key),
                        )?;
                    }
                }
                if let Some(root) = obj.get("root") {
                    if root.is_object() || root.is_array() {
                        self.validate_structural_reference_value(root, &pointer(path, "root"))?;
                    }
                }
                if let Some(layers) = obj.get("layers").and_then(Value::as_array) {
                    for (index, layer) in layers.iter().enumerate() {
                        if let Some(root) = layer.get("root") {
                            if root.is_object() || root.is_array() {
                                self.validate_structural_reference_value(
                                    root,
                                    &pointer(
                                        &pointer_index(&pointer(path, "layers"), index),
                                        "root",
                                    ),
                                )?;
                            }
                        }
                    }
                }
            }
            Value::Object(obj) => {
                // Structural alternative maps (for example breakpoint maps)
                // are only reached from a known structural slot.
                for (key, child) in obj {
                    self.validate_structural_reference_value(child, &pointer(path, key))?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn validate_schema_action_targets(&self, schema: &Value) -> Result<()> {
        let Some(obj) = schema.as_object() else {
            return Ok(());
        };

        for key in ["actions", "on", "on_global", "onGlobal", "keymap"] {
            if let Some(value) = obj.get(key) {
                self.validate_action_value(value, &pointer("", key))?;
            }
        }

        if is_schema_element(schema) {
            self.validate_element_action_fields(schema, "/")?;
            return Ok(());
        }

        if let Some(children) = obj.get("children") {
            self.validate_structural_action_fields(children, "/children")?;
        }
        if let Some(nodes) = obj.get("nodes").and_then(Value::as_object) {
            for (key, node) in nodes {
                self.validate_element_action_fields(node, &pointer("/nodes", key))?;
            }
        }
        if let Some(root) = obj.get("root") {
            self.validate_structural_action_fields(root, "/root")?;
        }
        if let Some(layers) = obj.get("layers").and_then(Value::as_array) {
            for (index, layer) in layers.iter().enumerate() {
                if let Some(root) = layer.get("root") {
                    if root.is_object() || root.is_array() {
                        self.validate_structural_action_fields(
                            root,
                            &pointer(&pointer_index("/layers", index), "root"),
                        )?;
                    }
                }
            }
        }

        Ok(())
    }

    fn validate_structural_action_fields(&self, value: &Value, path: &str) -> Result<()> {
        match value {
            Value::Array(items) => {
                for (index, item) in items.iter().enumerate() {
                    self.validate_structural_action_fields(item, &pointer_index(path, index))?;
                }
            }
            Value::Object(_) if is_schema_element(value) => {
                self.validate_element_action_fields(value, path)?;
            }
            Value::Object(obj) => {
                for (key, child) in obj {
                    self.validate_structural_action_fields(child, &pointer(path, key))?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn validate_element_action_fields(&self, value: &Value, path: &str) -> Result<()> {
        let Some(obj) = value.as_object() else {
            return Ok(());
        };

        for key in ["on", "on_global", "onGlobal", "keymap"] {
            if let Some(actions) = obj.get(key) {
                self.validate_action_value(actions, &pointer(path, key))?;
            }
        }

        if let Some(children) = obj.get("children") {
            self.validate_structural_action_fields(children, &pointer(path, "children"))?;
        }
        if let Some(nodes) = obj.get("nodes").and_then(Value::as_object) {
            for (key, node) in nodes {
                self.validate_element_action_fields(node, &pointer(&pointer(path, "nodes"), key))?;
            }
        }
        if let Some(root) = obj.get("root") {
            if root.is_object() || root.is_array() {
                self.validate_structural_action_fields(root, &pointer(path, "root"))?;
            }
        }
        if let Some(layers) = obj.get("layers").and_then(Value::as_array) {
            for (index, layer) in layers.iter().enumerate() {
                if let Some(root) = layer.get("root") {
                    if root.is_object() || root.is_array() {
                        self.validate_structural_action_fields(
                            root,
                            &pointer(&pointer_index(&pointer(path, "layers"), index), "root"),
                        )?;
                    }
                }
            }
        }

        Ok(())
    }

    fn validate_action_value(&self, value: &Value, path: &str) -> Result<()> {
        match value {
            Value::Array(items) => {
                for (index, item) in items.iter().enumerate() {
                    self.validate_action_value(item, &pointer_index(path, index))?;
                }
            }
            Value::Object(obj) => {
                if let Some(action) = obj.get("action").and_then(Value::as_str) {
                    if let Some(target) = obj.get("target").and_then(Value::as_str) {
                        if action_target_requires_element(action, target) {
                            self.require_declared_id(
                                target,
                                &pointer(path, "target"),
                                "action target",
                            )?;
                        }
                    }
                }
                for (key, child) in obj {
                    self.validate_action_value(child, &pointer(path, key))?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn require_declared_id(&self, id: &str, path: &str, role: &str) -> Result<()> {
        if id.starts_with('$') || id.starts_with('/') {
            return Ok(());
        }
        if self.by_id.contains_key(&NodeId::from(id)) {
            return Ok(());
        }
        bail!("{role} `{id}` at `{path}` does not name a stable schema element ID")
    }
}

fn focus_requires_stable_id(value: Option<&Value>, focusable_default: bool) -> bool {
    match value {
        None | Some(Value::Null) => focusable_default,
        Some(Value::Bool(false)) => false,
        Some(Value::Bool(true)) => true,
        Some(Value::Number(_)) => true,
        Some(Value::String(value)) => {
            let trimmed = value.trim();
            if trimmed.eq_ignore_ascii_case("false") {
                false
            } else if trimmed.eq_ignore_ascii_case("true")
                || trimmed.parse::<i64>().is_ok()
                || trimmed.contains(':')
            {
                true
            } else {
                // Group-only shorthand does not change type/default focusability.
                focusable_default
            }
        }
        Some(Value::Object(focus)) => match focus.get("enabled") {
            Some(Value::Bool(enabled)) => *enabled,
            Some(Value::Null) | None => {
                if focus.contains_key("order") {
                    true
                } else {
                    focusable_default
                }
            }
            // A dynamic expression may evaluate true at runtime, so it needs a
            // stable identity even when currently unresolved.
            Some(_) => true,
        },
        Some(_) => focusable_default,
    }
}

fn action_target_requires_element(action: &str, target: &str) -> bool {
    if target.is_empty()
        || target.eq_ignore_ascii_case("app")
        || target.starts_with('$')
        || target.starts_with('/')
    {
        return false;
    }

    let normalized = action.trim().to_ascii_lowercase();
    if matches!(
        normalized.as_str(),
        "set"
            | "unset"
            | "toggle"
            | "array.push"
            | "array.pop"
            | "array.insert"
            | "array.remove"
            | "math.plus"
            | "math.minus"
            | "math.multiply"
            | "math.divide"
            | "layer.show"
            | "layer.hide"
            | "layer.toggle"
    ) {
        return false;
    }

    true
}

fn is_surface_ref(obj: &Map<String, Value>) -> bool {
    obj.get("type")
        .and_then(Value::as_str)
        .map(normalize_type_name)
        .is_some_and(|name| matches!(name.as_str(), "ysurfaceref" | "tetelestuisurfaceref"))
}

fn is_schema_element(value: &Value) -> bool {
    value.as_object().is_some_and(|obj| {
        obj.contains_key("type")
            || obj.contains_key("ref")
            || obj.contains_key("layout")
            || obj.contains_key("surface")
    })
}

fn normalize_type_name(value: &str) -> String {
    value
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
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

    use super::*;

    #[test]
    fn nodes_key_becomes_public_id() {
        let mut schema = json!({
            "nodes": {
                "name": { "type": "rwTextInput", "bind": "$/data/name" }
            }
        });
        let registry = SchemaElementRegistry::core();

        let index = prepare_schema_identity(&mut schema, &registry).unwrap();

        assert_eq!(schema["nodes"]["name"]["id"], "name");
        assert!(index.contains_id("name"));
    }

    #[test]
    fn runtime_consumers_see_inferred_nodes_id() {
        let schema = json!({
            "nodes": {
                "name": { "type": "rwTextInput", "bind": "$/data/name" }
            },
            "layers": [{ "id": "base", "root": { "ref": "name" } }]
        });

        let runtime = crate::runtime::core::RuntimeCore::new(schema).unwrap();

        assert_eq!(runtime.schema["nodes"]["name"]["id"], "name");
        assert!(runtime.ids.contains("name"));
        assert!(runtime.bindings.binding_for("name").is_some());
    }

    #[test]
    fn explicit_nodes_id_must_match_key() {
        let mut schema = json!({
            "nodes": {
                "name": { "type": "rFill", "id": "other" }
            }
        });
        let registry = SchemaElementRegistry::core();

        let error = prepare_schema_identity(&mut schema, &registry).unwrap_err();
        assert!(error.to_string().contains("implies id `name`"));
    }

    #[test]
    fn failed_identity_preparation_does_not_partially_mutate_schema() {
        let mut schema = json!({
            "nodes": {
                "a": { "type": "rFill" },
                "b": { "type": "rFill", "id": "wrong" }
            }
        });
        let registry = SchemaElementRegistry::core();

        assert!(prepare_schema_identity(&mut schema, &registry).is_err());
        assert!(schema["nodes"]["a"].get("id").is_none());
    }

    #[test]
    fn anonymous_elements_receive_occurrence_handles() {
        let mut schema = json!({
            "children": [
                { "type": "rFill", "props": { "char": "." } },
                { "type": "rFill", "props": { "char": "#" } }
            ]
        });
        let registry = SchemaElementRegistry::core();

        let index = prepare_schema_identity(&mut schema, &registry).unwrap();
        let handles = index
            .anonymous_sites()
            .map(|site| site.occurrence)
            .collect::<Vec<_>>();

        assert_eq!(handles.len(), 2);
        assert_ne!(handles[0], handles[1]);
    }

    #[test]
    fn anonymous_stateful_registered_element_is_rejected() {
        let mut schema = json!({
            "children": [{ "type": "rwTextInput" }]
        });
        let registry = SchemaElementRegistry::core();

        let error = prepare_schema_identity(&mut schema, &registry).unwrap_err();
        assert!(error.to_string().contains("persistent native state"));
    }

    #[test]
    fn anonymous_bind_is_rejected() {
        let mut schema = json!({
            "children": [{ "type": "rFill", "bind": "$/data/x" }]
        });
        let registry = SchemaElementRegistry::core();

        let error = prepare_schema_identity(&mut schema, &registry).unwrap_err();
        assert!(error.to_string().contains("bind"));
    }

    #[test]
    fn anonymous_focusable_element_is_rejected() {
        let mut schema = json!({
            "children": [{ "type": "rFill", "focus": true }]
        });
        let registry = SchemaElementRegistry::core();

        let error = prepare_schema_identity(&mut schema, &registry).unwrap_err();
        assert!(error.to_string().contains("focusable element"));
    }

    #[test]
    fn anonymous_surface_owner_is_rejected() {
        let mut schema = json!({
            "children": [{
                "type": "rFill",
                "surfaces": { "popup": "floating" }
            }]
        });
        let registry = SchemaElementRegistry::core();

        let error = prepare_schema_identity(&mut schema, &registry).unwrap_err();
        assert!(error.to_string().contains("surface source"));
    }

    #[test]
    fn nodes_key_satisfies_ref_target_identity() {
        let mut schema = json!({
            "nodes": {
                "content": { "type": "rFill" }
            },
            "children": [{ "ref": "content" }]
        });
        let registry = SchemaElementRegistry::core();

        prepare_schema_identity(&mut schema, &registry).unwrap();
        assert_eq!(schema["nodes"]["content"]["id"], "content");
    }

    #[test]
    fn unknown_ref_target_is_rejected() {
        let mut schema = json!({ "children": [{ "ref": "missing" }] });
        let registry = SchemaElementRegistry::core();

        let error = prepare_schema_identity(&mut schema, &registry).unwrap_err();
        assert!(error.to_string().contains("Ref target `missing`"));
    }

    #[test]
    fn surface_source_requires_declared_id() {
        let mut schema = json!({
            "children": [{ "surface": "choice.popup" }]
        });
        let registry = SchemaElementRegistry::core();

        let error = prepare_schema_identity(&mut schema, &registry).unwrap_err();
        assert!(error.to_string().contains("surface source `choice`"));
    }

    #[test]
    fn document_root_layer_inline_element_receives_occurrence() {
        let mut schema = json!({
            "type": "yOverlay",
            "layers": [{
                "id": "body",
                "root": { "type": "rFill" }
            }]
        });
        let registry = SchemaElementRegistry::core();

        let index = prepare_schema_identity(&mut schema, &registry).unwrap();
        assert!(index.by_path("/layers/0/root").is_some());
    }

    #[test]
    fn explicit_element_action_target_must_exist() {
        let mut schema = json!({
            "actions": {
                "go": [{ "action": "focus", "target": "missing" }]
            }
        });
        let registry = SchemaElementRegistry::core();

        let error = prepare_schema_identity(&mut schema, &registry).unwrap_err();
        assert!(error.to_string().contains("action target `missing`"));
    }

    #[test]
    fn duplicate_logical_ids_are_rejected() {
        let mut schema = json!({
            "children": [
                { "type": "rFill", "id": "same" },
                { "type": "rFill", "id": "same" }
            ]
        });
        let registry = SchemaElementRegistry::core();

        let error = prepare_schema_identity(&mut schema, &registry).unwrap_err();
        assert!(error.to_string().contains("declared more than once"));
    }
}
