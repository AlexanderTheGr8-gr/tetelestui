use std::{
    collections::{HashMap, HashSet},
    fmt,
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::layers::{LayerId, LayerStack};

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct NodeId(String);

impl NodeId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for NodeId {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl From<String> for NodeId {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeMeta {
    pub id: NodeId,
    pub type_name: Option<String>,
    pub path: String,
    pub parent: Option<NodeId>,
    pub layer: Option<LayerId>,
    pub focusable: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct IdIndex {
    nodes: HashMap<NodeId, NodeMeta>,
    duplicates: Vec<NodeId>,
}

impl IdIndex {
    pub fn from_schema(schema: &Value, layers: &LayerStack) -> Self {
        let mut index = Self::default();
        let root_to_layer = layers.root_to_layer();
        visit(
            schema,
            "".to_string(),
            None,
            None,
            &root_to_layer,
            &mut index,
        );
        propagate_ref_layers(schema, &root_to_layer, &mut index);
        index
    }

    pub fn contains(&self, id: impl AsRef<str>) -> bool {
        self.nodes.contains_key(&NodeId::from(id.as_ref()))
    }

    pub fn get(&self, id: impl AsRef<str>) -> Option<&NodeMeta> {
        self.nodes.get(&NodeId::from(id.as_ref()))
    }

    pub fn nodes(&self) -> &HashMap<NodeId, NodeMeta> {
        &self.nodes
    }

    pub fn duplicates(&self) -> &[NodeId] {
        &self.duplicates
    }

    pub fn is_unique(&self) -> bool {
        self.duplicates.is_empty()
    }

    fn insert(&mut self, meta: NodeMeta) {
        if self.nodes.contains_key(&meta.id) {
            self.duplicates.push(meta.id.clone());
        }
        self.nodes.entry(meta.id.clone()).or_insert(meta);
    }
}

fn propagate_ref_layers(
    schema: &Value,
    root_to_layer: &HashMap<NodeId, LayerId>,
    index: &mut IdIndex,
) {
    for (root_id, layer) in root_to_layer {
        let Some(root) = find_node_by_id(schema, root_id.as_str()) else {
            continue;
        };
        let mut visited_refs = HashSet::new();
        assign_layer_through_refs(root, schema, layer, index, &mut visited_refs);
    }
}

fn assign_layer_through_refs(
    value: &Value,
    schema: &Value,
    layer: &LayerId,
    index: &mut IdIndex,
    visited_refs: &mut HashSet<String>,
) {
    let Some(obj) = value.as_object() else {
        if let Some(items) = value.as_array() {
            for item in items {
                assign_layer_through_refs(item, schema, layer, index, visited_refs);
            }
        }
        return;
    };

    if is_ref_node(obj) {
        if let Some(target) = ref_target(obj) {
            if visited_refs.insert(target.to_string()) {
                if let Some(referenced) = find_node_by_id(schema, target) {
                    assign_layer_through_refs(referenced, schema, layer, index, visited_refs);
                }
            }
        }
        return;
    }

    if let Some(id) = id_of(value) {
        if let Some(meta) = index.nodes.get_mut(&id) {
            meta.layer = Some(layer.clone());
        }
    }

    if let Some(children) = obj.get("children") {
        assign_layer_through_refs(children, schema, layer, index, visited_refs);
    }

    if let Some(root) = obj.get("root") {
        assign_layer_through_refs(root, schema, layer, index, visited_refs);
    }
}

fn is_ref_node(obj: &serde_json::Map<String, Value>) -> bool {
    obj.get("type")
        .and_then(Value::as_str)
        .map(|ty| {
            matches!(
                ty.to_ascii_lowercase().as_str(),
                "ref" | "node_ref" | "noderef" | "yref" | "tetelestuiref"
            )
        })
        .unwrap_or(false)
}

fn ref_target(obj: &serde_json::Map<String, Value>) -> Option<&str> {
    obj.get("ref")
        .or_else(|| obj.get("target"))
        .or_else(|| obj.get("node"))
        .or_else(|| obj.get("id"))
        .and_then(Value::as_str)
}

fn find_node_by_id<'a>(value: &'a Value, id: &str) -> Option<&'a Value> {
    match value {
        Value::Object(obj) => {
            if obj.get("id").and_then(Value::as_str) == Some(id) {
                return Some(value);
            }
            obj.get("nodes")
                .and_then(Value::as_object)
                .and_then(|nodes| nodes.get(id))
                .or_else(|| obj.values().find_map(|child| find_node_by_id(child, id)))
        }
        Value::Array(items) => items.iter().find_map(|child| find_node_by_id(child, id)),
        _ => None,
    }
}

fn visit(
    value: &Value,
    path: String,
    parent: Option<NodeId>,
    current_layer: Option<LayerId>,
    root_to_layer: &HashMap<NodeId, LayerId>,
    index: &mut IdIndex,
) {
    match value {
        Value::Object(obj) => {
            let own_id = id_of(value);
            let mut layer = current_layer;

            if let Some(layer_id) = obj.get("layer").and_then(Value::as_str) {
                layer = Some(LayerId::from(layer_id));
            }

            if let Some(id) = own_id.as_ref() {
                if let Some(mapped_layer) = root_to_layer.get(id) {
                    layer = Some(mapped_layer.clone());
                }

                index.insert(NodeMeta {
                    id: id.clone(),
                    type_name: type_of(value),
                    path: if path.is_empty() {
                        "/".to_string()
                    } else {
                        path.clone()
                    },
                    parent: parent.clone(),
                    layer: layer.clone(),
                    focusable: focus_enabled(value),
                });
            }

            let child_parent = own_id.or(parent);

            if let Some(children) = obj.get("children").and_then(Value::as_array) {
                for (i, child) in children.iter().enumerate() {
                    visit(
                        child,
                        format!("{}/children/{}", path, i),
                        child_parent.clone(),
                        layer.clone(),
                        root_to_layer,
                        index,
                    );
                }
            }

            if let Some(nodes) = obj.get("nodes").and_then(Value::as_object) {
                for (key, node) in nodes {
                    visit(
                        node,
                        format!("{}/nodes/{}", path, escape_pointer(key)),
                        child_parent.clone(),
                        layer.clone(),
                        root_to_layer,
                        index,
                    );
                }
            }

            if let Some(root) = obj.get("root").filter(|v| v.is_object() || v.is_array()) {
                visit(
                    root,
                    format!("{}/root", path),
                    child_parent,
                    layer,
                    root_to_layer,
                    index,
                );
            }
        }
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                visit(
                    item,
                    format!("{}/{}", path, i),
                    parent.clone(),
                    current_layer.clone(),
                    root_to_layer,
                    index,
                );
            }
        }
        _ => {}
    }
}

pub(crate) fn id_of(value: &Value) -> Option<NodeId> {
    value
        .as_object()
        .and_then(|obj| obj.get("id"))
        .and_then(Value::as_str)
        .map(NodeId::from)
}

pub(crate) fn type_of(value: &Value) -> Option<String> {
    value
        .as_object()
        .and_then(|obj| obj.get("type"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

pub(crate) fn focus_enabled(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };

    match obj.get("focus") {
        Some(Value::Bool(enabled)) => *enabled,
        Some(Value::Object(focus)) => focus
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or_else(|| focus.contains_key("order") || focus.contains_key("group")),
        _ => obj
            .get("props")
            .and_then(Value::as_object)
            .and_then(|props| props.get("focus"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
    }
}

fn escape_pointer(segment: &str) -> String {
    segment.replace('~', "~0").replace('/', "~1")
}
