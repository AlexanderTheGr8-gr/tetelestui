//! Schema builder for `rat_widget::line_number::LineNumbers`.
//!
//! This adapter mirrors the public rat-widget/rat-text builder API and keeps
//! line-number state owned by rat-widget.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::line_number::{LineNumberState, LineNumbers};
use ratatui::Frame;
use ratatui_core::{buffer::Buffer, layout::Rect, widgets::StatefulWidget};
use serde_json::Value;

use crate::builders::{
    block::schema_block_from_value, line::schema_line_from_value, style::style_from_value,
};

pub type RatWidgetLineNumber = LineNumbers<'static>;
pub type RatWidgetLineNumberState = LineNumberState;

pub fn schema_rat_widget_line_number_from_str(schema: &str) -> Result<RatWidgetLineNumber> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget LineNumbers schema JSON")?;
    schema_rat_widget_line_number_from_value(&value)
}

pub fn schema_rat_widget_line_number_from_value(value: &Value) -> Result<RatWidgetLineNumber> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetLineNumber" | "rwLineNumber")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_line_number_from_props(props)
}

pub fn rat_widget_line_number_from_props(props: &Value) -> Result<RatWidgetLineNumber> {
    let mut widget = LineNumbers::new();
    widget = apply_rat_widget_line_number_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_line_number_props(
    mut widget: RatWidgetLineNumber,
    props: &Value,
) -> Result<RatWidgetLineNumber> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget LineNumbers props must be an object"))?;

    if let Some(v) = obj.get("start") {
        widget = widget.start(usize_from_value(v, "start")? as _);
    }

    if let Some(v) = obj.get("end") {
        widget = widget.end(usize_from_value(v, "end")? as _);
    }

    if let Some(v) = obj.get("cursor") {
        widget = widget.cursor(usize_from_value(v, "cursor")? as _);
    }

    if let Some(v) = obj.get("relative") {
        widget = widget.relative(bool_from_value(v, "relative")?);
    }

    if let Some(v) = obj.get("flags") {
        widget = widget.flags(flags_from_value(v)?);
    }

    if let Some(v) = obj.get("flag_width") {
        widget = widget.flag_width(u16_from_value(v, "flag_width")?);
    }

    if let Some(v) = obj.get("margin") {
        widget = widget.margin(margin_from_value(v)?);
    }

    if let Some(v) = obj.get("style") {
        widget = widget.style(style_from_value(v)?);
    }

    if let Some(v) = obj.get("cursor_style").or_else(|| obj.get("cursorStyle")) {
        widget = widget.cursor_style(style_from_value(v)?);
    }

    if let Some(v) = obj.get("block") {
        widget = widget.block(schema_block_from_value(v)?);
    }

    if obj.contains_key("format") {
        bail!("LineNumbers `format` needs format_num_pattern as a direct project dependency");
    }

    if let Some(calls) = obj.get("calls") {
        for call in calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget LineNumbers calls must be an array"))?
        {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget LineNumbers call requires method/call"))?;

            widget = match normalize(method).as_str() {
                "new" | "default" => LineNumbers::new(),
                "start" => widget.start(usize_from_value(value_arg(call, "start")?, "start")? as _),
                "end" => widget.end(usize_from_value(value_arg(call, "end")?, "end")? as _),
                "cursor" => {
                    widget.cursor(usize_from_value(value_arg(call, "cursor")?, "cursor")? as _)
                }
                "relative" => {
                    widget.relative(bool_from_value(value_arg(call, "relative")?, "relative")?)
                }
                "flags" => widget.flags(flags_from_value(value_arg(call, "flags")?)?),
                "flagwidth" => widget.flag_width(u16_from_value(
                    value_arg(call, "flag_width")?,
                    "flag_width",
                )?),
                "margin" => widget.margin(margin_from_value(value_arg(call, "margin")?)?),
                "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                "cursorstyle" => {
                    widget.cursor_style(style_from_value(value_arg(call, "cursor_style")?)?)
                }
                "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
                "format" => bail!(
                    "LineNumbers `format` needs format_num_pattern as a direct project dependency"
                ),
                other => bail!("unknown rat-widget LineNumbers method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_line_number_state_from_value(value: &Value) -> Result<RatWidgetLineNumberState> {
    let obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let id = obj
        .and_then(|o| o.get("id"))
        .or_else(|| props_obj.and_then(|o| o.get("id")))
        .and_then(Value::as_str);

    let mut state = if let Some(id) = id {
        LineNumberState::named(id)
    } else {
        LineNumberState::new()
    };

    let state_value = obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    if let Some(state_obj) = state_value.and_then(Value::as_object) {
        if let Some(v) = state_obj.get("start") {
            state.start = usize_from_value(v, "state.start")? as _;
        }
    }

    Ok(state)
}

pub fn render_schema_rat_widget_line_number(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetLineNumberState,
) -> Result<()> {
    render_schema_rat_widget_line_number_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_line_number_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetLineNumberState,
) -> Result<()> {
    let widget = schema_rat_widget_line_number_from_value(schema_or_props)?;
    StatefulWidget::render(widget, area, buf, state);
    Ok(())
}

pub fn rat_widget_line_number_start(state: &RatWidgetLineNumberState) -> usize {
    state.start as usize
}

pub fn rat_widget_line_number_width_for(
    start: usize,
    flag_width: u16,
    margin: (u16, u16),
    block: u16,
) -> u16 {
    LineNumbers::width_for(start as _, flag_width, margin, block)
}

fn flags_from_value(value: &Value) -> Result<Vec<ratatui::text::Line<'static>>> {
    let arr = value
        .as_array()
        .ok_or_else(|| anyhow!("LineNumbers flags must be an array"))?;

    arr.iter().map(schema_line_from_value).collect()
}

fn margin_from_value(value: &Value) -> Result<(u16, u16)> {
    if let Some(n) = value.as_u64() {
        let n = u16::try_from(n).map_err(|_| anyhow!("margin is out of u16 range"))?;
        return Ok((n, n));
    }

    if let Some(arr) = value.as_array() {
        if arr.len() != 2 {
            bail!("LineNumbers margin array must be [left, right]");
        }
        return Ok((
            u16_from_value(&arr[0], "margin.left")?,
            u16_from_value(&arr[1], "margin.right")?,
        ));
    }

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("LineNumbers margin must be number, array, or object"))?;

    let left = match obj.get("left") {
        Some(v) => u16_from_value(v, "margin.left")?,
        None => 0,
    };
    let right = match obj.get("right") {
        Some(v) => u16_from_value(v, "margin.right")?,
        None => 0,
    };

    Ok((left, right))
}

fn usize_from_value(value: &Value, label: &str) -> Result<usize> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{label} must be a number"))?;
    usize::try_from(n).map_err(|_| anyhow!("{label} is out of usize range"))
}

fn u16_from_value(value: &Value, label: &str) -> Result<u16> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{label} must be a number"))?;
    u16::try_from(n).map_err(|_| anyhow!("{label} is out of u16 range"))
}

fn bool_from_value(value: &Value, label: &str) -> Result<bool> {
    value
        .as_bool()
        .ok_or_else(|| anyhow!("{label} must be bool"))
}

fn value_arg<'a>(call: &'a Value, name: &str) -> Result<&'a Value> {
    call.get(name)
        .or_else(|| call.get("value"))
        .ok_or_else(|| anyhow!("rat-widget LineNumbers `{name}` call requires `{name}` or `value`"))
}

fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| *c != '_' && *c != '-' && !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase()
}
