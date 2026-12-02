use anyhow::{Context, Result, anyhow, bail};
use ratatui::style::Color;
use serde_json::{Value, json};
use std::str::FromStr;

/// Build a Ratatui Color from schema JSON.
///
/// Supported schema forms:
///
/// ```json
/// "red"
/// { "name": "light_blue" }
/// { "indexed": 123 }
/// { "rgb": [255, 128, 64] }
/// { "rgb": { "r": 255, "g": 128, "b": 64 } }
/// { "hex": "#ff8040" }
/// { "calls": [ { "method": "from_str", "value": "cyan" } ] }
/// ```
pub fn schema_color_from_str(schema: &str) -> Result<Color> {
    let value: Value = serde_json::from_str(schema).context("invalid color schema JSON")?;
    color_from_value(&value)
}

pub fn color_from_value(value: &Value) -> Result<Color> {
    match value {
        Value::String(s) => color_from_name_or_hex(s),
        Value::Number(n) => {
            let i = n
                .as_u64()
                .ok_or_else(|| anyhow!("color number must be an unsigned integer"))?;
            let i = u8::try_from(i).context("indexed color must fit in u8")?;
            Ok(Color::Indexed(i))
        }
        Value::Object(obj) => {
            if let Some(calls) = obj.get("calls") {
                return color_from_calls(calls);
            }
            if let Some(v) = obj.get("name").or_else(|| obj.get("color")) {
                return color_from_string_value(v, "name/color");
            }
            if let Some(v) = obj.get("indexed").or_else(|| obj.get("index")) {
                return indexed_from_value(v);
            }
            if let Some(v) = obj.get("rgb") {
                return rgb_from_value(v);
            }
            if let Some(v) = obj.get("hex") {
                let s = v
                    .as_str()
                    .ok_or_else(|| anyhow!("hex color must be a string"))?;
                return color_from_hex(s);
            }
            bail!("color object must contain one of: name, color, indexed, index, rgb, hex, calls")
        }
        _ => bail!("color schema must be a string, number, or object"),
    }
}

pub fn color_to_value(color: Color) -> Value {
    match color {
        Color::Reset => json!("reset"),
        Color::Black => json!("black"),
        Color::Red => json!("red"),
        Color::Green => json!("green"),
        Color::Yellow => json!("yellow"),
        Color::Blue => json!("blue"),
        Color::Magenta => json!("magenta"),
        Color::Cyan => json!("cyan"),
        Color::Gray => json!("gray"),
        Color::DarkGray => json!("dark_gray"),
        Color::LightRed => json!("light_red"),
        Color::LightGreen => json!("light_green"),
        Color::LightYellow => json!("light_yellow"),
        Color::LightBlue => json!("light_blue"),
        Color::LightMagenta => json!("light_magenta"),
        Color::LightCyan => json!("light_cyan"),
        Color::White => json!("white"),
        Color::Rgb(r, g, b) => json!({ "rgb": [r, g, b] }),
        Color::Indexed(i) => json!({ "indexed": i }),
    }
}

fn color_from_calls(calls: &Value) -> Result<Color> {
    let calls = calls
        .as_array()
        .ok_or_else(|| anyhow!("color calls must be an array"))?;
    let mut color: Option<Color> = None;

    for call in calls {
        let obj = call
            .as_object()
            .ok_or_else(|| anyhow!("color call must be an object"))?;
        let method = obj
            .get("method")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("color call missing string method"))?;

        color = Some(match method {
            "from_str" | "parse" | "name" => {
                let value = obj
                    .get("value")
                    .or_else(|| obj.get("name"))
                    .ok_or_else(|| anyhow!("{method} call requires value/name"))?;
                color_from_string_value(value, method)?
            }
            "indexed" | "index" => {
                let value = obj
                    .get("value")
                    .or_else(|| obj.get("indexed"))
                    .or_else(|| obj.get("index"))
                    .ok_or_else(|| anyhow!("{method} call requires value/indexed/index"))?;
                indexed_from_value(value)?
            }
            "rgb" => {
                if let Some(value) = obj.get("value") {
                    rgb_from_value(value)?
                } else {
                    rgb_from_value(&Value::Object(obj.clone()))?
                }
            }
            "hex" => {
                let value = obj
                    .get("value")
                    .or_else(|| obj.get("hex"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| anyhow!("hex call requires string value/hex"))?;
                color_from_hex(value)?
            }
            other => bail!("unknown Color schema method `{other}`"),
        });
    }

    color.ok_or_else(|| anyhow!("color calls array was empty"))
}

fn color_from_string_value(value: &Value, field: &str) -> Result<Color> {
    let s = value
        .as_str()
        .ok_or_else(|| anyhow!("color {field} must be a string"))?;
    color_from_name_or_hex(s)
}

fn color_from_name_or_hex(s: &str) -> Result<Color> {
    if s.trim_start().starts_with('#') {
        color_from_hex(s)
    } else {
        Color::from_str(s).map_err(|_| anyhow!("unknown color `{s}`"))
    }
}

fn color_from_hex(s: &str) -> Result<Color> {
    let hex = s.trim().strip_prefix('#').unwrap_or(s.trim());
    if hex.len() != 6 {
        bail!("hex color must have 6 digits, e.g. #ff8040");
    }
    let r = u8::from_str_radix(&hex[0..2], 16).context("invalid red hex component")?;
    let g = u8::from_str_radix(&hex[2..4], 16).context("invalid green hex component")?;
    let b = u8::from_str_radix(&hex[4..6], 16).context("invalid blue hex component")?;
    Ok(Color::Rgb(r, g, b))
}

fn indexed_from_value(value: &Value) -> Result<Color> {
    let i = value
        .as_u64()
        .ok_or_else(|| anyhow!("indexed color must be an unsigned integer"))?;
    let i = u8::try_from(i).context("indexed color must fit in u8")?;
    Ok(Color::Indexed(i))
}

fn rgb_from_value(value: &Value) -> Result<Color> {
    match value {
        Value::Array(items) => {
            if items.len() != 3 {
                bail!("rgb array must contain exactly 3 numbers");
            }
            Ok(Color::Rgb(
                json_u8(&items[0], "rgb[0]")?,
                json_u8(&items[1], "rgb[1]")?,
                json_u8(&items[2], "rgb[2]")?,
            ))
        }
        Value::Object(obj) => Ok(Color::Rgb(
            json_u8(
                obj.get("r")
                    .ok_or_else(|| anyhow!("rgb object missing r"))?,
                "r",
            )?,
            json_u8(
                obj.get("g")
                    .ok_or_else(|| anyhow!("rgb object missing g"))?,
                "g",
            )?,
            json_u8(
                obj.get("b")
                    .ok_or_else(|| anyhow!("rgb object missing b"))?,
                "b",
            )?,
        )),
        _ => bail!("rgb must be either [r,g,b] or {{r,g,b}}"),
    }
}

fn json_u8(value: &Value, field: &str) -> Result<u8> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{field} must be an unsigned integer"))?;
    u8::try_from(n).with_context(|| format!("{field} must fit in u8"))
}
