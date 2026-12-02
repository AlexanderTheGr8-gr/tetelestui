//! Schema builder for `rat_widget::popup::PopupCore`.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::popup::{Placement, PopupConstraint, PopupCore, PopupCoreState, PopupStyle};
use ratatui::Frame;
use ratatui_core::{
    buffer::Buffer,
    layout::{Alignment, Rect},
    widgets::StatefulWidget,
};
use serde_json::Value;

use crate::builders::alignment::alignment_from_value;

pub type RatWidgetPopup = PopupCore;
pub type RatWidgetPopupState = PopupCoreState;

pub fn schema_rat_widget_popup_from_str(schema: &str) -> Result<RatWidgetPopup> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget PopupCore schema JSON")?;
    schema_rat_widget_popup_from_value(&value)
}

pub fn schema_rat_widget_popup_from_value(value: &Value) -> Result<RatWidgetPopup> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetPopup" | "rwPopup")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_popup_from_props(props)
}

pub fn rat_widget_popup_from_props(props: &Value) -> Result<RatWidgetPopup> {
    let mut widget = PopupCore::new();
    widget = apply_rat_widget_popup_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_popup_props(
    mut widget: RatWidgetPopup,
    props: &Value,
) -> Result<RatWidgetPopup> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Popup props must be an object"))?;

    if let Some(v) = obj.get("constraint") {
        widget = widget.constraint(popup_constraint_from_value(v)?);
    } else if let Some(v) = obj.get("placement") {
        let placement = placement_from_value(v)?;
        let alignment = obj
            .get("alignment")
            .or_else(|| obj.get("align"))
            .map(alignment_from_value)
            .transpose()?
            .unwrap_or(Alignment::Center);
        let relative_to = obj
            .get("relative_to")
            .or_else(|| obj.get("target"))
            .or_else(|| obj.get("area"))
            .map(rect_from_value)
            .transpose()?
            .unwrap_or_default();
        widget = widget.constraint(placement.into_constraint(alignment, relative_to));
    }

    if let Some(v) = obj.get("offset") {
        widget = widget.offset(offset_from_value(v)?);
    }
    if let Some(v) = obj.get("x_offset") {
        widget = widget.x_offset(i16_from_value(v, "x_offset")?);
    }
    if let Some(v) = obj.get("y_offset") {
        widget = widget.y_offset(i16_from_value(v, "y_offset")?);
    }
    if let Some(v) = obj.get("boundary").or_else(|| obj.get("boundary_area")) {
        widget = widget.boundary(rect_from_value(v)?);
    }
    if let Some(v) = obj.get("styles").or_else(|| obj.get("style")) {
        widget = widget.styles(popup_style_from_value(v)?);
    }

    if let Some(calls) = obj.get("calls") {
        let calls = calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget Popup calls must be an array"))?;

        for call in calls {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget Popup call requires method/call"))?;

            widget = match normalize_name(method).as_str() {
                "constraint" => {
                    widget.constraint(popup_constraint_from_value(value_arg(call, "constraint")?)?)
                }
                "placement" => {
                    let alignment = call
                        .get("alignment")
                        .or_else(|| call.get("align"))
                        .map(alignment_from_value)
                        .transpose()?
                        .unwrap_or(Alignment::Center);
                    let relative_to = call
                        .get("relative_to")
                        .or_else(|| call.get("target"))
                        .or_else(|| call.get("area"))
                        .map(rect_from_value)
                        .transpose()?
                        .unwrap_or_default();
                    widget.constraint(
                        placement_from_value(value_arg(call, "placement")?)?
                            .into_constraint(alignment, relative_to),
                    )
                }
                "offset" => widget.offset(offset_from_value(value_arg(call, "offset")?)?),
                "xoffset" => {
                    widget.x_offset(i16_from_value(value_arg(call, "x_offset")?, "x_offset")?)
                }
                "yoffset" => {
                    widget.y_offset(i16_from_value(value_arg(call, "y_offset")?, "y_offset")?)
                }
                "boundary" | "boundaryarea" => {
                    widget.boundary(rect_from_value(value_arg(call, "boundary")?)?)
                }
                "styles" | "style" => {
                    widget.styles(popup_style_from_value(value_arg(call, "styles")?)?)
                }
                other => bail!("unknown rat-widget Popup method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_popup_state_from_value(value: &Value) -> Result<RatWidgetPopupState> {
    let root_obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let mut state = PopupCoreState::default();
    let state_value = root_obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    if let Some(obj) = state_value.and_then(Value::as_object) {
        if let Some(v) = obj.get("active") {
            state.active.set(bool_from_value(v, "state.active")?);
        }
    }

    if let Some(v) = root_obj
        .and_then(|o| o.get("active"))
        .or_else(|| props_obj.and_then(|o| o.get("active")))
    {
        state.active.set(bool_from_value(v, "active")?);
    }

    Ok(state)
}

pub fn render_schema_rat_widget_popup(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetPopupState,
) -> Result<()> {
    render_schema_rat_widget_popup_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_popup_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetPopupState,
) -> Result<()> {
    let widget = schema_rat_widget_popup_from_value(schema_or_props)?;
    StatefulWidget::render(widget, area, buf, state);
    Ok(())
}

pub fn render_schema_rat_widget_popup_layout_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetPopupState,
) -> Result<Rect> {
    render_schema_rat_widget_popup_to_buffer(area, buf, schema_or_props, state)?;
    Ok(state.area)
}

pub fn schema_rat_widget_popup_layout(
    area: Rect,
    buf: &Buffer,
    schema_or_props: &Value,
) -> Result<Rect> {
    let widget = schema_rat_widget_popup_from_value(schema_or_props)?;
    Ok(widget.layout(area, buf))
}

pub fn popup_constraint_from_value(value: &Value) -> Result<PopupConstraint> {
    if value.is_null() {
        return Ok(PopupConstraint::None);
    }
    if let Some(name) = value.as_str() {
        return match normalize_name(name).as_str() {
            "none" => Ok(PopupConstraint::None),
            other => bail!("string PopupConstraint only supports `none`, got `{other}`"),
        };
    }

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("PopupConstraint must be null, string, or object"))?;

    let kind = obj
        .get("kind")
        .or_else(|| obj.get("type"))
        .or_else(|| obj.get("placement"))
        .and_then(Value::as_str)
        .unwrap_or("none");

    if normalize_name(kind) == "position" {
        let x = obj
            .get("x")
            .map(|v| u16_from_value(v, "constraint.x"))
            .transpose()?
            .unwrap_or(0);
        let y = obj
            .get("y")
            .map(|v| u16_from_value(v, "constraint.y"))
            .transpose()?
            .unwrap_or(0);
        return Ok(PopupConstraint::Position(x, y));
    }

    let alignment = obj
        .get("alignment")
        .or_else(|| obj.get("align"))
        .map(alignment_from_value)
        .transpose()?
        .unwrap_or(Alignment::Center);
    let area = obj
        .get("relative_to")
        .or_else(|| obj.get("target"))
        .or_else(|| obj.get("area"))
        .map(rect_from_value)
        .transpose()?
        .unwrap_or_default();

    match normalize_name(kind).as_str() {
        "none" => Ok(PopupConstraint::None),
        "above" => Ok(PopupConstraint::Above(alignment, area)),
        "below" => Ok(PopupConstraint::Below(alignment, area)),
        "left" => Ok(PopupConstraint::Left(alignment, area)),
        "right" => Ok(PopupConstraint::Right(alignment, area)),
        "aboveorbelow" => Ok(PopupConstraint::AboveOrBelow(alignment, area)),
        "beloworabove" => Ok(PopupConstraint::BelowOrAbove(alignment, area)),
        other => bail!("unknown PopupConstraint `{other}`"),
    }
}

pub fn placement_from_value(value: &Value) -> Result<Placement> {
    if value.is_null() {
        return Ok(Placement::None);
    }
    if let Some(name) = value.as_str() {
        return placement_from_name(name);
    }

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("Placement must be null, string, or object"))?;
    let name = obj
        .get("placement")
        .or_else(|| obj.get("kind"))
        .or_else(|| obj.get("type"))
        .or_else(|| obj.get("value"))
        .and_then(Value::as_str)
        .unwrap_or("none");

    if normalize_name(name) == "position" {
        let x = obj
            .get("x")
            .map(|v| u16_from_value(v, "placement.x"))
            .transpose()?
            .unwrap_or(0);
        let y = obj
            .get("y")
            .map(|v| u16_from_value(v, "placement.y"))
            .transpose()?
            .unwrap_or(0);
        return Ok(Placement::Position(x, y));
    }

    placement_from_name(name)
}

pub fn placement_from_name(name: &str) -> Result<Placement> {
    match normalize_name(name).as_str() {
        "none" | "default" => Ok(Placement::None),
        "above" => Ok(Placement::Above),
        "below" => Ok(Placement::Below),
        "left" => Ok(Placement::Left),
        "right" => Ok(Placement::Right),
        "aboveorbelow" => Ok(Placement::AboveOrBelow),
        "beloworabove" => Ok(Placement::BelowOrAbove),
        other => bail!("unknown Placement `{other}`"),
    }
}

pub fn popup_style_from_value(value: &Value) -> Result<PopupStyle> {
    if value.is_null() {
        return Ok(PopupStyle::default());
    }

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("PopupStyle must be an object"))?;
    let mut style = PopupStyle::default();

    if let Some(v) = obj.get("offset") {
        style.offset = Some(offset_from_value(v)?);
    }
    if let Some(v) = obj.get("alignment").or_else(|| obj.get("align")) {
        style.alignment = Some(alignment_from_value(v)?);
    }
    if let Some(v) = obj.get("placement") {
        style.placement = Some(placement_from_value(v)?);
    }

    Ok(style)
}

pub fn rect_from_value(value: &Value) -> Result<Rect> {
    if let Some(arr) = value.as_array() {
        if arr.len() != 4 {
            bail!("Rect array must be [x, y, width, height]");
        }
        return Ok(Rect::new(
            u16_from_value(&arr[0], "rect.x")?,
            u16_from_value(&arr[1], "rect.y")?,
            u16_from_value(&arr[2], "rect.width")?,
            u16_from_value(&arr[3], "rect.height")?,
        ));
    }

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("Rect must be array or object"))?;
    Ok(Rect::new(
        obj.get("x")
            .map(|v| u16_from_value(v, "rect.x"))
            .transpose()?
            .unwrap_or(0),
        obj.get("y")
            .map(|v| u16_from_value(v, "rect.y"))
            .transpose()?
            .unwrap_or(0),
        obj.get("width")
            .or_else(|| obj.get("w"))
            .map(|v| u16_from_value(v, "rect.width"))
            .transpose()?
            .unwrap_or(0),
        obj.get("height")
            .or_else(|| obj.get("h"))
            .map(|v| u16_from_value(v, "rect.height"))
            .transpose()?
            .unwrap_or(0),
    ))
}

fn offset_from_value(value: &Value) -> Result<(i16, i16)> {
    if let Some(arr) = value.as_array() {
        if arr.len() != 2 {
            bail!("offset array must be [x, y]");
        }
        return Ok((
            i16_from_value(&arr[0], "offset.x")?,
            i16_from_value(&arr[1], "offset.y")?,
        ));
    }

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("offset must be array or object"))?;
    Ok((
        obj.get("x")
            .map(|v| i16_from_value(v, "offset.x"))
            .transpose()?
            .unwrap_or(0),
        obj.get("y")
            .map(|v| i16_from_value(v, "offset.y"))
            .transpose()?
            .unwrap_or(0),
    ))
}

fn value_arg<'a>(call: &'a Value, key: &str) -> Result<&'a Value> {
    call.get(key)
        .or_else(|| call.get("value"))
        .or_else(|| call.get("arg"))
        .ok_or_else(|| anyhow!("rat-widget Popup call requires `{key}`/value/arg"))
}

fn bool_from_value(value: &Value, label: &str) -> Result<bool> {
    value
        .as_bool()
        .ok_or_else(|| anyhow!("{label} must be a bool"))
}

fn u16_from_value(value: &Value, label: &str) -> Result<u16> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{label} must be an unsigned integer"))?;
    u16::try_from(n).map_err(|_| anyhow!("{label} is out of u16 range"))
}

fn i16_from_value(value: &Value, label: &str) -> Result<i16> {
    let n = value
        .as_i64()
        .ok_or_else(|| anyhow!("{label} must be an integer"))?;
    i16::try_from(n).map_err(|_| anyhow!("{label} is out of i16 range"))
}

fn normalize_name(value: &str) -> String {
    value
        .trim()
        .to_ascii_lowercase()
        .replace(['-', '_', ' '], "")
}
