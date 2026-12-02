//! Schema builder for `rat_widget::dialog_frame::DialogFrame`.
//!
//! The frame renders first and writes its inner content area into
//! `DialogFrameState::widget_area`, so examples can render nested content there.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::dialog_frame::{DialogFrame, DialogFrameState};
use ratatui::{Frame, widgets::Block};
use ratatui_core::{
    buffer::Buffer,
    layout::{Constraint, Position, Rect, Size},
    widgets::StatefulWidget,
};
use serde_json::Value;

use crate::builders::{
    block::{borrowed_schema_block_from_value, schema_block_from_value},
    style::style_from_value,
};

pub type RatWidgetDialogFrame = DialogFrame<'static>;
pub type RatWidgetDialogFrameState = DialogFrameState;

pub fn schema_rat_widget_dialog_frame_from_str(schema: &str) -> Result<RatWidgetDialogFrame> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget DialogFrame schema JSON")?;
    schema_rat_widget_dialog_frame_from_value(&value)
}

pub fn schema_rat_widget_dialog_frame_from_value(value: &Value) -> Result<RatWidgetDialogFrame> {
    rat_widget_dialog_frame_from_props(schema_props(value))
}

fn schema_props(value: &Value) -> &Value {
    if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetDialogFrame" | "rwDialogFrame")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    }
}

fn borrowed_from_value(value: &Value) -> Result<DialogFrame<'_>> {
    apply_props_with(
        DialogFrame::new(),
        schema_props(value),
        borrowed_schema_block_from_value,
        borrowed_str_from_value,
    )
}

pub fn rat_widget_dialog_frame_from_props(props: &Value) -> Result<RatWidgetDialogFrame> {
    let mut widget = DialogFrame::new();
    widget = apply_rat_widget_dialog_frame_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_dialog_frame_props(
    widget: RatWidgetDialogFrame,
    props: &Value,
) -> Result<RatWidgetDialogFrame> {
    apply_props_with(
        widget,
        props,
        schema_block_from_value,
        static_str_from_value,
    )
}

fn apply_props_with<'a, 'v>(
    mut widget: DialogFrame<'a>,
    props: &'v Value,
    block: impl Fn(&'v Value) -> Result<Block<'a>>,
    symbol: impl Fn(&'v Value, &str) -> Result<&'a str>,
) -> Result<DialogFrame<'a>> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget DialogFrame props must be an object"))?;

    if let Some(v) = obj.get("style") {
        widget = widget.style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("block") {
        widget = widget.block(block(v)?);
    }
    if let Some(v) = obj.get("border_style") {
        widget = widget.border_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("title_style") {
        widget = widget.title_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("ok_text").or_else(|| obj.get("ok")) {
        widget = widget.ok_text(symbol(v, "ok_text")?);
    }
    if let Some(v) = obj.get("cancel_text").or_else(|| obj.get("cancel")) {
        widget = widget.cancel_text(symbol(v, "cancel_text")?);
    }
    if bool_prop(obj, "no_cancel")? {
        widget = widget.no_cancel();
    }

    widget = apply_dialog_layout_props(widget, obj)?;

    if let Some(calls) = obj.get("calls") {
        let calls = calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget DialogFrame calls must be an array"))?;

        for call in calls {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget DialogFrame call requires method/call"))?;

            widget = match normalize_name(method).as_str() {
                "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                "block" => widget.block(block(value_arg(call, "block")?)?),
                "borderstyle" => {
                    widget.border_style(style_from_value(value_arg(call, "border_style")?)?)
                }
                "titlestyle" => {
                    widget.title_style(style_from_value(value_arg(call, "title_style")?)?)
                }
                "oktext" | "ok" => widget.ok_text(symbol(value_arg(call, "ok_text")?, "ok_text")?),
                "canceltext" | "cancel" => {
                    widget.cancel_text(symbol(value_arg(call, "cancel_text")?, "cancel_text")?)
                }
                "nocancel" => widget.no_cancel(),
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
                other => bail!("unknown rat-widget DialogFrame method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_dialog_frame_state_from_value(
    value: &Value,
) -> Result<RatWidgetDialogFrameState> {
    let root_obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let id = root_obj
        .and_then(|o| o.get("id"))
        .or_else(|| props_obj.and_then(|o| o.get("id")))
        .and_then(Value::as_str);

    let mut state = if let Some(id) = id {
        DialogFrameState::named(id)
    } else {
        DialogFrameState::new()
    };

    let state_value = root_obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    if let Some(obj) = state_value.and_then(Value::as_object) {
        if let Some(v) = obj.get("no_cancel") {
            state.no_cancel = bool_from_value(v, "no_cancel")?;
        }
    }

    Ok(state)
}

pub fn render_schema_rat_widget_dialog_frame(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetDialogFrameState,
) -> Result<()> {
    render_schema_rat_widget_dialog_frame_to_buffer(
        area,
        frame.buffer_mut(),
        schema_or_props,
        state,
    )
}

pub fn render_schema_rat_widget_dialog_frame_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetDialogFrameState,
) -> Result<()> {
    let widget = borrowed_from_value(schema_or_props)?;
    StatefulWidget::render(widget, area, buf, state);
    Ok(())
}

pub fn render_schema_rat_widget_dialog_frame_layout_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetDialogFrameState,
) -> Result<Rect> {
    render_schema_rat_widget_dialog_frame_to_buffer(area, buf, schema_or_props, state)?;
    Ok(state.widget_area)
}

fn apply_dialog_layout_props<'a>(
    mut widget: DialogFrame<'a>,
    obj: &serde_json::Map<String, Value>,
) -> Result<DialogFrame<'a>> {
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
                "length" => Ok(Constraint::Length(u16_value(value, field)?)),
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
        other => bail!("unknown {field} constraint `{other}`"),
    }
}

fn position_from_value(value: &Value, field: &str) -> Result<Position> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("{field} must be an object"))?;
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
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("{field} must be an object"))?;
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

fn borrowed_str_from_value<'a>(value: &'a Value, field: &str) -> Result<&'a str> {
    value
        .as_str()
        .ok_or_else(|| anyhow!("{field} must be a string"))
}

fn static_str_from_value(value: &Value, field: &str) -> Result<&'static str> {
    Ok(super::static_text::intern(borrowed_str_from_value(
        value, field,
    )?))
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
