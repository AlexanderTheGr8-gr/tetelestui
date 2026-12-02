use ratatui::{
    buffer::Buffer,
    crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers},
    layout::Rect,
};
use serde_json::json;
use tetelestui::{
    builders::{rat_widget_file_dialog, rat_widget_msgdialog},
    registry::SchemaElementRegistry,
    runtime::{RuntimeCore, RuntimeWidgetAdapter, render_runtime_to_buffer},
};

fn render(runtime: &mut RuntimeCore, width: u16, height: u16) {
    let area = Rect::new(0, 0, width, height);
    let mut buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buffer, runtime).unwrap();
}

#[test]
fn dialogs_are_dynamic_persistent_registrations() {
    let registry = SchemaElementRegistry::core();
    for alias in ["rwFileDialog", "rwMsgDialog"] {
        let reg = registry
            .resolve(alias)
            .unwrap_or_else(|| panic!("missing {alias}"));
        let caps = reg.capabilities();
        assert!(caps.stateful, "{alias} must use NativeStateStore");
        assert!(caps.render, "{alias} must render through the registry");
        assert!(
            caps.state_projection,
            "{alias} must expose stable projection"
        );
        assert!(caps.event_handler, "{alias} must delegate upstream events");
    }
    assert_eq!(
        registry.resolve("rwFileDialog").unwrap().canonical_name(),
        "RatWidgetFileDialog"
    );
    assert_eq!(
        registry.resolve("rwMsgDialog").unwrap().canonical_name(),
        "RatWidgetMsgDialog"
    );
}

#[test]
fn file_dialog_uses_native_state_store_and_survives_hide_show() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{},"widgets":{"fd":{"active":true}}},
        "nodes":{"fd":{
            "type":"rwFileDialog",
            "focus":true,
            "state":{"active":"$/widgets/fd/active","mode":"open","path":"."},
            "props":{"width":"80%","height":"80%"}
        }},
        "layers":[{"id":"base","root":{"ref":"fd"}}]
    }))
    .unwrap();

    render(&mut runtime, 80, 24);
    let before = runtime
        .native_states
        .get::<rat_widget_file_dialog::RatWidgetFileDialogState>("fd")
        .unwrap() as *const _ as usize;
    assert!(
        runtime
            .native_states
            .get::<rat_widget_file_dialog::RatWidgetFileDialogState>("fd")
            .unwrap()
            .active()
    );

    runtime.execute_action(&json!({"action":"set","path":"$/widgets/fd/visible","value":false}));
    render(&mut runtime, 80, 24);
    runtime.execute_action(&json!({"action":"set","path":"$/widgets/fd/visible","value":true}));
    render(&mut runtime, 80, 24);

    let after = runtime
        .native_states
        .get::<rat_widget_file_dialog::RatWidgetFileDialogState>("fd")
        .unwrap() as *const _ as usize;
    assert_eq!(
        before, after,
        "hide/show must retain the same native FileDialog state"
    );
}

#[test]
fn file_dialog_cancel_is_translated_through_registered_upstream_handler() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"cancelled":false},"widgets":{"fd":{"active":true}}},
        "nodes":{"fd":{
            "type":"rwFileDialog",
            "focus":true,
            "state":{"active":"$/widgets/fd/active","mode":"open","path":"."},
            "on":{"cancel":{"action":"set","path":"$/data/cancelled","value":true}}
        }},
        "layers":[{"id":"base","root":{"ref":"fd"}}]
    }))
    .unwrap();
    render(&mut runtime, 80, 24);

    let _ = RuntimeWidgetAdapter::handle_crossterm_event(
        &mut runtime,
        Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
    );

    assert_eq!(runtime.state.get("$/data/cancelled"), Some(&json!(true)));
    assert_eq!(
        runtime.state.get("$/widgets/fd/active"),
        Some(&json!(false))
    );
    assert!(
        !runtime
            .native_states
            .get::<rat_widget_file_dialog::RatWidgetFileDialogState>("fd")
            .unwrap()
            .active()
    );
}

#[test]
fn msg_dialog_enter_translates_to_submit_and_persists_in_native_store() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"submitted":false},"widgets":{"msg":{"active":true}}},
        "nodes":{"msg":{
            "type":"rwMsgDialog",
            "focus":true,
            "state":{"active":"$/widgets/msg/active","title":"Hello","message":"World"},
            "on":{"submit":{"action":"set","path":"$/data/submitted","value":true}}
        }},
        "layers":[{"id":"base","root":{"ref":"msg"}}]
    }))
    .unwrap();
    render(&mut runtime, 80, 24);
    assert!(
        runtime
            .native_states
            .get::<rat_widget_msgdialog::RatWidgetMsgDialogState>("msg")
            .unwrap()
            .active()
    );

    let _ = RuntimeWidgetAdapter::handle_crossterm_event(
        &mut runtime,
        Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
    );

    assert_eq!(runtime.state.get("$/data/submitted"), Some(&json!(true)));
    assert_eq!(
        runtime.state.get("$/widgets/msg/active"),
        Some(&json!(false))
    );
    assert!(
        !runtime
            .native_states
            .get::<rat_widget_msgdialog::RatWidgetMsgDialogState>("msg")
            .unwrap()
            .active()
    );
}

#[test]
fn dialogs_compose_with_normal_layer_and_focus_policy() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"widgets":{"msg":{"active":true}}},
        "focus":{"groups":[{"id":"modal","order":10,"trap_focus":true}]},
        "nodes":{"msg":{
            "type":"rwMsgDialog",
            "focus":{"enabled":true,"group":"modal","order":1},
            "state":{"active":"$/widgets/msg/active","title":"Modal","message":"Normal composition"}
        }},
        "layers":[{"id":"modal","root":{"ref":"msg"}}]
    }))
    .unwrap();
    render(&mut runtime, 80, 24);
    assert_eq!(runtime.focus.current().map(|id| id.as_str()), Some("msg"));
    assert!(runtime.native_states.contains("msg"));
}

#[test]
fn no_file_dialog_special_storage_or_dialog_stack_architecture_survives() {
    let core = include_str!("../src/runtime/core.rs");
    let adapter = include_str!("../src/runtime/widget_adapter.rs");
    let cargo = include_str!("../Cargo.toml");
    assert!(!core.contains("file_dialog_states"));
    assert!(!adapter.contains("render_file_dialog_layer"));
    assert!(!adapter.contains("handle_file_dialog_crossterm_event"));
    assert!(!adapter.contains("WidgetKind::FileDialog"));
    assert!(!core.contains("DialogStack"));
    assert!(!cargo.contains("rat-dialog"));
}

#[test]
fn main_playground_uses_registered_file_dialog_alias_at_all_breakpoints() {
    let mut runtime = RuntimeCore::from_json_str(include_str!(
        "../examples/app/interactive_adapters_breakpoints.json"
    ))
    .unwrap();
    runtime.execute_action(
        &json!({"action":"set","path":"$/widgets/file_dialog/active","value":true}),
    );
    for (width, breakpoint) in [(60, "small"), (100, "medium"), (160, "large")] {
        render(&mut runtime, width, 40);
        assert_eq!(runtime.resolved.active_breakpoint(), Some(breakpoint));
        assert_eq!(
            runtime.native_states.type_name("file_dialog"),
            Some("RatWidgetFileDialog")
        );
    }
}
