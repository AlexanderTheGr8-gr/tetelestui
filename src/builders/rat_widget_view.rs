//! Schema builder for `rat_widget::view::View`.
//!
//! View renders children into rat-widget's view buffer and finishes into the
//! caller buffer. Child rendering stays normal rat-widget/Ratatui rendering.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::{
    scrolled::Scroll,
    view::{View, ViewState},
};
use ratatui::Frame;
use ratatui_core::{
    buffer::Buffer,
    layout::{Rect, Size},
};
use serde_json::Value;

use crate::builders::{
    block::schema_block_from_value,
    paragraph::paragraph_from_schema,
    rat_widget_button::{rat_widget_button_state_from_value, schema_rat_widget_button_from_value},
    rat_widget_checkbox::{
        rat_widget_checkbox_state_from_value, schema_rat_widget_checkbox_from_value,
    },
    style::style_from_value,
};

pub type RatWidgetView = View<'static>;
pub type RatWidgetViewState = ViewState;

pub fn schema_rat_widget_view_from_str(schema: &str) -> Result<RatWidgetView> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget View schema JSON")?;
    schema_rat_widget_view_from_value(&value)
}

pub fn schema_rat_widget_view_from_value(value: &Value) -> Result<RatWidgetView> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetView" | "rwView")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_view_from_props(props)
}

pub fn rat_widget_view_from_props(props: &Value) -> Result<RatWidgetView> {
    let mut widget = View::new();
    widget = apply_rat_widget_view_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_view_props(
    mut widget: RatWidgetView,
    props: &Value,
) -> Result<RatWidgetView> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget View props must be an object"))?;

    if let Some(v) = obj.get("layout") {
        widget = widget.layout(rect_from_value(v, "layout")?);
    }
    if let Some(v) = obj.get("view_width").or_else(|| obj.get("width")) {
        widget = widget.view_width(u16_from_value(v, "view_width")?);
    }
    if let Some(v) = obj.get("view_height").or_else(|| obj.get("height")) {
        widget = widget.view_height(u16_from_value(v, "view_height")?);
    }
    if let Some(v) = obj.get("view_x").or_else(|| obj.get("x")) {
        widget = widget.view_x(u16_from_value(v, "view_x")?);
    }
    if let Some(v) = obj.get("view_y").or_else(|| obj.get("y")) {
        widget = widget.view_y(u16_from_value(v, "view_y")?);
    }
    if let Some(v) = obj.get("view_size").or_else(|| obj.get("size")) {
        widget = widget.view_size(size_from_value(v, "view_size")?);
    }
    if let Some(v) = obj.get("style") {
        widget = widget.style(style_from_value(v)?);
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

    if let Some(calls) = obj.get("calls") {
        for call in array_from_value(calls, "rat-widget View calls")? {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget View call requires method/call"))?;

            widget = match normalize_name(method).as_str() {
                "layout" => widget.layout(rect_from_value(value_arg(call, "layout")?, "layout")?),
                "viewwidth" | "width" => widget.view_width(u16_from_value(
                    value_arg(call, "view_width")?,
                    "view_width",
                )?),
                "viewheight" | "height" => widget.view_height(u16_from_value(
                    value_arg(call, "view_height")?,
                    "view_height",
                )?),
                "viewx" | "x" => {
                    widget.view_x(u16_from_value(value_arg(call, "view_x")?, "view_x")?)
                }
                "viewy" | "y" => {
                    widget.view_y(u16_from_value(value_arg(call, "view_y")?, "view_y")?)
                }
                "viewsize" | "size" => {
                    widget.view_size(size_from_value(value_arg(call, "view_size")?, "view_size")?)
                }
                "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
                "scroll" => widget.scroll(Scroll::default()),
                "hscroll" => widget.hscroll(Scroll::default()),
                "vscroll" => widget.vscroll(Scroll::default()),
                other => bail!("unknown rat-widget View method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_view_state_from_value(value: &Value) -> Result<RatWidgetViewState> {
    let obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();
    let mut state = ViewState::default();

    let state_value = obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    if let Some(state_obj) = state_value.and_then(Value::as_object) {
        apply_view_state_object(&mut state, state_obj)?;
    }

    if let Some(v) = obj
        .and_then(|o| o.get("focused"))
        .or_else(|| props_obj.and_then(|o| o.get("focused")))
    {
        state.focus.set(bool_from_value(v, "focused")?);
    }

    Ok(state)
}

pub fn render_schema_rat_widget_view(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetViewState,
) -> Result<()> {
    render_schema_rat_widget_view_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_view_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetViewState,
) -> Result<()> {
    let widget = schema_rat_widget_view_from_value(schema_or_props)?;
    let mut view_buf = widget.into_buffer(area, state);

    if let Some(children) = schema_or_props.get("children").and_then(Value::as_array) {
        for (index, child) in children.iter().enumerate() {
            let child_area = child
                .get("layout")
                .or_else(|| child.get("rect"))
                .or_else(|| child.get("area"))
                .map(|v| rect_from_value(v, "child.layout"))
                .transpose()?
                .unwrap_or_else(|| Rect::new(0, index as u16 * 2, 40, 1));

            match child
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("rParagraph")
            {
                "RatatuiParagraph" | "rParagraph" => {
                    let widget = paragraph_from_schema(child)?;
                    view_buf.render_widget(widget, child_area);
                }
                "RatWidgetCheckbox" | "rwCheckbox" => {
                    let widget = schema_rat_widget_checkbox_from_value(child)?;
                    let mut child_state = rat_widget_checkbox_state_from_value(child)?;
                    view_buf.render(widget, child_area, &mut child_state);
                }
                "RatWidgetButton" | "rwButton" => {
                    let widget = schema_rat_widget_button_from_value(child)?;
                    let mut child_state = rat_widget_button_state_from_value(child)?;
                    view_buf.render(widget, child_area, &mut child_state);
                }
                other => bail!("unsupported View child widget `{other}`"),
            }
        }
    }

    view_buf.finish(buf, state);
    Ok(())
}

pub fn view_offsets_to_json(state: &RatWidgetViewState) -> Value {
    serde_json::json!({
        "horizontal": state.horizontal_offset(),
        "vertical": state.vertical_offset()
    })
}

pub fn set_view_offsets_from_json(state: &mut RatWidgetViewState, value: &Value) -> Result<()> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("View offsets must be an object"))?;
    if let Some(v) = obj.get("horizontal").or_else(|| obj.get("x")) {
        state.set_horizontal_offset(usize_from_value(v, "horizontal")?);
    }
    if let Some(v) = obj.get("vertical").or_else(|| obj.get("y")) {
        state.set_vertical_offset(usize_from_value(v, "vertical")?);
    }
    Ok(())
}

fn apply_view_state_object(
    state: &mut RatWidgetViewState,
    obj: &serde_json::Map<String, Value>,
) -> Result<()> {
    if let Some(v) = obj.get("focused") {
        state.focus.set(bool_from_value(v, "state.focused")?);
    }
    if let Some(v) = obj
        .get("horizontal_offset")
        .or_else(|| obj.get("x_offset"))
        .or_else(|| obj.get("x"))
    {
        state.set_horizontal_offset(usize_from_value(v, "state.horizontal_offset")?);
    }
    if let Some(v) = obj
        .get("vertical_offset")
        .or_else(|| obj.get("y_offset"))
        .or_else(|| obj.get("y"))
    {
        state.set_vertical_offset(usize_from_value(v, "state.vertical_offset")?);
    }
    if let Some(v) = obj.get("show_area") {
        state.show_area(rect_from_value(v, "state.show_area")?);
    }
    Ok(())
}

fn rect_from_value(value: &Value, label: &str) -> Result<Rect> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("{label} must be an object"))?;
    Ok(Rect::new(
        u16_from_value(obj.get("x").unwrap_or(&Value::from(0)), "rect.x")?,
        u16_from_value(obj.get("y").unwrap_or(&Value::from(0)), "rect.y")?,
        u16_from_value(
            obj.get("width")
                .or_else(|| obj.get("w"))
                .unwrap_or(&Value::from(0)),
            "rect.width",
        )?,
        u16_from_value(
            obj.get("height")
                .or_else(|| obj.get("h"))
                .unwrap_or(&Value::from(0)),
            "rect.height",
        )?,
    ))
}

fn size_from_value(value: &Value, label: &str) -> Result<Size> {
    match value {
        Value::Array(items) if items.len() == 2 => Ok(Size::new(
            u16_from_value(&items[0], label)?,
            u16_from_value(&items[1], label)?,
        )),
        Value::Object(obj) => Ok(Size::new(
            u16_from_value(
                obj.get("width")
                    .or_else(|| obj.get("w"))
                    .unwrap_or(&Value::from(0)),
                label,
            )?,
            u16_from_value(
                obj.get("height")
                    .or_else(|| obj.get("h"))
                    .unwrap_or(&Value::from(0)),
                label,
            )?,
        )),
        _ => bail!("{label} must be [width,height] or object {{width,height}}"),
    }
}

fn value_arg<'a>(call: &'a Value, name: &str) -> Result<&'a Value> {
    call.get(name)
        .or_else(|| call.get("value"))
        .ok_or_else(|| anyhow!("rat-widget View `{name}` call requires `{name}` or `value`"))
}

fn array_from_value<'a>(value: &'a Value, label: &str) -> Result<&'a [Value]> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| anyhow!("{label} must be an array"))
}

fn bool_from_value(value: &Value, label: &str) -> Result<bool> {
    value
        .as_bool()
        .ok_or_else(|| anyhow!("{label} must be boolean"))
}

fn usize_from_value(value: &Value, label: &str) -> Result<usize> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{label} must be a non-negative integer"))?;
    usize::try_from(n).map_err(|_| anyhow!("{label} must fit in usize"))
}

fn u16_from_value(value: &Value, label: &str) -> Result<u16> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{label} must be a non-negative integer"))?;
    u16::try_from(n).map_err(|_| anyhow!("{label} must fit in u16"))
}

fn normalize_name(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '_' | '-' | ' ' | ':'))
        .flat_map(char::to_lowercase)
        .collect()
}
