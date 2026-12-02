//! Schema builder for `rat_widget::combobox::Combobox`.
//!
//! This adapter mirrors the current rat-widget public builder API and renders
//! the main combobox plus its popup via `into_widgets()`.

use anyhow::{Context, Result, anyhow, bail};
use rat_cursor::HasScreenCursor;
use rat_widget::{
    choice::{ChoiceClose, ChoiceFocus, ChoiceSelect},
    combobox::{Combobox, ComboboxState},
};
use ratatui::Frame;
use ratatui_core::{
    buffer::Buffer,
    layout::{Alignment, Rect},
    style::{Modifier, Style},
    text::Line,
    widgets::StatefulWidget,
};
use serde_json::Value;

use crate::builders::{
    block::schema_block_from_value, line::schema_line_from_value, style::style_from_value,
};

pub type RatWidgetCombobox = Combobox<'static>;
pub type RatWidgetComboboxState = ComboboxState;

pub fn schema_rat_widget_combobox_from_str(schema: &str) -> Result<RatWidgetCombobox> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget Combobox schema JSON")?;
    schema_rat_widget_combobox_from_value(&value)
}

pub fn schema_rat_widget_combobox_from_value(value: &Value) -> Result<RatWidgetCombobox> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetCombobox" | "rwCombobox")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_combobox_from_props(props)
}

pub fn rat_widget_combobox_from_props(props: &Value) -> Result<RatWidgetCombobox> {
    let mut widget = Combobox::new();
    widget = apply_rat_widget_combobox_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_combobox_props(
    mut widget: RatWidgetCombobox,
    props: &Value,
) -> Result<RatWidgetCombobox> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Combobox props must be an object"))?;

    if let Some(v) = obj.get("items") {
        widget = apply_combobox_items(widget, v)?;
    }

    if let Some(v) = obj.get("default_value").or_else(|| obj.get("default")) {
        widget = widget.default_value(string_from_value(v, "default_value")?);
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
    if let Some(v) = obj.get("focus_style").or_else(|| obj.get("focus")) {
        widget = widget.focus_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("block") {
        widget = widget.block(schema_block_from_value(v)?);
    }

    if let Some(v) = obj.get("popup_alignment") {
        widget = widget.popup_alignment(alignment_from_value(v, "popup_alignment")?);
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
            .ok_or_else(|| anyhow!("rat-widget Combobox calls must be an array"))?;

        for call in calls {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget Combobox call requires method/call"))?;

            widget = match normalize_name(method).as_str() {
                "items" => apply_combobox_items(widget, value_arg(call, "items")?)?,
                "item" => {
                    let value = call
                        .get("item_value")
                        .or_else(|| call.get("id"))
                        .or_else(|| call.get("value"))
                        .map(|v| string_from_value(v, "item value"))
                        .transpose()?
                        .unwrap_or_default();
                    let item = call
                        .get("item")
                        .or_else(|| call.get("label"))
                        .or_else(|| call.get("text"))
                        .ok_or_else(|| anyhow!("Combobox item call requires item/label/text"))?;
                    widget.item(value, line_from_value(item, "item")?)
                }
                "default" | "defaultvalue" => widget.default_value(string_from_value(
                    value_arg(call, "default_value")?,
                    "default_value",
                )?),
                "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                "buttonstyle" | "button" => {
                    widget.button_style(style_from_value(value_arg(call, "button_style")?)?)
                }
                "selectstyle" | "selectedstyle" | "select" => {
                    widget.select_style(style_from_value(value_arg(call, "select_style")?)?)
                }
                "focusstyle" | "focus" => {
                    widget.focus_style(style_from_value(value_arg(call, "focus_style")?)?)
                }
                "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
                "popupalignment" => widget.popup_alignment(alignment_from_value(
                    value_arg(call, "popup_alignment")?,
                    "popup_alignment",
                )?),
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
                other => bail!("unknown rat-widget Combobox method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_combobox_state_from_value(value: &Value) -> Result<RatWidgetComboboxState> {
    let obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let id = obj
        .and_then(|o| o.get("id"))
        .or_else(|| props_obj.and_then(|o| o.get("id")))
        .and_then(Value::as_str);

    let mut state = if let Some(id) = id {
        ComboboxState::named(id)
    } else {
        ComboboxState::new()
    };

    let state_value = obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    if let Some(state_obj) = state_value.and_then(Value::as_object) {
        apply_combobox_state_object(&mut state, state_obj)?;
    }

    if let Some(v) = obj
        .and_then(|o| o.get("focused"))
        .or_else(|| props_obj.and_then(|o| o.get("focused")))
    {
        state.focus.set(bool_from_value(v, "focused")?);
    }

    Ok(state)
}

pub fn render_schema_rat_widget_combobox(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetComboboxState,
) -> Result<()> {
    render_schema_rat_widget_combobox_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_combobox_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetComboboxState,
) -> Result<()> {
    render_schema_rat_widget_combobox_main_to_buffer(area, buf, schema_or_props, state)
}

pub fn combobox_value_to_json(state: &RatWidgetComboboxState) -> Value {
    Value::String(state.value())
}

pub fn set_combobox_value_from_json(
    state: &mut RatWidgetComboboxState,
    value: &Value,
) -> Result<bool> {
    Ok(state.set_value(string_from_value(value, "combobox value")?))
}

fn apply_combobox_items(mut widget: RatWidgetCombobox, value: &Value) -> Result<RatWidgetCombobox> {
    let items = value
        .as_array()
        .ok_or_else(|| anyhow!("Combobox items must be an array"))?;

    for item in items {
        match item {
            Value::Object(obj) => {
                let value = obj
                    .get("value")
                    .or_else(|| obj.get("id"))
                    .map(|v| string_from_value(v, "Combobox item value"))
                    .transpose()?;
                let label = obj
                    .get("label")
                    .or_else(|| obj.get("text"))
                    .or_else(|| obj.get("content"))
                    .or_else(|| obj.get("line"))
                    .unwrap_or(item);
                let value = value.unwrap_or_else(|| display_string_from_value(label));
                let line = line_from_value(label, "Combobox item label")?;
                widget = widget.item(value, line);
            }
            _ => {
                let value = display_string_from_value(item);
                let line = line_from_value(item, "Combobox item")?;
                widget = widget.item(value, line);
            }
        }
    }

    Ok(widget)
}

fn apply_combobox_state_object(
    state: &mut RatWidgetComboboxState,
    obj: &serde_json::Map<String, Value>,
) -> Result<()> {
    if let Some(v) = obj.get("focused") {
        state.focus.set(bool_from_value(v, "state.focused")?);
    }
    if let Some(v) = obj.get("popup_active").or_else(|| obj.get("open")) {
        state.set_popup_active(bool_from_value(v, "state.popup_active")?);
    }
    if let Some(v) = obj.get("default_value").or_else(|| obj.get("default")) {
        state.set_default_value(Some(string_from_value(v, "state.default_value")?));
    }
    if let Some(v) = obj.get("value") {
        state.set_value(string_from_value(v, "state.value")?);
    }
    if let Some(v) = obj.get("cursor").filter(|value| !value.is_null()) {
        state
            .text
            .set_cursor(upos_from_value(v, "state.cursor")?, false);
    }
    if let Some(v) = obj.get("selected") {
        state.select(usize_from_value(v, "state.selected")?);
    }
    if let Some(v) = obj.get("offset") {
        state.set_offset(usize_from_value(v, "state.offset")?);
    }
    Ok(())
}

fn paint_rendered_cursor(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &RatWidgetComboboxState,
) -> Result<()> {
    let props = schema_or_props.get("props").unwrap_or(schema_or_props);
    let enabled = props
        .get("render_cursor")
        .or_else(|| props.get("renderCursor"))
        .and_then(Value::as_bool)
        .unwrap_or_else(|| {
            props
                .get("cursor_style")
                .or_else(|| props.get("cursor"))
                .is_some()
        });

    if !enabled {
        return Ok(());
    }

    let Some((x, y)) = state.screen_cursor() else {
        return Ok(());
    };

    if x < area.x
        || y < area.y
        || x >= area.x.saturating_add(area.width)
        || y >= area.y.saturating_add(area.height)
    {
        return Ok(());
    }

    let style = props
        .get("cursor_style")
        .or_else(|| props.get("cursor"))
        .map(style_from_value)
        .transpose()?
        .unwrap_or_else(|| Style::default().add_modifier(Modifier::REVERSED));

    buf.get_mut(x, y).set_style(style);
    Ok(())
}

fn line_from_value(value: &Value, context: &str) -> Result<Line<'static>> {
    match value {
        Value::Null => Ok(Line::from(String::new())),
        Value::String(s) => Ok(Line::from(s.clone())),
        Value::Number(_) | Value::Bool(_) => Ok(Line::from(value.to_string())),
        _ => schema_line_from_value(value).with_context(|| format!("invalid Line in {context}")),
    }
}

fn display_string_from_value(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(_) | Value::Bool(_) => value.to_string(),
        Value::Object(obj) => obj
            .get("content")
            .or_else(|| obj.get("text"))
            .or_else(|| obj.get("label"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        _ => String::new(),
    }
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

fn choice_focus_from_value(value: &Value) -> Result<ChoiceFocus> {
    match normalize_name(string_ref(value, "ChoiceFocus")?).as_str() {
        "separateopen" | "separate" => Ok(ChoiceFocus::SeparateOpen),
        "openonfocusgained" | "openonfocus" | "openfocus" => Ok(ChoiceFocus::OpenOnFocusGained),
        other => bail!("unknown ChoiceFocus `{other}`"),
    }
}

fn choice_select_from_value(value: &Value) -> Result<ChoiceSelect> {
    match normalize_name(string_ref(value, "ChoiceSelect")?).as_str() {
        "mousescroll" | "scroll" => Ok(ChoiceSelect::MouseScroll),
        "mousemove" | "move" | "hover" => Ok(ChoiceSelect::MouseMove),
        "mouseclick" | "click" => Ok(ChoiceSelect::MouseClick),
        other => bail!("unknown ChoiceSelect `{other}`"),
    }
}

fn choice_close_from_value(value: &Value) -> Result<ChoiceClose> {
    match normalize_name(string_ref(value, "ChoiceClose")?).as_str() {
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
        .ok_or_else(|| anyhow!("rat-widget Combobox `{name}` call requires `{name}` or `value`"))
}

fn string_ref<'a>(value: &'a Value, label: &str) -> Result<&'a str> {
    value
        .as_str()
        .ok_or_else(|| anyhow!("{label} must be a string"))
}

fn string_from_value(value: &Value, label: &str) -> Result<String> {
    match value {
        Value::String(s) => Ok(s.clone()),
        Value::Number(_) | Value::Bool(_) => Ok(value.to_string()),
        Value::Null => Ok(String::new()),
        _ => bail!("{label} must be a string, number, bool, or null"),
    }
}

fn bool_from_value(value: &Value, label: &str) -> Result<bool> {
    value
        .as_bool()
        .ok_or_else(|| anyhow!("{label} must be boolean"))
}

fn u16_from_value(value: &Value, label: &str) -> Result<u16> {
    value
        .as_u64()
        .and_then(|v| u16::try_from(v).ok())
        .ok_or_else(|| anyhow!("{label} must be a u16 integer"))
}

fn i16_from_value(value: &Value, label: &str) -> Result<i16> {
    value
        .as_i64()
        .and_then(|v| i16::try_from(v).ok())
        .ok_or_else(|| anyhow!("{label} must be an i16 integer"))
}

fn usize_from_value(value: &Value, label: &str) -> Result<usize> {
    value
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| anyhow!("{label} must be a usize integer"))
}

fn upos_from_value(value: &Value, label: &str) -> Result<u32> {
    value
        .as_u64()
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| anyhow!("{label} must be a u32 integer"))
}

fn normalize_name(value: &str) -> String {
    value
        .trim()
        .to_ascii_lowercase()
        .replace(['_', '-', ' '], "")
}

/// Phase-10 main-surface renderer. Popup rendering is routed separately through
/// the registry surface capability while sharing the same ComboboxState.
pub fn render_schema_rat_widget_combobox_main_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetComboboxState,
) -> Result<()> {
    let widget = schema_rat_widget_combobox_from_value(schema_or_props)?;
    let (combobox, _popup) = widget.into_widgets();
    StatefulWidget::render(combobox, area, buf, state);
    paint_rendered_cursor(area, buf, schema_or_props, state)?;
    Ok(())
}

pub fn render_schema_rat_widget_combobox_popup_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetComboboxState,
) -> Result<()> {
    let widget = schema_rat_widget_combobox_from_value(schema_or_props)?;
    let (_combobox, popup) = widget.into_widgets();
    StatefulWidget::render(popup, area, buf, state);
    Ok(())
}

pub fn combobox_popup_active(state: &RatWidgetComboboxState) -> bool {
    state.is_popup_active()
}
