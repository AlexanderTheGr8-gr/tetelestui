use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use ratatui::{
    buffer::Buffer,
    layout::{Constraint, Direction, Layout, Margin, Rect},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{
    core::RuntimeCore,
    event::{EventRoute, MouseEventKind, mouse_event_name},
    ids::{NodeId, id_of, type_of},
    layers::{LayerId, LayerStack},
    resolved::ResolvedSchemaTree,
};
use crate::registry::{
    NativeStateStore, RelocationContext, SchemaChildrenRenderer, SchemaElementRegistry,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MouseArea {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

impl MouseArea {
    pub fn contains(self, column: u16, row: u16) -> bool {
        column >= self.x
            && row >= self.y
            && column < self.x.saturating_add(self.width)
            && row < self.y.saturating_add(self.height)
    }

    pub fn local(self, column: u16, row: u16) -> (u16, u16) {
        (column.saturating_sub(self.x), row.saturating_sub(self.y))
    }

    pub fn from_rect(area: Rect) -> Self {
        Self {
            x: area.x,
            y: area.y,
            width: area.width,
            height: area.height,
        }
    }

    pub fn to_rect(self) -> Rect {
        Rect::new(self.x, self.y, self.width, self.height)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MouseHit {
    pub id: NodeId,
    pub type_name: Option<String>,
    pub path: String,
    pub area: MouseArea,
    pub layer: Option<LayerId>,
    #[serde(default)]
    pub surface: Option<String>,
    #[serde(default)]
    pub paint_order: usize,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub focusable: bool,
    pub z: usize,
    pub depth: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MouseRouteState {
    pub viewport: Option<MouseArea>,
    pub hits: Vec<MouseHit>,
    pub layer_areas: BTreeMap<LayerId, MouseArea>,
}

impl MouseRouteState {
    pub fn from_resolved(
        schema: &Value,
        viewport: Rect,
        layers: &LayerStack,
        resolved: &ResolvedSchemaTree,
        focus: &super::focus::FocusManager,
        elements: &SchemaElementRegistry,
        native_states: &mut NativeStateStore,
    ) -> Result<Self> {
        let mut state = Self {
            viewport: Some(MouseArea::from_rect(viewport)),
            hits: Vec::new(),
            layer_areas: BTreeMap::new(),
        };

        for layer in layers.visible_layers() {
            state
                .layer_areas
                .insert(layer.id.clone(), MouseArea::from_rect(viewport));
        }

        for (z, root) in resolved.roots().iter().enumerate() {
            if !root.layer_visible {
                continue;
            }
            let Some(occurrence) = root.occurrence else {
                continue;
            };
            let area = root
                .layer
                .as_ref()
                .and_then(|layer| state.layer_area(layer.as_str()))
                .unwrap_or(viewport);
            let Some(node) = resolved.materialize_visible_subtree(schema, occurrence)? else {
                continue;
            };
            // Use the real Layer order rather than the index among resolved
            // roots: hidden/rootless layers can occupy earlier paint passes.
            let layer_z = root
                .layer
                .as_ref()
                .and_then(|layer| layers.get(layer.as_str()))
                .map(|layer| layer.order)
                .unwrap_or(z);
            let mut context = WalkContext {
                resolved,
                focus,
                elements,
                native_states,
                current_layer: root.layer.clone(),
                z: layer_z,
            };
            visit_node(
                &node,
                area,
                root.placement_path.clone(),
                0,
                &mut context,
                &mut state.hits,
            )?;
        }

        state.hits.sort_by(|a, b| {
            a.z.cmp(&b.z)
                .then(a.depth.cmp(&b.depth))
                .then(
                    b.area
                        .width
                        .saturating_mul(b.area.height)
                        .cmp(&a.area.width.saturating_mul(a.area.height)),
                )
                .then(a.id.as_str().cmp(b.id.as_str()))
        });
        for (paint_order, hit) in state.hits.iter_mut().enumerate() {
            hit.paint_order = paint_order;
        }
        Ok(state)
    }

    pub fn append_surface_hit(&mut self, hit: MouseHit) {
        // Surfaces paint after the ordinary content *of their own layer*,
        // not after the content of every higher layer. Keep previously
        // appended same-layer surfaces in their upstream paint order.
        let index = self
            .hits
            .iter()
            .rposition(|existing| existing.z <= hit.z)
            .map(|index| index + 1)
            .unwrap_or(0);
        self.hits.insert(index, hit);
        for (paint_order, hit) in self.hits.iter_mut().enumerate().skip(index) {
            hit.paint_order = paint_order;
        }
    }

    pub fn hit_at(&self, column: u16, row: u16) -> Option<&MouseHit> {
        self.hits
            .iter()
            .rev()
            .find(|hit| hit.enabled && hit.area.contains(column, row))
    }

    pub fn focusable_hit_at(&self, column: u16, row: u16) -> Option<&MouseHit> {
        self.hits
            .iter()
            .rev()
            .find(|hit| hit.enabled && hit.focusable && hit.area.contains(column, row))
    }

    pub fn layer_area(&self, layer: impl AsRef<str>) -> Option<Rect> {
        let layer = layer.as_ref();
        self.layer_areas
            .iter()
            .find(|(id, _)| id.as_str() == layer)
            .map(|(_, area)| area.to_rect())
    }
}

// A surface is painted in its *destination* Layer, while its native state
// and resolved placement belong to its source widget. Those Layer IDs can
// legitimately differ; validate the destination against the active surface
// routing table, not against the source widget's placement Layer.
fn live_mouse_hit(
    runtime: &RuntimeCore,
    hit: &MouseHit,
    active_surface_keys: Option<&BTreeSet<(String, String, String)>>,
) -> bool {
    if !hit.enabled {
        return false;
    }
    if hit
        .layer
        .as_ref()
        .is_some_and(|layer| !runtime.layers.is_visible(layer.as_str()))
    {
        return false;
    }
    let Some(node) = runtime.resolved.by_id(hit.id.as_str()) else {
        return false;
    };
    if !node.effective_visible
        || !node.effective_enabled
        || (!hit.path.is_empty() && hit.path != node.placement_path)
    {
        return false;
    }
    if let Some(surface_name) = hit.surface.as_deref() {
        let Some(layer_name) = hit.layer.as_ref().map(LayerId::as_str) else {
            return false;
        };
        active_surface_keys.is_some_and(|keys| {
            keys.contains(&(
                hit.id.as_str().to_owned(),
                surface_name.to_owned(),
                layer_name.to_owned(),
            ))
        })
    } else {
        // A normal widget hit must still be in the widget's own Layer.
        hit.layer.is_none() || hit.layer.as_ref() == node.layer.as_ref()
    }
}

pub fn route_mouse_event(
    runtime: &mut RuntimeCore,
    kind: MouseEventKind,
    column: u16,
    row: u16,
    raw_payload: Value,
) -> Vec<EventRoute> {
    // A popup's source can remain visible after the popup closes. Geometry
    // from the previous frame is not enough to prove the surface is still
    // active, so validate secondary-surface hits against live native state.
    let active_surface_keys: Option<BTreeSet<(String, String, String)>> =
        if runtime.mouse.hits.iter().any(|hit| hit.surface.is_some()) {
            let active = runtime
                .resolved_schema()
                .and_then(|schema| runtime.active_surfaces(&schema));
            match active {
                Ok(surfaces) => Some(
                    surfaces
                        .into_iter()
                        .filter(|surface| runtime.layers.is_visible(surface.layer.as_str()))
                        .map(|surface| {
                            (
                                surface.source.as_str().to_owned(),
                                surface.name,
                                surface.layer.as_str().to_owned(),
                            )
                        })
                        .collect(),
                ),
                Err(error) => {
                    runtime.state.push_event(json!({
                        "error": format!("mouse active surface lookup failed: {error}")
                    }));
                    // Fail closed: absent/invalid surface routing must not let a
                    // pointer event pass through a potentially visible overlay.
                    return vec![EventRoute {
                        target: None,
                        layer: None,
                        handled_by_runtime: true,
                        phase: super::event::EventPhase::Raw,
                        name: Some(mouse_event_name(&kind).to_string()),
                        payload: json!({"column": column, "row": row, "surface_error": true}),
                    }];
                }
            }
        } else {
            None
        };

    // Hit-test final paint order once. A non-focusable topmost element still
    // receives mouse events and must not pass input/focus to an obscured widget.
    let hit = runtime
        .mouse
        .hits
        .iter()
        .rev()
        .find(|hit| {
            hit.area.contains(column, row)
                && live_mouse_hit(runtime, hit, active_surface_keys.as_ref())
        })
        .cloned();

    if matches!(kind, MouseEventKind::Down) && !runtime.event_default_prevented() {
        if let Some(hit) = hit.as_ref().filter(|hit| hit.focusable) {
            let _ =
                runtime.request_focus(super::focus::FocusRequest::Direct(hit.id.clone()), "mouse");
        }
    }

    let target = hit
        .as_ref()
        .map(|hit| hit.id.clone())
        .or_else(|| runtime.focus.current().cloned());
    let layer = hit
        .as_ref()
        .and_then(|hit| hit.layer.clone())
        .or_else(|| runtime.layers.top_visible().map(|layer| layer.id.clone()));

    let mut payload = match hit.as_ref() {
        Some(hit) => {
            let (local_x, local_y) = hit.area.local(column, row);
            json!({
                "kind": mouse_event_name(&kind),
                "column": column,
                "row": row,
                "local_x": local_x,
                "local_y": local_y,
                "area": hit.area,
                "target": hit.id.as_str(),
                "type": hit.type_name.as_deref(),
                "path": hit.path.as_str(),
                "layer": hit.layer.as_ref().map(|layer| layer.as_str()),
                "surface": hit.surface.as_deref()
            })
        }
        None => json!({
            "kind": mouse_event_name(&kind),
            "column": column,
            "row": row,
            "outside": true
        }),
    };

    if let (Some(payload_obj), Some(raw_obj)) = (payload.as_object_mut(), raw_payload.as_object()) {
        for key in ["button", "modifiers"] {
            if let Some(value) = raw_obj.get(key) {
                payload_obj.insert(key.to_string(), value.clone());
            }
        }
    }

    vec![EventRoute {
        target,
        layer,
        handled_by_runtime: false,
        phase: super::event::EventPhase::Raw,
        name: Some(mouse_event_name(&kind).to_string()),
        payload,
    }]
}

pub fn layer_area(layout: &Value, viewport: Rect) -> Rect {
    if layout.is_null() || layout == &Value::Bool(true) {
        return viewport;
    }

    if let Some(obj) = layout.as_object() {
        if let Some(area) = obj
            .get("area")
            .or_else(|| obj.get("rect"))
            .and_then(Value::as_object)
        {
            return Rect::new(
                u16_field(area, "x", viewport.x),
                u16_field(area, "y", viewport.y),
                u16_field(area, "width", viewport.width),
                u16_field(area, "height", viewport.height),
            );
        }

        if let Some(centered) = obj
            .get("centered")
            .or_else(|| obj.get("center"))
            .and_then(Value::as_object)
        {
            let percent_x = u16_field(centered, "percent_x", 64).min(100);
            let percent_y = u16_field(centered, "percent_y", 45).min(100);
            return centered_rect(percent_x, percent_y, viewport);
        }

        if obj.contains_key("percent_x") || obj.contains_key("percent_y") {
            return centered_rect(
                u16_field(obj, "percent_x", 64).min(100),
                u16_field(obj, "percent_y", 45).min(100),
                viewport,
            );
        }

        if let Some(inset) = obj
            .get("inset")
            .or_else(|| obj.get("margin"))
            .and_then(Value::as_u64)
        {
            let inset = inset.min(u16::MAX as u64) as u16;
            return viewport.inner(Margin {
                vertical: inset,
                horizontal: inset,
            });
        }
    }

    viewport
}

fn default_true() -> bool {
    true
}

struct WalkContext<'a> {
    resolved: &'a ResolvedSchemaTree,
    focus: &'a super::focus::FocusManager,
    elements: &'a SchemaElementRegistry,
    native_states: &'a mut NativeStateStore,
    current_layer: Option<LayerId>,
    z: usize,
}

fn visit_node(
    node: &Value,
    area: Rect,
    path: String,
    depth: usize,
    context: &mut WalkContext<'_>,
    hits: &mut Vec<MouseHit>,
) -> Result<()> {
    let Some(obj) = node.as_object() else {
        if let Some(items) = node.as_array() {
            for (i, item) in items.iter().enumerate() {
                visit_node(
                    item,
                    area,
                    format_pointer(&path, i.to_string()),
                    depth + 1,
                    context,
                    hits,
                )?;
            }
        }
        return Ok(());
    };

    let explicit_type = obj.get("type").and_then(Value::as_str);
    let ty = explicit_type.unwrap_or_default();
    let mut layer = context.current_layer.clone();

    // Ref nodes are expected to have been materialized by ResolvedSchemaTree.
    // Registry canonicalization is the sole type authority here; mouse routing
    // must not maintain its own Ref/alias spellings.
    if explicit_type.is_some() && context.elements.canonical_name(ty) == Some("TetelestuiRef") {
        return Ok(());
    }

    if let Some(id) = id_of(node) {
        let resolved_node = context.resolved.by_id(id.as_str());
        if let Some(resolved_node) = resolved_node {
            layer = resolved_node.layer.clone();
        }
        let focusable = context.focus.is_focus_candidate(&id);
        hits.push(MouseHit {
            id,
            type_name: type_of(node),
            path: resolved_node
                .map(|resolved_node| resolved_node.placement_path.clone())
                .unwrap_or_else(|| {
                    if path.is_empty() {
                        "/".to_string()
                    } else {
                        path.clone()
                    }
                }),
            area: MouseArea::from_rect(area),
            layer: layer.clone(),
            surface: None,
            paint_order: 0,
            enabled: resolved_node
                .map(|resolved_node| resolved_node.effective_enabled)
                .unwrap_or(true),
            focusable,
            z: context.z,
            depth,
        });
    }

    let previous_layer = context.current_layer.clone();
    context.current_layer = layer;

    let children = children_of(obj);
    if !children.is_empty() {
        if let Some(registration) = context.elements.resolve(ty) {
            let capabilities = registration.capabilities();
            if capabilities.special_children_render {
                let id = node.get("id").and_then(Value::as_str).ok_or_else(|| {
                    anyhow::anyhow!("stateful relocated container `{ty}` requires stable `id`")
                })?;
                context
                    .elements
                    .ensure_native_state(ty, id, node, context.native_states)?;
                let (canonical, mut parent_state) =
                    context.native_states.take_entry(id).ok_or_else(|| {
                        anyhow::anyhow!("missing native state for relocated container `{id}`")
                    })?;
                let registry = context.elements.clone();
                let mut scratch = Buffer::empty(area);
                let result = {
                    let mut renderer = MouseSpecialChildrenRenderer {
                        context,
                        hits,
                        children,
                        parent_path: path.clone(),
                        parent_depth: depth,
                        ranges: BTreeMap::new(),
                    };
                    registry.render_special_children(
                        ty,
                        area,
                        &mut scratch,
                        node,
                        children,
                        parent_state.as_mut(),
                        &mut renderer,
                    )
                };
                context
                    .native_states
                    .restore_entry(id, canonical, parent_state);
                result?;
                context.current_layer = previous_layer;
                return Ok(());
            }
        }
    }

    // Registered containers are authoritative for child geometry. Use the
    // exact same registry callback family as the universal renderer, including
    // persistent native state for upstream stateful containers.
    if !children.is_empty() {
        if let Some(registration) = context.elements.resolve(ty) {
            let capabilities = registration.capabilities();
            if capabilities.children_layout {
                let mut scratch = Buffer::empty(area);
                let areas = if capabilities.stateful {
                    context.elements.layout_children_with_states(
                        ty,
                        area,
                        &mut scratch,
                        node,
                        children,
                        context.native_states,
                    )?
                } else {
                    context
                        .elements
                        .layout_children(ty, area, &mut scratch, node, children)?
                };
                if let Some(areas) = areas {
                    for (i, child) in children.iter().enumerate() {
                        let child_area = areas.get(i).copied().unwrap_or(area);
                        visit_node(
                            child,
                            child_area,
                            format_pointer(&format_pointer(&path, "children"), i.to_string()),
                            depth + 1,
                            context,
                            hits,
                        )?;
                    }
                    context.current_layer = previous_layer;
                    return Ok(());
                }
            }
        }
    }

    // An untyped object is Tetelestui structural/document glue rather than a
    // schema element registration. Its children share the same area. Typed
    // containers must declare their geometry through the registry callbacks
    // above; unknown type names are deliberately not guessed here.
    if explicit_type.is_none() {
        visit_children(obj, area, path, depth, context, hits)?;
    }

    context.current_layer = previous_layer;
    Ok(())
}

fn visit_children(
    obj: &serde_json::Map<String, Value>,
    area: Rect,
    path: String,
    depth: usize,
    context: &mut WalkContext<'_>,
    hits: &mut Vec<MouseHit>,
) -> Result<()> {
    for (i, child) in children_of(obj).iter().enumerate() {
        visit_node(
            child,
            area,
            format_pointer(&format_pointer(&path, "children"), i.to_string()),
            depth + 1,
            context,
            hits,
        )?;
    }
    Ok(())
}

struct MouseSpecialChildrenRenderer<'a, 'ctx> {
    context: &'a mut WalkContext<'ctx>,
    hits: &'a mut Vec<MouseHit>,
    children: &'a [Value],
    parent_path: String,
    parent_depth: usize,
    ranges: BTreeMap<usize, (usize, usize)>,
}

impl MouseSpecialChildrenRenderer<'_, '_> {
    fn child_index(&self, child: &Value) -> Option<usize> {
        self.children
            .iter()
            .position(|candidate| std::ptr::eq(candidate, child))
            .or_else(|| {
                self.children
                    .iter()
                    .position(|candidate| candidate == child)
            })
    }
}

impl SchemaChildrenRenderer for MouseSpecialChildrenRenderer<'_, '_> {
    fn render_child(&mut self, area: Rect, _buf: &mut Buffer, child: &Value) -> Result<()> {
        let index = self.child_index(child).unwrap_or(0);
        let start = self.hits.len();
        visit_node(
            child,
            area,
            format_pointer(
                &format_pointer(&self.parent_path, "children"),
                index.to_string(),
            ),
            self.parent_depth + 1,
            self.context,
            self.hits,
        )?;
        self.ranges.insert(index, (start, self.hits.len()));
        Ok(())
    }

    fn relocate_child(&mut self, child: &Value, relocation: RelocationContext) -> Result<()> {
        let Some(index) = self.child_index(child) else {
            return Ok(());
        };
        let Some((start, end)) = self.ranges.get(&index).copied() else {
            return Ok(());
        };
        for hit in &mut self.hits[start..end] {
            hit.area = relocated_mouse_area(hit.area, relocation);
        }
        Ok(())
    }

    fn validate_relocated_surfaces(&mut self, _child: &Value) -> Result<()> {
        Ok(())
    }
}

fn relocated_mouse_area(area: MouseArea, relocation: RelocationContext) -> MouseArea {
    if !relocation.visible {
        return MouseArea::default();
    }
    let area = area.to_rect();
    let shifted = Rect::new(
        area.x.saturating_add_signed(relocation.shift.0),
        area.y.saturating_add_signed(relocation.shift.1),
        area.width,
        area.height,
    );
    MouseArea::from_rect(shifted.intersection(relocation.clip))
}

fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(area);

    let horizontal = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vertical[1]);

    horizontal[1]
}

fn children_of(obj: &serde_json::Map<String, Value>) -> &[Value] {
    obj.get("children")
        .or_else(|| obj.get("items"))
        .or_else(|| obj.get("body"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn u16_field(obj: &serde_json::Map<String, Value>, name: &str, default: u16) -> u16 {
    obj.get(name)
        .and_then(Value::as_u64)
        .map(|n| n.min(u16::MAX as u64) as u16)
        .unwrap_or(default)
}

fn format_pointer(parent: &str, segment: impl AsRef<str>) -> String {
    let segment = segment.as_ref();
    if parent.is_empty() || parent == "/" {
        format!("/{segment}")
    } else {
        format!("{parent}/{segment}")
    }
}

#[cfg(test)]
mod tests {
    use ratatui::layout::Rect;
    use serde_json::json;

    use crate::runtime::RuntimeCore;

    use super::*;

    #[test]
    fn mouse_hit_uses_resolved_ref_placement_path_and_layer() {
        let schema = json!({
            "layers": [{ "id": "body", "root": "parent" }],
            "nodes": {
                "child": { "type": "rFill" },
                "parent": {
                    "type": "yOverlay",
                    "children": [{ "ref": "child" }]
                }
            }
        });

        let mut runtime = RuntimeCore::new(schema).unwrap();
        let effective = runtime.resolved_schema().unwrap();
        let mouse = MouseRouteState::from_resolved(
            &effective,
            Rect::new(0, 0, 80, 24),
            &runtime.layers,
            &runtime.resolved,
            &runtime.focus,
            &runtime.elements,
            &mut runtime.native_states,
        )
        .unwrap();
        let child = mouse
            .hits
            .iter()
            .find(|hit| hit.id.as_str() == "child")
            .unwrap();

        assert!(child.path.contains("/children/0"));
        assert!(!child.path.starts_with("/nodes/child"));
        assert_eq!(child.layer.as_ref().map(LayerId::as_str), Some("body"));
    }
}

#[cfg(test)]
mod capture_focus_tests {
    use super::*;

    #[test]
    fn prevent_default_blocks_mouse_down_focus_but_not_hit_routing() {
        let mut runtime = RuntimeCore::new(json!({
            "id":"button",
            "type":"rwButton",
            "props":{"text":"Press"}
        }))
        .unwrap();
        runtime.execute_action(&json!("blur"));
        runtime.mouse.hits.push(MouseHit {
            id: NodeId::from("button"),
            type_name: Some("rwButton".into()),
            path: runtime
                .resolved
                .by_id("button")
                .unwrap()
                .placement_path
                .clone(),
            area: MouseArea {
                x: 0,
                y: 0,
                width: 10,
                height: 3,
            },
            layer: None,
            surface: None,
            paint_order: 0,
            enabled: true,
            focusable: true,
            z: 0,
            depth: 0,
        });

        runtime.begin_event_control();
        runtime.prevent_event_default();
        let routed = route_mouse_event(&mut runtime, MouseEventKind::Down, 1, 1, json!({}));
        assert_eq!(
            routed[0].target.as_ref().map(NodeId::as_str),
            Some("button")
        );
        assert!(runtime.focus.current().is_none());

        runtime.begin_event_control();
        route_mouse_event(&mut runtime, MouseEventKind::Down, 1, 1, json!({}));
        assert_eq!(runtime.focus.current().map(NodeId::as_str), Some("button"));
    }
}

#[cfg(test)]
mod phase19g_batch6_mouse_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn top_nonfocusable_hit_receives_mouse_instead_of_obscured_focusable_hit() {
        let mut runtime = RuntimeCore::new(json!({
            "state": {"data": {}},
            "layers": [{"id":"body","root":"under"}],
            "nodes": {
                "under": {"type":"yOverlay","children":[{"ref":"top"}]},
                "top": {"type":"rFill"}
            }
        }))
        .unwrap();
        let under = MouseHit {
            id: NodeId::from("under"),
            type_name: None,
            path: String::new(),
            area: MouseArea {
                x: 0,
                y: 0,
                width: 20,
                height: 10,
            },
            layer: Some(LayerId::from("body")),
            surface: None,
            paint_order: 0,
            enabled: true,
            focusable: true,
            z: 0,
            depth: 0,
        };
        let top = MouseHit {
            id: NodeId::from("top"),
            paint_order: 1,
            focusable: false,
            z: 1,
            ..under.clone()
        };
        runtime.mouse.hits = vec![under, top];

        let routes = route_mouse_event(
            &mut runtime,
            MouseEventKind::Down,
            5,
            5,
            json!({"button":"left"}),
        );
        assert_eq!(routes[0].target.as_ref().map(NodeId::as_str), Some("top"));
        assert_eq!(routes[0].payload.get("target"), Some(&json!("top")));
    }
}

#[cfg(test)]
mod phase19g_batch7_mouse_tests {
    use super::*;
    use serde_json::json;

    fn hit(id: &str, z: usize, layer: &str) -> MouseHit {
        MouseHit {
            id: NodeId::from(id),
            type_name: None,
            path: String::new(),
            area: MouseArea {
                x: 0,
                y: 0,
                width: 20,
                height: 10,
            },
            layer: Some(LayerId::from(layer)),
            surface: None,
            paint_order: 0,
            enabled: true,
            focusable: false,
            z,
            depth: 0,
        }
    }

    #[test]
    fn surface_hit_stays_below_higher_layer_main_content() {
        let mut mouse = MouseRouteState::default();
        mouse.hits = vec![hit("lower_main", 0, "lower"), hit("upper_main", 2, "upper")];
        mouse.hits[1].paint_order = 1;
        let mut popup = hit("lower_popup", 0, "lower");
        popup.surface = Some("popup".to_string());
        mouse.append_surface_hit(popup);
        assert_eq!(
            mouse
                .hits
                .iter()
                .map(|hit| hit.id.as_str())
                .collect::<Vec<_>>(),
            vec!["lower_main", "lower_popup", "upper_main"]
        );
        assert_eq!(mouse.hit_at(1, 1).unwrap().id.as_str(), "upper_main");
        assert_eq!(
            mouse
                .hits
                .iter()
                .map(|hit| hit.paint_order)
                .collect::<Vec<_>>(),
            vec![0, 1, 2]
        );
    }

    #[test]
    fn surfaces_in_one_layer_remain_in_paint_order() {
        let mut mouse = MouseRouteState::default();
        mouse.hits = vec![hit("main", 0, "popup")];
        mouse.append_surface_hit(hit("first", 0, "popup"));
        mouse.append_surface_hit(hit("second", 0, "popup"));
        assert_eq!(mouse.hit_at(1, 1).unwrap().id.as_str(), "second");
    }

    #[test]
    fn hiding_layer_rejects_previous_frame_mouse_geometry() {
        let mut runtime = RuntimeCore::new(json!({
            "state": {"data": {"show": true}},
            "layers": [{"id":"body", "visible":"$/data/show", "root":"target"}],
            "nodes": {"target":{"type":"rFill"}}
        }))
        .unwrap();
        runtime.mouse.hits.push(hit("target", 0, "body"));
        assert_eq!(
            route_mouse_event(&mut runtime, MouseEventKind::Down, 1, 1, json!({}))[0]
                .payload
                .get("target"),
            Some(&json!("target"))
        );

        runtime.state.set("$/data/show", json!(false));
        runtime.sync_layer_visibility();
        assert!(!runtime.layers.is_visible("body"));
        let routes = route_mouse_event(&mut runtime, MouseEventKind::Down, 1, 1, json!({}));
        assert_eq!(routes[0].payload.get("outside"), Some(&json!(true)));
    }

    #[test]
    fn removed_source_cannot_receive_cached_mouse_hit() {
        let mut runtime = RuntimeCore::new(json!({
            "state": {"data": {"swapped": false}},
            "layers": [{"id":"body", "root": {"$if":["$/data/swapped","new","old"]}}],
            "nodes": {"old":{"type":"rFill"}, "new":{"type":"rFill"}}
        }))
        .unwrap();
        runtime.mouse.hits.push(hit("old", 0, "body"));
        runtime.state.set("$/data/swapped", json!(true));
        runtime.rebuild().unwrap();
        assert!(!runtime.resolved.contains_id("old"));
        let routes = route_mouse_event(&mut runtime, MouseEventKind::Down, 1, 1, json!({}));
        assert_eq!(routes[0].payload.get("outside"), Some(&json!(true)));
    }

    #[test]
    fn stale_placement_path_cannot_route_mouse_to_relocated_element() {
        let mut runtime = RuntimeCore::new(json!({
            "layers": [{"id":"body","root":"target"}],
            "nodes": {"target":{"type":"rFill"}}
        }))
        .unwrap();
        let mut stale = hit("target", 0, "body");
        stale.path = "/obsolete/placement".to_string();
        runtime.mouse.hits.push(stale);
        let routes = route_mouse_event(&mut runtime, MouseEventKind::Down, 1, 1, json!({}));
        assert_eq!(routes[0].payload.get("outside"), Some(&json!(true)));
    }
}

#[cfg(test)]
mod phase19g_batch8_live_surface_hit_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn previous_frame_surface_hit_does_not_steal_click_after_deactivation() {
        let mut runtime = RuntimeCore::new(json!({
            "layers": [{"id":"body", "root":"under"}],
            "nodes": {
                "under": {"type":"yOverlay", "children":[{"ref":"top"}]},
                "top": {"type":"rFill"}
            }
        }))
        .unwrap();
        let area = MouseArea {
            x: 0,
            y: 0,
            width: 20,
            height: 10,
        };
        let hit = |id: &str, surface: Option<&str>, paint_order: usize| MouseHit {
            id: NodeId::from(id),
            type_name: Some("rFill".into()),
            path: runtime.resolved.by_id(id).unwrap().placement_path.clone(),
            area,
            layer: Some(LayerId::from("body")),
            surface: surface.map(str::to_owned),
            paint_order,
            enabled: true,
            focusable: false,
            z: 0,
            depth: 0,
        };
        // The source still exists and is visible, but has no active popup.
        let under = hit("under", None, 0);
        let popup = hit("top", Some("popup"), 1);
        runtime.mouse.hits = vec![under, popup];
        let routes = route_mouse_event(&mut runtime, MouseEventKind::Down, 4, 4, json!({}));
        assert_eq!(routes[0].target.as_ref().map(NodeId::as_str), Some("under"));
    }
}

#[cfg(test)]
mod phase19g_batch9_surface_hit_tests {
    use super::*;
    use serde_json::json;

    fn runtime() -> RuntimeCore {
        RuntimeCore::new(json!({
            "layers": [
                {"id": "body", "root": "source"},
                {"id": "popup", "root": false}
            ],
            "nodes": {"source": {"type": "rFill"}}
        }))
        .unwrap()
    }

    fn hit(runtime: &RuntimeCore, layer: &str, surface: Option<&str>) -> MouseHit {
        MouseHit {
            id: NodeId::from("source"),
            type_name: Some("rFill".to_string()),
            path: runtime
                .resolved
                .by_id("source")
                .unwrap()
                .placement_path
                .clone(),
            area: MouseArea {
                x: 0,
                y: 0,
                width: 20,
                height: 10,
            },
            layer: Some(LayerId::from(layer)),
            surface: surface.map(str::to_owned),
            paint_order: 0,
            enabled: true,
            focusable: false,
            z: 0,
            depth: 0,
        }
    }

    #[test]
    fn surface_hit_can_live_in_a_different_layer_from_its_source() {
        let runtime = runtime();
        let keys = BTreeSet::from([(
            "source".to_string(),
            "popup".to_string(),
            "popup".to_string(),
        )]);
        assert!(live_mouse_hit(
            &runtime,
            &hit(&runtime, "popup", Some("popup")),
            Some(&keys),
        ));
        // A normal hit still belongs to its source widget's layer.
        assert!(!live_mouse_hit(
            &runtime,
            &hit(&runtime, "popup", None),
            Some(&keys),
        ));
    }

    #[test]
    fn removed_or_moved_surface_destination_invalidates_cached_hit() {
        let runtime = runtime();
        let popup_hit = hit(&runtime, "popup", Some("popup"));
        let absent = BTreeSet::new();
        assert!(!live_mouse_hit(&runtime, &popup_hit, Some(&absent)));
        let moved = BTreeSet::from([(
            "source".to_string(),
            "popup".to_string(),
            "body".to_string(),
        )]);
        assert!(!live_mouse_hit(&runtime, &popup_hit, Some(&moved)));
    }

    #[test]
    fn destination_layer_visibility_is_checked_independently_of_source() {
        let mut runtime = runtime();
        let keys = BTreeSet::from([(
            "source".to_string(),
            "popup".to_string(),
            "popup".to_string(),
        )]);
        let popup_hit = hit(&runtime, "popup", Some("popup"));
        assert!(live_mouse_hit(&runtime, &popup_hit, Some(&keys)));
        runtime.layers.set_visible("popup", false);
        assert!(!live_mouse_hit(&runtime, &popup_hit, Some(&keys)));
    }
}
