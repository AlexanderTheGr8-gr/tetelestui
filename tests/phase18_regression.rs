use ratatui::{buffer::Buffer, layout::Rect};
use serde_json::Value;
use std::{
    fs,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tetelestui::{
    builders::universal::render_schema_tui_to_buffer_with_registry,
    registry::{NativeStateStore, SchemaElementRegistry},
    runtime::normalize_structural_schema,
};

const LEGACY_BUILTIN_TYPES: &[&str] = &[
    "Root",
    "Vertical",
    "Horizontal",
    "Group",
    "Ref",
    "SurfaceRef",
    "Util",
    "RangeOp",
    "Text",
    "Button",
    "Calendar",
    "Checkbox",
    "Choice",
    "Clipper",
    "Combobox",
    "DateInput",
    "DialogFrame",
    "FileDialog",
    "Form",
    "Hover",
    "LineNumber",
    "LineNumbers",
    "List",
    "Menu",
    "MenuLine",
    "MsgDialog",
    "NumberInput",
    "Paired",
    "Paragraph",
    "Popup",
    "Radio",
    "Shadow",
    "Slider",
    "Split",
    "Splitter",
    "StatusLine",
    "StatusLineStacked",
    "Tabbed",
    "Table",
    "TextArea",
    "TextInput",
    "TextInputMask",
    "Toolbar",
    "View",
    "Block",
    "BarChart",
    "Canvas",
    "Chart",
    "Clear",
    "Fill",
    "Gauge",
    "Line",
    "LineGauge",
    "Logo",
    "Mascot",
    "Monthly",
    "Scrollbar",
    "Sparkline",
    "Span",
    "Tabs",
];

#[test]
fn core_registry_claims_none_of_the_legacy_unprefixed_builtin_names() {
    let registry = SchemaElementRegistry::core();
    for name in LEGACY_BUILTIN_TYPES {
        assert_eq!(
            registry.canonical_name(name),
            None,
            "core still claims `{name}`"
        );
    }
}

#[test]
fn an_unprefixed_name_can_be_registered_and_rendered_by_a_user_registry() {
    let mut registry = SchemaElementRegistry::core();
    let called = Arc::new(AtomicBool::new(false));
    let rendered = Arc::clone(&called);
    registry
        .register_stateless("Button", &[], false, move |_area, _buf, _node| {
            rendered.store(true, Ordering::SeqCst);
            Ok(())
        })
        .unwrap();

    let area = Rect::new(0, 0, 8, 1);
    let mut buf = Buffer::empty(area);
    let mut states = NativeStateStore::default();
    render_schema_tui_to_buffer_with_registry(
        area,
        &mut buf,
        &serde_json::json!({"type":"Button","props":{}}),
        &registry,
        &mut states,
    )
    .unwrap();

    assert!(called.load(Ordering::SeqCst));
}

#[test]
fn structural_ref_acceptance_is_explicit_and_canonical() {
    let registry = SchemaElementRegistry::core();
    assert_eq!(registry.canonical_name("yRef"), Some("TetelestuiRef"));
    assert_eq!(
        registry.canonical_name("TetelestuiRef"),
        Some("TetelestuiRef")
    );
    assert_eq!(registry.canonical_name("Ref"), None);

    let mut schema = serde_json::json!({
        "children": [{"ref":"target"}, {"type":"yRef", "ref":"target"}],
        "nodes": {"target": {"type":"rFill"}}
    });
    normalize_structural_schema(&mut schema).unwrap();
    assert_eq!(schema["children"][0]["type"], "TetelestuiRef");
    assert_eq!(schema["children"][1]["type"], "TetelestuiRef");
}

#[test]
fn legacy_registry_is_only_a_facade_over_the_central_registry() {
    let source = include_str!("../src/registry_legacy.rs");
    assert!(source.contains("SchemaElementRegistry::core()"));
    assert!(!source.contains("match normalize_type"));
    assert!(!source.contains("looks_like_rat_widget"));
    assert!(!source.contains("\"Ratatui"));
    assert!(!source.contains("\"RatWidget"));
}

#[test]
fn universal_renderer_has_no_legacy_builtin_fallback() {
    let source = include_str!("../src/builders/universal.rs");
    assert!(source.contains(".resolve(ty)"));
    assert!(!source.contains("LegacyWidgetRegistry"));
    assert!(!source.contains("fallback"));
    assert!(!source.contains("looks_like_rat_widget"));
}

#[test]
fn public_choice_and_combobox_render_switches_are_gone() {
    for source in [
        include_str!("../src/builders/rat_widget_choice.rs"),
        include_str!("../src/builders/rat_widget_combobox.rs"),
    ] {
        assert!(!source.contains("render_control"));
        assert!(!source.contains("renderControl"));
        assert!(!source.contains("render_popup"));
        assert!(!source.contains("renderPopup"));
    }
}

fn inspect_active_schema(value: &Value, path: &str) {
    if let Some(obj) = value.as_object() {
        if let Some(ty) = obj.get("type").and_then(Value::as_str) {
            assert!(
                !LEGACY_BUILTIN_TYPES.contains(&ty),
                "legacy unprefixed type `{ty}` at {path}"
            );
        }
        if let Some(action) = obj.get("action").and_then(Value::as_str) {
            assert!(
                !matches!(
                    action,
                    "submit-quit" | "push" | "open_layer" | "close_layer" | "close_top_layer"
                ),
                "legacy action `{action}` at {path}"
            );
        }
        if obj.contains_key("id") && obj.contains_key("root") {
            for key in [
                "layout",
                "modal",
                "trap_focus",
                "close_on_esc",
                "close_on_outside_click",
            ] {
                assert!(
                    !obj.contains_key(key),
                    "legacy Layer field `{key}` at {path}"
                );
            }
        }
    }

    match value {
        Value::Object(obj) => {
            for (key, child) in obj {
                inspect_active_schema(child, &format!("{path}/{key}"));
            }
        }
        Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                inspect_active_schema(child, &format!("{path}/{index}"));
            }
        }
        Value::String(text) => {
            assert!(
                !(text.starts_with("$/widgets/") && text.ends_with("/focused")),
                "legacy focused-state mirror at {path}"
            );
        }
        _ => {}
    }
}

fn inspect_json_tree(path: &Path) {
    if path.is_dir() {
        for entry in fs::read_dir(path).unwrap() {
            inspect_json_tree(&entry.unwrap().path());
        }
        return;
    }
    if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
        return;
    }
    let text = fs::read_to_string(path).unwrap();
    let value: Value = serde_json::from_str(&text)
        .unwrap_or_else(|err| panic!("{} is not strict JSON: {err}", path.display()));
    inspect_active_schema(&value, &path.display().to_string());
}

#[test]
fn active_json_corpus_contains_no_phase18_legacy_vocabulary() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    inspect_json_tree(&root.join("examples"));
    inspect_json_tree(&root.join("Roadmap_Based_Schema_Example.json"));
}
