//! Schema helpers for `rat_widget::reloc`.
//!
//! This is runtime support, not a widget builder. It exposes the rat-reloc
//! coordinate-shift and clipping helpers to schema/runtime callers.

use anyhow::{Context, Result, anyhow, bail};
use ratatui_core::layout::{Position, Rect};
use serde_json::{Value, json};

pub fn schema_rat_widget_reloc_from_str(schema: &str) -> Result<Value> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget reloc schema JSON")?;
    schema_rat_widget_reloc_from_value(&value)
}

pub fn schema_rat_widget_reloc_from_value(value: &Value) -> Result<Value> {
    rat_widget_reloc_results_from_value(value)
}

pub fn rat_widget_reloc_results_from_value(schema_or_props: &Value) -> Result<Value> {
    let props = reloc_props(schema_or_props);
    let mut results = Vec::new();

    if let Some(ops) = props
        .get("ops")
        .or_else(|| props.get("calls"))
        .and_then(Value::as_array)
    {
        for op in ops {
            results.push(run_reloc_op(op)?);
        }
    } else if props
        .get("op")
        .or_else(|| props.get("method"))
        .or_else(|| props.get("call"))
        .is_some()
    {
        results.push(run_reloc_op(props)?);
    }

    Ok(Value::Array(results))
}

pub fn rat_widget_reloc_area_from_value(value: &Value) -> Result<Value> {
    let area = rect_from_value(required(value, &["area", "rect"])?, "area")?;
    let shift = shift_from_value(required(value, &["shift", "offset"])?)?;
    let clip = rect_from_value(required(value, &["clip"])?, "clip")?;
    Ok(rect_to_json(rat_widget::reloc::relocate_area(
        area, shift, clip,
    )))
}

pub fn rat_widget_reloc_position_from_value(value: &Value) -> Result<Value> {
    let pos = position_from_value(required(value, &["position", "pos"])?)?;
    let shift = shift_from_value(required(value, &["shift", "offset"])?)?;
    let clip = rect_from_value(required(value, &["clip"])?, "clip")?;
    Ok(
        match rat_widget::reloc::relocate_position(pos, shift, clip) {
            Some(pos) => json!({ "position": position_to_json(pos), "clipped": false }),
            None => json!({ "position": null, "clipped": true }),
        },
    )
}

fn reloc_props(value: &Value) -> &Value {
    value
}

fn run_reloc_op(op: &Value) -> Result<Value> {
    let name = op_name(op).ok_or_else(|| anyhow!("rat-widget reloc op requires op/method/call"))?;

    match normalize_name(name).as_str() {
        "relocatearea" | "area" => Ok(json!({
            "op": "relocate_area",
            "value": rat_widget_reloc_area_from_value(op)?
        })),
        "relocateposition" | "position" | "pos" => Ok(json!({
            "op": "relocate_position",
            "value": rat_widget_reloc_position_from_value(op)?
        })),
        "darkoffset" | "relocatedarkoffset" => {
            let area = rect_from_value(required(op, &["area", "rect"])?, "area")?;
            let shift = shift_from_value(required(op, &["shift", "offset"])?)?;
            let clip = rect_from_value(required(op, &["clip"])?, "clip")?;
            let (x, y) = relocate_dark_offset(area, shift, clip);
            Ok(json!({ "op": "relocate_dark_offset", "value": { "x": x, "y": y } }))
        }
        other => bail!("unknown rat-widget reloc op `{other}`"),
    }
}

fn op_name(op: &Value) -> Option<&str> {
    op.get("op")
        .or_else(|| op.get("method"))
        .or_else(|| op.get("call"))
        .and_then(Value::as_str)
}

fn required<'a>(value: &'a Value, keys: &[&str]) -> Result<&'a Value> {
    for key in keys {
        if let Some(value) = value.get(*key) {
            return Ok(value);
        }
    }
    bail!("missing required property: {}", keys.join("/"))
}

fn rect_from_value(value: &Value, label: &str) -> Result<Rect> {
    Ok(Rect::new(
        u16_from_value(
            value.get("x").unwrap_or(&Value::from(0)),
            &format!("{label}.x"),
        )?,
        u16_from_value(
            value.get("y").unwrap_or(&Value::from(0)),
            &format!("{label}.y"),
        )?,
        u16_from_value(
            value
                .get("width")
                .or_else(|| value.get("w"))
                .unwrap_or(&Value::from(0)),
            &format!("{label}.width"),
        )?,
        u16_from_value(
            value
                .get("height")
                .or_else(|| value.get("h"))
                .unwrap_or(&Value::from(0)),
            &format!("{label}.height"),
        )?,
    ))
}

fn position_from_value(value: &Value) -> Result<Position> {
    Ok(Position::new(
        u16_from_value(value.get("x").unwrap_or(&Value::from(0)), "position.x")?,
        u16_from_value(value.get("y").unwrap_or(&Value::from(0)), "position.y")?,
    ))
}

fn shift_from_value(value: &Value) -> Result<(i16, i16)> {
    Ok((
        i16_from_value(
            value
                .get("x")
                .or_else(|| value.get("dx"))
                .unwrap_or(&Value::from(0)),
            "shift.x",
        )?,
        i16_from_value(
            value
                .get("y")
                .or_else(|| value.get("dy"))
                .unwrap_or(&Value::from(0)),
            "shift.y",
        )?,
    ))
}

fn relocate_dark_offset(area: Rect, shift: (i16, i16), clip: Rect) -> (u16, u16) {
    let relocated = Rect::new(
        area.x.saturating_add_signed(shift.0),
        area.y.saturating_add_signed(shift.1),
        area.width,
        area.height,
    );
    let clipped = relocated.intersection(clip);
    (
        clipped.x.saturating_sub(relocated.x),
        clipped.y.saturating_sub(relocated.y),
    )
}

fn rect_to_json(rect: Rect) -> Value {
    json!({ "x": rect.x, "y": rect.y, "width": rect.width, "height": rect.height })
}

fn position_to_json(pos: Position) -> Value {
    json!({ "x": pos.x, "y": pos.y })
}

fn u16_from_value(value: &Value, label: &str) -> Result<u16> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{label} must be u16"))?;
    u16::try_from(n).map_err(|_| anyhow!("{label} out of u16 range"))
}

fn i16_from_value(value: &Value, label: &str) -> Result<i16> {
    let n = value
        .as_i64()
        .ok_or_else(|| anyhow!("{label} must be i16"))?;
    i16::try_from(n).map_err(|_| anyhow!("{label} out of i16 range"))
}

fn normalize_name(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
