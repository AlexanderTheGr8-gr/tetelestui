use ratatui::{
    buffer::Buffer,
    crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers},
    layout::Rect,
};
use serde_json::{Value, json};
use tetelestui::{
    builders::{rat_widget_calendar, rat_widget_combobox, rat_widget_date_input},
    registry::SchemaElementRegistry,
    runtime::{RuntimeCore, render_runtime_to_buffer},
};

fn render(runtime: &mut RuntimeCore) {
    let area = Rect::new(0, 0, 50, 12);
    let mut buf = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buf, runtime).unwrap();
}

#[test]
fn repeated_renders_do_not_reset_a_combobox_cursor() {
    let mut runtime = RuntimeCore::new(json!({
        "state": {"data": {"role": "editor"}},
        "nodes": {"role": {"type": "rwCombobox", "props": {"items": ["editor", "viewer"]}}},
        "layers": [{"id": "main", "root": "role"}]
    }))
    .unwrap();
    render(&mut runtime);
    let state = runtime
        .native_states
        .get_mut::<rat_widget_combobox::RatWidgetComboboxState>("role")
        .unwrap();
    state.text.set_cursor(3, false);
    let before = format!("{:?}", state.text.cursor());
    render(&mut runtime);
    let state = runtime
        .native_states
        .get::<rat_widget_combobox::RatWidgetComboboxState>("role")
        .unwrap();
    assert_eq!(format!("{:?}", state.text.cursor()), before);
    assert_eq!(runtime.state.get("$/data/role"), Some(&json!("editor")));
}

#[test]
fn incomplete_date_input_does_not_fail_during_next_render() {
    let mut runtime = RuntimeCore::new(json!({
        "state": {"data": {"due": "2026-06-16"}},
        "nodes": {"due": {"type": "rwDateInput", "state": {"pattern": "%Y-%m-%d"}}},
        "layers": [{"id": "main", "root": "due"}]
    }))
    .unwrap();
    render(&mut runtime);
    runtime
        .native_states
        .get_mut::<rat_widget_date_input::RatWidgetDateInputState>("due")
        .unwrap()
        .clear();
    runtime.sync_registered_projection("due").unwrap();
    assert_eq!(runtime.state.get("$/data/due"), Some(&Value::Null));
    render(&mut runtime);
}

#[test]
fn calendar_page_keys_change_month_without_changing_selected_date() {
    let registry = SchemaElementRegistry::core();
    let mut state = rat_widget_calendar::rat_widget_calendar_state_from_value(&json!({
        "id": "calendar", "state": {"date": "2026-06-01"}
    }))
    .unwrap();
    let down = Event::Key(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE));
    let up = Event::Key(KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE));
    registry
        .handle_event_result("rwCalendar", &mut state, true, &down)
        .unwrap()
        .expect("calendar handler");
    assert_eq!(
        state.start_date().format("%Y-%m-%d").to_string(),
        "2026-07-01"
    );
    registry
        .handle_event_result("rwCalendar", &mut state, true, &up)
        .unwrap()
        .expect("calendar handler");
    assert_eq!(
        state.start_date().format("%Y-%m-%d").to_string(),
        "2026-06-01"
    );
    assert!(state.selected_date().is_none());
    registry
        .handle_event_result("rwCalendar", &mut state, false, &down)
        .unwrap()
        .expect("calendar handler");
    assert_eq!(
        state.start_date().format("%Y-%m-%d").to_string(),
        "2026-06-01"
    );
}

#[test]
fn slider_vertical_keys_follow_requested_direction() {
    use tetelestui::builders::rat_widget_slider;
    let registry = SchemaElementRegistry::core();
    let mut state = rat_widget_slider::rat_widget_slider_state_from_value(&json!({
        "type": "rwSlider", "id": "vol", "props": {"range": [0, 100]},
        "state": {"range": [0, 100], "step": 1, "value": 50}
    }))
    .unwrap();
    let original = state.value();
    registry
        .handle_event_result(
            "rwSlider",
            &mut state,
            true,
            &Event::Key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)),
        )
        .unwrap();
    assert!(state.value() > original, "Up should increase the slider");
    registry
        .handle_event_result(
            "rwSlider",
            &mut state,
            true,
            &Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
        )
        .unwrap();
    assert_eq!(state.value(), original, "Down should decrease the slider");
}

#[test]
fn file_dialog_tab_is_reserved_for_internal_navigation() {
    use tetelestui::runtime::RuntimeEvent;
    let mut runtime = RuntimeCore::new(json!({
        "focus": {"initial": "dialog"},
        "nodes": {"dialog": {"type": "rwFileDialog", "id": "dialog",
            "focus": {"enabled": true}, "state": {}}},
        "layers": [{"id": "main", "root": "dialog"}]
    }))
    .unwrap();
    render(&mut runtime);
    let routes = runtime.dispatch_event(RuntimeEvent::from_crossterm(Event::Key(KeyEvent::new(
        KeyCode::Tab,
        KeyModifiers::NONE,
    ))));
    assert!(
        routes.iter().any(
            |r| r.target.as_ref().is_some_and(|v| v.as_str() == "dialog") && !r.handled_by_runtime
        ),
        "dialog should receive Tab natively"
    );
}

#[test]
fn checkbox_mouse_press_and_release_use_native_toggle() {
    use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    use tetelestui::builders::rat_widget_checkbox;

    let schema = json!({"type":"rwCheckbox","id":"check","props":{
        "text":"P2 registry", "behave_check":"single_click"
    }});
    let mut state = rat_widget_checkbox::rat_widget_checkbox_state_from_value(&schema).unwrap();
    let area = Rect::new(2, 2, 24, 3);
    let mut buf = Buffer::empty(Rect::new(0, 0, 40, 8));
    rat_widget_checkbox::render_schema_rat_widget_checkbox_to_buffer(
        area, &mut buf, &schema, &mut state,
    )
    .unwrap();
    assert!(!state.value());
    assert_eq!(
        state.behave_check,
        rat_widget::checkbox::CheckboxCheck::SingleClick
    );
    let registry = SchemaElementRegistry::core();
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        let event = Event::Mouse(MouseEvent {
            kind,
            column: 4,
            row: 2,
            modifiers: KeyModifiers::NONE,
        });
        registry
            .handle_event_result("rwCheckbox", &mut state, true, &event)
            .unwrap();
        assert!(
            state.value(),
            "single-click checkbox should toggle on Down, not wait for a double-click"
        );
    }
}

#[test]
fn playground_configures_p2_checkbox_for_single_click() {
    let schema: Value = serde_json::from_str(include_str!(
        "../examples/app/interactive_adapters_breakpoints.json"
    ))
    .unwrap();
    assert_eq!(
        schema["nodes"]["action_buttons"]["children"][3]["props"]["behave_check"],
        "single_click"
    );
}

#[test]
fn upstream_checkbox_default_remains_double_click() {
    use tetelestui::builders::rat_widget_checkbox;
    let schema = json!({"type":"rwCheckbox","id":"default_check","props":{"text":"Default"}});
    let mut state = rat_widget_checkbox::rat_widget_checkbox_state_from_value(&schema).unwrap();
    let area = Rect::new(2, 2, 24, 3);
    let mut buf = Buffer::empty(Rect::new(0, 0, 40, 8));
    rat_widget_checkbox::render_schema_rat_widget_checkbox_to_buffer(
        area, &mut buf, &schema, &mut state,
    )
    .unwrap();
    assert_eq!(
        state.behave_check,
        rat_widget::checkbox::CheckboxCheck::DoubleClick
    );
}

#[test]
fn native_number_cursor_move_requests_repaint_without_value_change() {
    use tetelestui::runtime::RuntimeWidgetAdapter;
    let mut runtime = RuntimeCore::new(json!({
        "focus": {"initial": "amount"},
        "state": {"data": {"amount": 42}},
        "nodes": {"amount": {"type": "rwNumberInput", "id": "amount",
            "bind": "$/data/amount", "state": {"pattern": "####0.00", "cursor": 0},
            "focus": {"enabled": true}}},
        "layers": [{"id": "main", "root": "amount"}]
    }))
    .unwrap();
    render(&mut runtime);
    let before_value = runtime.state.get("$/data/amount").cloned();
    let outcome = RuntimeWidgetAdapter::handle_crossterm_event(
        &mut runtime,
        Event::Key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE)),
    );
    assert!(
        outcome.changed,
        "native cursor navigation must request a new frame"
    );
    // NumberInput uses f64 internally, so a cursor-only projection may
    // normalize a JSON integer (42) to an equivalent JSON float (42.0).
    // Moving the caret must not change the numeric value.
    assert_eq!(
        runtime.state.get("$/data/amount").and_then(Value::as_f64),
        before_value.as_ref().and_then(Value::as_f64)
    );
}

#[test]
fn native_date_cursor_move_requests_repaint_without_value_change() {
    use tetelestui::runtime::RuntimeWidgetAdapter;
    let mut runtime = RuntimeCore::new(json!({
        "focus": {"initial": "due"},
        "state": {"data": {"due": "2026-06-16"}},
        "nodes": {"due": {"type": "rwDateInput", "id": "due",
            "bind": "$/data/due", "state": {"pattern": "%Y-%m-%d", "cursor": 0},
            "focus": {"enabled": true}}},
        "layers": [{"id": "main", "root": "due"}]
    }))
    .unwrap();
    render(&mut runtime);
    let before_value = runtime.state.get("$/data/due").cloned();
    let outcome = RuntimeWidgetAdapter::handle_crossterm_event(
        &mut runtime,
        Event::Key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE)),
    );
    assert!(
        outcome.changed,
        "native date cursor navigation must request a new frame"
    );
    assert_eq!(runtime.state.get("$/data/due").cloned(), before_value);
}

#[test]
fn native_file_dialog_tab_requests_repaint_for_internal_focus_change() {
    use tetelestui::{builders::rat_widget_file_dialog, runtime::RuntimeWidgetAdapter};
    let mut runtime = RuntimeCore::new(json!({
        "focus": {"initial": "dialog"},
        "nodes": {"dialog": {"type": "rwFileDialog", "id": "dialog",
            "focus": {"enabled": true},
            "state": {"active": true, "mode": "open", "path": "."}}},
        "layers": [{"id": "main", "root": "dialog"}]
    }))
    .unwrap();
    let area = Rect::new(0, 0, 100, 35);
    render_runtime_to_buffer(area, &mut Buffer::empty(area), &mut runtime).unwrap();
    assert!(
        runtime
            .native_states
            .get::<rat_widget_file_dialog::RatWidgetFileDialogState>("dialog")
            .expect("dialog native state")
            .active()
    );
    let outcome = RuntimeWidgetAdapter::handle_crossterm_event(
        &mut runtime,
        Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
    );
    assert!(outcome.changed, "internal dialog Tab must trigger a redraw");
    assert_eq!(
        runtime.focus.current().map(|id| id.as_str()),
        Some("dialog")
    );
}

#[test]
fn roadmap_reference_tab_advances_once_in_declared_order() {
    use tetelestui::runtime::RuntimeEvent;

    let schema: Value = serde_json::from_str(include_str!("../Roadmap_Based_Schema_Example.json"))
        .expect("reference schema JSON");
    let mut runtime = RuntimeCore::new(schema).expect("reference runtime");
    // At startup the default breakpoint is compact. The reference schema
    // places Search only in its wide layout, so set a wide viewport before
    // asserting the wide-layout focus order.
    let area = Rect::new(0, 0, 120, 40);
    let mut buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buffer, &mut runtime).unwrap();
    assert_eq!(runtime.focus.current().map(|id| id.as_str()), Some("name"));

    // RuntimeCore already owns Tab navigation. A duplicate schema-level
    // focus_next handler would skip one candidate on each physical Tab.
    for id in ["role", "search", "users_table", "enabled"] {
        runtime.dispatch_event(RuntimeEvent::key("tab"));
        assert_eq!(runtime.focus.current().map(|id| id.as_str()), Some(id));
    }
}

#[test]
fn playground_menubar_selection_updates_visible_action() {
    use tetelestui::runtime::RuntimeEvent;

    let schema: Value = serde_json::from_str(include_str!(
        "../examples/app/interactive_adapters_breakpoints.json"
    ))
    .expect("playground schema JSON");
    let mut runtime = RuntimeCore::new(schema).expect("playground runtime");
    let area = Rect::new(0, 0, 120, 40);
    let mut buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buffer, &mut runtime).unwrap();
    assert_eq!(
        runtime.native_states.type_name("main_menu"),
        Some("RatWidgetMenubar")
    );

    for (menu, selected, expected) in [
        (0, 0, "file/open"),
        (0, 1, "file/save"),
        (1, 0, "edit/undo"),
        (2, 0, "view/logs"),
        (3, 0, "help/about"),
    ] {
        runtime.dispatch_event(RuntimeEvent::named(
            "submit",
            Some("main_menu".into()),
            json!({"menu":menu, "selected":selected}),
        ));
        assert_eq!(
            runtime.state.get("$/data/menu_action"),
            Some(&json!(expected))
        );
    }
}

#[test]
fn playground_menubar_styles_submenu_focus_and_preserves_visible_hotkey_hints() {
    let schema: Value = serde_json::from_str(include_str!(
        "../examples/app/interactive_adapters_breakpoints.json"
    ))
    .unwrap();
    let menu = &schema["nodes"]["main_menu"]["props"];
    assert_eq!(menu["submenu_focus_style"]["bg"], "yellow");
    assert_eq!(menu["submenu_key_style"]["bg"], "blue");
    assert_eq!(menu["menus"][0]["items"][0], "_Open|O");
    assert_eq!(menu["menus"][0]["items"][1], "_Save|S");
}
