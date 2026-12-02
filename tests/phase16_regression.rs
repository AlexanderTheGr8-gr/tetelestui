use ratatui::{buffer::Buffer, layout::Rect};
use serde_json::json;
use tetelestui::{
    builders::rat_widget_table::RatWidgetTableState,
    registry::SchemaElementRegistry,
    runtime::{RuntimeCore, render_runtime_to_buffer},
};

fn render(runtime: &mut RuntimeCore) {
    let area = Rect::new(0, 0, 40, 8);
    let mut buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buffer, runtime).unwrap();
}

#[test]
fn runtime_adapter_has_no_widget_kind_classifier() {
    let adapter = include_str!("../src/runtime/widget_adapter.rs");
    assert!(!adapter.contains("WidgetKind"));
    assert!(!adapter.contains("handle_choice("));
    assert!(!adapter.contains("handle_combobox("));
    assert!(adapter.contains(".capabilities()"));
    assert!(adapter.contains(".event_handler"));
    assert!(adapter.contains("raw.target = Some(target)"));
}

#[test]
fn mouse_routing_uses_registry_not_legacy_type_name_truth_tables() {
    let mouse = include_str!("../src/runtime/mouse.rs");
    for stale in [
        "\"vertical\" | \"vbox\"",
        "\"horizontal\" | \"hbox\"",
        "\"margin\" | \"pad\" | \"padding\"",
        "\"block\" =>",
        "\"root\" | \"fragment\" | \"stack\" | \"overlay\"",
        "node_ref",
        "noderef",
    ] {
        assert!(
            !mouse.contains(stale),
            "mouse routing still contains legacy type-name authority: {stale}"
        );
    }
    assert!(mouse.contains("canonical_name(ty) == Some(\"TetelestuiRef\")"));
    assert!(mouse.contains("registration.capabilities()"));
}

#[test]
fn universal_renderer_uses_registry_introspection_directly() {
    let universal = include_str!("../src/builders/universal.rs");
    assert!(universal.contains(".resolve(ty)"));
    assert!(universal.contains("registration.capabilities().special_children_render"));
    assert!(universal.contains("registration.capabilities().children_layout"));
    assert!(!universal.contains("fn is_registered_leaf_type"));
    assert!(!universal.contains("fn render_registered_leaf"));
    assert!(!universal.contains("LegacyWidgetRegistry"));
}

#[test]
fn legacy_registry_is_not_a_name_truth_table_anymore() {
    let legacy = include_str!("../src/registry_legacy.rs");
    let registry = include_str!("../src/registry.rs");
    assert!(!legacy.contains("fn is_known_type"));
    assert!(!legacy.contains("builder_name_for_value"));
    assert!(!registry.contains("pub fn builder_name("));
    assert!(!registry.contains("pub fn has_type("));
}

#[test]
fn helper_pseudo_elements_are_not_public_builders() {
    let builders = include_str!("../src/builders/mod.rs");
    for removed in [
        "pub mod rat_widget_util;",
        "pub mod rat_widget_range_op;",
        "pub mod rat_widget_text;",
        "pub mod rat_widget_lib;",
        "pub mod ratatui_widgets_lib;",
    ] {
        assert!(
            !builders.contains(removed),
            "stale public builder: {removed}"
        );
    }
    for internal in [
        "rat_widget_event",
        "rat_widget_focus",
        "rat_widget_layout",
        "rat_widget_reloc",
        "rat_widget_scrolled",
    ] {
        assert!(
            builders.contains(&format!("pub(crate) mod {internal};")),
            "{internal} should be crate-internal"
        );
    }
}

#[test]
fn removed_public_pseudo_examples_are_not_still_run() {
    let script = include_str!("examples.sh");
    for removed in [
        "ratatui_widgets_lib_schema_examples",
        "rat_widget_lib_schema_examples",
        "rat_widget_range_op_schema_examples",
        "rat_widget_util_schema_examples",
        "rat_widget_text_schema_examples",
        "rat_widget_table_row_set_schema_examples",
        "rat_widget_table_cursor_row_set_schema_examples",
        "rat_widget_event_schema_examples",
        "rat_widget_focus_schema_examples",
        "rat_widget_layout_schema_examples",
        "rat_widget_reloc_schema_examples",
        "rat_widget_scrolled_schema_examples",
    ] {
        assert!(!script.contains(&format!("cargo run --example {removed}")));
    }
}

#[test]
fn rw_table_has_one_upstream_row_set_state_family() {
    let table = include_str!("../src/builders/rat_widget_table.rs");
    assert!(table.contains("pub type RatWidgetTableState = TableState<RowSetSelection>;"));
    for stale in [
        "RatWidgetTableRowSet",
        "RatWidgetTableCursorRowSet",
        "CursorRowSetSelection",
        "table_cursor_row_set",
        "table_row_set",
    ] {
        assert!(
            !table.contains(stale),
            "stale table pseudo-type/mechanic: {stale}"
        );
    }

    let mut runtime = RuntimeCore::new(json!({
        "nodes": {
            "t": {
                "type": "rwTable",
                "props": {
                    "rows": [["a"], ["b"]],
                    "widths": [{"fill": 1}]
                }
            }
        },
        "layers": [{"id":"base", "root":{"ref":"t"}}]
    }))
    .unwrap();
    render(&mut runtime);
    assert!(
        runtime
            .native_states
            .get::<RatWidgetTableState>("t")
            .is_some()
    );
}

#[test]
fn registry_introspection_is_the_public_type_catalog() {
    let registry = SchemaElementRegistry::core();
    let description = registry.describe();
    let entries = description.as_array().unwrap();
    assert!(
        entries
            .iter()
            .any(|entry| entry.get("name").and_then(|v| v.as_str()) == Some("RatWidgetTable"))
    );
    assert!(
        entries
            .iter()
            .any(|entry| entry.get("name").and_then(|v| v.as_str()) == Some("RatWidgetParagraph"))
    );
    assert!(
        !entries
            .iter()
            .any(|entry| entry.get("name").and_then(|v| v.as_str()) == Some("RatWidgetText"))
    );
}
