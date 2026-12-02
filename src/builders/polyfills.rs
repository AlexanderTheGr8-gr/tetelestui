use anyhow::{Result, bail};
use serde_json::{Value, json};

/// polyfills.rs is not a widget file and has no public schema-facing Ratatui API.
/// This module is only a tiny value-call adapter mirroring the operations in that file:
/// mul_add, round, floor, sin, cos.
///
/// It is useful as a proof that non-widget value functions can also be schema-called,
/// but it is not part of the TUI widget builder layer.
pub fn polyfill_call_from_schema(schema: &Value) -> Result<Value> {
    let obj = schema
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("polyfill call must be an object"))?;

    let method = obj
        .get("method")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("polyfill call requires method"))?;

    match method {
        "mul_add" => {
            let value = f64_field(obj, "value")?;
            let a = f64_field(obj, "a")?;
            let b = f64_field(obj, "b")?;
            Ok(json!(value.mul_add(a, b)))
        }
        "round" => Ok(json!(f64_field(obj, "value")?.round())),
        "floor" => Ok(json!(f64_field(obj, "value")?.floor())),
        "sin" => Ok(json!(f64_field(obj, "value")?.sin())),
        "cos" => Ok(json!(f64_field(obj, "value")?.cos())),
        other => bail!("unknown polyfill method `{other}`"),
    }
}

fn f64_field(obj: &serde_json::Map<String, Value>, key: &str) -> Result<f64> {
    obj.get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| anyhow::anyhow!("polyfill field `{key}` must be a number"))
}
