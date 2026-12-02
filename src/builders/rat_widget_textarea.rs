//! Schema builder for `rat_widget::textarea::TextArea`.
//!
//! Widget props build `TextArea`, while `state` initializes `TextAreaState`.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::{
    scrolled::Scroll,
    textarea::{TextArea, TextAreaState, TextWrap},
};
use ratatui::Frame;
use ratatui_core::{buffer::Buffer, layout::Rect, style::Style, widgets::StatefulWidget};
use serde_json::{Value, json};

use crate::builders::{block::schema_block_from_value, style::style_from_value};

pub type RatWidgetTextArea = TextArea<'static>;
pub type RatWidgetTextAreaState = TextAreaState;

pub fn schema_rat_widget_textarea_from_str(schema: &str) -> Result<RatWidgetTextArea> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget TextArea schema JSON")?;
    schema_rat_widget_textarea_from_value(&value)
}

pub fn schema_rat_widget_textarea_from_value(value: &Value) -> Result<RatWidgetTextArea> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetTextArea" | "rwTextArea")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_textarea_from_props(props)
}

pub fn rat_widget_textarea_from_props(props: &Value) -> Result<RatWidgetTextArea> {
    let mut widget = TextArea::new();
    widget = apply_rat_widget_textarea_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_textarea_props(
    mut widget: RatWidgetTextArea,
    props: &Value,
) -> Result<RatWidgetTextArea> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget TextArea props must be an object"))?;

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
    if let Some(v) = obj.get("cursor_style").or_else(|| obj.get("cursor")) {
        widget = widget.cursor_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("text_style").or_else(|| obj.get("text_styles")) {
        widget = widget.text_style(styles_from_value(v, "text_style")?);
    }
    if let Some(v) = obj.get("text_wrap").or_else(|| obj.get("wrap")) {
        widget = widget.text_wrap(text_wrap_from_value(v, "text_wrap")?);
    }
    if let Some(v) = obj
        .get("horizontal_max_offset")
        .or_else(|| obj.get("h_max_offset"))
    {
        widget = widget.set_horizontal_max_offset(u32_from_value(v, "horizontal_max_offset")?);
    }
    if let Some(v) = obj
        .get("horizontal_overscroll")
        .or_else(|| obj.get("h_overscroll"))
    {
        widget = widget.set_horizontal_overscroll(u32_from_value(v, "horizontal_overscroll")?);
    }
    if let Some(v) = obj.get("block") {
        widget = widget.block(schema_block_from_value(v)?);
    }
    if bool_field(obj, "scroll")? {
        widget = widget.scroll(Scroll::default());
    }
    if bool_field(obj, "hscroll")? {
        widget = widget.hscroll(Scroll::default());
    }
    if bool_field(obj, "vscroll")? {
        widget = widget.vscroll(Scroll::default());
    }

    if let Some(calls) = obj.get("calls") {
        let calls = calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget TextArea calls must be an array"))?;

        for call in calls {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget TextArea call requires method/call"))?;

            widget = match normalize_name(method).as_str() {
                "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                "focusstyle" | "focusedstyle" | "focus" => {
                    widget.focus_style(style_from_value(value_arg(call, "focus_style")?)?)
                }
                "selectstyle" | "selectedstyle" | "select" => {
                    widget.select_style(style_from_value(value_arg(call, "select_style")?)?)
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
                            anyhow!("TextArea text_style_idx call requires idx/index")
                        })?;
                    widget.text_style_idx(
                        usize_from_value(idx, "idx")?,
                        style_from_value(value_arg(call, "style")?)?,
                    )
                }
                "textwrap" | "wrap" => widget.text_wrap(text_wrap_from_value(
                    value_arg(call, "text_wrap")?,
                    "text_wrap",
                )?),
                "horizontalmaxoffset" | "hmaxoffset" => {
                    widget.set_horizontal_max_offset(u32_from_value(
                        value_arg(call, "horizontal_max_offset")?,
                        "horizontal_max_offset",
                    )?)
                }
                "horizontaloverscroll" | "hoverscroll" => {
                    widget.set_horizontal_overscroll(u32_from_value(
                        value_arg(call, "horizontal_overscroll")?,
                        "horizontal_overscroll",
                    )?)
                }
                "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
                "scroll" => widget.scroll(Scroll::default()),
                "hscroll" => widget.hscroll(Scroll::default()),
                "vscroll" => widget.vscroll(Scroll::default()),
                other => bail!("unknown rat-widget TextArea method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_textarea_state_from_value(value: &Value) -> Result<RatWidgetTextAreaState> {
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
        TextAreaState::named(id)
    } else {
        TextAreaState::new()
    };
    if focused {
        state.focus.set(true);
    }

    let state_value = root_obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    if let Some(obj) = state_value.and_then(Value::as_object) {
        apply_textarea_state_object(&mut state, obj)?;
    }

    Ok(state)
}

pub fn render_schema_rat_widget_textarea(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetTextAreaState,
) -> Result<()> {
    render_schema_rat_widget_textarea_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_textarea_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetTextAreaState,
) -> Result<()> {
    let widget = schema_rat_widget_textarea_from_value(schema_or_props)?;
    StatefulWidget::render(widget, area, buf, state);
    Ok(())
}

pub fn textarea_value_to_json(state: &RatWidgetTextAreaState) -> Value {
    Value::String(state.text())
}

pub fn textarea_state_to_json(state: &RatWidgetTextAreaState) -> Value {
    let (horizontal_offset, vertical_offset) = state.offset();
    json!({
        "value": state.text(),
        "offset": {
            "horizontal": horizontal_offset,
            "vertical": vertical_offset
        },
        "cursor": format!("{:?}", state.cursor()),
        "lines": state.len_lines(),
        "bytes": state.len_bytes(),
        "text_wrap": text_wrap_to_json(state.text_wrap()),
        "tab_width": state.tab_width(),
        "expand_tabs": state.expand_tabs(),
        "show_ctrl": state.show_ctrl(),
        "wrap_ctrl": state.wrap_ctrl(),
    })
}

pub fn set_textarea_value_from_json(
    state: &mut RatWidgetTextAreaState,
    value: &Value,
) -> Result<()> {
    state.set_text(string_from_value(value, "value")?);
    Ok(())
}

pub fn apply_textarea_state_from_value(
    state: &mut RatWidgetTextAreaState,
    value: &Value,
) -> Result<()> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget TextArea state update must be an object"))?;
    apply_textarea_state_object(state, obj)
}

pub fn schema_rat_widget_textarea_width(schema_or_props: &Value) -> Result<u16> {
    let widget = schema_rat_widget_textarea_from_value(schema_or_props)?;
    Ok(widget.width())
}

pub fn schema_rat_widget_textarea_height(schema_or_props: &Value) -> Result<u16> {
    let widget = schema_rat_widget_textarea_from_value(schema_or_props)?;
    Ok(widget.height())
}

fn apply_textarea_state_object(
    state: &mut TextAreaState,
    obj: &serde_json::Map<String, Value>,
) -> Result<()> {
    if bool_field(obj, "clear")? {
        state.clear();
    }
    if let Some(v) = obj.get("value").or_else(|| obj.get("text")) {
        set_textarea_value_from_json(state, v)?;
    }
    if let Some(v) = obj.get("focused") {
        state.focus.set(bool_from_value(v, "focused")?);
    }
    if let Some(v) = obj.get("newline").or_else(|| obj.get("line_ending")) {
        state.set_newline(string_from_value(v, "newline")?);
    }
    if let Some(v) = obj.get("auto_indent") {
        state.set_auto_indent(bool_from_value(v, "auto_indent")?);
    }
    if let Some(v) = obj.get("auto_quote") {
        state.set_auto_quote(bool_from_value(v, "auto_quote")?);
    }
    if let Some(v) = obj.get("tab_width") {
        state.set_tab_width(u32_from_value(v, "tab_width")?);
    }
    if let Some(v) = obj.get("expand_tabs") {
        state.set_expand_tabs(bool_from_value(v, "expand_tabs")?);
    }
    if let Some(v) = obj.get("show_ctrl") {
        state.set_show_ctrl(bool_from_value(v, "show_ctrl")?);
    }
    if let Some(v) = obj.get("wrap_ctrl") {
        state.set_wrap_ctrl(bool_from_value(v, "wrap_ctrl")?);
    }
    if let Some(v) = obj.get("text_wrap").or_else(|| obj.get("wrap")) {
        state.set_text_wrap(text_wrap_from_value(v, "text_wrap")?);
    }
    if let Some(v) = obj.get("offset") {
        let (x, y) = pair_from_value(v, "offset")?;
        state.set_offset((x as u32, y as u32));
    }
    if let Some(v) = obj
        .get("horizontal_offset")
        .or_else(|| obj.get("x_offset"))
        .or_else(|| obj.get("x"))
    {
        state.set_horizontal_offset(usize_from_value(v, "horizontal_offset")? as u32);
    }
    if let Some(v) = obj
        .get("vertical_offset")
        .or_else(|| obj.get("y_offset"))
        .or_else(|| obj.get("y"))
    {
        state.set_vertical_offset(usize_from_value(v, "vertical_offset")? as u32);
    }
    if let Some(v) = obj.get("sub_row_offset") {
        state.set_sub_row_offset(usize_from_value(v, "sub_row_offset")? as u32);
    }
    if let Some(v) = obj.get("cursor") {
        let (x, y) = pair_from_value(v, "cursor")?;
        state.set_cursor((x as u32, y as u32), false);
    }
    if bool_field(obj, "select_all")? {
        state.select_all();
    }

    Ok(())
}

fn text_wrap_from_value(value: &Value, field: &str) -> Result<TextWrap> {
    if let Some(s) = value.as_str() {
        return match normalize_name(s).as_str() {
            "shift" | "none" | "off" => Ok(TextWrap::Shift),
            "hard" => Ok(TextWrap::Hard),
            "word" => Ok(TextWrap::Word(8)),
            other => bail!("{field} has unknown mode `{other}`"),
        };
    }

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("{field} must be a string or object"))?;
    let mode = obj
        .get("mode")
        .or_else(|| obj.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("shift");

    match normalize_name(mode).as_str() {
        "shift" | "none" | "off" => Ok(TextWrap::Shift),
        "hard" => Ok(TextWrap::Hard),
        "word" => Ok(TextWrap::Word(
            obj.get("width")
                .or_else(|| obj.get("break_width"))
                .or_else(|| obj.get("region"))
                .map(|v| u16_from_value(v, "word.width"))
                .transpose()?
                .unwrap_or(8),
        )),
        other => bail!("{field}.mode has unknown mode `{other}`"),
    }
}

fn text_wrap_to_json(wrap: TextWrap) -> Value {
    match wrap {
        TextWrap::Shift => Value::String("shift".to_string()),
        TextWrap::Hard => Value::String("hard".to_string()),
        TextWrap::Word(width) => json!({ "mode": "word", "width": width }),
        _ => Value::String("unknown".to_string()),
    }
}

fn styles_from_value(value: &Value, field: &str) -> Result<Vec<Style>> {
    let arr = value
        .as_array()
        .ok_or_else(|| anyhow!("{field} must be an array of Style objects"))?;
    arr.iter().map(style_from_value).collect()
}

fn pair_from_value(value: &Value, field: &str) -> Result<(usize, usize)> {
    if let Some(arr) = value.as_array() {
        if arr.len() != 2 {
            bail!("{field} array must contain [x, y]");
        }
        return Ok((
            usize_from_value(&arr[0], field)?,
            usize_from_value(&arr[1], field)?,
        ));
    }

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("{field} must be [x, y] or an object"))?;
    let x = obj
        .get("x")
        .or_else(|| obj.get("col"))
        .or_else(|| obj.get("column"))
        .or_else(|| obj.get("horizontal"))
        .ok_or_else(|| anyhow!("{field}.x is required"))?;
    let y = obj
        .get("y")
        .or_else(|| obj.get("row"))
        .or_else(|| obj.get("line"))
        .or_else(|| obj.get("vertical"))
        .ok_or_else(|| anyhow!("{field}.y is required"))?;
    Ok((usize_from_value(x, "x")?, usize_from_value(y, "y")?))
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

fn u16_from_value(value: &Value, field: &str) -> Result<u16> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{field} must be an unsigned integer"))?;
    u16::try_from(n).map_err(|_| anyhow!("{field} is too large for u16"))
}

fn u32_from_value(value: &Value, field: &str) -> Result<u32> {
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
