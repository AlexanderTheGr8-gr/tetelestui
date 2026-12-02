use std::{collections::HashMap, fmt};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::schema::{is_expression, resolve_value};

use super::ids::NodeId;

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LayerId(String);

impl LayerId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for LayerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl From<&str> for LayerId {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}
impl From<String> for LayerId {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceOrder {
    Occurrence,
    Activation,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Layer {
    pub id: LayerId,
    /// Simple scalar root identity when one exists. Inline/breakpoint root
    /// grammar remains authoritative in ResolvedSchemaTree.
    pub root: Option<NodeId>,
    /// Runtime-owned visibility gate mutated by layer.show/hide/toggle.
    pub runtime_visible: bool,
    /// Optional schema visibility expression. This never gets overwritten by
    /// the runtime gate.
    pub visible_expr: Option<Value>,
    /// Last resolved value of visible_expr (or true when absent).
    pub schema_visible: bool,
    /// Effective visibility = runtime_visible && schema_visible.
    pub visible: bool,
    pub order: usize,
    pub surface_order: SurfaceOrder,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LayerStack {
    layers: Vec<Layer>,
}

impl LayerStack {
    pub fn from_schema(schema: &Value) -> Self {
        let mut layers = Vec::new();
        if let Some(items) = schema
            .as_object()
            .and_then(|o| o.get("layers"))
            .and_then(Value::as_array)
        {
            for (order, item) in items.iter().enumerate() {
                if let Some(layer) = layer_from_value(item, order) {
                    layers.push(layer);
                }
            }
        }
        if layers.is_empty() {
            let root = schema
                .as_object()
                .and_then(|o| o.get("id"))
                .and_then(Value::as_str)
                .map(NodeId::from);
            layers.push(Layer {
                id: LayerId::from("base"),
                root,
                runtime_visible: true,
                visible_expr: None,
                schema_visible: true,
                visible: true,
                order: 0,
                surface_order: SurfaceOrder::Occurrence,
            });
        }
        Self { layers }
    }

    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }
    pub fn visible_layers(&self) -> Vec<&Layer> {
        self.layers.iter().filter(|l| l.visible).collect()
    }

    pub fn sync_visible_exprs(&mut self, state: &Value) -> bool {
        let mut changed = false;
        for layer in &mut self.layers {
            if let Some(gate) = state
                .get("runtime")
                .and_then(Value::as_object)
                .and_then(|runtime| runtime.get("layers"))
                .and_then(Value::as_object)
                .and_then(|layers| layers.get(layer.id.as_str()))
                .and_then(Value::as_object)
                .and_then(|layer_state| layer_state.get("visible"))
                .and_then(Value::as_bool)
            {
                layer.runtime_visible = gate;
            }
            let schema_visible = match layer.visible_expr.as_ref() {
                Some(expr) => resolve_value(expr, state)
                    .map(|v| visible_value(&v))
                    .unwrap_or(false),
                // Literal visibility was resolved when the layer was created.
                // The runtime gate must not override a literal false.
                None => layer.schema_visible,
            };
            let effective = layer.runtime_visible && schema_visible;
            if layer.schema_visible != schema_visible || layer.visible != effective {
                layer.schema_visible = schema_visible;
                layer.visible = effective;
                changed = true;
            }
        }
        changed
    }

    pub fn get(&self, id: impl AsRef<str>) -> Option<&Layer> {
        let id = id.as_ref();
        self.layers.iter().find(|l| l.id.as_str() == id)
    }
    pub fn get_mut(&mut self, id: impl AsRef<str>) -> Option<&mut Layer> {
        let id = id.as_ref();
        self.layers.iter_mut().find(|l| l.id.as_str() == id)
    }

    /// Mutate only the runtime visibility gate. Returns whether the gate changed.
    pub fn set_visible(&mut self, id: impl AsRef<str>, visible: bool) -> bool {
        let Some(layer) = self.get_mut(id) else {
            return false;
        };
        let changed = layer.runtime_visible != visible;
        layer.runtime_visible = visible;
        layer.visible = layer.runtime_visible && layer.schema_visible;
        changed
    }

    pub fn top_visible(&self) -> Option<&Layer> {
        self.layers.iter().rev().find(|l| l.visible)
    }
    pub fn is_visible(&self, id: impl AsRef<str>) -> bool {
        self.get(id).map(|l| l.visible).unwrap_or(false)
    }

    /// Compatibility index only; resolved runtime consumers no longer use this
    /// as parentage authority.
    pub fn root_to_layer(&self) -> HashMap<NodeId, LayerId> {
        self.layers
            .iter()
            .filter_map(|layer| layer.root.clone().map(|root| (root, layer.id.clone())))
            .collect()
    }
}

fn layer_from_value(value: &Value, order: usize) -> Option<Layer> {
    let obj = value.as_object()?;
    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .map(LayerId::from)
        .unwrap_or_else(|| LayerId::from(format!("layer_{order}")));
    let visible_value = obj.get("visible");
    let visible_expr = visible_value.filter(|v| is_expression(v)).cloned();
    let schema_visible = visible_value
        .filter(|v| !is_expression(v))
        .map(visible_value_of)
        .unwrap_or(true);
    let runtime_visible = true;
    let visible = runtime_visible && schema_visible;
    let root = simple_root_id(obj.get("root"), id.as_str());
    let rootless = root_form_is_false(obj.get("root"));
    let surface_order = match obj.get("surface_order").and_then(Value::as_str) {
        Some("activation") => SurfaceOrder::Activation,
        Some("occurrence") => SurfaceOrder::Occurrence,
        _ if rootless => SurfaceOrder::Activation,
        _ => SurfaceOrder::Occurrence,
    };
    Some(Layer {
        id,
        root,
        runtime_visible,
        visible_expr,
        schema_visible,
        visible,
        order,
        surface_order,
    })
}

fn simple_root_id(value: Option<&Value>, same_id: &str) -> Option<NodeId> {
    match value {
        None | Some(Value::Bool(true)) => Some(NodeId::from(same_id)),
        Some(Value::Number(n)) if n.as_f64().unwrap_or(0.0) != 0.0 => Some(NodeId::from(same_id)),
        Some(Value::String(v)) if v.eq_ignore_ascii_case("true") => Some(NodeId::from(same_id)),
        Some(Value::String(v)) if !v.eq_ignore_ascii_case("false") => {
            Some(NodeId::from(v.as_str()))
        }
        _ => None,
    }
}

fn root_form_is_false(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::Null) | Some(Value::Bool(false)))
        || matches!(value, Some(Value::Number(n)) if n.as_f64() == Some(0.0))
        || matches!(value, Some(Value::String(v)) if v.eq_ignore_ascii_case("false"))
}

fn visible_value_of(value: &Value) -> bool {
    visible_value(value)
}
fn visible_value(value: &Value) -> bool {
    match value {
        Value::Bool(v) => *v,
        Value::Null => false,
        Value::Number(n) => n.as_f64().map_or(false, |v| v != 0.0),
        Value::String(v) => !v.is_empty() && v != "false" && v != "0",
        Value::Array(v) => !v.is_empty(),
        Value::Object(v) => !v.is_empty(),
    }
}
