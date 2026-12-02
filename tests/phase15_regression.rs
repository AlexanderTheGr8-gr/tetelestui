use ratatui::{buffer::Buffer, layout::Rect};
use serde_json::{Value, json};
use tetelestui::{
    builders::{advanced_table::AdvancedTableState, rat_widget_table::RatWidgetTableState},
    registry::SchemaElementRegistry,
    runtime::{RuntimeCore, RuntimeEvent, render_runtime_to_buffer},
};

fn render(runtime: &mut RuntimeCore, width: u16, height: u16) {
    let area = Rect::new(0, 0, width, height);
    let mut buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buffer, runtime).unwrap();
}

#[test]
fn table_families_are_three_distinct_registrations() {
    let registry = SchemaElementRegistry::core();
    for (alias, canonical) in [
        ("rTable", "RatatuiTable"),
        ("rwTable", "RatWidgetTable"),
        ("yAdvancedTable", "TetelestuiAdvancedTable"),
    ] {
        assert_eq!(registry.resolve(alias).unwrap().canonical_name(), canonical);
    }
    assert!(!registry.has_registered_type("Table"));
}

#[test]
fn ratatui_table_remains_anonymous_and_stateless() {
    let registry = SchemaElementRegistry::core();
    let reg = registry.resolve("rTable").unwrap();
    assert!(!reg.capabilities().stateful);
    let node =
        json!({"type":"rTable","props":{"rows":[["a","b"]],"widths":[{"length":5},{"length":5}]}});
    let area = Rect::new(0, 0, 20, 3);
    let mut buf = Buffer::empty(area);
    registry
        .render_value_to_buffer(area, &mut buf, &node)
        .unwrap();
}

#[test]
fn rw_table_uses_persistent_upstream_row_set_state() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"selected":[]}},
        "nodes":{"t":{
            "type":"rwTable","bind":"$/data/selected",
            "props":{"rows":[["one"],["two"],["three"]],"widths":[{"fill":1}]}
        }},
        "layers":[{"id":"base","root":{"ref":"t"}}]
    }))
    .unwrap();
    render(&mut runtime, 30, 6);
    assert_eq!(runtime.native_states.type_name("t"), Some("RatWidgetTable"));
    assert!(
        runtime
            .native_states
            .get::<RatWidgetTableState>("t")
            .is_some()
    );
}

#[test]
fn advanced_table_binds_full_row_when_value_field_is_omitted() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"pick":null}},
        "nodes":{"adv":{
            "type":"yAdvancedTable","bind":"$/data/pick",
            "props":{
                "multiple":false,
                "columns":[{"key":"name","title":"Name","width":{"length":12}},"score"],
                "data":[{"name":"Alpha","score":1},{"name":"Beta","score":2}]
            }
        }},
        "layers":[{"id":"base","root":{"ref":"adv"}}]
    }))
    .unwrap();
    render(&mut runtime, 40, 8);
    {
        let state = runtime
            .native_states
            .get_mut::<AdvancedTableState>("adv")
            .unwrap();
        assert!(
            state
                .set_selected_value(&json!({"name":"Beta","score":2}))
                .unwrap()
        );
    }
    runtime.sync_registered_projection("adv").unwrap();
    assert_eq!(
        runtime.state.get("$/data/pick"),
        Some(&json!({"name":"Beta","score":2}))
    );
}

#[test]
fn advanced_table_value_field_binds_selected_field() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"pick":null}},
        "nodes":{"adv":{
            "type":"yAdvancedTable","bind":"$/data/pick",
            "props":{
                "multiple":false,"value_field":"id",
                "columns":["id","name"],
                "data":[{"id":10,"name":"A"},{"id":20,"name":"B"}]
            }
        }},
        "layers":[{"id":"base","root":{"ref":"adv"}}]
    }))
    .unwrap();
    render(&mut runtime, 40, 8);
    runtime
        .native_states
        .get_mut::<AdvancedTableState>("adv")
        .unwrap()
        .set_selected_value(&json!(20))
        .unwrap();
    runtime.sync_registered_projection("adv").unwrap();
    assert_eq!(runtime.state.get("$/data/pick"), Some(&json!(20)));
}

#[test]
fn advanced_table_single_selection_replaces_previous_row() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"pick":null}},
        "nodes":{"adv":{
            "type":"yAdvancedTable","bind":"$/data/pick",
            "props":{
                "multiple":false,
                "columns":["name"],
                "data":[{"name":"A"},{"name":"B"}]
            }
        }},
        "layers":[{"id":"base","root":{"ref":"adv"}}]
    }))
    .unwrap();
    render(&mut runtime, 30, 6);

    let actions = runtime.actions.clone();
    actions.execute_value(
        &mut runtime,
        &json!({
            "action":"table.selection.toggle_row","target":"adv","row":0
        }),
        &Value::Null,
        0,
    );
    let actions = runtime.actions.clone();
    actions.execute_value(
        &mut runtime,
        &json!({
            "action":"table.selection.toggle_row","target":"adv","row":1
        }),
        &Value::Null,
        0,
    );
    assert_eq!(runtime.state.get("$/data/pick"), Some(&json!({"name":"B"})));
}

#[test]
fn advanced_table_actions_use_dynamic_action_registry() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"pick":[]}},
        "nodes":{"adv":{
            "type":"yAdvancedTable","bind":"$/data/pick",
            "props":{
                "cell_scroll":true,
                "columns":[{"key":"name","width":{"length":8}}],
                "data":[{"name":"abcdefghijk"},{"name":"ghijklmnopqr"}]
            }
        }},
        "layers":[{"id":"base","root":{"ref":"adv"}}]
    }))
    .unwrap();
    render(&mut runtime, 30, 6);

    let actions = runtime.actions.clone();
    let out = actions.execute_value(
        &mut runtime,
        &json!({
            "action":"table.selection.toggle_row","target":"adv","row":1
        }),
        &Value::Null,
        0,
    );
    assert!(out.iter().all(|o| o.message.is_none()));
    assert_eq!(
        runtime.state.get("$/data/pick"),
        Some(&json!([{"name":"ghijklmnopqr"}]))
    );

    let actions = runtime.actions.clone();
    actions.execute_value(
        &mut runtime,
        &json!({
            "action":"table.scroll","target":"adv","direction":"right","amount":2
        }),
        &Value::Null,
        0,
    );
    assert_eq!(runtime.state.get("$/widgets/adv/x_offset"), Some(&json!(2)));
}

#[test]
fn cell_scroll_stops_at_text_end_and_keeps_short_columns_stationary() {
    let node = json!({
        "type":"yAdvancedTable",
        "props": {"cell_scroll":true, "multiple":true,
            "selection":{"navigation":"cursor"},
            "columns":[{"key":"path","width":"length:10"},
                       {"key":"owner","width":"length:10"}],
            "data":[{"path":"abcdefghijklmnopqrstuvwxyz","owner":"bob"}]}
    });
    let mut state =
        tetelestui::builders::advanced_table::advanced_table_state_from_value(&node).unwrap();
    let area = Rect::new(0, 0, 55, 8);
    let mut buffer = Buffer::empty(area);
    tetelestui::builders::advanced_table::render_advanced_table_to_buffer(
        area,
        &mut buffer,
        &node,
        &mut state,
    )
    .unwrap();
    assert!(state.scroll(200, 0));
    let projected = tetelestui::builders::advanced_table::project_advanced_table_state(&state);
    assert_eq!(projected["x_offset"], 16);
    assert!(!state.scroll(200, 0));
    assert!(state.scroll(-200, 0));
    assert_eq!(
        tetelestui::builders::advanced_table::project_advanced_table_state(&state)["x_offset"],
        0
    );
}

#[test]
fn table_heuristic_and_legacy_runtime_dispatch_are_gone() {
    let universal = include_str!("../src/builders/universal.rs");
    let legacy = include_str!("../src/registry_legacy.rs");
    let adapter = include_str!("../src/runtime/widget_adapter.rs");
    assert!(!universal.contains("looks_like_rat_widget_table"));
    assert!(!legacy.contains("looks_like_rat_widget_table"));
    assert!(!adapter.contains("WidgetKind::Table"));
    assert!(!adapter.contains("WidgetKind::Table =>"));
    assert!(!adapter.contains("fn handle_table("));
}

#[test]
fn cursor_navigation_keeps_checked_paths_independent() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"selected_paths":[]}},
        "focus":{"initial":"paths_table"},
        "nodes":{"paths_table":{
            "type":"yAdvancedTable", "bind":"$/data/selected_paths",
            "state":{"selected_rows":{"lead":0}},
            "props":{
                "multiple":true,
                "value_field":"path",
                "selection":{"mode":"multi","navigation":"cursor"},
                "columns":[{"key":"path","width":{"length":20}}],
                "data":[{"path":"/one"},{"path":"/two"},{"path":"/three"}]
            }
        }},
        "layers":[{"id":"base","root":"paths_table"}]
    }))
    .unwrap();
    render(&mut runtime, 50, 10);
    {
        let table = runtime
            .native_states
            .get_mut::<AdvancedTableState>("paths_table")
            .unwrap();
        assert_eq!(table.table.lead(), Some(0));
        assert!(table.selected_indices().is_empty());
        assert!(table.toggle_row(None));
        assert_eq!(table.selected_value(), json!(["/one"]));
        table.move_rows(1);
        assert_eq!(table.table.lead(), Some(1));
        assert_eq!(
            table.selected_value(),
            json!(["/one"]),
            "navigation cannot clear checked paths"
        );
        assert!(table.toggle_row(None));
        assert_eq!(table.selected_value(), json!(["/one", "/two"]));
    }
}

#[test]
fn cursor_mode_select_all_clear_invert_keep_the_current_row() {
    let node = json!({
        "type":"yAdvancedTable",
        "state":{"selected_rows":{"lead":0}},
        "props":{"selection":{"mode":"multi","navigation":"cursor"},"multiple":true,
            "value_field":"path","columns":["path"],
            "data":[{"path":"/a"},{"path":"/b"},{"path":"/c"}]}
    });
    let mut table =
        tetelestui::builders::advanced_table::advanced_table_state_from_value(&node).unwrap();
    assert_eq!(table.table.lead(), Some(0));
    assert!(table.select_all_rows());
    assert_eq!(table.selected_value(), json!(["/a", "/b", "/c"]));
    assert!(table.toggle_row(Some(1)));
    assert_eq!(table.selected_value(), json!(["/a", "/c"]));
    assert!(table.invert_selected_rows());
    assert_eq!(table.selected_value(), json!(["/b"]));
    assert!(table.clear_selected_rows());
    assert_eq!(table.selected_value(), json!([]));
    assert_eq!(table.table.lead(), Some(0));
}

#[test]
fn picker_schema_has_correct_focus_shortcuts_and_dynamic_inputs() {
    let schema = tetelestui::schema::load_schema_value_from_path(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/app/user_group_path_picker.json"
    ))
    .unwrap();
    assert_eq!(schema["focus"]["initial"], "selected_user");
    assert_eq!(schema["nodes"]["picker"]["children"][0]["focus"], false);
    assert_eq!(
        schema["nodes"]["paths_table"]["props"]["selection"]["navigation"],
        "cursor"
    );
    for key in [
        "key:a",
        "key:shift+a",
        "key:i",
        "key: ",
        "key:left",
        "key:right",
    ] {
        assert!(
            schema["nodes"]["paths_table"]["on"].get(key).is_some(),
            "missing {key}"
        );
    }
    assert_eq!(schema["on"]["key:enter"], "return");
    assert_eq!(
        schema["nodes"]["paths_table"]["props"]["columns"],
        "$/widgets/paths_table/columns"
    );
    assert_eq!(
        schema["data_files"]["$/widgets/paths_table/columns"],
        "user_group_path_picker_data/columns.json"
    );
    assert_eq!(
        schema["state"]["widgets"]["paths_table"]["columns"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        schema["data_files"]["$/widgets/users"],
        "user_group_path_picker_data/users.json"
    );
    assert!(schema["nodes"]["selected_user"]["props"]["items"].is_object());
    assert!(schema["nodes"]["selected_group"]["props"]["items"].is_object());
}

#[test]
fn picker_schema_renders_with_dynamic_users_groups_and_paths() {
    let schema = tetelestui::schema::load_schema_value_from_path(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/app/user_group_path_picker.json"
    ))
    .unwrap();
    let mut runtime = RuntimeCore::new(schema).unwrap();
    render(&mut runtime, 110, 25);
    assert!(
        runtime
            .native_states
            .get::<AdvancedTableState>("paths_table")
            .is_some()
    );
    assert_eq!(runtime.state.get("$/data/selected_paths"), Some(&json!([])));
    assert_eq!(
        runtime.state.get("$/widgets/users"),
        Some(&json!(["alice", "bob", "carol"]))
    );
    assert_eq!(
        runtime
            .state
            .get("$/widgets/paths")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        5
    );
}

#[test]
fn picker_enter_returns_default_data_instead_of_activating_choice() {
    let schema = tetelestui::schema::load_schema_value_from_path(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/app/user_group_path_picker.json"
    ))
    .unwrap();
    let mut runtime = RuntimeCore::new(schema).unwrap();
    render(&mut runtime, 110, 25);
    runtime.dispatch_event(RuntimeEvent::key("enter"));
    assert!(runtime.quit_requested);
    assert_eq!(
        runtime.requested_result().unwrap()["selected_user"],
        "alice"
    );
}

#[test]
fn process_spawn_is_registered_and_rejects_missing_program() {
    let mut runtime =
        RuntimeCore::new(json!({"state":{"data":{}},"nodes":{},"layers":[],"app":{"permissions":["$process.spawn"]}})).unwrap();
    assert!(runtime.actions.has_handler("process.spawn"));
    // A missing executable is rejected without needing launcher configuration.
    // Never start an external process in this test.
    let registry = runtime.actions.clone();
    let results = registry.execute_value(
        &mut runtime,
        &json!({"action":"process.spawn"}),
        &Value::Null,
        0,
    );
    assert!(
        results[0]
            .message
            .as_ref()
            .is_some_and(|s| s.contains("process.spawn"))
    );
}

#[test]
fn picker_selection_actions_update_bound_paths() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"paths":[],"selected_paths":[]}},
        "nodes":{"paths_table":{
            "type":"yAdvancedTable", "bind":"$/data/selected_paths",
            "state":{"selected_rows":{"lead":0}},
            "props":{"multiple":true,"value_field":"path",
                "selection":{"navigation":"cursor"},
                "columns":["path"],
                "data":[{"path":"/a"},{"path":"/b"}]}
        }},
        "layers":[{"id":"main","root":"paths_table"}]
    }))
    .unwrap();
    render(&mut runtime, 50, 8);
    for (action, expected) in [
        ("table.selection.select_all", json!(["/a", "/b"])),
        ("table.selection.invert", json!([])),
        ("table.selection.select_all", json!(["/a", "/b"])),
        ("table.selection.clear", json!([])),
    ] {
        let registry = runtime.actions.clone();
        let outcomes = registry.execute_value(
            &mut runtime,
            &json!({"action":action,"target":"paths_table"}),
            &Value::Null,
            0,
        );
        assert!(
            outcomes.iter().all(|out| out.message.is_none()),
            "{action}: {outcomes:?}"
        );
        assert_eq!(
            runtime.state.get("$/data/selected_paths"),
            Some(&expected),
            "{action}"
        );
    }
}
