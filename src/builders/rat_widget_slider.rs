//! Schema builder for `rat_widget::slider::Slider`.
//!
//! This adapter exposes the usize slider path, which is the default upstream
//! generic parameter and keeps JSON state round-trippable.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::slider::{Slider, SliderState};
use ratatui::Frame;
use ratatui_core::{
    buffer::Buffer,
    layout::{Direction, Rect},
    widgets::StatefulWidget,
};
use serde_json::{Value, json};

use crate::builders::{
    alignment::alignment_from_value, block::schema_block_from_value, style::style_from_value,
};

pub type RatWidgetSlider = Slider<'static, usize>;
pub type RatWidgetSliderState = SliderState<usize>;

pub fn schema_rat_widget_slider_from_str(schema: &str) -> Result<RatWidgetSlider> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget Slider schema JSON")?;
    schema_rat_widget_slider_from_value(&value)
}

pub fn schema_rat_widget_slider_from_value(value: &Value) -> Result<RatWidgetSlider> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetSlider" | "rwSlider")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_slider_from_props(props)
}

pub fn rat_widget_slider_from_props(props: &Value) -> Result<RatWidgetSlider> {
    let mut widget = Slider::<usize>::new();
    widget = apply_rat_widget_slider_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_slider_props(
    mut widget: RatWidgetSlider,
    props: &Value,
) -> Result<RatWidgetSlider> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Slider props must be an object"))?;

    if let Some(v) = obj.get("direction").or_else(|| obj.get("orientation")) {
        widget = widget.direction(direction_from_value(v)?);
    }
    if let Some(v) = obj.get("range") {
        widget = widget.range(range_from_value(v, "range")?);
    } else if obj.contains_key("min") || obj.contains_key("max") {
        widget = widget.range((usize_from_obj(obj, "min")?, usize_from_obj(obj, "max")?));
    }
    if let Some(v) = obj.get("step") {
        widget = widget.step(usize_from_value(v, "step")?);
    }
    if let Some(v) = obj.get("long_step").or_else(|| obj.get("major_step")) {
        widget = widget.long_step(usize_from_value(v, "long_step")?);
    }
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
    if let Some(v) = obj.get("bounds_style").or_else(|| obj.get("bounds")) {
        widget = widget.bounds_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("knob_style").or_else(|| obj.get("knob")) {
        widget = widget.knob_style(style_from_value(v)?);
    }
    if let Some(v) = obj
        .get("text_align")
        .or_else(|| obj.get("text_alignment"))
        .or_else(|| obj.get("alignment"))
    {
        widget = widget.text_align(alignment_from_value(v)?);
    }
    if let Some(v) = obj.get("lower_bound").or_else(|| obj.get("lower_label")) {
        widget = widget.lower_bound(string_from_value(v, "lower_bound")?);
    }
    if let Some(v) = obj.get("upper_bound").or_else(|| obj.get("upper_label")) {
        widget = widget.upper_bound(string_from_value(v, "upper_bound")?);
    }
    if let Some(v) = obj.get("track_char").or_else(|| obj.get("track")) {
        widget = widget.track_char(string_from_value(v, "track_char")?);
    }
    if let Some(v) = obj.get("horizontal_knob").or_else(|| obj.get("h_knob")) {
        widget = widget.horizontal_knob(string_from_value(v, "horizontal_knob")?);
    }
    if let Some(v) = obj.get("vertical_knob").or_else(|| obj.get("v_knob")) {
        widget = widget.vertical_knob(string_from_value(v, "vertical_knob")?);
    }
    if let Some(v) = obj.get("block") {
        widget = widget.block(schema_block_from_value(v)?);
    }

    if let Some(calls) = obj.get("calls") {
        let calls = calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget Slider calls must be an array"))?;

        for call in calls {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget Slider call requires method/call"))?;

            widget = match normalize_name(method).as_str() {
                "direction" | "orientation" => {
                    widget.direction(direction_from_value(value_arg(call, "direction")?)?)
                }
                "range" => widget.range(range_from_value(value_arg(call, "range")?, "range")?),
                "step" => widget.step(usize_from_value(value_arg(call, "step")?, "step")?),
                "longstep" | "majorstep" => widget.long_step(usize_from_value(
                    value_arg(call, "long_step")?,
                    "long_step",
                )?),
                "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                "focusstyle" | "focusedstyle" | "focus" => {
                    widget.focus_style(style_from_value(value_arg(call, "focus_style")?)?)
                }
                "boundsstyle" | "bounds" => {
                    widget.bounds_style(style_from_value(value_arg(call, "bounds_style")?)?)
                }
                "knobstyle" | "knob" => {
                    widget.knob_style(style_from_value(value_arg(call, "knob_style")?)?)
                }
                "textalign" | "textalignment" | "alignment" => {
                    widget.text_align(alignment_from_value(value_arg(call, "text_align")?)?)
                }
                "lowerbound" | "lowerlabel" => widget.lower_bound(string_from_value(
                    value_arg(call, "lower_bound")?,
                    "lower_bound",
                )?),
                "upperbound" | "upperlabel" => widget.upper_bound(string_from_value(
                    value_arg(call, "upper_bound")?,
                    "upper_bound",
                )?),
                "trackchar" | "track" => widget.track_char(string_from_value(
                    value_arg(call, "track_char")?,
                    "track_char",
                )?),
                "horizontalknob" | "hknob" => widget.horizontal_knob(string_from_value(
                    value_arg(call, "horizontal_knob")?,
                    "horizontal_knob",
                )?),
                "verticalknob" | "vknob" => widget.vertical_knob(string_from_value(
                    value_arg(call, "vertical_knob")?,
                    "vertical_knob",
                )?),
                "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
                other => bail!("unknown rat-widget Slider method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_slider_state_from_value(value: &Value) -> Result<RatWidgetSliderState> {
    let root_obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let id = root_obj
        .and_then(|o| o.get("id"))
        .or_else(|| props_obj.and_then(|o| o.get("id")))
        .and_then(Value::as_str);

    let state_value = root_obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));
    let state_obj = state_value.and_then(Value::as_object);

    let range = state_obj
        .and_then(|o| o.get("range"))
        .or_else(|| props_obj.and_then(|o| o.get("range")))
        .map(|v| range_from_value(v, "state.range"))
        .transpose()?;

    let step = state_obj
        .and_then(|o| o.get("step"))
        .or_else(|| props_obj.and_then(|o| o.get("step")))
        .map(|v| usize_from_value(v, "state.step"))
        .transpose()?;

    let mut state = if let (Some(range), Some(step)) = (range, step) {
        SliderState::<usize>::new_range(range, step)
    } else if let Some(id) = id {
        SliderState::<usize>::named(id)
    } else {
        SliderState::<usize>::new()
    };

    if let Some(obj) = state_obj {
        apply_slider_state_object(&mut state, obj)?;
    }

    if let Some(value) = props_obj.and_then(|o| o.get("value")) {
        state.set_value(usize_from_value(value, "value")?);
    }

    Ok(state)
}

pub fn render_schema_rat_widget_slider(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetSliderState,
) -> Result<()> {
    render_schema_rat_widget_slider_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_slider_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetSliderState,
) -> Result<()> {
    let widget = schema_rat_widget_slider_from_value(schema_or_props)?;
    StatefulWidget::render(
        widget,
        centered_slider_area(schema_or_props, area),
        buf,
        state,
    );
    Ok(())
}

pub fn rat_widget_slider_state_to_json(state: &RatWidgetSliderState) -> Value {
    let range = state.range();
    json!({
        "value": state.value(),
        "range": [range.0, range.1],
        "step": state.step(),
        "long_step": state.long_step(),
    })
}

pub fn rat_widget_slider_value_to_json(state: &RatWidgetSliderState) -> Value {
    json!(state.value())
}

pub fn set_rat_widget_slider_value_from_json(
    state: &mut RatWidgetSliderState,
    value: &Value,
) -> Result<bool> {
    let value = usize_from_value(value, "slider value")?;
    let before = state.value();
    state.set_value(value);
    Ok(before != state.value())
}

pub fn apply_rat_widget_slider_state_from_value(
    state: &mut RatWidgetSliderState,
    value: &Value,
) -> Result<()> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Slider state update must be an object"))?;
    apply_slider_state_object(state, obj)
}

pub fn schema_rat_widget_slider_width(schema_or_props: &Value) -> Result<u16> {
    let widget = schema_rat_widget_slider_from_value(schema_or_props)?;
    Ok(widget.width())
}

pub fn schema_rat_widget_slider_height(schema_or_props: &Value) -> Result<u16> {
    let widget = schema_rat_widget_slider_from_value(schema_or_props)?;
    Ok(widget.height())
}

fn apply_slider_state_object(
    state: &mut RatWidgetSliderState,
    obj: &serde_json::Map<String, Value>,
) -> Result<()> {
    if bool_field(obj, "clear")? {
        state.clear();
    }
    if let Some(v) = obj.get("range") {
        state.set_range(range_from_value(v, "state.range")?);
    }
    if let Some(v) = obj.get("step") {
        state.set_step(usize_from_value(v, "state.step")?);
    }
    if let Some(v) = obj.get("long_step").or_else(|| obj.get("major_step")) {
        state.set_long_step(usize_from_value(v, "state.long_step")?);
    }
    if let Some(v) = obj.get("value") {
        state.set_value(usize_from_value(v, "state.value")?);
    }
    if let Some(v) = obj.get("focused") {
        state.focus.set(bool_from_value(v, "state.focused")?);
    }

    Ok(())
}

fn direction_from_value(value: &Value) -> Result<Direction> {
    let name = value
        .as_str()
        .ok_or_else(|| anyhow!("Slider direction must be a string"))?;

    match normalize_name(name).as_str() {
        "horizontal" | "h" => Ok(Direction::Horizontal),
        "vertical" | "v" => Ok(Direction::Vertical),
        other => bail!("unknown Slider direction `{other}`"),
    }
}

fn centered_slider_area(schema_or_props: &Value, area: Rect) -> Rect {
    if area.height <= 1 || !is_horizontal_slider(schema_or_props) {
        return area;
    }

    let desired_height = if slider_has_block(schema_or_props) {
        3
    } else {
        1
    }
    .min(area.height);
    let y = area.y + area.height.saturating_sub(desired_height) / 2;
    Rect::new(area.x, y, area.width, desired_height)
}

fn is_horizontal_slider(schema_or_props: &Value) -> bool {
    let props = schema_or_props.get("props").unwrap_or(schema_or_props);
    props
        .get("direction")
        .or_else(|| props.get("orientation"))
        .and_then(Value::as_str)
        .map(|value| !value.trim().eq_ignore_ascii_case("vertical"))
        .unwrap_or(true)
}

fn slider_has_block(schema_or_props: &Value) -> bool {
    schema_or_props
        .get("props")
        .unwrap_or(schema_or_props)
        .get("block")
        .is_some()
}

fn range_from_value(value: &Value, label: &str) -> Result<(usize, usize)> {
    let arr = value
        .as_array()
        .ok_or_else(|| anyhow!("{label} must be [min, max]"))?;
    if arr.len() != 2 {
        bail!("{label} must contain exactly two values");
    }
    Ok((
        usize_from_value(&arr[0], "range[0]")?,
        usize_from_value(&arr[1], "range[1]")?,
    ))
}

fn string_from_value(value: &Value, label: &str) -> Result<String> {
    value
        .as_str()
        .map(ToOwned::to_owned)
        .ok_or_else(|| anyhow!("{label} must be a string"))
}

fn usize_from_obj(obj: &serde_json::Map<String, Value>, field: &str) -> Result<usize> {
    let value = obj
        .get(field)
        .ok_or_else(|| anyhow!("Slider `{field}` is required"))?;
    usize_from_value(value, field)
}

fn usize_from_value(value: &Value, label: &str) -> Result<usize> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{label} must be a non-negative integer"))?;
    if n > usize::MAX as u64 {
        bail!("{label} exceeds usize::MAX");
    }
    Ok(n as usize)
}

fn bool_from_value(value: &Value, label: &str) -> Result<bool> {
    value
        .as_bool()
        .ok_or_else(|| anyhow!("{label} must be boolean"))
}

fn bool_field(obj: &serde_json::Map<String, Value>, field: &str) -> Result<bool> {
    obj.get(field)
        .map(|v| bool_from_value(v, field))
        .transpose()
        .map(|v| v.unwrap_or(false))
}

fn value_arg<'a>(call: &'a Value, name: &str) -> Result<&'a Value> {
    call.get(name)
        .or_else(|| call.get("value"))
        .ok_or_else(|| anyhow!("rat-widget Slider `{name}` call requires `{name}` or `value`"))
}

fn normalize_name(name: &str) -> String {
    name.trim()
        .to_ascii_lowercase()
        .replace(['-', '_', ' '], "")
}
