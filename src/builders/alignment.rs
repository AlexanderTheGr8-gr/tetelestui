use anyhow::{Result, bail};
use ratatui::layout::HorizontalAlignment;
use serde_json::{Value, json};

/// Schema-facing alias for Ratatui's horizontal alignment enum.
///
/// In Ratatui 0.30 this type is named `HorizontalAlignment`; the old
/// `Alignment` name is kept by Ratatui as a compatibility alias.
pub type SchemaAlignment = HorizontalAlignment;

/// Build Ratatui `layout::HorizontalAlignment` from schema JSON.
///
/// Supported forms:
/// - `"left" | "center" | "right"`
/// - `{ "alignment": "center" }`
/// - `{ "horizontal": "right" }`
/// - `{ "method": "left_aligned" }`
pub fn alignment_from_value(value: &Value) -> Result<HorizontalAlignment> {
    match value {
        Value::String(s) => alignment_from_name(s),
        Value::Object(obj) => {
            let Some(name) = obj
                .get("alignment")
                .or_else(|| obj.get("horizontal_alignment"))
                .or_else(|| obj.get("horizontal"))
                .or_else(|| obj.get("value"))
                .or_else(|| obj.get("method"))
                .and_then(Value::as_str)
            else {
                bail!(
                    "alignment object requires `alignment`, `horizontal_alignment`, `horizontal`, `value`, or `method`"
                );
            };
            alignment_from_name(name)
        }
        _ => bail!("alignment must be a string or object"),
    }
}

pub fn schema_alignment_from_str(schema: &str) -> Result<HorizontalAlignment> {
    let value: Value = serde_json::from_str(schema)?;
    alignment_from_value(&value)
}

pub fn alignment_from_name(name: &str) -> Result<HorizontalAlignment> {
    match normalize(name).as_str() {
        "left" | "start" | "left_aligned" => Ok(HorizontalAlignment::Left),
        "center" | "centre" | "middle" | "centered" | "centred" => Ok(HorizontalAlignment::Center),
        "right" | "end" | "right_aligned" => Ok(HorizontalAlignment::Right),
        other => bail!("unknown Alignment `{other}`; expected left, center, or right"),
    }
}

pub fn alignment_to_value(alignment: HorizontalAlignment) -> Value {
    match alignment {
        HorizontalAlignment::Left => json!("left"),
        HorizontalAlignment::Center => json!("center"),
        HorizontalAlignment::Right => json!("right"),
    }
}

fn normalize(input: &str) -> String {
    input.trim().to_ascii_lowercase().replace(['-', ' '], "_")
}
