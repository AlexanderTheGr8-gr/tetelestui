//! Schema builder for `rat_widget::radio::Radio`.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::radio::{Radio, RadioLayout, RadioState};
use ratatui::{Frame, text::Text};
use ratatui_core::{
    buffer::Buffer,
    layout::{Direction, Rect},
    widgets::StatefulWidget,
};
use serde_json::{Value, json};

use crate::builders::{
    block::schema_block_from_value, paragraph::text_from_value, span::schema_span_from_value,
    style::style_from_value,
};

pub type RatWidgetRadio = Radio<'static, String>;
pub type RatWidgetRadioState = RadioState<String>;

pub fn schema_rat_widget_radio_from_str(schema: &str) -> Result<RatWidgetRadio> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget Radio schema JSON")?;
    schema_rat_widget_radio_from_value(&value)
}

pub fn schema_rat_widget_radio_from_value(value: &Value) -> Result<RatWidgetRadio> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetRadio" | "rwRadio")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_radio_from_props(props)
}

pub fn rat_widget_radio_from_props(props: &Value) -> Result<RatWidgetRadio> {
    let mut widget: RatWidgetRadio = Radio::new();
    widget = apply_rat_widget_radio_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_radio_props(
    mut widget: RatWidgetRadio,
    props: &Value,
) -> Result<RatWidgetRadio> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Radio props must be an object"))?;

    if let Some(v) = obj.get("items").or_else(|| obj.get("options")) {
        widget = widget.items(radio_items_from_value(v)?);
    }
    if let Some(v) = obj.get("item") {
        let (value, item) = radio_item_from_value(v, 0)?;
        widget = widget.item(value, item);
    }
    if let Some(v) = obj.get("direction") {
        widget = widget.direction(direction_from_value(v)?);
    }
    if let Some(v) = obj.get("layout") {
        widget = widget.layout(radio_layout_from_value(v)?);
    }
    if let Some(v) = obj.get("style") {
        widget = widget.style(style_from_value(v)?);
    }
    if let Some(v) = obj
        .get("select_style")
        .or_else(|| obj.get("selected_style"))
        .or_else(|| obj.get("select"))
    {
        widget = widget.select_style(style_from_value(v)?);
    }
    if let Some(v) = obj
        .get("focus_style")
        .or_else(|| obj.get("focused_style"))
        .or_else(|| obj.get("focus"))
    {
        widget = widget.focus_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("block") {
        widget = widget.block(schema_block_from_value(v)?);
    }
    if let Some(v) = obj.get("default_value").or_else(|| obj.get("default")) {
        widget = widget.default_value(string_from_value(v, "default_value")?);
    }
    if let Some(v) = obj.get("true_str").or_else(|| obj.get("checked_str")) {
        widget = widget.true_str(schema_span_from_value(v)?);
    }
    if let Some(v) = obj.get("false_str").or_else(|| obj.get("unchecked_str")) {
        widget = widget.false_str(schema_span_from_value(v)?);
    }

    if let Some(calls) = obj.get("calls") {
        let calls = calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget Radio calls must be an array"))?;

        for call in calls {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget Radio call requires method/call"))?;

            widget = match normalize_name(method).as_str() {
                "items" | "options" => {
                    widget.items(radio_items_from_value(value_arg(call, "items")?)?)
                }
                "item" => {
                    let (value, item) = radio_item_from_value(value_arg(call, "item")?, 0)?;
                    widget.item(value, item)
                }
                "direction" => {
                    widget.direction(direction_from_value(value_arg(call, "direction")?)?)
                }
                "layout" => widget.layout(radio_layout_from_value(value_arg(call, "layout")?)?),
                "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                "selectstyle" | "selectedstyle" | "select" => {
                    widget.select_style(style_from_value(value_arg(call, "select_style")?)?)
                }
                "focusstyle" | "focusedstyle" | "focus" => {
                    widget.focus_style(style_from_value(value_arg(call, "focus_style")?)?)
                }
                "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
                "defaultvalue" | "default" => widget.default_value(string_from_value(
                    value_arg(call, "default_value")?,
                    "default_value",
                )?),
                "truestr" | "checkedstr" => {
                    widget.true_str(schema_span_from_value(value_arg(call, "true_str")?)?)
                }
                "falsestr" | "uncheckedstr" => {
                    widget.false_str(schema_span_from_value(value_arg(call, "false_str")?)?)
                }
                other => bail!("unknown rat-widget Radio method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_radio_state_from_value(value: &Value) -> Result<RatWidgetRadioState> {
    let root_obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let id = root_obj
        .and_then(|o| o.get("id"))
        .or_else(|| props_obj.and_then(|o| o.get("id")))
        .and_then(Value::as_str);

    let mut state = if let Some(id) = id {
        RadioState::named(id)
    } else {
        RadioState::new()
    };

    let state_value = root_obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    if let Some(state_value) = state_value {
        if let Some(obj) = state_value.as_object() {
            apply_radio_state_object(&mut state, obj)?;
        } else if !state_value.is_null() {
            state.set_value(string_from_value(state_value, "state")?);
        }
    }

    if let Some(v) = props_obj.and_then(|o| o.get("default_value").or_else(|| o.get("default"))) {
        state.set_default_value(Some(string_from_value(v, "default_value")?));
    }
    if let Some(v) = props_obj.and_then(|o| o.get("value")) {
        state.set_value(string_from_value(v, "value")?);
    }
    if let Some(v) = root_obj
        .and_then(|o| o.get("focused"))
        .or_else(|| props_obj.and_then(|o| o.get("focused")))
    {
        state.focus.set(bool_from_value(v, "focused")?);
    }

    Ok(state)
}

pub fn render_schema_rat_widget_radio(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetRadioState,
) -> Result<()> {
    render_schema_rat_widget_radio_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_radio_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetRadioState,
) -> Result<()> {
    let widget = schema_rat_widget_radio_from_value(schema_or_props)?;
    StatefulWidget::render(widget, area, buf, state);
    Ok(())
}

pub fn rat_widget_radio_value_to_json(state: &RatWidgetRadioState) -> Value {
    Value::String(state.value())
}

pub fn rat_widget_radio_selected_to_json(state: &RatWidgetRadioState) -> Value {
    state.selected().map_or(Value::Null, |v| json!(v))
}

pub fn set_rat_widget_radio_value_from_json(
    state: &mut RatWidgetRadioState,
    value: &Value,
) -> Result<()> {
    state.set_value(string_from_value(value, "value")?);
    Ok(())
}

pub fn apply_rat_widget_radio_state_from_value(
    state: &mut RatWidgetRadioState,
    value: &Value,
) -> Result<()> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Radio state update must be an object"))?;
    apply_radio_state_object(state, obj)
}

pub fn schema_rat_widget_radio_width(schema_or_props: &Value) -> Result<u16> {
    Ok(schema_rat_widget_radio_from_value(schema_or_props)?.width())
}

pub fn schema_rat_widget_radio_height(schema_or_props: &Value) -> Result<u16> {
    Ok(schema_rat_widget_radio_from_value(schema_or_props)?.height())
}

fn apply_radio_state_object(
    state: &mut RatWidgetRadioState,
    obj: &serde_json::Map<String, Value>,
) -> Result<()> {
    if let Some(v) = obj.get("default_value").or_else(|| obj.get("default")) {
        if v.is_null() {
            state.set_default_value(None);
        } else {
            state.set_default_value(Some(string_from_value(v, "state.default_value")?));
        }
    }
    if let Some(v) = obj.get("value") {
        state.set_value(string_from_value(v, "state.value")?);
    }
    if let Some(v) = obj.get("selected") {
        state.select(usize_from_value(v, "state.selected")?);
    }
    if bool_field(obj, "clear")? {
        state.clear();
    }
    if bool_field(obj, "next")? {
        state.next();
    }
    if bool_field(obj, "prev")? || bool_field(obj, "previous")? {
        state.prev();
    }
    if let Some(v) = obj.get("focused") {
        state.focus.set(bool_from_value(v, "state.focused")?);
    }
    Ok(())
}

fn radio_items_from_value(value: &Value) -> Result<Vec<(String, Text<'static>)>> {
    let arr = value
        .as_array()
        .ok_or_else(|| anyhow!("radio items/options must be an array"))?;
    let mut items = Vec::with_capacity(arr.len());
    for (idx, item) in arr.iter().enumerate() {
        items.push(radio_item_from_value(item, idx)?);
    }
    Ok(items)
}

fn radio_item_from_value(value: &Value, idx: usize) -> Result<(String, Text<'static>)> {
    if let Some(s) = value.as_str() {
        return Ok((idx.to_string(), Text::raw(s.to_owned())));
    }

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("radio item must be a string or object"))?;

    let value = obj
        .get("value")
        .map(|v| string_from_value(v, "item.value"))
        .transpose()?
        .unwrap_or_else(|| idx.to_string());

    let label = obj
        .get("label")
        .or_else(|| obj.get("text"))
        .or_else(|| obj.get("content"))
        .unwrap_or(&Value::Null);

    let text = if label.is_null() {
        Text::raw(value.clone())
    } else {
        text_from_value(label)?
    };

    Ok((value, text))
}

fn radio_layout_from_value(value: &Value) -> Result<RadioLayout> {
    let name = value
        .as_str()
        .ok_or_else(|| anyhow!("radio layout must be a string"))?;
    match normalize_name(name).as_str() {
        "stacked" | "stack" => Ok(RadioLayout::Stacked),
        "spaced" | "space" => Ok(RadioLayout::Spaced),
        other => bail!("unknown RadioLayout `{other}`"),
    }
}

fn direction_from_value(value: &Value) -> Result<Direction> {
    let name = value
        .as_str()
        .ok_or_else(|| anyhow!("radio direction must be a string"))?;
    match normalize_name(name).as_str() {
        "horizontal" | "h" | "row" => Ok(Direction::Horizontal),
        "vertical" | "v" | "column" => Ok(Direction::Vertical),
        other => bail!("unknown radio direction `{other}`"),
    }
}

fn value_arg<'a>(call: &'a Value, key: &str) -> Result<&'a Value> {
    call.get(key)
        .or_else(|| call.get("value"))
        .or_else(|| call.get("arg"))
        .ok_or_else(|| anyhow!("rat-widget Radio call requires `{key}`/value/arg"))
}

fn bool_field(obj: &serde_json::Map<String, Value>, key: &str) -> Result<bool> {
    match obj.get(key) {
        None => Ok(false),
        Some(value) => bool_from_value(value, key),
    }
}

fn bool_from_value(value: &Value, label: &str) -> Result<bool> {
    value
        .as_bool()
        .ok_or_else(|| anyhow!("{label} must be a bool"))
}

fn usize_from_value(value: &Value, label: &str) -> Result<usize> {
    value
        .as_u64()
        .map(|v| v as usize)
        .ok_or_else(|| anyhow!("{label} must be an unsigned integer"))
}

fn string_from_value(value: &Value, label: &str) -> Result<String> {
    match value {
        Value::String(s) => Ok(s.clone()),
        Value::Number(n) => Ok(n.to_string()),
        Value::Bool(b) => Ok(b.to_string()),
        other => bail!("{label} must be string/number/bool, got {other:?}"),
    }
}

fn normalize_name(value: &str) -> String {
    value
        .trim()
        .to_ascii_lowercase()
        .replace(['-', '_', ' '], "")
}
