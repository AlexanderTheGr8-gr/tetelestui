use ratatui::{
    buffer::Buffer,
    crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers},
    layout::Rect,
};
use serde_json::{Value, json};
use tetelestui::runtime::{NodeId, RuntimeCore, RuntimeEvent, render_runtime_to_buffer};

#[test]
fn phase3_nodes_key_implies_logical_id_through_runtime_pipeline() {
    let runtime = RuntimeCore::new(json!({
        "layers": [{ "id": "body", "root": "root" }],
        "nodes": {
            "root": { "type": "rFill", "props": { "symbol": "." } }
        }
    }))
    .unwrap();

    assert_eq!(runtime.schema["nodes"]["root"]["id"], "root");
    assert!(runtime.identity.contains_id("root"));
    assert!(runtime.resolved.contains_id("root"));
}

#[test]
fn phase3_anonymous_named_layout_instance_survives_full_preparation_pipeline() {
    let runtime = RuntimeCore::new(json!({
        "layouts": {
            "column": {
                "type": "rLayout",
                "props": { "direction": "vertical", "spacing": 1 }
            }
        },
        "children": [{
            "layout": "column",
            "props": { "spacing": 2 },
            "children": [{ "type": "rFill", "props": { "symbol": "." } }]
        }]
    }))
    .unwrap();

    let root = runtime.resolved.roots()[0].occurrence.unwrap();
    let node = runtime.resolved.node(root).unwrap();

    assert!(node.id.is_none());
    assert_eq!(node.type_name.as_deref(), Some("rLayout"));
    assert_eq!(
        runtime.schema["children"][0]["props"]["direction"],
        "vertical"
    );
    assert_eq!(runtime.schema["children"][0]["props"]["spacing"], 2);
}

#[test]
fn phase3_surface_shorthand_is_canonicalized_before_resolution() {
    let runtime = RuntimeCore::new(json!({
        "nodes": {
            "owner": { "type": "rFill" }
        },
        "children": [{ "surface": "owner.popup" }]
    }))
    .unwrap();

    let surface = &runtime.schema["children"][0];
    assert_eq!(surface["type"], "TetelestuiSurfaceRef");
    assert_eq!(surface["source"], "owner");
    assert_eq!(surface["name"], "popup");
    assert!(surface.get("surface").is_none());
}

#[test]
fn phase3_ref_relocation_keeps_occurrence_and_switches_runtime_consumers() {
    let mut runtime = RuntimeCore::new(json!({
        "breakpoints": {
            "compact": { "width": { "max": 79 } },
            "wide": { "width": { "min": 80 } }
        },
        "layers": [{
            "id": "body",
            "root": {
                "compact": "compact_root",
                "wide": "wide_root",
                "default": "compact_root"
            }
        }],
        "nodes": {
            "shared": {
                "type": "rFill",
                "focus": true,
                "bind": "$/data/shared",
                "props": { "symbol": "." }
            },
            "compact_root": {
                "type": "yOverlay",
                "on": {
                    "ping": {
                        "action": "set",
                        "path": "$/data/bubbled_from",
                        "value": "compact"
                    }
                },
                "children": [{ "ref": "shared" }]
            },
            "wide_root": {
                "type": "yOverlay",
                "on": {
                    "ping": {
                        "action": "set",
                        "path": "$/data/bubbled_from",
                        "value": "wide"
                    }
                },
                "children": [{ "ref": "shared" }]
            }
        }
    }))
    .unwrap();

    let occurrence = runtime.resolved.occurrence_for_id("shared").unwrap();
    assert_eq!(
        runtime
            .resolved
            .parent_of_id("shared")
            .and_then(|node| node.id.as_ref())
            .map(NodeId::as_str),
        Some("compact_root")
    );
    assert_eq!(runtime.focus.current().map(NodeId::as_str), Some("shared"));
    assert!(runtime.bindings.binding_for("shared").is_some());

    runtime.dispatch_event(RuntimeEvent::named(
        "ping",
        Some(NodeId::from("shared")),
        Value::Null,
    ));
    assert_eq!(
        runtime.state.get("$/data/bubbled_from"),
        Some(&json!("compact"))
    );

    runtime.set_viewport_size(120, 30).unwrap();

    assert_eq!(runtime.resolved.active_breakpoint(), Some("wide"));
    assert_eq!(
        runtime.resolved.occurrence_for_id("shared"),
        Some(occurrence)
    );
    assert_eq!(
        runtime
            .resolved
            .parent_of_id("shared")
            .and_then(|node| node.id.as_ref())
            .map(NodeId::as_str),
        Some("wide_root")
    );
    assert_eq!(runtime.focus.current().map(NodeId::as_str), Some("shared"));
    assert!(runtime.bindings.binding_for("shared").is_some());

    runtime.dispatch_event(RuntimeEvent::named(
        "ping",
        Some(NodeId::from("shared")),
        Value::Null,
    ));
    assert_eq!(
        runtime.state.get("$/data/bubbled_from"),
        Some(&json!("wide"))
    );
}

#[test]
fn phase3_same_ref_twice_in_one_active_tree_is_a_hard_error() {
    let error = RuntimeCore::new(json!({
        "layers": [{ "id": "body", "root": "root" }],
        "nodes": {
            "shared": { "type": "rFill" },
            "root": {
                "type": "yOverlay",
                "children": [
                    { "ref": "shared" },
                    { "ref": "shared" }
                ]
            }
        }
    }))
    .unwrap_err();

    assert!(error.to_string().contains("materialized more than once"));
    assert!(error.to_string().contains("shared"));
}

#[test]
fn phase3_failed_breakpoint_transition_is_transactional() {
    let mut runtime = RuntimeCore::new(json!({
        "breakpoints": { "wide": { "width": { "min": 80 } } },
        "layers": [{
            "id": "body",
            "root": { "wide": "bad_root", "default": "safe_root" }
        }],
        "nodes": {
            "shared": { "type": "rFill" },
            "safe_root": {
                "type": "yOverlay",
                "children": [{ "ref": "shared" }]
            },
            "bad_root": {
                "type": "yOverlay",
                "children": [
                    { "ref": "shared" },
                    { "ref": "shared" }
                ]
            }
        }
    }))
    .unwrap();

    runtime.set_viewport_size(60, 30).unwrap();
    assert_eq!(runtime.breakpoints.active(), None);
    assert!(runtime.resolved.contains_id("safe_root"));
    assert!(!runtime.resolved.contains_id("bad_root"));
    assert_eq!(runtime.state.get("$/runtime/area/width"), Some(&json!(60)));

    let error = runtime.set_viewport_size(120, 30).unwrap_err();
    assert!(error.to_string().contains("materialized more than once"));

    assert_eq!(runtime.breakpoints.active(), None);
    assert_eq!(runtime.breakpoints.width(), 60);
    assert_eq!(runtime.breakpoints.height(), 30);
    assert!(runtime.resolved.contains_id("safe_root"));
    assert!(!runtime.resolved.contains_id("bad_root"));
    assert_eq!(runtime.state.get("$/runtime/area/width"), Some(&json!(60)));
}

#[test]
fn phase3_native_state_survives_ref_relocation_across_breakpoints() {
    let mut runtime = RuntimeCore::new(json!({
        "breakpoints": {
            "compact": { "width": { "max": 79 } },
            "wide": { "width": { "min": 80 } }
        },
        "layers": [{
            "id": "body",
            "root": {
                "compact": "compact_root",
                "wide": "wide_root",
                "default": "compact_root"
            }
        }],
        "nodes": {
            "shared_input": {
                "type": "rwTextInput",
                "focus": true,
                "props": {}
            },
            "compact_root": {
                "type": "yOverlay",
                "children": [{ "ref": "shared_input" }]
            },
            "wide_root": {
                "type": "yOverlay",
                "children": [{ "ref": "shared_input" }]
            }
        }
    }))
    .unwrap();

    let compact_area = Rect::new(0, 0, 60, 6);
    let mut compact_buffer = Buffer::empty(compact_area);
    render_runtime_to_buffer(compact_area, &mut compact_buffer, &mut runtime).unwrap();

    let outcome = runtime
        .handle_registered_event(
            "shared_input",
            true,
            &Event::Key(KeyEvent::new(KeyCode::Char('A'), KeyModifiers::NONE)),
        )
        .unwrap()
        .unwrap();
    assert!(outcome.consumed());
    assert_eq!(
        runtime.registered_value("shared_input").unwrap(),
        Some(json!("A"))
    );

    let occurrence = runtime.resolved.occurrence_for_id("shared_input").unwrap();
    let wide_area = Rect::new(0, 0, 120, 6);
    let mut wide_buffer = Buffer::empty(wide_area);
    render_runtime_to_buffer(wide_area, &mut wide_buffer, &mut runtime).unwrap();

    assert_eq!(runtime.resolved.active_breakpoint(), Some("wide"));
    assert_eq!(
        runtime.resolved.occurrence_for_id("shared_input"),
        Some(occurrence)
    );
    assert_eq!(
        runtime.registered_value("shared_input").unwrap(),
        Some(json!("A"))
    );
}

#[test]
fn phase3_main_playground_smoke_renders_all_breakpoint_roots() {
    let mut runtime = RuntimeCore::from_json_str(include_str!(
        "../examples/app/interactive_adapters_breakpoints.json"
    ))
    .unwrap();

    for (width, active, expected_root, absent_roots) in [
        (
            60,
            "small",
            "main_panel_small",
            ["main_panel", "main_panel_large"],
        ),
        (
            100,
            "medium",
            "main_panel",
            ["main_panel_small", "main_panel_large"],
        ),
        (
            160,
            "large",
            "main_panel_large",
            ["main_panel_small", "main_panel"],
        ),
    ] {
        let area = Rect::new(0, 0, width, 40);
        let mut buffer = Buffer::empty(area);
        render_runtime_to_buffer(area, &mut buffer, &mut runtime).unwrap();

        assert_eq!(runtime.resolved.active_breakpoint(), Some(active));
        assert!(runtime.resolved.contains_id(expected_root));
        for absent in absent_roots {
            assert!(!runtime.resolved.contains_id(absent));
        }
        assert!(!runtime.mouse.hits.is_empty());
    }
}
