//! Schema builder for `rat_widget::hover::Hover`.
//!
//! `HoverState` owns a temporary buffer. Children render into that buffer, then
//! `Hover` copies it over the target buffer at the end of the frame.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::hover::{Hover, HoverState};
use ratatui::Frame;
use ratatui_core::{
    buffer::Buffer,
    layout::Rect,
    widgets::{StatefulWidget, Widget},
};
use serde_json::Value;

use crate::builders::{
    block::borrowed_schema_block_from_value, paragraph::borrowed_paragraph_from_schema,
};

pub type RatWidgetHover = Hover;
pub type RatWidgetHoverState = HoverState;

pub fn schema_rat_widget_hover_from_str(schema: &str) -> Result<RatWidgetHover> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget Hover schema JSON")?;
    schema_rat_widget_hover_from_value(&value)
}

pub fn schema_rat_widget_hover_from_value(value: &Value) -> Result<RatWidgetHover> {
    if value.is_object() {
        Ok(Hover::new())
    } else {
        bail!("rat-widget Hover schema must be an object")
    }
}

pub fn rat_widget_hover_state_from_value(_value: &Value) -> Result<RatWidgetHoverState> {
    Ok(HoverState::new())
}

pub fn render_schema_rat_widget_hover(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetHoverState,
) -> Result<()> {
    render_schema_rat_widget_hover_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_hover_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetHoverState,
) -> Result<()> {
    let _widget = schema_rat_widget_hover_from_value(schema_or_props)?;
    let props = schema_or_props.get("props").unwrap_or(schema_or_props);
    let hover_area = hover_area_from_value(props, area)?;

    {
        let hover_buf = state.buffer_mut(hover_area);
        render_hover_contents(hover_area, hover_buf, schema_or_props)?;
    }

    StatefulWidget::render(Hover::new(), area, buf, state);
    Ok(())
}

fn render_hover_contents(area: Rect, buf: &mut Buffer, schema_or_props: &Value) -> Result<()> {
    if let Some(children) = schema_or_props.get("children").and_then(Value::as_array) {
        for child in children {
            render_hover_child(area, buf, child)?;
        }
        return Ok(());
    }

    let props = schema_or_props.get("props").unwrap_or(schema_or_props);
    if props.get("text").or_else(|| props.get("content")).is_some() {
        let node = serde_json::json!({ "type": "rParagraph", "props": props });
        let widget = borrowed_paragraph_from_schema(&node)?;
        Widget::render(widget, area, buf);
    }

    Ok(())
}

fn render_hover_child(base: Rect, buf: &mut Buffer, child: &Value) -> Result<()> {
    let child_area = child
        .get("layout")
        .or_else(|| child.get("rect"))
        .map(|v| rect_from_value(v, "hover child layout"))
        .transpose()?
        .map(|rect| offset_rect(base, rect, absolute_rect(child)))
        .unwrap_or(base);

    match child
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("rParagraph")
    {
        "RatatuiBlock" | "rBlock" => {
            let widget = borrowed_schema_block_from_value(child)?;
            Widget::render(widget, child_area, buf);
        }
        "RatatuiParagraph" | "rParagraph" => {
            let widget = borrowed_paragraph_from_schema(child)?;
            Widget::render(widget, child_area, buf);
        }
        other => bail!("unsupported Hover child widget `{other}`"),
    }

    Ok(())
}

fn hover_area_from_value(props: &Value, fallback: Rect) -> Result<Rect> {
    if let Some(v) = props
        .get("area")
        .or_else(|| props.get("rect"))
        .or_else(|| props.get("layout"))
    {
        return rect_from_value(v, "hover area");
    }

    let obj = props.as_object();
    if obj
        .map(|o| {
            o.contains_key("x")
                || o.contains_key("y")
                || o.contains_key("width")
                || o.contains_key("height")
        })
        .unwrap_or(false)
    {
        return rect_from_value(props, "hover area");
    }

    Ok(fallback)
}

fn rect_from_value(value: &Value, label: &str) -> Result<Rect> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("{label} must be an object"))?;
    let x = obj.get("x").and_then(Value::as_u64).unwrap_or(0) as u16;
    let y = obj.get("y").and_then(Value::as_u64).unwrap_or(0) as u16;
    let width = obj
        .get("width")
        .or_else(|| obj.get("w"))
        .and_then(Value::as_u64)
        .unwrap_or(0) as u16;
    let height = obj
        .get("height")
        .or_else(|| obj.get("h"))
        .and_then(Value::as_u64)
        .unwrap_or(1) as u16;
    Ok(Rect::new(x, y, width, height))
}

fn offset_rect(base: Rect, rect: Rect, absolute: bool) -> Rect {
    if absolute {
        rect
    } else {
        Rect::new(
            base.x.saturating_add(rect.x),
            base.y.saturating_add(rect.y),
            rect.width,
            rect.height,
        )
    }
}

fn absolute_rect(value: &Value) -> bool {
    value
        .get("absolute")
        .or_else(|| value.get("absolute_area"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}
