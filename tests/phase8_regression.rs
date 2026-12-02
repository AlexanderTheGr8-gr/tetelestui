use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use serde_json::{Value, json};
use tetelestui::runtime::{RuntimeCore, RuntimeEvent};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

fn temp_path(stem: &str) -> PathBuf {
    let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "tetelestui_phase8_{}_{}_{}",
        std::process::id(),
        n,
        stem
    ))
}

fn file_runtime() -> RuntimeCore {
    RuntimeCore::new(json!({
        "state": {"data": {}},
        "app": {"permissions": ["write"]},
        "id": "root",
        "type": "rFill"
    }))
    .unwrap()
}

#[test]
fn file_output_infers_json_from_final_resolved_path_and_payload() {
    let path = temp_path("dynamic.json");
    let mut runtime = file_runtime();
    runtime
        .state
        .set("$/data/path", json!(path.to_string_lossy().to_string()));
    runtime.state.set("$/data/value", json!({"answer":42}));

    let outcomes = runtime.execute_action(&json!({
        "action":"file.output",
        "path":"$/data/path",
        "payload":"$/data/value"
    }));
    assert_eq!(outcomes[0].action, "file.output");
    assert!(outcomes[0].changed);
    let decoded: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(decoded, json!({"answer":42}));
    let _ = fs::remove_file(path);
}

#[test]
fn explicit_yaml_accepts_yml_without_double_extension() {
    let path = temp_path("document.yml");
    let mut runtime = file_runtime();
    let outcomes = runtime.execute_action(&json!({
        "action":"file.output",
        "path": path.to_string_lossy(),
        "payload": {"enabled":true},
        "format":"yaml"
    }));
    assert_eq!(
        outcomes[0].message.as_deref(),
        Some(path.to_string_lossy().as_ref())
    );
    assert!(path.exists());
    assert!(!PathBuf::from(format!("{}.yaml", path.to_string_lossy())).exists());
    let _ = fs::remove_file(path);
}

#[test]
fn explicit_format_appends_missing_extension_and_hjson_is_supported() {
    let base = temp_path("document");
    let expected = PathBuf::from(format!("{}.hjson", base.to_string_lossy()));
    let mut runtime = file_runtime();
    runtime.state.set("$/data/format", json!("hjson"));
    let outcomes = runtime.execute_action(&json!({
        "action":"file.output",
        "path": base.to_string_lossy(),
        "payload": {"value":7},
        "format":"$/data/format"
    }));
    assert_eq!(outcomes[0].action, "file.output");
    assert_eq!(
        outcomes[0].message.as_deref(),
        Some(expected.to_string_lossy().as_ref())
    );
    assert!(expected.exists());
    assert!(!fs::read_to_string(&expected).unwrap().is_empty());
    let _ = fs::remove_file(expected);
}

#[test]
fn unknown_extension_without_explicit_format_is_non_fatal_action_error() {
    let path = temp_path("document.unknown");
    let mut runtime = file_runtime();
    let outcomes = runtime.execute_action(&json!({
        "action":"file.output",
        "path": path.to_string_lossy(),
        "payload": 1
    }));
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].action, "error");
    assert!(!outcomes[0].changed);
    assert!(!path.exists());
}

#[test]
fn file_append_appends_another_encoded_value() {
    let path = temp_path("append.json");
    let mut runtime = file_runtime();
    for value in [1, 2] {
        let outcomes = runtime.execute_action(&json!({
            "action":"file.append",
            "path": path.to_string_lossy(),
            "payload": value
        }));
        assert_eq!(outcomes[0].action, "file.append");
    }
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains('1'));
    assert!(text.contains('2'));
    let _ = fs::remove_file(path);
}

// 8I acceptance tests continue below.

fn render(runtime: &mut RuntimeCore, width: u16, height: u16) {
    use ratatui::{buffer::Buffer, layout::Rect};
    use tetelestui::runtime::render_runtime_to_buffer;
    let area = Rect::new(0, 0, width, height);
    let mut buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buffer, runtime).unwrap();
}

#[test]
fn global_raw_capture_can_prevent_registered_text_input_default() {
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    use tetelestui::runtime::RuntimeWidgetAdapter;

    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"input":""}},
        "focus":{"initial":"input"},
        "on_global":{"key:a":{"action":"event.prevent_default"}},
        "nodes":{"input":{"type":"rwTextInput","focus":true}},
        "layers":[{"id":"base","root":{"ref":"input"}}]
    }))
    .unwrap();
    render(&mut runtime, 30, 3);

    let outcome = RuntimeWidgetAdapter::handle_crossterm_event(
        &mut runtime,
        Event::Key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE)),
    );
    assert!(outcome.handled);
    assert_eq!(runtime.state.get("$/data/input"), Some(&json!("")));
}

#[test]
fn repeat_and_release_raw_bindings_fire() {
    use tetelestui::runtime::KeyPhase;
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"repeat":false,"release":false}},
        "on_global":{
            "key:repeat:a":{"action":"set","target":"$/data/repeat","value":true},
            "key:release:a":{"action":"set","target":"$/data/release","value":true}
        },
        "id":"root","type":"rFill"
    }))
    .unwrap();

    runtime.dispatch_event(RuntimeEvent::raw_key("a".into(), vec![], KeyPhase::Repeat));
    runtime.dispatch_event(RuntimeEvent::raw_key("a".into(), vec![], KeyPhase::Release));
    assert_eq!(runtime.state.get("$/data/repeat"), Some(&json!(true)));
    assert_eq!(runtime.state.get("$/data/release"), Some(&json!(true)));
}

#[test]
fn physical_global_keys_and_paste_keep_their_crossterm_payload_without_a_native_handler() {
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
    use tetelestui::runtime::RuntimeWidgetAdapter;

    let mut runtime = RuntimeCore::new(json!({
        "id":"root", "type":"rFill",
        "state":{"data":{}},
        "on_global":{
            "key:escape":{"action":"set","target":"$/data/escape","value":true},
            "key:repeat:super+a":{"action":"set","target":"$/data/repeat","value":true},
            "key:release:a":{"action":"set","target":"$/data/release","value":true},
            "key:shift+tab":{"action":"set","target":"$/data/backtab","value":true},
            "paste":{"action":"set","target":"$/data/paste","value":"$data"}
        }
    }))
    .unwrap();
    for event in [
        Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
        Event::Key(KeyEvent::new_with_kind(
            KeyCode::Char('a'),
            KeyModifiers::SUPER,
            KeyEventKind::Repeat,
        )),
        Event::Key(KeyEvent::new_with_kind(
            KeyCode::Char('a'),
            KeyModifiers::NONE,
            KeyEventKind::Release,
        )),
        Event::Key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::NONE)),
        Event::Paste("example paste".into()),
    ] {
        RuntimeWidgetAdapter::handle_crossterm_event(&mut runtime, event);
    }
    for name in ["escape", "repeat", "release", "backtab"] {
        assert_eq!(
            runtime.state.get(&format!("$/data/{name}")),
            Some(&json!(true))
        );
    }
    assert_eq!(
        runtime.state.get("$/data/paste"),
        Some(&json!({"text":"example paste"}))
    );
}

#[test]
fn named_event_bubbles_through_ref_placement_parent() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"child":false,"parent":false}},
        "nodes":{
            "child":{"type":"rFill","on":{"probe":{"action":"set","target":"$/data/child","value":true}}}
        },
        "layers":[{"id":"base","root":{
            "id":"placement_parent","type":"yOverlay",
            "on":{"probe":{"action":"set","target":"$/data/parent","value":true}},
            "children":[{"ref":"child"}]
        }}]
    })).unwrap();

    runtime.dispatch_event(RuntimeEvent::named(
        "probe",
        Some("child".into()),
        json!({}),
    ));
    assert_eq!(runtime.state.get("$/data/child"), Some(&json!(true)));
    assert_eq!(runtime.state.get("$/data/parent"), Some(&json!(true)));
}

#[test]
fn emit_is_queued_and_does_not_recurse_dispatch_stack() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"pong":false}},
        "nodes":{"leaf":{"type":"rFill","on":{
            "ping":{"action":"emit","name":"pong","target":"leaf"},
            "pong":{"action":"set","target":"$/data/pong","value":true}
        }}},
        "layers":[{"id":"base","root":{"ref":"leaf"}}]
    }))
    .unwrap();

    runtime.dispatch_event(RuntimeEvent::named("ping", Some("leaf".into()), json!({})));
    assert_eq!(runtime.state.get("$/data/pong"), Some(&json!(true)));
}

#[test]
fn delayed_continuation_does_not_block_other_events() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"immediate":false,"delayed":false}},
        "on_global":{"key:x":{"action":"set","target":"$/data/immediate","value":true}},
        "id":"root","type":"rFill"
    }))
    .unwrap();

    runtime.execute_action(&json!({
        "action":"delay","ms":25,
        "actions":[{"action":"set","target":"$/data/delayed","value":true}]
    }));
    let pending = runtime.take_pending_timers();
    assert_eq!(pending.len(), 1);
    assert_eq!(runtime.state.get("$/data/delayed"), Some(&json!(false)));

    runtime.dispatch_event(RuntimeEvent::key("x"));
    assert_eq!(runtime.state.get("$/data/immediate"), Some(&json!(true)));
    assert_eq!(runtime.state.get("$/data/delayed"), Some(&json!(false)));

    runtime.resume_continuation(pending[0].continuation_id);
    assert_eq!(runtime.state.get("$/data/delayed"), Some(&json!(true)));
}

fn click_runtime() -> RuntimeCore {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"down":0,"up":0,"click":0}},
        "nodes":{"leaf":{"type":"rFill","on":{
            "mouse:down":{"action":"math.plus","target":"$/data/down","value":1},
            "mouse:up":{"action":"math.plus","target":"$/data/up","value":1},
            "mouse:click":{"action":"math.plus","target":"$/data/click","value":1}
        }}},
        "layers":[{"id":"base","root":{"ref":"leaf"}}]
    }))
    .unwrap();
    render(&mut runtime, 20, 5);
    runtime
}

#[test]
fn injected_click_expands_to_down_up_then_one_click() {
    let mut runtime = click_runtime();
    runtime.dispatch_event(RuntimeEvent::raw_injected(
        "mouse:click",
        None,
        json!({"button":"left","column":1,"row":1,"modifiers":[]}),
    ));
    assert_eq!(
        runtime.state.get("$/data/down").and_then(Value::as_f64),
        Some(1.0)
    );
    assert_eq!(
        runtime.state.get("$/data/up").and_then(Value::as_f64),
        Some(1.0)
    );
    assert_eq!(
        runtime.state.get("$/data/click").and_then(Value::as_f64),
        Some(1.0)
    );
}

#[test]
fn physical_down_up_synthesizes_click_without_double_activation() {
    use ratatui::crossterm::event::{
        Event, KeyModifiers, MouseButton, MouseEvent, MouseEventKind as CtMouseEventKind,
    };
    let mut runtime = click_runtime();
    for kind in [
        CtMouseEventKind::Down(MouseButton::Left),
        CtMouseEventKind::Up(MouseButton::Left),
    ] {
        runtime.dispatch_event(RuntimeEvent::from_crossterm(Event::Mouse(MouseEvent {
            kind,
            column: 1,
            row: 1,
            modifiers: KeyModifiers::NONE,
        })));
    }
    assert_eq!(
        runtime.state.get("$/data/down").and_then(Value::as_f64),
        Some(1.0)
    );
    assert_eq!(
        runtime.state.get("$/data/up").and_then(Value::as_f64),
        Some(1.0)
    );
    assert_eq!(
        runtime.state.get("$/data/click").and_then(Value::as_f64),
        Some(1.0)
    );
}

fn checkbox_runtime() -> RuntimeCore {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"checked":false}},
        "focus":{"initial":"checked"},
        "nodes":{"checked":{"type":"rwCheckbox","focus":true,"props":{"text":"Checked","behave_check":"single_click"}}},
        "layers":[{"id":"base","root":{"ref":"checked"}}]
    }))
    .unwrap();
    render(&mut runtime, 20, 3);
    runtime
}

#[test]
fn injected_click_replays_upstream_checkbox_down_up_exactly_once() {
    let mut runtime = checkbox_runtime();
    runtime.dispatch_event(RuntimeEvent::raw_injected(
        "mouse:click",
        None,
        json!({"button":"left","column":1,"row":0,"modifiers":[]}),
    ));
    assert_eq!(runtime.state.get("$/data/checked"), Some(&json!(true)));
}

#[test]
fn physical_checkbox_click_is_not_replayed_by_synthesized_click() {
    use ratatui::crossterm::event::{
        Event, KeyModifiers, MouseButton, MouseEvent, MouseEventKind as CtMouseEventKind,
    };
    let mut runtime = checkbox_runtime();
    for kind in [
        CtMouseEventKind::Down(MouseButton::Left),
        CtMouseEventKind::Up(MouseButton::Left),
    ] {
        runtime.dispatch_event(RuntimeEvent::from_crossterm(Event::Mouse(MouseEvent {
            kind,
            column: 1,
            row: 0,
            modifiers: KeyModifiers::NONE,
        })));
    }
    assert_eq!(runtime.state.get("$/data/checked"), Some(&json!(true)));
}
