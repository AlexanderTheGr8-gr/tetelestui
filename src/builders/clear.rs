//! Schema builder for `ratatui::widgets::Clear`.
//!
//! `Clear` has no configuration surface: it is a unit widget used to reset an area before
//! overdrawing popups/dialogs. This adapter exists so the schema runtime can treat it like
//! every other schema-built widget.

use anyhow::{Context, Result, bail};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::Rect,
    widgets::{Clear, Widget},
};
use serde_json::Value;

pub fn schema_clear_from_str(schema: &str) -> Result<Clear> {
    let value: Value = serde_json::from_str(schema).context("invalid Clear schema JSON")?;
    schema_clear_from_value(&value)
}

pub fn schema_clear_from_value(value: &Value) -> Result<Clear> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatatuiClear" | "rClear")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    if props.is_null() {
        return Ok(Clear);
    }

    if props.as_object().map(|obj| obj.is_empty()) != Some(true) {
        bail!("Clear props must be null or an empty object");
    }

    Ok(Clear)
}

pub fn render_schema_clear(frame: &mut Frame<'_>, area: Rect, props_or_node: &Value) -> Result<()> {
    let clear = schema_clear_from_value(props_or_node)?;
    frame.render_widget(clear, area);
    Ok(())
}

pub fn render_schema_clear_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    props_or_node: &Value,
) -> Result<()> {
    let clear = schema_clear_from_value(props_or_node)?;
    Widget::render(clear, area, buf);
    Ok(())
}
