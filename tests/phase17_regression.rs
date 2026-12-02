use serde_json::Value;
use std::{fs, path::Path};
use tetelestui::registry::SchemaElementRegistry;

const CANONICAL_ALIASES: &[(&str, &str)] = &[
    ("rBarChart", "RatatuiBarChart"),
    ("rBlock", "RatatuiBlock"),
    ("rCanvas", "RatatuiCanvas"),
    ("rChart", "RatatuiChart"),
    ("rClear", "RatatuiClear"),
    ("rFill", "RatatuiFill"),
    ("rGauge", "RatatuiGauge"),
    ("rLayout", "RatatuiLayout"),
    ("rLine", "RatatuiLine"),
    ("rLineGauge", "RatatuiLineGauge"),
    ("rList", "RatatuiList"),
    ("rLogo", "RatatuiLogo"),
    ("rMascot", "RatatuiMascot"),
    ("rMonthly", "RatatuiMonthly"),
    ("rParagraph", "RatatuiParagraph"),
    ("rScrollbar", "RatatuiScrollbar"),
    ("rSparkline", "RatatuiSparkline"),
    ("rSpan", "RatatuiSpan"),
    ("rTable", "RatatuiTable"),
    ("rTabs", "RatatuiTabs"),
    ("rwButton", "RatWidgetButton"),
    ("rwCalendar", "RatWidgetCalendar"),
    ("rwCheckbox", "RatWidgetCheckbox"),
    ("rwChoice", "RatWidgetChoice"),
    ("rwClipper", "RatWidgetClipper"),
    ("rwCombobox", "RatWidgetCombobox"),
    ("rwDateInput", "RatWidgetDateInput"),
    ("rwDialogFrame", "RatWidgetDialogFrame"),
    ("rwFileDialog", "RatWidgetFileDialog"),
    ("rwForm", "RatWidgetForm"),
    ("rwHover", "RatWidgetHover"),
    ("rwLineNumber", "RatWidgetLineNumber"),
    ("rwList", "RatWidgetList"),
    ("rwMenuLine", "RatWidgetMenuLine"),
    ("rwMenubar", "RatWidgetMenubar"),
    ("rwMsgDialog", "RatWidgetMsgDialog"),
    ("rwNumberInput", "RatWidgetNumberInput"),
    ("rwPaired", "RatWidgetPaired"),
    ("rwParagraph", "RatWidgetParagraph"),
    ("rwPopup", "RatWidgetPopup"),
    ("rwPopupMenu", "RatWidgetPopupMenu"),
    ("rwRadio", "RatWidgetRadio"),
    ("rwShadow", "RatWidgetShadow"),
    ("rwSlider", "RatWidgetSlider"),
    ("rwSplitter", "RatWidgetSplitter"),
    ("rwStatusLine", "RatWidgetStatusLine"),
    ("rwStatusLineStacked", "RatWidgetStatusLineStacked"),
    ("rwTabbed", "RatWidgetTabbed"),
    ("rwTable", "RatWidgetTable"),
    ("rwTextArea", "RatWidgetTextArea"),
    ("rwTextInput", "RatWidgetTextInput"),
    ("rwTextInputMask", "RatWidgetTextInputMask"),
    ("rwToolbar", "RatWidgetToolbar"),
    ("rwView", "RatWidgetView"),
    ("yAbsolute", "TetelestuiAbsolute"),
    ("yAdvancedTable", "TetelestuiAdvancedTable"),
    ("yMargin", "TetelestuiMargin"),
    ("yOverlay", "TetelestuiOverlay"),
    ("yRef", "TetelestuiRef"),
    ("ySurfaceRef", "TetelestuiSurfaceRef"),
];

#[test]
fn all_roadmap_aliases_resolve_to_their_canonical_names() {
    let registry = SchemaElementRegistry::core();
    assert_eq!(CANONICAL_ALIASES.len(), 60);
    for (alias, canonical) in CANONICAL_ALIASES {
        assert_eq!(registry.canonical_name(alias), Some(*canonical), "{alias}");
        assert_eq!(
            registry.canonical_name(canonical),
            Some(*canonical),
            "{canonical}"
        );
    }
}

#[test]
fn core_registry_leaves_unprefixed_names_for_users() {
    let mut registry = SchemaElementRegistry::core();
    for name in [
        "Button",
        "List",
        "Table",
        "Layout",
        "Paragraph",
        "Block",
        "Choice",
    ] {
        assert_eq!(registry.canonical_name(name), None, "core claimed `{name}`");
        registry
            .register_stateless(name, &[], false, |_area, _buf, _node| Ok(()))
            .unwrap();
        assert_eq!(registry.canonical_name(name), Some(name));
    }
}

#[test]
fn conditional_builder_entrypoints_recognize_explicit_aliases() {
    for (source, alias) in [
        (include_str!("../src/builders/barchart.rs"), "rBarChart"),
        (include_str!("../src/builders/calendar.rs"), "rMonthly"),
        (include_str!("../src/builders/canvas.rs"), "rCanvas"),
        (include_str!("../src/builders/chart.rs"), "rChart"),
        (include_str!("../src/builders/clear.rs"), "rClear"),
        (include_str!("../src/builders/line.rs"), "rLine"),
        (include_str!("../src/builders/span.rs"), "rSpan"),
        (include_str!("../src/builders/tabs.rs"), "rTabs"),
        (
            include_str!("../src/builders/rat_widget_choice.rs"),
            "rwChoice",
        ),
        (
            include_str!("../src/builders/rat_widget_combobox.rs"),
            "rwCombobox",
        ),
        (
            include_str!("../src/builders/rat_widget_dialog_frame.rs"),
            "rwDialogFrame",
        ),
        (
            include_str!("../src/builders/rat_widget_line_number.rs"),
            "rwLineNumber",
        ),
        (
            include_str!("../src/builders/rat_widget_menu.rs"),
            "rwMenuLine",
        ),
        (
            include_str!("../src/builders/rat_widget_paired.rs"),
            "rwPaired",
        ),
        (
            include_str!("../src/builders/rat_widget_popup.rs"),
            "rwPopup",
        ),
        (
            include_str!("../src/builders/rat_widget_shadow.rs"),
            "rwShadow",
        ),
        (
            include_str!("../src/builders/rat_widget_splitter.rs"),
            "rwSplitter",
        ),
        (
            include_str!("../src/builders/rat_widget_statusline.rs"),
            "rwStatusLine",
        ),
        (
            include_str!("../src/builders/rat_widget_statusline_stacked.rs"),
            "rwStatusLineStacked",
        ),
        (
            include_str!("../src/builders/rat_widget_tabbed.rs"),
            "rwTabbed",
        ),
        (
            include_str!("../src/builders/rat_widget_toolbar.rs"),
            "rwToolbar",
        ),
    ] {
        assert!(
            source.contains(alias),
            "builder entrypoint does not recognize {alias}"
        );
    }
}

#[test]
fn temporary_list_dispatch_heuristic_is_gone() {
    for source in [
        include_str!("../src/builders/universal.rs"),
        include_str!("../src/registry_legacy.rs"),
    ] {
        assert!(!source.contains("looks_like_rat_widget_list"));
        assert!(!source.contains("has_state_key"));
        assert!(!source.contains("has_props_key"));
    }
}

fn inspect_schema(value: &Value, where_: &str) {
    if let Some(obj) = value.as_object() {
        if let Some(type_name) = obj.get("type").and_then(Value::as_str) {
            const STALE_TYPES: &[&str] = &[
                "Root",
                "Vertical",
                "Horizontal",
                "Group",
                "Ref",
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
                "LineNumbers",
                "List",
                "MenuLine",
                "MsgDialog",
                "NumberInput",
                "Paired",
                "Paragraph",
                "Popup",
                "Shadow",
                "Slider",
                "Split",
                "StatusLine",
                "StatusLineStacked",
                "Tabbed",
                "Table",
                "Text",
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
                "LineGauge",
                "Logo",
                "Mascot",
                "Monthly",
                "Scrollbar",
                "Sparkline",
                "Span",
                "Tabs",
            ];
            assert!(
                !STALE_TYPES.contains(&type_name),
                "stale type `{type_name}` at {where_}"
            );
        }
        if let Some(action) = obj.get("action").and_then(Value::as_str) {
            assert!(
                !matches!(
                    action,
                    "submit-quit" | "push" | "open_layer" | "close_layer"
                ),
                "stale action `{action}` at {where_}"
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
                    "legacy layer field `{key}` at {where_}"
                );
            }
        }
    }

    match value {
        Value::Object(obj) => {
            for (key, child) in obj {
                inspect_schema(child, &format!("{where_}/{key}"));
            }
        }
        Value::Array(values) => {
            for (index, child) in values.iter().enumerate() {
                inspect_schema(child, &format!("{where_}/{index}"));
            }
        }
        Value::String(text) => {
            assert!(
                !text.contains("$/widgets/") || !text.ends_with("/focused"),
                "focused mirror at {where_}"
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
    inspect_schema(&value, &path.display().to_string());
}

#[test]
fn every_json_example_uses_phase17_vocabulary() {
    inspect_json_tree(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples")
            .as_path(),
    );
    inspect_json_tree(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("Roadmap_Based_Schema_Example.json")
            .as_path(),
    );
}

#[test]
fn canonical_reference_exercises_every_target_alias() {
    let reference = include_str!("../Roadmap_Based_Schema_Example.json");
    for (alias, _) in CANONICAL_ALIASES {
        assert!(
            reference.contains(&format!("\"type\": \"{alias}\"")),
            "reference misses {alias}"
        );
    }
}

#[test]
fn interactive_breakpoints_uses_dynamic_surfaces_without_duplicate_popup_nodes() {
    let schema: Value = serde_json::from_str(include_str!(
        "../examples/app/interactive_adapters_breakpoints.json"
    ))
    .unwrap();
    assert!(schema.get("type").is_none());
    let nodes = schema["nodes"].as_object().unwrap();
    assert!(nodes.get("role_choice_popup").is_none());
    assert!(nodes.get("role_combo_popup").is_none());
    assert_eq!(nodes["role_choice"]["type"], "rwChoice");
    assert_eq!(
        nodes["role_choice"]["surfaces"]["popup"],
        "role_choice_popup_layer"
    );
    assert_eq!(nodes["role_combo"]["type"], "rwCombobox");
    assert_eq!(
        nodes["role_combo"]["surfaces"]["popup"],
        "role_combo_popup_layer"
    );
}
