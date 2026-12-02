use anyhow::{Result, bail};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    symbols::bar,
    widgets::{RenderDirection, Sparkline, SparklineBar, Widget},
};
use serde_json::Value;

use crate::builders::block::schema_block_from_value;
use crate::builders::style::style_from_value;

pub fn sparkline_from_schema(schema: &Value) -> Result<Sparkline<'static>> {
    let props = schema.get("props").unwrap_or(schema);
    sparkline_from_props(props)
}

pub fn sparkline_from_str(schema: &str) -> Result<Sparkline<'static>> {
    let value: Value = serde_json::from_str(schema)?;
    sparkline_from_schema(&value)
}

pub fn sparkline_from_props(props: &Value) -> Result<Sparkline<'static>> {
    sparkline_from_props_with(props, static_str)
}

fn sparkline_from_props_with<'a, 'v>(
    props: &'v Value,
    symbol: impl Fn(&'v Value, &str) -> Result<&'a str> + Copy,
) -> Result<Sparkline<'a>> {
    let mut sparkline = Sparkline::default();

    if let Some(v) = props.get("block") {
        sparkline = sparkline.block(schema_block_from_value(v)?);
    }
    if let Some(v) = props.get("style") {
        sparkline = sparkline.style(style_from_value(v)?);
    }
    if let Some(v) = props.get("absent_value_style") {
        sparkline = sparkline.absent_value_style(style_from_value(v)?);
    }
    if let Some(v) = props.get("absent_value_symbol") {
        sparkline = sparkline.absent_value_symbol(string(v, "absent_value_symbol")?.to_owned());
    }
    if let Some(v) = props.get("data") {
        sparkline = sparkline.data(sparkline_bars_from_value(v)?);
    }
    if let Some(v) = props.get("max") {
        sparkline = sparkline.max(u64_value(v, "max")?);
    }
    if let Some(v) = props.get("bar_set") {
        sparkline = sparkline.bar_set(bar_set_from_value_with(v, symbol)?);
    }
    if let Some(v) = props.get("direction") {
        sparkline = sparkline.direction(render_direction_from_value(v)?);
    }

    if let Some(calls) = props.get("calls") {
        for call in array(calls, "calls")? {
            sparkline = apply_sparkline_call_with(sparkline, call, symbol)?;
        }
    }

    Ok(sparkline)
}

pub fn apply_sparkline_call(
    sparkline: Sparkline<'static>,
    call: &Value,
) -> Result<Sparkline<'static>> {
    apply_sparkline_call_with(sparkline, call, static_str)
}

fn apply_sparkline_call_with<'a, 'v>(
    mut sparkline: Sparkline<'a>,
    call: &'v Value,
    symbol: impl Fn(&'v Value, &str) -> Result<&'a str> + Copy,
) -> Result<Sparkline<'a>> {
    let obj = object(call, "sparkline call")?;
    let method = string(required(obj, "method")?, "method")?;
    match method {
        "block" => sparkline = sparkline.block(schema_block_from_value(required(obj, "value")?)?),
        "style" => sparkline = sparkline.style(style_from_value(required(obj, "value")?)?),
        "absent_value_style" => {
            sparkline = sparkline.absent_value_style(style_from_value(required(obj, "value")?)?)
        }
        "absent_value_symbol" => {
            sparkline =
                sparkline.absent_value_symbol(string(required(obj, "value")?, "value")?.to_owned())
        }
        "data" => sparkline = sparkline.data(sparkline_bars_from_value(required(obj, "value")?)?),
        "max" => sparkline = sparkline.max(u64_value(required(obj, "value")?, "value")?),
        "bar_set" => {
            sparkline = sparkline.bar_set(bar_set_from_value_with(required(obj, "value")?, symbol)?)
        }
        "direction" => {
            sparkline = sparkline.direction(render_direction_from_value(required(obj, "value")?)?)
        }
        other => bail!("unknown Sparkline method `{other}`"),
    }
    Ok(sparkline)
}

pub fn render_schema_sparkline_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    props_or_node: &Value,
) -> Result<()> {
    let props = props_or_node.get("props").unwrap_or(props_or_node);
    let sparkline = sparkline_from_props_with(props, string)?;
    Widget::render(sparkline, area, buf);
    Ok(())
}

pub fn render_direction_from_value(value: &Value) -> Result<RenderDirection> {
    let s = string(value, "RenderDirection")?
        .to_ascii_lowercase()
        .replace(['-', ' '], "_");
    match s.as_str() {
        "lefttoright" | "left_to_right" | "ltr" => Ok(RenderDirection::LeftToRight),
        "righttoleft" | "right_to_left" | "rtl" => Ok(RenderDirection::RightToLeft),
        other => bail!("unknown RenderDirection `{other}`"),
    }
}

pub fn sparkline_bars_from_value(value: &Value) -> Result<Vec<SparklineBar>> {
    let arr = array(value, "sparkline data")?;
    arr.iter().map(sparkline_bar_from_value).collect()
}

pub fn sparkline_bar_from_value(value: &Value) -> Result<SparklineBar> {
    if value.is_null() {
        return Ok(SparklineBar::from(None));
    }
    if let Some(n) = value.as_u64() {
        return Ok(SparklineBar::from(n));
    }

    let obj = object(value, "SparklineBar")?;
    let mut bar = if let Some(v) = obj.get("value") {
        if v.is_null() {
            SparklineBar::from(None)
        } else {
            SparklineBar::from(u64_value(v, "value")?)
        }
    } else {
        SparklineBar::default()
    };
    if let Some(v) = obj.get("style") {
        bar = bar.style(Some(style_from_value(v)?));
    }
    if matches!(obj.get("style"), Some(Value::Null)) {
        bar = bar.style(None);
    }
    Ok(bar)
}

pub fn bar_set_from_value(value: &Value) -> Result<bar::Set<'static>> {
    bar_set_from_value_with(value, static_str)
}

fn bar_set_from_value_with<'a, 'v>(
    value: &'v Value,
    symbol: impl Fn(&'v Value, &str) -> Result<&'a str>,
) -> Result<bar::Set<'a>> {
    if let Some(name) = value.as_str() {
        return match name.to_ascii_lowercase().replace(['-', ' '], "_").as_str() {
            "nine_levels" | "nine" | "default" => Ok(bar::NINE_LEVELS),
            "three_levels" | "three" => Ok(bar::THREE_LEVELS),
            other => bail!("unknown bar::Set `{other}`"),
        };
    }
    let obj = object(value, "bar::Set")?;
    Ok(bar::Set {
        full: symbol(required(obj, "full")?, "full")?,
        seven_eighths: symbol(required(obj, "seven_eighths")?, "seven_eighths")?,
        three_quarters: symbol(required(obj, "three_quarters")?, "three_quarters")?,
        five_eighths: symbol(required(obj, "five_eighths")?, "five_eighths")?,
        half: symbol(required(obj, "half")?, "half")?,
        three_eighths: symbol(required(obj, "three_eighths")?, "three_eighths")?,
        one_quarter: symbol(required(obj, "one_quarter")?, "one_quarter")?,
        one_eighth: symbol(required(obj, "one_eighth")?, "one_eighth")?,
        empty: symbol(required(obj, "empty")?, "empty")?,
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
fn u64_value(v: &Value, name: &str) -> Result<u64> {
    v.as_u64()
        .ok_or_else(|| anyhow::anyhow!("{name} must be a non-negative integer"))
}
fn static_str(v: &Value, name: &str) -> Result<&'static str> {
    Ok(super::static_text::intern(string(v, name)?))
}
