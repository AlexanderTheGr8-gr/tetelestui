//! Schema builder for `rat_widget::shadow::Shadow`.
//!
//! Shadow renders style outside a target area. The content widget is still
//! provided/rendered separately by the caller.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::shadow::{Shadow, ShadowDirection};
use ratatui::Frame;
use ratatui_core::{buffer::Buffer, layout::Rect, widgets::StatefulWidget};
use serde_json::Value;

use crate::builders::style::style_from_value;

pub type RatWidgetShadow = Shadow;

pub fn schema_rat_widget_shadow_from_str(schema: &str) -> Result<RatWidgetShadow> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget Shadow schema JSON")?;
    schema_rat_widget_shadow_from_value(&value)
}

pub fn schema_rat_widget_shadow_from_value(value: &Value) -> Result<RatWidgetShadow> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetShadow" | "rwShadow")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_shadow_from_props(props)
}

pub fn rat_widget_shadow_from_props(props: &Value) -> Result<RatWidgetShadow> {
    let mut widget = Shadow::new();
    widget = apply_rat_widget_shadow_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_shadow_props(
    mut widget: RatWidgetShadow,
    props: &Value,
) -> Result<RatWidgetShadow> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Shadow props must be an object"))?;

    if let Some(v) = obj.get("style") {
        widget = widget.style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("direction").or_else(|| obj.get("dir")) {
        widget = widget.direction(shadow_direction_from_value(v)?);
    }

    if let Some(calls) = obj.get("calls") {
        let calls = calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget Shadow calls must be an array"))?;

        for call in calls {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget Shadow call requires method/call"))?;

            widget = match normalize_name(method).as_str() {
                "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                "direction" | "dir" => {
                    widget.direction(shadow_direction_from_value(value_arg(call, "direction")?)?)
                }
                other => bail!("unknown rat-widget Shadow method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn shadow_direction_from_value(value: &Value) -> Result<ShadowDirection> {
    let name = value
        .as_str()
        .ok_or_else(|| anyhow!("Shadow direction must be a string"))?;

    match normalize_name(name).as_str() {
        "bottomright" | "rightbottom" | "br" => Ok(ShadowDirection::BottomRight),
        "bottomleft" | "leftbottom" | "bl" => Ok(ShadowDirection::BottomLeft),
        "topright" | "righttop" | "tr" => Ok(ShadowDirection::TopRight),
        "topleft" | "lefttop" | "tl" => Ok(ShadowDirection::TopLeft),
        other => bail!("unknown ShadowDirection `{other}`"),
    }
}

pub fn render_schema_rat_widget_shadow(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
) -> Result<()> {
    render_schema_rat_widget_shadow_to_buffer(area, frame.buffer_mut(), schema_or_props)
}

pub fn render_schema_rat_widget_shadow_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
) -> Result<()> {
    let widget = schema_rat_widget_shadow_from_value(schema_or_props)?;
    let mut state = ();
    StatefulWidget::render(widget, area, buf, &mut state);
    Ok(())
}

fn value_arg<'a>(call: &'a Value, name: &str) -> Result<&'a Value> {
    call.get(name)
        .or_else(|| call.get("value"))
        .ok_or_else(|| anyhow!("rat-widget Shadow `{name}` call requires `{name}` or `value`"))
}

fn normalize_name(name: &str) -> String {
    name.trim()
        .to_ascii_lowercase()
        .replace(['-', '_', ' '], "")
}
