//! Universal registry-driven schema renderer.
//!
//! Schema element type resolution is owned exclusively by
//! [`SchemaElementRegistry`]. This module owns recursion, persistent native
//! state orchestration, structural Ref resolution, and relocated-child hooks.

use anyhow::{Context, Result, anyhow, bail};
use ratatui::{Frame, buffer::Buffer, layout::Rect, widgets::Paragraph};
use serde_json::Value;

use crate::registry::{
    NativeStateStore, RelocationContext, SchemaChildrenRenderer, SchemaElementRegistry,
};

/// Render a complete schema into a frame using the core registry.
pub fn render_schema_tui(frame: &mut Frame<'_>, area: Rect, schema: &Value) -> Result<()> {
    let registry = SchemaElementRegistry::core();
    let mut states = NativeStateStore::default();
    render_schema_tui_to_buffer_with_registry(
        area,
        frame.buffer_mut(),
        schema,
        &registry,
        &mut states,
    )
}

/// Render one schema node while resolving structural Refs against `root`.
pub fn render_schema_tui_with_root(
    frame: &mut Frame<'_>,
    area: Rect,
    node: &Value,
    root: &Value,
) -> Result<()> {
    let registry = SchemaElementRegistry::core();
    let mut states = NativeStateStore::default();
    render_schema_tui_to_buffer_with_root_and_registry(
        area,
        frame.buffer_mut(),
        node,
        root,
        &registry,
        &mut states,
    )
}

/// Render a complete schema into a raw buffer using the core registry.
pub fn render_schema_tui_to_buffer(area: Rect, buf: &mut Buffer, schema: &Value) -> Result<()> {
    let registry = SchemaElementRegistry::core();
    let mut states = NativeStateStore::default();
    render_schema_tui_to_buffer_with_registry(area, buf, schema, &registry, &mut states)
}

/// Render one schema node into a raw buffer while resolving Refs against `root`.
pub fn render_schema_tui_to_buffer_with_root(
    area: Rect,
    buf: &mut Buffer,
    node: &Value,
    root: &Value,
) -> Result<()> {
    let registry = SchemaElementRegistry::core();
    let mut states = NativeStateStore::default();
    render_schema_tui_to_buffer_with_root_and_registry(
        area,
        buf,
        node,
        root,
        &registry,
        &mut states,
    )
}

/// Render a complete schema using a caller-supplied registry and persistent
/// native-state store.
pub fn render_schema_tui_to_buffer_with_registry(
    area: Rect,
    buf: &mut Buffer,
    schema: &Value,
    registry: &SchemaElementRegistry,
    states: &mut NativeStateStore,
) -> Result<()> {
    RuntimeBufferRenderer {
        root: schema,
        registry,
        states,
    }
    .render_node(area, buf, schema)
}

/// Runtime-aware variant for one node with a separate Ref root.
pub fn render_schema_tui_to_buffer_with_root_and_registry(
    area: Rect,
    buf: &mut Buffer,
    node: &Value,
    root: &Value,
    registry: &SchemaElementRegistry,
    states: &mut NativeStateStore,
) -> Result<()> {
    RuntimeBufferRenderer {
        root,
        registry,
        states,
    }
    .render_node(area, buf, node)
}

struct RuntimeBufferRenderer<'a> {
    root: &'a Value,
    registry: &'a SchemaElementRegistry,
    states: &'a mut NativeStateStore,
}

impl RuntimeBufferRenderer<'_> {
    fn render_node(&mut self, area: Rect, buf: &mut Buffer, node: &Value) -> Result<()> {
        if node.is_null() {
            return Ok(());
        }

        if let Some(items) = node.as_array() {
            for item in items {
                self.render_node(area, buf, item)?;
            }
            return Ok(());
        }

        let obj = node
            .as_object()
            .ok_or_else(|| anyhow!("schema node must be an object, array, or null"))?;

        if is_structural_ref(obj, self.registry)? {
            return self.render_ref(area, buf, node);
        }

        let ty = node_type(obj)?;
        let registration = self
            .registry
            .resolve(ty)
            .ok_or_else(|| anyhow!("schema type `{ty}` is not registered"))?;

        if registration.capabilities().special_children_render {
            let id = node.get("id").and_then(Value::as_str).ok_or_else(|| {
                anyhow!("stateful relocated container `{ty}` requires stable `id`")
            })?;
            self.registry
                .ensure_native_state(ty, id, node, self.states)?;
            let (canonical, mut parent_state) = self
                .states
                .take_entry(id)
                .ok_or_else(|| anyhow!("missing native state for relocated container `{id}`"))?;
            let registry = self.registry.clone();
            let children = children_of(obj);
            let result = registry.render_special_children(
                ty,
                area,
                buf,
                node,
                children,
                parent_state.as_mut(),
                self,
            );
            self.states.restore_entry(id, canonical, parent_state);
            result?;
            return Ok(());
        }

        if registration.capabilities().children_layout {
            let children = children_of(obj);
            let areas = self
                .registry
                .layout_children_with_states(ty, area, buf, node, children, self.states)?
                .ok_or_else(|| {
                    anyhow!("registered container `{ty}` has no child-layout callback")
                })?;
            if areas.len() != children.len() {
                bail!(
                    "registered container `{ty}` produced {} child areas for {} children",
                    areas.len(),
                    children.len()
                );
            }
            for (child, child_area) in children.iter().zip(areas) {
                self.render_node(child_area, buf, child)?;
            }
            self.registry
                .render_children_after_with_states(ty, area, buf, node, self.states)?;
            return Ok(());
        }

        self.registry
            .render_value_to_buffer_with_states(area, buf, node, self.states)
            .with_context(|| format!("while registry-rendering `{ty}`"))
    }

    fn render_ref(&mut self, area: Rect, buf: &mut Buffer, node: &Value) -> Result<()> {
        let target = ref_target(node)?;
        let referenced = find_ref_node(self.root, target)
            .ok_or_else(|| anyhow!("schema Ref target `{target}` was not found"))?;
        self.render_node(area, buf, referenced)
    }

    fn relocate_tree(&mut self, node: &Value, relocation: RelocationContext) -> Result<()> {
        if let Some(items) = node.as_array() {
            for item in items {
                self.relocate_tree(item, relocation)?;
            }
            return Ok(());
        }
        let Some(obj) = node.as_object() else {
            return Ok(());
        };

        if is_structural_ref(obj, self.registry)? {
            let target = ref_target(node)?;
            if let Some(referenced) = find_ref_node(self.root, target) {
                return self.relocate_tree(referenced, relocation);
            }
            return Ok(());
        }

        let ty = node_type(obj)?;
        if let Some(id) = node.get("id").and_then(Value::as_str) {
            if let Some(registration) = self.registry.resolve(ty) {
                let caps = registration.capabilities();
                if caps.stateful && !caps.relocation {
                    bail!(
                        "registered stateful child `{id}` ({ty}) does not provide relocation capability"
                    );
                }
                if caps.stateful {
                    self.registry
                        .ensure_native_state(ty, id, node, self.states)?;
                }
                if let Some(state) = self.states.state_any_mut(id) {
                    self.registry.relocate_state(ty, state, relocation)?;
                }
            }
        }
        for child in children_of(obj) {
            self.relocate_tree(child, relocation)?;
        }
        Ok(())
    }

    fn validate_relocated_surfaces_tree(&mut self, node: &Value) -> Result<()> {
        if let Some(items) = node.as_array() {
            for item in items {
                self.validate_relocated_surfaces_tree(item)?;
            }
            return Ok(());
        }
        let Some(obj) = node.as_object() else {
            return Ok(());
        };

        if is_structural_ref(obj, self.registry)? {
            let target = ref_target(node)?;
            if let Some(referenced) = find_ref_node(self.root, target) {
                return self.validate_relocated_surfaces_tree(referenced);
            }
            return Ok(());
        }

        let ty = node_type(obj)?;
        if let Some(id) = node.get("id").and_then(Value::as_str) {
            if let Some(state) = self.states.state_any(id) {
                if self.registry.resolve(ty).is_some() {
                    self.registry
                        .validate_relocated_surfaces_for_state(ty, state)?;
                }
            }
        }
        for child in children_of(obj) {
            self.validate_relocated_surfaces_tree(child)?;
        }
        Ok(())
    }
}

impl SchemaChildrenRenderer for RuntimeBufferRenderer<'_> {
    fn render_child(&mut self, area: Rect, buf: &mut Buffer, child: &Value) -> Result<()> {
        self.render_node(area, buf, child)
    }

    fn relocate_child(&mut self, child: &Value, relocation: RelocationContext) -> Result<()> {
        self.relocate_tree(child, relocation)
    }

    fn validate_relocated_surfaces(&mut self, child: &Value) -> Result<()> {
        self.validate_relocated_surfaces_tree(child)
    }
}

/// Parse JSON and render it into a frame area.
pub fn render_schema_tui_str(frame: &mut Frame<'_>, area: Rect, schema: &str) -> Result<()> {
    let value: Value = serde_json::from_str(schema).context("invalid universal TUI schema JSON")?;
    render_schema_tui(frame, area, &value)
}

/// Parse JSON and render it into a raw buffer.
pub fn render_schema_tui_str_to_buffer(area: Rect, buf: &mut Buffer, schema: &str) -> Result<()> {
    let value: Value = serde_json::from_str(schema).context("invalid universal TUI schema JSON")?;
    render_schema_tui_to_buffer(area, buf, &value)
}

fn is_structural_ref(
    obj: &serde_json::Map<String, Value>,
    registry: &SchemaElementRegistry,
) -> Result<bool> {
    if obj.get("type").is_none() {
        return Ok(obj.get("ref").and_then(Value::as_str).is_some());
    }
    let ty = node_type(obj)?;
    Ok(registry.canonical_name(ty) == Some("TetelestuiRef"))
}

fn node_type(obj: &serde_json::Map<String, Value>) -> Result<&str> {
    obj.get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("schema node missing string `type`"))
}

fn children_of(obj: &serde_json::Map<String, Value>) -> &[Value] {
    obj.get("children")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn ref_target(node: &Value) -> Result<&str> {
    node.get("ref")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("schema Ref requires string `ref`"))
}

fn find_ref_node<'a>(root: &'a Value, id: &str) -> Option<&'a Value> {
    root.get("nodes")
        .and_then(Value::as_object)
        .and_then(|nodes| nodes.get(id))
        .or_else(|| find_node_by_id(root, id))
}

fn find_node_by_id<'a>(value: &'a Value, id: &str) -> Option<&'a Value> {
    match value {
        Value::Object(obj) => {
            if obj.get("id").and_then(Value::as_str) == Some(id) {
                return Some(value);
            }
            obj.values().find_map(|child| find_node_by_id(child, id))
        }
        Value::Array(items) => items.iter().find_map(|child| find_node_by_id(child, id)),
        _ => None,
    }
}

/// Small helper for examples that render errors through the same module.
pub fn render_error(frame: &mut Frame<'_>, area: Rect, err: impl std::fmt::Display) {
    frame.render_widget(Paragraph::new(format!("{err:#}")), area);
}

#[cfg(test)]
mod phase2_registry_tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    #[test]
    fn dynamic_registration_renders_unprefixed_user_type() {
        let mut registry = SchemaElementRegistry::core();
        let called = Arc::new(AtomicBool::new(false));
        let called_render = Arc::clone(&called);
        registry
            .register_stateless("Button", &[], false, move |_area, _buf, _node| {
                called_render.store(true, Ordering::SeqCst);
                Ok(())
            })
            .unwrap();

        let schema = serde_json::json!({"type":"Button","props":{}});
        let area = Rect::new(0, 0, 10, 1);
        let mut buf = Buffer::empty(area);
        let mut states = NativeStateStore::default();
        render_schema_tui_to_buffer_with_registry(area, &mut buf, &schema, &registry, &mut states)
            .unwrap();

        assert!(called.load(Ordering::SeqCst));
    }

    #[test]
    fn unregistered_short_builtin_name_is_not_guessed() {
        let registry = SchemaElementRegistry::core();
        let schema = serde_json::json!({"type":"Button","props":{}});
        let area = Rect::new(0, 0, 10, 1);
        let mut buf = Buffer::empty(area);
        let mut states = NativeStateStore::default();
        let err = render_schema_tui_to_buffer_with_registry(
            area,
            &mut buf,
            &schema,
            &registry,
            &mut states,
        )
        .unwrap_err();
        assert!(err.to_string().contains("not registered"));
    }
}
