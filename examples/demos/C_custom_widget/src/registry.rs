//! A genuine new schema type, not an alias for an existing Tetelestui widget.
use anyhow::Result;
use ratatui::{style::{Color, Modifier, Style}, widgets::{Block, Borders, Paragraph, Widget}};
use serde_json::Value;
use tetelestui::registry::{SchemaElementRegistration, SchemaElementRegistry};

pub fn install(elements: &mut SchemaElementRegistry) -> Result<()> {
    elements.register(
        SchemaElementRegistration::stateless(
            "GreetingPanel",
            |area, buf, node: &Value| {
                let props = node.get("props").unwrap_or(node);
                let message = props.get("message").and_then(Value::as_str).unwrap_or("Hello!");
                let widget = Paragraph::new(message.to_owned())
                    .style(Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))
                    .block(Block::default().borders(Borders::ALL).title("Custom Rust widget"));
                Widget::render(widget, area, buf);
                Ok(())
            },
        ).aliases(&["xGreeting"]),
    )?;
    Ok(())
}
