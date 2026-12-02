use anyhow::{Context, Result, bail};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::Rect,
    widgets::{Fill, Widget},
};
use serde_json::Value;

use super::style::style_from_value;

/// Build a Ratatui Fill widget from schema JSON.
///
/// Supported schema forms:
///
/// ```json
/// { "type": "rFill", "props": { "symbol": "·", "style": { "fg": "dark_gray" } } }
/// { "symbol": "X", "style": "blue" }
/// { "calls": [ { "method": "new", "symbol": "#" }, { "method": "style", "style": { "fg": "cyan", "bold": true } } ] }
/// ```
pub fn schema_fill_from_str(schema: &str) -> Result<Fill<'static>> {
    let value: Value = serde_json::from_str(schema).context("invalid Fill schema JSON")?;
    schema_fill_from_value(&value)
}

pub fn schema_fill_from_value(value: &Value) -> Result<Fill<'static>> {
    let props = value.get("props").unwrap_or(value);
    fill_from_props(props)
}

pub fn fill_from_props(props: &Value) -> Result<Fill<'static>> {
    match props {
        Value::String(symbol) => Ok(Fill::new(symbol.clone())),
        Value::Object(obj) => {
            if let Some(calls) = obj.get("calls") {
                return fill_from_calls(calls);
            }

            let symbol = obj
                .get("symbol")
                .or_else(|| obj.get("new"))
                .and_then(Value::as_str)
                .unwrap_or(" ")
                .to_string();

            let mut fill = Fill::new(symbol);

            if let Some(style) = obj.get("style") {
                fill = fill.style(style_from_value(style)?);
            }

            Ok(fill)
        }
        _ => bail!("Fill props must be a string or object"),
    }
}

pub fn render_schema_fill(frame: &mut Frame<'_>, area: Rect, props_or_node: &Value) -> Result<()> {
    let fill = schema_fill_from_value(props_or_node)?;
    frame.render_widget(fill, area);
    Ok(())
}

pub fn render_schema_fill_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    props_or_node: &Value,
) -> Result<()> {
    let fill = schema_fill_from_value(props_or_node)?;
    Widget::render(fill, area, buf);
    Ok(())
}

fn fill_from_calls(calls: &Value) -> Result<Fill<'static>> {
    let calls = calls
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("Fill calls must be an array"))?;

    let mut fill = Fill::new(" ");

    for call in calls {
        let obj = call
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("Fill call must be an object"))?;
        let method = obj
            .get("method")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("Fill call missing method"))?;

        match method {
            "new" | "symbol" => {
                let symbol = obj
                    .get("symbol")
                    .or_else(|| obj.get("value"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        anyhow::anyhow!("Fill::{method} requires string `symbol` or `value`")
                    })?;
                fill = Fill::new(symbol.to_string());
            }
            "style" => {
                let style = obj
                    .get("style")
                    .or_else(|| obj.get("value"))
                    .ok_or_else(|| anyhow::anyhow!("Fill::style requires `style`"))?;
                fill = fill.style(style_from_value(style)?);
            }
            other => bail!("unknown Fill method `{other}`"),
        }
    }

    Ok(fill)
}
