use serde_json::json;
use tetelestui::{
    builders::{rat_widget_text_input, rat_widget_text_input_mask},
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
fn all_phase9_widgets_are_dynamic_persistent_upstream_registrations() {
    let registry = SchemaElementRegistry::core();
    for (alias, canonical) in [
        ("rwCheckbox", "RatWidgetCheckbox"),
        ("rwButton", "RatWidgetButton"),
        ("rwSlider", "RatWidgetSlider"),
        ("rwNumberInput", "RatWidgetNumberInput"),
        ("rwDateInput", "RatWidgetDateInput"),
        ("rwTextInput", "RatWidgetTextInput"),
        ("rwTextInputMask", "RatWidgetTextInputMask"),
        ("rwTextArea", "RatWidgetTextArea"),
        ("rwRadio", "RatWidgetRadio"),
        ("rwList", "RatWidgetList"),
        ("rwParagraph", "RatWidgetParagraph"),
        ("rwCalendar", "RatWidgetCalendar"),
    ] {
        let registration = registry
            .resolve(alias)
            .unwrap_or_else(|| panic!("missing {alias}"));
        assert_eq!(registration.canonical_name(), canonical);
        let capabilities = registration.capabilities();
        assert!(
            capabilities.stateful,
            "{alias} must own persistent native state"
        );
        assert!(capabilities.render, "{alias} must use registered rendering");
        assert!(
            capabilities.event_handler,
            "{alias} must use upstream event handling"
        );
    }
}

#[test]
fn text_input_native_state_survives_hide_show() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"input":"seed"}},
        "nodes":{"input":{"type":"rwTextInput","focus":true}},
        "layers":[{"id":"base","root":{"ref":"input"}}]
    }))
    .unwrap();
    render(&mut runtime, 30, 3);
    let before = runtime
        .native_states
        .get::<rat_widget_text_input::RatWidgetTextInputState>("input")
        .unwrap() as *const _;

    runtime.state.set("$/widgets/input/visible", json!(false));
    runtime.sync_common_fields().unwrap();
    render(&mut runtime, 30, 3);
    runtime.state.set("$/widgets/input/visible", json!(true));
    runtime.sync_common_fields().unwrap();
    render(&mut runtime, 30, 3);

    let after = runtime
        .native_states
        .get::<rat_widget_text_input::RatWidgetTextInputState>("input")
        .unwrap() as *const _;
    assert_eq!(before, after);
    assert_eq!(
        runtime.registered_value("input").unwrap(),
        Some(json!("seed"))
    );
}

#[test]
fn masked_input_has_its_own_native_state_type() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"mask":"1234"}},
        "nodes":{"mask":{"type":"rwTextInputMask","focus":true,"props":{"mask":"0000"}}},
        "layers":[{"id":"base","root":{"ref":"mask"}}]
    }))
    .unwrap();
    render(&mut runtime, 30, 3);

    assert_eq!(
        runtime.native_states.type_name("mask"),
        Some("RatWidgetTextInputMask")
    );
    assert!(
        runtime
            .native_states
            .get::<rat_widget_text_input_mask::RatWidgetTextInputMaskState>("mask")
            .is_some()
    );
    assert!(
        runtime
            .native_states
            .get::<rat_widget_text_input::RatWidgetTextInputState>("mask")
            .is_none()
    );
}

#[test]
fn upstream_text_input_round_trips_binding_and_emits_change() {
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"input":"","changed":false}},
        "focus":{"initial":"input"},
        "nodes":{"input":{"type":"rwTextInput","focus":true,"on":{
            "change":{"action":"set","target":"$/data/changed","value":true}
        }}},
        "layers":[{"id":"base","root":{"ref":"input"}}]
    }))
    .unwrap();
    render(&mut runtime, 30, 3);

    RuntimeWidgetAdapter::handle_crossterm_event(
        &mut runtime,
        Event::Key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)),
    );
    assert_eq!(runtime.state.get("$/data/input"), Some(&json!("x")));
    assert_eq!(runtime.state.get("$/data/changed"), Some(&json!(true)));
}

#[test]
fn upstream_button_pressed_translates_to_submit() {
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"submitted":false}},
        "focus":{"initial":"button"},
        "nodes":{"button":{"type":"rwButton","focus":true,"props":{"text":"Go"},"on":{
            "submit":{"action":"set","target":"$/data/submitted","value":true}
        }}},
        "layers":[{"id":"base","root":{"ref":"button"}}]
    }))
    .unwrap();
    render(&mut runtime, 30, 3);

    RuntimeWidgetAdapter::handle_crossterm_event(
        &mut runtime,
        Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
    );
    let mut release = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
    release.kind = KeyEventKind::Release;
    RuntimeWidgetAdapter::handle_crossterm_event(&mut runtime, Event::Key(release));
    assert_eq!(runtime.state.get("$/data/submitted"), Some(&json!(true)));
}

#[test]
fn upstream_slider_writes_bound_value() {
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"slider":3}},
        "focus":{"initial":"slider"},
        "nodes":{"slider":{"type":"rwSlider","focus":true,"props":{"range":[0,10],"step":1}}},
        "layers":[{"id":"base","root":{"ref":"slider"}}]
    }))
    .unwrap();
    render(&mut runtime, 30, 3);

    RuntimeWidgetAdapter::handle_crossterm_event(
        &mut runtime,
        Event::Key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE)),
    );
    assert_eq!(runtime.state.get("$/data/slider"), Some(&json!(4)));
}

#[test]
fn migrated_widgets_are_absent_from_legacy_widgetkind_dispatch() {
    let source = include_str!("../src/runtime/widget_adapter.rs");
    for stale in [
        "WidgetKind::TextInput",
        "WidgetKind::TextArea",
        "WidgetKind::Checkbox",
        "WidgetKind::Button",
        "WidgetKind::Radio",
        "WidgetKind::Calendar",
        "WidgetKind::DateInput",
        "WidgetKind::List",
        "WidgetKind::NumberInput",
        "WidgetKind::Slider",
        "fn handle_text(",
        "fn handle_checkbox(",
        "fn handle_button(",
        "fn handle_radio(",
        "fn handle_calendar(",
        "fn handle_date_input(",
        "fn handle_number_input(",
        "fn handle_slider(",
    ] {
        assert!(
            !source.contains(stale),
            "legacy Phase-9 path survived: {stale}"
        );
    }
}
