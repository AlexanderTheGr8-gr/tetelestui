//! Registered structural/container adapters for Phase 5.
//!
//! These adapters calculate child areas using upstream Ratatui primitives.
//! The universal runtime owns recursion; the registry callback owns only the
//! container's real layout/chrome semantics.

use anyhow::{Result, anyhow, bail};
use ratatui::{
    buffer::Buffer,
    layout::{Constraint, Direction, Flex, Layout, Margin, Rect},
    widgets::Widget,
};
use serde_json::Value;

use super::block;

pub fn ratatui_layout_child_areas(
    area: Rect,
    _buf: &mut Buffer,
    node: &Value,
    children: &[Value],
) -> Result<Vec<Rect>> {
    if children.is_empty() {
        return Ok(Vec::new());
    }
    let props = props(node)?;
    let direction = direction_from_value(props.get("direction"))?;
    let constraints = props
        .get("constraints")
        .map(|value| constraints_from_value(value, children.len()))
        .transpose()?
        .unwrap_or_else(|| vec![Constraint::Fill(1); children.len()]);

    if constraints.len() != children.len() {
        bail!(
            "rLayout has {} constraints but {} visible children",
            constraints.len(),
            children.len()
        );
    }

    let mut layout = Layout::default()
        .direction(direction)
        .constraints(constraints);

    if let Some(value) = props.get("flex") {
        layout = layout.flex(flex_from_value(value)?);
    }
    if let Some(value) = props.get("spacing") {
        layout = layout.spacing(i16_from_value(value, "spacing")?);
    }
    if let Some(value) = props.get("margin") {
        layout = layout.margin(u16_from_value(value, "margin")?);
    }
    if let Some(value) = props.get("horizontal_margin") {
        layout = layout.horizontal_margin(u16_from_value(value, "horizontal_margin")?);
    }
    if let Some(value) = props.get("vertical_margin") {
        layout = layout.vertical_margin(u16_from_value(value, "vertical_margin")?);
    }

    Ok(layout.split(area).to_vec())
}

pub fn overlay_child_areas(
    area: Rect,
    _buf: &mut Buffer,
    _node: &Value,
    children: &[Value],
) -> Result<Vec<Rect>> {
    Ok(vec![area; children.len()])
}

pub fn margin_child_areas(
    area: Rect,
    _buf: &mut Buffer,
    node: &Value,
    children: &[Value],
) -> Result<Vec<Rect>> {
    let props = props(node)?;
    let margin = if let Some(value) = props.get("margin") {
        let n = u16_from_value(value, "margin")?;
        Margin::new(n, n)
    } else {
        let horizontal = props
            .get("horizontal")
            .or_else(|| props.get("h"))
            .map(|v| u16_from_value(v, "horizontal"))
            .transpose()?
            .unwrap_or(0);
        let vertical = props
            .get("vertical")
            .or_else(|| props.get("v"))
            .map(|v| u16_from_value(v, "vertical"))
            .transpose()?
            .unwrap_or(0);
        Margin::new(horizontal, vertical)
    };
    Ok(vec![area.inner(margin); children.len()])
}

pub fn block_child_areas(
    area: Rect,
    buf: &mut Buffer,
    node: &Value,
    children: &[Value],
) -> Result<Vec<Rect>> {
    let widget = block::borrowed_schema_block_from_value(node)?;
    let inner = widget.inner(area);
    Widget::render(widget, area, buf);
    Ok(vec![inner; children.len()])
}

pub fn absolute_child_areas(
    area: Rect,
    _buf: &mut Buffer,
    _node: &Value,
    children: &[Value],
) -> Result<Vec<Rect>> {
    children
        .iter()
        .map(|child| absolute_child_area(area, child))
        .collect()
}

fn absolute_child_area(parent: Rect, child: &Value) -> Result<Rect> {
    let placement = child
        .get("placement")
        .and_then(Value::as_object)
        .ok_or_else(|| anyhow!("yAbsolute direct child requires object `placement`"))?;
    let x = u16_field(placement, "x")?;
    let y = u16_field(placement, "y")?;
    let width = u16_field(placement, "width")?;
    let height = u16_field(placement, "height")?;

    let requested = Rect::new(
        parent.x.saturating_add(x),
        parent.y.saturating_add(y),
        width,
        height,
    );
    Ok(requested.intersection(parent))
}

fn props(node: &Value) -> Result<&serde_json::Map<String, Value>> {
    node.get("props")
        .unwrap_or(node)
        .as_object()
        .ok_or_else(|| anyhow!("structural element props must be an object"))
}

fn direction_from_value(value: Option<&Value>) -> Result<Direction> {
    match value
        .and_then(Value::as_str)
        .unwrap_or("vertical")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "vertical" => Ok(Direction::Vertical),
        "horizontal" => Ok(Direction::Horizontal),
        other => bail!("unknown rLayout direction `{other}`"),
    }
}

fn flex_from_value(value: &Value) -> Result<Flex> {
    let value = value
        .as_str()
        .ok_or_else(|| anyhow!("rLayout flex must be a string"))?
        .trim()
        .to_ascii_lowercase()
        .replace(['-', ' '], "_");
    match value.as_str() {
        "legacy" => Ok(Flex::Legacy),
        "start" => Ok(Flex::Start),
        "end" => Ok(Flex::End),
        "center" => Ok(Flex::Center),
        "space_between" | "spacebetween" => Ok(Flex::SpaceBetween),
        "space_evenly" | "spaceevenly" => Ok(Flex::SpaceEvenly),
        "space_around" | "spacearound" => Ok(Flex::SpaceAround),
        other => bail!("unknown rLayout flex `{other}`"),
    }
}

fn constraints_from_value(value: &Value, child_count: usize) -> Result<Vec<Constraint>> {
    if value.is_null() {
        return Ok(vec![Constraint::Fill(1); child_count]);
    }
    value
        .as_array()
        .ok_or_else(|| anyhow!("rLayout constraints must be an array"))?
        .iter()
        .map(constraint_from_value)
        .collect()
}

fn constraint_from_value(value: &Value) -> Result<Constraint> {
    if let Some(n) = value.as_u64() {
        return Ok(Constraint::Length(checked_u16(n, "constraint length")?));
    }
    if let Some(s) = value.as_str() {
        return constraint_from_str(s);
    }
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("constraint must be number, string, or object"))?;
    if let Some(v) = obj.get("length").or_else(|| obj.get("len")) {
        return Ok(Constraint::Length(u16_from_value(v, "length")?));
    }
    if let Some(v) = obj.get("percentage").or_else(|| obj.get("percent")) {
        return Ok(Constraint::Percentage(u16_from_value(v, "percentage")?));
    }
    if let Some(v) = obj.get("min") {
        return Ok(Constraint::Min(u16_from_value(v, "min")?));
    }
    if let Some(v) = obj.get("max") {
        return Ok(Constraint::Max(u16_from_value(v, "max")?));
    }
    if let Some(v) = obj.get("fill") {
        return Ok(Constraint::Fill(u16_from_value(v, "fill")?));
    }
    if let Some(v) = obj.get("ratio") {
        let pair = v
            .as_array()
            .ok_or_else(|| anyhow!("ratio constraint must be [numerator, denominator]"))?;
        if pair.len() != 2 {
            bail!("ratio constraint must have exactly 2 values");
        }
        let numerator = u32_from_value(&pair[0], "ratio numerator")?;
        let denominator = u32_from_value(&pair[1], "ratio denominator")?;
        if denominator == 0 {
            bail!("ratio denominator must be non-zero");
        }
        return Ok(Constraint::Ratio(numerator, denominator));
    }
    bail!("unknown rLayout constraint object")
}

fn constraint_from_str(input: &str) -> Result<Constraint> {
    let s = input.trim().to_ascii_lowercase().replace(['-', ' '], "_");
    if s == "fill" {
        return Ok(Constraint::Fill(1));
    }
    if let Some(n) = s.strip_prefix("fill:").or_else(|| s.strip_prefix("fill_")) {
        return Ok(Constraint::Fill(parse_u16(n, "fill")?));
    }
    if let Some(n) = s.strip_prefix("len:").or_else(|| s.strip_prefix("length:")) {
        return Ok(Constraint::Length(parse_u16(n, "length")?));
    }
    if let Some(n) = s.strip_prefix("min:") {
        return Ok(Constraint::Min(parse_u16(n, "min")?));
    }
    if let Some(n) = s.strip_prefix("max:") {
        return Ok(Constraint::Max(parse_u16(n, "max")?));
    }
    if let Some(n) = s
        .strip_prefix("percentage:")
        .or_else(|| s.strip_prefix("percent:"))
        .or_else(|| s.strip_prefix("percentage_"))
        .or_else(|| s.strip_prefix("percent_"))
    {
        return Ok(Constraint::Percentage(parse_u16(n, "percentage")?));
    }
    if let Some(n) = s.strip_suffix('%') {
        return Ok(Constraint::Percentage(parse_u16(n, "percentage")?));
    }
    if let Some((a, b)) = s.split_once('/') {
        let denominator = parse_u32(b, "ratio denominator")?;
        if denominator == 0 {
            bail!("ratio denominator must be non-zero");
        }
        return Ok(Constraint::Ratio(
            parse_u32(a, "ratio numerator")?,
            denominator,
        ));
    }
    Ok(Constraint::Length(parse_u16(&s, "constraint length")?))
}

fn u16_field(obj: &serde_json::Map<String, Value>, key: &str) -> Result<u16> {
    u16_from_value(
        obj.get(key)
            .ok_or_else(|| anyhow!("yAbsolute placement requires `{key}`"))?,
        key,
    )
}

fn i16_from_value(value: &Value, label: &str) -> Result<i16> {
    let n = value
        .as_i64()
        .ok_or_else(|| anyhow!("{label} must be an integer"))?;
    i16::try_from(n).map_err(|_| anyhow!("{label} must fit in i16"))
}

fn u16_from_value(value: &Value, label: &str) -> Result<u16> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{label} must be a non-negative integer"))?;
    checked_u16(n, label)
}

fn u32_from_value(value: &Value, label: &str) -> Result<u32> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{label} must be a non-negative integer"))?;
    u32::try_from(n).map_err(|_| anyhow!("{label} must be <= {}", u32::MAX))
}

fn checked_u16(n: u64, label: &str) -> Result<u16> {
    u16::try_from(n).map_err(|_| anyhow!("{label} must be <= {}", u16::MAX))
}

fn parse_u16(value: &str, label: &str) -> Result<u16> {
    let n = value
        .trim()
        .parse::<u64>()
        .map_err(|_| anyhow!("{label} must be an integer"))?;
    checked_u16(n, label)
}

fn parse_u32(value: &str, label: &str) -> Result<u32> {
    value
        .trim()
        .parse::<u32>()
        .map_err(|_| anyhow!("{label} must be a u32 integer"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::buffer::Buffer;
    use serde_json::json;

    #[test]
    fn layout_defaults_to_fill_per_child() {
        let area = Rect::new(0, 0, 20, 4);
        let mut buf = Buffer::empty(area);
        let node = json!({"type":"rLayout","props":{"direction":"horizontal"}});
        let children = vec![json!({}), json!({})];
        let areas = ratatui_layout_child_areas(area, &mut buf, &node, &children).unwrap();
        assert_eq!(areas.len(), 2);
        assert_eq!(areas[0].width + areas[1].width, 20);
    }

    #[test]
    fn absolute_is_relative_and_clipped() {
        let parent = Rect::new(10, 5, 10, 5);
        let mut buf = Buffer::empty(Rect::new(0, 0, 30, 20));
        let children = vec![json!({"placement":{"x":8,"y":3,"width":10,"height":10}})];
        let areas = absolute_child_areas(parent, &mut buf, &json!({}), &children).unwrap();
        assert_eq!(areas[0], Rect::new(18, 8, 2, 2));
    }
}
