use ratatui::{buffer::Buffer, layout::Rect};
use serde_json::json;
use tetelestui::{
    registry::SchemaElementRegistry,
    runtime::{RuntimeCore, render_runtime_to_buffer},
    schema::ThemeRuntime,
};

#[test]
fn phase6_alias_gets_automatic_canonical_bundle() {
    let runtime = RuntimeCore::new(json!({
        "theme": {
            "style": {"focus":{"fg":"cyan","bg":"black"}},
            "styles": {"RatWidgetCheckbox":{"focus_style":"$style.focus"}}
        },
        "nodes": {"check":{"type":"rwCheckbox"}},
        "layers": [{"id":"body","root":"check"}]
    }))
    .unwrap();

    let resolved = runtime.resolved_schema().unwrap();
    assert_eq!(
        resolved["nodes"]["check"]["props"]["focus_style"],
        json!({"fg":"cyan","bg":"black"})
    );
}

#[test]
fn phase6_schema_codes_apply_auto_bundles_for_choice_and_advanced_table() {
    let runtime = RuntimeCore::new(json!({
        "theme": {
            "style": {"normal": {"fg":"white"}, "active":{"bg":"cyan"}},
            "styles": {
                "rwChoice": {"style":"$style.normal"},
                "yAdvancedTable": {"focus_style":"$style.active"}
            }
        },
        "nodes": {
            "choice": {"type":"rwChoice"},
            "table": {"type":"yAdvancedTable"}
        },
        "layers": [{"id":"body","root":{
            "type":"rLayout","children":[{"ref":"choice"},{"ref":"table"}]
        }}]
    }))
    .unwrap();
    let resolved = runtime.resolved_schema().unwrap();
    assert_eq!(
        resolved["nodes"]["choice"]["props"]["style"],
        json!({"fg":"white"})
    );
    assert_eq!(
        resolved["nodes"]["table"]["props"]["focus_style"],
        json!({"bg":"cyan"})
    );
}

#[test]
fn phase6_schema_code_overlays_canonical_bundle_without_losing_fields() {
    let runtime = RuntimeCore::new(json!({
        "theme": {"styles": {
            "RatWidgetChoice": {"style":{"fg":"white","bg":"black"},"focus_style":{"fg":"green"}},
            "rwChoice": {"style":{"fg":"yellow"},"select_style":{"bold":true}}
        }},
        "type":"rwChoice", "id":"choice", "props":{"style":{"bg":"blue"}}
    }))
    .unwrap();
    let props = &runtime.resolved_schema().unwrap()["props"];
    assert_eq!(props["style"], json!({"fg":"yellow","bg":"blue"}));
    assert_eq!(props["focus_style"], json!({"fg":"green"}));
    assert_eq!(props["select_style"], json!({"bold":true}));
}

#[test]
fn phase6_canonical_type_keeps_canonical_defaults() {
    let runtime = RuntimeCore::new(json!({
        "theme": {"styles": {
            "RatWidgetChoice": {"style":{"fg":"white"}},
            "rwChoice": {"style":{"fg":"yellow"}}
        }},
        "type":"RatWidgetChoice", "id":"choice"
    }))
    .unwrap();
    assert_eq!(
        runtime.resolved_schema().unwrap()["props"]["style"],
        json!({"fg":"white"})
    );
}

#[test]
fn phase6_explicit_nested_prop_only_overrides_supplied_fields() {
    let runtime = RuntimeCore::new(json!({
        "theme": {
            "style": {"focus":{"fg":"cyan","bg":"black","bold":true}},
            "styles": {"RatWidgetCheckbox":{"focus_style":"$style.focus"}}
        },
        "nodes": {
            "check":{"type":"rwCheckbox","props":{"focus_style":{"fg":"red"}}}
        },
        "layers": [{"id":"body","root":"check"}]
    }))
    .unwrap();

    assert_eq!(
        runtime.resolved_schema().unwrap()["nodes"]["check"]["props"]["focus_style"],
        json!({"fg":"red","bg":"black","bold":true})
    );
}

#[test]
fn phase6_root_style_selects_bundle_and_inline_style_patches_it() {
    let runtime = RuntimeCore::new(json!({
        "theme": {
            "style": {"normal":{"fg":"white"},"focus":{"fg":"cyan","bg":"black"}},
            "styles": {
                "base":{"style":"$style.normal","focus_style":"$style.focus"}
            }
        },
        "type":"rwCheckbox",
        "id":"root",
        "style":{"base":"base","focus_style":{"fg":"yellow"}}
    }))
    .unwrap();

    let props = &runtime.resolved_schema().unwrap()["props"];
    assert_eq!(props["style"], json!({"fg":"white"}));
    assert_eq!(props["focus_style"], json!({"fg":"yellow","bg":"black"}));
}

#[test]
fn phase6_runtime_overlay_wins_and_unset_reveals_theme_schema_value() {
    let mut runtime = RuntimeCore::new(json!({
        "theme": {
            "style": {"focus":{"fg":"cyan","bg":"black"}},
            "styles": {"RatWidgetCheckbox":{"focus_style":"$style.focus"}}
        },
        "nodes": {"check":{"type":"rwCheckbox","props":{"focus_style":{"fg":"red"}}}},
        "layers": [{"id":"body","root":"check"}]
    }))
    .unwrap();

    runtime.execute_action(&json!({
        "action":"prop.set", "target":"check", "path":"focus_style/bg", "value":"yellow"
    }));
    assert_eq!(
        runtime.resolved_schema().unwrap()["nodes"]["check"]["props"]["focus_style"],
        json!({"fg":"red","bg":"yellow"})
    );

    runtime.execute_action(&json!({
        "action":"prop.unset", "target":"check", "path":"focus_style/bg"
    }));
    assert_eq!(
        runtime.resolved_schema().unwrap()["nodes"]["check"]["props"]["focus_style"],
        json!({"fg":"red","bg":"black"})
    );
}

#[test]
fn phase6_rat_theme4_supplies_style_primitives_without_tetelestui_palette_table() {
    let theme = ThemeRuntime::from_schema(&json!({
        "theme":{"engine":"rat-theme4","palette":"Imperial"}
    }))
    .unwrap();
    assert!(theme.style("input").is_some());
    assert!(theme.style("focus").is_some());
}

#[test]
fn phase6_unknown_rat_theme4_palette_is_clear_error() {
    let err = ThemeRuntime::from_schema(&json!({
        "theme":{"engine":"rat-theme4","palette":"definitely-not-a-theme"}
    }))
    .unwrap_err();
    assert!(err.to_string().contains("unknown rat-theme4 palette/theme"));
}

#[test]
fn phase6_style_ref_resolves_only_from_concrete_style_namespace() {
    let theme = ThemeRuntime::from_schema(&json!({
        "theme": {
            "style":{"same":{"fg":"green"}},
            "styles":{"same":{"style":{"fg":"red"}}}
        }
    }))
    .unwrap();
    assert_eq!(
        theme.resolve_style_ref(&json!("$style.same")).unwrap(),
        Some(json!({"fg":"green"}))
    );
}

#[test]
fn phase6_picker_responsive_example_switches_layout_without_losing_widgets() {
    // The current picker is the single canonical responsive example. Its
    // external data files must be loaded along with the schema.
    let schema = tetelestui::schema::load_schema_value_from_path(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/app/user_group_path_picker.json"
    ))
    .unwrap();
    let mut runtime = RuntimeCore::new(schema).unwrap();

    runtime.set_viewport_size(70, 30).unwrap();
    assert_eq!(runtime.resolved.active_breakpoint(), Some("compact"));
    assert!(runtime.resolved.contains_id("picker_compact"));
    assert!(!runtime.resolved.contains_id("picker"));
    assert!(runtime.resolved.contains_id("selected_user"));
    assert!(runtime.resolved.contains_id("paths_table"));

    runtime.set_viewport_size(120, 30).unwrap();
    assert_eq!(runtime.resolved.active_breakpoint(), Some("wide"));
    assert!(runtime.resolved.contains_id("picker"));
    assert!(!runtime.resolved.contains_id("picker_compact"));
    assert!(runtime.resolved.contains_id("selected_user"));
    assert!(runtime.resolved.contains_id("paths_table"));
}

#[test]
fn phase6_main_playground_uses_new_theme_namespaces_and_renders_all_breakpoints() {
    let mut runtime = RuntimeCore::from_json_str(include_str!(
        "../examples/app/interactive_adapters_breakpoints.json"
    ))
    .unwrap();

    assert_eq!(runtime.theme.engine.as_deref(), Some("rat-theme4"));
    assert_eq!(runtime.theme.palette.as_deref(), Some("Imperial"));
    assert!(runtime.theme.style("panel").is_some());
    assert!(runtime.theme.styles.get("panel").is_none());

    for (width, breakpoint) in [(60, "small"), (100, "medium"), (160, "large")] {
        let area = Rect::new(0, 0, width, 40);
        let mut buffer = Buffer::empty(area);
        render_runtime_to_buffer(area, &mut buffer, &mut runtime).unwrap();
        assert_eq!(runtime.resolved.active_breakpoint(), Some(breakpoint));
    }
}

#[test]
fn phase6_registry_canonical_name_drives_bundle_lookup_not_alias_text() {
    let registry = SchemaElementRegistry::core();
    assert_eq!(
        registry.canonical_name("rwCheckbox"),
        Some("RatWidgetCheckbox")
    );
    assert_eq!(
        registry.canonical_name("rwTextInput"),
        Some("RatWidgetTextInput")
    );
}
