use serde_json::json;
use tetelestui::runtime::{FocusRequest, RuntimeCore, RuntimeEvent};

fn basic_focus_schema() -> serde_json::Value {
    json!({
        "focus": {
            "initial": "a",
            "groups": [
                {"id":"main","order":10},
                {"id":"other","order":20}
            ]
        },
        "nodes": {
            "a": {"type":"rwTextInput","focus":true},
            "b": {"type":"rwTextInput","focus":true},
            "c": {"type":"rwTextInput","focus":"other:10"}
        },
        "layers": [{
            "id":"base",
            "root":{"type":"yOverlay","children":[{"ref":"a"},{"ref":"b"},{"ref":"c"}]}
        }]
    })
}

#[test]
fn direct_blur_veto_aborts_transition() {
    let mut schema = basic_focus_schema();
    schema["nodes"]["a"]["on"] = json!({"blur":{"action":"event.prevent_default"}});
    let mut runtime = RuntimeCore::new(schema).unwrap();
    assert_eq!(runtime.focus.current().unwrap().as_str(), "a");
    let transition = runtime.request_focus(FocusRequest::Direct("b".into()), "test");
    assert!(!transition.changed);
    assert!(transition.vetoed);
    assert_eq!(runtime.focus.current().unwrap().as_str(), "a");
}

#[test]
fn destination_focus_veto_aborts_direct_transition() {
    let mut schema = basic_focus_schema();
    schema["nodes"]["b"]["on"] = json!({"focus":{"action":"event.prevent_default"}});
    let mut runtime = RuntimeCore::new(schema).unwrap();
    let transition = runtime.request_focus(FocusRequest::Direct("b".into()), "test");
    assert!(!transition.changed);
    assert_eq!(runtime.focus.current().unwrap().as_str(), "a");
}

#[test]
fn next_skips_focus_vetoed_candidate() {
    let mut schema = basic_focus_schema();
    schema["nodes"]["b"]["on"] = json!({"focus":{"action":"event.prevent_default"}});
    // Put c in main for this traversal test.
    schema["nodes"]["c"]["focus"] = json!(true);
    let mut runtime = RuntimeCore::new(schema).unwrap();
    let transition = runtime.request_focus(FocusRequest::Next, "tab");
    assert!(transition.changed);
    assert_eq!(runtime.focus.current().unwrap().as_str(), "c");
}

fn trap_schema() -> serde_json::Value {
    json!({
        "focus": {
            "initial":"base_a",
            "groups":[
                {"id":"main","order":10},
                {"id":"outer","order":20,"trap_focus":true},
                {"id":"inner","order":30,"trap_focus":true}
            ]
        },
        "state": {"widgets": {
            "outer_owner":{"visible":false},
            "inner_owner":{"visible":false}
        }},
        "nodes": {
            "base_a":{"type":"rwTextInput","focus":true},
            "outer_field":{"type":"rwTextInput","focus":true},
            "inner_field":{"type":"rwTextInput","focus":true}
        },
        "layers":[{"id":"base","root":{
            "type":"yOverlay","children":[
                {"ref":"base_a"},
                {
                    "id":"outer_owner",
                    "type":"yOverlay",
                    "visible":"$/widgets/outer_owner/visible",
                    "focus":"outer",
                    "children":[
                        {"ref":"outer_field"},
                        {
                            "id":"inner_owner",
                            "type":"yOverlay",
                            "visible":"$/widgets/inner_owner/visible",
                            "focus":"inner",
                            "children":[{"ref":"inner_field"}]
                        }
                    ]
                }
            ]
        }}]
    })
}

#[test]
fn nested_traps_activate_in_visibility_order_and_restore_return_focus() {
    let mut runtime = RuntimeCore::new(trap_schema()).unwrap();
    assert_eq!(runtime.focus.current().unwrap().as_str(), "base_a");

    runtime
        .state
        .set("$/widgets/outer_owner/visible", json!(true));
    runtime.sync_common_fields().unwrap();
    assert_eq!(runtime.focus.trap_stack().len(), 1);
    assert_eq!(runtime.focus.trap_stack()[0].owner.as_str(), "outer_owner");
    assert_eq!(runtime.focus.current().unwrap().as_str(), "outer_field");

    runtime
        .state
        .set("$/widgets/inner_owner/visible", json!(true));
    runtime.sync_common_fields().unwrap();
    assert_eq!(runtime.focus.trap_stack().len(), 2);
    assert_eq!(runtime.focus.trap_stack()[1].owner.as_str(), "inner_owner");
    assert_eq!(runtime.focus.current().unwrap().as_str(), "inner_field");

    runtime
        .state
        .set("$/widgets/inner_owner/visible", json!(false));
    runtime.sync_common_fields().unwrap();
    assert_eq!(runtime.focus.trap_stack().len(), 1);
    assert_eq!(runtime.focus.current().unwrap().as_str(), "outer_field");

    runtime
        .state
        .set("$/widgets/outer_owner/visible", json!(false));
    runtime.sync_common_fields().unwrap();
    assert!(runtime.focus.trap_stack().is_empty());
    assert_eq!(runtime.focus.current().unwrap().as_str(), "base_a");
}

#[test]
fn force_focus_escapes_trap_without_destroying_it() {
    let mut runtime = RuntimeCore::new(trap_schema()).unwrap();
    runtime
        .state
        .set("$/widgets/outer_owner/visible", json!(true));
    runtime.sync_common_fields().unwrap();
    assert_eq!(runtime.focus.current().unwrap().as_str(), "outer_field");

    let forced = runtime.request_focus(FocusRequest::Force("base_a".into()), "force");
    assert!(forced.changed);
    assert_eq!(runtime.focus.current().unwrap().as_str(), "base_a");
    assert_eq!(runtime.focus.trap_stack().len(), 1);

    runtime.request_focus(FocusRequest::Next, "tab");
    assert_eq!(runtime.focus.current().unwrap().as_str(), "outer_field");
}

#[test]
fn history_skips_ineligible_entries() {
    let mut runtime = RuntimeCore::new(basic_focus_schema()).unwrap();
    runtime.request_focus(FocusRequest::Direct("b".into()), "direct");
    runtime.request_focus(FocusRequest::Direct("a".into()), "direct");
    runtime.request_focus(FocusRequest::Direct("b".into()), "direct");
    runtime.state.set("$/widgets/b/visible", json!(false));
    runtime.sync_common_fields().unwrap();
    assert_eq!(runtime.focus.current().unwrap().as_str(), "a");
}

#[test]
fn tab_and_f6_use_focus_manager_navigation() {
    let mut runtime = RuntimeCore::new(basic_focus_schema()).unwrap();
    runtime.dispatch_event(RuntimeEvent::key("tab"));
    assert_eq!(runtime.focus.current().unwrap().as_str(), "b");
    runtime.dispatch_event(RuntimeEvent::key("f6"));
    assert_eq!(runtime.focus.current().unwrap().as_str(), "c");
    runtime.dispatch_event(RuntimeEvent::key_with_modifiers("f6", ["shift"]));
    assert!(matches!(
        runtime.focus.current().unwrap().as_str(),
        "a" | "b"
    ));
}

#[test]
fn runtime_focused_is_authoritative_and_widget_mirror_is_not_written() {
    let mut runtime = RuntimeCore::new(basic_focus_schema()).unwrap();
    assert_eq!(runtime.state.get("$/runtime/focused"), Some(&json!("a")));
    runtime.request_focus(FocusRequest::Direct("b".into()), "direct");
    assert_eq!(runtime.state.get("$/runtime/focused"), Some(&json!("b")));
    assert!(runtime.state.get("$/widgets/a/focused").is_none());
    assert!(runtime.state.get("$/widgets/b/focused").is_none());
}

#[test]
fn main_playground_uses_focus_groups_and_survives_breakpoint_rebuilds() {
    use ratatui::{buffer::Buffer, layout::Rect};
    use tetelestui::runtime::render_runtime_to_buffer;

    let mut runtime = RuntimeCore::from_json_str(include_str!(
        "../examples/app/interactive_adapters_breakpoints.json"
    ))
    .unwrap();
    assert!(
        runtime
            .focus
            .groups()
            .iter()
            .any(|group| group.id == "help" && group.trap_focus)
    );

    for width in [60, 100, 160] {
        let area = Rect::new(0, 0, width, 40);
        let mut buffer = Buffer::empty(area);
        render_runtime_to_buffer(area, &mut buffer, &mut runtime).unwrap();
        assert_eq!(
            runtime
                .state
                .get("$/runtime/focused")
                .and_then(serde_json::Value::as_str),
            runtime.focus.current().map(|id| id.as_str())
        );
    }
}
