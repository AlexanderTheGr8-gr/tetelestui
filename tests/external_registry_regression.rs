use ratatui::{buffer::Buffer, layout::Rect};
use serde_json::json;
use tetelestui::{
    registry::{SchemaElementRegistration, SchemaElementRegistry},
    runtime::{RuntimeCore, render_runtime_to_buffer},
};

#[test]
fn external_schema_element_is_registered_before_first_schema_rebuild() {
    let mut elements = SchemaElementRegistry::core();
    elements
        .register(
            SchemaElementRegistration::stateless("GreetingPanel", |area, buf, node| {
                let message = node["props"]["message"].as_str().unwrap_or("Hello");
                buf.set_string(area.x, area.y, message, ratatui::style::Style::default());
                Ok(())
            })
            .aliases(&["xGreeting"]),
        )
        .unwrap();

    let mut runtime = RuntimeCore::new_with_registry(
        json!({
            "nodes": {"greeting": {"type": "xGreeting", "props": {"message": "Custom"}}},
            "layers": [{"id": "main", "root": "greeting"}]
        }),
        elements,
    )
    .unwrap();
    assert_eq!(
        runtime
            .elements
            .resolve("xGreeting")
            .unwrap()
            .canonical_name(),
        "GreetingPanel"
    );

    let area = Rect::new(0, 0, 24, 3);
    let mut buf = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buf, &mut runtime).unwrap();
    assert_eq!(buf[(0, 0)].symbol(), "C");
}
