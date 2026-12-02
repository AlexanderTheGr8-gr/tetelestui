//! Schema builder for `rat_widget::paired::Paired`.
//!
//! This builder supports the plain-Widget form with two Paragraph children.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::paired::{PairSplit, Paired};
use ratatui::{Frame, widgets::Paragraph};
use ratatui_core::{
    buffer::Buffer,
    layout::{Constraint, Flex, Rect},
    widgets::Widget,
};
use serde_json::Value;

use crate::builders::paragraph::paragraph_from_schema;

pub type RatWidgetPaired = Paired<'static, Paragraph<'static>, Paragraph<'static>>;
pub type RatWidgetPairedParagraphs = RatWidgetPaired;

pub fn schema_rat_widget_paired_from_str(schema: &str) -> Result<RatWidgetPaired> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget Paired schema JSON")?;
    schema_rat_widget_paired_from_value(&value)
}

pub fn schema_rat_widget_paired_from_value(value: &Value) -> Result<RatWidgetPaired> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetPaired" | "rwPaired")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_paired_from_props(props)
}

pub fn rat_widget_paired_from_props(props: &Value) -> Result<RatWidgetPaired> {
    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Paired props must be an object"))?;

    let first = paragraph_child(
        obj.get("first")
            .or_else(|| obj.get("left"))
            .or_else(|| obj.get("label"))
            .unwrap_or(&Value::String(String::new())),
        "first",
    )?;
    let second = paragraph_child(
        obj.get("second")
            .or_else(|| obj.get("right"))
            .or_else(|| obj.get("content"))
            .unwrap_or(&Value::String(String::new())),
        "second",
    )?;

    let mut widget = Paired::new(first, second);
    widget = apply_rat_widget_paired_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_paired_props(
    mut widget: RatWidgetPaired,
    props: &Value,
) -> Result<RatWidgetPaired> {
    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Paired props must be an object"))?;

    if let Some(v) = obj.get("split") {
        widget = widget.split(pair_split_from_value(v)?);
    }
    if let Some(v) = obj.get("spacing") {
        widget = widget.spacing(u16_from_value(v, "spacing")?);
    }
    if let Some(v) = obj.get("flex") {
        widget = widget.flex(flex_from_value(v)?);
    }

    if let Some(calls) = obj.get("calls") {
        for call in calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget Paired calls must be an array"))?
        {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget Paired call requires method/call"))?;

            widget = match normalize_name(method).as_str() {
                "split" => widget.split(pair_split_from_value(value_arg(call, "split")?)?),
                "spacing" => {
                    widget.spacing(u16_from_value(value_arg(call, "spacing")?, "spacing")?)
                }
                "flex" => widget.flex(flex_from_value(value_arg(call, "flex")?)?),
                other => bail!("unknown rat-widget Paired method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn render_schema_rat_widget_paired(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
) -> Result<()> {
    render_schema_rat_widget_paired_to_buffer(area, frame.buffer_mut(), schema_or_props)
}

pub fn render_schema_rat_widget_paired_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
) -> Result<()> {
    let widget = schema_rat_widget_paired_from_value(schema_or_props)?;
    Widget::render(widget, area, buf);
    Ok(())
}

fn paragraph_child(value: &Value, field: &str) -> Result<Paragraph<'static>> {
    match value {
        Value::String(s) => Ok(Paragraph::new(s.clone())),
        Value::Object(_) => paragraph_from_schema(value),
        _ => bail!("Paired {field} child must be a string or Paragraph schema"),
    }
}

fn pair_split_from_value(value: &Value) -> Result<PairSplit> {
    match value {
        Value::String(s) => pair_split_from_str(s),
        Value::Array(items) if items.len() == 2 => Ok(PairSplit::Ratio(
            u16_from_value(&items[0], "split[0]")?,
            u16_from_value(&items[1], "split[1]")?,
        )),
        Value::Object(obj) => {
            if let Some(v) = obj.get("fix1").or_else(|| obj.get("first_fixed")) {
                return Ok(PairSplit::Fix1(u16_from_value(v, "split.fix1")?));
            }
            if let Some(v) = obj.get("fix2").or_else(|| obj.get("second_fixed")) {
                return Ok(PairSplit::Fix2(u16_from_value(v, "split.fix2")?));
            }
            if let Some(v) = obj.get("ratio") {
                return ratio_split_from_value(v);
            }
            if let Some(v) = obj.get("constrain").or_else(|| obj.get("constraints")) {
                return constrain_split_from_value(v);
            }

            let kind = obj
                .get("type")
                .or_else(|| obj.get("kind"))
                .and_then(Value::as_str)
                .unwrap_or("ratio");
            match normalize_name(kind).as_str() {
                "fix" => Ok(PairSplit::Fix(
                    u16_from_value(
                        obj.get("first")
                            .or_else(|| obj.get("a"))
                            .ok_or_else(|| anyhow!("split.first is required"))?,
                        "split.first",
                    )?,
                    u16_from_value(
                        obj.get("second")
                            .or_else(|| obj.get("b"))
                            .ok_or_else(|| anyhow!("split.second is required"))?,
                        "split.second",
                    )?,
                )),
                "fix1" | "firstfixed" => Ok(PairSplit::Fix1(u16_from_value(
                    value_field(obj, "value", "split.value")?,
                    "split.value",
                )?)),
                "fix2" | "secondfixed" => Ok(PairSplit::Fix2(u16_from_value(
                    value_field(obj, "value", "split.value")?,
                    "split.value",
                )?)),
                "ratio" => Ok(PairSplit::Ratio(
                    u16_option_or_one(
                        obj.get("first")
                            .or_else(|| obj.get("a"))
                            .or_else(|| obj.get("num"))
                            .or_else(|| obj.get("numerator")),
                        "split.first",
                    )?,
                    u16_option_or_one(
                        obj.get("second")
                            .or_else(|| obj.get("b"))
                            .or_else(|| obj.get("den"))
                            .or_else(|| obj.get("denominator")),
                        "split.second",
                    )?,
                )),
                "constrain" | "constraint" | "constraints" => Ok(PairSplit::Constrain(
                    constraint_from_value(
                        obj.get("first")
                            .or_else(|| obj.get("a"))
                            .ok_or_else(|| anyhow!("split.first is required"))?,
                        "split.first",
                    )?,
                    constraint_from_value(
                        obj.get("second")
                            .or_else(|| obj.get("b"))
                            .ok_or_else(|| anyhow!("split.second is required"))?,
                        "split.second",
                    )?,
                )),
                other => bail!("unknown PairSplit type `{other}`"),
            }
        }
        _ => bail!("PairSplit must be a string, [a,b], or object"),
    }
}

fn pair_split_from_str(input: &str) -> Result<PairSplit> {
    let s = input.trim();
    if let Some((a, b)) = s.split_once('/') {
        return Ok(PairSplit::Ratio(a.trim().parse()?, b.trim().parse()?));
    }
    if let Some((kind, value)) = s.split_once(':') {
        let value = value.trim();
        return match normalize_name(kind).as_str() {
            "fix1" => Ok(PairSplit::Fix1(value.parse()?)),
            "fix2" => Ok(PairSplit::Fix2(value.parse()?)),
            "fix" => {
                let (a, b) = value
                    .split_once(',')
                    .ok_or_else(|| anyhow!("fix split must be a,b"))?;
                Ok(PairSplit::Fix(a.trim().parse()?, b.trim().parse()?))
            }
            "ratio" => {
                let (a, b) = value
                    .split_once('/')
                    .or_else(|| value.split_once(','))
                    .ok_or_else(|| anyhow!("ratio split must be a/b or a,b"))?;
                Ok(PairSplit::Ratio(a.trim().parse()?, b.trim().parse()?))
            }
            other => bail!("unknown PairSplit string `{other}`"),
        };
    }

    match normalize_name(s).as_str() {
        "ratio" => Ok(PairSplit::Ratio(1, 1)),
        "fix1" => Ok(PairSplit::Fix1(12)),
        "fix2" => Ok(PairSplit::Fix2(12)),
        other => bail!("unknown PairSplit string `{other}`"),
    }
}

fn ratio_split_from_value(value: &Value) -> Result<PairSplit> {
    match value {
        Value::Array(items) if items.len() == 2 => Ok(PairSplit::Ratio(
            u16_from_value(&items[0], "split.ratio[0]")?,
            u16_from_value(&items[1], "split.ratio[1]")?,
        )),
        Value::Object(obj) => Ok(PairSplit::Ratio(
            u16_option_or_one(
                obj.get("first")
                    .or_else(|| obj.get("a"))
                    .or_else(|| obj.get("num"))
                    .or_else(|| obj.get("numerator")),
                "split.ratio.first",
            )?,
            u16_option_or_one(
                obj.get("second")
                    .or_else(|| obj.get("b"))
                    .or_else(|| obj.get("den"))
                    .or_else(|| obj.get("denominator")),
                "split.ratio.second",
            )?,
        )),
        _ => bail!("split.ratio must be [a,b] or object"),
    }
}

fn constrain_split_from_value(value: &Value) -> Result<PairSplit> {
    match value {
        Value::Array(items) if items.len() == 2 => Ok(PairSplit::Constrain(
            constraint_from_value(&items[0], "split.constrain[0]")?,
            constraint_from_value(&items[1], "split.constrain[1]")?,
        )),
        Value::Object(obj) => Ok(PairSplit::Constrain(
            constraint_from_value(
                obj.get("first")
                    .or_else(|| obj.get("a"))
                    .ok_or_else(|| anyhow!("split.constrain.first is required"))?,
                "split.constrain.first",
            )?,
            constraint_from_value(
                obj.get("second")
                    .or_else(|| obj.get("b"))
                    .ok_or_else(|| anyhow!("split.constrain.second is required"))?,
                "split.constrain.second",
            )?,
        )),
        _ => bail!("split.constrain must be [a,b] or object"),
    }
}

fn constraint_from_value(value: &Value, field: &str) -> Result<Constraint> {
    match value {
        Value::Number(_) => Ok(Constraint::Length(u16_from_value(value, field)?)),
        Value::String(s) => constraint_from_str(s, field),
        Value::Object(obj) => {
            if let Some(v) = obj.get("length").or_else(|| obj.get("len")) {
                return Ok(Constraint::Length(u16_from_value(v, field)?));
            }
            if let Some(v) = obj.get("min") {
                return Ok(Constraint::Min(u16_from_value(v, field)?));
            }
            if let Some(v) = obj.get("max") {
                return Ok(Constraint::Max(u16_from_value(v, field)?));
            }
            if let Some(v) = obj.get("percentage").or_else(|| obj.get("percent")) {
                return Ok(Constraint::Percentage(u16_from_value(v, field)?));
            }
            if let Some(v) = obj.get("fill") {
                return Ok(Constraint::Fill(u16_from_value(v, field)?));
            }
            if let Some(v) = obj.get("ratio") {
                return ratio_constraint_from_value(v);
            }
            bail!("{field} constraint object must contain length/min/max/percentage/fill/ratio")
        }
        _ => bail!("{field} constraint must be number, string, or object"),
    }
}

fn constraint_from_str(input: &str, field: &str) -> Result<Constraint> {
    let s = input.trim();
    if let Some(n) = s.strip_suffix('%') {
        return Ok(Constraint::Percentage(n.trim().parse()?));
    }
    if let Some((a, b)) = s.split_once('/') {
        return Ok(Constraint::Ratio(a.trim().parse()?, b.trim().parse()?));
    }
    if let Some(n) = s.strip_prefix("length:").or_else(|| s.strip_prefix("len:")) {
        return Ok(Constraint::Length(n.trim().parse()?));
    }
    if let Some(n) = s.strip_prefix("min:") {
        return Ok(Constraint::Min(n.trim().parse()?));
    }
    if let Some(n) = s.strip_prefix("max:") {
        return Ok(Constraint::Max(n.trim().parse()?));
    }
    if let Some(n) = s.strip_prefix("fill:") {
        return Ok(Constraint::Fill(n.trim().parse()?));
    }
    if normalize_name(s) == "fill" {
        return Ok(Constraint::Fill(1));
    }
    Ok(Constraint::Length(s.parse().with_context(|| {
        format!("unknown {field} constraint string")
    })?))
}

fn ratio_constraint_from_value(value: &Value) -> Result<Constraint> {
    match value {
        Value::Array(items) if items.len() == 2 => Ok(Constraint::Ratio(
            u32_from_value(&items[0], "ratio numerator")?,
            u32_from_value(&items[1], "ratio denominator")?,
        )),
        Value::Object(obj) => Ok(Constraint::Ratio(
            u32_option_or_one(
                obj.get("numerator").or_else(|| obj.get("num")),
                "ratio numerator",
            )?,
            u32_option_or_one(
                obj.get("denominator").or_else(|| obj.get("den")),
                "ratio denominator",
            )?,
        )),
        _ => bail!("ratio constraint must be [num, den] or object"),
    }
}

fn flex_from_value(value: &Value) -> Result<Flex> {
    let s = value
        .as_str()
        .ok_or_else(|| anyhow!("flex must be a string"))?;
    match normalize_name(s).as_str() {
        "start" => Ok(Flex::Start),
        "center" | "centre" => Ok(Flex::Center),
        "end" => Ok(Flex::End),
        "spacearound" | "around" => Ok(Flex::SpaceAround),
        "spacebetween" | "between" => Ok(Flex::SpaceBetween),
        "legacy" => Ok(Flex::Legacy),
        other => bail!("unknown flex `{other}`"),
    }
}

fn value_field<'a>(
    obj: &'a serde_json::Map<String, Value>,
    name: &str,
    label: &str,
) -> Result<&'a Value> {
    obj.get(name).ok_or_else(|| anyhow!("{label} is required"))
}

fn value_arg<'a>(call: &'a Value, fallback: &str) -> Result<&'a Value> {
    call.get("value")
        .or_else(|| call.get("arg"))
        .or_else(|| call.get(fallback))
        .ok_or_else(|| anyhow!("call requires value/arg/{fallback}"))
}

fn u16_option_or_one(value: Option<&Value>, field: &str) -> Result<u16> {
    value
        .map(|v| u16_from_value(v, field))
        .transpose()
        .map(|v| v.unwrap_or(1))
}

fn u32_option_or_one(value: Option<&Value>, field: &str) -> Result<u32> {
    value
        .map(|v| u32_from_value(v, field))
        .transpose()
        .map(|v| v.unwrap_or(1))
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

fn normalize_name(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, '_' | '-' | ' ' | ':'))
        .flat_map(char::to_lowercase)
        .collect()
}
