//! Schema builder for `rat_widget::msgdialog::MsgDialog`.
//!
//! Widget props build the dialog shell. State carries the title/message/active flag.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::button::ButtonStyle;
use rat_widget::msgdialog::{MsgDialog, MsgDialogState, MsgDialogStyle};
use ratatui::Frame;
use ratatui_core::{
    buffer::Buffer,
    layout::{Constraint, Position, Rect, Size},
    widgets::StatefulWidget,
};
use serde_json::{Value, json};
use std::time::Duration;

use crate::builders::{block::schema_block_from_value, style::style_from_value};

pub type RatWidgetMsgDialog = MsgDialog<'static>;
pub type RatWidgetMsgDialogState = MsgDialogState;

pub fn schema_rat_widget_msgdialog_from_str(schema: &str) -> Result<RatWidgetMsgDialog> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget MsgDialog schema JSON")?;
    schema_rat_widget_msgdialog_from_value(&value)
}

pub fn schema_rat_widget_msgdialog_from_value(value: &Value) -> Result<RatWidgetMsgDialog> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetMsgDialog" | "rwMsgDialog")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_msgdialog_from_props(props)
}

pub fn rat_widget_msgdialog_from_props(props: &Value) -> Result<RatWidgetMsgDialog> {
    let mut widget = MsgDialog::new();
    widget = apply_rat_widget_msgdialog_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_msgdialog_props(
    mut widget: RatWidgetMsgDialog,
    props: &Value,
) -> Result<RatWidgetMsgDialog> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget MsgDialog props must be an object"))?;

    if let Some(v) = obj.get("styles") {
        widget = widget.styles(msgdialog_style_from_value(v)?);
    }
    if let Some(v) = obj.get("style") {
        widget = widget.style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("block") {
        widget = widget.block(schema_block_from_value(v)?);
    }
    if let Some(v) = obj.get("markdown") {
        widget = widget.markdown(bool_from_value(v, "markdown")?);
    }
    if let Some(v) = obj
        .get("markdown_header_1")
        .or_else(|| obj.get("header_1_style"))
    {
        widget = widget.markdown_header_1(style_from_value(v)?);
    }
    if let Some(v) = obj
        .get("markdown_header_n")
        .or_else(|| obj.get("header_n_style"))
    {
        widget = widget.markdown_header_n(style_from_value(v)?);
    }
    if let Some(v) = obj.get("hide_paragraph_focus") {
        widget = widget.hide_paragraph_focus(bool_from_value(v, "hide_paragraph_focus")?);
    }
    if let Some(v) = obj.get("button_style").or_else(|| obj.get("button")) {
        widget = widget.button_style(button_style_from_value(v)?);
    }
    if obj.contains_key("scroll_style") || obj.contains_key("scroll") {
        bail!("MsgDialog scroll_style is not exposed as JSON yet");
    }

    widget = apply_msgdialog_layout_props(widget, obj)?;

    if let Some(calls) = obj.get("calls") {
        for call in calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget MsgDialog calls must be an array"))?
        {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget MsgDialog call requires method/call"))?;

            widget = match normalize_name(method).as_str() {
                "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                "styles" => widget.styles(msgdialog_style_from_value(value_arg(call, "styles")?)?),
                "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
                "markdown" => {
                    widget.markdown(bool_from_value(value_arg(call, "markdown")?, "markdown")?)
                }
                "markdownheader1" | "header1style" => widget
                    .markdown_header_1(style_from_value(value_arg(call, "markdown_header_1")?)?),
                "markdownheadern" | "headernstyle" => widget
                    .markdown_header_n(style_from_value(value_arg(call, "markdown_header_n")?)?),
                "hideparagraphfocus" => widget.hide_paragraph_focus(bool_from_value(
                    value_arg(call, "hide_paragraph_focus")?,
                    "hide_paragraph_focus",
                )?),
                "buttonstyle" | "button" => {
                    widget.button_style(button_style_from_value(value_arg(call, "button_style")?)?)
                }
                "left" => widget.left(constraint_from_value(value_arg(call, "left")?, "left")?),
                "top" => widget.top(constraint_from_value(value_arg(call, "top")?, "top")?),
                "right" => widget.right(constraint_from_value(value_arg(call, "right")?, "right")?),
                "bottom" => {
                    widget.bottom(constraint_from_value(value_arg(call, "bottom")?, "bottom")?)
                }
                "width" => widget.width(constraint_from_value(value_arg(call, "width")?, "width")?),
                "height" => {
                    widget.height(constraint_from_value(value_arg(call, "height")?, "height")?)
                }
                "position" => widget.position(position_from_value(
                    value_arg(call, "position")?,
                    "position",
                )?),
                "size" => widget.size(size_from_value(value_arg(call, "size")?, "size")?),
                "scrollstyle" | "scroll" => {
                    bail!("MsgDialog scroll_style is not exposed as JSON yet")
                }
                other => bail!("unknown rat-widget MsgDialog method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_msgdialog_state_from_value(value: &Value) -> Result<RatWidgetMsgDialogState> {
    let root_obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let state_value = root_obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));
    let state_obj = state_value.and_then(Value::as_object);

    let mut state = MsgDialogState::new();

    if let Some(title) = state_obj
        .and_then(|o| o.get("title"))
        .or_else(|| props_obj.and_then(|o| o.get("title")))
        .and_then(Value::as_str)
    {
        state.title(title.to_string());
    }

    let message = state_obj
        .and_then(message_value)
        .or_else(|| props_obj.and_then(message_value));

    if let Some(v) = message {
        *state.message.borrow_mut() = string_from_message_value(v, "message")?;
    }

    let active = state_obj
        .and_then(|o| {
            o.get("active")
                .or_else(|| o.get("open"))
                .or_else(|| o.get("show"))
        })
        .or_else(|| {
            props_obj.and_then(|o| {
                o.get("active")
                    .or_else(|| o.get("open"))
                    .or_else(|| o.get("show"))
            })
        })
        .map(|v| bool_from_value(v, "active"))
        .transpose()?
        .unwrap_or(message.is_some());

    state.set_active(active);

    if let Some(obj) = state_obj {
        apply_msgdialog_state_object(&mut state, obj)?;
    }

    Ok(state)
}

pub fn render_schema_rat_widget_msgdialog(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetMsgDialogState,
) -> Result<()> {
    render_schema_rat_widget_msgdialog_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_msgdialog_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetMsgDialogState,
) -> Result<()> {
    sync_requested_msgdialog_state(schema_or_props, state)?;
    let widget = schema_rat_widget_msgdialog_from_value(schema_or_props)?;
    StatefulWidget::render(widget, area, buf, state);
    Ok(())
}

/// Apply only externally requested open/close transitions. The upstream
/// paragraph/button/scroll state remains persistent between renders.
pub fn sync_requested_msgdialog_state(
    schema_or_props: &Value,
    state: &mut RatWidgetMsgDialogState,
) -> Result<()> {
    let root_obj = schema_or_props.as_object();
    let props = schema_or_props.get("props").unwrap_or(schema_or_props);
    let props_obj = props.as_object();
    let state_value = root_obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));
    let Some(state_obj) = state_value.and_then(Value::as_object) else {
        return Ok(());
    };
    let Some(requested_active) = state_obj
        .get("active")
        .or_else(|| state_obj.get("open"))
        .or_else(|| state_obj.get("show"))
        .and_then(Value::as_bool)
    else {
        return Ok(());
    };
    if requested_active == state.active() {
        return Ok(());
    }
    if requested_active {
        apply_msgdialog_state_object(state, state_obj)?;
        state.set_active(true);
    } else {
        state.set_active(false);
    }
    Ok(())
}

pub fn rat_widget_msgdialog_active(state: &RatWidgetMsgDialogState) -> bool {
    state.active()
}

pub fn rat_widget_msgdialog_message_to_json(state: &RatWidgetMsgDialogState) -> Value {
    let title = state.message_title.borrow().clone();
    let message = state.message.borrow().clone();

    json!({
        "active": state.active(),
        "title": title,
        "message": message,
    })
}

pub fn apply_msgdialog_state_from_value(
    state: &mut RatWidgetMsgDialogState,
    value: &Value,
) -> Result<()> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget MsgDialog state update must be an object"))?;
    apply_msgdialog_state_object(state, obj)
}

fn apply_msgdialog_state_object(
    state: &mut MsgDialogState,
    obj: &serde_json::Map<String, Value>,
) -> Result<()> {
    if bool_prop(obj, "clear")? {
        state.clear();
    }
    if let Some(v) = obj.get("title") {
        state.title(string_from_value(v, "title")?);
    }
    if let Some(v) = message_value(obj) {
        *state.message.borrow_mut() = string_from_message_value(v, "message")?;
    }
    if let Some(v) = obj.get("append") {
        for part in message_parts(v, "append")? {
            state.append(&part);
        }
    }
    if let Some(v) = obj
        .get("active")
        .or_else(|| obj.get("open"))
        .or_else(|| obj.get("show"))
    {
        state.set_active(bool_from_value(v, "active")?);
    }

    Ok(())
}

fn apply_msgdialog_layout_props(
    mut widget: RatWidgetMsgDialog,
    obj: &serde_json::Map<String, Value>,
) -> Result<RatWidgetMsgDialog> {
    if let Some(v) = obj.get("left") {
        widget = widget.left(constraint_from_value(v, "left")?);
    }
    if let Some(v) = obj.get("top") {
        widget = widget.top(constraint_from_value(v, "top")?);
    }
    if let Some(v) = obj.get("right") {
        widget = widget.right(constraint_from_value(v, "right")?);
    }
    if let Some(v) = obj.get("bottom") {
        widget = widget.bottom(constraint_from_value(v, "bottom")?);
    }
    if let Some(v) = obj.get("width") {
        widget = widget.width(constraint_from_value(v, "width")?);
    }
    if let Some(v) = obj.get("height") {
        widget = widget.height(constraint_from_value(v, "height")?);
    }
    if let Some(v) = obj.get("position") {
        widget = widget.position(position_from_value(v, "position")?);
    }
    if let Some(v) = obj.get("size") {
        widget = widget.size(size_from_value(v, "size")?);
    }
    Ok(widget)
}

fn msgdialog_style_from_value(value: &Value) -> Result<MsgDialogStyle> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("MsgDialog styles must be an object"))?;
    let mut styles = MsgDialogStyle::default();

    if let Some(v) = obj.get("style") {
        styles.style = style_from_value(v)?;
    }
    if let Some(v) = obj.get("block") {
        styles.block = Some(schema_block_from_value(v)?);
    }
    if let Some(v) = obj.get("border_style") {
        styles.border_style = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("title_style") {
        styles.title_style = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("markdown") {
        styles.markdown = Some(bool_from_value(v, "markdown")?);
    }
    if let Some(v) = obj
        .get("markdown_header_1")
        .or_else(|| obj.get("header_1_style"))
    {
        styles.markdown_header_1 = Some(style_from_value(v)?);
    }
    if let Some(v) = obj
        .get("markdown_header_n")
        .or_else(|| obj.get("header_n_style"))
    {
        styles.markdown_header_n = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("hide_paragraph_focus") {
        styles.hide_paragraph_focus = Some(bool_from_value(v, "hide_paragraph_focus")?);
    }
    if let Some(v) = obj.get("button").or_else(|| obj.get("button_style")) {
        styles.button = Some(button_style_from_value(v)?);
    }
    if obj.contains_key("scroll") || obj.contains_key("scroll_style") {
        bail!("MsgDialogStyle scroll is not exposed as JSON yet");
    }

    Ok(styles)
}

fn button_style_from_value(value: &Value) -> Result<ButtonStyle> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("ButtonStyle must be an object"))?;
    let mut style = ButtonStyle::default();

    if let Some(v) = obj.get("style") {
        style.style = style_from_value(v)?;
    }
    if let Some(v) = obj.get("block") {
        style.block = Some(schema_block_from_value(v)?);
    }
    if let Some(v) = obj.get("focus_style").or_else(|| obj.get("focus")) {
        style.focus = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("armed_style").or_else(|| obj.get("armed")) {
        style.armed = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("hover_style").or_else(|| obj.get("hover")) {
        style.hover = Some(style_from_value(v)?);
    }
    if let Some(v) = obj
        .get("armed_delay")
        .or_else(|| obj.get("armed_delay_ms"))
        .or_else(|| obj.get("delay_ms"))
    {
        style.armed_delay = Some(duration_from_value(v, "armed_delay")?);
    }

    Ok(style)
}

fn constraint_from_value(value: &Value, field: &str) -> Result<Constraint> {
    match value {
        Value::Number(_) => Ok(Constraint::Length(u16_from_value(value, field)?)),
        Value::String(s) => constraint_from_str(s, field),
        Value::Object(obj) => {
            let kind = obj
                .get("type")
                .or_else(|| obj.get("kind"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("{field}.type is required"))?;
            let value = obj.get("value").or_else(|| obj.get("n"));
            match normalize_name(kind).as_str() {
                "length" | "len" => Ok(Constraint::Length(u16_value(value, field)?)),
                "min" => Ok(Constraint::Min(u16_value(value, field)?)),
                "max" => Ok(Constraint::Max(u16_value(value, field)?)),
                "percentage" | "percent" => Ok(Constraint::Percentage(u16_value(value, field)?)),
                "fill" => Ok(Constraint::Fill(
                    value
                        .map(|v| u16_from_value(v, field))
                        .transpose()?
                        .unwrap_or(1),
                )),
                "ratio" => {
                    let num = u32::try_from(
                        obj.get("num")
                            .or_else(|| obj.get("numerator"))
                            .and_then(Value::as_u64)
                            .unwrap_or(1),
                    )
                    .with_context(|| format!("{field} ratio component is too large for u32"))?;
                    let den = u32::try_from(
                        obj.get("den")
                            .or_else(|| obj.get("denominator"))
                            .and_then(Value::as_u64)
                            .unwrap_or(1),
                    )
                    .with_context(|| format!("{field} ratio component is too large for u32"))?;
                    Ok(Constraint::Ratio(num, den))
                }
                other => bail!("unknown {field} constraint type `{other}`"),
            }
        }
        _ => bail!("{field} must be a number, string, or object constraint"),
    }
}

fn constraint_from_str(input: &str, field: &str) -> Result<Constraint> {
    let s = input.trim();
    if let Some(percent) = s.strip_suffix('%') {
        return Ok(Constraint::Percentage(percent.trim().parse()?));
    }
    if let Some((num, den)) = s.split_once('/') {
        return Ok(Constraint::Ratio(num.trim().parse()?, den.trim().parse()?));
    }
    if let Some((kind, value)) = s.split_once(':') {
        let value = value.trim();
        return match normalize_name(kind).as_str() {
            "length" | "len" => Ok(Constraint::Length(value.parse()?)),
            "min" => Ok(Constraint::Min(value.parse()?)),
            "max" => Ok(Constraint::Max(value.parse()?)),
            "percentage" | "percent" => Ok(Constraint::Percentage(value.parse()?)),
            "fill" => Ok(Constraint::Fill(value.parse().unwrap_or(1))),
            "ratio" => {
                let (num, den) = value
                    .split_once('/')
                    .ok_or_else(|| anyhow!("{field} ratio must be num/den"))?;
                Ok(Constraint::Ratio(num.trim().parse()?, den.trim().parse()?))
            }
            other => bail!("unknown {field} constraint `{other}`"),
        };
    }

    match normalize_name(s).as_str() {
        "fill" => Ok(Constraint::Fill(1)),
        other => Ok(Constraint::Length(other.parse()?)),
    }
}

fn position_from_value(value: &Value, field: &str) -> Result<Position> {
    if let Some(arr) = value.as_array() {
        if arr.len() == 2 {
            return Ok(Position::new(
                u16_from_value(&arr[0], "position.x")?,
                u16_from_value(&arr[1], "position.y")?,
            ));
        }
    }

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("{field} must be an object or [x, y]"))?;
    Ok(Position::new(
        u16_from_value(
            obj.get("x")
                .ok_or_else(|| anyhow!("{field}.x is required"))?,
            "x",
        )?,
        u16_from_value(
            obj.get("y")
                .ok_or_else(|| anyhow!("{field}.y is required"))?,
            "y",
        )?,
    ))
}

fn size_from_value(value: &Value, field: &str) -> Result<Size> {
    if let Some(arr) = value.as_array() {
        if arr.len() == 2 {
            return Ok(Size::new(
                u16_from_value(&arr[0], "size.width")?,
                u16_from_value(&arr[1], "size.height")?,
            ));
        }
    }

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("{field} must be an object or [width, height]"))?;
    Ok(Size::new(
        u16_from_value(
            obj.get("width")
                .or_else(|| obj.get("w"))
                .ok_or_else(|| anyhow!("{field}.width is required"))?,
            "width",
        )?,
        u16_from_value(
            obj.get("height")
                .or_else(|| obj.get("h"))
                .ok_or_else(|| anyhow!("{field}.height is required"))?,
            "height",
        )?,
    ))
}

fn message_value(obj: &serde_json::Map<String, Value>) -> Option<&Value> {
    obj.get("message")
        .or_else(|| obj.get("msg"))
        .or_else(|| obj.get("text"))
        .or_else(|| obj.get("content"))
}

fn string_from_message_value(value: &Value, field: &str) -> Result<String> {
    Ok(message_parts(value, field)?.join("\n"))
}

fn message_parts(value: &Value, field: &str) -> Result<Vec<String>> {
    match value {
        Value::String(s) => Ok(vec![s.clone()]),
        Value::Array(items) => items.iter().map(|v| string_from_value(v, field)).collect(),
        _ => bail!("{field} must be a string or string array"),
    }
}

fn string_from_value(value: &Value, field: &str) -> Result<String> {
    value
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| anyhow!("{field} must be a string"))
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

fn u16_value(value: Option<&Value>, field: &str) -> Result<u16> {
    u16_from_value(
        value.ok_or_else(|| anyhow!("{field}.value is required"))?,
        field,
    )
}

fn u16_from_value(value: &Value, field: &str) -> Result<u16> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{field} must be an unsigned integer"))?;
    u16::try_from(n).map_err(|_| anyhow!("{field} is too large for u16"))
}

fn bool_prop(obj: &serde_json::Map<String, Value>, name: &str) -> Result<bool> {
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
