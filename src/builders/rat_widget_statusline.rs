//! Schema builder for `rat_widget::statusline::StatusLine`.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::statusline::{StatusLine, StatusLineState, StatusLineStyle};
use ratatui::Frame;
use ratatui_core::{
    buffer::Buffer,
    layout::{Constraint, Rect},
    widgets::StatefulWidget,
};
use serde_json::{Value, json};
use std::borrow::Cow;

use crate::builders::style::style_from_value;

pub type RatWidgetStatusLine = StatusLine;
pub type RatWidgetStatusLineState = StatusLineState;

pub fn schema_rat_widget_statusline_from_str(schema: &str) -> Result<RatWidgetStatusLine> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget StatusLine schema JSON")?;
    schema_rat_widget_statusline_from_value(&value)
}

pub fn schema_rat_widget_statusline_from_value(value: &Value) -> Result<RatWidgetStatusLine> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetStatusLine" | "rwStatusLine")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_statusline_from_props(props)
}

pub fn rat_widget_statusline_from_props(props: &Value) -> Result<RatWidgetStatusLine> {
    let mut widget = StatusLine::new();
    widget = apply_rat_widget_statusline_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_statusline_props(
    mut widget: RatWidgetStatusLine,
    props: &Value,
) -> Result<RatWidgetStatusLine> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget StatusLine props must be an object"))?;

    if let Some(v) = obj
        .get("layout")
        .or_else(|| obj.get("widths"))
        .or_else(|| obj.get("constraints"))
    {
        widget = widget.layout(constraints_from_value(v)?);
    }

    if let Some(v) = obj.get("section_styles").or_else(|| obj.get("styles")) {
        widget = widget.section_styles(styles_from_value(v)?);
    }

    if obj.contains_key("sep") || obj.contains_key("separator") || obj.contains_key("style") {
        let mut style = StatusLineStyle::default();
        if let Some(v) = obj.get("sep").or_else(|| obj.get("separator")) {
            style.sep = Some(Cow::Owned(string_from_value(v, "separator")?));
        }
        if let Some(v) = obj.get("style") {
            style.styles = styles_from_value(v)?;
        }
        widget = widget.styles(style);
    }

    if let Some(calls) = obj.get("calls") {
        for call in calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget StatusLine calls must be an array"))?
        {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget StatusLine call requires method/call"))?;

            widget = match normalize_name(method).as_str() {
                "new" | "default" => StatusLine::new(),
                "layout" | "widths" | "constraints" => {
                    widget.layout(constraints_from_value(value_arg(call, "layout")?)?)
                }
                "sectionstyles" => {
                    widget.section_styles(styles_from_value(value_arg(call, "section_styles")?)?)
                }
                "styles" => widget.styles(statusline_style_from_value(value_arg(call, "styles")?)?),
                other => bail!("unknown rat-widget StatusLine method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_statusline_state_from_value(value: &Value) -> Result<RatWidgetStatusLineState> {
    let root_obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let id = root_obj
        .and_then(|o| o.get("id"))
        .or_else(|| props_obj.and_then(|o| o.get("id")))
        .and_then(Value::as_str);

    let mut state = if let Some(id) = id {
        StatusLineState::named(id)
    } else {
        StatusLineState::new()
    };

    let state_value = root_obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    if let Some(obj) = state_value.and_then(Value::as_object) {
        apply_statusline_state_object(&mut state, obj)?;
    }

    if let Some(v) = props_obj
        .and_then(|o| o.get("status"))
        .or_else(|| root_obj.and_then(|o| o.get("status")))
    {
        apply_status_value(&mut state, v)?;
    }

    Ok(state)
}

pub fn apply_rat_widget_statusline_state_from_value(
    state: &mut RatWidgetStatusLineState,
    value: &Value,
) -> Result<()> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget StatusLine state update must be an object"))?;
    apply_statusline_state_object(state, obj)
}

pub fn render_schema_rat_widget_statusline(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetStatusLineState,
) -> Result<()> {
    render_schema_rat_widget_statusline_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_statusline_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetStatusLineState,
) -> Result<()> {
    let widget = schema_rat_widget_statusline_from_value(schema_or_props)?;
    StatefulWidget::render(widget, area, buf, state);
    Ok(())
}

pub fn rat_widget_statusline_state_to_json(state: &RatWidgetStatusLineState) -> Value {
    json!({
        "area": rect_to_json(state.area),
        "areas": state.areas.iter().map(|r| rect_to_json(*r)).collect::<Vec<_>>(),
        "status": state.status.clone(),
    })
}

fn apply_statusline_state_object(
    state: &mut RatWidgetStatusLineState,
    obj: &serde_json::Map<String, Value>,
) -> Result<()> {
    if bool_field(obj, "clear")? || bool_field(obj, "clear_status")? {
        state.clear_status();
    }

    if let Some(v) = obj.get("status") {
        apply_status_value(state, v)?;
    }

    if let Some(v) = obj.get("sections") {
        apply_status_value(state, v)?;
    }

    Ok(())
}

fn apply_status_value(state: &mut RatWidgetStatusLineState, value: &Value) -> Result<()> {
    if let Some(arr) = value.as_array() {
        state.clear_status();
        for (idx, item) in arr.iter().enumerate() {
            state.status(idx, string_from_value(item, "status item")?);
        }
        return Ok(());
    }

    if let Some(obj) = value.as_object() {
        for (idx, msg) in obj {
            let idx = idx
                .parse::<usize>()
                .with_context(|| format!("status key `{idx}` must be a section index"))?;
            state.status(idx, string_from_value(msg, "status value")?);
        }
        return Ok(());
    }

    bail!("StatusLine status must be an array or object")
}

fn statusline_style_from_value(value: &Value) -> Result<StatusLineStyle> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("StatusLineStyle must be an object"))?;
    let mut style = StatusLineStyle::default();

    if let Some(v) = obj.get("sep").or_else(|| obj.get("separator")) {
        style.sep = Some(Cow::Owned(string_from_value(v, "separator")?));
    }
    if let Some(v) = obj.get("styles").or_else(|| obj.get("section_styles")) {
        style.styles = styles_from_value(v)?;
    }

    Ok(style)
}

fn styles_from_value(value: &Value) -> Result<Vec<ratatui_core::style::Style>> {
    if value.is_null() {
        return Ok(Vec::new());
    }
    if value.as_object().is_some() {
        return Ok(vec![style_from_value(value)?]);
    }

    value
        .as_array()
        .ok_or_else(|| anyhow!("styles must be a style object or array"))?
        .iter()
        .map(style_from_value)
        .collect()
}

fn constraints_from_value(value: &Value) -> Result<Vec<Constraint>> {
    value
        .as_array()
        .ok_or_else(|| anyhow!("StatusLine layout/widths must be an array"))?
        .iter()
        .map(constraint_from_value)
        .collect()
}

fn constraint_from_value(value: &Value) -> Result<Constraint> {
    if let Some(n) = value.as_u64() {
        return Ok(Constraint::Length(u16_checked(n, "constraint length")?));
    }
    if let Some(s) = value.as_str() {
        return constraint_from_str(s);
    }
    if let Some(obj) = value.as_object() {
        if let Some(v) = obj.get("length").or_else(|| obj.get("len")) {
            return Ok(Constraint::Length(u16_from_value(v, "length")?));
        }
        if let Some(v) = obj.get("min") {
            return Ok(Constraint::Min(u16_from_value(v, "min")?));
        }
        if let Some(v) = obj.get("max") {
            return Ok(Constraint::Max(u16_from_value(v, "max")?));
        }
        if let Some(v) = obj.get("percentage").or_else(|| obj.get("percent")) {
            return Ok(Constraint::Percentage(u16_from_value(v, "percentage")?));
        }
        if let Some(v) = obj.get("fill") {
            return Ok(Constraint::Fill(u16_from_value(v, "fill")?));
        }
        if let Some(v) = obj.get("ratio") {
            let arr = v
                .as_array()
                .ok_or_else(|| anyhow!("ratio must be [numerator, denominator]"))?;
            if arr.len() != 2 {
                bail!("ratio must contain exactly two values");
            }
            return Ok(Constraint::Ratio(
                u32_from_value(&arr[0], "ratio numerator")?,
                u32_from_value(&arr[1], "ratio denominator")?,
            ));
        }
    }
    bail!("constraint must be number, string, or object")
}

fn constraint_from_str(input: &str) -> Result<Constraint> {
    let s = input.trim().to_ascii_lowercase().replace(['-', ' '], "_");
    if s == "fill" {
        return Ok(Constraint::Fill(1));
    }
    if let Some(n) = s.strip_prefix("fill:").or_else(|| s.strip_prefix("fill_")) {
        return Ok(Constraint::Fill(parse_u16(n, "fill")?));
    }
    if let Some(n) = s.strip_prefix("len:").or_else(|| s.strip_prefix("length:")) {
        return Ok(Constraint::Length(parse_u16(n, "length")?));
    }
    if let Some(n) = s.strip_prefix("min:") {
        return Ok(Constraint::Min(parse_u16(n, "min")?));
    }
    if let Some(n) = s.strip_prefix("max:") {
        return Ok(Constraint::Max(parse_u16(n, "max")?));
    }
    if let Some(n) = s
        .strip_prefix("percentage:")
        .or_else(|| s.strip_prefix("percent:"))
        .or_else(|| s.strip_prefix("percentage_"))
        .or_else(|| s.strip_prefix("percent_"))
    {
        return Ok(Constraint::Percentage(parse_u16(n, "percentage")?));
    }
    if let Some(n) = s.strip_suffix('%') {
        return Ok(Constraint::Percentage(parse_u16(n, "percentage")?));
    }
    if let Some((a, b)) = s.split_once('/') {
        return Ok(Constraint::Ratio(
            parse_u32(a, "ratio numerator")?,
            parse_u32(b, "ratio denominator")?,
        ));
    }
    Ok(Constraint::Length(parse_u16(&s, "constraint length")?))
}

fn value_arg<'a>(call: &'a Value, name: &str) -> Result<&'a Value> {
    call.get(name)
        .or_else(|| call.get("value"))
        .ok_or_else(|| anyhow!("rat-widget StatusLine `{name}` call requires `{name}` or `value`"))
}

fn bool_field(obj: &serde_json::Map<String, Value>, field: &str) -> Result<bool> {
    obj.get(field)
        .map(|v| bool_from_value(v, field))
        .transpose()
        .map(|v| v.unwrap_or(false))
}

fn bool_from_value(value: &Value, field: &str) -> Result<bool> {
    value
        .as_bool()
        .ok_or_else(|| anyhow!("{field} must be a bool"))
}

fn string_from_value(value: &Value, field: &str) -> Result<String> {
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("{field} must be a string"))
}

fn u16_from_value(value: &Value, field: &str) -> Result<u16> {
    u16_checked(
        value
            .as_u64()
            .ok_or_else(|| anyhow!("{field} must be a non-negative integer"))?,
        field,
    )
}

fn u32_from_value(value: &Value, field: &str) -> Result<u32> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{field} must be a non-negative integer"))?;
    if n > u32::MAX as u64 {
        bail!("{field} exceeds u32::MAX");
    }
    Ok(n as u32)
}

fn u16_checked(n: u64, field: &str) -> Result<u16> {
    if n > u16::MAX as u64 {
        bail!("{field} exceeds u16::MAX");
    }
    Ok(n as u16)
}

fn parse_u16(input: &str, field: &str) -> Result<u16> {
    input
        .trim()
        .parse::<u16>()
        .with_context(|| format!("invalid {field}"))
}

fn parse_u32(input: &str, field: &str) -> Result<u32> {
    input
        .trim()
        .parse::<u32>()
        .with_context(|| format!("invalid {field}"))
}

fn rect_to_json(rect: Rect) -> Value {
    json!({ "x": rect.x, "y": rect.y, "width": rect.width, "height": rect.height })
}

fn normalize_name(name: &str) -> String {
    name.trim()
        .to_ascii_lowercase()
        .replace(['-', '_', ' '], "")
}

#[cfg(test)]
mod percentage_constraint_tests {
    use super::*;

    #[test]
    fn status_line_accepts_prefixed_percentage_constraints() {
        for value in ["percentage:45", "percent:45", "45%"] {
            assert!(matches!(
                constraint_from_str(value).unwrap(),
                Constraint::Percentage(45)
            ));
        }
    }
}
