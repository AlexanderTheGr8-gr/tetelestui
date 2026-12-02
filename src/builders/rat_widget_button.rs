//! Schema builder for `rat_widget::button::Button`.
//!
//! This adapter mirrors the current rat-widget public builder API. It does not
//! modify rat-widget or impose tetelestui-owned widget semantics.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::button::{Button, ButtonState};
use ratatui::Frame;
use ratatui_core::{buffer::Buffer, layout::Rect, widgets::StatefulWidget};
use serde_json::Value;
use std::time::Duration;

use crate::builders::{
    block::schema_block_from_value, paragraph::text_from_value, style::style_from_value,
};

pub fn schema_rat_widget_button_from_str(schema: &str) -> Result<Button<'static>> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget Button schema JSON")?;
    schema_rat_widget_button_from_value(&value)
}

pub fn schema_rat_widget_button_from_value(value: &Value) -> Result<Button<'static>> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetButton" | "rwButton")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_button_from_props(props)
}

pub fn rat_widget_button_from_props(props: &Value) -> Result<Button<'static>> {
    let empty = Value::String(String::new());
    let text_value = props
        .as_object()
        .and_then(|obj| {
            obj.get("text")
                .or_else(|| obj.get("label"))
                .or_else(|| obj.get("content"))
        })
        .unwrap_or(&empty);

    let mut widget = Button::new(text_from_value(text_value)?);
    widget = apply_rat_widget_button_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_button_props(
    mut widget: Button<'static>,
    props: &Value,
) -> Result<Button<'static>> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Button props must be an object"))?;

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

    if let Some(v) = obj.get("armed_style").or_else(|| obj.get("armed")) {
        widget = widget.armed_style(style_from_value(v)?);
    }

    if let Some(v) = obj.get("hover_style").or_else(|| obj.get("hover")) {
        widget = widget.hover_style(style_from_value(v)?);
    }

    if let Some(v) = obj
        .get("armed_delay")
        .or_else(|| obj.get("armed_delay_ms"))
        .or_else(|| obj.get("delay_ms"))
    {
        widget = widget.armed_delay(duration_from_value(v, "armed_delay")?);
    }

    if let Some(v) = obj.get("block") {
        widget = widget.block(schema_block_from_value(v)?);
    }

    if let Some(v) = obj.get("alignment") {
        widget = apply_alignment(widget, v)?;
    }

    if let Some(calls) = obj.get("calls") {
        let calls = calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget Button calls must be an array"))?;

        for call in calls {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget Button call requires method/call"))?;

            widget = match method.to_ascii_lowercase().as_str() {
                "text" | "label" | "content" => {
                    widget.text(text_from_value(value_arg(call, "text")?)?)
                }
                "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                "focus_style" | "focus" => {
                    widget.focus_style(style_from_value(value_arg(call, "focus_style")?)?)
                }
                "armed_style" | "armed" => {
                    widget.armed_style(style_from_value(value_arg(call, "armed_style")?)?)
                }
                "hover_style" | "hover" => {
                    widget.hover_style(style_from_value(value_arg(call, "hover_style")?)?)
                }
                "armed_delay" | "armed_delay_ms" | "delay_ms" => widget.armed_delay(
                    duration_from_value(value_arg(call, "armed_delay")?, "armed_delay")?,
                ),
                "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
                "left_aligned" | "left" => widget.left_aligned(),
                "right_aligned" | "right" => widget.right_aligned(),
                "centered" | "center" => widget,
                "alignment" => apply_alignment(widget, value_arg(call, "alignment")?)?,
                other => bail!("unknown rat-widget Button method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_button_state_from_value(value: &Value) -> Result<ButtonState> {
    let obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let id = obj
        .and_then(|o| o.get("id"))
        .or_else(|| props_obj.and_then(|o| o.get("id")))
        .and_then(Value::as_str);

    let mut state = if let Some(id) = id {
        ButtonState::named(id)
    } else {
        ButtonState::new()
    };

    let state_value = obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    if let Some(state_obj) = state_value.and_then(Value::as_object) {
        if let Some(v) = state_obj.get("focused") {
            state.focus.set(bool_from_value(v, "state.focused")?);
        }
        if let Some(v) = state_obj.get("armed") {
            state.armed = bool_from_value(v, "state.armed")?;
        }
    }

    if let Some(v) = obj
        .and_then(|o| o.get("focused"))
        .or_else(|| props_obj.and_then(|o| o.get("focused")))
    {
        state.focus.set(bool_from_value(v, "focused")?);
    }

    Ok(state)
}

pub fn render_schema_rat_widget_button(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut ButtonState,
) -> Result<()> {
    render_schema_rat_widget_button_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_button_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut ButtonState,
) -> Result<()> {
    let widget = schema_rat_widget_button_from_value(schema_or_props)?;
    StatefulWidget::render(widget, area, buf, state);
    Ok(())
}

fn apply_alignment(widget: Button<'static>, value: &Value) -> Result<Button<'static>> {
    let alignment = value
        .as_str()
        .ok_or_else(|| anyhow!("Button alignment must be a string"))?
        .trim()
        .to_ascii_lowercase()
        .replace('-', "_");

    match alignment.as_str() {
        "left" => Ok(widget.left_aligned()),
        "center" | "centered" => Ok(widget),
        "right" => Ok(widget.right_aligned()),
        other => bail!("unknown Button alignment `{other}`"),
    }
}

fn duration_from_value(value: &Value, label: &str) -> Result<Duration> {
    if let Some(ms) = value.as_u64() {
        return Ok(Duration::from_millis(ms));
    }

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("{label} must be milliseconds or an object"))?;

    let millis = obj
        .get("ms")
        .or_else(|| obj.get("millis"))
        .or_else(|| obj.get("milliseconds"))
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow!("{label} object requires ms/millis/milliseconds"))?;

    Ok(Duration::from_millis(millis))
}

fn value_arg<'a>(call: &'a Value, name: &str) -> Result<&'a Value> {
    call.get(name)
        .or_else(|| call.get("value"))
        .ok_or_else(|| anyhow!("rat-widget Button `{name}` call requires `{name}` or `value`"))
}

fn bool_from_value(value: &Value, label: &str) -> Result<bool> {
    value
        .as_bool()
        .ok_or_else(|| anyhow!("{label} must be boolean"))
}
