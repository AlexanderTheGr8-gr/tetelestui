use ratatui::{buffer::Buffer, layout::Rect};
use serde_json::{Value, json};
use tetelestui::{
    registry::SchemaElementRegistry,
    runtime::{BindingSet, RuntimeCore, RuntimeEvent, RuntimeState, render_runtime_to_buffer},
    schema::load_schema_value_from_inline_source,
};

fn schema() -> Value {
    json!({
        "state":{"data":{"count":1}},
        "focus":{"initial":"a"},
        "nodes":{
            "a":{"type":"rwTextInput", "focus":true},
            "b":{"type":"rwTextInput", "focus":true}
        },
        "layers":[{"id":"base", "root":{
            "type":"rLayout", "props":{"direction":"vertical", "constraints":["len:3","fill"]},
            "children":[{"ref":"a"},{"ref":"b"}]
        }}],
        "on":{"key:escape":"quit"}
    })
}

#[test]
fn only_schema_mutation_boundaries_reject_managed_state() {
    let mut runtime = RuntimeCore::new(schema()).unwrap();
    runtime.set_viewport_size(80, 24).unwrap();
    let state = runtime.state.snapshot();
    for action in [
        json!({"action":"set", "target":"$/runtime/focused", "value":"b"}),
        json!({"action":"unset", "target":"$/state/focused"}),
        json!({"action":"set", "target":"$/runtime/focused/sub", "value":true}),
        json!({"action":"set", "target":"$/runtime", "value":{}}),
        json!({"action":"unset", "target":"$/runtime"}),
        json!({"action":"set", "path":"$/runtime/area", "value":{}}),
        json!({"action":"math.plus", "target":"$/runtime/area/width", "value":1}),
        json!({"action":"toggle", "target":"$/runtime/breakpoints/active"}),
        json!({"action":"array.push", "target":"$/runtime/events", "value":1}),
        json!({"action":"array.pop", "target":"$/runtime/events"}),
        json!({"action":"array.insert", "target":"$/runtime/events", "value":1}),
        json!({"action":"array.remove", "target":"$/runtime/events"}),
        json!({"action":"set", "target":"$/data", "value":123}),
        json!({"action":"set", "target":"$/widgets", "value":[]}),
    ] {
        let outcomes = runtime.execute_action(&action);
        assert_eq!(outcomes[0].action, "error", "{action}");
        assert!(!outcomes[0].changed);
        assert_eq!(runtime.state.snapshot(), state, "{action}");
    }
    for action in [
        json!({"action":"set", "target":"$/runtime/config/name", "value":"test"}),
        json!({"action":"set", "target":"$/runtime/groups/test/visible", "value":false}),
        json!({"action":"set", "target":"$/widgets/a/custom", "value":[1,2]}),
        json!({"action":"math.plus", "target":"$/data/count", "value":2}),
        json!({"action":"focus", "target":"b"}),
    ] {
        let outcomes = runtime.execute_action(&action);
        assert_ne!(outcomes[0].action, "error", "{action}");
    }
    assert_eq!(runtime.state.get("$/runtime/focused"), Some(&json!("b")));
    assert_eq!(
        runtime.state.get("$/runtime/config/name"),
        Some(&json!("test"))
    );
    assert_eq!(
        runtime.state.get("$/runtime/groups/test/visible"),
        Some(&json!(false))
    );
    assert_eq!(
        runtime.state.get("$/data/count").and_then(Value::as_f64),
        Some(3.0)
    );
    runtime.execute_action(
        &json!({"action":"set", "target":"$/runtime/layers/base/visible", "value":false}),
    );
    assert!(!runtime.layers.is_visible("base"));
    // Internal setters are unchanged. Real viewport/focus synchronization works.
    runtime.set_viewport_size(100, 30).unwrap();
    assert_eq!(runtime.state.get("$/runtime/area/width"), Some(&json!(100)));
    let mut state = RuntimeState::default();
    assert!(state.set("$/runtime/focused", json!("trusted")));
    assert_eq!(state.focused().unwrap().as_str(), "trusted");
    assert!(
        state
            .set_from_schema("$/data", json!({"valid":true}))
            .unwrap()
    );
    assert!(state.unset_from_schema("$/data").unwrap());
    assert_eq!(state.data, json!({}));
}

#[test]
fn schema_binding_writes_cannot_modify_mirrors() {
    let bindings = BindingSet::from_schema(&json!({
        "id":"input", "type":"rwTextInput", "bind":"$/runtime/focused"
    }));
    let mut state = RuntimeState::default();
    state.set("$/runtime/focused", json!("original"));
    assert!(
        bindings
            .try_write_value(&mut state, "input", json!("wrong"))
            .is_err()
    );
    assert!(!bindings.write_value(&mut state, "input", json!("wrong")));
    assert_eq!(state.focused().unwrap().as_str(), "original");
}

fn temp_dir(label: &str) -> std::path::PathBuf {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "tetelestui-{label}-{}-{unique}",
        std::process::id()
    ))
}

#[test]
fn app_logs_records_action_errors_messages_and_warnings_without_debug_mode() {
    let dir = temp_dir("app-log");
    let path = dir.join("nested/app.jsonl");
    let mut schema = schema();
    schema["app"] = json!({"logs":path});
    let mut runtime = RuntimeCore::new(schema).unwrap();
    runtime.execute_action(&json!({"action":"set", "target":"$/runtime/focused", "value":"b"}));
    runtime.execute_action(&json!({"action":"log", "level":"info", "message":"Hello\nWorld"}));
    runtime.execute_action(&json!({"action":"math.divide", "target":"$/data/count", "value":0}));
    let contents = std::fs::read_to_string(&path).unwrap();
    let records: Vec<Value> = contents
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert!(records.iter().any(|entry| entry["level"] == "error"
        && entry["message"].as_str().unwrap().contains("read-only")));
    assert!(
        records
            .iter()
            .any(|entry| entry["level"] == "info" && entry["message"] == "Hello\nWorld")
    );
    assert!(records.iter().any(|entry| {
        entry["level"] == "warning"
            && entry["message"]
                .as_str()
                .unwrap()
                .contains("division by zero")
    }));
    assert!(records.iter().all(|entry| entry["time"].is_string()));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn data_file_import_cannot_overwrite_managed_state() {
    let dir = temp_dir("import-guard");
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("data.json");
    std::fs::write(&path, "123").unwrap();
    let schema = json!({"type":"rFill", "data_files":{"$/runtime/area/width":path}});
    let error = load_schema_value_from_inline_source(&schema.to_string()).unwrap_err();
    assert!(error.to_string().contains("read-only"));
    std::fs::remove_dir_all(dir).unwrap();
}

fn screen(runtime: &mut RuntimeCore) -> String {
    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buf, runtime).unwrap();
    let mut screen = String::new();
    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            screen.push_str(buf.cell((x, y)).unwrap().symbol());
        }
        screen.push('\n');
    }
    screen
}

#[test]
fn default_help_is_modal_and_preserves_application_focus() {
    let mut schema = schema();
    schema["app"] =
        json!({"title":"Example title", "version":"1.2", "description":"Example description"});
    let mut runtime = RuntimeCore::new(schema).unwrap();
    screen(&mut runtime);
    runtime.dispatch_event(RuntimeEvent::key("f1"));
    let help = screen(&mut runtime);
    assert!(help.contains("Example title"));
    assert!(help.contains("Version: 1.2"));
    assert!(help.contains("Example description"));
    runtime.dispatch_event(RuntimeEvent::key("tab"));
    assert_eq!(runtime.focus.current().unwrap().as_str(), "a");
    runtime.dispatch_event(RuntimeEvent::key("escape"));
    assert!(!runtime.quit_requested);
    assert!(!screen(&mut runtime).contains("Example title"));
    runtime.dispatch_event(RuntimeEvent::key("tab"));
    assert_eq!(runtime.focus.current().unwrap().as_str(), "b");
    runtime.dispatch_event(RuntimeEvent::key("escape"));
    assert!(runtime.quit_requested);
}

#[test]
fn help_can_be_remapped_disabled_or_overridden_by_existing_bindings() {
    let mut custom = schema();
    custom["app"] =
        json!({"title":"Custom help", "help":{"key":"ctrl+h", "shortcuts":{"F5":"Refresh"}}});
    let mut runtime = RuntimeCore::new(custom).unwrap();
    runtime.dispatch_event(RuntimeEvent::key("f1"));
    assert!(!screen(&mut runtime).contains("Custom help"));
    runtime.dispatch_event(RuntimeEvent::key_with_modifiers("h", ["ctrl"]));
    let help = screen(&mut runtime);
    assert!(help.contains("Custom help"));
    assert!(help.contains("F5   Refresh"));
    runtime.dispatch_event(RuntimeEvent::key_with_modifiers("h", ["ctrl"]));
    assert!(!screen(&mut runtime).contains("Custom help"));

    let mut disabled = schema();
    disabled["app"] = json!({"title":"Disabled help", "help":false});
    let mut runtime = RuntimeCore::new(disabled).unwrap();
    runtime.dispatch_event(RuntimeEvent::key("f1"));
    assert!(!screen(&mut runtime).contains("Disabled help"));

    let mut explicit = schema();
    explicit["app"] = json!({"title":"Default help"});
    explicit["on"]["key:f1"] = json!({"action":"set", "target":"$/data/custom_help", "value":true});
    let mut runtime = RuntimeCore::new(explicit).unwrap();
    runtime.dispatch_event(RuntimeEvent::key("f1"));
    assert_eq!(runtime.state.get("$/data/custom_help"), Some(&json!(true)));
    assert!(!screen(&mut runtime).contains("Default help"));
}

#[test]
fn file_dialog_uses_registration_owned_navigation() {
    let registry = SchemaElementRegistry::core();
    assert!(
        registry
            .resolve("rwFileDialog")
            .unwrap()
            .capabilities()
            .focus_navigation
    );
    assert!(
        !registry
            .resolve("rwTextInput")
            .unwrap()
            .capabilities()
            .focus_navigation
    );
}
