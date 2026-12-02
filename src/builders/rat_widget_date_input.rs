//! Schema builder for `rat_widget::date_input::DateInput`.
//!
//! This adapter keeps the schema close to the current rat-widget/rat-text API:
//! widget props build `DateInput`, while `state` initializes `DateInputState`.

use anyhow::{Context, Result, anyhow, bail};
use chrono::NaiveDate;
use rat_widget::date_input::{DateInput, DateInputState};
use rat_widget::focus::HasFocus;
use ratatui::Frame;
use ratatui_core::{buffer::Buffer, layout::Rect, widgets::StatefulWidget};
use serde_json::Value;

use crate::builders::{block::schema_block_from_value, style::style_from_value};

pub type RatWidgetDateInput = DateInput<'static>;
pub type RatWidgetDateInputState = DateInputState;

pub fn schema_rat_widget_date_input_from_str(schema: &str) -> Result<RatWidgetDateInput> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget DateInput schema JSON")?;
    schema_rat_widget_date_input_from_value(&value)
}

pub fn schema_rat_widget_date_input_from_value(value: &Value) -> Result<RatWidgetDateInput> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetDateInput" | "rwDateInput")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_date_input_from_props(props)
}

pub fn rat_widget_date_input_from_props(props: &Value) -> Result<RatWidgetDateInput> {
    let mut widget = DateInput::new();
    widget = apply_rat_widget_date_input_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_date_input_props(
    mut widget: RatWidgetDateInput,
    props: &Value,
) -> Result<RatWidgetDateInput> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget DateInput props must be an object"))?;

    if let Some(v) = obj.get("style") {
        widget = widget.style(style_from_value(v)?);
    }
    if let Some(v) = obj
        .get("focus_style")
        .or_else(|| obj.get("focused_style"))
        .or_else(|| obj.get("focus"))
    {
        widget = widget.focus_style(style_from_value(v)?);
    }
    if let Some(v) = obj
        .get("select_style")
        .or_else(|| obj.get("selected_style"))
        .or_else(|| obj.get("select"))
    {
        widget = widget.select_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("invalid_style").or_else(|| obj.get("invalid")) {
        widget = widget.invalid_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("compact") {
        widget = widget.compact(bool_from_value(v, "compact")?);
    }
    if let Some(v) = obj.get("block") {
        widget = widget.block(schema_block_from_value(v)?);
    }

    if let Some(calls) = obj.get("calls") {
        let calls = calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget DateInput calls must be an array"))?;

        for call in calls {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget DateInput call requires method/call"))?;

            widget = match normalize_name(method).as_str() {
                "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                "focusstyle" | "focusedstyle" | "focus" => {
                    widget.focus_style(style_from_value(value_arg(call, "focus_style")?)?)
                }
                "selectstyle" | "selectedstyle" | "select" => {
                    widget.select_style(style_from_value(value_arg(call, "select_style")?)?)
                }
                "invalidstyle" | "invalid" => {
                    widget.invalid_style(style_from_value(value_arg(call, "invalid_style")?)?)
                }
                "compact" => {
                    widget.compact(bool_from_value(value_arg(call, "compact")?, "compact")?)
                }
                "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
                other => bail!("unknown rat-widget DateInput method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_date_input_state_from_value(value: &Value) -> Result<RatWidgetDateInputState> {
    let root_obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let id = root_obj
        .and_then(|o| o.get("id"))
        .or_else(|| props_obj.and_then(|o| o.get("id")))
        .and_then(Value::as_str);

    let state_value = root_obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    let state_obj = state_value.and_then(Value::as_object);
    let base = if let Some(id) = id {
        DateInputState::named(id)
    } else {
        DateInputState::new()
    };

    let pattern = state_obj
        .and_then(|o| o.get("pattern"))
        .or_else(|| props_obj.and_then(|o| o.get("pattern")))
        .and_then(Value::as_str);

    let mut state = if let Some(pattern) = pattern {
        base.with_pattern(pattern)?
    } else {
        base
    };

    if let Some(v) = root_obj
        .and_then(|o| o.get("focused"))
        .or_else(|| props_obj.and_then(|o| o.get("focused")))
    {
        state.focus().set(bool_from_value(v, "focused")?);
    }

    if let Some(obj) = state_obj {
        apply_date_input_state_object(&mut state, obj)?;
    }

    Ok(state)
}

pub fn render_schema_rat_widget_date_input(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetDateInputState,
) -> Result<()> {
    render_schema_rat_widget_date_input_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_date_input_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetDateInputState,
) -> Result<()> {
    let widget = schema_rat_widget_date_input_from_value(schema_or_props)?;
    StatefulWidget::render(widget, area, buf, state);
    Ok(())
}

pub fn date_input_value_to_json(state: &RatWidgetDateInputState) -> Value {
    match state.value() {
        Ok(value) => Value::String(value.format("%Y-%m-%d").to_string()),
        Err(_) => Value::Null,
    }
}

pub fn set_date_input_value_from_json(
    state: &mut RatWidgetDateInputState,
    value: &Value,
) -> Result<()> {
    // Preserve the native edit cursor when the bound date changes.
    let cursor = state.cursor();
    state.set_value(date_from_value(value, "value")?);
    state.set_cursor(cursor, false);
    Ok(())
}

pub fn apply_date_input_state_from_value(
    state: &mut RatWidgetDateInputState,
    value: &Value,
) -> Result<()> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget DateInput state update must be an object"))?;
    apply_date_input_state_object(state, obj)
}

fn apply_date_input_state_object(
    state: &mut DateInputState,
    obj: &serde_json::Map<String, Value>,
) -> Result<()> {
    if bool_field(obj, "clear")? {
        state.clear();
    }
    if let Some(v) = obj.get("value").or_else(|| obj.get("date")) {
        state.set_value(date_from_value(v, "value")?);
    }
    if let Some(v) = obj.get("invalid") {
        state.set_invalid(bool_from_value(v, "invalid")?);
    }
    if let Some(v) = obj.get("overwrite") {
        state.set_overwrite(bool_from_value(v, "overwrite")?);
    }
    if let Some(v) = obj.get("offset") {
        state.set_offset(upos_from_value(v, "offset")?);
    }
    if let Some(v) = obj.get("cursor") {
        state.set_cursor(upos_from_value(v, "cursor")?, false);
    }
    if let Some(v) = obj.get("focused").or_else(|| obj.get("focus")) {
        state.focus().set(bool_from_value(v, "state.focused")?);
    }
    if bool_field(obj, "select_all")? {
        state.select_all();
    }
    if bool_field(obj, "default_cursor")? {
        state.set_default_cursor();
    }

    Ok(())
}

fn date_from_value(value: &Value, field: &str) -> Result<NaiveDate> {
    match value {
        Value::String(s) => NaiveDate::parse_from_str(s, "%Y-%m-%d")
            .with_context(|| format!("{field} must be a YYYY-MM-DD date")),
        Value::Object(obj) => {
            let year = obj
                .get("year")
                .and_then(Value::as_i64)
                .and_then(|v| i32::try_from(v).ok())
                .ok_or_else(|| anyhow!("{field}.year must be an i32 integer"))?;
            let month = obj
                .get("month")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .ok_or_else(|| anyhow!("{field}.month must be a u32 integer"))?;
            let day = obj
                .get("day")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .ok_or_else(|| anyhow!("{field}.day must be a u32 integer"))?;
            NaiveDate::from_ymd_opt(year, month, day)
                .ok_or_else(|| anyhow!("{field} is not a valid date"))
        }
        _ => bail!("{field} must be a YYYY-MM-DD string or {{year, month, day}} object"),
    }
}

fn bool_field(obj: &serde_json::Map<String, Value>, name: &str) -> Result<bool> {
    obj.get(name)
        .map(|v| bool_from_value(v, name))
        .transpose()
        .map(|v| v.unwrap_or(false))
}

fn bool_from_value(value: &Value, field: &str) -> Result<bool> {
    value
        .as_bool()
        .ok_or_else(|| anyhow!("{field} must be a boolean"))
}

fn upos_from_value(value: &Value, field: &str) -> Result<u32> {
    value
        .as_u64()
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| anyhow!("{field} must be an unsigned integer"))
}

fn value_arg<'a>(call: &'a Value, fallback: &str) -> Result<&'a Value> {
    call.get("value")
        .or_else(|| call.get("arg"))
        .or_else(|| call.get(fallback))
        .ok_or_else(|| anyhow!("call requires value/arg/{fallback}"))
}

fn normalize_name(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, '_' | '-' | ' ' | ':'))
        .flat_map(char::to_lowercase)
        .collect()
}
