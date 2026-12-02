use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::registry::SchemaElementRegistry;

use super::{ids::NodeId, resolved::ResolvedSchemaTree, state::RuntimeState};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValueBinding {
    pub node: NodeId,
    pub path: String,
    pub prop: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BindingSet {
    values: Vec<ValueBinding>,
}

impl BindingSet {
    pub fn from_schema(schema: &Value) -> Self {
        let mut bindings = Self::default();
        visit(schema, &mut bindings);
        bindings
    }

    /// Build bindings from active resolved occurrences only. Definitions that
    /// are not materialized in the current breakpoint/layer structure do not
    /// participate in runtime dispatch.
    pub fn from_resolved(
        schema: &Value,
        resolved: &ResolvedSchemaTree,
        state: &RuntimeState,
        elements: &SchemaElementRegistry,
    ) -> Self {
        let mut bindings = Self::default();
        for node in resolved.nodes() {
            if !node.structurally_active {
                continue;
            }
            let Some(id) = node.id.as_ref() else {
                continue;
            };
            let Some(obj) = resolved
                .source_value(schema, node.occurrence)
                .and_then(Value::as_object)
            else {
                continue;
            };

            let explicit = obj.get("bind").and_then(Value::as_str).map(str::to_string);
            let implicit = if explicit.is_none()
                && node
                    .type_name
                    .as_deref()
                    .is_some_and(|ty| elements.is_bindable(ty))
            {
                let path = format!("$/data/{}", id.as_str());
                state.get(&path).map(|_| path)
            } else {
                None
            };
            let Some(path) = explicit.or(implicit) else {
                continue;
            };

            bindings.values.push(ValueBinding {
                node: id.clone(),
                path,
                prop: obj
                    .get("bind_prop")
                    .or_else(|| obj.get("bindProp"))
                    .and_then(Value::as_str)
                    .map(str::to_string),
            });
        }
        bindings
    }

    pub fn values(&self) -> &[ValueBinding] {
        &self.values
    }

    pub fn binding_for(&self, node: impl AsRef<str>) -> Option<&ValueBinding> {
        let node = node.as_ref();
        self.values
            .iter()
            .find(|binding| binding.node.as_str() == node)
    }

    pub fn apply_state_to_schema(&self, schema: &Value, state: &RuntimeState) -> Value {
        let mut out = schema.clone();
        apply_bindings(&mut out, self, state);
        out
    }

    /// Apply active bindings by resolved source path instead of recursively
    /// rediscovering IDs throughout definitions and inactive alternatives.
    pub fn apply_state_to_resolved_schema(
        &self,
        schema: &Value,
        state: &RuntimeState,
        resolved: &ResolvedSchemaTree,
    ) -> Value {
        let mut out = schema.clone();

        for binding in &self.values {
            let Some(node) = resolved.by_id(binding.node.as_str()) else {
                continue;
            };
            let Some(bound) = state.get(&binding.path).cloned() else {
                continue;
            };
            let Some(value) = value_at_path_mut(&mut out, &node.source_path) else {
                continue;
            };
            let Some(obj) = value.as_object_mut() else {
                continue;
            };
            apply_binding_value(obj, binding, bound);
        }

        out
    }

    pub fn write_value(
        &self,
        state: &mut RuntimeState,
        node: impl AsRef<str>,
        value: Value,
    ) -> bool {
        self.try_write_value(state, node, value).unwrap_or(false)
    }

    pub fn try_write_value(
        &self,
        state: &mut RuntimeState,
        node: impl AsRef<str>,
        value: Value,
    ) -> Result<bool, String> {
        let Some(binding) = self.binding_for(node) else {
            return Ok(false);
        };
        state.set_from_schema(&binding.path, value)
    }
}

fn visit(value: &Value, bindings: &mut BindingSet) {
    let Some(obj) = value.as_object() else {
        if let Some(items) = value.as_array() {
            for item in items {
                visit(item, bindings);
            }
        }
        return;
    };

    if let (Some(id), Some(path)) = (
        obj.get("id").and_then(Value::as_str),
        obj.get("bind").and_then(Value::as_str),
    ) {
        bindings.values.push(ValueBinding {
            node: NodeId::from(id),
            path: path.to_string(),
            prop: obj
                .get("bind_prop")
                .or_else(|| obj.get("bindProp"))
                .and_then(Value::as_str)
                .map(str::to_string),
        });
    }

    for key in ["children", "root", "layouts"] {
        if let Some(child) = obj.get(key) {
            visit(child, bindings);
        }
    }

    if let Some(nodes) = obj.get("nodes").and_then(Value::as_object) {
        for node in nodes.values() {
            visit(node, bindings);
        }
    }
}

fn apply_bindings(value: &mut Value, bindings: &BindingSet, state: &RuntimeState) {
    match value {
        Value::Object(obj) => {
            if let Some(id) = obj.get("id").and_then(Value::as_str).map(str::to_string) {
                if let Some(binding) = bindings.binding_for(&id) {
                    if let Some(bound) = state.get(&binding.path).cloned() {
                        apply_binding_value(obj, binding, bound);
                    }
                }
            }

            for key in ["children", "root", "layouts"] {
                if let Some(child) = obj.get_mut(key) {
                    apply_bindings(child, bindings, state);
                }
            }

            if let Some(nodes) = obj.get_mut("nodes").and_then(Value::as_object_mut) {
                for node in nodes.values_mut() {
                    apply_bindings(node, bindings, state);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                apply_bindings(item, bindings, state);
            }
        }
        _ => {}
    }
}

fn value_at_path_mut<'a>(schema: &'a mut Value, path: &str) -> Option<&'a mut Value> {
    if path.is_empty() || path == "/" {
        Some(schema)
    } else {
        schema.pointer_mut(path)
    }
}

fn apply_binding_value(node: &mut Map<String, Value>, binding: &ValueBinding, value: Value) {
    if binding.prop.is_none() {
        if let Some(field) = infer_state_field(node) {
            let state = node
                .entry("state".to_string())
                .or_insert_with(|| Value::Object(Map::new()));

            if !state.is_object() {
                *state = Value::Object(Map::new());
            }

            if let Some(state) = state.as_object_mut() {
                state.insert(field.to_string(), value);
                return;
            }
        }
    }

    let prop = binding.prop.clone().unwrap_or_else(|| infer_prop(node));
    let props = node
        .entry("props".to_string())
        .or_insert_with(|| Value::Object(Map::new()));

    if !props.is_object() {
        *props = Value::Object(Map::new());
    }

    if let Some(props) = props.as_object_mut() {
        props.insert(prop, value);
    }
}

fn infer_state_field(node: &Map<String, Value>) -> Option<&'static str> {
    let type_name = normalized_type_name(node);

    if type_name.contains("calendar") || type_name.ends_with("month") {
        Some("selected")
    } else if type_name.contains("list")
        || type_name.contains("menu")
        || type_name.contains("tabbed")
    {
        Some("selected")
    } else if type_name.contains("choice")
        || type_name.contains("combobox")
        || type_name.contains("dateinput")
        || type_name.contains("numberinput")
        || type_name.contains("slider")
    {
        Some("value")
    } else {
        None
    }
}

fn infer_prop(node: &Map<String, Value>) -> String {
    let type_name = normalized_type_name(node);

    if type_name.contains("text") || type_name.contains("input") || type_name.contains("paragraph")
    {
        "text".to_string()
    } else {
        "value".to_string()
    }
}

fn normalized_type_name(node: &Map<String, Value>) -> String {
    node.get("type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::runtime::RuntimeCore;

    #[test]
    fn bindings_follow_active_resolved_branch() {
        let schema = json!({
            "breakpoints": { "wide": { "width": { "min": 80 } } },
            "layers": [{
                "id": "body",
                "root": { "wide": "wide", "default": "compact" }
            }],
            "nodes": {
                "compact": { "type": "rFill", "bind": "$/data/compact" },
                "wide": { "type": "rFill", "bind": "$/data/wide" }
            }
        });

        let mut runtime = RuntimeCore::new(schema).unwrap();
        assert!(runtime.bindings.binding_for("compact").is_some());
        assert!(runtime.bindings.binding_for("wide").is_none());

        runtime.set_viewport_size(120, 40).unwrap();
        assert!(runtime.bindings.binding_for("wide").is_some());
        assert!(runtime.bindings.binding_for("compact").is_none());
    }
}
