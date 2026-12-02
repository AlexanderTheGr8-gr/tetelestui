//! Schema builder for `rat_widget::form::Form`.
//!
//! `Form` is a two-stage rat-widget renderer: schema props build the `Form`,
//! and child nodes are rendered through the resulting `FormBuffer` by layout key.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::{
    form::{Form, FormState},
    layout::GenericLayout,
};
use ratatui::Frame;
use ratatui_core::{
    buffer::Buffer,
    layout::{Alignment, Rect, Size},
};
use serde_json::Value;
use std::borrow::Cow;

use crate::builders::{
    block::{borrowed_schema_block_from_value, schema_block_from_value},
    paragraph::borrowed_paragraph_from_schema,
    rat_widget_button::{rat_widget_button_state_from_value, schema_rat_widget_button_from_value},
    rat_widget_checkbox::{
        rat_widget_checkbox_state_from_value, schema_rat_widget_checkbox_from_value,
    },
    rat_widget_date_input::{
        rat_widget_date_input_state_from_value, schema_rat_widget_date_input_from_value,
    },
    rat_widget_paragraph::{
        rat_widget_paragraph_state_from_value, schema_rat_widget_paragraph_from_value,
    },
    style::style_from_value,
};

pub type RatWidgetForm = Form<'static, usize>;
pub type RatWidgetFormState = FormState<usize>;

pub fn schema_rat_widget_form_from_str(schema: &str) -> Result<RatWidgetForm> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget Form schema JSON")?;
    schema_rat_widget_form_from_value(&value)
}

pub fn schema_rat_widget_form_from_value(value: &Value) -> Result<RatWidgetForm> {
    if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetForm" | "rwForm")
    ) {
        rat_widget_form_from_schema(value)
    } else {
        rat_widget_form_from_props(value)
    }
}

pub(crate) fn borrowed_form_from_value(value: &Value) -> Result<Form<'_, usize>> {
    let is_node = matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetForm" | "rwForm")
    );
    let props = if is_node {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };
    let mut widget = apply_props_with(
        Form::new(),
        props,
        borrowed_schema_block_from_value,
        borrowed_str_from_value,
    )?;
    if is_node {
        if let Some(layout) = layout_from_schema_or_props(value)? {
            widget = widget.layout(layout);
        }
    }
    Ok(widget)
}

pub fn rat_widget_form_from_schema(schema: &Value) -> Result<RatWidgetForm> {
    let props = schema.get("props").unwrap_or(&Value::Null);
    let mut widget = rat_widget_form_from_props(props)?;

    if let Some(layout) = layout_from_schema_or_props(schema)? {
        widget = widget.layout(layout);
    }

    Ok(widget)
}

pub fn rat_widget_form_from_props(props: &Value) -> Result<RatWidgetForm> {
    let mut widget = Form::new();
    widget = apply_rat_widget_form_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_form_props(widget: RatWidgetForm, props: &Value) -> Result<RatWidgetForm> {
    apply_props_with(
        widget,
        props,
        schema_block_from_value,
        static_str_from_value,
    )
}

fn apply_props_with<'a, 'v>(
    mut widget: Form<'a, usize>,
    props: &'v Value,
    block: impl Fn(&'v Value) -> Result<ratatui::widgets::Block<'a>>,
    symbol: impl Fn(&'v Value, &str) -> Result<&'a str>,
) -> Result<Form<'a, usize>> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Form props must be an object"))?;

    if let Some(v) = obj.get("layout") {
        widget = widget.layout(generic_layout_from_value(v)?);
    }
    if let Some(v) = obj.get("style") {
        widget = widget.style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("nav_style").or_else(|| obj.get("navigation_style")) {
        widget = widget.nav_style(style_from_value(v)?);
    }
    if let Some(v) = obj
        .get("nav_hover_style")
        .or_else(|| obj.get("navigation_hover_style"))
    {
        widget = widget.nav_hover_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("show_navigation").or_else(|| obj.get("navigation")) {
        widget = widget.show_navigation(bool_from_value(v, "show_navigation")?);
    }
    if let Some(v) = obj.get("title_style") {
        widget = widget.title_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("block") {
        widget = widget.block(block(v)?);
    }
    if let Some(v) = obj.get("next_page_mark") {
        widget = widget.next_page_mark(symbol(v, "next_page_mark")?);
    }
    if let Some(v) = obj.get("prev_page_mark") {
        widget = widget.prev_page_mark(symbol(v, "prev_page_mark")?);
    }
    if let Some(v) = obj.get("first_page_mark") {
        widget = widget.first_page_mark(symbol(v, "first_page_mark")?);
    }
    if let Some(v) = obj.get("last_page_mark") {
        widget = widget.last_page_mark(symbol(v, "last_page_mark")?);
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

    if let Some(calls) = obj.get("calls") {
        let calls = calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget Form calls must be an array"))?;

        for call in calls {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget Form call requires method/call"))?;

            widget = match normalize_name(method).as_str() {
                "layout" => widget.layout(generic_layout_from_value(value_arg(call, "layout")?)?),
                "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                "navstyle" | "navigationstyle" => {
                    widget.nav_style(style_from_value(value_arg(call, "nav_style")?)?)
                }
                "navhoverstyle" | "navigationhoverstyle" => {
                    widget.nav_hover_style(style_from_value(value_arg(call, "nav_hover_style")?)?)
                }
                "shownavigation" | "navigation" => widget.show_navigation(bool_from_value(
                    value_arg(call, "show_navigation")?,
                    "show_navigation",
                )?),
                "titlestyle" => {
                    widget.title_style(style_from_value(value_arg(call, "title_style")?)?)
                }
                "block" => widget.block(block(value_arg(call, "block")?)?),
                "nextpagemark" => widget.next_page_mark(symbol(
                    value_arg(call, "next_page_mark")?,
                    "next_page_mark",
                )?),
                "prevpagemark" => widget.prev_page_mark(symbol(
                    value_arg(call, "prev_page_mark")?,
                    "prev_page_mark",
                )?),
                "firstpagemark" => widget.first_page_mark(symbol(
                    value_arg(call, "first_page_mark")?,
                    "first_page_mark",
                )?),
                "lastpagemark" => widget.last_page_mark(symbol(
                    value_arg(call, "last_page_mark")?,
                    "last_page_mark",
                )?),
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
                other => bail!("unknown rat-widget Form method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_form_state_from_value(value: &Value) -> Result<RatWidgetFormState> {
    let obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let id = obj
        .and_then(|o| o.get("id"))
        .or_else(|| props_obj.and_then(|o| o.get("id")))
        .and_then(Value::as_str);

    let mut state = if let Some(id) = id {
        FormState::named(id)
    } else {
        FormState::new()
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
        if let Some(v) = state_obj.get("page") {
            state.set_page(usize_from_value(v, "state.page")?);
        }
    }

    if let Some(v) = obj
        .and_then(|o| o.get("focused"))
        .or_else(|| props_obj.and_then(|o| o.get("focused")))
    {
        state.container.set(bool_from_value(v, "focused")?);
    }

    if let Some(v) = obj
        .and_then(|o| o.get("page"))
        .or_else(|| props_obj.and_then(|o| o.get("page")))
    {
        state.set_page(usize_from_value(v, "page")?);
    }

    Ok(state)
}

pub fn render_schema_rat_widget_form(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetFormState,
) -> Result<()> {
    render_schema_rat_widget_form_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_form_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetFormState,
) -> Result<()> {
    let widget = borrowed_form_from_value(schema_or_props)?;
    let mut form_buf = widget.into_buffer(area, buf, state);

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
                    let widget = borrowed_paragraph_from_schema(child)?;
                    form_buf.render_widget(key, || widget);
                }
                "RatWidgetParagraph" | "rwParagraph" => {
                    let widget = schema_rat_widget_paragraph_from_value(child)?;
                    let mut child_state = rat_widget_paragraph_state_from_value(child)?;
                    form_buf.render(key, || widget, &mut child_state);
                }
                "RatWidgetCheckbox" | "rwCheckbox" => {
                    let widget = schema_rat_widget_checkbox_from_value(child)?;
                    let mut child_state = rat_widget_checkbox_state_from_value(child)?;
                    form_buf.render(key, || widget, &mut child_state);
                }
                "RatWidgetButton" | "rwButton" => {
                    let widget = schema_rat_widget_button_from_value(child)?;
                    let mut child_state = rat_widget_button_state_from_value(child)?;
                    form_buf.render(key, || widget, &mut child_state);
                }
                "RatWidgetDateInput" | "rwDateInput" => {
                    let widget = schema_rat_widget_date_input_from_value(child)?;
                    let mut child_state = rat_widget_date_input_state_from_value(child)?;
                    form_buf.render(key, || widget, &mut child_state);
                }
                other => bail!("unsupported Form child widget `{other}`"),
            }
        }
    }

    Ok(())
}

pub fn form_page_to_json(state: &RatWidgetFormState) -> Value {
    serde_json::json!({
        "page": state.page(),
        "page_count": state.page_count()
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

            let widget_area = child
                .get("placement")
                .or_else(|| child.get("layout"))
                .or_else(|| child.get("rect"))
                .map(|v| rect_from_value(v, "child.layout"))
                .transpose()?
                .unwrap_or_else(|| Rect::new(14, index as u16 * 2, 24, 1));

            let label_area = placement
                .and_then(|p| p.get("label_area"))
                .or_else(|| child.get("label_area"))
                .map(|v| rect_from_value(v, "child.label_area"))
                .transpose()?
                .unwrap_or_else(|| Rect::new(0, widget_area.y, 12, widget_area.height));

            let label = child
                .get("label")
                .and_then(Value::as_str)
                .map(|s| Cow::Owned(s.to_string()));

            layout.add(key, widget_area, label, label_area);
        }
        return Ok(Some(layout));
    }

    Ok(None)
}

fn generic_layout_from_value(value: &Value) -> Result<GenericLayout<usize>> {
    let mut layout = GenericLayout::new();

    if let Some(obj) = value.as_object() {
        if let Some(v) = obj.get("area") {
            layout.set_area(rect_from_value(v, "layout.area")?);
        }
        if let Some(v) = obj.get("page_size") {
            layout.set_page_size(size_from_value(v, "layout.page_size")?);
        }
        if let Some(v) = obj.get("page_count") {
            layout.set_page_count(usize_from_value(v, "layout.page_count")?);
        }

        if let Some(blocks) = obj.get("blocks").and_then(Value::as_array) {
            for block in blocks {
                let block_obj = block
                    .as_object()
                    .ok_or_else(|| anyhow!("Form layout block entry must be an object"))?;
                let area = block_obj
                    .get("rect")
                    .or_else(|| block_obj.get("area"))
                    .map(|v| rect_from_value(v, "layout.blocks.rect"))
                    .transpose()?
                    .unwrap_or_else(|| rect_from_object(block_obj, "layout block"));
                let block_widget = block_obj
                    .get("block")
                    .map(schema_block_from_value)
                    .transpose()?;
                layout.add_block(area, block_widget);
            }
        }
    }

    let entries = match value {
        Value::Array(items) => items,
        Value::Object(obj) => obj
            .get("widgets")
            .or_else(|| obj.get("items"))
            .or_else(|| obj.get("children"))
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("Form layout object requires widgets/items/children array"))?,
        _ => bail!("Form layout must be an array or object"),
    };

    for (index, item) in entries.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| anyhow!("Form layout entry must be an object"))?;
        let key = obj
            .get("id")
            .or_else(|| obj.get("key"))
            .or_else(|| obj.get("slot"))
            .map(|v| usize_from_value(v, "layout key"))
            .transpose()?
            .unwrap_or(index);
        let widget_area = obj
            .get("rect")
            .or_else(|| obj.get("widget_area"))
            .or_else(|| obj.get("area"))
            .map(|v| rect_from_value(v, "layout.rect"))
            .transpose()?
            .unwrap_or_else(|| rect_from_object(obj, "layout entry"));
        let label_area = obj
            .get("label_area")
            .map(|v| rect_from_value(v, "layout.label_area"))
            .transpose()?
            .unwrap_or_else(|| {
                let width = obj.get("label_width").and_then(Value::as_u64).unwrap_or(12) as u16;
                Rect::new(0, widget_area.y, width, widget_area.height)
            });
        let label = obj
            .get("label")
            .and_then(Value::as_str)
            .map(|s| Cow::Owned(s.to_string()));

        layout.add(key, widget_area, label, label_area);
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
        .unwrap_or_else(|| if label == "layout entry" { 24 } else { 0 }) as u16;
    let height = obj
        .get("height")
        .or_else(|| obj.get("h"))
        .and_then(Value::as_u64)
        .unwrap_or(1) as u16;
    Rect::new(x, y, width, height)
}

fn size_from_value(value: &Value, label: &str) -> Result<Size> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("{label} must be an object"))?;
    let width = obj
        .get("width")
        .or_else(|| obj.get("w"))
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow!("{label}.width is required"))? as u16;
    let height = obj
        .get("height")
        .or_else(|| obj.get("h"))
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow!("{label}.height is required"))? as u16;
    Ok(Size::new(width, height))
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
        .ok_or_else(|| anyhow!("rat-widget Form `{name}` call requires `{name}` or `value`"))
}

fn borrowed_str_from_value<'a>(value: &'a Value, label: &str) -> Result<&'a str> {
    value
        .as_str()
        .ok_or_else(|| anyhow!("{label} must be a string"))
}

fn static_str_from_value(value: &Value, label: &str) -> Result<&'static str> {
    let s = value
        .as_str()
        .ok_or_else(|| anyhow!("{label} must be a string"))?;
    Ok(super::static_text::intern(s))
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
