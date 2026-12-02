use ratatui::{buffer::Buffer, layout::Rect};
use serde_json::json;
use tetelestui::{
    builders::{block, structural},
    registry::SchemaElementRegistry,
    runtime::{RuntimeCore, render_runtime_to_buffer},
};

#[test]
fn phase5_structural_types_are_dynamic_registry_authority() {
    let registry = SchemaElementRegistry::core();
    for (alias, canonical) in [
        ("rLayout", "RatatuiLayout"),
        ("rBlock", "RatatuiBlock"),
        ("yOverlay", "TetelestuiOverlay"),
        ("yMargin", "TetelestuiMargin"),
        ("yAbsolute", "TetelestuiAbsolute"),
        ("yRef", "TetelestuiRef"),
        ("ySurfaceRef", "TetelestuiSurfaceRef"),
    ] {
        assert_eq!(registry.canonical_name(alias), Some(canonical));
    }
    for container in ["rLayout", "rBlock", "yOverlay", "yMargin", "yAbsolute"] {
        assert!(registry.has_children_layout(container), "{container}");
    }
}

#[test]
fn phase5_r_layout_accepts_direction_constraints_flex_spacing_and_margins() {
    let area = Rect::new(0, 0, 80, 20);
    let mut buffer = Buffer::empty(area);
    let node = json!({
        "type": "rLayout",
        "props": {
            "direction": "horizontal",
            "constraints": [
                {"length": 4},
                {"percentage": 10},
                {"ratio": [1, 4]},
                {"min": 2},
                {"max": 8},
                {"fill": 2}
            ],
            "flex": "space_between",
            "spacing": 1,
            "margin": 1,
            "horizontal_margin": 2,
            "vertical_margin": 1
        }
    });
    let children = (0..6).map(|_| json!({"type":"rFill"})).collect::<Vec<_>>();
    let areas =
        structural::ratatui_layout_child_areas(area, &mut buffer, &node, &children).unwrap();
    assert_eq!(areas.len(), children.len());
    assert!(
        areas
            .iter()
            .all(|child| area.intersects(*child) || child.is_empty())
    );
}

#[test]
fn phase5_hidden_child_filters_its_positional_constraint() {
    let runtime = RuntimeCore::new(json!({
        "type": "rLayout",
        "id": "root",
        "props": {
            "direction": "horizontal",
            "constraints": ["len:2", "len:7"]
        },
        "children": [
            {"type":"rFill", "id":"hidden", "visible":false},
            {"type":"rFill", "id":"shown"}
        ]
    }))
    .unwrap();

    let root = runtime.resolved.roots()[0].occurrence.unwrap();
    let materialized = runtime
        .resolved
        .materialize_visible_subtree(&runtime.schema, root)
        .unwrap()
        .unwrap();
    assert_eq!(materialized["children"].as_array().unwrap().len(), 1);
    assert_eq!(materialized["children"][0]["id"], "shown");
    assert_eq!(materialized["props"]["constraints"], json!(["len:7"]));
}

#[test]
fn phase5_disabled_child_keeps_layout_slot_and_constraint() {
    let runtime = RuntimeCore::new(json!({
        "type": "rLayout",
        "id": "root",
        "props": {
            "direction": "horizontal",
            "constraints": ["len:2", "len:7"]
        },
        "children": [
            {"type":"rFill", "id":"disabled", "enabled":false},
            {"type":"rFill", "id":"shown"}
        ]
    }))
    .unwrap();

    let root = runtime.resolved.roots()[0].occurrence.unwrap();
    let materialized = runtime
        .resolved
        .materialize_visible_subtree(&runtime.schema, root)
        .unwrap()
        .unwrap();
    assert_eq!(materialized["children"].as_array().unwrap().len(), 2);
    assert_eq!(
        materialized["props"]["constraints"],
        json!(["len:2", "len:7"])
    );
}

#[test]
fn phase5_named_layout_instance_merges_and_overrides_props() {
    let runtime = RuntimeCore::new(json!({
        "layouts": {
            "row": {
                "type":"rLayout",
                "props": {
                    "direction":"horizontal",
                    "spacing":3,
                    "flex":"center"
                }
            }
        },
        "children": [{
            "layout":"row",
            "props":{"spacing":1},
            "children":[{"type":"rFill"}]
        }]
    }))
    .unwrap();

    let instance = &runtime.schema["children"][0];
    assert_eq!(instance["type"], "rLayout");
    assert_eq!(instance["props"]["direction"], "horizontal");
    assert_eq!(instance["props"]["flex"], "center");
    assert_eq!(instance["props"]["spacing"], 1);
}

#[test]
fn phase5_block_child_area_is_exact_upstream_block_inner() {
    let area = Rect::new(2, 3, 30, 10);
    let node = json!({
        "type":"rBlock",
        "props":{"constructor":"bordered", "title":" test "}
    });
    let expected = block::schema_block_inner(&node, area).unwrap();
    let mut buffer = Buffer::empty(Rect::new(0, 0, 40, 20));
    let children = vec![json!({"type":"rFill"})];
    let areas = structural::block_child_areas(area, &mut buffer, &node, &children).unwrap();
    assert_eq!(areas, vec![expected]);
}

#[test]
fn phase5_absolute_is_parent_relative_and_intersection_clipped() {
    let parent = Rect::new(10, 5, 10, 5);
    let mut buffer = Buffer::empty(Rect::new(0, 0, 30, 20));
    let children = vec![json!({
        "type":"rFill",
        "placement":{"x":8,"y":3,"width":10,"height":10}
    })];
    let areas =
        structural::absolute_child_areas(parent, &mut buffer, &json!({}), &children).unwrap();
    assert_eq!(areas, vec![Rect::new(18, 8, 2, 2)]);
}

#[test]
fn phase5_overlay_and_margin_are_registry_driven() {
    let registry = SchemaElementRegistry::core();
    let area = Rect::new(4, 3, 20, 10);
    let mut buffer = Buffer::empty(Rect::new(0, 0, 40, 20));
    let children = vec![json!({"type":"rFill"}), json!({"type":"rFill"})];

    let overlay = registry
        .layout_children(
            "yOverlay",
            area,
            &mut buffer,
            &json!({"type":"yOverlay"}),
            &children,
        )
        .unwrap()
        .unwrap();
    assert_eq!(overlay, vec![area, area]);

    let margin = registry
        .layout_children(
            "yMargin",
            area,
            &mut buffer,
            &json!({"type":"yMargin","props":{"horizontal":2,"vertical":1}}),
            &children,
        )
        .unwrap()
        .unwrap();
    assert_eq!(margin, vec![Rect::new(6, 4, 16, 8); 2]);
}

#[test]
fn phase5_main_playground_exercises_registered_structural_core_at_all_breakpoints() {
    let mut runtime = RuntimeCore::from_json_str(include_str!(
        "../examples/app/interactive_adapters_breakpoints.json"
    ))
    .unwrap();

    let action_buttons = &runtime.schema["nodes"]["action_buttons"];
    assert_eq!(action_buttons["type"], "rLayout");
    assert_eq!(action_buttons["props"]["direction"], "horizontal");
    assert_eq!(action_buttons["props"]["spacing"], 1);
    assert_eq!(action_buttons["props"]["flex"], "legacy");

    for (width, breakpoint) in [(60, "small"), (100, "medium"), (160, "large")] {
        let area = Rect::new(0, 0, width, 40);
        let mut buffer = Buffer::empty(area);
        render_runtime_to_buffer(area, &mut buffer, &mut runtime).unwrap();
        assert_eq!(runtime.resolved.active_breakpoint(), Some(breakpoint));
    }
}

#[test]
fn phase5_r_layout_accepts_prefixed_percentage_constraints() {
    let area = Rect::new(0, 0, 100, 12);
    let mut buffer = Buffer::empty(area);
    let children = vec![json!({"type":"rFill"}), json!({"type":"rFill"})];
    for constraints in [
        json!(["percentage:45", "percentage:55"]),
        json!(["percent:45", "percent:55"]),
        json!(["45%", "55%"]),
    ] {
        let node = json!({
            "type":"rLayout",
            "props": {
                "direction":"horizontal",
                "constraints":constraints,
            }
        });
        let areas = structural::ratatui_layout_child_areas(area, &mut buffer, &node, &children)
            .expect("percentage-form constraints should parse");
        assert_eq!(areas.len(), 2);
        assert_eq!(areas[0].width, 45);
        assert_eq!(areas[1].width, 55);
    }
}
