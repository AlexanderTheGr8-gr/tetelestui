use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{identity::OccurrenceHandle, resolved::ResolvedSchemaTree};

/// Persistent runtime-only property overlays keyed by stable schema occurrence.
/// Public-ID targets resolve to their occurrence before writing. This also lets
/// control-group fanout reach anonymous active members without inventing IDs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RuntimePropOverlayStore {
    overlays: BTreeMap<OccurrenceHandle, Value>,
}

impl RuntimePropOverlayStore {
    pub fn get_occurrence(&self, occurrence: OccurrenceHandle) -> Option<&Value> {
        self.overlays.get(&occurrence)
    }

    pub fn set(&mut self, occurrence: OccurrenceHandle, path: &str, value: Value) -> bool {
        let root = self
            .overlays
            .entry(occurrence)
            .or_insert_with(|| Value::Object(Map::new()));
        set_relative(root, path, value)
    }

    pub fn unset(&mut self, occurrence: OccurrenceHandle, path: &str) -> bool {
        let Some(root) = self.overlays.get_mut(&occurrence) else {
            return false;
        };
        let changed = unset_relative(root, path);
        if root.as_object().is_some_and(|obj| obj.is_empty()) {
            self.overlays.remove(&occurrence);
        }
        changed
    }

    pub fn patch(&mut self, occurrence: OccurrenceHandle, patch: &Value) -> bool {
        let Some(patch) = patch.as_object() else {
            return false;
        };
        let root = self
            .overlays
            .entry(occurrence)
            .or_insert_with(|| Value::Object(Map::new()));
        merge_object(root, &Value::Object(patch.clone()))
    }

    pub fn apply_to_schema(&self, schema: &mut Value, resolved: &ResolvedSchemaTree) {
        for (occurrence, overlay) in &self.overlays {
            let Some(node) = resolved.node(*occurrence) else {
                continue;
            };
            let Some(value) = value_at_path_mut(schema, &node.source_path) else {
                continue;
            };
            let Some(obj) = value.as_object_mut() else {
                continue;
            };
            let props = obj
                .entry("props".to_string())
                .or_insert_with(|| Value::Object(Map::new()));
            merge_object(props, overlay);
        }
    }
}

fn split_path(path: &str) -> Vec<&str> {
    path.trim_matches('/')
        .split(|ch| ch == '/' || ch == '.')
        .filter(|segment| !segment.is_empty())
        .collect()
}

fn set_relative(root: &mut Value, path: &str, value: Value) -> bool {
    let parts = split_path(path);
    if parts.is_empty() {
        let changed = root != &value;
        *root = value;
        return changed;
    }

    if !root.is_object() {
        *root = Value::Object(Map::new());
    }
    let mut current = root;
    for segment in &parts[..parts.len() - 1] {
        let obj = current.as_object_mut().expect("object ensured above");
        current = obj
            .entry((*segment).to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if !current.is_object() {
            *current = Value::Object(Map::new());
        }
    }
    let obj = current.as_object_mut().expect("object ensured above");
    let key = parts.last().expect("non-empty").to_string();
    let changed = obj.get(&key) != Some(&value);
    obj.insert(key, value);
    changed
}

fn unset_relative(root: &mut Value, path: &str) -> bool {
    let parts = split_path(path);
    if parts.is_empty() {
        let changed = root.as_object().is_some_and(|obj| !obj.is_empty());
        *root = Value::Object(Map::new());
        return changed;
    }
    unset_parts(root, &parts).0
}

fn unset_parts(current: &mut Value, parts: &[&str]) -> (bool, bool) {
    let Some(obj) = current.as_object_mut() else {
        return (false, false);
    };
    if parts.len() == 1 {
        let changed = obj.remove(parts[0]).is_some();
        return (changed, obj.is_empty());
    }

    let Some(child) = obj.get_mut(parts[0]) else {
        return (false, obj.is_empty());
    };
    let (changed, child_empty) = unset_parts(child, &parts[1..]);
    if child_empty {
        obj.remove(parts[0]);
    }
    (changed, obj.is_empty())
}

fn merge_object(target: &mut Value, patch: &Value) -> bool {
    let Some(patch) = patch.as_object() else {
        let changed = target != patch;
        *target = patch.clone();
        return changed;
    };
    if !target.is_object() {
        *target = Value::Object(Map::new());
    }
    let target_obj = target.as_object_mut().expect("object ensured above");
    let mut changed = false;
    for (key, value) in patch {
        match target_obj.get_mut(key) {
            Some(existing) if existing.is_object() && value.is_object() => {
                changed |= merge_object(existing, value);
            }
            Some(existing) => {
                if existing != value {
                    *existing = value.clone();
                    changed = true;
                }
            }
            None => {
                target_obj.insert(key.clone(), value.clone());
                changed = true;
            }
        }
    }
    changed
}

fn value_at_path_mut<'a>(schema: &'a mut Value, path: &str) -> Option<&'a mut Value> {
    if path.is_empty() || path == "/" {
        Some(schema)
    } else {
        schema.pointer_mut(path)
    }
}
