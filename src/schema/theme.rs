use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, anyhow, bail};
use rat_theme4::{StyleName, create_palette_theme, create_salsa_palette, salsa_themes};
use ratatui_core::style::Style;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{builders::style::style_to_value, registry::SchemaElementRegistry};

/// Resolved theme runtime used before schema-element builders are invoked.
///
/// `style` contains concrete Ratatui Style JSON values. `styles` contains
/// widget/property bundles. Both namespaces are fully inherited/resolved at
/// construction time; builders therefore never query global theme state.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ThemeRuntime {
    pub engine: Option<String>,
    pub palette: Option<String>,
    pub style: BTreeMap<String, Value>,
    pub styles: BTreeMap<String, Value>,
}

/// Temporary source-compatibility name for Phase-1..5 callers.
pub type ThemeCatalog = ThemeRuntime;

impl ThemeRuntime {
    pub fn from_schema(schema: &Value) -> Result<Self> {
        let Some(theme) = schema.get("theme").and_then(Value::as_object) else {
            return Ok(Self::default());
        };

        let engine = theme
            .get("engine")
            .and_then(Value::as_str)
            .map(str::to_string);
        let palette = theme
            .get("palette")
            .and_then(Value::as_str)
            .map(str::to_string);

        let mut style = if engine.as_deref() == Some("rat-theme4") {
            rat_theme4_style_primitives(palette.as_deref())?
        } else {
            if let Some(other) = engine.as_deref() {
                bail!("unsupported theme engine `{other}`; Phase 6 supports `rat-theme4`");
            }
            BTreeMap::new()
        };

        // Schema concrete styles extend/override engine-provided primitives.
        for (name, value) in raw_map(theme.get("style")) {
            style.insert(name, value);
        }
        style = resolve_named_map(&style, "theme.style", false)?;

        // Resolve $style references inside bundles only after the concrete style
        // namespace is final, then resolve bundle inheritance recursively.
        let raw_styles = raw_map(theme.get("styles"));
        let mut styles = BTreeMap::new();
        for (name, value) in raw_styles {
            styles.insert(name, resolve_style_refs_in_value(&value, &style)?);
        }
        styles = resolve_named_map(&styles, "theme.styles", true)?;

        Ok(Self {
            engine,
            palette,
            style,
            styles,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.style.is_empty() && self.styles.is_empty()
    }

    pub fn style(&self, name: impl AsRef<str>) -> Option<&Value> {
        self.style.get(name.as_ref())
    }

    pub fn widget_style(&self, name: impl AsRef<str>) -> Option<&Value> {
        self.styles.get(name.as_ref())
    }

    /// Resolve concrete style references and materialize each schema element's
    /// effective property bundle:
    /// upstream builder defaults -> automatic canonical bundle -> root `style`
    /// bundle/patch -> schema props. Runtime overlays are intentionally applied
    /// by RuntimeCore afterwards.
    pub fn resolve_schema(
        &self,
        schema: &Value,
        registry: &SchemaElementRegistry,
    ) -> Result<Value> {
        let mut out = schema.clone();
        self.resolve_tree(&mut out, registry, false)?;
        Ok(out)
    }

    pub fn resolve_style_ref(&self, value: &Value) -> Result<Option<Value>> {
        resolve_one_style_ref(value, &self.style)
    }

    fn resolve_tree(
        &self,
        value: &mut Value,
        registry: &SchemaElementRegistry,
        inside_theme: bool,
    ) -> Result<()> {
        match value {
            Value::Array(items) => {
                for item in items {
                    self.resolve_tree(item, registry, inside_theme)?;
                }
            }
            Value::Object(obj) => {
                if inside_theme {
                    return Ok(());
                }

                if obj.contains_key("theme") && !obj.contains_key("type") {
                    // Root document: skip definitions in `theme`, traverse the rest.
                    let keys = obj.keys().cloned().collect::<Vec<_>>();
                    for key in keys {
                        if non_structural_key(&key) {
                            continue;
                        }
                        if let Some(child) = obj.get_mut(&key) {
                            self.resolve_tree(child, registry, false)?;
                        }
                    }
                    return Ok(());
                }

                if obj.get("type").and_then(Value::as_str).is_some() {
                    self.resolve_element(obj, registry)?;
                }

                let keys = obj.keys().cloned().collect::<Vec<_>>();
                for key in keys {
                    if non_structural_key(&key) {
                        continue;
                    }
                    if let Some(child) = obj.get_mut(&key) {
                        self.resolve_tree(child, registry, false)?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn resolve_element(
        &self,
        obj: &mut Map<String, Value>,
        registry: &SchemaElementRegistry,
    ) -> Result<()> {
        let type_name = obj.get("type").and_then(Value::as_str).unwrap_or_default();
        let canonical = registry.canonical_name(type_name).unwrap_or(type_name);

        let mut effective = Value::Object(Map::new());

        // Canonical registration bundles remain the compatibility default.
        if let Some(bundle) = self.styles.get(canonical) {
            merge_value(&mut effective, bundle);
        }
        // An exact schema type code (e.g. rwChoice) may provide or refine the
        // defaults without requiring authors to learn registry canonical names.
        if type_name != canonical {
            if let Some(bundle) = self.styles.get(type_name) {
                merge_value(&mut effective, bundle);
            }
        }

        if let Some(root_style) = obj.get("style").cloned() {
            let patch = self.resolve_root_bundle(&root_style)?;
            merge_value(&mut effective, &patch);
        }

        if let Some(props) = obj.get("props") {
            let props = resolve_style_refs_in_value(props, &self.style)?;
            merge_value(&mut effective, &props);
        }

        if effective.as_object().is_some_and(|o| !o.is_empty()) {
            obj.insert("props".to_string(), effective);
        }
        Ok(())
    }

    fn resolve_root_bundle(&self, value: &Value) -> Result<Value> {
        match value {
            Value::String(name) => self.styles.get(name).cloned().ok_or_else(|| {
                anyhow!("unknown theme.styles bundle `{name}` selected by element `style`")
            }),
            Value::Object(obj) => {
                let mut out = Value::Object(Map::new());
                if let Some(base) = obj.get("base") {
                    let name = base
                        .as_str()
                        .ok_or_else(|| anyhow!("element style.base must be a string"))?;
                    let base = self
                        .styles
                        .get(name)
                        .ok_or_else(|| anyhow!("unknown theme.styles bundle `{name}`"))?;
                    merge_value(&mut out, base);
                }
                let mut patch = Value::Object(obj.clone());
                if let Some(p) = patch.as_object_mut() {
                    p.remove("base");
                }
                patch = resolve_style_refs_in_value(&patch, &self.style)?;
                merge_value(&mut out, &patch);
                Ok(out)
            }
            _ => bail!("element root `style` must be a theme.styles bundle name or object patch"),
        }
    }
}

fn non_structural_key(key: &str) -> bool {
    matches!(
        key,
        "theme"
            | "props"
            | "state"
            | "app"
            | "actions"
            | "on"
            | "keymap"
            | "validation"
            | "placement"
            | "popup"
            | "surfaces"
            | "bind"
            | "visible"
            | "enabled"
            | "groups"
            | "focus"
            | "style"
            | "breakpoints"
    )
}

fn rat_theme4_style_primitives(palette: Option<&str>) -> Result<BTreeMap<String, Value>> {
    let name = palette.unwrap_or("Fallback");
    let palette = create_salsa_palette(name).ok_or_else(|| {
        anyhow!(
            "unknown rat-theme4 palette/theme `{name}`; available values are provided by rat-theme4: {}",
            salsa_themes().join(", ")
        )
    })?;
    let theme = create_palette_theme(palette)
        .map_err(|p| anyhow!("rat-theme4 cannot create theme for palette `{}`", p.theme))?;

    // These are rat-theme4's own public StyleName constants, not a Tetelestui
    // palette list. Schema `theme.style` may replace any of them.
    let names = [
        Style::LABEL_FG,
        Style::INPUT,
        Style::INPUT_FOCUS,
        Style::INPUT_SELECT,
        Style::FOCUS,
        Style::SELECT,
        Style::DISABLED,
        Style::INVALID,
        Style::TITLE,
        Style::HEADER,
        Style::FOOTER,
        Style::HOVER,
        Style::SHADOWS,
        Style::KEY_BINDING,
        Style::BUTTON_BASE,
        Style::MENU_BASE,
        Style::STATUS_BASE,
        Style::CONTAINER_BASE,
        Style::CONTAINER_BORDER_FG,
        Style::CONTAINER_ARROW_FG,
        Style::DOCUMENT_BASE,
        Style::DOCUMENT_BORDER_FG,
        Style::DOCUMENT_ARROW_FG,
        Style::POPUP_BASE,
        Style::POPUP_BORDER_FG,
        Style::POPUP_ARROW_FG,
        Style::DIALOG_BASE,
        Style::DIALOG_BORDER_FG,
        Style::DIALOG_ARROW_FG,
    ];
    Ok(names
        .into_iter()
        .map(|name| (name.to_string(), style_to_value(theme.style_style(name))))
        .collect())
}

fn raw_map(value: Option<&Value>) -> BTreeMap<String, Value> {
    value
        .and_then(Value::as_object)
        .map(|obj| obj.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default()
}

fn resolve_named_map(
    source: &BTreeMap<String, Value>,
    namespace: &str,
    recursive_merge: bool,
) -> Result<BTreeMap<String, Value>> {
    let mut out = BTreeMap::new();
    for name in source.keys() {
        out.insert(
            name.clone(),
            resolve_named(
                source,
                name,
                namespace,
                recursive_merge,
                &mut BTreeSet::new(),
            )?,
        );
    }
    Ok(out)
}

fn resolve_named(
    source: &BTreeMap<String, Value>,
    name: &str,
    namespace: &str,
    recursive_merge: bool,
    stack: &mut BTreeSet<String>,
) -> Result<Value> {
    if !stack.insert(name.to_string()) {
        bail!("cyclic {namespace} inheritance at `{name}`");
    }
    let value = source
        .get(name)
        .ok_or_else(|| anyhow!("unknown {namespace} base `{name}`"))?;
    let Some(obj) = value.as_object() else {
        stack.remove(name);
        return Ok(value.clone());
    };

    let mut result = Value::Object(Map::new());
    if let Some(base) = obj.get("base") {
        let base = base
            .as_str()
            .ok_or_else(|| anyhow!("{namespace}.{name}.base must be a string"))?;
        result = resolve_named(source, base, namespace, recursive_merge, stack)?;
    }
    let mut patch = Value::Object(obj.clone());
    if let Some(p) = patch.as_object_mut() {
        p.remove("base");
    }
    if recursive_merge {
        merge_value(&mut result, &patch);
    } else {
        merge_value(&mut result, &patch);
    }
    stack.remove(name);
    Ok(result)
}

fn resolve_style_refs_in_value(value: &Value, styles: &BTreeMap<String, Value>) -> Result<Value> {
    if let Some(v) = resolve_one_style_ref(value, styles)? {
        return Ok(v);
    }
    match value {
        Value::Array(items) => Ok(Value::Array(
            items
                .iter()
                .map(|v| resolve_style_refs_in_value(v, styles))
                .collect::<Result<_>>()?,
        )),
        Value::Object(obj) => {
            let mut out = Map::new();
            for (k, v) in obj {
                out.insert(k.clone(), resolve_style_refs_in_value(v, styles)?);
            }
            Ok(Value::Object(out))
        }
        _ => Ok(value.clone()),
    }
}

fn resolve_one_style_ref(value: &Value, styles: &BTreeMap<String, Value>) -> Result<Option<Value>> {
    match value {
        Value::String(s) if s.starts_with("$style.") => {
            let name = &s[7..];
            styles
                .get(name)
                .cloned()
                .map(Some)
                .ok_or_else(|| anyhow!("unknown theme.style `{name}`"))
        }
        Value::Object(obj) if obj.len() == 1 && obj.contains_key("$style") => {
            let name = obj
                .get("$style")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("$style value must be a string"))?;
            styles
                .get(name)
                .cloned()
                .map(Some)
                .ok_or_else(|| anyhow!("unknown theme.style `{name}`"))
        }
        _ => Ok(None),
    }
}

/// Recursive object merge. Objects merge field-by-field; later scalar/array
/// values replace earlier values.
pub fn merge_value(target: &mut Value, patch: &Value) {
    if let (Some(target_obj), Some(patch_obj)) = (target.as_object_mut(), patch.as_object()) {
        for (key, value) in patch_obj {
            match target_obj.get_mut(key) {
                Some(existing) if existing.is_object() && value.is_object() => {
                    merge_value(existing, value)
                }
                Some(existing) => *existing = value.clone(),
                None => {
                    target_obj.insert(key.clone(), value.clone());
                }
            }
        }
    } else {
        *target = patch.clone();
    }
}

pub fn resolve_schema_theme(schema: &Value, registry: &SchemaElementRegistry) -> Result<Value> {
    ThemeRuntime::from_schema(schema)?.resolve_schema(schema, registry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn concrete_style_inheritance_is_recursive() {
        let theme = ThemeRuntime::from_schema(&json!({
            "theme": { "style": {
                "focus": {"fg":"cyan", "bold":true, "nested":{"a":1,"b":2}},
                "danger": {"base":"focus", "fg":"red", "nested":{"b":9}}
            }}
        }))
        .unwrap();
        assert_eq!(
            theme.style("danger").unwrap()["nested"],
            json!({"a":1,"b":9})
        );
    }

    #[test]
    fn bundle_inheritance_and_canonical_auto_lookup_merge_nested_props() {
        let schema = json!({
            "theme": {
                "style": {"focus":{"fg":"cyan","bg":"black"}},
                "styles": {
                    "RatWidgetCheckbox":{"focus_style":"$style.focus","marker":{"a":1,"b":2}},
                    "loud":{"base":"RatWidgetCheckbox","marker":{"b":8,"c":9}}
                }
            },
            "nodes": {"check":{"type":"rwCheckbox","style":"loud","props":{"focus_style":{"fg":"red"}}}}
        });
        let theme = ThemeRuntime::from_schema(&schema).unwrap();
        let resolved = theme
            .resolve_schema(&schema, &SchemaElementRegistry::core())
            .unwrap();
        let props = &resolved["nodes"]["check"]["props"];
        assert_eq!(props["focus_style"], json!({"fg":"red","bg":"black"}));
        assert_eq!(props["marker"], json!({"a":1,"b":8,"c":9}));
    }

    #[test]
    fn cycles_fail_in_both_namespaces() {
        let err = ThemeRuntime::from_schema(
            &json!({"theme":{"style":{"a":{"base":"b"},"b":{"base":"a"}}}}),
        )
        .unwrap_err();
        assert!(err.to_string().contains("cyclic theme.style"));
        let err = ThemeRuntime::from_schema(
            &json!({"theme":{"styles":{"a":{"base":"b"},"b":{"base":"a"}}}}),
        )
        .unwrap_err();
        assert!(err.to_string().contains("cyclic theme.styles"));
    }
}
