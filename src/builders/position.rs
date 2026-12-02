use anyhow::{Result, bail};
use ratatui::widgets::TitlePosition;
use serde_json::{Value, json};

/// Build Ratatui `widgets::TitlePosition` from schema JSON.
///
/// This is the Block title-position enum, exposed as `Position` at the schema
/// level because schema users normally write `position: "top" | "bottom"`.
///
/// Supported forms:
/// - `"top" | "bottom"`
/// - `{ "position": "bottom" }`
/// - `{ "title_position": "top" }`
/// - `{ "method": "bottom" }`
pub fn title_position_from_value(value: &Value) -> Result<TitlePosition> {
    match value {
        Value::String(s) => title_position_from_name(s),
        Value::Object(obj) => {
            let Some(name) = obj
                .get("position")
                .or_else(|| obj.get("title_position"))
                .or_else(|| obj.get("value"))
                .or_else(|| obj.get("method"))
                .and_then(Value::as_str)
            else {
                bail!(
                    "position object requires `position`, `title_position`, `value`, or `method`"
                );
            };
            title_position_from_name(name)
        }
        _ => bail!("title position must be a string or object"),
    }
}

/// Alias with the shorter schema-facing name.
pub fn position_from_value(value: &Value) -> Result<TitlePosition> {
    title_position_from_value(value)
}

pub fn schema_position_from_str(schema: &str) -> Result<TitlePosition> {
    let value: Value = serde_json::from_str(schema)?;
    title_position_from_value(&value)
}

pub fn title_position_from_name(name: &str) -> Result<TitlePosition> {
    match normalize(name).as_str() {
        "top" | "above" => Ok(TitlePosition::Top),
        "bottom" | "below" => Ok(TitlePosition::Bottom),
        other => bail!("unknown TitlePosition `{other}`; expected top or bottom"),
    }
}

pub fn position_to_value(position: TitlePosition) -> Value {
    match position {
        TitlePosition::Top => json!("top"),
        TitlePosition::Bottom => json!("bottom"),
    }
}

fn normalize(input: &str) -> String {
    input.trim().to_ascii_lowercase().replace(['-', ' '], "_")
}
