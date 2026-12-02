//! Schema helpers for `rat_widget::layout`.
//!
//! This is runtime support, not a widget builder. It exposes schema-friendly
//! conversions for `FormLabel`/`FormWidget` and a deterministic form preview.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::layout::{FormLabel, FormWidget};
use ratatui_core::layout::Rect;
use serde_json::{Value, json};

#[derive(Debug, Clone)]
pub struct RatWidgetLayoutRow {
    pub id: String,
    pub label: Rect,
    pub widget: Rect,
}

pub fn schema_rat_widget_layout_from_str(schema: &str) -> Result<Value> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget layout schema JSON")?;
    schema_rat_widget_layout_from_value(&value)
}

pub fn schema_rat_widget_layout_from_value(value: &Value) -> Result<Value> {
    rat_widget_layout_results_from_value(value)
}

pub fn rat_widget_layout_results_from_value(schema_or_props: &Value) -> Result<Value> {
    let props = layout_props(schema_or_props);
    let mut results = Vec::new();

    if let Some(ops) = props
        .get("ops")
        .or_else(|| props.get("calls"))
        .and_then(Value::as_array)
    {
        for op in ops {
            results.push(run_layout_op(op)?);
        }
    } else if props
        .get("op")
        .or_else(|| props.get("method"))
        .or_else(|| props.get("call"))
        .is_some()
    {
        results.push(run_layout_op(props)?);
    }

    Ok(Value::Array(results))
}

pub fn rat_widget_form_label_from_value(value: &Value) -> Result<FormLabel> {
    if value.is_null() {
        return Ok(FormLabel::None);
    }
    if let Some(text) = value.as_str() {
        return Ok(FormLabel::String(text.to_string()));
    }
    let kind = value
        .get("kind")
        .or_else(|| value.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("string");
    match normalize_name(kind).as_str() {
        "none" => Ok(FormLabel::None),
        "string" | "str" | "text" => Ok(FormLabel::String(
            value
                .get("text")
                .or_else(|| value.get("value"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        )),
        "width" => Ok(FormLabel::Width(u16_from_value(
            value
                .get("width")
                .or_else(|| value.get("value"))
                .unwrap_or(&Value::from(0)),
            "label.width",
        )?)),
        "size" => Ok(FormLabel::Size(
            u16_from_value(
                value
                    .get("width")
                    .or_else(|| value.get("w"))
                    .unwrap_or(&Value::from(0)),
                "label.width",
            )?,
            u16_from_value(
                value
                    .get("height")
                    .or_else(|| value.get("h"))
                    .unwrap_or(&Value::from(1)),
                "label.height",
            )?,
        )),
        other => bail!("unknown rat-widget layout label `{other}`"),
    }
}

pub fn rat_widget_form_widget_from_value(value: &Value) -> Result<FormWidget> {
    if value.is_null() {
        return Ok(FormWidget::None);
    }
    let kind = value
        .get("kind")
        .or_else(|| value.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("size");
    let width = u16_from_value(
        value
            .get("width")
            .or_else(|| value.get("w"))
            .unwrap_or(&Value::from(0)),
        "widget.width",
    )?;
    let height = u16_from_value(
        value
            .get("height")
            .or_else(|| value.get("h"))
            .unwrap_or(&Value::from(1)),
        "widget.height",
    )?;

    match normalize_name(kind).as_str() {
        "none" => Ok(FormWidget::None),
        "width" => Ok(FormWidget::Width(width)),
        "size" => Ok(FormWidget::Size(width, height)),
        "stretchy" => Ok(FormWidget::StretchY(width, height)),
        "wide" => Ok(FormWidget::Wide(width, height)),
        "stretchx" => Ok(FormWidget::StretchX(width, height)),
        "widestretchx" => Ok(FormWidget::WideStretchX(width, height)),
        "stretchxy" => Ok(FormWidget::StretchXY(width, height)),
        "widestretchxy" => Ok(FormWidget::WideStretchXY(width, height)),
        other => bail!("unknown rat-widget layout widget `{other}`"),
    }
}

pub fn rat_widget_layout_preview_from_value(value: &Value) -> Result<Value> {
    let area = rect_from_value(
        value
            .get("area")
            .unwrap_or(&json!({ "x": 0, "y": 0, "width": 60, "height": 20 })),
        "area",
    )?;
    let spacing = u16_from_value(value.get("spacing").unwrap_or(&Value::from(1)), "spacing")?;
    let rows = value
        .get("rows")
        .or_else(|| value.get("widgets"))
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("layout preview requires rows/widgets array"))?;

    let mut label_width = 0u16;
    let mut prepared = Vec::new();
    for row in rows {
        let id = row
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("widget")
            .to_string();
        let label = rat_widget_form_label_from_value(row.get("label").unwrap_or(&Value::Null))?;
        let widget = rat_widget_form_widget_from_value(
            row.get("widget")
                .unwrap_or(&json!({ "kind": "stretch_x", "width": 10, "height": 1 })),
        )?;
        label_width = label_width.max(label_width_hint(&label));
        prepared.push((id, label, widget));
    }

    let mut y = area.y;
    let mut out = Vec::new();
    for (id, label, widget) in prepared {
        let h = label_height_hint(&label).max(widget_height_hint(&widget));
        let label_area = if label_width == 0 {
            Rect::default()
        } else {
            Rect::new(
                area.x,
                y,
                label_width,
                h.min(area.bottom().saturating_sub(y)),
            )
        };
        let widget_x = area
            .x
            .saturating_add(label_width)
            .saturating_add(if label_width == 0 { 0 } else { spacing });
        let widget_w = area
            .right()
            .saturating_sub(widget_x)
            .min(widget_width_hint(&widget).max(area.right().saturating_sub(widget_x)));
        let widget_area = Rect::new(
            widget_x,
            y,
            widget_w,
            h.min(area.bottom().saturating_sub(y)),
        );
        out.push(RatWidgetLayoutRow {
            id,
            label: label_area,
            widget: widget_area,
        });
        y = y.saturating_add(h).saturating_add(spacing);
        if y >= area.bottom() {
            break;
        }
    }

    Ok(json!({
        "area": rect_to_json(area),
        "label_width": label_width,
        "rows": out.iter().map(row_to_json).collect::<Vec<_>>()
    }))
}

fn layout_props(value: &Value) -> &Value {
    value
}

fn run_layout_op(op: &Value) -> Result<Value> {
    let name =
        op_name(op).ok_or_else(|| anyhow!("rat-widget layout op requires op/method/call"))?;
    match normalize_name(name).as_str() {
        "preview" | "formpreview" | "layoutform" => {
            Ok(json!({ "op": "form_preview", "value": rat_widget_layout_preview_from_value(op)? }))
        }
        "label" | "formlabel" => Ok(
            json!({ "op": "form_label", "value": format!("{:?}", rat_widget_form_label_from_value(op.get("value").unwrap_or(op))?) }),
        ),
        "widget" | "formwidget" => Ok(
            json!({ "op": "form_widget", "value": format!("{:?}", rat_widget_form_widget_from_value(op.get("value").unwrap_or(op))?) }),
        ),
        other => bail!("unknown rat-widget layout op `{other}`"),
    }
}

fn label_width_hint(label: &FormLabel) -> u16 {
    match label {
        FormLabel::None => 0,
        FormLabel::Str(text) => text.chars().count() as u16,
        FormLabel::String(text) => text.chars().count() as u16,
        FormLabel::Width(width) => *width,
        FormLabel::Size(width, _) => *width,
    }
}

fn label_height_hint(label: &FormLabel) -> u16 {
    match label {
        FormLabel::None => 0,
        FormLabel::Size(_, height) => *height,
        _ => 1,
    }
}

fn widget_width_hint(widget: &FormWidget) -> u16 {
    match widget {
        FormWidget::None => 0,
        FormWidget::Width(width) => *width,
        FormWidget::Size(width, _) => *width,
        FormWidget::StretchY(width, _) => *width,
        FormWidget::Wide(width, _) => *width,
        FormWidget::StretchX(width, _) => *width,
        FormWidget::WideStretchX(width, _) => *width,
        FormWidget::StretchXY(width, _) => *width,
        FormWidget::WideStretchXY(width, _) => *width,
    }
}

fn widget_height_hint(widget: &FormWidget) -> u16 {
    match widget {
        FormWidget::None => 0,
        FormWidget::Width(_) => 1,
        FormWidget::Size(_, height) => *height,
        FormWidget::StretchY(_, height) => *height,
        FormWidget::Wide(_, height) => *height,
        FormWidget::StretchX(_, height) => *height,
        FormWidget::WideStretchX(_, height) => *height,
        FormWidget::StretchXY(_, height) => *height,
        FormWidget::WideStretchXY(_, height) => *height,
    }
}

fn op_name(op: &Value) -> Option<&str> {
    op.get("op")
        .or_else(|| op.get("method"))
        .or_else(|| op.get("call"))
        .and_then(Value::as_str)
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

fn rect_to_json(rect: Rect) -> Value {
    json!({ "x": rect.x, "y": rect.y, "width": rect.width, "height": rect.height })
}

fn row_to_json(row: &RatWidgetLayoutRow) -> Value {
    json!({ "id": row.id, "label": rect_to_json(row.label), "widget": rect_to_json(row.widget) })
}

fn u16_from_value(value: &Value, label: &str) -> Result<u16> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{label} must be u16"))?;
    u16::try_from(n).map_err(|_| anyhow!("{label} out of u16 range"))
}

fn normalize_name(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
