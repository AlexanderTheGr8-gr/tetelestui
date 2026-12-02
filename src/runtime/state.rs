use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::{ids::NodeId, layers::LayerId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuntimeSpace {
    Data,
    Widgets,
    Runtime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimePath {
    pub space: RuntimeSpace,
    pub segments: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeState {
    pub data: Value,
    pub widgets: Value,
    pub runtime: Value,
}

impl Default for RuntimeState {
    fn default() -> Self {
        Self::new(Value::Object(Map::new()))
    }
}

impl RuntimeState {
    pub fn new(data: Value) -> Self {
        Self {
            data,
            widgets: Value::Object(Map::new()),
            runtime: default_runtime_space(),
        }
    }

    /// Build the frozen Phase-4 `data/widgets/runtime` state spaces from the
    /// document-level `state` object. Runtime defaults are recursively merged
    /// underneath an explicitly supplied runtime object.
    pub fn from_schema(schema: &Value) -> Self {
        let root = schema.get("state").and_then(Value::as_object);
        let data = root
            .and_then(|state| state.get("data"))
            .cloned()
            .filter(Value::is_object)
            .unwrap_or_else(|| Value::Object(Map::new()));
        let widgets = root
            .and_then(|state| state.get("widgets"))
            .cloned()
            .filter(Value::is_object)
            .unwrap_or_else(|| Value::Object(Map::new()));
        let mut runtime = default_runtime_space();
        if let Some(explicit) = root
            .and_then(|state| state.get("runtime"))
            .filter(|value| value.is_object())
        {
            merge_object(&mut runtime, explicit);
        }

        Self {
            data,
            widgets,
            runtime,
        }
    }

    pub fn ensure_widget_flag(&mut self, id: &str, field: &str, default: bool) -> bool {
        let path = format!("$/widgets/{id}/{field}");
        if self.get(&path).is_some() {
            return false;
        }
        self.set(&path, Value::Bool(default))
    }

    pub fn snapshot(&self) -> Value {
        json!({
            "data": self.data,
            "widgets": self.widgets,
            "runtime": self.runtime
        })
    }

    pub fn get(&self, path: &str) -> Option<&Value> {
        let parsed = RuntimePath::parse(path)?;
        let mut current = self.space(parsed.space);
        for segment in parsed.segments {
            current = if current.is_array() {
                // Match JSON Pointer's array index syntax, while keeping
                // numeric object keys as ordinary string keys.
                if segment.starts_with('+') || (segment.len() > 1 && segment.starts_with('0')) {
                    return None;
                }
                current.get(segment.parse::<usize>().ok()?)?
            } else {
                current.get(segment)?
            };
        }
        Some(current)
    }

    pub fn set(&mut self, path: &str, value: Value) -> bool {
        let Some(parsed) = RuntimePath::parse(path) else {
            return false;
        };

        if parsed.segments.is_empty() {
            *self.space_mut(parsed.space) = value;
            return true;
        }

        let mut current = self.space_mut(parsed.space);
        for segment in &parsed.segments[..parsed.segments.len() - 1] {
            let obj = object_mut(current);
            current = obj
                .entry(segment.clone())
                .or_insert_with(|| Value::Object(Map::new()));
        }

        let last = parsed.segments.last().expect("checked non-empty").clone();
        object_mut(current).insert(last, value);
        true
    }

    /// Check a schema-originating mutation without restricting trusted runtime writes.
    /// Ancestor replacements and descendant writes must not alter a managed mirror.
    pub fn check_schema_write(path: &str, value: Option<&Value>) -> Result<(), String> {
        let parsed =
            RuntimePath::parse(path).ok_or_else(|| format!("invalid state path `{path}`"))?;
        if parsed.space == RuntimeSpace::Runtime {
            for mirror in [
                &["focused"][..],
                &["area", "width"][..],
                &["area", "height"][..],
                &["breakpoints", "active"][..],
                &["events"][..],
                &["jobs"][..],
                &["effects"][..],
            ] {
                let shared = parsed.segments.len().min(mirror.len());
                if parsed.segments[..shared]
                    .iter()
                    .map(String::as_str)
                    .eq(mirror[..shared].iter().copied())
                {
                    return Err(format!("state path `{path}` is read-only"));
                }
            }
        }
        if parsed.segments.is_empty() && value.is_some_and(|value| !value.is_object()) {
            return Err(format!("state namespace `{path}` must remain an object"));
        }
        Ok(())
    }

    pub fn set_from_schema(&mut self, path: &str, value: Value) -> Result<bool, String> {
        Self::check_schema_write(path, Some(&value))?;
        Ok(self.set(path, value))
    }

    pub fn unset_from_schema(&mut self, path: &str) -> Result<bool, String> {
        Self::check_schema_write(path, None)?;
        Ok(self.unset(path))
    }

    pub fn unset(&mut self, path: &str) -> bool {
        let Some(parsed) = RuntimePath::parse(path) else {
            return false;
        };
        if parsed.segments.is_empty() {
            let replacement = Value::Object(Map::new());
            let changed = self.space(parsed.space) != &replacement;
            *self.space_mut(parsed.space) = replacement;
            return changed;
        }
        let mut current = self.space_mut(parsed.space);
        for segment in &parsed.segments[..parsed.segments.len() - 1] {
            let Some(next) = current.get_mut(segment) else {
                return false;
            };
            current = next;
        }
        let Some(last) = parsed.segments.last() else {
            return false;
        };
        if let Some(obj) = current.as_object_mut() {
            return obj.remove(last).is_some();
        }
        if let Some(items) = current.as_array_mut() {
            let Ok(index) = last.parse::<isize>() else {
                return false;
            };
            if items.is_empty() {
                return false;
            }
            let resolved = if index < 0 {
                items.len() as isize + index
            } else {
                index
            };
            if resolved < 0 || resolved as usize >= items.len() {
                return false;
            }
            items.remove(resolved as usize);
            return true;
        }
        false
    }

    pub fn focused(&self) -> Option<NodeId> {
        self.get("$/runtime/focused")
            .and_then(Value::as_str)
            .map(NodeId::from)
    }

    pub fn set_focused(&mut self, id: Option<&NodeId>) {
        let value = id
            .map(|id| Value::String(id.as_str().to_string()))
            .unwrap_or(Value::Null);
        self.set("$/runtime/focused", value);
    }

    pub fn set_layer_visible(&mut self, id: &LayerId, visible: bool) {
        self.set(
            &format!("$/runtime/layers/{}/visible", id.as_str()),
            Value::Bool(visible),
        );
    }

    pub fn ensure_control_group(&mut self, id: &str) {
        let visible = format!("$/runtime/groups/{id}/visible");
        let enabled = format!("$/runtime/groups/{id}/enabled");
        if self.get(&visible).is_none() {
            self.set(&visible, Value::Bool(true));
        }
        if self.get(&enabled).is_none() {
            self.set(&enabled, Value::Bool(true));
        }
    }

    pub fn push_event(&mut self, event: Value) {
        if !self.event_log_enabled() {
            return;
        }

        if !self.runtime.get("events").map_or(false, Value::is_array) {
            self.set("$/runtime/events", Value::Array(Vec::new()));
        }

        let limit = self.event_log_limit();
        if let Some(events) = self.runtime.get_mut("events").and_then(Value::as_array_mut) {
            events.push(event);
            if events.len() > limit {
                let drop_count = events.len() - limit;
                events.drain(0..drop_count);
            }
        }
    }

    pub fn set_event_logging(&mut self, enabled: bool) {
        self.set("$/runtime/debug/log_events", Value::Bool(enabled));
        if !enabled {
            if let Some(obj) = self.runtime.as_object_mut() {
                obj.remove("events");
            }
        }
    }

    fn event_log_enabled(&self) -> bool {
        self.runtime
            .get("debug")
            .and_then(|debug| debug.get("log_events"))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    fn event_log_limit(&self) -> usize {
        self.runtime
            .get("debug")
            .and_then(|debug| debug.get("event_limit"))
            .and_then(Value::as_u64)
            .map(|limit| limit.clamp(1, 1_000) as usize)
            .unwrap_or(50)
    }

    fn space(&self, space: RuntimeSpace) -> &Value {
        match space {
            RuntimeSpace::Data => &self.data,
            RuntimeSpace::Widgets => &self.widgets,
            RuntimeSpace::Runtime => &self.runtime,
        }
    }

    fn space_mut(&mut self, space: RuntimeSpace) -> &mut Value {
        match space {
            RuntimeSpace::Data => &mut self.data,
            RuntimeSpace::Widgets => &mut self.widgets,
            RuntimeSpace::Runtime => &mut self.runtime,
        }
    }
}

impl RuntimePath {
    pub fn parse(path: &str) -> Option<Self> {
        let path = path
            .strip_prefix("$!")
            .or_else(|| path.strip_prefix('$'))
            .unwrap_or(path);
        let path = path.strip_prefix('/').unwrap_or(path);
        let mut parts = path.split('/').filter(|part| !part.is_empty());
        let first = parts.next()?;
        let (space, mut segments) = match first {
            "data" => (RuntimeSpace::Data, Vec::new()),
            "widgets" => (RuntimeSpace::Widgets, Vec::new()),
            "runtime" | "state" => (RuntimeSpace::Runtime, Vec::new()),
            other => (RuntimeSpace::Data, vec![unescape_pointer(other)]),
        };

        segments.extend(parts.map(unescape_pointer));

        Some(Self { space, segments })
    }
}

fn default_runtime_space() -> Value {
    json!({
        "focused": null,
        "layers": {},
        "groups": {},
        "debug": {
            "log_events": false,
            "event_limit": 50
        }
    })
}

fn merge_object(target: &mut Value, patch: &Value) {
    let Some(patch) = patch.as_object() else {
        *target = patch.clone();
        return;
    };
    let target = object_mut(target);
    for (key, value) in patch {
        match (target.get_mut(key), value) {
            (Some(existing), Value::Object(_)) if existing.is_object() => {
                merge_object(existing, value);
            }
            _ => {
                target.insert(key.clone(), value.clone());
            }
        }
    }
}

fn object_mut(value: &mut Value) -> &mut Map<String, Value> {
    if !value.is_object() {
        *value = Value::Object(Map::new());
    }
    value.as_object_mut().expect("object inserted above")
}

fn unescape_pointer(segment: &str) -> String {
    segment.replace("~1", "/").replace("~0", "~")
}
