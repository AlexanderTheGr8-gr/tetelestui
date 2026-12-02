use anyhow::{Context, Result, bail};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::Rect,
    text::{Line, Text},
    widgets::{HighlightSpacing, List, ListDirection, ListItem, ListState, StatefulWidget, Widget},
};
use serde_json::Value;

use super::{
    block::schema_block_from_value, line::schema_line_from_value, style::style_from_value,
};

/// Build a Ratatui List from schema JSON.
///
/// Covers List::new/default/items, block, style, highlight_symbol, highlight_style,
/// repeat_highlight_symbol, highlight_spacing, direction, scroll_padding, len, and is_empty.
pub fn schema_list_from_str(schema: &str) -> Result<List<'static>> {
    let value: Value = serde_json::from_str(schema).context("invalid List schema JSON")?;
    schema_list_from_value(&value)
}

pub fn schema_list_from_value(value: &Value) -> Result<List<'static>> {
    let props = value.get("props").unwrap_or(value);
    list_from_props(props)
}

pub fn list_from_props(props: &Value) -> Result<List<'static>> {
    match props {
        Value::Array(_) => Ok(List::new(list_items_from_value(props)?)),
        Value::Object(obj) => {
            if let Some(calls) = obj.get("calls") {
                return list_from_calls(calls);
            }
            let mut list = if let Some(items) = obj.get("items") {
                List::new(list_items_from_value(items)?)
            } else {
                List::default()
            };
            if let Some(items) = obj.get("items_set") {
                list = list.items(list_items_from_value(items)?);
            }
            if let Some(block) = obj.get("block") {
                list = list.block(schema_block_from_value(block)?);
            }
            if let Some(style) = obj.get("style") {
                list = list.style(style_from_value(style)?);
            }
            if let Some(symbol) = obj.get("highlight_symbol") {
                list = list.highlight_symbol(line_or_string(symbol)?);
            }
            if let Some(style) = obj.get("highlight_style") {
                list = list.highlight_style(style_from_value(style)?);
            }
            if let Some(repeat) = obj.get("repeat_highlight_symbol") {
                list = list
                    .repeat_highlight_symbol(bool_from_value(repeat, "repeat_highlight_symbol")?);
            }
            if let Some(spacing) = obj.get("highlight_spacing") {
                list = list.highlight_spacing(highlight_spacing_from_value(spacing)?);
            }
            if let Some(direction) = obj.get("direction") {
                list = list.direction(list_direction_from_value(direction)?);
            }
            if let Some(padding) = obj.get("scroll_padding") {
                list = list.scroll_padding(usize_from_value(padding, "scroll_padding")?);
            }
            Ok(list)
        }
        _ => bail!("List props must be an array or object"),
    }
}

pub fn schema_list_state_from_value(value: &Value) -> Result<ListState> {
    let props = value
        .get("state")
        .or_else(|| value.get("props"))
        .unwrap_or(value);
    let mut state = ListState::default();

    if let Some(obj) = props.as_object() {
        if let Some(selected) = obj.get("selected") {
            if selected.is_null() {
                state.select(None);
            } else {
                state.select(Some(usize_from_value(selected, "selected")?));
            }
        }
        if let Some(offset) = obj.get("offset") {
            *state.offset_mut() = usize_from_value(offset, "offset")?;
        }
        return Ok(state);
    }

    if props.is_null() {
        return Ok(state);
    }

    bail!("ListState schema must be object or null")
}

pub fn render_schema_list(frame: &mut Frame<'_>, area: Rect, props_or_node: &Value) -> Result<()> {
    let list = schema_list_from_value(props_or_node)?;
    frame.render_widget(list, area);
    Ok(())
}

pub fn render_schema_list_stateful(
    frame: &mut Frame<'_>,
    area: Rect,
    props_or_node: &Value,
    state: &mut ListState,
) -> Result<()> {
    let list = schema_list_from_value(props_or_node)?;
    frame.render_stateful_widget(list, area, state);
    Ok(())
}

pub fn render_schema_list_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    props_or_node: &Value,
) -> Result<()> {
    let list = schema_list_from_value(props_or_node)?;
    Widget::render(list, area, buf);
    Ok(())
}

pub fn render_schema_list_stateful_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    props_or_node: &Value,
    state: &mut ListState,
) -> Result<()> {
    let list = schema_list_from_value(props_or_node)?;
    StatefulWidget::render(list, area, buf, state);
    Ok(())
}

pub fn schema_list_len(props_or_node: &Value) -> Result<usize> {
    Ok(schema_list_from_value(props_or_node)?.len())
}

pub fn schema_list_is_empty(props_or_node: &Value) -> Result<bool> {
    Ok(schema_list_from_value(props_or_node)?.is_empty())
}

pub fn list_items_from_value(value: &Value) -> Result<Vec<ListItem<'static>>> {
    let arr = value
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("List items must be an array"))?;
    arr.iter().map(list_item_from_value).collect()
}

pub fn list_item_from_value(value: &Value) -> Result<ListItem<'static>> {
    match value {
        Value::String(s) => Ok(ListItem::new(s.clone())),
        Value::Array(lines) => {
            let mut text_lines = Vec::new();
            for line in lines {
                text_lines.push(line_or_string(line)?);
            }
            Ok(ListItem::new(Text::from(text_lines)))
        }
        Value::Object(obj) => {
            let mut item = if let Some(content) = obj.get("content").or_else(|| obj.get("text")) {
                if let Some(s) = content.as_str() {
                    ListItem::new(s.to_string())
                } else if content.is_array() {
                    let mut lines = Vec::new();
                    for line in content.as_array().unwrap() {
                        lines.push(line_or_string(line)?);
                    }
                    ListItem::new(Text::from(lines))
                } else {
                    ListItem::new(line_or_string(content)?)
                }
            } else if let Some(line) = obj.get("line") {
                ListItem::new(line_or_string(line)?)
            } else if let Some(lines) = obj.get("lines") {
                let arr = lines
                    .as_array()
                    .ok_or_else(|| anyhow::anyhow!("ListItem lines must be array"))?;
                let mut text_lines = Vec::new();
                for line in arr {
                    text_lines.push(line_or_string(line)?);
                }
                ListItem::new(Text::from(text_lines))
            } else {
                ListItem::new("")
            };
            if let Some(style) = obj.get("style") {
                item = item.style(style_from_value(style)?);
            }
            Ok(item)
        }
        _ => bail!("ListItem must be string, array of lines, or object"),
    }
}

pub fn list_direction_from_value(value: &Value) -> Result<ListDirection> {
    let s = value
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("ListDirection must be a string"))?;
    match normalize(s).as_str() {
        "toptobottom" | "topdown" | "down" => Ok(ListDirection::TopToBottom),
        "bottomtotop" | "bottomup" | "up" => Ok(ListDirection::BottomToTop),
        other => bail!("unknown ListDirection `{other}`"),
    }
}

pub fn highlight_spacing_from_value(value: &Value) -> Result<HighlightSpacing> {
    let s = value
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("HighlightSpacing must be a string"))?;
    match normalize(s).as_str() {
        "always" => Ok(HighlightSpacing::Always),
        "whenselected" | "selected" => Ok(HighlightSpacing::WhenSelected),
        "never" => Ok(HighlightSpacing::Never),
        other => bail!("unknown HighlightSpacing `{other}`"),
    }
}

fn list_from_calls(calls: &Value) -> Result<List<'static>> {
    let calls = calls
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("List calls must be an array"))?;
    let mut list = List::default();
    for call in calls {
        let obj = call
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("List call must be an object"))?;
        let method = obj
            .get("method")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("List call missing method"))?;
        match method {
            "new" | "items" => {
                list = list.items(list_items_from_value(required_any(
                    obj,
                    &["items", "value"],
                )?)?)
            }
            "block" => list = list.block(schema_block_from_value(required(obj, "block")?)?),
            "style" => {
                list = list.style(style_from_value(required_any(obj, &["style", "value"])?)?)
            }
            "highlight_symbol" => {
                list = list.highlight_symbol(line_or_string(required_any(
                    obj,
                    &["highlight_symbol", "symbol", "value"],
                )?)?)
            }
            "highlight_style" => {
                list =
                    list.highlight_style(style_from_value(required_any(obj, &["style", "value"])?)?)
            }
            "repeat_highlight_symbol" => {
                list = list.repeat_highlight_symbol(bool_from_value(
                    required_any(obj, &["repeat", "value"])?,
                    "repeat",
                )?)
            }
            "highlight_spacing" => {
                list = list.highlight_spacing(highlight_spacing_from_value(required_any(
                    obj,
                    &["highlight_spacing", "value"],
                )?)?)
            }
            "direction" => {
                list = list.direction(list_direction_from_value(required_any(
                    obj,
                    &["direction", "value"],
                )?)?)
            }
            "scroll_padding" => {
                list = list.scroll_padding(usize_from_value(
                    required_any(obj, &["scroll_padding", "value"])?,
                    "scroll_padding",
                )?)
            }
            other => bail!("unknown List method `{other}`"),
        }
    }
    Ok(list)
}

fn line_or_string(value: &Value) -> Result<Line<'static>> {
    if let Some(s) = value.as_str() {
        Ok(Line::from(s.to_string()))
    } else {
        schema_line_from_value(value)
    }
}

fn usize_from_value(value: &Value, label: &str) -> Result<usize> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow::anyhow!("{label} must be a number"))?;
    Ok(n as usize)
}

fn bool_from_value(value: &Value, label: &str) -> Result<bool> {
    value
        .as_bool()
        .ok_or_else(|| anyhow::anyhow!("{label} must be bool"))
}

fn required<'a>(obj: &'a serde_json::Map<String, Value>, key: &str) -> Result<&'a Value> {
    obj.get(key)
        .ok_or_else(|| anyhow::anyhow!("missing `{key}`"))
}

fn required_any<'a>(obj: &'a serde_json::Map<String, Value>, keys: &[&str]) -> Result<&'a Value> {
    for key in keys {
        if let Some(v) = obj.get(*key) {
            return Ok(v);
        }
    }
    bail!("missing one of `{}`", keys.join("`, `"))
}

fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| *c != '_' && *c != '-' && !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase()
}
