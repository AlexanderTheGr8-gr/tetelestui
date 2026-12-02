//! The compact schema forms must preserve ordinary runtime semantics.
use ratatui::{buffer::Buffer, layout::Rect};
use serde_json::{Value, json};
use tetelestui::{
    runtime::{RuntimeCore, RuntimeEvent, render_runtime_to_buffer},
    schema::resolve_value,
};

#[test]
fn optional_if_and_switch_are_lazy_in_expression_positions() {
    let state = json!({"data":{"flag":true}});
    for (expression, expected) in [
        (json!({"$?":[true, 7]}), json!(7)),
        (json!({"$if":[false, {"$int":[1]}]}), Value::Null),
        (json!({"$!if":[true, {"$int":[1]}]}), Value::Null),
        (json!({"$!if":[false, 7]}), json!(7)),
        (
            json!({"$switch":[[false, {"$int":[1]}], ["$/data/flag", "first"],
                           [{"$int":[1]}, "never"]]}),
            json!("first"),
        ),
        (json!({"$switch":[[false, 1], [true, 2]]}), json!(2)),
        (json!({"$switch":[[false, 1]]}), Value::Null),
    ] {
        assert_eq!(resolve_value(&expression, &state).unwrap(), expected);
    }
    for malformed in [
        json!({"$if":[true]}),
        json!({"$if":[true,1,2,3]}),
        json!({"$switch":[[true,1],[false]]}),
        json!({"$switch":{}}),
    ] {
        assert!(resolve_value(&malformed, &state).is_err());
    }
}

#[test]
fn direct_format_uses_state_and_loop_references_without_recursive_interpolation() {
    let state = json!({"data":{"name":"Ada", "flag":true, "text":"{{$/data/name}}", "n":7}});
    assert_eq!(resolve_value(&json!({"$format_1":"{{$/data/name}}: {{$/data/n}} / {{$!/data/flag}} / {{$/data/missing}}"}), &state).unwrap(), json!("Ada: 7 / false / "));
    assert_eq!(
        resolve_value(&json!({"$format_1":"{{$/data/text}}"}), &state).unwrap(),
        json!("{{$/data/name}}")
    );
    assert_eq!(
        resolve_value(
            &json!({"$map":[["A","B"],{"$format_1":"{{$l_i}}:{{$l_e}}"}]}),
            &state
        )
        .unwrap(),
        json!(["0:A", "1:B"])
    );
    for expression in [
        json!({"$format_1":42}),
        json!({"$format_1":"{{unknown}}"}),
        json!({"$format_1":"{{$/data/name"}),
    ] {
        assert!(resolve_value(&expression, &state).is_err());
    }
}

fn assert_ok(runtime: &mut RuntimeCore, action: Value) {
    let outcomes = runtime.execute_action(&action);
    assert!(
        outcomes.iter().all(|outcome| outcome.action != "error"),
        "{outcomes:?}"
    );
}

#[test]
fn compact_actions_and_aliases_use_normal_bindings_focus_and_event_context() {
    let mut runtime = RuntimeCore::new(json!({
        "type":"rLayout", "id":"root",
        "props":{"direction":"vertical","constraints":["length:1","length:1","min:1"]},
        "path_aliases":{"p":"$/data/form", "r":"$/runtime"},
        "state":{"data":{"form":{"name":"Ada","ready":false,"hit":0},"literal":"$@p/name"}},
        "focus":{"initial":"a"},
        "children":[
            {"type":"rwTextInput","id":"a","focus":10,"bind":"$@p/name",
             "on":[{"when":"$@p/ready","events":{"key:[f6 f7]":{"$set":["$@p/hit",1]}}},
                    {"events":{"key:ctrl+@ key:ctrl+space":{"$set":["$@p/hit",2]}}}]},
            {"type":"rwButton","id":"b","focus":20,"props":{"text":"B"}},
            {"type":"rParagraph","id":"label","props":{"text":{"$format_1":"Name: {{$@p/name}}"}}}
        ],
        "actions":{
            "rename":{"$set":["$@p/name","Grace"]},
            "toggle_ready":{"$toggle":"$@p/ready"},
            "focus_b":{"$focus":"b"},
            "write_protected":{"$set":{"$@p/hit":99,"$@r/focused":"bad"}}
        },
        "on_global":{"key:f8 key:f9":"toggle_ready"}
    }))
    .unwrap();
    assert_eq!(
        runtime.bindings.binding_for("a").unwrap().path,
        "$/data/form/name"
    );
    assert_eq!(
        runtime.state.get("$/data/literal"),
        Some(&json!("$@p/name"))
    );
    assert!(runtime.schema.get("path_aliases").is_none());
    assert!(
        runtime
            .actions
            .bindings
            .iter()
            .any(|b| b.event == "key:ctrl+ ")
    );
    let area = Rect::new(0, 0, 60, 8);
    let mut buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buffer, &mut runtime).unwrap();
    assert_eq!(runtime.focus.current().unwrap().as_str(), "a");
    assert_ok(&mut runtime, json!("rename"));
    assert_eq!(runtime.state.get("$/data/form/name"), Some(&json!("Grace")));
    assert_eq!(
        runtime
            .resolved_schema()
            .unwrap()
            .pointer("/children/2/props/text"),
        Some(&json!("Name: Grace"))
    );
    runtime.dispatch_event(RuntimeEvent::key("f6"));
    assert_eq!(runtime.state.get("$/data/form/hit"), Some(&json!(0)));
    runtime.dispatch_event(RuntimeEvent::key("f8"));
    runtime.dispatch_event(RuntimeEvent::key("f7"));
    assert_eq!(runtime.state.get("$/data/form/hit"), Some(&json!(1)));
    assert_ok(&mut runtime, json!("focus_b"));
    assert_eq!(runtime.focus.current().unwrap().as_str(), "b");
    assert_ok(&mut runtime, json!({"$set":["$/data/form/hit",0]}));
    runtime.dispatch_event(RuntimeEvent::key("f7"));
    assert_eq!(runtime.state.get("$/data/form/hit"), Some(&json!(0)));
    runtime.dispatch_event(RuntimeEvent::key("f9"));
    assert_eq!(runtime.state.get("$/data/form/ready"), Some(&json!(false)));
    let outcomes = runtime.execute_action(&json!("write_protected"));
    assert_eq!(outcomes[0].action, "error");
    assert_eq!(runtime.state.get("$/data/form/hit"), Some(&json!(0)));
    assert_eq!(runtime.focus.current().unwrap().as_str(), "b");
}

#[test]
fn batch_assignments_use_pre_batch_values_and_reject_partial_mutations() {
    let mut runtime =
        RuntimeCore::new(json!({"type":"rFill","id":"root","state":{"data":{"a":1,"b":2}}}))
            .unwrap();
    assert_ok(
        &mut runtime,
        json!({"$set":{"$/data/a":"$/data/b","$/data/b":"$/data/a"}}),
    );
    assert_eq!(runtime.state.data, json!({"a":2,"b":1}));
    let before = runtime.state.data.clone();
    for action in [
        json!({"$set":{"$/data/a":0,"$/runtime/focused":"forbidden"}}),
        json!({"$set":{"$/data/a":0,"$/data/b":{"$int":[1]}}}),
        json!({"$set":{"$/data/a":0,"$/data/b":{"$fs.exists":"."}}}),
        json!({"$set":{"$/data":{},"$/data/a":0}}),
        json!({"$set":{"$/data/a":0,"invalid":1}}),
        json!({"$set":["$/data/a"]}),
        json!({"$toggle":null}),
    ] {
        let outcomes = runtime.execute_action(&action);
        assert_eq!(outcomes[0].action, "error", "{action}");
        assert_eq!(runtime.state.data, before, "{action}");
        assert!(runtime.take_os_tasks().is_empty());
    }
}

#[test]
fn action_switch_and_compact_set_preserve_worker_continuation() {
    let mut runtime = RuntimeCore::new(json!({
        "type":"rFill","id":"root","state":{"data":{"done":false}},
        "actions":{"run":{"$switch":[[false,"invalid_unselected_action"],[true,[
            {"$?": [false,"invalid_unselected_action"]},
            {"$set":["$/data/result",{"$fs.exists":"."}]},
            {"$set":["$/data/done",true]}
        ]]]}}
    }))
    .unwrap();
    assert_ok(&mut runtime, json!("run"));
    assert_eq!(runtime.state.get("$/data/done"), Some(&json!(false)));
    let tasks = runtime.take_os_tasks();
    assert_eq!(tasks.len(), 1);
    for task in tasks {
        assert!(runtime.finish_os_task(task.run()));
    }
    assert_eq!(runtime.state.get("$/data/result/ok"), Some(&json!(true)));
    assert_eq!(runtime.state.get("$/data/done"), Some(&json!(true)));
}

#[test]
fn invalid_aliases_and_guard_groups_fail_during_schema_loading() {
    for schema in [
        json!({"type":"rParagraph","props":{"text":"$@missing/x"}}),
        json!({"type":"rFill","path_aliases":{"p":"$@q"}}),
        json!({"type":"rFill","path_aliases":{"p":"$/unknown"}}),
        json!({"type":"rFill","path_aliases":{"p":"$/data"},"actions":{"x":{"$set":{"$@p/a":1,"$/data/a":2}}}}),
        json!({"type":"rFill","on_global":[{"when":true}]}),
        json!({"type":"rFill","on_global":{"key:a | ":"quit"}}),
    ] {
        assert!(RuntimeCore::new(schema.clone()).is_err(), "{schema}");
    }
}

#[test]
fn grouped_global_bindings_check_guards_at_event_time_in_group_order() {
    let mut runtime = RuntimeCore::new(json!({
        "type":"rFill","id":"root",
        "state":{"data":{"ready":false,"hit":false}},
        "on_global":[
            {"events":{"key:f6":{"$toggle":"$/data/ready"}}},
            {"when":"$/data/ready","events":{"key:f6":{"$toggle":"$/data/hit"}}}
        ]
    }))
    .unwrap();
    runtime.dispatch_event(RuntimeEvent::key("f6"));
    assert_eq!(runtime.state.get("$/data/hit"), Some(&json!(true)));
    runtime.dispatch_event(RuntimeEvent::key("f6"));
    assert_eq!(runtime.state.get("$/data/ready"), Some(&json!(false)));
    assert_eq!(runtime.state.get("$/data/hit"), Some(&json!(true)));
}

#[test]
fn data_file_aliases_are_expanded_without_interpreting_imported_data() {
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };
    let file = std::env::temp_dir().join(format!(
        "tetelestui-sugar-{}-{}.json",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::write(&file, r#"{"literal":"$@p/unchanged"}"#).unwrap();
    let source = json!({
        "type":"rFill", "id":"root", "path_aliases":{"p":"$/data"},
        "data_files":{"$@p/imported":file}
    })
    .to_string();
    let loaded = tetelestui::schema::load_schema_value_from_inline_source(&source);
    fs::remove_file(&file).unwrap();
    let runtime = RuntimeCore::new(loaded.unwrap()).unwrap();
    assert_eq!(
        runtime.state.get("$/data/imported/literal"),
        Some(&json!("$@p/unchanged"))
    );
}

#[test]
fn mixed_event_names_dispatch_with_normal_raw_and_named_event_routing() {
    let mut runtime = RuntimeCore::new(json!({
        "type":"rFill", "id":"root",
        "state":{"data":{"hit":false}},
        "on_global":{
            "key:[a b space comma pipe left_bracket right_bracket ctrl+space] key:c key:d custom.done":
                {"$toggle":"$/data/hit"}
        }
    }))
    .unwrap();
    for key in ["a", "b", " ", ",", "|", "[", "]", "c", "d"] {
        assert_ok(&mut runtime, json!({"$set":["$/data/hit",false]}));
        runtime.dispatch_event(RuntimeEvent::key(key));
        assert_eq!(runtime.state.get("$/data/hit"), Some(&json!(true)), "{key}");
    }
    assert_ok(&mut runtime, json!({"$set":["$/data/hit",false]}));
    runtime.dispatch_event(RuntimeEvent::key_with_modifiers(" ", ["ctrl"]));
    assert_eq!(runtime.state.get("$/data/hit"), Some(&json!(true)));
    assert_ok(&mut runtime, json!({"$set":["$/data/hit",false]}));
    runtime.dispatch_event(RuntimeEvent::named("custom.done", None, Value::Null));
    assert_eq!(runtime.state.get("$/data/hit"), Some(&json!(true)));
}
