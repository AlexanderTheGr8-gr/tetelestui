use ratatui::{buffer::Buffer, layout::Rect};
use serde_json::json;
use tetelestui::runtime::{RuntimeCore, render_runtime_to_buffer};

fn runtime(state: serde_json::Value) -> RuntimeCore {
    RuntimeCore::new(json!({
        "state": state,
        "id": "root",
        "type": "rFill"
    }))
    .unwrap()
}

#[test]
fn concrete_action_resolves_dynamic_object_target_at_execution_time() {
    let mut runtime = runtime(json!({
        "data": {"write_a": false, "a": 0, "b": 0}
    }));

    runtime.execute_action(&json!({
        "action":"set",
        "target":{"$if":["$/data/write_a", "$$/data/a", "$$/data/b"]},
        "value":7
    }));
    assert_eq!(runtime.state.get("$/data/a"), Some(&json!(0)));
    assert_eq!(runtime.state.get("$/data/b"), Some(&json!(7)));

    runtime.state.set("$/data/write_a", json!(true));
    runtime.execute_action(&json!({
        "action":"set",
        "target":{"$if":["$/data/write_a", "$$/data/a", "$$/data/b"]},
        "value":9
    }));
    assert_eq!(runtime.state.get("$/data/a"), Some(&json!(9)));
    assert_eq!(runtime.state.get("$/data/b"), Some(&json!(7)));
}

#[test]
fn roadmap_array_actions_initialize_and_support_negative_or_omitted_indexes() {
    let mut runtime = runtime(json!({"data": {"items": ["a", "b", "c"], "empty": null}}));

    runtime.execute_action(
        &json!({"action":"array.insert","target":"$/data/items","index":-1,"value":"x"}),
    );
    assert_eq!(
        runtime.state.get("$/data/items"),
        Some(&json!(["a", "b", "x", "c"]))
    );

    runtime.execute_action(&json!({"action":"array.insert","target":"$/data/items","value":"end"}));
    assert_eq!(
        runtime.state.get("$/data/items"),
        Some(&json!(["a", "b", "x", "c", "end"]))
    );

    runtime.execute_action(&json!({"action":"array.remove","target":"$/data/items","index":-2}));
    assert_eq!(
        runtime.state.get("$/data/items"),
        Some(&json!(["a", "b", "x", "end"]))
    );

    runtime.execute_action(&json!({"action":"array.push","target":"$/data/empty","value":1}));
    assert_eq!(runtime.state.get("$/data/empty"), Some(&json!([1])));
}

#[test]
fn roadmap_array_remove_without_index_or_value_pops_end() {
    let mut runtime = runtime(json!({"data": {"items": ["a", "b", "c"]}}));

    runtime.execute_action(&json!({"action":"array.remove","target":"$/data/items"}));

    assert_eq!(runtime.state.get("$/data/items"), Some(&json!(["a", "b"])));
}

#[test]
fn roadmap_array_actions_reject_non_arrays() {
    let mut runtime = runtime(json!({"data": {"items": "not-an-array"}}));
    let outcomes =
        runtime.execute_action(&json!({"action":"array.push","target":"$/data/items","value":1}));
    assert_eq!(outcomes[0].action, "error");
    assert_eq!(
        runtime.state.get("$/data/items"),
        Some(&json!("not-an-array"))
    );
}

#[test]
fn roadmap_unset_can_remove_array_index() {
    let mut runtime = runtime(json!({"data": {"items": [1,2,3]}}));
    runtime.execute_action(&json!({"action":"unset","target":"$/data/items/1"}));
    assert_eq!(runtime.state.get("$/data/items"), Some(&json!([1, 3])));
}

#[test]
fn roadmap_math_divide_by_zero_warns_returns_zero_and_continues() {
    let mut runtime = RuntimeCore::new(json!({
        "state": {"data": {"value": 12, "continued": false}},
        "actions": {
            "divide_zero_then_continue": [
                {"action":"math.divide","target":"$/data/value","value":0},
                {"action":"set","target":"$/data/continued","value":true}
            ]
        }
    }))
    .unwrap();

    let outcomes = runtime.execute_action(&json!("divide_zero_then_continue"));

    assert_eq!(outcomes.len(), 2);
    assert_eq!(outcomes[0].action, "math.divide");
    assert_eq!(runtime.state.get("$/data/value"), Some(&json!(0.0)));
    assert!(
        outcomes[0].message.as_deref().is_some_and(|message| {
            message.contains("warning") && message.contains("division by zero")
        }),
        "divide-by-zero should emit a non-fatal warning: {outcomes:?}"
    );
    assert_eq!(outcomes[1].action, "set");
    assert_eq!(runtime.state.get("$/data/continued"), Some(&json!(true)));
}

#[test]
fn roadmap_delay_accepts_seconds() {
    let mut runtime = runtime(json!({"data": {}}));
    runtime.execute_action(&json!({"action":"delay","s":1.25,"actions":["quit"]}));
    let timer = runtime.take_pending_timers().into_iter().next().unwrap();
    assert_eq!(timer.delay_ms, 1250);
}

#[test]
fn roadmap_quit_terminates_without_a_return_value() {
    let mut runtime = runtime(json!({
        "data": {"full": true, "answer": 42},
        "runtime": {"payload": "$/data/answer", "transient": "ui-only"}
    }));
    runtime.execute_action(&json!("quit"));
    assert!(runtime.quit_requested);
    assert_eq!(runtime.requested_result(), None);
}

#[test]
fn roadmap_focus_group_string_shorthand_is_accepted() {
    let runtime = RuntimeCore::new(json!({
        "state":{"data":{}},
        "focus":{"groups":["secondary:60", "confirm_modal:65:true"]},
        "id":"root",
        "type":"rFill"
    }))
    .unwrap();
    let secondary = runtime
        .focus
        .groups()
        .iter()
        .find(|g| g.id == "secondary")
        .unwrap();
    assert_eq!(secondary.order, 60);
    let confirm = runtime
        .focus
        .groups()
        .iter()
        .find(|g| g.id == "confirm_modal")
        .unwrap();
    assert_eq!(confirm.order, 65);
    assert!(confirm.trap_focus);
}

#[test]
fn roadmap_paragraph_span_array_is_one_line() {
    use tetelestui::builders::paragraph::text_from_value;
    let text = text_from_value(&json!([
        {"content":"Name: "},
        {"content":"Ada", "style":{"bold":true}}
    ]))
    .unwrap();
    assert_eq!(text.lines.len(), 1);
    assert_eq!(text.lines[0].spans.len(), 2);
    assert_eq!(text.lines[0].to_string(), "Name: Ada");
}

#[test]
fn rw_table_preserves_row_set_range_and_retired_selection_semantics() {
    use tetelestui::builders::rat_widget_table::{
        RatWidgetTableState, rat_widget_table_state_to_json,
    };

    let mut state = RatWidgetTableState::new();
    state.rows_changed(10);
    state.set_lead(Some(2), false);
    state.set_lead(Some(5), true);

    assert_eq!(state.anchor(), Some(2));
    assert_eq!(state.lead(), Some(5));
    let mut selected: Vec<_> = state.selected().into_iter().collect();
    selected.sort_unstable();
    assert_eq!(selected, vec![2, 3, 4, 5]);

    state.retire_selection();
    assert_eq!(state.anchor(), None);
    assert_eq!(state.lead(), None);
    state.remove_selected(3);
    state.add_selected(7);
    state.set_row_offset(2);
    state.set_x_offset(4);

    let projected = rat_widget_table_state_to_json(&state);
    assert_eq!(projected["selected_rows"], json!([2, 4, 5, 7]));
    assert_eq!(projected["row_offset"], json!(2));
    assert_eq!(projected["x_offset"], json!(4));

    state.clear_selection();
    assert!(state.selected().is_empty());
}

#[test]
fn structural_layer_root_expression_reselects_after_state_change() {
    let schema = serde_json::json!({
        "state": {"data": {"wide": false}},
        "nodes": {
            "a": {"type": "rParagraph", "props": {"text": "A"}},
            "b": {"type": "rParagraph", "props": {"text": "B"}}
        },
        "layers": [{
            "id": "body",
            "root": {"$if": ["$/data/wide", "b", "a"]}
        }]
    });
    let mut runtime = RuntimeCore::new(schema).unwrap();
    assert!(runtime.resolved.contains_id("a"));
    assert!(!runtime.resolved.contains_id("b"));

    runtime.execute_action(&serde_json::json!({
        "action": "set", "target": "$/data/wide", "value": true
    }));
    assert!(!runtime.resolved.contains_id("a"));
    assert!(runtime.resolved.contains_id("b"));
}

#[test]
fn file_output_resolves_object_path_expression_at_execution_time() {
    let mut first = std::env::temp_dir();
    first.push(format!(
        "tetelestui-phase19-dynamic-path-a-{}.json",
        std::process::id()
    ));
    let mut second = std::env::temp_dir();
    second.push(format!(
        "tetelestui-phase19-dynamic-path-b-{}.json",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&first);
    let _ = std::fs::remove_file(&second);

    let mut runtime = RuntimeCore::new(json!({
        "app": {"permissions": ["write"]},
        "id": "root",
        "type": "rFill",
        "state": {"data": {
            "use_second": true,
            "first": first.to_string_lossy(),
            "second": second.to_string_lossy()
        }}
    }))
    .unwrap();

    let outcomes = runtime.execute_action(&json!({
        "action":"file.output",
        "path":{"$if":["$/data/use_second", "$/data/second", "$/data/first"]},
        "payload":{"ok":true}
    }));

    assert_eq!(outcomes[0].action, "file.output");
    assert_eq!(
        outcomes[0].message.as_deref(),
        Some(second.to_string_lossy().as_ref())
    );
    assert!(!first.exists());
    assert!(second.exists());
    let _ = std::fs::remove_file(first);
    let _ = std::fs::remove_file(second);
}

#[test]
fn file_output_honors_append_true() {
    let mut path = std::env::temp_dir();
    path.push(format!(
        "tetelestui-phase19-append-{}.json",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    let mut runtime =
        RuntimeCore::new(serde_json::json!({"state":{"data":{}},"app":{"permissions":["write"]}}))
            .unwrap();
    let p = path.to_string_lossy().to_string();
    let first = runtime.execute_action(&serde_json::json!({
        "action":"file.output", "path":p, "format":"json", "payload":{"a":1}
    }));
    assert_eq!(
        first.len(),
        1,
        "unexpected first file.output outcomes: {first:?}"
    );
    assert_eq!(
        first[0].action, "file.output",
        "first file.output failed: {first:?}"
    );
    assert!(
        first[0].changed,
        "first file.output did not write: {first:?}"
    );
    assert_eq!(
        first[0].message.as_deref(),
        Some(path.to_string_lossy().as_ref()),
        "first file.output resolved a different final path: {first:?}"
    );
    assert!(
        path.exists(),
        "first file.output reported success but path does not exist: {first:?}"
    );

    let second = runtime.execute_action(&serde_json::json!({
        "action":"file.output", "append":true, "path":path.to_string_lossy(), "format":"json", "payload":{"b":2}
    }));
    assert_eq!(second.len(), 1, "unexpected append outcomes: {second:?}");
    assert_eq!(
        second[0].action, "file.output",
        "file.output with append=true must retain the concrete action identity: {second:?}"
    );
    assert!(
        second[0].changed,
        "file.output append did not write: {second:?}"
    );
    assert_eq!(
        second[0].message.as_deref(),
        Some(path.to_string_lossy().as_ref()),
        "file.output append resolved a different final path: {second:?}"
    );

    let written = std::fs::read_to_string(&path).unwrap();
    assert!(written.contains("\"a\""));
    assert!(written.contains("\"b\""));
    let _ = std::fs::remove_file(path);
}

#[test]
fn render_rebuilds_active_tree_before_syncing_bound_native_state() {
    let mut runtime = RuntimeCore::new(json!({
        "state": {"data": {"show_b": false, "a": "A0", "b": "B0"}},
        "nodes": {
            "a": {"type":"rwTextInput", "bind":"$/data/a"},
            "b": {"type":"rwTextInput", "bind":"$/data/b"}
        },
        "layers": [{"id":"body", "root":{"$if":["$/data/show_b", "b", "a"]}}]
    }))
    .unwrap();

    let area = Rect::new(0, 0, 30, 3);
    let mut buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buffer, &mut runtime).unwrap();
    assert_eq!(runtime.registered_value("a").unwrap(), Some(json!("A0")));

    runtime.execute_action(&json!({
        "action":"set", "target":"$/data/show_b", "value":true
    }));
    let mut buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buffer, &mut runtime).unwrap();
    assert_eq!(runtime.registered_value("b").unwrap(), Some(json!("B0")));

    // Simulate a library caller changing application state directly between frames.
    // The next frame must rebuild active structure before deciding which persistent
    // native state receives the current bound value.
    runtime.state.set("$/data/a", json!("A1"));
    runtime.state.set("$/data/show_b", json!(false));

    let mut buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buffer, &mut runtime).unwrap();

    assert_eq!(runtime.registered_value("a").unwrap(), Some(json!("A1")));
}

#[test]
fn sequential_actions_see_structural_expression_changes_immediately() {
    let schema = json!({
        "state": {"data": {"show_b": false}},
        "actions": {
            "switch_and_focus": [
                {"action":"set", "target":"$/data/show_b", "value":true},
                {"action":"focus", "target":"b"}
            ]
        },
        "nodes": {
            "a": {"type":"rwButton", "props":{"text":"A"}},
            "b": {"type":"rwButton", "props":{"text":"B"}}
        },
        "layers": [{"id":"body", "root":{"$if":["$/data/show_b", "b", "a"]}}]
    });
    let mut runtime = RuntimeCore::new(schema).unwrap();
    runtime.execute_action(&json!("switch_and_focus"));
    assert_eq!(runtime.focus.current().map(|id| id.as_str()), Some("b"));
}

#[test]
fn roadmap_dynamic_action_handler_survives_runtime_rebuilds() {
    use tetelestui::runtime::{ActionCall, ActionOutcome};

    fn custom_mark(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
        let changed = runtime.state.set("$/data/custom_ran", json!(true));
        ActionOutcome {
            action: call.name.clone(),
            target: call.target.clone(),
            changed,
            message: None,
        }
    }

    let mut runtime = runtime(json!({"data": {"trigger": false, "custom_ran": false}}));
    runtime.actions.register_handler("plugin.mark", custom_mark);
    assert!(runtime.actions.has_handler("plugin.mark"));

    // `set` is structure-affecting and therefore forces RuntimeCore::rebuild().
    runtime.execute_action(&json!({
        "action":"set", "target":"$/data/trigger", "value":true
    }));
    assert!(
        runtime.actions.has_handler("plugin.mark"),
        "runtime rebuild erased a dynamically registered action handler"
    );

    let outcomes = runtime.execute_action(&json!({"action":"plugin.mark"}));
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].action, "plugin.mark");
    assert_eq!(runtime.state.get("$/data/custom_ran"), Some(&json!(true)));
}

#[test]
fn roadmap_delayed_continuation_resolves_runtime_expressions_on_resume() {
    let mut runtime = runtime(json!({"data": {"source": 1, "result": 0}}));

    runtime.execute_action(&json!({
        "action":"delay",
        "ms":1,
        "actions":[
            {"action":"set","target":"$/data/result","value":"$/data/source"}
        ]
    }));
    let timer = runtime.take_pending_timers().into_iter().next().unwrap();

    runtime.state.set("$/data/source", json!(2));
    runtime.resume_continuation(timer.continuation_id);

    assert_eq!(runtime.state.get("$/data/result"), Some(&json!(2)));
}

#[test]
fn roadmap_macro_data_argument_shadows_event_payload_placeholder() {
    let mut runtime = RuntimeCore::new(json!({
        "state": {"data": {"captured": null}},
        "actions": {
            "capture_data": [
                {"action":"set", "target":"$/data/captured", "value":"$data"}
            ]
        }
    }))
    .unwrap();

    runtime.execute_action(&json!({
        "action":"capture_data",
        "data":{"source":"macro-argument"}
    }));

    assert_eq!(
        runtime.state.get("$/data/captured"),
        Some(&json!({"source":"macro-argument"}))
    );
}

#[test]
fn focus_lifecycle_event_controls_are_scoped_away_from_outer_event() {
    let mut runtime = RuntimeCore::new(json!({
        "state": {"data": {}},
        "id": "b",
        "type": "rwButton",
        "props": {"text": "B"},
        "on": {
            "focus": [
                {"action":"event.stop_propagation"}
            ],
            "focus_changed": [
                {"action":"event.stop_propagation"}
            ]
        }
    }))
    .unwrap();

    runtime.execute_action(&json!("blur"));
    runtime.begin_event_control();
    runtime.prevent_event_default();
    runtime.execute_action(&json!({"action":"focus", "target":"b"}));

    assert_eq!(runtime.focus.current().map(|id| id.as_str()), Some("b"));
    assert!(
        runtime.event_default_prevented(),
        "focus lifecycle dispatch erased the outer event's prevent_default"
    );
    assert!(
        !runtime.event_propagation_stopped(),
        "focus lifecycle stop_propagation leaked into the outer event"
    );
}

#[test]
fn dynamically_registered_actions_refresh_structure_before_following_actions() {
    use tetelestui::runtime::{ActionCall, ActionOutcome};

    fn switch_branch(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
        let changed = runtime.state.set("$/data/show_b", json!(true));
        ActionOutcome {
            action: call.name.clone(),
            target: call.target.clone(),
            changed,
            message: None,
        }
    }

    let mut runtime = RuntimeCore::new(json!({
        "state": {"data": {"show_b": false}},
        "actions": {
            "switch_and_focus": [
                {"action":"plugin.switch_branch"},
                {"action":"focus", "target":"b"}
            ]
        },
        "nodes": {
            "a": {"type":"rwButton", "props":{"text":"A"}},
            "b": {"type":"rwButton", "props":{"text":"B"}}
        },
        "layers": [{"id":"body", "root":{"$if":["$/data/show_b", "b", "a"]}}]
    }))
    .unwrap();

    runtime
        .actions
        .register_handler("plugin.switch_branch", switch_branch);
    runtime.execute_action(&json!("switch_and_focus"));

    assert!(runtime.resolved.contains_id("b"));
    assert_eq!(runtime.focus.current().map(|id| id.as_str()), Some("b"));
}

#[test]
fn terminal_action_stops_following_macro_actions() {
    let mut runtime = RuntimeCore::new(json!({
        "state": {"data": {"after_quit": false}},
        "actions": {
            "leave": [
                {"action":"quit"},
                {"action":"set", "target":"$/data/after_quit", "value":true}
            ]
        }
    }))
    .unwrap();

    let outcomes = runtime.execute_action(&json!("leave"));
    assert_eq!(
        outcomes.len(),
        1,
        "actions after quit executed: {outcomes:?}"
    );
    assert_eq!(outcomes[0].action, "quit");
    assert_eq!(runtime.state.get("$/data/after_quit"), Some(&json!(false)));
}

#[test]
fn terminal_named_event_drops_queued_emissions_and_ignores_later_dispatch() {
    use tetelestui::runtime::RuntimeEvent;

    let mut runtime = RuntimeCore::new(json!({
        "state": {"data": {"queued_ran": false, "after_quit": false}},
        "on": {
            "begin": [
                {"action":"emit", "name":"queued"},
                {"action":"quit"},
                {"action":"set", "target":"$/data/after_quit", "value":true}
            ],
            "queued": {"action":"set", "target":"$/data/queued_ran", "value":true}
        }
    }))
    .unwrap();

    runtime.dispatch_event(RuntimeEvent::named("begin", None, json!(null)));
    assert_eq!(runtime.state.get("$/data/queued_ran"), Some(&json!(false)));
    assert_eq!(runtime.state.get("$/data/after_quit"), Some(&json!(false)));
    assert!(runtime.quit_requested);
    assert!(runtime.take_pending_timers().is_empty());

    runtime.dispatch_event(RuntimeEvent::named("queued", None, json!(null)));
    assert_eq!(runtime.state.get("$/data/queued_ran"), Some(&json!(false)));
    assert!(
        runtime
            .execute_action(&json!({
                "action":"set", "target":"$/data/queued_ran", "value":true
            }))
            .is_empty()
    );
}

#[test]
fn resumed_action_outcomes_append_after_earlier_events_in_same_turn() {
    use tetelestui::runtime::RuntimeEvent;

    let mut runtime = RuntimeCore::new(json!({
        "state": {"data": {"before": false, "after": false}},
        "on": {
            "before": {"action":"set", "target":"$/data/before", "value":true}
        }
    }))
    .unwrap();

    runtime.execute_action(&json!({
        "action":"delay", "ms":1,
        "actions":[{"action":"set", "target":"$/data/after", "value":true}]
    }));
    let timer = runtime.take_pending_timers().into_iter().next().unwrap();
    runtime.queue_event(RuntimeEvent::named("before", None, json!(null)));
    runtime.resume_continuation(timer.continuation_id);

    assert_eq!(runtime.state.get("$/data/before"), Some(&json!(true)));
    assert_eq!(runtime.state.get("$/data/after"), Some(&json!(true)));
    assert_eq!(
        runtime
            .last_actions
            .iter()
            .map(|outcome| outcome.action.as_str())
            .collect::<Vec<_>>(),
        vec!["set", "set"],
        "the continuation replaced preceding event outcomes"
    );
}

#[test]
fn delayed_event_actions_preserve_context_and_resolve_state_at_resume() {
    use tetelestui::runtime::{NodeId, RuntimeEvent};

    let mut runtime = RuntimeCore::new(json!({
        "state": {"data": {
            "source": 1, "late_value": null, "event_payload": null, "event_receiver": null
        }},
        "id": "receiver",
        "type": "rFill",
        "on": {
            "kick": [
                {"action":"delay", "ms":1},
                {"action":"set", "target":"$/data/late_value", "value":"$/data/source"},
                {"action":"set", "target":"$/data/event_payload", "value":"$data"},
                {"action":"set", "target":"$/data/event_receiver", "value":"$self"}
            ]
        }
    }))
    .unwrap();

    runtime.dispatch_event(RuntimeEvent::named(
        "kick",
        Some(NodeId::from("receiver")),
        json!({"from":"original-event"}),
    ));
    let timer = runtime.take_pending_timers().into_iter().next().unwrap();
    runtime.state.set("$/data/source", json!(2));
    runtime.resume_continuation(timer.continuation_id);

    assert_eq!(runtime.state.get("$/data/late_value"), Some(&json!(2)));
    assert_eq!(
        runtime.state.get("$/data/event_payload"),
        Some(&json!({"from":"original-event"}))
    );
    assert_eq!(
        runtime.state.get("$/data/event_receiver"),
        Some(&json!("receiver"))
    );
}

#[test]
fn named_event_prevent_default_does_not_stop_resolved_parent_bubbling() {
    use tetelestui::runtime::{NodeId, RuntimeEvent};

    let mut runtime = RuntimeCore::new(json!({
        "state": {"data": {"child_seen": false, "parent_seen": false}},
        "layers": [{"id":"body", "root":"parent"}],
        "nodes": {
            "parent": {
                "type":"yOverlay",
                "on": {"ping": {"action":"set", "target":"$/data/parent_seen", "value":true}},
                "children": [{"ref":"child"}]
            },
            "child": {
                "type":"rFill",
                "on": {"ping": [
                    {"action":"event.prevent_default"},
                    {"action":"set", "target":"$/data/child_seen", "value":true}
                ]}
            }
        }
    }))
    .unwrap();

    runtime.dispatch_event(RuntimeEvent::named(
        "ping",
        Some(NodeId::from("child")),
        json!(null),
    ));
    assert_eq!(runtime.state.get("$/data/child_seen"), Some(&json!(true)));
    assert_eq!(runtime.state.get("$/data/parent_seen"), Some(&json!(true)));
}

#[test]
fn named_event_stop_propagation_blocks_parent_but_finishes_current_handler() {
    use tetelestui::runtime::{NodeId, RuntimeEvent};

    let mut runtime = RuntimeCore::new(json!({
        "state": {"data": {"child_seen": false, "parent_seen": false}},
        "layers": [{"id":"body", "root":"parent"}],
        "nodes": {
            "parent": {
                "type":"yOverlay",
                "on": {"ping": {"action":"set", "target":"$/data/parent_seen", "value":true}},
                "children": [{"ref":"child"}]
            },
            "child": {
                "type":"rFill",
                "on": {"ping": [
                    {"action":"event.stop_propagation"},
                    {"action":"set", "target":"$/data/child_seen", "value":true}
                ]}
            }
        }
    }))
    .unwrap();

    runtime.dispatch_event(RuntimeEvent::named(
        "ping",
        Some(NodeId::from("child")),
        json!(null),
    ));
    assert_eq!(runtime.state.get("$/data/child_seen"), Some(&json!(true)));
    assert_eq!(runtime.state.get("$/data/parent_seen"), Some(&json!(false)));
}

#[test]
fn emitted_named_events_wait_until_current_handler_sequence_finishes() {
    use tetelestui::runtime::RuntimeEvent;

    let mut runtime = RuntimeCore::new(json!({
        "state": {"data": {"order": []}},
        "on": {
            "first": [
                {"action":"emit", "name":"second"},
                {"action":"array.push", "target":"$/data/order", "value":"first-finished"}
            ],
            "second": [
                {"action":"array.push", "target":"$/data/order", "value":"second-ran"}
            ]
        }
    }))
    .unwrap();

    runtime.dispatch_event(RuntimeEvent::named("first", None, json!(null)));
    assert_eq!(
        runtime.state.get("$/data/order"),
        Some(&json!(["first-finished", "second-ran"]))
    );
}

#[test]
fn structural_change_detaches_old_parent_before_named_event_bubbles() {
    use tetelestui::runtime::{NodeId, RuntimeEvent};

    let mut runtime = RuntimeCore::new(json!({
        "state": {"data": {"replace_branch": false, "stale_parent_ran": false}},
        "nodes": {
            "old_parent": {
                "type":"yOverlay",
                "on": {"ping": {"action":"set", "target":"$/data/stale_parent_ran", "value":true}},
                "children": [{"ref":"child"}]
            },
            "child": {
                "type":"rFill",
                "on": {"ping": {"action":"set", "target":"$/data/replace_branch", "value":true}}
            },
            "replacement": {"type":"rFill"}
        },
        "layers": [{
            "id":"body",
            "root":{"$if":["$/data/replace_branch", "replacement", "old_parent"]}
        }]
    }))
    .unwrap();

    runtime.dispatch_event(RuntimeEvent::named(
        "ping",
        Some(NodeId::from("child")),
        json!(null),
    ));

    assert!(runtime.resolved.contains_id("replacement"));
    assert!(!runtime.resolved.contains_id("old_parent"));
    assert_eq!(
        runtime.state.get("$/data/stale_parent_ran"),
        Some(&json!(false))
    );
}

#[test]
fn structural_change_deactivates_old_global_capture_binding() {
    use tetelestui::runtime::RuntimeEvent;

    let mut runtime = RuntimeCore::new(json!({
        "state": {"data": {"replace_branch": false, "stale_global_ran": false}},
        "on": {
            "flip": {"action":"set", "target":"$/data/replace_branch", "value":true}
        },
        "nodes": {
            "old": {
                "type":"rFill",
                "on_global": {
                    "flip": {"action":"set", "target":"$/data/stale_global_ran", "value":true}
                }
            },
            "replacement": {"type":"rFill"}
        },
        "layers": [{
            "id":"body",
            "root":{"$if":["$/data/replace_branch", "replacement", "old"]}
        }]
    }))
    .unwrap();

    runtime.dispatch_event(RuntimeEvent::named("flip", None, json!(null)));
    assert!(runtime.resolved.contains_id("replacement"));
    assert_eq!(
        runtime.state.get("$/data/stale_global_ran"),
        Some(&json!(false))
    );
}

#[test]
fn removed_target_cannot_receive_second_named_event_from_same_queued_turn() {
    use tetelestui::runtime::{NodeId, RuntimeEvent};

    let mut runtime = RuntimeCore::new(json!({
        "state": {"data": {"replace_branch": false, "stale_target_ran": false}},
        "nodes": {
            "old": {
                "type":"rFill",
                "on": {
                    "first": [
                        {"action":"emit", "name":"second", "target":"old"},
                        {"action":"set", "target":"$/data/replace_branch", "value":true}
                    ],
                    "second": {"action":"set", "target":"$/data/stale_target_ran", "value":true}
                }
            },
            "replacement": {"type":"rFill"}
        },
        "layers": [{
            "id":"body",
            "root":{"$if":["$/data/replace_branch", "replacement", "old"]}
        }]
    }))
    .unwrap();

    runtime.dispatch_event(RuntimeEvent::named(
        "first",
        Some(NodeId::from("old")),
        json!(null),
    ));
    assert!(runtime.resolved.contains_id("replacement"));
    assert_eq!(
        runtime.state.get("$/data/stale_target_ran"),
        Some(&json!(false))
    );
}
