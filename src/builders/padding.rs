use anyhow::{Result, bail};
use ratatui::widgets::Padding;
use serde_json::Value;

/// Build Ratatui `Padding` from schema JSON.
///
/// Supported forms:
/// - 1                         -> Padding::uniform(1)
/// - { "uniform": 1 }
/// - { "horizontal": 2 }
/// - { "vertical": 1 }
/// - { "symmetric": [2, 1] }  -> Padding::symmetric(2, 1)
/// - { "proportional": 1 }
/// - { "left": 1, "right": 2, "top": 0, "bottom": 1 }
/// - { "calls": [ {"method":"left", "value":2}, ... ] }
pub fn padding_from_value(value: &Value) -> Result<Padding> {
    match value {
        Value::Null => Ok(Padding::zero()),
        Value::Number(n) => Ok(Padding::uniform(u16_from_number(n, "padding")?)),
        Value::Object(obj) => {
            if let Some(calls) = obj.get("calls") {
                return padding_from_calls(calls);
            }

            if let Some(v) = obj.get("uniform") {
                return Ok(Padding::uniform(u16_from_value(v, "uniform")?));
            }
            if let Some(v) = obj.get("horizontal") {
                return Ok(Padding::horizontal(u16_from_value(v, "horizontal")?));
            }
            if let Some(v) = obj.get("vertical") {
                return Ok(Padding::vertical(u16_from_value(v, "vertical")?));
            }
            if let Some(v) = obj.get("proportional") {
                return Ok(Padding::proportional(u16_from_value(v, "proportional")?));
            }
            if let Some(v) = obj.get("symmetric") {
                return symmetric_from_value(v);
            }

            Ok(Padding {
                left: optional_u16(obj.get("left"), "left")?.unwrap_or(0),
                right: optional_u16(obj.get("right"), "right")?.unwrap_or(0),
                top: optional_u16(obj.get("top"), "top")?.unwrap_or(0),
                bottom: optional_u16(obj.get("bottom"), "bottom")?.unwrap_or(0),
            })
        }
        _ => bail!("padding must be a number, object, or null"),
    }
}

pub fn schema_padding_from_str(schema: &str) -> Result<Padding> {
    let value: Value = serde_json::from_str(schema)?;
    padding_from_value(&value)
}

fn padding_from_calls(value: &Value) -> Result<Padding> {
    let calls = value
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("padding calls must be an array"))?;

    let mut padding = Padding::zero();
    for call in calls {
        let obj = call
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("each padding call must be an object"))?;
        let method = obj
            .get("method")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("padding call is missing string `method`"))?;
        let value = obj
            .get("value")
            .ok_or_else(|| anyhow::anyhow!("padding call `{method}` is missing `value`"))?;
        let value = u16_from_value(value, "value")?;

        padding = match method {
            "zero" => Padding::zero(),
            "uniform" => Padding::uniform(value),
            "horizontal" => Padding::horizontal(value),
            "vertical" => Padding::vertical(value),
            "proportional" => Padding::proportional(value),
            "left" => Padding::left(value),
            "right" => Padding::right(value),
            "top" => Padding::top(value),
            "bottom" => Padding::bottom(value),
            other => bail!("unknown padding method `{other}`"),
        };
    }

    Ok(padding)
}

fn symmetric_from_value(value: &Value) -> Result<Padding> {
    match value {
        Value::Array(items) if items.len() == 2 => Ok(Padding::symmetric(
            u16_from_value(&items[0], "symmetric[0]")?,
            u16_from_value(&items[1], "symmetric[1]")?,
        )),
        Value::Object(obj) => Ok(Padding::symmetric(
            u16_from_value(
                obj.get("x")
                    .ok_or_else(|| anyhow::anyhow!("symmetric.x missing"))?,
                "x",
            )?,
            u16_from_value(
                obj.get("y")
                    .ok_or_else(|| anyhow::anyhow!("symmetric.y missing"))?,
                "y",
            )?,
        )),
        _ => bail!("symmetric padding must be [x,y] or {{\"x\":..., \"y\":...}}"),
    }
}

fn optional_u16(value: Option<&Value>, name: &str) -> Result<Option<u16>> {
    value.map(|v| u16_from_value(v, name)).transpose()
}

fn u16_from_value(value: &Value, name: &str) -> Result<u16> {
    match value {
        Value::Number(n) => u16_from_number(n, name),
        _ => bail!("{name} must be a u16 number"),
    }
}

fn u16_from_number(n: &serde_json::Number, name: &str) -> Result<u16> {
    let value = n
        .as_u64()
        .ok_or_else(|| anyhow::anyhow!("{name} must be a non-negative integer"))?;
    u16::try_from(value).map_err(|_| anyhow::anyhow!("{name} is too large for u16"))
}
