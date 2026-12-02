//! Schema helpers for `rat_widget::event`.
//!
//! This is runtime support, not a widget builder. It gives schema code a small,
//! serializable vocabulary for rat-widget event qualifiers/outcomes.

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RatWidgetEventQualifier {
    Regular,
    MouseOnly,
    ReadOnly,
    Dialog,
    Popup,
}

pub fn schema_rat_widget_event_from_str(schema: &str) -> Result<Value> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget event schema JSON")?;
    schema_rat_widget_event_from_value(&value)
}

pub fn schema_rat_widget_event_from_value(value: &Value) -> Result<Value> {
    rat_widget_event_results_from_value(value)
}

pub fn rat_widget_event_results_from_value(schema_or_props: &Value) -> Result<Value> {
    let props = event_props(schema_or_props);
    let mut results = Vec::new();

    if let Some(ops) = props
        .get("ops")
        .or_else(|| props.get("calls"))
        .and_then(Value::as_array)
    {
        for op in ops {
            results.push(run_event_op(op)?);
        }
    } else if props
        .get("op")
        .or_else(|| props.get("method"))
        .or_else(|| props.get("call"))
        .is_some()
    {
        results.push(run_event_op(props)?);
    }

    Ok(Value::Array(results))
}

pub fn rat_widget_event_qualifier_from_value(value: &Value) -> Result<RatWidgetEventQualifier> {
    match normalize_name(string_value(value, "qualifier")?).as_str() {
        "regular" => Ok(RatWidgetEventQualifier::Regular),
        "mouseonly" | "mouse" => Ok(RatWidgetEventQualifier::MouseOnly),
        "readonly" | "read" => Ok(RatWidgetEventQualifier::ReadOnly),
        "dialog" => Ok(RatWidgetEventQualifier::Dialog),
        "popup" => Ok(RatWidgetEventQualifier::Popup),
        other => bail!("unknown rat-widget event qualifier `{other}`"),
    }
}

pub fn rat_widget_event_qualifier_to_json(qualifier: RatWidgetEventQualifier) -> Value {
    json!({
        "qualifier": match qualifier {
            RatWidgetEventQualifier::Regular => "Regular",
            RatWidgetEventQualifier::MouseOnly => "MouseOnly",
            RatWidgetEventQualifier::ReadOnly => "ReadOnly",
            RatWidgetEventQualifier::Dialog => "Dialog",
            RatWidgetEventQualifier::Popup => "Popup",
        }
    })
}

pub fn rat_widget_event_consumed_to_json(consumed: bool) -> Value {
    json!({ "consumed": consumed })
}

fn event_props(value: &Value) -> &Value {
    value
}

fn run_event_op(op: &Value) -> Result<Value> {
    let name = op_name(op).ok_or_else(|| anyhow!("rat-widget event op requires op/method/call"))?;

    match normalize_name(name).as_str() {
        "qualifier" | "eventqualifier" => {
            let value = op
                .get("qualifier")
                .or_else(|| op.get("value"))
                .unwrap_or(op);
            Ok(rat_widget_event_qualifier_to_json(
                rat_widget_event_qualifier_from_value(value)?,
            ))
        }
        "consumed" => Ok(rat_widget_event_consumed_to_json(bool_from_value(
            op.get("consumed")
                .or_else(|| op.get("value"))
                .unwrap_or(&Value::Bool(false)),
            "consumed",
        )?)),
        other => bail!("unknown rat-widget event op `{other}`"),
    }
}

fn op_name(op: &Value) -> Option<&str> {
    op.get("op")
        .or_else(|| op.get("method"))
        .or_else(|| op.get("call"))
        .and_then(Value::as_str)
}

fn string_value<'a>(value: &'a Value, label: &str) -> Result<&'a str> {
    value
        .as_str()
        .or_else(|| value.get(label).and_then(Value::as_str))
        .or_else(|| value.get("value").and_then(Value::as_str))
        .ok_or_else(|| anyhow!("{label} must be a string"))
}

fn bool_from_value(value: &Value, label: &str) -> Result<bool> {
    value
        .as_bool()
        .ok_or_else(|| anyhow!("{label} must be boolean"))
}

fn normalize_name(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
