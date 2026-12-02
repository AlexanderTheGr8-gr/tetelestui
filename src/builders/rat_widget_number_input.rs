//! Schema builder for `rat_widget::number_input::NumberInput`.
//!
//! This mirrors the rat-text number input API re-exported by rat-widget.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::focus::HasFocus;
use rat_widget::number_input::{NumberInput, NumberInputState};
use ratatui::Frame;
use ratatui_core::{buffer::Buffer, layout::Rect, widgets::StatefulWidget};
use serde_json::{Number, Value};

use crate::builders::{block::schema_block_from_value, style::style_from_value};

pub type RatWidgetNumberInput = NumberInput<'static>;
pub type RatWidgetNumberInputState = NumberInputState;

pub fn schema_rat_widget_number_input_from_str(schema: &str) -> Result<RatWidgetNumberInput> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget NumberInput schema JSON")?;
    schema_rat_widget_number_input_from_value(&value)
}

pub fn schema_rat_widget_number_input_from_value(value: &Value) -> Result<RatWidgetNumberInput> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetNumberInput" | "rwNumberInput")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_number_input_from_props(props)
}

pub fn rat_widget_number_input_from_props(props: &Value) -> Result<RatWidgetNumberInput> {
    let mut widget = NumberInput::new();
    widget = apply_rat_widget_number_input_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_number_input_props(
    mut widget: RatWidgetNumberInput,
    props: &Value,
) -> Result<RatWidgetNumberInput> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget NumberInput props must be an object"))?;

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
            .ok_or_else(|| anyhow!("rat-widget NumberInput calls must be an array"))?;

        for call in calls {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget NumberInput call requires method/call"))?;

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
                other => bail!("unknown rat-widget NumberInput method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_number_input_state_from_value(
    value: &Value,
) -> Result<RatWidgetNumberInputState> {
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
        NumberInputState::named(id)
    } else {
        NumberInputState::new()
    };

    let pattern = state_obj
        .and_then(|o| o.get("pattern").or_else(|| o.get("format")))
        .or_else(|| props_obj.and_then(|o| o.get("pattern").or_else(|| o.get("format"))))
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
        apply_number_input_state_object(&mut state, obj)?;
    }

    Ok(state)
}

pub fn render_schema_rat_widget_number_input(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetNumberInputState,
) -> Result<()> {
    render_schema_rat_widget_number_input_to_buffer(
        area,
        frame.buffer_mut(),
        schema_or_props,
        state,
    )
}

pub fn render_schema_rat_widget_number_input_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetNumberInputState,
) -> Result<()> {
    let widget = schema_rat_widget_number_input_from_value(schema_or_props)?;
    StatefulWidget::render(widget, area, buf, state);
    Ok(())
}

pub fn number_input_value_to_json(state: &RatWidgetNumberInputState) -> Value {
    match state.value_opt::<f64>() {
        Ok(Some(value)) => Number::from_f64(value)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        Ok(None) => Value::Null,
        Err(_) => Value::Null,
    }
}

pub fn set_number_input_value_from_json(
    state: &mut RatWidgetNumberInputState,
    value: &Value,
) -> Result<()> {
    if value.is_null() {
        state.clear();
        return Ok(());
    }
    // Preserve the editing position across externally driven binding updates.
    // The upstream set_value routine may otherwise move the cursor to the end.
    let cursor = state.cursor();
    state.set_value(f64_from_value(value, "value")?)?;
    state.set_cursor(cursor, false);
    Ok(())
}

pub fn apply_number_input_state_from_value(
    state: &mut RatWidgetNumberInputState,
    value: &Value,
) -> Result<()> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget NumberInput state update must be an object"))?;
    apply_number_input_state_object(state, obj)
}

pub fn schema_rat_widget_number_input_width(
    schema_or_props: &Value,
    state: &RatWidgetNumberInputState,
) -> Result<u16> {
    let widget = schema_rat_widget_number_input_from_value(schema_or_props)?;
    Ok(widget.width(state))
}

pub fn schema_rat_widget_number_input_height(schema_or_props: &Value) -> Result<u16> {
    let widget = schema_rat_widget_number_input_from_value(schema_or_props)?;
    Ok(widget.height())
}

fn apply_number_input_state_object(
    state: &mut NumberInputState,
    obj: &serde_json::Map<String, Value>,
) -> Result<()> {
    if bool_field(obj, "clear")? {
        state.clear();
    }
    if let Some(v) = obj.get("pattern").or_else(|| obj.get("format")) {
        state.set_format(string_from_value(v, "pattern")?)?;
    }
    if let Some(v) = obj.get("value").or_else(|| obj.get("number")) {
        set_number_input_value_from_json(state, v)?;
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

fn f64_from_value(value: &Value, field: &str) -> Result<f64> {
    if let Some(n) = value.as_f64() {
        return Ok(n);
    }
    if let Some(s) = value.as_str() {
        return s
            .parse::<f64>()
            .with_context(|| format!("{field} must parse as f64"));
    }
    bail!("{field} must be a number or numeric string")
}

fn string_from_value<'a>(value: &'a Value, field: &str) -> Result<&'a str> {
    value
        .as_str()
        .ok_or_else(|| anyhow!("{field} must be a string"))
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
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{field} must be an unsigned integer"))?;
    u32::try_from(n).map_err(|_| anyhow!("{field} is too large for u32"))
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
