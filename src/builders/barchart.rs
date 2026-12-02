//! Schema builder for `ratatui::widgets::BarChart`, plus `Bar` and `BarGroup`.
//!
//! This adapter keeps the original Ratatui widgets untouched. It maps JSON keys
//! to normal public builder calls.

use anyhow::{Context, Result, anyhow, bail};
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Direction, Rect};
use ratatui::symbols::bar;
use ratatui::widgets::{Bar, BarChart, BarGroup, Widget};
use serde_json::Value;

use super::block::schema_block_from_value;
use super::line::schema_line_from_value;
use super::style::style_from_value;

pub fn schema_barchart_from_str(schema: &str) -> Result<BarChart<'static>> {
    let value: Value = serde_json::from_str(schema).context("invalid BarChart schema JSON")?;
    schema_barchart_from_value(&value)
}

pub fn schema_barchart_from_value(value: &Value) -> Result<BarChart<'static>> {
    barchart_from_value_with(value, static_str)
}

fn barchart_from_value_with<'a, 'v>(
    value: &'v Value,
    symbol: impl Fn(&'v Value, &str) -> Result<&'a str> + Copy,
) -> Result<BarChart<'a>> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatatuiBarChart" | "rBarChart")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    barchart_from_props_with(props, symbol)
}

pub fn barchart_from_props(props: &Value) -> Result<BarChart<'static>> {
    barchart_from_props_with(props, static_str)
}

fn barchart_from_props_with<'a, 'v>(
    props: &'v Value,
    symbol: impl Fn(&'v Value, &str) -> Result<&'a str> + Copy,
) -> Result<BarChart<'a>> {
    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("BarChart props must be an object"))?;

    let data = obj
        .get("data")
        .or_else(|| obj.get("groups"))
        .or_else(|| obj.get("bars"));

    let constructor = obj
        .get("constructor")
        .and_then(Value::as_str)
        .unwrap_or("default");

    let mut chart: BarChart<'a> = match constructor {
        "default" => BarChart::default(),
        "new" | "vertical" => {
            let bars: Vec<Bar<'a>> = bars_or_groups_as_bars(data)?;
            BarChart::new(bars)
        }
        "horizontal" => {
            let bars: Vec<Bar<'a>> = bars_or_groups_as_bars(data)?;
            BarChart::horizontal(bars)
        }
        "grouped" => {
            let groups: Vec<BarGroup<'a>> = groups_from_json(data.unwrap_or(&Value::Null))?;
            BarChart::grouped(groups)
        }
        other => bail!("unknown BarChart constructor `{other}`"),
    };

    if constructor == "default" {
        if let Some(v) = data {
            for group in groups_from_json(v)? {
                let group: BarGroup<'a> = group;
                chart = chart.data(group);
            }
        }
    }

    if let Some(v) = obj.get("block") {
        chart = chart.block(schema_block_from_value(v)?);
    }
    if let Some(v) = obj.get("max") {
        chart = chart.max(u64_from_value(v, "max")?);
    }
    if let Some(v) = obj.get("bar_style") {
        chart = chart.bar_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("bar_width") {
        chart = chart.bar_width(u16_from_value(v, "bar_width")?);
    }
    if let Some(v) = obj.get("bar_gap") {
        chart = chart.bar_gap(u16_from_value(v, "bar_gap")?);
    }
    if let Some(v) = obj.get("bar_set") {
        chart = chart.bar_set(bar_set_from_value(v, symbol)?);
    }
    if let Some(v) = obj.get("value_style") {
        chart = chart.value_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("label_style") {
        chart = chart.label_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("group_gap") {
        chart = chart.group_gap(u16_from_value(v, "group_gap")?);
    }
    if let Some(v) = obj.get("style") {
        chart = chart.style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("direction") {
        chart = chart.direction(direction_from_value(v)?);
    }

    // Direct call list for schema users who prefer Rust-like order.
    if let Some(calls) = obj.get("calls") {
        chart = apply_barchart_calls(chart, calls, symbol)?;
    }

    Ok(chart)
}

pub fn render_schema_barchart(
    frame: &mut Frame<'_>,
    area: Rect,
    props_or_node: &Value,
) -> Result<()> {
    let chart = barchart_from_value_with(props_or_node, borrowed_str)?;
    frame.render_widget(chart, area);
    Ok(())
}

pub fn render_schema_barchart_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    props_or_node: &Value,
) -> Result<()> {
    let chart = barchart_from_value_with(props_or_node, borrowed_str)?;
    Widget::render(chart, area, buf);
    Ok(())
}

pub fn bar_from_schema(value: &Value) -> Result<Bar<'static>> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("Bar schema must be an object"))?;

    let value_num = obj
        .get("value")
        .map(|v| u64_from_value(v, "value"))
        .transpose()?
        .unwrap_or(0);

    let mut bar = if let Some(label) = obj.get("label") {
        Bar::with_label(schema_line_from_value(label)?, value_num)
    } else {
        Bar::new(value_num)
    };

    if let Some(v) = obj.get("value") {
        bar = bar.value(u64_from_value(v, "value")?);
    }
    if let Some(v) = obj.get("label") {
        bar = bar.label(schema_line_from_value(v)?);
    }
    if let Some(v) = obj.get("style") {
        bar = bar.style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("value_style") {
        bar = bar.value_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("text_value") {
        bar = bar.text_value(string_from_value(v, "text_value")?);
    }

    if let Some(calls) = obj.get("calls") {
        bar = apply_bar_calls(bar, calls)?;
    }

    Ok(bar)
}

pub fn bargroup_from_schema(value: &Value) -> Result<BarGroup<'static>> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("BarGroup schema must be an object"))?;

    let bars = obj
        .get("bars")
        .map(bars_from_json)
        .transpose()?
        .unwrap_or_default();

    let mut group = if let Some(label) = obj.get("label") {
        BarGroup::with_label(schema_line_from_value(label)?, bars)
    } else {
        BarGroup::new(bars)
    };

    if let Some(label) = obj.get("label") {
        group = group.label(schema_line_from_value(label)?);
    }
    if let Some(bars) = obj.get("bars") {
        let bars = bars_from_json(bars)?;
        group = group.bars(&bars);
    }

    Ok(group)
}

fn apply_barchart_calls<'a, 'v>(
    mut chart: BarChart<'a>,
    calls: &'v Value,
    symbol: impl Fn(&'v Value, &str) -> Result<&'a str> + Copy,
) -> Result<BarChart<'a>> {
    let calls = calls
        .as_array()
        .ok_or_else(|| anyhow!("BarChart calls must be an array"))?;
    for call in calls {
        let obj = call
            .as_object()
            .ok_or_else(|| anyhow!("BarChart call must be an object"))?;
        let method = obj
            .get("method")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("BarChart call missing method"))?;
        match method {
            "data" => {
                let group: BarGroup<'a> = bargroup_from_schema(call_value(obj, "data")?)?;
                chart = chart.data(group);
            }
            "block" => chart = chart.block(schema_block_from_value(call_value(obj, "block")?)?),
            "max" => chart = chart.max(u64_from_value(call_value(obj, "max")?, "max")?),
            "bar_style" => chart = chart.bar_style(style_from_value(call_value(obj, "style")?)?),
            "bar_width" => {
                chart = chart.bar_width(u16_from_value(call_value(obj, "width")?, "width")?)
            }
            "bar_gap" => chart = chart.bar_gap(u16_from_value(call_value(obj, "gap")?, "gap")?),
            "bar_set" => {
                chart = chart.bar_set(bar_set_from_value(call_value(obj, "bar_set")?, symbol)?)
            }
            "value_style" => {
                chart = chart.value_style(style_from_value(call_value(obj, "style")?)?)
            }
            "label_style" => {
                chart = chart.label_style(style_from_value(call_value(obj, "style")?)?)
            }
            "group_gap" => chart = chart.group_gap(u16_from_value(call_value(obj, "gap")?, "gap")?),
            "style" => chart = chart.style(style_from_value(call_value(obj, "style")?)?),
            "direction" => {
                chart = chart.direction(direction_from_value(call_value(obj, "direction")?)?)
            }
            other => bail!("unknown BarChart call `{other}`"),
        }
    }
    Ok(chart)
}

fn apply_bar_calls(mut bar: Bar<'static>, calls: &Value) -> Result<Bar<'static>> {
    let calls = calls
        .as_array()
        .ok_or_else(|| anyhow!("Bar calls must be an array"))?;
    for call in calls {
        let obj = call
            .as_object()
            .ok_or_else(|| anyhow!("Bar call must be an object"))?;
        let method = obj
            .get("method")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("Bar call missing method"))?;
        match method {
            "value" => bar = bar.value(u64_from_value(call_value(obj, "value")?, "value")?),
            "label" => bar = bar.label(schema_line_from_value(call_value(obj, "label")?)?),
            "style" => bar = bar.style(style_from_value(call_value(obj, "style")?)?),
            "value_style" => bar = bar.value_style(style_from_value(call_value(obj, "style")?)?),
            "text_value" => {
                bar = bar.text_value(string_from_value(
                    call_value(obj, "text_value")?,
                    "text_value",
                )?)
            }
            other => bail!("unknown Bar call `{other}`"),
        }
    }
    Ok(bar)
}

fn bars_or_groups_as_bars(data: Option<&Value>) -> Result<Vec<Bar<'static>>> {
    match data {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(arr)) => {
            if arr
                .first()
                .and_then(Value::as_object)
                .and_then(|o| o.get("bars"))
                .is_some()
            {
                let first = arr.first().ok_or_else(|| anyhow!("empty data"))?;
                let obj = first.as_object().unwrap();
                bars_from_json(obj.get("bars").unwrap())
            } else {
                bars_from_json(data.unwrap())
            }
        }
        Some(_) => bail!("BarChart data must be an array"),
    }
}

fn bars_from_json(value: &Value) -> Result<Vec<Bar<'static>>> {
    let arr = value
        .as_array()
        .ok_or_else(|| anyhow!("bars must be an array"))?;
    arr.iter().map(bar_from_schema).collect()
}

fn groups_from_json(value: &Value) -> Result<Vec<BarGroup<'static>>> {
    match value {
        Value::Null => Ok(Vec::new()),
        Value::Array(arr) => {
            if arr
                .first()
                .and_then(Value::as_object)
                .and_then(|o| o.get("bars"))
                .is_some()
            {
                arr.iter().map(bargroup_from_schema).collect()
            } else {
                Ok(vec![BarGroup::new(bars_from_json(value)?)])
            }
        }
        _ => bail!("BarChart groups/data must be an array"),
    }
}

fn bar_set_from_value<'a, 'v>(
    value: &'v Value,
    symbol: impl Fn(&'v Value, &str) -> Result<&'a str>,
) -> Result<bar::Set<'a>> {
    if let Some(s) = value.as_str() {
        return match s.to_ascii_lowercase().as_str() {
            "nine" | "nine_levels" | "default" => Ok(bar::NINE_LEVELS),
            "three" | "three_levels" => Ok(bar::THREE_LEVELS),
            other => bail!("unknown bar set `{other}`"),
        };
    }

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("bar_set must be a string or object"))?;
    Ok(bar::Set {
        full: symbol(bar_set_field(obj, "full")?, "full")?,
        seven_eighths: symbol(bar_set_field(obj, "seven_eighths")?, "seven_eighths")?,
        three_quarters: symbol(bar_set_field(obj, "three_quarters")?, "three_quarters")?,
        five_eighths: symbol(bar_set_field(obj, "five_eighths")?, "five_eighths")?,
        half: symbol(bar_set_field(obj, "half")?, "half")?,
        three_eighths: symbol(bar_set_field(obj, "three_eighths")?, "three_eighths")?,
        one_quarter: symbol(bar_set_field(obj, "one_quarter")?, "one_quarter")?,
        one_eighth: symbol(bar_set_field(obj, "one_eighth")?, "one_eighth")?,
        empty: symbol(bar_set_field(obj, "empty")?, "empty")?,
    })
}

fn direction_from_value(value: &Value) -> Result<Direction> {
    let s = value
        .as_str()
        .ok_or_else(|| anyhow!("direction must be a string"))?;
    match s.to_ascii_lowercase().as_str() {
        "vertical" | "v" => Ok(Direction::Vertical),
        "horizontal" | "h" => Ok(Direction::Horizontal),
        other => bail!("unknown direction `{other}`"),
    }
}

fn bar_set_field<'a>(obj: &'a serde_json::Map<String, Value>, key: &str) -> Result<&'a Value> {
    obj.get(key)
        .ok_or_else(|| anyhow!("custom bar_set missing `{key}`"))
}

fn borrowed_str<'v>(value: &'v Value, key: &str) -> Result<&'v str> {
    value
        .as_str()
        .ok_or_else(|| anyhow!("bar_set field `{key}` must be a string"))
}

fn static_str(value: &Value, key: &str) -> Result<&'static str> {
    Ok(super::static_text::intern(borrowed_str(value, key)?))
}

fn call_value<'a>(obj: &'a serde_json::Map<String, Value>, key: &str) -> Result<&'a Value> {
    obj.get(key).ok_or_else(|| anyhow!("call missing `{key}`"))
}

fn string_from_value(value: &Value, label: &str) -> Result<String> {
    match value {
        Value::String(s) => Ok(s.clone()),
        Value::Number(n) => Ok(n.to_string()),
        _ => bail!("{label} must be a string or number"),
    }
}

fn u64_from_value(value: &Value, label: &str) -> Result<u64> {
    value
        .as_u64()
        .ok_or_else(|| anyhow!("{label} must be a non-negative integer"))
}

fn u16_from_value(value: &Value, label: &str) -> Result<u16> {
    let n = u64_from_value(value, label)?;
    if n > u16::MAX as u64 {
        bail!("{label} must be <= {}", u16::MAX);
    }
    Ok(n as u16)
}
