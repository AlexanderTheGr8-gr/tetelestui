use anyhow::{Result, anyhow, bail};
use serde_json::{Map, Value};

use crate::schema::is_expression;

/// Future structural template/component expansion seam.
///
/// Phase 3B deliberately provides the stage boundary without implementing any
/// template syntax. The default hook is a no-op. A later template phase may
/// expand structural values here before Ref/layout/surface normalization and
/// active-tree resolution.
pub trait TemplateExpansionHook {
    fn expand(&self, schema: &mut Value) -> Result<()>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NoTemplateExpansion;

impl TemplateExpansionHook for NoTemplateExpansion {
    fn expand(&self, _schema: &mut Value) -> Result<()> {
        Ok(())
    }
}

#[derive(Debug, Clone, Default)]
struct LayoutCatalog {
    definitions: Map<String, Value>,
}

impl LayoutCatalog {
    fn from_schema(schema: &Value) -> Result<Self> {
        let Some(root) = schema.as_object() else {
            return Ok(Self::default());
        };
        let Some(layouts) = root.get("layouts") else {
            return Ok(Self::default());
        };
        let layouts = layouts
            .as_object()
            .ok_or_else(|| anyhow!("`/layouts` must be an object definition table"))?;

        let mut definitions = Map::new();
        for (name, definition) in layouts {
            let path = pointer("/layouts", name);
            let obj = definition
                .as_object()
                .ok_or_else(|| anyhow!("layout definition `{path}` must be an object"))?;

            if obj.contains_key("id") {
                bail!("layout definition `{path}` must not declare runtime `id`");
            }
            if obj.contains_key("children") {
                bail!("layout definition `{path}` must not declare runtime `children`");
            }

            let type_name = obj
                .get("type")
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| {
                    anyhow!("layout definition `{path}` requires non-empty string `type`")
                })?;

            if let Some(props) = obj.get("props") {
                if !props.is_object() && !props.is_null() {
                    bail!("layout definition `{path}/props` must be an object when present");
                }
            }

            let mut normalized = definition.clone();
            normalized["type"] = Value::String(type_name.to_string());
            definitions.insert(name.clone(), normalized);
        }

        Ok(Self { definitions })
    }

    fn get(&self, name: &str) -> Option<&Value> {
        self.definitions.get(name)
    }
}

/// Normalize structural schema sugar into canonical internal element forms.
///
/// This pass is transactional. It only walks known structural positions; it
/// never interprets ordinary widget `props`, application data, or theme data as
/// schema structure.
pub fn normalize_structural_schema(schema: &mut Value) -> Result<()> {
    normalize_structural_schema_with_hook(schema, &NoTemplateExpansion)
}

pub fn normalize_structural_schema_with_hook(
    schema: &mut Value,
    template_hook: &dyn TemplateExpansionHook,
) -> Result<()> {
    let mut normalized = schema.clone();

    // Reserved pipeline stage only. No template syntax is implemented in 3B.
    template_hook.expand(&mut normalized)?;

    let layouts = LayoutCatalog::from_schema(&normalized)?;
    normalize_document(&mut normalized, &layouts)?;

    *schema = normalized;
    Ok(())
}

fn normalize_document(schema: &mut Value, layouts: &LayoutCatalog) -> Result<()> {
    if is_structural_element(schema) {
        return normalize_element(schema, layouts, "/");
    }

    let Some(root) = schema.as_object_mut() else {
        return Ok(());
    };
    crate::schema::sugar::normalize_event_tables(root)?;

    if let Some(children) = root.get_mut("children") {
        normalize_structural_value(children, layouts, "/children")?;
    }

    if let Some(nodes) = root.get_mut("nodes") {
        let nodes = nodes
            .as_object_mut()
            .ok_or_else(|| anyhow!("`/nodes` must be an object definition table"))?;
        for (key, node) in nodes {
            normalize_element(node, layouts, &pointer("/nodes", key))?;
        }
    }

    if let Some(root_value) = root.get_mut("root") {
        normalize_structural_value(root_value, layouts, "/root")?;
    }

    if let Some(layers) = root.get_mut("layers") {
        let layers = layers
            .as_array_mut()
            .ok_or_else(|| anyhow!("`/layers` must be an array"))?;
        for (index, layer) in layers.iter_mut().enumerate() {
            let Some(layer_obj) = layer.as_object_mut() else {
                continue;
            };
            if let Some(layer_root) = layer_obj.get_mut("root") {
                if layer_root.is_object() || layer_root.is_array() {
                    normalize_structural_value(
                        layer_root,
                        layouts,
                        &pointer(&pointer_index("/layers", index), "root"),
                    )?;
                }
            }
        }
    }

    Ok(())
}

fn normalize_structural_value(
    value: &mut Value,
    layouts: &LayoutCatalog,
    path: &str,
) -> Result<()> {
    // Structural/common fields may themselves be dynamic expressions. Keep the
    // expression intact here; RuntimeCore resolves it against current state
    // before active structural normalization/resolution.
    if is_expression(value) {
        return Ok(());
    }
    if value.is_object() && is_structural_element(value) {
        return normalize_element(value, layouts, path);
    }

    match value {
        Value::Array(items) => {
            for (index, item) in items.iter_mut().enumerate() {
                normalize_structural_value(item, layouts, &pointer_index(path, index))?;
            }
        }
        Value::Object(obj) => {
            // Structural alternative maps (notably breakpoint maps). `$ref` is
            // intentionally not recognized as a schema element in Phase 3B;
            // structural-expression `$ref` remains future-only.
            for (key, child) in obj {
                normalize_structural_value(child, layouts, &pointer(path, key))?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn normalize_element(value: &mut Value, layouts: &LayoutCatalog, path: &str) -> Result<()> {
    let obj = value
        .as_object_mut()
        .ok_or_else(|| anyhow!("schema element `{path}` must be an object"))?;

    let has_ref = obj.contains_key("ref") || is_ref_type(obj.get("type").and_then(Value::as_str));
    let has_surface =
        obj.contains_key("surface") || is_surface_ref_type(obj.get("type").and_then(Value::as_str));
    let has_named_layout = obj.get("layout").is_some_and(Value::is_string);

    let structural_forms = has_ref as usize + has_surface as usize + has_named_layout as usize;
    if structural_forms > 1 {
        bail!(
            "schema element `{path}` mixes structural ref/layout/surface forms; exactly one structural form is allowed"
        );
    }

    if has_ref {
        normalize_ref(obj, path)?;
    } else if has_surface {
        normalize_surface_ref(obj, path)?;
    } else if has_named_layout {
        normalize_layout_instance(obj, layouts, path)?;
    }
    crate::schema::sugar::normalize_event_tables(obj)?;

    if let Some(children) = obj.get_mut("children") {
        normalize_structural_value(children, layouts, &pointer(path, "children"))?;
    }

    if let Some(nodes) = obj.get_mut("nodes") {
        let nodes = nodes.as_object_mut().ok_or_else(|| {
            anyhow!(
                "`{}` must be an object definition table",
                pointer(path, "nodes")
            )
        })?;
        for (key, node) in nodes {
            normalize_element(node, layouts, &pointer(&pointer(path, "nodes"), key))?;
        }
    }

    if let Some(root) = obj.get_mut("root") {
        if root.is_object() || root.is_array() {
            normalize_structural_value(root, layouts, &pointer(path, "root"))?;
        }
    }

    // Layer roots participate in the same structural normalization as ordinary
    // schema roots, including canonical Ref/SurfaceRef conversion.
    if let Some(layers_value) = obj.get_mut("layers") {
        let layers_array = layers_value
            .as_array_mut()
            .ok_or_else(|| anyhow!("`{}` must be an array", pointer(path, "layers")))?;
        for (index, layer) in layers_array.iter_mut().enumerate() {
            let Some(layer_obj) = layer.as_object_mut() else {
                continue;
            };
            if let Some(layer_root) = layer_obj.get_mut("root") {
                if layer_root.is_object() || layer_root.is_array() {
                    normalize_structural_value(
                        layer_root,
                        layouts,
                        &pointer(&pointer_index(&pointer(path, "layers"), index), "root"),
                    )?;
                }
            }
        }
    }

    Ok(())
}

fn normalize_ref(obj: &mut Map<String, Value>, path: &str) -> Result<()> {
    if let Some(type_name) = obj.get("type") {
        let Some(type_name) = type_name.as_str() else {
            bail!("schema Ref `{path}/type` must be a string");
        };
        if !is_ref_type(Some(type_name)) {
            bail!("schema Ref `{path}` has incompatible explicit type `{type_name}`");
        }
    }

    let target = obj
        .get("ref")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| anyhow!("schema Ref `{path}` requires non-empty string `ref`"))?
        .to_string();

    obj.insert(
        "type".to_string(),
        Value::String("TetelestuiRef".to_string()),
    );
    obj.insert("ref".to_string(), Value::String(target));
    Ok(())
}

fn normalize_surface_ref(obj: &mut Map<String, Value>, path: &str) -> Result<()> {
    if let Some(type_name) = obj.get("type") {
        let Some(type_name) = type_name.as_str() else {
            bail!("schema SurfaceRef `{path}/type` must be a string");
        };
        if !is_surface_ref_type(Some(type_name)) {
            bail!("schema SurfaceRef `{path}` has incompatible explicit type `{type_name}`");
        }
    }

    let shorthand = obj
        .get("surface")
        .and_then(Value::as_str)
        .map(str::to_string);

    let (source, name) = if let Some(surface) = shorthand {
        let (source, name) = split_surface(&surface, &pointer(path, "surface"))?;
        (source.to_string(), name.to_string())
    } else {
        let source = obj
            .get("source")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                anyhow!("schema SurfaceRef `{path}` requires non-empty string `source`")
            })?;
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                anyhow!("schema SurfaceRef `{path}` requires non-empty string `name`")
            })?;
        (source.to_string(), name.to_string())
    };

    if let Some(explicit_source) = obj.get("source").and_then(Value::as_str) {
        if explicit_source != source {
            bail!(
                "schema SurfaceRef `{path}` has shorthand source `{source}` but explicit source `{explicit_source}`"
            );
        }
    }
    if let Some(explicit_name) = obj.get("name").and_then(Value::as_str) {
        if explicit_name != name {
            bail!(
                "schema SurfaceRef `{path}` has shorthand name `{name}` but explicit name `{explicit_name}`"
            );
        }
    }

    obj.remove("surface");
    obj.insert(
        "type".to_string(),
        Value::String("TetelestuiSurfaceRef".to_string()),
    );
    obj.insert("source".to_string(), Value::String(source));
    obj.insert("name".to_string(), Value::String(name));
    Ok(())
}

fn normalize_layout_instance(
    obj: &mut Map<String, Value>,
    layouts: &LayoutCatalog,
    path: &str,
) -> Result<()> {
    let name = obj
        .get("layout")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| anyhow!("layout instance `{path}` requires non-empty string `layout`"))?
        .to_string();

    let definition = layouts.get(&name).ok_or_else(|| {
        anyhow!("layout instance `{path}` references unknown layout definition `{name}`")
    })?;
    let definition_obj = definition
        .as_object()
        .expect("layout catalog validated object");
    let definition_type = definition_obj
        .get("type")
        .and_then(Value::as_str)
        .expect("layout catalog validated type");

    if let Some(instance_type) = obj.get("type") {
        let instance_type = instance_type
            .as_str()
            .ok_or_else(|| anyhow!("layout instance `{path}/type` must be a string"))?;
        if instance_type != definition_type {
            bail!(
                "layout instance `{path}` declares type `{instance_type}`, but layout `{name}` uses `{definition_type}`"
            );
        }
    }

    let mut props = definition_obj
        .get("props")
        .cloned()
        .filter(|value| !value.is_null())
        .unwrap_or_else(|| Value::Object(Map::new()));

    if let Some(instance_props) = obj.get("props") {
        if !instance_props.is_object() && !instance_props.is_null() {
            bail!("layout instance `{path}/props` must be an object when present");
        }
        if !instance_props.is_null() {
            merge_recursive(&mut props, instance_props);
        }
    }

    obj.remove("layout");
    obj.insert(
        "type".to_string(),
        Value::String(definition_type.to_string()),
    );
    obj.insert("props".to_string(), props);
    Ok(())
}

fn merge_recursive(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(base), Value::Object(patch)) => {
            for (key, value) in patch {
                match base.get_mut(key) {
                    Some(current) => merge_recursive(current, value),
                    None => {
                        base.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        (base, patch) => *base = patch.clone(),
    }
}

fn split_surface<'a>(value: &'a str, path: &str) -> Result<(&'a str, &'a str)> {
    let (source, name) = value.rsplit_once('.').ok_or_else(|| {
        anyhow!("surface reference `{value}` at `{path}` must use `source.surface` syntax")
    })?;
    if source.is_empty() || name.is_empty() {
        bail!("surface reference `{value}` at `{path}` must use non-empty `source.surface` syntax");
    }
    Ok((source, name))
}

fn is_ref_type(type_name: Option<&str>) -> bool {
    type_name
        .map(normalize_type_name)
        .is_some_and(|name| matches!(name.as_str(), "yref" | "tetelestuiref"))
}

fn is_surface_ref_type(type_name: Option<&str>) -> bool {
    type_name
        .map(normalize_type_name)
        .is_some_and(|name| matches!(name.as_str(), "ysurfaceref" | "tetelestuisurfaceref"))
}

fn is_structural_element(value: &Value) -> bool {
    value.as_object().is_some_and(|obj| {
        obj.contains_key("type")
            || obj.contains_key("ref")
            || obj.contains_key("surface")
            || obj.get("layout").is_some_and(Value::is_string)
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
    fn ref_shorthand_becomes_canonical_ref() {
        let mut schema = json!({
            "children": [{ "ref": "name" }],
            "nodes": { "name": { "type": "rFill" } }
        });

        normalize_structural_schema(&mut schema).unwrap();

        assert_eq!(schema["children"][0]["type"], "TetelestuiRef");
        assert_eq!(schema["children"][0]["ref"], "name");
    }

    #[test]
    fn explicit_ref_alias_and_canonical_name_normalize() {
        for type_name in ["yRef", "TetelestuiRef"] {
            let mut schema = json!({
                "children": [{ "type": type_name, "ref": "name" }],
                "nodes": { "name": { "type": "rFill" } }
            });

            normalize_structural_schema(&mut schema).unwrap();
            assert_eq!(schema["children"][0]["type"], "TetelestuiRef");
        }
    }

    #[test]
    fn named_layout_instance_infers_type_and_recursively_merges_props() {
        let mut schema = json!({
            "layouts": {
                "form": {
                    "type": "rLayout",
                    "props": {
                        "direction": "vertical",
                        "spacing": 1,
                        "nested": { "a": 1, "b": 2 },
                        "constraints": ["fill"]
                    }
                }
            },
            "children": [{
                "layout": "form",
                "props": {
                    "spacing": 3,
                    "nested": { "b": 9 },
                    "constraints": ["length:3"]
                },
                "children": [{ "type": "rFill" }]
            }]
        });

        normalize_structural_schema(&mut schema).unwrap();

        let instance = &schema["children"][0];
        assert_eq!(instance["type"], "rLayout");
        assert!(instance.get("layout").is_none());
        assert_eq!(instance["props"]["direction"], "vertical");
        assert_eq!(instance["props"]["spacing"], 3);
        assert_eq!(instance["props"]["nested"], json!({ "a": 1, "b": 9 }));
        assert_eq!(instance["props"]["constraints"], json!(["length:3"]));
        assert!(instance.get("id").is_none());
    }

    #[test]
    fn explicit_matching_layout_type_is_accepted() {
        let mut schema = json!({
            "layouts": { "form": { "type": "rLayout", "props": {} } },
            "children": [{ "type": "rLayout", "layout": "form", "children": [] }]
        });

        normalize_structural_schema(&mut schema).unwrap();
        assert_eq!(schema["children"][0]["type"], "rLayout");
    }

    #[test]
    fn explicit_mismatched_layout_type_is_rejected_transactionally() {
        let mut schema = json!({
            "layouts": { "form": { "type": "rLayout", "props": {} } },
            "children": [{ "type": "yAbsolute", "layout": "form", "children": [] }]
        });
        let original = schema.clone();

        assert!(normalize_structural_schema(&mut schema).is_err());
        assert_eq!(schema, original);
    }

    #[test]
    fn layout_definition_cannot_have_runtime_identity_or_children() {
        for invalid in [
            json!({ "type": "rLayout", "id": "bad", "props": {} }),
            json!({ "type": "rLayout", "children": [], "props": {} }),
        ] {
            let mut schema = json!({ "layouts": { "bad": invalid } });
            assert!(normalize_structural_schema(&mut schema).is_err());
        }
    }

    #[test]
    fn surface_shorthand_becomes_canonical_surface_ref() {
        let mut schema = json!({
            "nodes": { "role": { "type": "rFill" } },
            "children": [{ "surface": "role.popup" }]
        });

        normalize_structural_schema(&mut schema).unwrap();

        let surface = &schema["children"][0];
        assert_eq!(surface["type"], "TetelestuiSurfaceRef");
        assert_eq!(surface["source"], "role");
        assert_eq!(surface["name"], "popup");
        assert!(surface.get("surface").is_none());
    }

    #[test]
    fn full_surface_ref_alias_becomes_canonical() {
        let mut schema = json!({
            "children": [{
                "type": "ySurfaceRef",
                "source": "role",
                "name": "popup"
            }]
        });

        normalize_structural_schema(&mut schema).unwrap();
        assert_eq!(schema["children"][0]["type"], "TetelestuiSurfaceRef");
    }

    #[test]
    fn runtime_rebuild_normalizes_before_identity_and_keeps_layout_anonymous() {
        let schema = json!({
            "layouts": {
                "form": {
                    "type": "rLayout",
                    "props": { "direction": "vertical" }
                }
            },
            "nodes": {
                "content": { "type": "rFill" }
            },
            "children": [{
                "layout": "form",
                "children": [{ "ref": "content" }]
            }]
        });

        let runtime = crate::runtime::RuntimeCore::new(schema).unwrap();
        let instance = &runtime.schema["children"][0];

        assert_eq!(instance["type"], "rLayout");
        assert!(instance.get("id").is_none());
        assert_eq!(instance["children"][0]["type"], "TetelestuiRef");
        assert!(
            runtime
                .identity
                .anonymous_sites()
                .any(|site| site.path == "/children/0")
        );
    }

    #[test]
    fn document_root_normalizes_inline_layer_roots() {
        let mut schema = json!({
            "nodes": { "content": { "type": "rFill" } },
            "layers": [{
                "id": "body",
                "root": { "ref": "content" }
            }]
        });

        normalize_structural_schema(&mut schema).unwrap();
        assert_eq!(schema["layers"][0]["root"]["type"], "TetelestuiRef");
    }

    #[test]
    fn structural_ref_expression_remains_unimplemented_and_untouched() {
        let mut schema = json!({
            "children": [{ "$ref": "future_dynamic_ref" }]
        });

        normalize_structural_schema(&mut schema).unwrap();
        assert_eq!(
            schema["children"][0],
            json!({ "$ref": "future_dynamic_ref" })
        );
    }

    #[test]
    fn template_hook_runs_before_structural_normalization() {
        struct Hook;
        impl TemplateExpansionHook for Hook {
            fn expand(&self, schema: &mut Value) -> Result<()> {
                schema["children"] = json!([{ "ref": "x" }]);
                schema["nodes"] = json!({ "x": { "type": "rFill" } });
                Ok(())
            }
        }

        let mut schema = json!({});
        normalize_structural_schema_with_hook(&mut schema, &Hook).unwrap();
        assert_eq!(schema["children"][0]["type"], "TetelestuiRef");
    }
}
