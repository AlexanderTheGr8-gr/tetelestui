//! Schema builder for `rat_widget::text_input::TextInput`.
//!
//! Widget props build `TextInput`, while `state` initializes `TextInputState`.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::text_input::{TextInput, TextInputState};
use ratatui::Frame;
use ratatui_core::{buffer::Buffer, layout::Rect, style::Style, widgets::StatefulWidget};
use serde_json::Value;

use crate::builders::{block::schema_block_from_value, style::style_from_value};

pub type RatWidgetTextInput = TextInput<'static>;
pub type RatWidgetTextInputState = TextInputState;

pub fn schema_rat_widget_text_input_from_str(schema: &str) -> Result<RatWidgetTextInput> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget TextInput schema JSON")?;
    schema_rat_widget_text_input_from_value(&value)
}

pub fn schema_rat_widget_text_input_from_value(value: &Value) -> Result<RatWidgetTextInput> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetTextInput" | "rwTextInput")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_text_input_from_props(props)
}

pub fn rat_widget_text_input_from_props(props: &Value) -> Result<RatWidgetTextInput> {
    let mut widget = TextInput::new();
    widget = apply_rat_widget_text_input_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_text_input_props(
    mut widget: RatWidgetTextInput,
    props: &Value,
) -> Result<RatWidgetTextInput> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget TextInput props must be an object"))?;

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
    if let Some(v) = obj.get("block") {
        widget = widget.block(schema_block_from_value(v)?);
    }
    if bool_field(obj, "bidi")? {
        widget = widget.bidi();
    }
    if bool_field(obj, "passwd")? || bool_field(obj, "password")? {
        widget = widget.passwd();
    }

    if let Some(calls) = obj.get("calls") {
        let calls = calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget TextInput calls must be an array"))?;

        for call in calls {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget TextInput call requires method/call"))?;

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
                            anyhow!("TextInput text_style_idx call requires idx/index")
                        })?;
                    widget.text_style_idx(
                        usize_from_value(idx, "idx")?,
                        style_from_value(value_arg(call, "style")?)?,
                    )
                }
                "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
                "bidi" => widget.bidi(),
                "passwd" | "password" => widget.passwd(),
                other => bail!("unknown rat-widget TextInput method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_text_input_state_from_value(value: &Value) -> Result<RatWidgetTextInputState> {
    let root_obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let id = root_obj
        .and_then(|o| o.get("id"))
        .or_else(|| props_obj.and_then(|o| o.get("id")))
        .and_then(Value::as_str);

    let focused = root_obj
        .and_then(|o| o.get("focused"))
        .or_else(|| props_obj.and_then(|o| o.get("focused")))
        .map(|v| bool_from_value(v, "focused"))
        .transpose()?
        .unwrap_or(false);

    let mut state = if let Some(id) = id {
        TextInputState::named(id)
    } else {
        TextInputState::new()
    };
    if focused {
        state.focus.set(true);
    }

    let state_value = root_obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    if let Some(obj) = state_value.and_then(Value::as_object) {
        apply_text_input_state_object(&mut state, obj)?;
    }

    // A resolved binding currently arrives through props in the legacy
    // BindingSet. Hydrate it once into the persistent native state; later
    // phases replace this compatibility path with the registry value adapter.
    if let Some(v) = props_obj.and_then(|o| o.get("value").or_else(|| o.get("text"))) {
        set_text_input_value_from_json(&mut state, v)?;
    }

    Ok(state)
}

pub fn render_schema_rat_widget_text_input(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetTextInputState,
) -> Result<()> {
    render_schema_rat_widget_text_input_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_text_input_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetTextInputState,
) -> Result<()> {
    let widget = schema_rat_widget_text_input_from_value(schema_or_props)?;
    StatefulWidget::render(widget, area, buf, state);
    Ok(())
}

pub fn text_input_value_to_json(state: &RatWidgetTextInputState) -> Value {
    Value::String(state.text().to_string())
}

pub fn set_text_input_value_from_json(
    state: &mut RatWidgetTextInputState,
    value: &Value,
) -> Result<()> {
    state.set_value(string_from_value(value, "value")?);
    Ok(())
}

pub fn apply_text_input_state_from_value(
    state: &mut RatWidgetTextInputState,
    value: &Value,
) -> Result<()> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget TextInput state update must be an object"))?;
    apply_text_input_state_object(state, obj)
}

pub fn schema_rat_widget_text_input_width(schema_or_props: &Value) -> Result<u16> {
    let widget = schema_rat_widget_text_input_from_value(schema_or_props)?;
    Ok(widget.width())
}

pub fn schema_rat_widget_text_input_height(schema_or_props: &Value) -> Result<u16> {
    let widget = schema_rat_widget_text_input_from_value(schema_or_props)?;
    Ok(widget.height())
}

fn apply_text_input_state_object(
    state: &mut TextInputState,
    obj: &serde_json::Map<String, Value>,
) -> Result<()> {
    if bool_field(obj, "clear")? {
        state.clear();
    }
    if let Some(v) = obj.get("value").or_else(|| obj.get("text")) {
        set_text_input_value_from_json(state, v)?;
    }
    if let Some(v) = obj.get("invalid") {
        state.set_invalid(bool_from_value(v, "invalid")?);
    }
    if let Some(v) = obj.get("overwrite") {
        state.set_overwrite(bool_from_value(v, "overwrite")?);
    }
    if let Some(v) = obj.get("show_ctrl") {
        state.set_show_ctrl(bool_from_value(v, "show_ctrl")?);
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
