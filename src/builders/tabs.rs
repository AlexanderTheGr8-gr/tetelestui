//! Schema builder for `ratatui::widgets::Tabs`.
//!
//! This is an adapter: JSON props -> normal Ratatui `Tabs` builder calls.
//!
//! Public configuration hooks covered:
//! - `new` / `titles`
//! - `block`
//! - `select`
//! - `style`
//! - `highlight_style`
//! - `divider`
//! - `padding`, `padding_left`, `padding_right`
//! - ordered `calls` form for method-like schemas

use anyhow::{Context, Result, anyhow, bail};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::Rect,
    text::{Line, Span},
    widgets::{Tabs, Widget},
};
use serde_json::Value;

use super::{
    block::schema_block_from_value, line::schema_line_from_value, span::schema_span_from_value,
    style::style_from_value,
};

pub fn schema_tabs_from_str(schema: &str) -> Result<Tabs<'static>> {
    let value: Value = serde_json::from_str(schema).context("invalid Tabs schema JSON")?;
    schema_tabs_from_value(&value)
}

pub fn schema_tabs_from_value(value: &Value) -> Result<Tabs<'static>> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatatuiTabs" | "rTabs")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };
    tabs_from_props(props)
}

pub fn tabs_from_props(props: &Value) -> Result<Tabs<'static>> {
    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("Tabs props must be an object"))?;

    let mut tabs = if let Some(v) = obj.get("titles").or_else(|| obj.get("items")) {
        Tabs::new(lines_from_value(v, "Tabs titles/items")?)
    } else {
        Tabs::default()
    };

    if let Some(calls) = obj.get("calls") {
        tabs = apply_tabs_calls(tabs, calls)?;
    }

    if let Some(v) = obj.get("titles") {
        tabs = tabs.titles(lines_from_value(v, "Tabs titles")?);
    }
    if let Some(v) = obj.get("block") {
        tabs = tabs.block(schema_block_from_value(v)?);
    }
    if let Some(v) = obj.get("select").or_else(|| obj.get("selected")) {
        tabs = tabs.select(option_usize_from_value(v, "Tabs select/selected")?);
    }
    if let Some(v) = obj.get("style") {
        tabs = tabs.style(style_from_value(v)?);
    }
    if let Some(v) = obj
        .get("highlight_style")
        .or_else(|| obj.get("selected_style"))
    {
        tabs = tabs.highlight_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("divider") {
        tabs = tabs.divider(span_from_value(v, "Tabs divider")?);
    }
    if let Some(v) = obj.get("padding") {
        let (left, right) = padding_pair_from_value(v)?;
        tabs = tabs.padding(left, right);
    }
    if let Some(v) = obj.get("padding_left") {
        tabs = tabs.padding_left(line_from_value(v, "Tabs padding_left")?);
    }
    if let Some(v) = obj.get("padding_right") {
        tabs = tabs.padding_right(line_from_value(v, "Tabs padding_right")?);
    }

    Ok(tabs)
}

pub fn render_schema_tabs(frame: &mut Frame<'_>, area: Rect, props_or_node: &Value) -> Result<()> {
    let tabs = schema_tabs_from_value(props_or_node)?;
    frame.render_widget(tabs, area);
    Ok(())
}

pub fn render_schema_tabs_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    props_or_node: &Value,
) -> Result<()> {
    let tabs = schema_tabs_from_value(props_or_node)?;
    ratatui::widgets::Widget::render(tabs, area, buf);
    Ok(())
}

fn apply_tabs_calls(mut tabs: Tabs<'static>, calls: &Value) -> Result<Tabs<'static>> {
    let calls = calls
        .as_array()
        .ok_or_else(|| anyhow!("Tabs calls must be an array"))?;

    for call in calls {
        let obj = call
            .as_object()
            .ok_or_else(|| anyhow!("Tabs call must be an object"))?;
        let method = obj
            .get("method")
            .or_else(|| obj.get("call"))
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("Tabs call missing string method"))?;

        tabs = match method {
            "new" | "titles" => {
                let v = obj
                    .get("titles")
                    .or_else(|| obj.get("items"))
                    .or_else(|| obj.get("value"))
                    .ok_or_else(|| anyhow!("Tabs `{method}` call requires titles/items/value"))?;
                tabs.titles(lines_from_value(v, method)?)
            }
            "block" => {
                let v = obj
                    .get("block")
                    .or_else(|| obj.get("value"))
                    .ok_or_else(|| anyhow!("Tabs block call requires block/value"))?;
                tabs.block(schema_block_from_value(v)?)
            }
            "select" | "selected" => {
                let v = obj
                    .get("index")
                    .or_else(|| obj.get("selected"))
                    .or_else(|| obj.get("value"))
                    .ok_or_else(|| anyhow!("Tabs select call requires index/selected/value"))?;
                tabs.select(option_usize_from_value(v, method)?)
            }
            "style" => {
                let v = obj
                    .get("style")
                    .or_else(|| obj.get("value"))
                    .ok_or_else(|| anyhow!("Tabs style call requires style/value"))?;
                tabs.style(style_from_value(v)?)
            }
            "highlight_style" | "selected_style" => {
                let v = obj
                    .get("style")
                    .or_else(|| obj.get("value"))
                    .ok_or_else(|| anyhow!("Tabs highlight_style call requires style/value"))?;
                tabs.highlight_style(style_from_value(v)?)
            }
            "divider" => {
                let v = obj
                    .get("divider")
                    .or_else(|| obj.get("span"))
                    .or_else(|| obj.get("value"))
                    .ok_or_else(|| anyhow!("Tabs divider call requires divider/span/value"))?;
                tabs.divider(span_from_value(v, method)?)
            }
            "padding" => {
                if obj.contains_key("left") || obj.contains_key("right") {
                    let left = line_from_value(
                        obj.get("left").unwrap_or(&Value::String(" ".into())),
                        "Tabs padding.left",
                    )?;
                    let right = line_from_value(
                        obj.get("right").unwrap_or(&Value::String(" ".into())),
                        "Tabs padding.right",
                    )?;
                    tabs.padding(left, right)
                } else {
                    let v = obj
                        .get("value")
                        .ok_or_else(|| anyhow!("Tabs padding call requires left/right or value"))?;
                    let (left, right) = padding_pair_from_value(v)?;
                    tabs.padding(left, right)
                }
            }
            "padding_left" => {
                let v = obj
                    .get("padding")
                    .or_else(|| obj.get("line"))
                    .or_else(|| obj.get("value"))
                    .ok_or_else(|| anyhow!("Tabs padding_left call requires padding/line/value"))?;
                tabs.padding_left(line_from_value(v, method)?)
            }
            "padding_right" => {
                let v = obj
                    .get("padding")
                    .or_else(|| obj.get("line"))
                    .or_else(|| obj.get("value"))
                    .ok_or_else(|| {
                        anyhow!("Tabs padding_right call requires padding/line/value")
                    })?;
                tabs.padding_right(line_from_value(v, method)?)
            }
            other => bail!("unknown Tabs schema method `{other}`"),
        };
    }

    Ok(tabs)
}

fn lines_from_value(value: &Value, context: &str) -> Result<Vec<Line<'static>>> {
    match value {
        Value::Array(items) => items.iter().map(|v| line_from_value(v, context)).collect(),
        _ => Ok(vec![line_from_value(value, context)?]),
    }
}

fn line_from_value(value: &Value, context: &str) -> Result<Line<'static>> {
    match value {
        Value::String(s) => Ok(Line::from(s.clone())),
        _ => schema_line_from_value(value).with_context(|| format!("invalid Line in {context}")),
    }
}

fn span_from_value(value: &Value, context: &str) -> Result<Span<'static>> {
    match value {
        Value::String(s) => Ok(Span::raw(s.clone())),
        _ => schema_span_from_value(value).with_context(|| format!("invalid Span in {context}")),
    }
}

fn padding_pair_from_value(value: &Value) -> Result<(Line<'static>, Line<'static>)> {
    match value {
        Value::Array(items) if items.len() == 2 => Ok((
            line_from_value(&items[0], "Tabs padding[0]")?,
            line_from_value(&items[1], "Tabs padding[1]")?,
        )),
        Value::Object(obj) => Ok((
            line_from_value(
                obj.get("left").unwrap_or(&Value::String(" ".into())),
                "Tabs padding.left",
            )?,
            line_from_value(
                obj.get("right").unwrap_or(&Value::String(" ".into())),
                "Tabs padding.right",
            )?,
        )),
        _ => bail!("Tabs padding must be [left,right] or {{left,right}}"),
    }
}

fn option_usize_from_value(value: &Value, context: &str) -> Result<Option<usize>> {
    match value {
        Value::Null => Ok(None),
        Value::Number(n) => n
            .as_u64()
            .map(|n| Some(n as usize))
            .ok_or_else(|| anyhow!("{context} must be a non-negative integer or null")),
        Value::Object(obj) => {
            if obj.get("none").and_then(Value::as_bool) == Some(true) {
                Ok(None)
            } else if let Some(v) = obj.get("some").or_else(|| obj.get("index")) {
                option_usize_from_value(v, context)
            } else {
                bail!("{context} object must contain none=true, some, or index")
            }
        }
        _ => bail!("{context} must be a non-negative integer or null"),
    }
}
