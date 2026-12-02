//! Schema builder for `rat_widget::statusline_stacked::StatusLineStacked`.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::statusline_stacked::{SLANT_BL_TR, SLANT_TL_BR, StatusLineStacked};
use ratatui::Frame;
use ratatui_core::{buffer::Buffer, layout::Rect, widgets::Widget};
use serde_json::Value;

use crate::builders::{line::schema_line_from_value, style::style_from_value};

pub type RatWidgetStatusLineStacked = StatusLineStacked<'static>;

pub fn schema_rat_widget_statusline_stacked_from_str(
    schema: &str,
) -> Result<RatWidgetStatusLineStacked> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget StatusLineStacked schema JSON")?;
    schema_rat_widget_statusline_stacked_from_value(&value)
}

pub fn schema_rat_widget_statusline_stacked_from_value(
    value: &Value,
) -> Result<RatWidgetStatusLineStacked> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetStatusLineStacked" | "rwStatusLineStacked")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_statusline_stacked_from_props(props)
}

pub fn rat_widget_statusline_stacked_from_props(
    props: &Value,
) -> Result<RatWidgetStatusLineStacked> {
    let mut widget = StatusLineStacked::new();
    widget = apply_rat_widget_statusline_stacked_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_statusline_stacked_props(
    mut widget: RatWidgetStatusLineStacked,
    props: &Value,
) -> Result<RatWidgetStatusLineStacked> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget StatusLineStacked props must be an object"))?;

    if let Some(v) = obj.get("style") {
        widget = widget.style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("center_margin") {
        widget = widget.center_margin(u16_from_value(v, "center_margin")?);
    }
    if let Some(v) = obj.get("center") {
        widget = widget.center(line_from_value(v)?);
    }
    if let Some(v) = obj.get("start").or_else(|| obj.get("left")) {
        widget = apply_group(widget, v, true)?;
    }
    if let Some(v) = obj.get("end").or_else(|| obj.get("right")) {
        widget = apply_group(widget, v, false)?;
    }

    if let Some(calls) = obj.get("calls") {
        for call in calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget StatusLineStacked calls must be an array"))?
        {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget StatusLineStacked call requires method/call"))?;

            widget = match normalize_name(method).as_str() {
                "new" | "default" => StatusLineStacked::new(),
                "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                "start" => {
                    let text = line_from_value(value_arg(call, "text")?)?;
                    let gap = optional_value_arg(call, "gap")
                        .map(line_from_value)
                        .transpose()?
                        .unwrap_or_default();
                    widget.start(text, gap)
                }
                "startbare" => widget.start_bare(line_from_value(value_arg(call, "text")?)?),
                "centermargin" => widget.center_margin(u16_from_value(
                    value_arg(call, "center_margin")?,
                    "center_margin",
                )?),
                "center" => widget.center(line_from_value(value_arg(call, "center")?)?),
                "end" => {
                    let text = line_from_value(value_arg(call, "text")?)?;
                    let gap = optional_value_arg(call, "gap")
                        .map(line_from_value)
                        .transpose()?
                        .unwrap_or_default();
                    widget.end(text, gap)
                }
                "endbare" => widget.end_bare(line_from_value(value_arg(call, "text")?)?),
                other => bail!("unknown rat-widget StatusLineStacked method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn render_schema_rat_widget_statusline_stacked(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
) -> Result<()> {
    render_schema_rat_widget_statusline_stacked_to_buffer(area, frame.buffer_mut(), schema_or_props)
}

pub fn render_schema_rat_widget_statusline_stacked_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
) -> Result<()> {
    let widget = schema_rat_widget_statusline_stacked_from_value(schema_or_props)?;
    Widget::render(widget, area, buf);
    Ok(())
}

pub fn rat_widget_statusline_stacked_slant_tl_br() -> &'static str {
    SLANT_TL_BR
}

pub fn rat_widget_statusline_stacked_slant_bl_tr() -> &'static str {
    SLANT_BL_TR
}

fn apply_group(
    mut widget: RatWidgetStatusLineStacked,
    value: &Value,
    start: bool,
) -> Result<RatWidgetStatusLineStacked> {
    let arr = value
        .as_array()
        .ok_or_else(|| anyhow!("StatusLineStacked group must be an array"))?;

    for item in arr {
        if let Some(s) = item.as_str() {
            widget = if start {
                widget.start_bare(s.to_owned())
            } else {
                widget.end_bare(s.to_owned())
            };
            continue;
        }

        let obj = item
            .as_object()
            .ok_or_else(|| anyhow!("StatusLineStacked group item must be string or object"))?;
        let text = obj
            .get("text")
            .or_else(|| obj.get("label"))
            .ok_or_else(|| anyhow!("StatusLineStacked group item requires text/label"))?;
        let gap = obj.get("gap");

        widget = match (start, gap) {
            (true, Some(gap)) => widget.start(line_from_value(text)?, line_from_value(gap)?),
            (true, None) => widget.start_bare(line_from_value(text)?),
            (false, Some(gap)) => widget.end(line_from_value(text)?, line_from_value(gap)?),
            (false, None) => widget.end_bare(line_from_value(text)?),
        };
    }

    Ok(widget)
}

fn line_from_value(value: &Value) -> Result<ratatui_core::text::Line<'static>> {
    schema_line_from_value(&expand_statusline_tokens(value))
}

fn expand_statusline_tokens(value: &Value) -> Value {
    match value {
        Value::String(s) => Value::String(
            s.replace("$slant_tl_br", SLANT_TL_BR)
                .replace("$slant_bl_tr", SLANT_BL_TR),
        ),
        Value::Array(arr) => Value::Array(arr.iter().map(expand_statusline_tokens).collect()),
        Value::Object(obj) => Value::Object(
            obj.iter()
                .map(|(key, value)| (key.clone(), expand_statusline_tokens(value)))
                .collect(),
        ),
        _ => value.clone(),
    }
}

fn value_arg<'a>(call: &'a Value, name: &str) -> Result<&'a Value> {
    optional_value_arg(call, name).ok_or_else(|| {
        anyhow!("rat-widget StatusLineStacked `{name}` call requires `{name}` or `value`")
    })
}

fn optional_value_arg<'a>(call: &'a Value, name: &str) -> Option<&'a Value> {
    call.get(name).or_else(|| call.get("value"))
}

fn u16_from_value(value: &Value, field: &str) -> Result<u16> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{field} must be a non-negative integer"))?;
    if n > u16::MAX as u64 {
        bail!("{field} exceeds u16::MAX");
    }
    Ok(n as u16)
}

fn normalize_name(name: &str) -> String {
    name.trim()
        .to_ascii_lowercase()
        .replace(['-', '_', ' '], "")
}
