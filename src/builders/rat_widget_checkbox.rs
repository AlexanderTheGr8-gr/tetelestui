//! Schema builder for `rat_widget::checkbox::Checkbox`.
//!
//! This adapter mirrors the current rat-widget public builder API. It does not
//! modify rat-widget or impose tetelestui-owned widget semantics.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::checkbox::{Checkbox, CheckboxCheck, CheckboxState};
use ratatui::Frame;
use ratatui_core::{buffer::Buffer, layout::Rect, widgets::StatefulWidget};
use serde_json::Value;

use crate::builders::{
    block::schema_block_from_value, paragraph::text_from_value, span::schema_span_from_value,
    style::style_from_value,
};

pub fn schema_rat_widget_checkbox_from_str(schema: &str) -> Result<Checkbox<'static>> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget Checkbox schema JSON")?;
    schema_rat_widget_checkbox_from_value(&value)
}

pub fn schema_rat_widget_checkbox_from_value(value: &Value) -> Result<Checkbox<'static>> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetCheckbox" | "rwCheckbox")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_checkbox_from_props(props)
}

pub fn rat_widget_checkbox_from_props(props: &Value) -> Result<Checkbox<'static>> {
    let mut widget = Checkbox::new();
    apply_rat_widget_checkbox_props(widget, props)
}

pub fn apply_rat_widget_checkbox_props(
    mut widget: Checkbox<'static>,
    props: &Value,
) -> Result<Checkbox<'static>> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Checkbox props must be an object"))?;

    if let Some(v) = obj
        .get("text")
        .or_else(|| obj.get("label"))
        .or_else(|| obj.get("content"))
    {
        widget = widget.text(text_from_value(v)?);
    }

    if let Some(v) = obj.get("style") {
        widget = widget.style(style_from_value(v)?);
    }

    if let Some(v) = obj.get("focus_style").or_else(|| obj.get("focus")) {
        widget = widget.focus_style(style_from_value(v)?);
    }

    if let Some(v) = obj.get("checked") {
        widget = widget.checked(bool_from_value(v, "checked")?);
    }

    if let Some(v) = obj
        .get("default")
        .or_else(|| obj.get("default_"))
        .or_else(|| obj.get("default_checked"))
    {
        widget = widget.default_(bool_from_value(v, "default")?);
    }

    if let Some(v) = obj.get("block") {
        widget = widget.block(schema_block_from_value(v)?);
    }

    if let Some(v) = obj.get("true_str").or_else(|| obj.get("checked_str")) {
        widget = widget.true_str(schema_span_from_value(v)?);
    }

    if let Some(v) = obj.get("false_str").or_else(|| obj.get("unchecked_str")) {
        widget = widget.false_str(schema_span_from_value(v)?);
    }

    if let Some(v) = obj
        .get("behave_check")
        .or_else(|| obj.get("check_behavior"))
    {
        widget = widget.behave_check(checkbox_check_from_value(v)?);
    }

    if let Some(calls) = obj.get("calls") {
        let calls = calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget Checkbox calls must be an array"))?;

        for call in calls {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget Checkbox call requires method/call"))?;

            widget = match method.to_ascii_lowercase().as_str() {
                "text" | "label" | "content" => {
                    widget.text(text_from_value(value_arg(call, "text")?)?)
                }
                "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                "focus_style" | "focus" => {
                    widget.focus_style(style_from_value(value_arg(call, "focus_style")?)?)
                }
                "checked" => {
                    widget.checked(bool_from_value(value_arg(call, "checked")?, "checked")?)
                }
                "default" | "default_" | "default_checked" => {
                    widget.default_(bool_from_value(value_arg(call, "default")?, "default")?)
                }
                "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
                "true_str" | "checked_str" => {
                    widget.true_str(schema_span_from_value(value_arg(call, "true_str")?)?)
                }
                "false_str" | "unchecked_str" => {
                    widget.false_str(schema_span_from_value(value_arg(call, "false_str")?)?)
                }
                "behave_check" | "check_behavior" => widget
                    .behave_check(checkbox_check_from_value(value_arg(call, "behave_check")?)?),
                other => bail!("unknown rat-widget Checkbox method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_checkbox_state_from_value(value: &Value) -> Result<CheckboxState> {
    let obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let id = obj
        .and_then(|o| o.get("id"))
        .or_else(|| props_obj.and_then(|o| o.get("id")))
        .and_then(Value::as_str);

    let mut state = if let Some(id) = id {
        CheckboxState::named(id)
    } else {
        CheckboxState::new()
    };

    let state_value = obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    if let Some(state_obj) = state_value.and_then(Value::as_object) {
        apply_checkbox_state_object(&mut state, state_obj)?;
    }

    if let Some(v) = obj
        .and_then(|o| o.get("focused"))
        .or_else(|| props_obj.and_then(|o| o.get("focused")))
    {
        state.focus.set(bool_from_value(v, "focused")?);
    }

    if let Some(v) = props_obj.and_then(|o| o.get("checked").or_else(|| o.get("value"))) {
        state.set_checked(bool_from_value(v, "checked")?);
    }

    if let Some(v) = props_obj.and_then(|o| {
        o.get("default")
            .or_else(|| o.get("default_"))
            .or_else(|| o.get("default_checked"))
    }) {
        state.set_default(bool_from_value(v, "default")?);
    }

    Ok(state)
}

pub fn render_schema_rat_widget_checkbox(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut CheckboxState,
) -> Result<()> {
    render_schema_rat_widget_checkbox_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_checkbox_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut CheckboxState,
) -> Result<()> {
    let widget = schema_rat_widget_checkbox_from_value(schema_or_props)?;
    StatefulWidget::render(widget, area, buf, state);
    Ok(())
}

pub fn checkbox_value_to_json(state: &CheckboxState) -> Value {
    Value::Bool(state.value())
}

pub fn set_checkbox_value_from_json(state: &mut CheckboxState, value: &Value) -> Result<bool> {
    Ok(state.set_value(bool_from_value(value, "checkbox value")?))
}

pub fn apply_checkbox_state_from_value(state: &mut CheckboxState, value: &Value) -> Result<()> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Checkbox state update must be an object"))?;
    apply_checkbox_state_object(state, obj)
}

fn apply_checkbox_state_object(
    state: &mut CheckboxState,
    obj: &serde_json::Map<String, Value>,
) -> Result<()> {
    if let Some(v) = obj.get("focused") {
        state.focus.set(bool_from_value(v, "state.focused")?);
    }
    if let Some(v) = obj.get("checked").or_else(|| obj.get("value")) {
        state.set_checked(bool_from_value(v, "state.checked")?);
    }
    if let Some(v) = obj.get("default").or_else(|| obj.get("default_")) {
        state.set_default(bool_from_value(v, "state.default")?);
    }
    Ok(())
}

fn checkbox_check_from_value(value: &Value) -> Result<CheckboxCheck> {
    let text = value
        .as_str()
        .ok_or_else(|| anyhow!("Checkbox behave_check must be a string"))?
        .trim()
        .to_ascii_lowercase()
        .replace('-', "_");

    match text.as_str() {
        "single" | "single_click" | "singleclick" => Ok(CheckboxCheck::SingleClick),
        "double" | "double_click" | "doubleclick" => Ok(CheckboxCheck::DoubleClick),
        other => bail!("unknown CheckboxCheck `{other}`"),
    }
}

fn value_arg<'a>(call: &'a Value, name: &str) -> Result<&'a Value> {
    call.get(name)
        .or_else(|| call.get("value"))
        .ok_or_else(|| anyhow!("rat-widget Checkbox `{name}` call requires `{name}` or `value`"))
}

fn bool_from_value(value: &Value, label: &str) -> Result<bool> {
    value
        .as_bool()
        .ok_or_else(|| anyhow!("{label} must be boolean"))
}
