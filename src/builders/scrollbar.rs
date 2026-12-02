use anyhow::{Result, bail};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    symbols::scrollbar,
    widgets::{ScrollDirection, Scrollbar, ScrollbarOrientation, ScrollbarState, StatefulWidget},
};
use serde_json::Value;

use crate::builders::style::style_from_value;

pub fn scrollbar_from_schema(schema: &Value) -> Result<Scrollbar<'static>> {
    let props = schema.get("props").unwrap_or(schema);
    scrollbar_from_props(props)
}

pub fn scrollbar_from_str(schema: &str) -> Result<Scrollbar<'static>> {
    let value: Value = serde_json::from_str(schema)?;
    scrollbar_from_schema(&value)
}

pub fn scrollbar_from_props(props: &Value) -> Result<Scrollbar<'static>> {
    scrollbar_from_props_with(props, static_str)
}

fn scrollbar_from_props_with<'a, 'v>(
    props: &'v Value,
    symbol: impl Fn(&'v Value, &str) -> Result<&'a str> + Copy,
) -> Result<Scrollbar<'a>> {
    let orientation = scrollbar_orientation_from_value(
        props
            .get("orientation")
            .unwrap_or(&Value::String("vertical_right".into())),
    )?;

    let mut scrollbar = if let Some(v) = props.get("symbols") {
        Scrollbar::new(orientation).symbols(scrollbar_set_from_value_with(v, symbol)?)
    } else if let Some(v) = props.get("orientation_and_symbol") {
        let obj = object(v, "orientation_and_symbol")?;
        let orientation = scrollbar_orientation_from_value(required(obj, "orientation")?)?;
        let symbols = scrollbar_set_from_value_with(required(obj, "symbols")?, symbol)?;
        Scrollbar::new(orientation.clone()).orientation_and_symbol(orientation, symbols)
    } else {
        Scrollbar::new(orientation)
    };

    if let Some(v) = props.get("orientation") {
        scrollbar = scrollbar.orientation(scrollbar_orientation_from_value(v)?);
    }
    if let Some(v) = props.get("thumb_symbol") {
        scrollbar =
            scrollbar.thumb_symbol(optional_symbol(v, "thumb_symbol", symbol)?.unwrap_or(""));
    }
    if let Some(v) = props.get("track_symbol") {
        scrollbar = scrollbar.track_symbol(optional_symbol(v, "track_symbol", symbol)?);
    }
    if let Some(v) = props.get("begin_symbol") {
        scrollbar = scrollbar.begin_symbol(optional_symbol(v, "begin_symbol", symbol)?);
    }
    if let Some(v) = props.get("end_symbol") {
        scrollbar = scrollbar.end_symbol(optional_symbol(v, "end_symbol", symbol)?);
    }
    if let Some(v) = props.get("thumb_style") {
        scrollbar = scrollbar.thumb_style(style_from_value(v)?);
    }
    if let Some(v) = props.get("track_style") {
        scrollbar = scrollbar.track_style(style_from_value(v)?);
    }
    if let Some(v) = props.get("begin_style") {
        scrollbar = scrollbar.begin_style(style_from_value(v)?);
    }
    if let Some(v) = props.get("end_style") {
        scrollbar = scrollbar.end_style(style_from_value(v)?);
    }
    if let Some(v) = props.get("style") {
        scrollbar = scrollbar.style(style_from_value(v)?);
    }

    if let Some(calls) = props.get("calls") {
        for call in array(calls, "calls")? {
            scrollbar = apply_scrollbar_call_with(scrollbar, call, symbol)?;
        }
    }

    Ok(scrollbar)
}

pub fn apply_scrollbar_call(
    scrollbar: Scrollbar<'static>,
    call: &Value,
) -> Result<Scrollbar<'static>> {
    apply_scrollbar_call_with(scrollbar, call, static_str)
}

fn apply_scrollbar_call_with<'a, 'v>(
    mut scrollbar: Scrollbar<'a>,
    call: &'v Value,
    symbol: impl Fn(&'v Value, &str) -> Result<&'a str> + Copy,
) -> Result<Scrollbar<'a>> {
    let obj = object(call, "scrollbar call")?;
    let method = string(required(obj, "method")?, "method")?;
    match method {
        "orientation" => {
            scrollbar =
                scrollbar.orientation(scrollbar_orientation_from_value(required(obj, "value")?)?)
        }
        "orientation_and_symbol" => {
            let orientation = scrollbar_orientation_from_value(required(obj, "orientation")?)?;
            let symbols = scrollbar_set_from_value_with(required(obj, "symbols")?, symbol)?;
            scrollbar = scrollbar.orientation_and_symbol(orientation, symbols);
        }
        "symbols" => {
            scrollbar = scrollbar.symbols(scrollbar_set_from_value_with(
                required(obj, "value")?,
                symbol,
            )?)
        }
        "thumb_symbol" => {
            scrollbar = scrollbar.thumb_symbol(symbol(required(obj, "value")?, "value")?)
        }
        "track_symbol" => {
            scrollbar =
                scrollbar.track_symbol(optional_symbol(required(obj, "value")?, "value", symbol)?)
        }
        "begin_symbol" => {
            scrollbar =
                scrollbar.begin_symbol(optional_symbol(required(obj, "value")?, "value", symbol)?)
        }
        "end_symbol" => {
            scrollbar =
                scrollbar.end_symbol(optional_symbol(required(obj, "value")?, "value", symbol)?)
        }
        "thumb_style" => {
            scrollbar = scrollbar.thumb_style(style_from_value(required(obj, "value")?)?)
        }
        "track_style" => {
            scrollbar = scrollbar.track_style(style_from_value(required(obj, "value")?)?)
        }
        "begin_style" => {
            scrollbar = scrollbar.begin_style(style_from_value(required(obj, "value")?)?)
        }
        "end_style" => scrollbar = scrollbar.end_style(style_from_value(required(obj, "value")?)?),
        "style" => scrollbar = scrollbar.style(style_from_value(required(obj, "value")?)?),
        other => bail!("unknown Scrollbar method `{other}`"),
    }
    Ok(scrollbar)
}

pub fn scrollbar_state_from_schema(schema: &Value) -> Result<ScrollbarState> {
    let props = schema
        .get("state")
        .or_else(|| schema.get("props"))
        .unwrap_or(schema);
    scrollbar_state_from_value(props)
}

pub fn scrollbar_state_from_value(value: &Value) -> Result<ScrollbarState> {
    if value.is_null() {
        return Ok(ScrollbarState::default());
    }
    if let Some(n) = value.as_u64() {
        return Ok(ScrollbarState::new(n as usize));
    }
    let obj = object(value, "ScrollbarState")?;
    let content_length = obj
        .get("content_length")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let mut state = ScrollbarState::new(content_length);
    if let Some(v) = obj.get("position") {
        state = state.position(usize_value(v, "position")?);
    }
    if let Some(v) = obj.get("viewport_content_length") {
        state = state.viewport_content_length(usize_value(v, "viewport_content_length")?);
    }
    if let Some(calls) = obj.get("calls") {
        for call in array(calls, "state.calls")? {
            apply_scrollbar_state_call(&mut state, call)?;
        }
    }
    Ok(state)
}

pub fn apply_scrollbar_state_call(state: &mut ScrollbarState, call: &Value) -> Result<()> {
    let obj = object(call, "ScrollbarState call")?;
    let method = string(required(obj, "method")?, "method")?;
    match method {
        "prev" => state.prev(),
        "next" => state.next(),
        "first" => state.first(),
        "last" => state.last(),
        "scroll" => state.scroll(scroll_direction_from_value(required(obj, "direction")?)?),
        other => bail!("unknown ScrollbarState method `{other}`"),
    }
    Ok(())
}

pub fn render_schema_scrollbar_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    props_or_node: &Value,
    state: &mut ScrollbarState,
) -> Result<()> {
    let props = props_or_node.get("props").unwrap_or(props_or_node);
    let scrollbar = scrollbar_from_props_with(props, string)?;
    StatefulWidget::render(scrollbar, area, buf, state);
    Ok(())
}

pub fn scrollbar_orientation_from_value(value: &Value) -> Result<ScrollbarOrientation> {
    let s = string(value, "ScrollbarOrientation")?
        .to_ascii_lowercase()
        .replace(['-', ' '], "_");
    match s.as_str() {
        "verticalright" | "vertical_right" | "right" | "vr" => {
            Ok(ScrollbarOrientation::VerticalRight)
        }
        "verticalleft" | "vertical_left" | "left" | "vl" => Ok(ScrollbarOrientation::VerticalLeft),
        "horizontalbottom" | "horizontal_bottom" | "bottom" | "hb" => {
            Ok(ScrollbarOrientation::HorizontalBottom)
        }
        "horizontaltop" | "horizontal_top" | "top" | "ht" => {
            Ok(ScrollbarOrientation::HorizontalTop)
        }
        other => bail!("unknown ScrollbarOrientation `{other}`"),
    }
}

pub fn scroll_direction_from_value(value: &Value) -> Result<ScrollDirection> {
    let s = string(value, "ScrollDirection")?.to_ascii_lowercase();
    match s.as_str() {
        "forward" | "next" | "down" | "right" => Ok(ScrollDirection::Forward),
        "backward" | "prev" | "up" | "left" => Ok(ScrollDirection::Backward),
        other => bail!("unknown ScrollDirection `{other}`"),
    }
}

pub fn scrollbar_set_from_value(value: &Value) -> Result<scrollbar::Set<'static>> {
    scrollbar_set_from_value_with(value, static_str)
}

fn scrollbar_set_from_value_with<'a, 'v>(
    value: &'v Value,
    symbol: impl Fn(&'v Value, &str) -> Result<&'a str>,
) -> Result<scrollbar::Set<'a>> {
    if let Some(name) = value.as_str() {
        return match name.to_ascii_lowercase().replace(['-', ' '], "_").as_str() {
            "double_vertical" | "vertical" => Ok(scrollbar::DOUBLE_VERTICAL),
            "double_horizontal" | "horizontal" => Ok(scrollbar::DOUBLE_HORIZONTAL),
            other => bail!("unknown scrollbar symbol set `{other}`"),
        };
    }

    let obj = object(value, "scrollbar::Set")?;
    Ok(scrollbar::Set {
        track: symbol(required(obj, "track")?, "track")?,
        thumb: symbol(required(obj, "thumb")?, "thumb")?,
        begin: symbol(required(obj, "begin")?, "begin")?,
        end: symbol(required(obj, "end")?, "end")?,
    })
}

fn object<'a>(v: &'a Value, name: &str) -> Result<&'a serde_json::Map<String, Value>> {
    v.as_object()
        .ok_or_else(|| anyhow::anyhow!("{name} must be an object"))
}
fn array<'a>(v: &'a Value, name: &str) -> Result<&'a Vec<Value>> {
    v.as_array()
        .ok_or_else(|| anyhow::anyhow!("{name} must be an array"))
}
fn required<'a>(obj: &'a serde_json::Map<String, Value>, key: &str) -> Result<&'a Value> {
    obj.get(key)
        .ok_or_else(|| anyhow::anyhow!("missing `{key}`"))
}
fn string<'a>(v: &'a Value, name: &str) -> Result<&'a str> {
    v.as_str()
        .ok_or_else(|| anyhow::anyhow!("{name} must be a string"))
}
fn usize_value(v: &Value, name: &str) -> Result<usize> {
    v.as_u64()
        .map(|n| n as usize)
        .ok_or_else(|| anyhow::anyhow!("{name} must be a non-negative integer"))
}
fn static_str(v: &Value, name: &str) -> Result<&'static str> {
    Ok(super::static_text::intern(string(v, name)?))
}
fn optional_symbol<'a, 'v>(
    v: &'v Value,
    name: &str,
    symbol: impl Fn(&'v Value, &str) -> Result<&'a str>,
) -> Result<Option<&'a str>> {
    if v.is_null() {
        Ok(None)
    } else {
        Ok(Some(symbol(v, name)?))
    }
}
