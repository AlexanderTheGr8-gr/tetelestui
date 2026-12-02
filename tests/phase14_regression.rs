use ratatui::{buffer::Buffer, layout::Rect};
use serde_json::json;
use tetelestui::{
    builders::{rat_widget_menu, rat_widget_toolbar},
    registry::SchemaElementRegistry,
    runtime::{RuntimeCore, render_runtime_to_buffer},
};

fn render(runtime: &mut RuntimeCore, width: u16, height: u16) {
    let area = Rect::new(0, 0, width, height);
    let mut buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buffer, runtime).unwrap();
}

#[test]
fn menu_toolbar_family_is_dynamic_and_canonical() {
    let registry = SchemaElementRegistry::core();
    for (alias, canonical) in [
        ("rwMenuLine", "RatWidgetMenuLine"),
        ("rwPopupMenu", "RatWidgetPopupMenu"),
        ("rwMenubar", "RatWidgetMenubar"),
        ("rwToolbar", "RatWidgetToolbar"),
    ] {
        let reg = registry
            .resolve(alias)
            .unwrap_or_else(|| panic!("missing {alias}"));
        assert_eq!(reg.canonical_name(), canonical);
        let caps = reg.capabilities();
        assert!(caps.stateful);
        assert!(caps.event_handler);
        assert!(caps.focus_projection);
    }
}

#[test]
fn popup_bearing_menu_toolbar_types_use_generic_surfaces() {
    let registry = SchemaElementRegistry::core();
    assert!(
        registry
            .surface_registration("rwPopupMenu", "popup")
            .is_some()
    );
    assert!(
        registry
            .surface_registration("rwMenubar", "popup")
            .is_some()
    );
    assert!(
        registry
            .surface_registration("rwToolbar", "collapsed_popup")
            .is_some()
    );
    assert!(
        registry
            .resolve("rwMenuLine")
            .unwrap()
            .surfaces_ref()
            .is_empty()
    );
}

#[test]
fn upstream_outcomes_translate_without_reimplementing_navigation() {
    use rat_widget::event::{MenuOutcome, Outcome};
    use rat_widget::toolbar::ToolbarOutcome;

    let (generic, named) = rat_widget_menu::menu_outcome_parts(MenuOutcome::Activated(2));
    assert_eq!(generic, Outcome::Changed);
    assert_eq!(named.unwrap().0, "submit");

    let (generic, named) = rat_widget_menu::menu_outcome_parts(MenuOutcome::MenuSelected(1, 3));
    assert_eq!(generic, Outcome::Changed);
    assert_eq!(named.unwrap().0, "change");

    let (generic, named) =
        rat_widget_toolbar::toolbar_outcome_parts(ToolbarOutcome::Checked(4, true));
    assert_eq!(generic, Outcome::Changed);
    assert_eq!(named.unwrap().0, "change");
}

#[test]
fn menu_line_and_menubar_render_through_native_store() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{}},
        "nodes":{
            "line":{"type":"rwMenuLine","props":{"items":["_File","_Edit","_View"]}},
            "bar":{"type":"rwMenubar","props":{"menus":[
                {"label":"_File","items":["_Open","_Save","_Quit"]},
                {"label":"_Help","items":["_About"]}
            ]}}
        },
        "layers":[{"id":"base","root":{"type":"rLayout","props":{"direction":"vertical"},"children":[{"ref":"line"},{"ref":"bar"}]}}]
    })).unwrap();
    render(&mut runtime, 80, 8);
    assert_eq!(
        runtime.native_states.type_name("line"),
        Some("RatWidgetMenuLine")
    );
    assert_eq!(
        runtime.native_states.type_name("bar"),
        Some("RatWidgetMenubar")
    );
}

#[test]
fn popup_menu_uses_surface_not_duplicate_widget_identity() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{}},
        "nodes":{"popup_menu":{
            "type":"rwPopupMenu",
            "state":{"active":true},
            "surfaces":{"popup":"popup"},
            "props":{"items":["_Open","_Save","_Quit"]}
        }},
        "layers":[
            {"id":"base","root":{"ref":"popup_menu"}},
            {"id":"popup","root":false}
        ]
    }))
    .unwrap();
    render(&mut runtime, 80, 24);
    assert_eq!(
        runtime.native_states.type_name("popup_menu"),
        Some("RatWidgetPopupMenu")
    );
    assert!(
        runtime
            .native_states
            .get::<rat_widget_menu::RatWidgetPopupMenuState>("popup_menu")
            .unwrap()
            .is_active()
    );
}

#[test]
fn toolbar_has_one_state_for_main_and_collapsed_surface() {
    let registry = SchemaElementRegistry::core();
    let reg = registry.resolve("rwToolbar").unwrap();
    assert!(reg.surfaces_ref().contains_key("collapsed_popup"));
    let state = rat_widget_toolbar::rat_widget_toolbar_state_from_value(&json!({})).unwrap();
    let projection = rat_widget_toolbar::rat_widget_toolbar_projection(&state);
    assert_eq!(projection["collapsed_popup_active"], false);
}

#[test]
fn legacy_handwritten_menu_dispatch_is_gone() {
    let adapter = include_str!("../src/runtime/widget_adapter.rs");
    assert!(!adapter.contains("WidgetKind::Menu"));
    assert!(!adapter.contains("fn handle_menu("));
    assert!(!adapter.contains("normalized.contains(\"menuline\")"));
}
