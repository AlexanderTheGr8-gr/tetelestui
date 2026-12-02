use anyhow::{Result, bail};
use ratatui::style::Modifier;
use serde_json::Value;

/// Build a Ratatui `Modifier` from schema JSON.
///
/// Supported forms:
/// - "bold"
/// - ["bold", "italic"]
/// - { "bold": true, "italic": true, "reversed": false }
/// - { "add": ["bold", "underlined"] }
pub fn modifier_from_value(value: &Value) -> Result<Modifier> {
    match value {
        Value::Null => Ok(Modifier::empty()),
        Value::String(name) => modifier_from_name(name),
        Value::Array(items) => {
            let mut out = Modifier::empty();
            for item in items {
                match item {
                    Value::String(name) => out |= modifier_from_name(name)?,
                    _ => bail!("modifier array entries must be strings"),
                }
            }
            Ok(out)
        }
        Value::Object(obj) => {
            if let Some(add) = obj.get("add") {
                return modifier_from_value(add);
            }

            let mut out = Modifier::empty();
            for (key, val) in obj {
                let enabled = val
                    .as_bool()
                    .ok_or_else(|| anyhow::anyhow!("modifier field `{key}` must be a boolean"))?;
                if enabled {
                    out |= modifier_from_name(key)?;
                }
            }
            Ok(out)
        }
        _ => bail!("modifier must be a string, array, object, or null"),
    }
}

pub fn schema_modifier_from_str(schema: &str) -> Result<Modifier> {
    let value: Value = serde_json::from_str(schema)?;
    modifier_from_value(&value)
}

pub fn modifier_from_name(name: &str) -> Result<Modifier> {
    match normalize(name).as_str() {
        "bold" => Ok(Modifier::BOLD),
        "dim" => Ok(Modifier::DIM),
        "italic" => Ok(Modifier::ITALIC),
        "underlined" | "underline" => Ok(Modifier::UNDERLINED),
        "slowblink" | "slow_blink" | "slow-blink" => Ok(Modifier::SLOW_BLINK),
        "rapidblink" | "rapid_blink" | "rapid-blink" => Ok(Modifier::RAPID_BLINK),
        "reversed" | "reverse" => Ok(Modifier::REVERSED),
        "hidden" => Ok(Modifier::HIDDEN),
        "crossedout" | "crossed_out" | "crossed-out" | "strikethrough" => Ok(Modifier::CROSSED_OUT),
        "none" | "empty" => Ok(Modifier::empty()),
        other => bail!("unknown modifier `{other}`"),
    }
}

pub fn modifier_to_names(modifier: Modifier) -> Vec<&'static str> {
    let mut out = Vec::new();
    if modifier.contains(Modifier::BOLD) {
        out.push("bold");
    }
    if modifier.contains(Modifier::DIM) {
        out.push("dim");
    }
    if modifier.contains(Modifier::ITALIC) {
        out.push("italic");
    }
    if modifier.contains(Modifier::UNDERLINED) {
        out.push("underlined");
    }
    if modifier.contains(Modifier::SLOW_BLINK) {
        out.push("slow_blink");
    }
    if modifier.contains(Modifier::RAPID_BLINK) {
        out.push("rapid_blink");
    }
    if modifier.contains(Modifier::REVERSED) {
        out.push("reversed");
    }
    if modifier.contains(Modifier::HIDDEN) {
        out.push("hidden");
    }
    if modifier.contains(Modifier::CROSSED_OUT) {
        out.push("crossed_out");
    }
    out
}

fn normalize(s: &str) -> String {
    s.trim().to_ascii_lowercase().replace(' ', "_")
}
