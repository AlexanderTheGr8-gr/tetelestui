//! Schema builder for `rat_widget::clipper::Clipper`.
//!
//! Clipper renders in two stages: create a temporary clipping buffer, render
//! children into that buffer by layout key, then finish into the target buffer.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::{
    clipper::{Clipper, ClipperState},
    layout::GenericLayout,
    scrolled::Scroll,
};
use ratatui::Frame;
use ratatui_core::{
    buffer::Buffer,
    layout::{Alignment, Rect},
};
use serde_json::Value;
use std::borrow::Cow;

use crate::builders::{
    block::schema_block_from_value,
    paragraph::paragraph_from_schema,
    rat_widget_button::{rat_widget_button_state_from_value, schema_rat_widget_button_from_value},
    rat_widget_checkbox::{
        rat_widget_checkbox_state_from_value, schema_rat_widget_checkbox_from_value,
    },
    style::style_from_value,
};

pub type RatWidgetClipper = Clipper<'static, usize>;
pub type RatWidgetClipperState = ClipperState<usize>;

pub fn schema_rat_widget_clipper_from_str(schema: &str) -> Result<RatWidgetClipper> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget Clipper schema JSON")?;
    schema_rat_widget_clipper_from_value(&value)
}

pub fn schema_rat_widget_clipper_from_value(value: &Value) -> Result<RatWidgetClipper> {
    if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetClipper" | "rwClipper")
    ) {
        rat_widget_clipper_from_schema(value)
    } else {
        rat_widget_clipper_from_props(value)
    }
}

pub fn rat_widget_clipper_from_schema(schema: &Value) -> Result<RatWidgetClipper> {
    let props = schema.get("props").unwrap_or(&Value::Null);
    let mut widget = rat_widget_clipper_from_props(props)?;

    if let Some(layout) = layout_from_schema_or_props(schema)? {
        widget = widget.layout(layout);
    }

    Ok(widget)
}

pub fn rat_widget_clipper_from_props(props: &Value) -> Result<RatWidgetClipper> {
    let mut widget = Clipper::new();
    widget = apply_rat_widget_clipper_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_clipper_props(
    mut widget: RatWidgetClipper,
    props: &Value,
) -> Result<RatWidgetClipper> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Clipper props must be an object"))?;

    if let Some(v) = obj.get("layout") {
        widget = widget.layout(generic_layout_from_value(v)?);
    }
    if let Some(v) = obj.get("style") {
        widget = widget.style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("auto_label") {
        widget = widget.auto_label(bool_from_value(v, "auto_label")?);
    }
    if let Some(v) = obj.get("label_style") {
        widget = widget.label_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("label_alignment") {
        widget = widget.label_alignment(alignment_from_value(v, "label_alignment")?);
    }
    if let Some(v) = obj.get("block") {
        widget = widget.block(schema_block_from_value(v)?);
    }
    if let Some(v) = obj.get("scroll") {
        if bool_from_value(v, "scroll")? {
            widget = widget.scroll(Scroll::default());
        }
    }
    if let Some(v) = obj.get("hscroll") {
        if bool_from_value(v, "hscroll")? {
            widget = widget.hscroll(Scroll::default());
        }
    }
    if let Some(v) = obj.get("vscroll") {
        if bool_from_value(v, "vscroll")? {
            widget = widget.vscroll(Scroll::default());
        }
    }
    if let Some(v) = obj.get("buffer_uses_view_size") {
        if bool_from_value(v, "buffer_uses_view_size")? {
            widget = widget.buffer_uses_view_size();
        }
    }

    if let Some(calls) = obj.get("calls") {
        let calls = calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget Clipper calls must be an array"))?;

        for call in calls {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget Clipper call requires method/call"))?;

            widget = match normalize_name(method).as_str() {
                "layout" => widget.layout(generic_layout_from_value(value_arg(call, "layout")?)?),
                "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                "autolabel" => widget.auto_label(bool_from_value(
                    value_arg(call, "auto_label")?,
                    "auto_label",
                )?),
                "labelstyle" => {
                    widget.label_style(style_from_value(value_arg(call, "label_style")?)?)
                }
                "labelalignment" => widget.label_alignment(alignment_from_value(
                    value_arg(call, "label_alignment")?,
                    "label_alignment",
                )?),
                "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
                "scroll" => widget.scroll(Scroll::default()),
                "hscroll" => widget.hscroll(Scroll::default()),
                "vscroll" => widget.vscroll(Scroll::default()),
                "bufferusesviewsize" => widget.buffer_uses_view_size(),
                other => bail!("unknown rat-widget Clipper method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_clipper_state_from_value(value: &Value) -> Result<RatWidgetClipperState> {
    let obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let id = obj
        .and_then(|o| o.get("id"))
        .or_else(|| props_obj.and_then(|o| o.get("id")))
        .and_then(Value::as_str);

    let mut state = if let Some(id) = id {
        ClipperState::named(id)
    } else {
        ClipperState::new()
    };

    if let Some(layout) = layout_from_schema_or_props(value)? {
        state.set_layout(layout);
    }

    let state_value = obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    if let Some(state_obj) = state_value.and_then(Value::as_object) {
        if let Some(v) = state_obj.get("focused") {
            state.container.set(bool_from_value(v, "state.focused")?);
        }
        if let Some(v) = state_obj
            .get("horizontal_offset")
            .or_else(|| state_obj.get("x_offset"))
            .or_else(|| state_obj.get("x"))
        {
            state.set_horizontal_offset(usize_from_value(v, "state.horizontal_offset")?);
        }
        if let Some(v) = state_obj
            .get("vertical_offset")
            .or_else(|| state_obj.get("y_offset"))
            .or_else(|| state_obj.get("y"))
        {
            state.set_vertical_offset(usize_from_value(v, "state.vertical_offset")?);
        }
        if let Some(v) = state_obj.get("scroll_to") {
            state.scroll_to(usize_from_value(v, "state.scroll_to")?);
        }
    }

    if let Some(v) = obj
        .and_then(|o| o.get("focused"))
        .or_else(|| props_obj.and_then(|o| o.get("focused")))
    {
        state.container.set(bool_from_value(v, "focused")?);
    }

    Ok(state)
}

pub fn render_schema_rat_widget_clipper(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetClipperState,
) -> Result<()> {
    render_schema_rat_widget_clipper_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_clipper_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetClipperState,
) -> Result<()> {
    let widget = schema_rat_widget_clipper_from_value(schema_or_props)?;
    let mut clip_buf = widget.into_buffer(area, state);

    if let Some(children) = schema_or_props.get("children").and_then(Value::as_array) {
        for (index, child) in children.iter().enumerate() {
            let placement = child.get("placement").and_then(Value::as_object);
            let key = placement
                .and_then(|p| {
                    p.get("layout_key")
                        .or_else(|| p.get("key"))
                        .or_else(|| p.get("slot"))
                })
                .or_else(|| child.get("layout_key"))
                .or_else(|| child.get("key"))
                .or_else(|| child.get("slot"))
                .map(|v| usize_from_value(v, "child layout_key"))
                .transpose()?
                .unwrap_or(index);

            match child
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("rParagraph")
            {
                "RatatuiParagraph" | "rParagraph" => {
                    let widget = paragraph_from_schema(child)?;
                    clip_buf.render_widget(key, || widget);
                }
                "RatWidgetCheckbox" | "rwCheckbox" => {
                    let widget = schema_rat_widget_checkbox_from_value(child)?;
                    let mut child_state = rat_widget_checkbox_state_from_value(child)?;
                    clip_buf.render(key, || widget, &mut child_state);
                }
                "RatWidgetButton" | "rwButton" => {
                    let widget = schema_rat_widget_button_from_value(child)?;
                    let mut child_state = rat_widget_button_state_from_value(child)?;
                    clip_buf.render(key, || widget, &mut child_state);
                }
                other => bail!("unsupported Clipper child widget `{other}`"),
            }
        }
    }

    clip_buf.finish(buf, state);
    Ok(())
}

pub fn clipper_offsets_to_json(state: &RatWidgetClipperState) -> Value {
    serde_json::json!({
        "horizontal": state.horizontal_offset(),
        "vertical": state.vertical_offset()
    })
}

fn layout_from_schema_or_props(value: &Value) -> Result<Option<GenericLayout<usize>>> {
    if let Some(props_layout) = value
        .get("props")
        .and_then(|props| props.get("layout"))
        .or_else(|| value.get("layout"))
    {
        return Ok(Some(generic_layout_from_value(props_layout)?));
    }

    if let Some(children) = value.get("children").and_then(Value::as_array) {
        let mut layout = GenericLayout::new();
        for (index, child) in children.iter().enumerate() {
            let placement = child.get("placement").and_then(Value::as_object);
            let key = placement
                .and_then(|p| {
                    p.get("layout_key")
                        .or_else(|| p.get("key"))
                        .or_else(|| p.get("slot"))
                })
                .or_else(|| child.get("layout_key"))
                .or_else(|| child.get("key"))
                .or_else(|| child.get("slot"))
                .map(|v| usize_from_value(v, "child layout_key"))
                .transpose()?
                .unwrap_or(index);

            let rect = child
                .get("placement")
                .or_else(|| child.get("layout"))
                .or_else(|| child.get("rect"))
                .map(|v| rect_from_value(v, "child.layout"))
                .transpose()?
                .unwrap_or_else(|| Rect::new(0, index as u16 * 2, 24, 1));

            let label = child
                .get("label")
                .and_then(Value::as_str)
                .map(|s| Cow::Owned(s.to_string()));

            let label_area = placement
                .and_then(|p| p.get("label_area"))
                .or_else(|| child.get("label_area"))
                .map(|v| rect_from_value(v, "child.label_area"))
                .transpose()?
                .unwrap_or_default();

            layout.add(key, rect, label, label_area);
        }
        return Ok(Some(layout));
    }

    Ok(None)
}

fn generic_layout_from_value(value: &Value) -> Result<GenericLayout<usize>> {
    let entries = match value {
        Value::Array(items) => items,
        Value::Object(obj) => obj
            .get("widgets")
            .or_else(|| obj.get("items"))
            .or_else(|| obj.get("children"))
            .and_then(Value::as_array)
            .ok_or_else(|| {
                anyhow!("Clipper layout object requires widgets/items/children array")
            })?,
        _ => bail!("Clipper layout must be an array or object"),
    };

    let mut layout = GenericLayout::new();
    for (index, item) in entries.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| anyhow!("Clipper layout entry must be an object"))?;
        let key = obj
            .get("id")
            .or_else(|| obj.get("key"))
            .or_else(|| obj.get("slot"))
            .map(|v| usize_from_value(v, "layout key"))
            .transpose()?
            .unwrap_or(index);
        let rect = obj
            .get("rect")
            .or_else(|| obj.get("area"))
            .map(|v| rect_from_value(v, "layout.rect"))
            .transpose()?
            .unwrap_or_else(|| rect_from_object(obj, "layout entry"));
        let label = obj
            .get("label")
            .and_then(Value::as_str)
            .map(|s| Cow::Owned(s.to_string()));
        let label_area = obj
            .get("label_area")
            .map(|v| rect_from_value(v, "layout.label_area"))
            .transpose()?
            .unwrap_or_default();

        layout.add(key, rect, label, label_area);
    }

    Ok(layout)
}

fn rect_from_value(value: &Value, label: &str) -> Result<Rect> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("{label} must be an object"))?;
    Ok(rect_from_object(obj, label))
}

fn rect_from_object(obj: &serde_json::Map<String, Value>, label: &str) -> Rect {
    let x = obj.get("x").and_then(Value::as_u64).unwrap_or(0) as u16;
    let y = obj.get("y").and_then(Value::as_u64).unwrap_or(0) as u16;
    let width = obj
        .get("width")
        .or_else(|| obj.get("w"))
        .and_then(Value::as_u64)
        .unwrap_or_else(|| if label == "layout entry" { 20 } else { 0 }) as u16;
    let height = obj
        .get("height")
        .or_else(|| obj.get("h"))
        .and_then(Value::as_u64)
        .unwrap_or(1) as u16;
    Rect::new(x, y, width, height)
}

fn alignment_from_value(value: &Value, label: &str) -> Result<Alignment> {
    let text = value
        .as_str()
        .ok_or_else(|| anyhow!("{label} must be a string"))?
        .trim()
        .to_ascii_lowercase();

    match text.as_str() {
        "left" => Ok(Alignment::Left),
        "center" | "centre" | "centered" => Ok(Alignment::Center),
        "right" => Ok(Alignment::Right),
        other => bail!("unknown {label} `{other}`"),
    }
}

fn value_arg<'a>(call: &'a Value, name: &str) -> Result<&'a Value> {
    call.get(name)
        .or_else(|| call.get("value"))
        .ok_or_else(|| anyhow!("rat-widget Clipper `{name}` call requires `{name}` or `value`"))
}

fn bool_from_value(value: &Value, label: &str) -> Result<bool> {
    value
        .as_bool()
        .ok_or_else(|| anyhow!("{label} must be boolean"))
}

fn usize_from_value(value: &Value, label: &str) -> Result<usize> {
    value
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| anyhow!("{label} must be a usize integer"))
}

fn normalize_name(value: &str) -> String {
    value
        .trim()
        .to_ascii_lowercase()
        .replace(['_', '-', ' '], "")
}
