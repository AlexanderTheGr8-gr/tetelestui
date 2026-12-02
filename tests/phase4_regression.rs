use ratatui::{buffer::Buffer, layout::Rect};
use serde_json::{Value, json};
use tetelestui::runtime::{RuntimeCore, render_runtime_to_buffer};

#[test]
fn phase4_omitted_common_flags_initialize_in_widget_state() {
    let runtime = RuntimeCore::new(json!({
        "nodes": { "leaf": { "type": "rFill" } },
        "layers": [{ "id": "body", "root": "leaf" }]
    }))
    .unwrap();

    assert_eq!(
        runtime.state.get("$/widgets/leaf/visible"),
        Some(&json!(true))
    );
    assert_eq!(
        runtime.state.get("$/widgets/leaf/enabled"),
        Some(&json!(true))
    );
    assert!(runtime.resolved.effective_visible("leaf"));
    assert!(runtime.resolved.effective_enabled("leaf"));
}

#[test]
fn phase4_explicit_common_field_replaces_implicit_widget_flag() {
    let runtime = RuntimeCore::new(json!({
        "state": { "data": { "show": false } },
        "nodes": {
            "leaf": { "type": "rFill", "visible": "$/data/show", "enabled": false }
        },
        "layers": [{ "id": "body", "root": "leaf" }]
    }))
    .unwrap();

    assert_eq!(runtime.state.get("$/widgets/leaf/visible"), None);
    assert_eq!(runtime.state.get("$/widgets/leaf/enabled"), None);
    assert!(!runtime.resolved.effective_visible("leaf"));
    assert!(!runtime.resolved.effective_enabled("leaf"));
}

#[test]
fn phase4_document_state_hydrates_three_namespaces() {
    let runtime = RuntimeCore::new(json!({
        "state": {
            "data": { "answer": 42 },
            "widgets": { "status": { "message": "ready" } },
            "runtime": { "custom": true }
        },
        "type": "rFill",
        "id": "root"
    }))
    .unwrap();

    assert_eq!(runtime.state.get("$/data/answer"), Some(&json!(42)));
    assert_eq!(
        runtime.state.get("$/widgets/status/message"),
        Some(&json!("ready"))
    );
    assert_eq!(runtime.state.get("$/runtime/custom"), Some(&json!(true)));
    assert_eq!(runtime.state.get("$/runtime/focused"), Some(&Value::Null));
}

#[test]
fn runtime_state_reads_array_indices_and_numeric_object_keys() {
    let state = tetelestui::runtime::RuntimeState::from_schema(&json!({
        "state":{"data":{
            "rows":[{"name":"Alice"},{"name":"Bob"}],
            "object":{"01":"literal key","1":"numeric key"},
            "nested":{"a/b":["escaped"]}
        }}
    }));
    assert_eq!(state.get("$/data/rows/1/name"), Some(&json!("Bob")));
    assert_eq!(state.get("$/data/object/01"), Some(&json!("literal key")));
    assert_eq!(state.get("$/data/object/1"), Some(&json!("numeric key")));
    assert_eq!(state.get("$/data/nested/a~1b/0"), Some(&json!("escaped")));
    for index in ["-1", "+1", "01", "2", "name", "-"] {
        assert!(state.get(&format!("$/data/rows/{index}")).is_none());
    }
}

#[test]
fn phase4_predeclared_data_id_implicitly_binds_bindable_registration() {
    let runtime = RuntimeCore::new(json!({
        "state": { "data": { "name": "Alex" } },
        "nodes": { "name": { "type": "rwTextInput" } },
        "layers": [{ "id": "body", "root": "name" }]
    }))
    .unwrap();

    let binding = runtime
        .bindings
        .binding_for("name")
        .expect("implicit binding");
    assert_eq!(binding.path, "$/data/name");
}

#[test]
fn phase4_omitted_bind_does_not_create_application_data() {
    let runtime = RuntimeCore::new(json!({
        "nodes": { "search": { "type": "rwTextInput" } },
        "layers": [{ "id": "body", "root": "search" }]
    }))
    .unwrap();

    assert!(runtime.bindings.binding_for("search").is_none());
    assert_eq!(runtime.state.get("$/data/search"), None);
}

#[test]
fn phase4_control_groups_are_independent_non_inherited_gates() {
    let mut runtime = RuntimeCore::new(json!({
        "nodes": {
            "root": {
                "type": "yOverlay",
                "groups": "outer",
                "children": [
                    { "type": "rFill", "id": "child", "focus": true }
                ]
            }
        },
        "layers": [{ "id": "body", "root": "root" }]
    }))
    .unwrap();

    assert_eq!(
        runtime.state.get("$/runtime/groups/outer/visible"),
        Some(&json!(true))
    );
    runtime
        .state
        .set("$/runtime/groups/outer/visible", json!(false));
    runtime.sync_common_fields().unwrap();

    assert!(!runtime.resolved.effective_visible("root"));
    // Membership itself does not inherit, but ancestor visibility still gates descendants.
    assert!(!runtime.resolved.effective_visible("child"));
    assert_eq!(runtime.state.get("$/runtime/groups/child/visible"), None);
}

#[test]
fn phase4_multiple_control_groups_intersect() {
    let mut runtime = RuntimeCore::new(json!({
        "state": { "runtime": { "groups": {
            "a": { "visible": true, "enabled": true },
            "b": { "visible": true, "enabled": false }
        }}},
        "nodes": {
            "leaf": { "type": "rFill", "groups": ["a", "b"], "focus": true }
        },
        "layers": [{ "id": "body", "root": "leaf" }]
    }))
    .unwrap();

    runtime.sync_common_fields().unwrap();
    assert!(runtime.resolved.effective_visible("leaf"));
    assert!(!runtime.resolved.effective_enabled("leaf"));
    assert!(runtime.focus.current().is_none());
}

#[test]
fn phase4_group_props_patch_fans_out_without_group_property_storage() {
    let mut runtime = RuntimeCore::new(json!({
        "nodes": {
            "root": { "type": "yOverlay", "children": [
                { "type": "rFill", "id": "a", "groups": "paint", "props": { "symbol": "." } },
                { "type": "rFill", "id": "b", "groups": "paint", "props": { "symbol": "." } }
            ]}
        },
        "layers": [{ "id": "body", "root": "root" }]
    }))
    .unwrap();

    let outcomes = runtime.execute_action(&json!({
        "action": "props.patch",
        "target": { "group": "paint" },
        "props": { "symbol": "#", "style": { "bg": "yellow" } }
    }));
    assert_eq!(outcomes.len(), 2);
    let a = runtime.resolved.occurrence_for_id("a").unwrap();
    let b = runtime.resolved.occurrence_for_id("b").unwrap();
    assert_eq!(
        runtime.runtime_prop_overrides.get_occurrence(a).unwrap()["symbol"],
        "#"
    );
    assert_eq!(
        runtime.runtime_prop_overrides.get_occurrence(b).unwrap()["style"]["bg"],
        "yellow"
    );
}

#[test]
fn phase4_prop_unset_reveals_underlying_schema_prop() {
    let mut runtime = RuntimeCore::new(json!({
        "nodes": {
            "leaf": { "type": "rFill", "props": { "symbol": "." } }
        },
        "layers": [{ "id": "body", "root": "leaf" }]
    }))
    .unwrap();

    runtime.execute_action(&json!({
        "action": "prop.set", "target": "leaf", "path": "symbol", "value": "#"
    }));
    assert_eq!(
        runtime.resolved_schema().unwrap()["nodes"]["leaf"]["props"]["symbol"],
        "#"
    );

    runtime.execute_action(&json!({
        "action": "prop.unset", "target": "leaf", "path": "symbol"
    }));
    assert_eq!(
        runtime.resolved_schema().unwrap()["nodes"]["leaf"]["props"]["symbol"],
        "."
    );
}

#[test]
fn phase4_return_model_defaults_to_data_and_supports_override() {
    let mut runtime = RuntimeCore::new(json!({
        "state": { "data": { "answer": 42 } },
        "type": "rFill", "id": "root"
    }))
    .unwrap();

    runtime.execute_action(&json!({ "action": "quit" }));
    assert!(runtime.quit_requested);
    assert_eq!(runtime.requested_result(), None);

    let mut runtime = RuntimeCore::new(json!({
        "state": { "data": { "answer": 42 } },
        "type": "rFill", "id": "root"
    }))
    .unwrap();
    runtime.execute_action(&json!({ "action": "return" }));
    assert_eq!(runtime.requested_result(), Some(json!({ "answer": 42 })));

    let mut runtime = RuntimeCore::new(json!({
        "state": { "data": { "answer": 42 } },
        "type": "rFill", "id": "root"
    }))
    .unwrap();
    runtime.execute_action(&json!({ "action": "set_return", "value": { "custom": true } }));
    assert!(!runtime.quit_requested);
    runtime.execute_action(&json!({ "action": "return" }));
    assert_eq!(runtime.requested_result(), Some(json!({ "custom": true })));
}

#[test]
fn phase4_set_return_then_quit_does_not_emit_an_override() {
    let mut runtime = RuntimeCore::new(json!({
        "state": { "data": { "answer": 42 } },
        "type": "rFill", "id": "root"
    }))
    .unwrap();
    runtime.execute_action(&json!({ "action": "set_return", "payload": { "custom": true } }));
    runtime.execute_action(&json!({ "action": "quit" }));
    assert!(runtime.quit_requested);
    assert_eq!(runtime.requested_result(), None);
}

#[test]
fn phase4_explicit_null_return_is_distinct_from_silent_quit() {
    let mut runtime = RuntimeCore::new(json!({
        "state": { "data": { "answer": 42 } },
        "type": "rFill", "id": "root"
    }))
    .unwrap();
    runtime.execute_action(&json!({ "action": "return", "payload": null }));
    assert!(runtime.quit_requested);
    assert_eq!(runtime.requested_result(), Some(serde_json::Value::Null));
}

#[test]
fn phase4_app_runtime_limits_have_frozen_defaults_and_schema_overrides() {
    let defaults = RuntimeCore::new(json!({ "type": "rFill", "id": "root" })).unwrap();
    assert_eq!(defaults.focus_history_limit, 200);
    assert_eq!(defaults.action_macro_depth, 50);

    let configured = RuntimeCore::new(json!({
        "app": { "focus_history_limit": 12, "action_macro_depth": 7 },
        "type": "rFill", "id": "root"
    }))
    .unwrap();
    assert_eq!(configured.focus_history_limit, 12);
    assert_eq!(configured.action_macro_depth, 7);
}

#[test]
fn phase4_group_prop_fanout_includes_anonymous_members() {
    let mut runtime = RuntimeCore::new(json!({
        "type": "yOverlay",
        "id": "root",
        "children": [
            { "type": "rFill", "groups": "paint", "props": { "symbol": "." } },
            { "type": "rFill", "id": "named", "groups": "paint", "props": { "symbol": "." } }
        ]
    }))
    .unwrap();

    let outcomes = runtime.execute_action(&json!({
        "action": "props.patch",
        "target": { "group": "paint" },
        "props": { "symbol": "#" }
    }));
    assert_eq!(outcomes.len(), 2);
    let rendered = runtime.resolved_schema().unwrap();
    assert_eq!(rendered["children"][0]["props"]["symbol"], "#");
    assert_eq!(rendered["children"][1]["props"]["symbol"], "#");
}

#[test]
fn phase4_own_visibility_survives_group_hide_show() {
    let mut runtime = RuntimeCore::new(json!({
        "state": { "widgets": { "leaf": { "visible": false } } },
        "nodes": {
            "leaf": { "type": "rFill", "groups": "g" }
        },
        "layers": [{ "id": "body", "root": "leaf" }]
    }))
    .unwrap();

    assert!(!runtime.resolved.effective_visible("leaf"));
    runtime
        .state
        .set("$/runtime/groups/g/visible", json!(false));
    runtime.sync_common_fields().unwrap();
    assert!(!runtime.resolved.effective_visible("leaf"));

    runtime.state.set("$/runtime/groups/g/visible", json!(true));
    runtime.sync_common_fields().unwrap();
    assert!(!runtime.resolved.effective_visible("leaf"));
    assert_eq!(
        runtime.state.get("$/widgets/leaf/visible"),
        Some(&json!(false))
    );

    runtime.state.set("$/widgets/leaf/visible", json!(true));
    runtime.sync_common_fields().unwrap();
    assert!(runtime.resolved.effective_visible("leaf"));
}

#[test]
fn phase4_external_bound_value_syncs_into_existing_native_state() {
    let mut runtime = RuntimeCore::new(json!({
        "state": { "data": { "name": "Alex" } },
        "nodes": { "name": { "type": "rwTextInput" } },
        "layers": [{ "id": "body", "root": "name" }]
    }))
    .unwrap();

    let area = Rect::new(0, 0, 30, 3);
    let mut buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buffer, &mut runtime).unwrap();
    assert_eq!(
        runtime.registered_value("name").unwrap(),
        Some(json!("Alex"))
    );

    runtime.state.set("$/data/name", json!("Maria"));
    assert!(runtime.sync_bindings_to_native_states().unwrap());
    assert_eq!(
        runtime.registered_value("name").unwrap(),
        Some(json!("Maria"))
    );
}

#[test]
fn phase4_hidden_element_is_removed_from_render_and_mouse_materialization() {
    let mut runtime = RuntimeCore::new(json!({
        "state": { "widgets": { "hidden": { "visible": false } } },
        "type": "yOverlay",
        "id": "root",
        "children": [
            { "type": "rFill", "id": "hidden", "props": { "symbol": "X" } },
            { "type": "rFill", "id": "shown", "props": { "symbol": "." } }
        ]
    }))
    .unwrap();

    let area = Rect::new(0, 0, 20, 4);
    let mut buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buffer, &mut runtime).unwrap();
    assert!(
        !runtime
            .mouse
            .hits
            .iter()
            .any(|hit| hit.id.as_str() == "hidden")
    );
    assert!(
        runtime
            .mouse
            .hits
            .iter()
            .any(|hit| hit.id.as_str() == "shown")
    );
}

#[test]
fn phase4_visibility_hide_show_keeps_native_state() {
    let mut runtime = RuntimeCore::new(json!({
        "state": { "data": { "name": "start" } },
        "nodes": { "name": { "type": "rwTextInput" } },
        "layers": [{ "id": "body", "root": "name" }]
    }))
    .unwrap();

    let area = Rect::new(0, 0, 30, 3);
    let mut buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buffer, &mut runtime).unwrap();
    assert_eq!(
        runtime.registered_value("name").unwrap(),
        Some(json!("start"))
    );

    runtime.state.set("$/widgets/name/visible", json!(false));
    let mut hidden_buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut hidden_buffer, &mut runtime).unwrap();
    assert!(!runtime.resolved.effective_visible("name"));
    assert_eq!(
        runtime.registered_value("name").unwrap(),
        Some(json!("start"))
    );

    runtime.state.set("$/widgets/name/visible", json!(true));
    let mut shown_buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut shown_buffer, &mut runtime).unwrap();
    assert!(runtime.resolved.effective_visible("name"));
    assert_eq!(
        runtime.registered_value("name").unwrap(),
        Some(json!("start"))
    );
}

#[test]
fn phase4_disabled_element_still_renders_but_is_not_mouse_target() {
    let mut runtime = RuntimeCore::new(json!({
        "type": "yOverlay",
        "id": "root",
        "children": [
            { "type": "rwCheckbox", "id": "disabled", "enabled": false, "props": { "text": "Disabled" } }
        ]
    })).unwrap();

    let area = Rect::new(0, 0, 30, 3);
    let mut buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buffer, &mut runtime).unwrap();
    assert!(!runtime.resolved.effective_enabled("disabled"));
    assert!(
        runtime
            .mouse
            .hits
            .iter()
            .any(|hit| hit.id.as_str() == "disabled" && !hit.enabled)
    );
    assert_ne!(
        runtime.mouse.hit_at(0, 0).map(|hit| hit.id.as_str()),
        Some("disabled")
    );
}

#[test]
fn phase4_nested_prop_unset_prunes_overlay_and_reveals_scalar_schema_value() {
    let mut runtime = RuntimeCore::new(json!({
        "nodes": {
            "leaf": { "type": "rFill", "props": { "style": "named-style" } }
        },
        "layers": [{ "id": "body", "root": "leaf" }]
    }))
    .unwrap();

    runtime.execute_action(&json!({
        "action": "prop.set", "target": "leaf", "path": "style.bg", "value": "yellow"
    }));
    assert_eq!(
        runtime.resolved_schema().unwrap()["nodes"]["leaf"]["props"]["style"]["bg"],
        "yellow"
    );

    runtime.execute_action(&json!({
        "action": "prop.unset", "target": "leaf", "path": "style.bg"
    }));
    assert_eq!(
        runtime.resolved_schema().unwrap()["nodes"]["leaf"]["props"]["style"],
        "named-style"
    );
}
