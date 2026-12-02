//! Schema builder for `rat_widget::paragraph::Paragraph`.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::paragraph::{Paragraph as RatParagraph, ParagraphState, ParagraphStyle};
use ratatui::Frame;
use ratatui_core::{buffer::Buffer, layout::Rect, widgets::StatefulWidget};
use serde_json::Value;

use crate::builders::{
    alignment::alignment_from_value,
    block::schema_block_from_value,
    paragraph::{text_from_value, wrap_from_value},
    style::style_from_value,
};

pub type RatWidgetParagraph = RatParagraph<'static>;
pub type RatWidgetParagraphState = ParagraphState;

pub fn schema_rat_widget_paragraph_from_str(schema: &str) -> Result<RatWidgetParagraph> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget Paragraph schema JSON")?;
    schema_rat_widget_paragraph_from_value(&value)
}

pub fn schema_rat_widget_paragraph_from_value(value: &Value) -> Result<RatWidgetParagraph> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetParagraph" | "rwParagraph")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_paragraph_from_props(props)
}

pub fn rat_widget_paragraph_from_props(props: &Value) -> Result<RatWidgetParagraph> {
    match props {
        Value::Null => Ok(RatParagraph::new("")),
        Value::String(_) | Value::Array(_) => Ok(RatParagraph::new(text_from_value(props)?)),
        Value::Object(obj) => {
            if let Some(calls) = obj.get("calls") {
                return rat_widget_paragraph_from_calls(calls);
            }

            let text_value = obj
                .get("text")
                .or_else(|| obj.get("content"))
                .or_else(|| obj.get("lines"))
                .unwrap_or(&Value::Null);

            let widget = RatParagraph::new(text_from_value(text_value)?);
            apply_rat_widget_paragraph_props(widget, props)
        }
        _ => bail!("rat-widget Paragraph props must be an object, string, or text array"),
    }
}

pub fn apply_rat_widget_paragraph_props(
    mut widget: RatWidgetParagraph,
    props: &Value,
) -> Result<RatWidgetParagraph> {
    if props.is_null() || props.is_string() || props.is_array() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Paragraph props must be an object"))?;

    let mut styles = ParagraphStyle::default();
    let mut use_styles = false;

    if let Some(v) = obj.get("style") {
        styles.style = style_from_value(v)?;
        use_styles = true;
    }
    if let Some(v) = obj.get("block") {
        styles.block = Some(schema_block_from_value(v)?);
        use_styles = true;
    }
    if let Some(v) = obj.get("border_style") {
        styles.border_style = Some(style_from_value(v)?);
        use_styles = true;
    }
    if let Some(v) = obj.get("title_style") {
        styles.title_style = Some(style_from_value(v)?);
        use_styles = true;
    }
    if let Some(v) = obj
        .get("focus_style")
        .or_else(|| obj.get("focused_style"))
        .or_else(|| obj.get("focus"))
    {
        styles.focus = Some(style_from_value(v)?);
        use_styles = true;
    }
    if let Some(v) = obj.get("hide_focus") {
        styles.hide_focus = Some(bool_from_value(v, "hide_focus")?);
        use_styles = true;
    }

    if use_styles {
        widget = widget.styles(styles);
    }

    if let Some(v) = obj.get("wrap") {
        widget = widget.wrap(wrap_from_value(v)?);
    }
    if let Some(v) = obj.get("alignment").or_else(|| obj.get("align")) {
        widget = widget.alignment(alignment_from_value(v)?);
    }
    if let Some(v) = obj.get("text_set").or_else(|| obj.get("set_text")) {
        widget = widget.text(text_from_value(v)?);
    }
    if let Some(v) = obj.get("block_set") {
        widget = widget.block(schema_block_from_value(v)?);
    }

    Ok(widget)
}

pub fn rat_widget_paragraph_state_from_value(value: &Value) -> Result<RatWidgetParagraphState> {
    let root_obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let id = root_obj
        .and_then(|o| o.get("id"))
        .or_else(|| props_obj.and_then(|o| o.get("id")))
        .and_then(Value::as_str);

    let mut state = if let Some(id) = id {
        ParagraphState::named(id)
    } else {
        ParagraphState::new()
    };

    let state_value = root_obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    if let Some(obj) = state_value.and_then(Value::as_object) {
        if let Some(v) = obj
            .get("line_offset")
            .or_else(|| obj.get("y"))
            .or_else(|| obj.get("vertical"))
        {
            state.set_line_offset(usize_from_value(v, "state.line_offset")?);
        }
        if let Some(v) = obj
            .get("col_offset")
            .or_else(|| obj.get("x"))
            .or_else(|| obj.get("horizontal"))
        {
            state.set_col_offset(usize_from_value(v, "state.col_offset")?);
        }
        if let Some(v) = obj.get("focused") {
            state.focus.set(bool_from_value(v, "state.focused")?);
        }
    }

    if let Some(v) = root_obj
        .and_then(|o| o.get("focused"))
        .or_else(|| props_obj.and_then(|o| o.get("focused")))
    {
        state.focus.set(bool_from_value(v, "focused")?);
    }

    Ok(state)
}

pub fn render_schema_rat_widget_paragraph(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetParagraphState,
) -> Result<()> {
    render_schema_rat_widget_paragraph_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_paragraph_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetParagraphState,
) -> Result<()> {
    let widget = schema_rat_widget_paragraph_from_value(schema_or_props)?;
    StatefulWidget::render(widget, area, buf, state);
    Ok(())
}

pub fn schema_rat_widget_paragraph_line_width(schema_or_props: &Value) -> Result<usize> {
    Ok(schema_rat_widget_paragraph_from_value(schema_or_props)?.line_width())
}

pub fn schema_rat_widget_paragraph_line_height(
    schema_or_props: &Value,
    width: u16,
) -> Result<usize> {
    Ok(schema_rat_widget_paragraph_from_value(schema_or_props)?.line_height(width))
}

pub fn rat_widget_paragraph_line_offset(state: &RatWidgetParagraphState) -> usize {
    state.line_offset()
}

pub fn rat_widget_paragraph_col_offset(state: &RatWidgetParagraphState) -> usize {
    state.col_offset()
}

pub fn rat_widget_paragraph_state_to_json(state: &RatWidgetParagraphState) -> Value {
    serde_json::json!({
        "line_offset": state.line_offset(),
        "col_offset": state.col_offset(),
    })
}

pub fn apply_rat_widget_paragraph_state_from_value(
    state: &mut RatWidgetParagraphState,
    value: &Value,
) -> Result<()> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Paragraph state update must be an object"))?;
    if let Some(v) = obj
        .get("line_offset")
        .or_else(|| obj.get("y"))
        .or_else(|| obj.get("vertical"))
    {
        state.set_line_offset(usize_from_value(v, "state.line_offset")?);
    }
    if let Some(v) = obj
        .get("col_offset")
        .or_else(|| obj.get("x"))
        .or_else(|| obj.get("horizontal"))
    {
        state.set_col_offset(usize_from_value(v, "state.col_offset")?);
    }
    if let Some(v) = obj.get("focused") {
        state.focus.set(bool_from_value(v, "state.focused")?);
    }
    Ok(())
}

fn rat_widget_paragraph_from_calls(calls: &Value) -> Result<RatWidgetParagraph> {
    let calls = calls
        .as_array()
        .ok_or_else(|| anyhow!("rat-widget Paragraph calls must be an array"))?;

    let mut widget = RatParagraph::new("");

    for call in calls {
        let method = call
            .get("method")
            .or_else(|| call.get("call"))
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("rat-widget Paragraph call requires method/call"))?;

        widget = match normalize_name(method).as_str() {
            "new" | "text" => widget.text(text_from_value(value_arg(call, "text")?)?),
            "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
            "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
            "focusstyle" | "focusedstyle" | "focus" => {
                widget.focus_style(style_from_value(value_arg(call, "focus_style")?)?)
            }
            "hidefocus" => widget.hide_focus(bool_from_value(
                value_arg(call, "hide_focus")?,
                "hide_focus",
            )?),
            "wrap" => widget.wrap(wrap_from_value(value_arg(call, "wrap")?)?),
            "alignment" | "align" => {
                widget.alignment(alignment_from_value(value_arg(call, "alignment")?)?)
            }
            "leftaligned" => widget.left_aligned(),
            "centered" => widget.centered(),
            "rightaligned" => widget.right_aligned(),
            other => bail!("unknown rat-widget Paragraph method `{other}`"),
        };
    }

    Ok(widget)
}

fn value_arg<'a>(call: &'a Value, key: &str) -> Result<&'a Value> {
    call.get(key)
        .or_else(|| call.get("value"))
        .or_else(|| call.get("arg"))
        .ok_or_else(|| anyhow!("rat-widget Paragraph call requires `{key}`/value/arg"))
}

fn bool_from_value(value: &Value, label: &str) -> Result<bool> {
    value
        .as_bool()
        .ok_or_else(|| anyhow!("{label} must be a bool"))
}

fn usize_from_value(value: &Value, label: &str) -> Result<usize> {
    value
        .as_u64()
        .map(|v| v as usize)
        .ok_or_else(|| anyhow!("{label} must be an unsigned integer"))
}

fn normalize_name(value: &str) -> String {
    value
        .trim()
        .to_ascii_lowercase()
        .replace(['-', '_', ' '], "")
}
