use serde_json::json;
use tetelestui::{
    builders::{rat_widget_choice, rat_widget_combobox},
    registry::SchemaElementRegistry,
    runtime::{
        FocusRequest, LayerStack, RuntimeCore, RuntimeWidgetAdapter, SurfaceOrder,
        render_runtime_to_buffer,
    },
};

fn render(runtime: &mut RuntimeCore, width: u16, height: u16) {
    use ratatui::{buffer::Buffer, layout::Rect};
    let area = Rect::new(0, 0, width, height);
    let mut buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buffer, runtime).unwrap();
}

fn choice_runtime(surface_order: &str) -> RuntimeCore {
    RuntimeCore::new(json!({
        "state":{"data":{"choice":0}},
        "focus":{"initial":"choice"},
        "nodes":{"choice":{
            "type":"rwChoice","bind":"$/data/choice","focus":true,
            "surfaces":{"popup":"popup"},
            "props":{"items":["One","Two","Three"],"behave_close":"single_click"}
        }},
        "layers":[
            {"id":"base","root":{"ref":"choice"}},
            {"id":"popup","root":false,"surface_order":surface_order}
        ]
    }))
    .unwrap()
}

#[test]
fn final_layer_visibility_is_runtime_gate_and_schema_expression() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"schema_gate":false},"runtime":{"layers":{"overlay":{"visible":true}}}},
        "nodes":{"base":{"type":"rFill"},"overlay":{"type":"rFill"}},
        "layers":[
            {"id":"base","root":"base"},
            {"id":"overlay","root":"overlay","visible":"$/data/schema_gate"}
        ]
    }))
    .unwrap();
    assert!(runtime.layers.get("overlay").unwrap().runtime_visible);
    assert!(!runtime.layers.get("overlay").unwrap().visible);
    runtime.execute_action(&json!({"action":"layer.hide","layer":"overlay"}));
    runtime.state.set("$/data/schema_gate", json!(true));
    runtime.sync_layer_visibility();
    let layer = runtime.layers.get("overlay").unwrap();
    assert!(!layer.runtime_visible);
    assert!(layer.schema_visible);
    assert!(
        !layer.visible,
        "schema true must not override runtime hide gate"
    );
}

#[test]
fn literal_layer_visibility_survives_synchronization_and_runtime_show() {
    let mut runtime = RuntimeCore::new(json!({
        "nodes":{"base":{"type":"rFill"},"overlay":{"type":"rFill"}},
        "layers":[{"id":"base"},{"id":"overlay","visible":false}]
    }))
    .unwrap();
    assert!(runtime.layers.is_visible("base"));
    assert!(!runtime.layers.is_visible("overlay"));
    for _ in 0..2 {
        render(&mut runtime, 40, 10);
        runtime.execute_action(&json!({"action":"layer.show","layer":"overlay"}));
        runtime.sync_layer_visibility();
        assert!(!runtime.layers.is_visible("overlay"));
        assert!(!runtime.layers.get("overlay").unwrap().schema_visible);
    }
}

#[test]
fn rootless_layers_default_to_activation_and_rooted_to_occurrence() {
    let layers = LayerStack::from_schema(&json!({"layers":[
        {"id":"rooted","root":"node"},
        {"id":"rootless","root":false}
    ]}));
    assert_eq!(
        layers.get("rooted").unwrap().surface_order,
        SurfaceOrder::Occurrence
    );
    assert_eq!(
        layers.get("rootless").unwrap().surface_order,
        SurfaceOrder::Activation
    );
}

#[test]
fn choice_and_combobox_expose_registered_popup_surfaces() {
    let registry = SchemaElementRegistry::core();
    for ty in ["rwChoice", "rwCombobox"] {
        let registration = registry.resolve(ty).unwrap();
        assert!(registration.capabilities().stateful);
        assert!(registration.capabilities().surfaces);
        assert!(registration.surfaces_ref().contains_key("popup"));
    }
}

#[test]
fn choice_main_and_popup_share_one_native_state_identity() {
    let mut runtime = choice_runtime("activation");
    render(&mut runtime, 40, 10);
    assert_eq!(runtime.native_states.len(), 1);
    let state = runtime
        .native_states
        .get_mut::<rat_widget_choice::RatWidgetChoiceState>("choice")
        .unwrap();
    state.set_popup_active(true);
    let schema = runtime.resolved_schema().unwrap();
    let surfaces = runtime.active_surfaces(&schema).unwrap();
    assert_eq!(surfaces.len(), 1);
    assert_eq!(surfaces[0].source.as_str(), "choice");
    assert_eq!(surfaces[0].name, "popup");
    assert!(
        runtime
            .native_states
            .get::<rat_widget_choice::RatWidgetChoiceState>("choice")
            .unwrap()
            .is_popup_active()
    );
}

#[test]
fn activation_order_tracks_inactive_to_active_transitions() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"a":0,"b":0}},
        "nodes":{
            "a":{"type":"rwChoice","surfaces":{"popup":"popup"},"props":{"items":["A","B"]}},
            "b":{"type":"rwChoice","surfaces":{"popup":"popup"},"props":{"items":["A","B"]}},
            "root":{"type":"rLayout","children":[{"ref":"a"},{"ref":"b"}]}
        },
        "layers":[{"id":"base","root":"root"},{"id":"popup","root":false,"surface_order":"activation"}]
    })).unwrap();
    render(&mut runtime, 50, 10);
    runtime
        .native_states
        .get_mut::<rat_widget_choice::RatWidgetChoiceState>("a")
        .unwrap()
        .set_popup_active(true);
    let schema = runtime.resolved_schema().unwrap();
    let first = runtime.active_surfaces(&schema).unwrap();
    assert_eq!(
        first.iter().map(|s| s.source.as_str()).collect::<Vec<_>>(),
        vec!["a"]
    );
    runtime
        .native_states
        .get_mut::<rat_widget_choice::RatWidgetChoiceState>("b")
        .unwrap()
        .set_popup_active(true);
    let second = runtime.active_surfaces(&schema).unwrap();
    assert_eq!(
        second.iter().map(|s| s.source.as_str()).collect::<Vec<_>>(),
        vec!["a", "b"]
    );
    assert!(second[0].activation_order < second[1].activation_order);
}

#[test]
fn invisible_destination_layer_hides_surface_without_closing_native_popup() {
    let mut runtime = choice_runtime("activation");
    render(&mut runtime, 40, 10);
    runtime
        .native_states
        .get_mut::<rat_widget_choice::RatWidgetChoiceState>("choice")
        .unwrap()
        .set_popup_active(true);
    runtime.execute_action(&json!({"action":"layer.hide","layer":"popup"}));
    assert!(!runtime.layers.is_visible("popup"));
    assert!(
        runtime
            .native_states
            .get::<rat_widget_choice::RatWidgetChoiceState>("choice")
            .unwrap()
            .is_popup_active()
    );
    let schema = runtime.resolved_schema().unwrap();
    let active = runtime.active_surfaces(&schema).unwrap();
    assert_eq!(
        active.len(),
        1,
        "surface remains natively active while destination is hidden"
    );
}

#[test]
fn explicit_auto_and_manual_surface_placement_is_rejected() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"choice":0}},
        "nodes":{"choice":{
            "type":"rwChoice","surfaces":{"popup":"popup"},"props":{"items":["A","B"]}
        }},
        "layers":[
            {"id":"base","root":"choice"},
            {"id":"popup","root":{"type":"yOverlay","children":[{"surface":"choice.popup"}]}}
        ]
    }))
    .unwrap();
    render(&mut runtime, 40, 10);
    runtime
        .native_states
        .get_mut::<rat_widget_choice::RatWidgetChoiceState>("choice")
        .unwrap()
        .set_popup_active(true);
    let schema = runtime.resolved_schema().unwrap();
    let err = runtime.active_surfaces(&schema).unwrap_err().to_string();
    assert!(err.contains("both automatic routing and manual"));
}

#[test]
fn upstream_popup_gets_raw_event_before_ordinary_ui_and_can_close_without_clickthrough() {
    use ratatui::crossterm::event::{Event, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    let mut runtime = choice_runtime("activation");
    render(&mut runtime, 40, 10);
    runtime
        .native_states
        .get_mut::<rat_widget_choice::RatWidgetChoiceState>("choice")
        .unwrap()
        .set_popup_active(true);
    render(&mut runtime, 40, 10);
    let before = runtime.state.get("$/data/choice").cloned();
    RuntimeWidgetAdapter::handle_crossterm_event(
        &mut runtime,
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 39,
            row: 9,
            modifiers: KeyModifiers::NONE,
        }),
    );
    assert!(
        !runtime
            .native_states
            .get::<rat_widget_choice::RatWidgetChoiceState>("choice")
            .unwrap()
            .is_popup_active()
    );
    assert_eq!(
        runtime.state.get("$/data/choice").cloned(),
        before,
        "outside close must not click through"
    );
}

#[test]
fn combobox_popup_keeps_single_combobox_state() {
    let mut runtime = RuntimeCore::new(json!({
        "state":{"data":{"combo":"a"}},
        "nodes":{"combo":{"type":"rwCombobox","surfaces":{"popup":"popup"},"props":{"items":["a","b"]}}},
        "layers":[{"id":"base","root":"combo"},{"id":"popup","root":false}]
    })).unwrap();
    render(&mut runtime, 40, 10);
    runtime
        .native_states
        .get_mut::<rat_widget_combobox::RatWidgetComboboxState>("combo")
        .unwrap()
        .set_popup_active(true);
    let schema = runtime.resolved_schema().unwrap();
    assert_eq!(runtime.active_surfaces(&schema).unwrap().len(), 1);
    assert_eq!(runtime.native_states.len(), 1);
}

#[test]
fn choice_preserves_string_and_numeric_values_through_native_binding() {
    for (initial, next) in [(json!("admin"), json!("editor")), (json!(1), json!(2))] {
        let mut runtime = RuntimeCore::new(json!({
            "state":{"data":{"choice":initial.clone()}},
            "nodes":{"choice":{
                "type":"rwChoice",
                "bind":"$/data/choice",
                "focus":true,
                "surfaces":{"popup":"popup"},
                "props":{"items":[
                    {"value":initial.clone(),"label":"First"},
                    {"value":next.clone(),"label":"Second"}
                ],"default_value":initial.clone()}
            }},
            "layers":[
                {"id":"base","root":"choice"},
                {"id":"popup","root":false}
            ]
        }))
        .unwrap();

        render(&mut runtime, 30, 8);
        assert_eq!(
            runtime.registered_value("choice").unwrap(),
            Some(initial.clone())
        );

        // State -> registered native Choice value.
        runtime.state.set("$/data/choice", next.clone());
        render(&mut runtime, 30, 8);
        assert_eq!(
            runtime.registered_value("choice").unwrap(),
            Some(next.clone())
        );

        // Registered native Choice -> bound state (as with upstream selection).
        runtime
            .native_states
            .get_mut::<rat_widget_choice::RatWidgetChoiceState>("choice")
            .unwrap()
            .set_value(initial.clone());
        runtime.sync_registered_projection("choice").unwrap();
        assert_eq!(runtime.state.get("$/data/choice"), Some(&initial));
    }
}

#[test]
fn choice_string_values_support_popup_selection_and_default() {
    use ratatui::{buffer::Buffer, layout::Rect};
    let schema = json!({
        "id":"role",
        "state":{"value":"admin"},
        "props":{
            "items":[
                {"value":"admin","label":"Admin"},
                {"value":"editor","label":"Editor"}
            ],
            "default_value":"editor"
        }
    });
    let mut state = rat_widget_choice::rat_widget_choice_state_from_value(&schema).unwrap();
    let area = Rect::new(0, 0, 30, 5);
    let mut buf = Buffer::empty(area);
    rat_widget_choice::render_schema_rat_widget_choice_main_to_buffer(
        area, &mut buf, &schema, &mut state,
    )
    .unwrap();
    assert_eq!(
        rat_widget_choice::choice_value_to_json(&state),
        json!("admin")
    );
    state.select(1);
    assert_eq!(
        rat_widget_choice::choice_value_to_json(&state),
        json!("editor")
    );
    state.clear();
    assert_eq!(
        rat_widget_choice::choice_value_to_json(&state),
        json!("editor")
    );
}

#[test]
fn choice_auto_items_keep_numeric_values_with_generic_json_choice() {
    use ratatui::{buffer::Buffer, layout::Rect};

    let schema = json!({"props":{"auto_items":["First", "Second", "Third"]}});
    let area = Rect::new(0, 0, 32, 6);
    let mut state = rat_widget_choice::rat_widget_choice_state_from_value(&schema).unwrap();
    let mut buf = Buffer::empty(area);
    rat_widget_choice::render_schema_rat_widget_choice_main_to_buffer(
        area, &mut buf, &schema, &mut state,
    )
    .unwrap();
    assert!(state.select(2));
    assert_eq!(rat_widget_choice::choice_value_to_json(&state), json!(2));
}

#[test]
fn choice_auto_item_after_explicit_json_item_uses_current_length() {
    use ratatui::{buffer::Buffer, layout::Rect};

    let schema = json!({"props":{
        "items":[{"value":"admin", "label":"Admin"}],
        "calls":[
            {"method":"auto_item", "item":"Guest"},
            {"method":"item", "value":"editor", "item":"Editor"},
            {"method":"auto_item", "item":"Viewer"}
        ]
    }});
    let area = Rect::new(0, 0, 32, 6);
    let mut state = rat_widget_choice::rat_widget_choice_state_from_value(&schema).unwrap();
    let mut buf = Buffer::empty(area);
    rat_widget_choice::render_schema_rat_widget_choice_main_to_buffer(
        area, &mut buf, &schema, &mut state,
    )
    .unwrap();
    assert!(state.select(0));
    assert_eq!(
        rat_widget_choice::choice_value_to_json(&state),
        json!("admin")
    );
    assert!(state.select(1));
    assert_eq!(rat_widget_choice::choice_value_to_json(&state), json!(1));
    assert!(state.select(2));
    assert_eq!(
        rat_widget_choice::choice_value_to_json(&state),
        json!("editor")
    );
    assert!(state.select(3));
    assert_eq!(rat_widget_choice::choice_value_to_json(&state), json!(3));
}

#[test]
fn choice_auto_items_call_resets_numeric_indices_before_auto_item() {
    use ratatui::{buffer::Buffer, layout::Rect};

    let schema = json!({"props":{
        "items":[{"value":"old", "label":"Old"}],
        "calls":[
            {"method":"auto_items", "auto_items":["A", "B"]},
            {"method":"auto_item", "item":"C"}
        ]
    }});
    let area = Rect::new(0, 0, 32, 6);
    let mut state = rat_widget_choice::rat_widget_choice_state_from_value(&schema).unwrap();
    let mut buf = Buffer::empty(area);
    rat_widget_choice::render_schema_rat_widget_choice_main_to_buffer(
        area, &mut buf, &schema, &mut state,
    )
    .unwrap();
    assert!(state.select(0));
    assert_eq!(rat_widget_choice::choice_value_to_json(&state), json!(0));
    assert!(state.select(2));
    assert_eq!(rat_widget_choice::choice_value_to_json(&state), json!(2));
}

#[test]
fn choice_builder_accepts_direct_props_and_typed_or_untyped_schema() {
    use ratatui::{buffer::Buffer, layout::Rect};

    let props = json!({"items": [
        {"value": "admin", "label": "Admin"},
        {"value": "editor", "label": "Editor"}
    ]});
    for schema in [
        props.clone(),
        json!({"props": props.clone()}),
        json!({"type": "RatWidgetChoice", "props": props.clone()}),
        json!({"type": "rwChoice", "props": props}),
    ] {
        let mut state = rat_widget_choice::rat_widget_choice_state_from_value(&schema).unwrap();
        let area = Rect::new(0, 0, 30, 5);
        let mut buffer = Buffer::empty(area);
        rat_widget_choice::render_schema_rat_widget_choice_main_to_buffer(
            area,
            &mut buffer,
            &schema,
            &mut state,
        )
        .unwrap();
        assert_eq!(state.len(), 2);
        assert!(state.select(1));
        assert_eq!(
            rat_widget_choice::choice_value_to_json(&state),
            json!("editor")
        );
    }
}

#[test]
fn choice_popup_closes_after_accepted_focus_transition() {
    let mut runtime = RuntimeCore::new(json!({
        "focus": {"initial": "choice"},
        "nodes": {
            "choice": {
                "type": "rwChoice", "focus": "main:10",
                "surfaces": {"popup": "popup"},
                "props": {"items": ["One", "Two"]}
            },
            "other": {"type": "rwTextInput", "focus": "main:20"}
        },
        "layers": [
            {"id": "base", "root": {
                "type": "yOverlay", "children": [{"ref": "choice"}, {"ref": "other"}]
            }},
            {"id": "popup", "root": false}
        ]
    }))
    .unwrap();
    render(&mut runtime, 40, 10);
    runtime
        .native_states
        .get_mut::<rat_widget_choice::RatWidgetChoiceState>("choice")
        .unwrap()
        .set_popup_active(true);
    assert!(
        runtime
            .native_states
            .get::<rat_widget_choice::RatWidgetChoiceState>("choice")
            .unwrap()
            .is_popup_active()
    );

    let change = runtime.request_focus(FocusRequest::Direct("other".into()), "tab");
    assert!(change.changed);
    assert_eq!(runtime.focus.current().unwrap().as_str(), "other");
    assert!(
        !runtime
            .native_states
            .get::<rat_widget_choice::RatWidgetChoiceState>("choice")
            .unwrap()
            .is_popup_active()
    );
    let schema = runtime.resolved_schema().unwrap();
    assert!(runtime.active_surfaces(&schema).unwrap().is_empty());
}

#[test]
fn choice_popup_stays_open_if_focus_does_not_leave() {
    let mut runtime = RuntimeCore::new(json!({
        "focus": {"initial": "choice"},
        "nodes": {
            "choice": {
                "type": "rwChoice", "focus": "main:10",
                "surfaces": {"popup": "popup"},
                "props": {"items": ["One", "Two"]}
            },
            "blocked": {
                "type": "rwTextInput", "focus": "main:20",
                "on": {"focus": {"action": "event.prevent_default"}}
            }
        },
        "layers": [
            {"id": "base", "root": {
                "type": "yOverlay", "children": [{"ref": "choice"}, {"ref": "blocked"}]
            }},
            {"id": "popup", "root": false}
        ]
    }))
    .unwrap();
    render(&mut runtime, 40, 10);
    runtime
        .native_states
        .get_mut::<rat_widget_choice::RatWidgetChoiceState>("choice")
        .unwrap()
        .set_popup_active(true);

    let same = runtime.request_focus(FocusRequest::Direct("choice".into()), "same");
    assert!(!same.changed);
    let vetoed = runtime.request_focus(FocusRequest::Direct("blocked".into()), "test");
    assert!(!vetoed.changed);
    assert!(vetoed.vetoed);
    assert!(
        runtime
            .native_states
            .get::<rat_widget_choice::RatWidgetChoiceState>("choice")
            .unwrap()
            .is_popup_active()
    );
}

#[test]
fn choice_popup_closes_on_explicit_blur() {
    let mut runtime = choice_runtime("activation");
    render(&mut runtime, 40, 10);
    runtime
        .native_states
        .get_mut::<rat_widget_choice::RatWidgetChoiceState>("choice")
        .unwrap()
        .set_popup_active(true);

    let change = runtime.request_focus(FocusRequest::Blur, "blur");
    assert!(change.changed);
    assert!(runtime.focus.current().is_none());
    assert!(
        !runtime
            .native_states
            .get::<rat_widget_choice::RatWidgetChoiceState>("choice")
            .unwrap()
            .is_popup_active()
    );
}
