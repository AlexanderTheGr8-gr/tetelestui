use anyhow::{Result, bail};
use ratatui::symbols::merge::MergeStrategy;
use serde_json::{Value, json};

/// Build Ratatui `symbols::merge::MergeStrategy` from schema JSON.
///
/// Supported forms:
/// - `"replace" | "exact" | "fuzzy"`
/// - `{ "strategy": "exact" }`
/// - `{ "merge_strategy": "fuzzy" }`
/// - `{ "method": "exact" }`
/// - `null` => `MergeStrategy::Replace`
pub fn merge_strategy_from_value(value: &Value) -> Result<MergeStrategy> {
    match value {
        Value::Null => Ok(MergeStrategy::Replace),
        Value::String(s) => merge_strategy_from_name(s),
        Value::Object(obj) => {
            let Some(name) = obj
                .get("strategy")
                .or_else(|| obj.get("merge_strategy"))
                .or_else(|| obj.get("value"))
                .or_else(|| obj.get("method"))
                .and_then(Value::as_str)
            else {
                bail!(
                    "merge strategy object requires `strategy`, `merge_strategy`, `value`, or `method`"
                );
            };
            merge_strategy_from_name(name)
        }
        _ => bail!("merge strategy must be null, string, or object"),
    }
}

pub fn schema_merge_strategy_from_str(schema: &str) -> Result<MergeStrategy> {
    let value: Value = serde_json::from_str(schema)?;
    merge_strategy_from_value(&value)
}

pub fn merge_strategy_from_name(name: &str) -> Result<MergeStrategy> {
    match normalize(name).as_str() {
        "replace" | "default" => Ok(MergeStrategy::Replace),
        "exact" => Ok(MergeStrategy::Exact),
        "fuzzy" => Ok(MergeStrategy::Fuzzy),
        other => bail!("unknown MergeStrategy `{other}`; expected replace, exact, or fuzzy"),
    }
}

pub fn merge_strategy_to_value(strategy: MergeStrategy) -> Value {
    match strategy {
        MergeStrategy::Replace => json!("replace"),
        MergeStrategy::Exact => json!("exact"),
        MergeStrategy::Fuzzy => json!("fuzzy"),
    }
}

fn normalize(input: &str) -> String {
    input.trim().to_ascii_lowercase().replace(['-', ' '], "_")
}
