//! Schema builder for `rat_widget::choice::Choice`.
//!
//! This adapter mirrors the current rat-widget public builder API. `Choice`
//! itself builds a main widget and a popup widget via `into_widgets()`; both are
//! rendered here without modifying rat-widget.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::choice::{Choice, ChoiceClose, ChoiceFocus, ChoiceSelect, ChoiceState};
use ratatui::Frame;
use ratatui_core::{
    buffer::Buffer,
    layout::{Alignment, Rect},
    text::Line,
    widgets::StatefulWidget,
};
use serde_json::Value;

use crate::builders::{
    block::schema_block_from_value, line::schema_line_from_value, style::style_from_value,
};

// Keep JSON values intact across native selection, rendering and schema bindings.
pub type RatWidgetChoice = Choice<'static, Value>;
pub type RatWidgetChoiceState = ChoiceState<Value>;

pub fn schema_rat_widget_choice_from_str(schema: &str) -> Result<RatWidgetChoice> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget Choice schema JSON")?;
    schema_rat_widget_choice_from_value(&value)
}

pub fn schema_rat_widget_choice_from_value(value: &Value) -> Result<RatWidgetChoice> {
    // Accept both registered Choice names and untyped props wrappers.
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetChoice" | "rwChoice")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value.get("props").unwrap_or(value)
    };

    rat_widget_choice_from_props(props)
}

pub fn rat_widget_choice_from_props(props: &Value) -> Result<RatWidgetChoice> {
    let mut widget = Choice::new();
    widget = apply_rat_widget_choice_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_choice_props(
    mut widget: RatWidgetChoice,
    props: &Value,
) -> Result<RatWidgetChoice> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Choice props must be an object"))?;

    // `Choice::auto_items/auto_item` exist only for Choice<usize> upstream.
    // Track item count ourselves to preserve those schema conveniences while
    // retaining arbitrary JSON values for explicitly valued items.
    let mut item_count = 0usize;
    if let Some(v) = obj.get("items") {
        widget = apply_choice_items(widget, v)?;
        item_count = v.as_array().map_or(0, Vec::len);
    }

    if let Some(v) = obj.get("auto_items") {
        let items = lines_from_value(v, "auto_items")?;
        item_count = items.len();
        widget = widget.items(
            items
                .into_iter()
                .enumerate()
                .map(|(index, line)| (Value::from(index), line)),
        );
    }

    if let Some(v) = obj.get("unknown_item") {
        widget = widget.unknown_item(line_from_value(v, "unknown_item")?);
    }

    if let Some(v) = obj.get("default_value").or_else(|| obj.get("default")) {
        widget = widget.default_value(v.clone());
    }

    if let Some(v) = obj.get("style") {
        widget = widget.style(style_from_value(v)?);
    }

    if let Some(v) = obj.get("button_style").or_else(|| obj.get("button")) {
        widget = widget.button_style(style_from_value(v)?);
    }

    if let Some(v) = obj
        .get("select_style")
        .or_else(|| obj.get("selected_style"))
        .or_else(|| obj.get("select"))
    {
        widget = widget.select_style(style_from_value(v)?);
    }

    if let Some(v) = obj.get("select_marker").or_else(|| obj.get("marker")) {
        widget = widget.select_marker(char_from_value(v, "select_marker")?);
    }

    if let Some(v) = obj.get("focus_style").or_else(|| obj.get("focus")) {
        widget = widget.focus_style(style_from_value(v)?);
    }

    if let Some(v) = obj.get("block") {
        widget = widget.block(schema_block_from_value(v)?);
    }

    if let Some(v) = obj.get("skip_item_render") {
        widget = widget.skip_item_render(bool_from_value(v, "skip_item_render")?);
    }

    if let Some(v) = obj.get("popup_alignment") {
        widget = widget.popup_alignment(alignment_from_value(v)?);
    }

    if let Some(v) = obj.get("popup_boundary") {
        widget = widget.popup_boundary(rect_from_value(v, "popup_boundary")?);
    }

    if let Some(v) = obj.get("popup_len") {
        widget = widget.popup_len(u16_from_value(v, "popup_len")?);
    }

    if let Some(v) = obj.get("popup_style") {
        widget = widget.popup_style(style_from_value(v)?);
    }

    if let Some(v) = obj.get("popup_block") {
        widget = widget.popup_block(schema_block_from_value(v)?);
    }

    if let Some(v) = obj.get("popup_offset") {
        widget = widget.popup_offset(offset_from_value(v, "popup_offset")?);
    }

    if let Some(v) = obj.get("popup_x_offset") {
        widget = widget.popup_x_offset(i16_from_value(v, "popup_x_offset")?);
    }

    if let Some(v) = obj.get("popup_y_offset") {
        widget = widget.popup_y_offset(i16_from_value(v, "popup_y_offset")?);
    }

    if let Some(v) = obj
        .get("behave_focus")
        .or_else(|| obj.get("focus_behavior"))
    {
        widget = widget.behave_focus(choice_focus_from_value(v)?);
    }

    if let Some(v) = obj
        .get("behave_select")
        .or_else(|| obj.get("select_behavior"))
    {
        widget = widget.behave_select(choice_select_from_value(v)?);
    }

    if let Some(v) = obj
        .get("behave_close")
        .or_else(|| obj.get("close_behavior"))
    {
        widget = widget.behave_close(choice_close_from_value(v)?);
    }

    if let Some(calls) = obj.get("calls") {
        let calls = calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget Choice calls must be an array"))?;

        for call in calls {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget Choice call requires method/call"))?;

            widget = match normalize_name(method).as_str() {
                "items" => {
                    let items = value_arg(call, "items")?;
                    let updated = apply_choice_items(widget, items)?;
                    item_count += items.as_array().map_or(0, Vec::len);
                    updated
                }
                "autoitems" => {
                    let items = lines_from_value(value_arg(call, "auto_items")?, "auto_items")?;
                    item_count = items.len();
                    widget.items(
                        items
                            .into_iter()
                            .enumerate()
                            .map(|(index, line)| (Value::from(index), line)),
                    )
                }
                "item" => {
                    let value = call
                        .get("item_value")
                        .or_else(|| call.get("value"))
                        .cloned()
                        .unwrap_or_else(|| Value::from(0));
                    let item = call
                        .get("item")
                        .or_else(|| call.get("label"))
                        .or_else(|| call.get("text"))
                        .ok_or_else(|| anyhow!("Choice item call requires item/label/text"))?;
                    item_count += 1;
                    widget.item(value, line_from_value(item, "item")?)
                }
                "autoitem" => {
                    let item = line_from_value(value_arg(call, "item")?, "item")?;
                    let index = item_count;
                    item_count += 1;
                    widget.item(Value::from(index), item)
                }
                "unknownitem" => widget.unknown_item(line_from_value(
                    value_arg(call, "unknown_item")?,
                    "unknown_item",
                )?),
                "default" | "defaultvalue" => {
                    widget.default_value(value_arg(call, "default_value")?.clone())
                }
                "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                "buttonstyle" | "button" => {
                    widget.button_style(style_from_value(value_arg(call, "button_style")?)?)
                }
                "selectstyle" | "selectedstyle" | "select" => {
                    widget.select_style(style_from_value(value_arg(call, "select_style")?)?)
                }
                "selectmarker" | "marker" => widget.select_marker(char_from_value(
                    value_arg(call, "select_marker")?,
                    "select_marker",
                )?),
                "focusstyle" | "focus" => {
                    widget.focus_style(style_from_value(value_arg(call, "focus_style")?)?)
                }
                "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
                "skipitemrender" => widget.skip_item_render(bool_from_value(
                    value_arg(call, "skip_item_render")?,
                    "skip_item_render",
                )?),
                "popupalignment" => widget
                    .popup_alignment(alignment_from_value(value_arg(call, "popup_alignment")?)?),
                "popupboundary" => widget.popup_boundary(rect_from_value(
                    value_arg(call, "popup_boundary")?,
                    "popup_boundary",
                )?),
                "popuplen" => {
                    widget.popup_len(u16_from_value(value_arg(call, "popup_len")?, "popup_len")?)
                }
                "popupstyle" => {
                    widget.popup_style(style_from_value(value_arg(call, "popup_style")?)?)
                }
                "popupblock" => {
                    widget.popup_block(schema_block_from_value(value_arg(call, "popup_block")?)?)
                }
                "popupoffset" => widget.popup_offset(offset_from_value(
                    value_arg(call, "popup_offset")?,
                    "popup_offset",
                )?),
                "popupxoffset" => widget.popup_x_offset(i16_from_value(
                    value_arg(call, "popup_x_offset")?,
                    "popup_x_offset",
                )?),
                "popupyoffset" => widget.popup_y_offset(i16_from_value(
                    value_arg(call, "popup_y_offset")?,
                    "popup_y_offset",
                )?),
                "behavefocus" | "focusbehavior" => {
                    widget.behave_focus(choice_focus_from_value(value_arg(call, "behave_focus")?)?)
                }
                "behaveselect" | "selectbehavior" => widget
                    .behave_select(choice_select_from_value(value_arg(call, "behave_select")?)?),
                "behaveclose" | "closebehavior" => {
                    widget.behave_close(choice_close_from_value(value_arg(call, "behave_close")?)?)
                }
                other => bail!("unknown rat-widget Choice method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_choice_state_from_value(value: &Value) -> Result<RatWidgetChoiceState> {
    let obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let id = obj
        .and_then(|o| o.get("id"))
        .or_else(|| props_obj.and_then(|o| o.get("id")))
        .and_then(Value::as_str);

    let mut state = if let Some(id) = id {
        ChoiceState::named(id)
    } else {
        ChoiceState::new()
    };

    let state_value = obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    if let Some(state_obj) = state_value.and_then(Value::as_object) {
        apply_choice_state_object(&mut state, state_obj)?;
    }

    if let Some(v) = obj
        .and_then(|o| o.get("focused"))
        .or_else(|| props_obj.and_then(|o| o.get("focused")))
    {
        state.focus.set(bool_from_value(v, "focused")?);
    }

    Ok(state)
}

pub fn render_schema_rat_widget_choice(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetChoiceState,
) -> Result<()> {
    render_schema_rat_widget_choice_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_choice_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetChoiceState,
) -> Result<()> {
    render_schema_rat_widget_choice_main_to_buffer(area, buf, schema_or_props, state)
}

pub fn choice_value_to_json(state: &RatWidgetChoiceState) -> Value {
    state.value()
}

pub fn set_choice_value_from_json(state: &mut RatWidgetChoiceState, value: &Value) -> Result<bool> {
    Ok(state.set_value(value.clone()))
}

fn apply_choice_items(mut widget: RatWidgetChoice, value: &Value) -> Result<RatWidgetChoice> {
    let items = value
        .as_array()
        .ok_or_else(|| anyhow!("Choice items must be an array"))?;

    for (index, item) in items.iter().enumerate() {
        match item {
            Value::Object(obj) => {
                let value = obj
                    .get("value")
                    .or_else(|| obj.get("id"))
                    .or_else(|| obj.get("index"))
                    .cloned()
                    .unwrap_or_else(|| Value::from(index));
                let label = obj
                    .get("label")
                    .or_else(|| obj.get("text"))
                    .or_else(|| obj.get("content"))
                    .or_else(|| obj.get("line"))
                    .unwrap_or(item);
                widget = widget.item(value, line_from_value(label, "Choice item label")?);
            }
            _ => {
                widget = widget.item(Value::from(index), line_from_value(item, "Choice item")?);
            }
        }
    }

    Ok(widget)
}

fn apply_choice_state_object(
    state: &mut RatWidgetChoiceState,
    obj: &serde_json::Map<String, Value>,
) -> Result<()> {
    if let Some(v) = obj.get("focused") {
        state.focus.set(bool_from_value(v, "state.focused")?);
    }
    if let Some(v) = obj.get("popup_active").or_else(|| obj.get("open")) {
        state.set_popup_active(bool_from_value(v, "state.popup_active")?);
    }
    if let Some(v) = obj.get("default_value").or_else(|| obj.get("default")) {
        state.set_default_value(Some(v.clone()));
    }
    if let Some(v) = obj.get("value") {
        state.set_value(v.clone());
    }
    if let Some(v) = obj.get("selected") {
        state.select(usize_from_value(v, "state.selected")?);
    }
    if let Some(v) = obj.get("offset") {
        state.set_offset(usize_from_value(v, "state.offset")?);
    }
    Ok(())
}

fn lines_from_value(value: &Value, context: &str) -> Result<Vec<Line<'static>>> {
    match value {
        Value::Array(items) => items.iter().map(|v| line_from_value(v, context)).collect(),
        _ => bail!("{context} must be an array"),
    }
}

fn line_from_value(value: &Value, context: &str) -> Result<Line<'static>> {
    match value {
        Value::Null => Ok(Line::from(String::new())),
        Value::String(s) => Ok(Line::from(s.clone())),
        Value::Number(_) | Value::Bool(_) => Ok(Line::from(value.to_string())),
        _ => schema_line_from_value(value).with_context(|| format!("invalid Line in {context}")),
    }
}

fn alignment_from_value(value: &Value) -> Result<Alignment> {
    let text = value
        .as_str()
        .ok_or_else(|| anyhow!("Choice popup_alignment must be a string"))?
        .trim()
        .to_ascii_lowercase();

    match text.as_str() {
        "left" => Ok(Alignment::Left),
        "center" | "centre" | "centered" => Ok(Alignment::Center),
        "right" => Ok(Alignment::Right),
        other => bail!("unknown Choice popup_alignment `{other}`"),
    }
}

fn choice_focus_from_value(value: &Value) -> Result<ChoiceFocus> {
    match normalize_name(string_value(value, "ChoiceFocus")?).as_str() {
        "separateopen" | "separate" => Ok(ChoiceFocus::SeparateOpen),
        "openonfocusgained" | "openonfocus" | "openfocus" => Ok(ChoiceFocus::OpenOnFocusGained),
        other => bail!("unknown ChoiceFocus `{other}`"),
    }
}

fn choice_select_from_value(value: &Value) -> Result<ChoiceSelect> {
    match normalize_name(string_value(value, "ChoiceSelect")?).as_str() {
        "mousescroll" | "scroll" => Ok(ChoiceSelect::MouseScroll),
        "mousemove" | "move" | "hover" => Ok(ChoiceSelect::MouseMove),
        "mouseclick" | "click" => Ok(ChoiceSelect::MouseClick),
        other => bail!("unknown ChoiceSelect `{other}`"),
    }
}

fn choice_close_from_value(value: &Value) -> Result<ChoiceClose> {
    match normalize_name(string_value(value, "ChoiceClose")?).as_str() {
        "singleclick" | "single" => Ok(ChoiceClose::SingleClick),
        "doubleclick" | "double" => Ok(ChoiceClose::DoubleClick),
        other => bail!("unknown ChoiceClose `{other}`"),
    }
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

fn offset_from_value(value: &Value, label: &str) -> Result<(i16, i16)> {
    match value {
        Value::Array(items) if items.len() == 2 => Ok((
            i16_from_value(&items[0], label)?,
            i16_from_value(&items[1], label)?,
        )),
        Value::Object(obj) => Ok((
            i16_from_value(obj.get("x").unwrap_or(&Value::from(0)), label)?,
            i16_from_value(obj.get("y").unwrap_or(&Value::from(0)), label)?,
        )),
        _ => bail!("{label} must be [x,y] or object {{x,y}}"),
    }
}

fn value_arg<'a>(call: &'a Value, name: &str) -> Result<&'a Value> {
    call.get(name)
        .or_else(|| call.get("value"))
        .ok_or_else(|| anyhow!("rat-widget Choice `{name}` call requires `{name}` or `value`"))
}

fn string_value<'a>(value: &'a Value, label: &str) -> Result<&'a str> {
    value
        .as_str()
        .ok_or_else(|| anyhow!("{label} must be a string"))
}

fn char_from_value(value: &Value, label: &str) -> Result<char> {
    let text = string_value(value, label)?;
    let mut chars = text.chars();
    let ch = chars
        .next()
        .ok_or_else(|| anyhow!("{label} must not be empty"))?;
    if chars.next().is_some() {
        bail!("{label} must be exactly one character")
    }
    Ok(ch)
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
    Ok(n as usize)
}

fn u16_from_value(value: &Value, label: &str) -> Result<u16> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{label} must be a non-negative integer"))?;
    u16::try_from(n).map_err(|_| anyhow!("{label} must fit in u16"))
}

fn i16_from_value(value: &Value, label: &str) -> Result<i16> {
    let n = value
        .as_i64()
        .ok_or_else(|| anyhow!("{label} must be an integer"))?;
    i16::try_from(n).map_err(|_| anyhow!("{label} must fit in i16"))
}

fn normalize_name(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '_' | '-' | ' '))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Phase-10 main-surface renderer. Popup rendering is routed separately through
/// the registry surface capability while sharing the same ChoiceState.
pub fn render_schema_rat_widget_choice_main_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetChoiceState,
) -> Result<()> {
    let widget = schema_rat_widget_choice_from_value(schema_or_props)?;
    let (choice, _popup) = widget.into_widgets();
    StatefulWidget::render(choice, area, buf, state);
    Ok(())
}

pub fn render_schema_rat_widget_choice_popup_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetChoiceState,
) -> Result<()> {
    let widget = schema_rat_widget_choice_from_value(schema_or_props)?;
    let (_choice, popup) = widget.into_widgets();
    StatefulWidget::render(popup, area, buf, state);
    Ok(())
}

pub fn choice_popup_active(state: &RatWidgetChoiceState) -> bool {
    state.is_popup_active()
}
