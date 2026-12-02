//! Schema builder for `rat_widget::text_input_mask::MaskedInput`.
//!
//! Widget props build `MaskedInput`, while `state` initializes `MaskedInputState`.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::text_input_mask::{MaskedInput, MaskedInputState};
use ratatui::Frame;
use ratatui_core::{buffer::Buffer, layout::Rect, style::Style, widgets::StatefulWidget};
use serde_json::Value;

use crate::builders::{block::schema_block_from_value, style::style_from_value};

pub type RatWidgetTextInputMask = MaskedInput<'static>;
pub type RatWidgetTextInputMaskState = MaskedInputState;

pub fn schema_rat_widget_text_input_mask_from_str(schema: &str) -> Result<RatWidgetTextInputMask> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget MaskedInput schema JSON")?;
    schema_rat_widget_text_input_mask_from_value(&value)
}

pub fn schema_rat_widget_text_input_mask_from_value(
    value: &Value,
) -> Result<RatWidgetTextInputMask> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetTextInputMask" | "rwTextInputMask")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_text_input_mask_from_props(props)
}

pub fn rat_widget_text_input_mask_from_props(props: &Value) -> Result<RatWidgetTextInputMask> {
    let mut widget = MaskedInput::new();
    widget = apply_rat_widget_text_input_mask_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_text_input_mask_props(
    mut widget: RatWidgetTextInputMask,
    props: &Value,
) -> Result<RatWidgetTextInputMask> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget MaskedInput props must be an object"))?;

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
    if let Some(v) = obj.get("cursor_style").or_else(|| obj.get("cursor")) {
        widget = widget.cursor_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("text_style").or_else(|| obj.get("text_styles")) {
        widget = widget.text_style(styles_from_value(v, "text_style")?);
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
            .ok_or_else(|| anyhow!("rat-widget MaskedInput calls must be an array"))?;

        for call in calls {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget MaskedInput call requires method/call"))?;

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
                "cursorstyle" | "cursor" => {
                    widget.cursor_style(style_from_value(value_arg(call, "cursor_style")?)?)
                }
                "textstyle" | "textstyles" => widget.text_style(styles_from_value(
                    value_arg(call, "text_style")?,
                    "text_style",
                )?),
                "textstyleidx" => {
                    let idx = call
                        .get("idx")
                        .or_else(|| call.get("index"))
                        .ok_or_else(|| {
                            anyhow!("MaskedInput text_style_idx call requires idx/index")
                        })?;
                    widget.text_style_idx(
                        usize_from_value(idx, "idx")?,
                        style_from_value(value_arg(call, "style")?)?,
                    )
                }
                "compact" => {
                    widget.compact(bool_from_value(value_arg(call, "compact")?, "compact")?)
                }
                "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
                other => bail!("unknown rat-widget MaskedInput method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_text_input_mask_state_from_value(
    value: &Value,
) -> Result<RatWidgetTextInputMaskState> {
    let root_obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let id = root_obj
        .and_then(|o| o.get("id"))
        .or_else(|| props_obj.and_then(|o| o.get("id")))
        .and_then(Value::as_str);

    let mut state = if let Some(id) = id {
        MaskedInputState::named(id)
    } else {
        MaskedInputState::new()
    };

    let state_value = root_obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));
    let state_obj = state_value.and_then(Value::as_object);

    let mask = state_obj
        .and_then(|o| o.get("mask").or_else(|| o.get("pattern")))
        .or_else(|| props_obj.and_then(|o| o.get("mask").or_else(|| o.get("pattern"))))
        .and_then(Value::as_str);

    if let Some(mask) = mask {
        state.set_mask(mask)?;
    }

    if let Some(obj) = state_obj {
        apply_text_input_mask_state_object(&mut state, obj)?;
    }

    if let Some(v) = root_obj
        .and_then(|o| o.get("focused"))
        .or_else(|| props_obj.and_then(|o| o.get("focused")))
    {
        state.focus.set(bool_from_value(v, "focused")?);
    }

    Ok(state)
}

pub fn render_schema_rat_widget_text_input_mask(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetTextInputMaskState,
) -> Result<()> {
    render_schema_rat_widget_text_input_mask_to_buffer(
        area,
        frame.buffer_mut(),
        schema_or_props,
        state,
    )
}

pub fn render_schema_rat_widget_text_input_mask_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetTextInputMaskState,
) -> Result<()> {
    let widget = schema_rat_widget_text_input_mask_from_value(schema_or_props)?;
    StatefulWidget::render(widget, area, buf, state);
    Ok(())
}

pub fn text_input_mask_value_to_json(state: &RatWidgetTextInputMaskState) -> Value {
    Value::String(state.text().to_string())
}

pub fn set_text_input_mask_value_from_json(
    state: &mut RatWidgetTextInputMaskState,
    value: &Value,
) -> Result<()> {
    state.set_value(string_from_value(value, "value")?);
    Ok(())
}

pub fn apply_text_input_mask_state_from_value(
    state: &mut RatWidgetTextInputMaskState,
    value: &Value,
) -> Result<()> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget MaskedInput state update must be an object"))?;
    apply_text_input_mask_state_object(state, obj)
}

pub fn schema_rat_widget_text_input_mask_width(
    schema_or_props: &Value,
    state: &RatWidgetTextInputMaskState,
) -> Result<u16> {
    let widget = schema_rat_widget_text_input_mask_from_value(schema_or_props)?;
    Ok(widget.width(state))
}

pub fn schema_rat_widget_text_input_mask_height(schema_or_props: &Value) -> Result<u16> {
    let widget = schema_rat_widget_text_input_mask_from_value(schema_or_props)?;
    Ok(widget.height())
}

fn apply_text_input_mask_state_object(
    state: &mut MaskedInputState,
    obj: &serde_json::Map<String, Value>,
) -> Result<()> {
    if bool_field(obj, "clear")? {
        state.clear();
    }
    if let Some(v) = obj.get("mask").or_else(|| obj.get("pattern")) {
        state.set_mask(string_from_value(v, "mask")?)?;
    }
    if let Some(v) = obj.get("value") {
        set_text_input_mask_value_from_json(state, v)?;
    }
    if let Some(v) = obj.get("text") {
        state.set_text(string_from_value(v, "text")?);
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
    if let Some(v) = obj.get("focused") {
        state.focus.set(bool_from_value(v, "focused")?);
    }
    if bool_field(obj, "select_all")? {
        state.select_all();
    }
    if bool_field(obj, "select_current_section")? {
        state.select_current_section();
    }
    if bool_field(obj, "default_cursor")? {
        state.set_default_cursor();
    }

    Ok(())
}

fn styles_from_value(value: &Value, field: &str) -> Result<Vec<Style>> {
    let arr = value
        .as_array()
        .ok_or_else(|| anyhow!("{field} must be an array of Style objects"))?;
    arr.iter().map(style_from_value).collect()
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

fn usize_from_value(value: &Value, field: &str) -> Result<usize> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{field} must be an unsigned integer"))?;
    usize::try_from(n).map_err(|_| anyhow!("{field} is too large for usize"))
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
