use serde_json::json;
use tetelestui::{
    builders::{rat_widget_dialog_frame, rat_widget_popup, rat_widget_splitter, rat_widget_tabbed},
    registry::SchemaElementRegistry,
    runtime::{RuntimeCore, RuntimeWidgetAdapter, render_runtime_to_buffer},
};

fn render(runtime: &mut RuntimeCore, width: u16, height: u16) {
    use ratatui::{buffer::Buffer, layout::Rect};
    let area = Rect::new(0, 0, width, height);
    let mut buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buffer, runtime).unwrap();
}

#[test]
fn phase11_containers_are_registered_stateful_container_capabilities() {
    let registry = SchemaElementRegistry::core();
    for alias in ["rwSplitter", "rwTabbed", "rwDialogFrame", "rwPopup"] {
        let registration = registry
            .resolve(alias)
            .unwrap_or_else(|| panic!("missing {alias}"));
        let caps = registration.capabilities();
        assert!(caps.stateful, "{alias} must have persistent native state");
        assert!(
            caps.children_layout,
            "{alias} must delegate schema-child placement through registry capability"
        );
    }
    assert!(
        registry
            .resolve("rwSplitter")
            .unwrap()
            .capabilities()
            .children_after_render
    );
    assert!(
        registry
            .resolve("rwTabbed")
            .unwrap()
            .capabilities()
            .children_after_render
    );
    assert!(
        registry
            .resolve("rwTabbed")
            .unwrap()
            .capabilities()
            .active_children
    );
}

#[test]
fn splitter_uses_upstream_pane_areas_and_persistent_state() {
    let mut runtime = RuntimeCore::new(json!({
        "nodes":{"split":{"type":"rwSplitter","focus":true,"props":{
            "direction":"horizontal","constraints":["percentage:50","percentage:50"]
        },"children":[
            {"id":"left","type":"rFill","props":{"symbol":"L"}},
            {"id":"right","type":"rFill","props":{"symbol":"R"}}
        ]}},
        "layers":[{"id":"base","root":{"ref":"split"}}]
    }))
    .unwrap();
    render(&mut runtime, 60, 12);
    let state = runtime
        .native_states
        .get::<rat_widget_splitter::RatWidgetSplitterState>("split")
        .unwrap();
    assert_eq!(state.widget_areas.len(), 2);
    assert!(state.widget_areas.iter().all(|area| area.width > 0));
}

#[test]
fn tabbed_only_selected_child_is_runtime_active_and_selection_persists() {
    let mut runtime = RuntimeCore::new(json!({
        "nodes":{"tabs":{"type":"rwTabbed","focus":true,"state":{"selected":0},
            "props":{"tabs":["One","Two"]},
            "children":[
                {"id":"one","type":"rFill","bind":"$/data/one"},
                {"id":"two","type":"rFill","bind":"$/data/two"}
            ]}},
        "state":{"data":{"one":1,"two":2}},
        "layers":[{"id":"base","root":{"ref":"tabs"}}]
    }))
    .unwrap();
    render(&mut runtime, 60, 12);
    assert!(runtime.resolved.contains_id("one"));
    assert!(!runtime.resolved.contains_id("two"));
    assert!(runtime.bindings.binding_for("one").is_some());
    assert!(runtime.bindings.binding_for("two").is_none());

    runtime
        .native_states
        .get_mut::<rat_widget_tabbed::RatWidgetTabbedState>("tabs")
        .unwrap()
        .select(Some(1));
    runtime.sync_common_fields().unwrap();
    assert!(!runtime.resolved.contains_id("one"));
    assert!(runtime.resolved.contains_id("two"));
    assert!(runtime.bindings.binding_for("one").is_none());
    assert!(runtime.bindings.binding_for("two").is_some());
    render(&mut runtime, 60, 12);
    assert_eq!(
        runtime
            .native_states
            .get::<rat_widget_tabbed::RatWidgetTabbedState>("tabs")
            .unwrap()
            .selected(),
        Some(1)
    );
}

#[test]
fn tabbed_extra_ctrl_tab_keymap_changes_selection() {
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    let mut runtime = RuntimeCore::new(json!({
        "focus":{"initial":"tabs"},
        "nodes":{"tabs":{"type":"rwTabbed","focus":true,"state":{"selected":0},
            "props":{"tabs":["One","Two"]},"children":[
                {"id":"one","type":"rFill"},{"id":"two","type":"rFill"}
            ]}},
        "layers":[{"id":"base","root":{"ref":"tabs"}}]
    }))
    .unwrap();
    render(&mut runtime, 60, 12);
    RuntimeWidgetAdapter::handle_crossterm_event(
        &mut runtime,
        Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::CONTROL)),
    );
    assert_eq!(
        runtime
            .native_states
            .get::<rat_widget_tabbed::RatWidgetTabbedState>("tabs")
            .unwrap()
            .selected(),
        Some(1)
    );
    assert!(runtime.resolved.contains_id("two"));
}

#[test]
fn dialog_frame_child_uses_upstream_widget_area_and_ok_is_named_event() {
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"ok":false}},
        "focus":{"initial":"dialog"},
        "nodes":{"dialog":{"type":"rwDialogFrame","focus":true,
            "props":{"ok_text":"OK","cancel_text":"Cancel"},
            "children":[{"id":"content","type":"rFill"}],
            "on":{"ok":{"action":"set","target":"$/data/ok","value":true}}
        }},
        "layers":[{"id":"base","root":{"ref":"dialog"}}]
    }))
    .unwrap();
    render(&mut runtime, 60, 14);
    let state = runtime
        .native_states
        .get::<rat_widget_dialog_frame::RatWidgetDialogFrameState>("dialog")
        .unwrap();
    assert!(state.widget_area.width > 0 && state.widget_area.height > 0);

    runtime
        .native_states
        .get_mut::<rat_widget_dialog_frame::RatWidgetDialogFrameState>("dialog")
        .unwrap()
        .ok
        .focus
        .set(true);
    RuntimeWidgetAdapter::handle_crossterm_event(
        &mut runtime,
        Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
    );
    assert_eq!(runtime.state.get("$/data/ok"), Some(&json!(true)));
}

#[test]
fn popup_uses_upstream_area_for_arbitrary_schema_child() {
    let mut runtime = RuntimeCore::new(json!({
        "nodes":{"popup":{"type":"rwPopup","state":{"active":true},
            "props":{"constraint":{"type":"position","x":3,"y":2}},
            "children":[{"id":"inside","type":"rFill"}]
        }},
        "layers":[{"id":"base","root":{"ref":"popup"}}]
    }))
    .unwrap();
    render(&mut runtime, 40, 10);
    let state = runtime
        .native_states
        .get::<rat_widget_popup::RatWidgetPopupState>("popup")
        .unwrap();
    assert!(state.area.width > 0 || state.area.height > 0);
}

#[test]
fn phase11_containers_do_not_reenter_legacy_widgetkind_dispatch() {
    let source = include_str!("../src/runtime/widget_adapter.rs");
    for stale in [
        "WidgetKind::Splitter",
        "WidgetKind::Tabbed",
        "WidgetKind::DialogFrame",
        "WidgetKind::Popup",
    ] {
        assert!(
            !source.contains(stale),
            "legacy Phase-11 dispatch survived: {stale}"
        );
    }
}
