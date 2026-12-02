use anyhow::{Result, bail};
use ratatui::symbols::border;
use serde_json::Value;

/// Build Ratatui `symbols::border::Set<'static>` from schema JSON.
///
/// Supported forms:
/// - "plain"
/// - "rounded"
/// - "double"
/// - "thick"
/// - object with Set fields:
///   {
///     "top_left": "╭", "top_right": "╮",
///     "bottom_left": "╰", "bottom_right": "╯",
///     "vertical_left": "│", "vertical_right": "│",
///     "horizontal_top": "─", "horizontal_bottom": "─"
///   }
///
/// Custom strings are interned once per distinct value to satisfy the static
/// return type. Borrowed rendering paths should be preferred for changing text.
pub fn border_set_from_value(value: &Value) -> Result<border::Set<'static>> {
    match value {
        Value::String(name) => border_set_from_name(name),
        Value::Object(obj) => Ok(border::Set {
            top_left: static_str_field(obj, "top_left")?,
            top_right: static_str_field(obj, "top_right")?,
            bottom_left: static_str_field(obj, "bottom_left")?,
            bottom_right: static_str_field(obj, "bottom_right")?,
            vertical_left: static_str_field(obj, "vertical_left")?,
            vertical_right: static_str_field(obj, "vertical_right")?,
            horizontal_top: static_str_field(obj, "horizontal_top")?,
            horizontal_bottom: static_str_field(obj, "horizontal_bottom")?,
        }),
        _ => bail!("border set must be a string name or object"),
    }
}

pub fn schema_border_set_from_str(schema: &str) -> Result<border::Set<'static>> {
    let value: Value = serde_json::from_str(schema)?;
    border_set_from_value(&value)
}

pub fn border_set_from_name(name: &str) -> Result<border::Set<'static>> {
    match name.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "plain" | "single" | "normal" => Ok(border::PLAIN),
        "rounded" | "round" => Ok(border::ROUNDED),
        "double" => Ok(border::DOUBLE),
        "thick" | "bold" => Ok(border::THICK),
        other => bail!("unknown border set `{other}`"),
    }
}

fn static_str_field(obj: &serde_json::Map<String, Value>, key: &str) -> Result<&'static str> {
    match obj.get(key) {
        None => Ok(""),
        Some(Value::String(s)) => Ok(super::static_text::intern(s)),
        Some(_) => bail!("border set field `{key}` must be a string"),
    }
}
