use anyhow::{Context, Result, bail};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::Rect,
    symbols,
    text::{Line, Span},
    widgets::{Block, Gauge, LineGauge, Widget},
};
use serde_json::Value;

use super::{
    block::{borrowed_schema_block_from_value, schema_block_from_value},
    line::schema_line_from_value,
    style::style_from_value,
};

/// Build a Ratatui Gauge from schema JSON.
///
/// Covers Gauge::default, block, percent, ratio, label, style, gauge_style, use_unicode.
pub fn schema_gauge_from_str(schema: &str) -> Result<Gauge<'static>> {
    let value: Value = serde_json::from_str(schema).context("invalid Gauge schema JSON")?;
    schema_gauge_from_value(&value)
}

pub fn schema_gauge_from_value(value: &Value) -> Result<Gauge<'static>> {
    let props = value.get("props").unwrap_or(value);
    gauge_from_props(props)
}

pub fn gauge_from_props(props: &Value) -> Result<Gauge<'static>> {
    gauge_from_props_with(props, schema_block_from_value)
}

fn gauge_from_props_with<'a, 'v>(
    props: &'v Value,
    build_block: impl Fn(&'v Value) -> Result<Block<'a>>,
) -> Result<Gauge<'a>> {
    let obj = props
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("Gauge props must be an object"))?;

    if let Some(calls) = obj.get("calls") {
        return gauge_from_calls(calls, build_block);
    }

    let mut gauge = Gauge::default();

    if let Some(block) = obj.get("block") {
        gauge = gauge.block(build_block(block)?);
    }
    if let Some(percent) = obj.get("percent") {
        gauge = gauge.percent(percent_from_value(percent, "percent")?);
    }
    if let Some(ratio) = obj.get("ratio") {
        gauge = gauge.ratio(ratio_from_value(ratio, "ratio")?);
    }
    if let Some(label) = obj.get("label") {
        gauge = gauge.label(span_or_string(label)?);
    }
    if let Some(style) = obj.get("style") {
        gauge = gauge.style(style_from_value(style)?);
    }
    if let Some(style) = obj.get("gauge_style") {
        gauge = gauge.gauge_style(style_from_value(style)?);
    }
    if let Some(use_unicode) = obj.get("use_unicode") {
        gauge = gauge.use_unicode(bool_from_value(use_unicode, "use_unicode")?);
    }

    Ok(gauge)
}

pub fn render_schema_gauge(frame: &mut Frame<'_>, area: Rect, props_or_node: &Value) -> Result<()> {
    let gauge = gauge_from_props_with(
        props_or_node.get("props").unwrap_or(props_or_node),
        borrowed_schema_block_from_value,
    )?;
    frame.render_widget(gauge, area);
    Ok(())
}

pub fn render_schema_gauge_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    props_or_node: &Value,
) -> Result<()> {
    let gauge = gauge_from_props_with(
        props_or_node.get("props").unwrap_or(props_or_node),
        borrowed_schema_block_from_value,
    )?;
    Widget::render(gauge, area, buf);
    Ok(())
}

/// Build a Ratatui LineGauge from schema JSON.
///
/// Covers LineGauge::default, block, ratio, line_set, filled_symbol, unfilled_symbol, label,
/// style, gauge_style/deprecated alias, filled_style, and unfilled_style.
pub fn schema_line_gauge_from_str(schema: &str) -> Result<LineGauge<'static>> {
    let value: Value = serde_json::from_str(schema).context("invalid LineGauge schema JSON")?;
    schema_line_gauge_from_value(&value)
}

pub fn schema_line_gauge_from_value(value: &Value) -> Result<LineGauge<'static>> {
    let props = value.get("props").unwrap_or(value);
    line_gauge_from_props(props)
}

pub fn line_gauge_from_props(props: &Value) -> Result<LineGauge<'static>> {
    line_gauge_from_props_with(props, static_str_from_value, schema_block_from_value)
}

fn line_gauge_from_props_with<'a, 'v>(
    props: &'v Value,
    symbol: impl Fn(&'v Value, &str) -> Result<&'a str> + Copy,
    build_block: impl Fn(&'v Value) -> Result<Block<'a>>,
) -> Result<LineGauge<'a>> {
    let obj = props
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("LineGauge props must be an object"))?;

    if let Some(calls) = obj.get("calls") {
        return line_gauge_from_calls(calls, symbol, build_block);
    }

    let mut gauge = LineGauge::default();

    if let Some(block) = obj.get("block") {
        gauge = gauge.block(build_block(block)?);
    }
    if let Some(ratio) = obj.get("ratio") {
        gauge = gauge.ratio(ratio_from_value(ratio, "ratio")?);
    }
    if let Some(line_set) = obj.get("line_set") {
        gauge = gauge.line_set(line_set_from_value_with(line_set, symbol)?);
    }
    if let Some(value) = obj.get("filled_symbol") {
        gauge = gauge.filled_symbol(symbol(value, "filled_symbol")?);
    }
    if let Some(value) = obj.get("unfilled_symbol") {
        gauge = gauge.unfilled_symbol(symbol(value, "unfilled_symbol")?);
    }
    if let Some(label) = obj.get("label") {
        gauge = gauge.label(line_or_string(label)?);
    }
    if let Some(style) = obj.get("style") {
        gauge = gauge.style(style_from_value(style)?);
    }
    if let Some(style) = obj.get("gauge_style") {
        gauge = gauge.gauge_style(style_from_value(style)?);
    }
    if let Some(style) = obj.get("filled_style") {
        gauge = gauge.filled_style(style_from_value(style)?);
    }
    if let Some(style) = obj.get("unfilled_style") {
        gauge = gauge.unfilled_style(style_from_value(style)?);
    }

    Ok(gauge)
}

pub fn render_schema_line_gauge(
    frame: &mut Frame<'_>,
    area: Rect,
    props_or_node: &Value,
) -> Result<()> {
    render_schema_line_gauge_to_buffer(area, frame.buffer_mut(), props_or_node)
}

pub fn render_schema_line_gauge_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    props_or_node: &Value,
) -> Result<()> {
    let props = props_or_node.get("props").unwrap_or(props_or_node);
    let gauge = line_gauge_from_props_with(
        props,
        borrowed_str_from_value,
        borrowed_schema_block_from_value,
    )?;
    Widget::render(gauge, area, buf);
    Ok(())
}

fn gauge_from_calls<'a, 'v>(
    calls: &'v Value,
    build_block: impl Fn(&'v Value) -> Result<Block<'a>>,
) -> Result<Gauge<'a>> {
    let calls = calls
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("Gauge calls must be an array"))?;
    let mut gauge = Gauge::default();
    for call in calls {
        let obj = call
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("Gauge call must be an object"))?;
        let method = obj
            .get("method")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("Gauge call missing method"))?;
        match method {
            "block" => gauge = gauge.block(build_block(required(obj, "block")?)?),
            "percent" => {
                gauge = gauge.percent(percent_from_value(
                    required_any(obj, &["percent", "value"])?,
                    "percent",
                )?)
            }
            "ratio" => {
                gauge = gauge.ratio(ratio_from_value(
                    required_any(obj, &["ratio", "value"])?,
                    "ratio",
                )?)
            }
            "label" => {
                gauge = gauge.label(span_or_string(required_any(obj, &["label", "value"])?)?)
            }
            "style" => {
                gauge = gauge.style(style_from_value(required_any(obj, &["style", "value"])?)?)
            }
            "gauge_style" => {
                gauge =
                    gauge.gauge_style(style_from_value(required_any(obj, &["style", "value"])?)?)
            }
            "use_unicode" => {
                gauge = gauge.use_unicode(bool_from_value(
                    required_any(obj, &["use_unicode", "value"])?,
                    "use_unicode",
                )?)
            }
            other => bail!("unknown Gauge method `{other}`"),
        }
    }
    Ok(gauge)
}

fn line_gauge_from_calls<'a, 'v>(
    calls: &'v Value,
    symbol: impl Fn(&'v Value, &str) -> Result<&'a str> + Copy,
    build_block: impl Fn(&'v Value) -> Result<Block<'a>>,
) -> Result<LineGauge<'a>> {
    let calls = calls
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("LineGauge calls must be an array"))?;
    let mut gauge = LineGauge::default();
    for call in calls {
        let obj = call
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("LineGauge call must be an object"))?;
        let method = obj
            .get("method")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("LineGauge call missing method"))?;
        match method {
            "block" => gauge = gauge.block(build_block(required(obj, "block")?)?),
            "ratio" => {
                gauge = gauge.ratio(ratio_from_value(
                    required_any(obj, &["ratio", "value"])?,
                    "ratio",
                )?)
            }
            "line_set" => {
                gauge = gauge.line_set(line_set_from_value_with(
                    required_any(obj, &["line_set", "value"])?,
                    symbol,
                )?)
            }
            "filled_symbol" => {
                gauge = gauge.filled_symbol(symbol(
                    required_any(obj, &["symbol", "value"])?,
                    "filled_symbol",
                )?)
            }
            "unfilled_symbol" => {
                gauge = gauge.unfilled_symbol(symbol(
                    required_any(obj, &["symbol", "value"])?,
                    "unfilled_symbol",
                )?)
            }
            "label" => {
                gauge = gauge.label(line_or_string(required_any(obj, &["label", "value"])?)?)
            }
            "style" => {
                gauge = gauge.style(style_from_value(required_any(obj, &["style", "value"])?)?)
            }
            "gauge_style" => {
                gauge =
                    gauge.gauge_style(style_from_value(required_any(obj, &["style", "value"])?)?)
            }
            "filled_style" => {
                gauge =
                    gauge.filled_style(style_from_value(required_any(obj, &["style", "value"])?)?)
            }
            "unfilled_style" => {
                gauge =
                    gauge.unfilled_style(style_from_value(required_any(obj, &["style", "value"])?)?)
            }
            other => bail!("unknown LineGauge method `{other}`"),
        }
    }
    Ok(gauge)
}

pub fn line_set_from_value(value: &Value) -> Result<symbols::line::Set<'static>> {
    line_set_from_value_with(value, static_str_from_value)
}

fn line_set_from_value_with<'a, 'v>(
    value: &'v Value,
    symbol: impl Fn(&'v Value, &str) -> Result<&'a str>,
) -> Result<symbols::line::Set<'a>> {
    if let Some(s) = value.as_str() {
        return match s.to_ascii_lowercase().as_str() {
            "normal" => Ok(symbols::line::NORMAL),
            "double" => Ok(symbols::line::DOUBLE),
            "thick" => Ok(symbols::line::THICK),
            other => bail!("unknown line set `{other}`"),
        };
    }
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("line_set must be string or object"))?;
    let mut set = symbols::line::NORMAL;
    set.vertical = obj
        .get("vertical")
        .map(|v| symbol(v, "vertical"))
        .transpose()?
        .unwrap_or("");
    set.horizontal = obj
        .get("horizontal")
        .map(|v| symbol(v, "horizontal"))
        .transpose()?
        .unwrap_or("");
    Ok(set)
}

fn line_or_string<'a>(value: &Value) -> Result<Line<'a>> {
    if value.is_string() {
        Ok(Line::from(value.as_str().unwrap().to_string()))
    } else {
        schema_line_from_value(value)
    }
}

fn span_or_string(value: &Value) -> Result<Span<'static>> {
    if value.is_string() {
        Ok(Span::from(value.as_str().unwrap().to_string()))
    } else {
        Ok(Span::from(schema_line_from_value(value)?.to_string()))
    }
}

fn static_str_from_value(value: &Value, label: &str) -> Result<&'static str> {
    let s = value
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("{label} must be a string"))?;
    Ok(super::static_text::intern(s))
}

fn borrowed_str_from_value<'v>(value: &'v Value, label: &str) -> Result<&'v str> {
    value
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("{label} must be a string"))
}

fn percent_from_value(value: &Value, label: &str) -> Result<u16> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow::anyhow!("{label} must be a number"))?;
    if n > 100 {
        bail!("{label} must be between 0 and 100");
    }
    Ok(n as u16)
}

fn ratio_from_value(value: &Value, label: &str) -> Result<f64> {
    let n = value
        .as_f64()
        .ok_or_else(|| anyhow::anyhow!("{label} must be a number"))?;
    if !(0.0..=1.0).contains(&n) {
        bail!("{label} must be between 0 and 1");
    }
    Ok(n)
}

fn bool_from_value(value: &Value, label: &str) -> Result<bool> {
    value
        .as_bool()
        .ok_or_else(|| anyhow::anyhow!("{label} must be bool"))
}

fn required<'a>(obj: &'a serde_json::Map<String, Value>, key: &str) -> Result<&'a Value> {
    obj.get(key)
        .ok_or_else(|| anyhow::anyhow!("missing `{key}`"))
}

fn required_any<'a>(obj: &'a serde_json::Map<String, Value>, keys: &[&str]) -> Result<&'a Value> {
    for key in keys {
        if let Some(v) = obj.get(*key) {
            return Ok(v);
        }
    }
    bail!("missing one of `{}`", keys.join("`, `"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn invalid_gauge_progress_is_rejected_before_upstream_builder() {
        for value in [json!(-1), json!(101), json!(65536)] {
            assert!(gauge_from_props(&json!({"percent":value})).is_err());
            assert!(
                gauge_from_props(&json!({
                    "calls":[{"method":"percent","value":value}]
                }))
                .is_err()
            );
        }
        for value in [json!(-0.1), json!(1.1)] {
            assert!(gauge_from_props(&json!({"ratio":value})).is_err());
            assert!(line_gauge_from_props(&json!({"ratio":value})).is_err());
            let calls = json!({"calls":[{"method":"ratio","value":value}]});
            assert!(gauge_from_props(&calls).is_err());
            assert!(line_gauge_from_props(&calls).is_err());
        }
    }

    #[test]
    fn gauge_progress_endpoints_remain_valid() {
        for value in [0, 100] {
            assert!(gauge_from_props(&json!({"percent":value})).is_ok());
        }
        for value in [0.0, 1.0] {
            assert!(gauge_from_props(&json!({"ratio":value})).is_ok());
            assert!(line_gauge_from_props(&json!({"ratio":value})).is_ok());
        }
    }
}
