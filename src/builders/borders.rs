use anyhow::{Result, bail};
use ratatui::widgets::Borders;
use serde_json::Value;

/// Build Ratatui `Borders` from schema JSON.
///
/// Supported forms:
/// - "all", "none", "top", "right", "bottom", "left"
/// - "top|bottom" or "top,right,bottom"
/// - ["top", "bottom"]
/// - { "top": true, "left": true, "right": false }
pub fn borders_from_value(value: &Value) -> Result<Borders> {
    match value {
        Value::Null => Ok(Borders::NONE),
        Value::String(s) => borders_from_string(s),
        Value::Array(items) => {
            let mut out = Borders::NONE;
            for item in items {
                match item {
                    Value::String(name) => out |= border_from_name(name)?,
                    _ => bail!("borders array entries must be strings"),
                }
            }
            Ok(out)
        }
        Value::Object(obj) => {
            let mut out = Borders::NONE;
            for (key, val) in obj {
                let enabled = val
                    .as_bool()
                    .ok_or_else(|| anyhow::anyhow!("borders field `{key}` must be a boolean"))?;
                if enabled {
                    out |= border_from_name(key)?;
                }
            }
            Ok(out)
        }
        _ => bail!("borders must be a string, array, object, or null"),
    }
}

pub fn schema_borders_from_str(schema: &str) -> Result<Borders> {
    let value: Value = serde_json::from_str(schema)?;
    borders_from_value(&value)
}

pub fn borders_from_string(s: &str) -> Result<Borders> {
    let normalized = s.trim().to_ascii_lowercase();
    if normalized == "all" {
        return Ok(Borders::ALL);
    }
    if normalized == "none" || normalized == "empty" {
        return Ok(Borders::NONE);
    }

    let mut out = Borders::NONE;
    for part in normalized
        .split(|c| c == '|' || c == ',' || c == '+' || c == ' ')
        .filter(|p| !p.is_empty())
    {
        out |= border_from_name(part)?;
    }
    Ok(out)
}

pub fn border_from_name(name: &str) -> Result<Borders> {
    match name.trim().to_ascii_lowercase().as_str() {
        "all" => Ok(Borders::ALL),
        "none" | "empty" => Ok(Borders::NONE),
        "top" | "t" => Ok(Borders::TOP),
        "right" | "r" => Ok(Borders::RIGHT),
        "bottom" | "b" => Ok(Borders::BOTTOM),
        "left" | "l" => Ok(Borders::LEFT),
        other => bail!("unknown border side `{other}`"),
    }
}

pub fn borders_to_names(borders: Borders) -> Vec<&'static str> {
    if borders == Borders::ALL {
        return vec!["all"];
    }
    if borders == Borders::NONE {
        return vec!["none"];
    }

    let mut out = Vec::new();
    if borders.contains(Borders::TOP) {
        out.push("top");
    }
    if borders.contains(Borders::RIGHT) {
        out.push("right");
    }
    if borders.contains(Borders::BOTTOM) {
        out.push("bottom");
    }
    if borders.contains(Borders::LEFT) {
        out.push("left");
    }
    out
}
