//! Schema helpers for `rat_widget::scrolled`.
//!
//! This is runtime support, not a widget builder. It exposes scroll metadata,
//! symbol sets, and schema-friendly scroll-state calculations.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::scrolled::{
    SCROLLBAR_DOUBLE_HORIZONTAL, SCROLLBAR_DOUBLE_VERTICAL, SCROLLBAR_HORIZONTAL,
    SCROLLBAR_VERTICAL, ScrollSymbols,
};
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RatWidgetScrollModel {
    pub offset: usize,
    pub page_len: usize,
    pub max_offset: usize,
    pub scroll_by: usize,
    pub overscroll_by: usize,
}

pub fn schema_rat_widget_scrolled_from_str(schema: &str) -> Result<Value> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget scrolled schema JSON")?;
    schema_rat_widget_scrolled_from_value(&value)
}

pub fn schema_rat_widget_scrolled_from_value(value: &Value) -> Result<Value> {
    rat_widget_scrolled_results_from_value(value)
}

pub fn rat_widget_scrolled_results_from_value(schema_or_props: &Value) -> Result<Value> {
    let props = scrolled_props(schema_or_props);
    let mut results = Vec::new();

    if let Some(ops) = props
        .get("ops")
        .or_else(|| props.get("calls"))
        .and_then(Value::as_array)
    {
        for op in ops {
            results.push(run_scrolled_op(op)?);
        }
    } else if props
        .get("op")
        .or_else(|| props.get("method"))
        .or_else(|| props.get("call"))
        .is_some()
    {
        results.push(run_scrolled_op(props)?);
    }

    Ok(Value::Array(results))
}

pub fn rat_widget_scroll_model_from_value(value: &Value) -> Result<RatWidgetScrollModel> {
    let page_len = usize_from_value(
        value
            .get("page_len")
            .or_else(|| value.get("page"))
            .unwrap_or(&Value::from(1)),
        "page_len",
    )?;
    let max_offset = usize_from_value(
        value
            .get("max_offset")
            .or_else(|| value.get("max"))
            .unwrap_or(&Value::from(0)),
        "max_offset",
    )?;
    let overscroll_by = usize_from_value(
        value
            .get("overscroll_by")
            .or_else(|| value.get("overscroll"))
            .unwrap_or(&Value::from(0)),
        "overscroll_by",
    )?;
    let scroll_by = value
        .get("scroll_by")
        .or_else(|| value.get("step"))
        .map(|v| usize_from_value(v, "scroll_by"))
        .transpose()?
        .unwrap_or_else(|| (page_len / 10).max(1));
    let offset = usize_from_value(value.get("offset").unwrap_or(&Value::from(0)), "offset")?
        .min(max_offset.saturating_add(overscroll_by));

    Ok(RatWidgetScrollModel {
        offset,
        page_len,
        max_offset,
        scroll_by,
        overscroll_by,
    })
}

pub fn rat_widget_scroll_model_to_json(model: &RatWidgetScrollModel) -> Value {
    json!({
        "offset": model.offset,
        "page_len": model.page_len,
        "max_offset": model.max_offset,
        "scroll_by": model.scroll_by,
        "overscroll_by": model.overscroll_by
    })
}

pub fn rat_widget_scroll_step(model: &mut RatWidgetScrollModel, delta: isize) {
    let limit = model.max_offset.saturating_add(model.overscroll_by);
    if delta < 0 {
        model.offset = model
            .offset
            .saturating_sub(delta.unsigned_abs().saturating_mul(model.scroll_by));
    } else {
        model.offset = model
            .offset
            .saturating_add(delta as usize * model.scroll_by)
            .min(limit);
    }
}

pub fn rat_widget_scroll_symbols_to_json(name: &str) -> Result<Value> {
    let symbols = match normalize_name(name).as_str() {
        "vertical" | "singlevertical" => SCROLLBAR_VERTICAL,
        "horizontal" | "singlehorizontal" => SCROLLBAR_HORIZONTAL,
        "doublevertical" => SCROLLBAR_DOUBLE_VERTICAL,
        "doublehorizontal" => SCROLLBAR_DOUBLE_HORIZONTAL,
        other => bail!("unknown rat-widget scrolled symbol set `{other}`"),
    };
    Ok(symbols_to_json(symbols))
}

fn scrolled_props(value: &Value) -> &Value {
    value
}

fn run_scrolled_op(op: &Value) -> Result<Value> {
    let name =
        op_name(op).ok_or_else(|| anyhow!("rat-widget scrolled op requires op/method/call"))?;

    match normalize_name(name).as_str() {
        "state" | "model" => {
            let model = rat_widget_scroll_model_from_value(op)?;
            Ok(json!({ "op": "scroll_model", "value": rat_widget_scroll_model_to_json(&model) }))
        }
        "scrollby" | "step" => {
            let mut model = rat_widget_scroll_model_from_value(op)?;
            let delta = isize_from_value(op.get("delta").unwrap_or(&Value::from(1)), "delta")?;
            rat_widget_scroll_step(&mut model, delta);
            Ok(json!({ "op": "scroll_by", "value": rat_widget_scroll_model_to_json(&model) }))
        }
        "symbols" | "symbolset" => {
            let name = op
                .get("name")
                .or_else(|| op.get("value"))
                .and_then(Value::as_str)
                .unwrap_or("vertical");
            Ok(json!({ "op": "symbols", "value": rat_widget_scroll_symbols_to_json(name)? }))
        }
        other => bail!("unknown rat-widget scrolled op `{other}`"),
    }
}

fn symbols_to_json(symbols: ScrollSymbols) -> Value {
    json!({
        "track": symbols.track,
        "thumb": symbols.thumb,
        "begin": symbols.begin,
        "end": symbols.end,
        "min": symbols.min
    })
}

fn op_name(op: &Value) -> Option<&str> {
    op.get("op")
        .or_else(|| op.get("method"))
        .or_else(|| op.get("call"))
        .and_then(Value::as_str)
}

fn usize_from_value(value: &Value, label: &str) -> Result<usize> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{label} must be usize"))?;
    usize::try_from(n).map_err(|_| anyhow!("{label} out of usize range"))
}

fn isize_from_value(value: &Value, label: &str) -> Result<isize> {
    let n = value
        .as_i64()
        .ok_or_else(|| anyhow!("{label} must be isize"))?;
    isize::try_from(n).map_err(|_| anyhow!("{label} out of isize range"))
}

fn normalize_name(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
