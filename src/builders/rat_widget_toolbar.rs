//! Schema builder for `rat_widget::toolbar::Toolbar`.
//!
//! Toolbar composes rat-widget buttons, checkboxes, choices, text, and its
//! collapsed popup. This adapter only maps schema props to rat-widget APIs.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::{
    button::ButtonStyle,
    checkbox::{CheckboxCheck, CheckboxStyle},
    choice::{ChoiceClose, ChoiceFocus, ChoiceSelect, ChoiceStyle},
    event::{HandleEvent, Outcome},
    focus::FocusBuilder,
    toolbar::{Toolbar, ToolbarKeys, ToolbarOutcome, ToolbarState, ToolbarStyle},
};
use ratatui::Frame;
use ratatui_core::{buffer::Buffer, layout::Rect, text::Line, widgets::StatefulWidget};
use serde_json::Value;
use std::time::Duration;

use crate::builders::{
    block::schema_block_from_value, line::schema_line_from_value, span::schema_span_from_value,
    style::style_from_value,
};

pub type RatWidgetToolbar = Toolbar<'static>;
pub type RatWidgetToolbarState = ToolbarState;

pub fn schema_rat_widget_toolbar_from_str(schema: &str) -> Result<RatWidgetToolbar> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget Toolbar schema JSON")?;
    schema_rat_widget_toolbar_from_value(&value)
}

pub fn schema_rat_widget_toolbar_from_value(value: &Value) -> Result<RatWidgetToolbar> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetToolbar" | "rwToolbar")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_toolbar_from_props(props)
}

pub fn rat_widget_toolbar_from_props(props: &Value) -> Result<RatWidgetToolbar> {
    let mut widget = Toolbar::new();
    widget = apply_rat_widget_toolbar_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_toolbar_props(
    mut widget: RatWidgetToolbar,
    props: &Value,
) -> Result<RatWidgetToolbar> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Toolbar props must be an object"))?;

    if let Some(v) = obj.get("styles") {
        widget = widget.styles(toolbar_style_from_value(v)?);
    }
    if let Some(v) = obj.get("style") {
        widget = widget.style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("block") {
        widget = widget.block(schema_block_from_value(v)?);
    }
    if let Some(v) = obj.get("key_style") {
        widget = widget.key_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("button_style").or_else(|| obj.get("button")) {
        widget = widget.button_style(button_style_from_value(v)?);
    }
    if let Some(v) = obj.get("checkbox_style").or_else(|| obj.get("checkbox")) {
        widget = widget.checkbox_style(checkbox_style_from_value(v)?);
    }
    if let Some(v) = obj.get("choice_style").or_else(|| obj.get("choice")) {
        widget = widget.choice_style(choice_style_from_value(v)?);
    }
    if let Some(v) = obj.get("collapsed_style").or_else(|| obj.get("collapsed")) {
        widget = widget.collapsed_style(choice_style_from_value(v)?);
    }
    if let Some(v) = obj.get("spacing") {
        widget = widget.spacing(u16_from_value(v, "spacing")?);
    }
    if let Some(v) = obj
        .get("collapsed_buttons")
        .or_else(|| obj.get("collapse_label"))
    {
        widget = widget.collapsed_buttons(string_from_value(v, "collapsed_buttons")?);
    }
    if let Some(tools) = obj.get("tools").or_else(|| obj.get("items")) {
        for tool in array_from_value(tools, "Toolbar tools")? {
            widget = apply_toolbar_tool(widget, tool)?;
        }
    }

    if let Some(calls) = obj.get("calls") {
        for call in array_from_value(calls, "rat-widget Toolbar calls")? {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget Toolbar call requires method/call"))?;

            widget = match normalize_name(method).as_str() {
                "styles" => widget.styles(toolbar_style_from_value(value_arg(call, "styles")?)?),
                "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
                "keystyle" => widget.key_style(style_from_value(value_arg(call, "key_style")?)?),
                "buttonstyle" | "buttonstyleall" => {
                    widget.button_style(button_style_from_value(value_arg(call, "button_style")?)?)
                }
                "checkboxstyle" => widget.checkbox_style(checkbox_style_from_value(value_arg(
                    call,
                    "checkbox_style",
                )?)?),
                "choicestyle" => {
                    widget.choice_style(choice_style_from_value(value_arg(call, "choice_style")?)?)
                }
                "collapsedstyle" => widget.collapsed_style(choice_style_from_value(value_arg(
                    call,
                    "collapsed_style",
                )?)?),
                "spacing" => {
                    widget.spacing(u16_from_value(value_arg(call, "spacing")?, "spacing")?)
                }
                "collapsedbuttons" => widget.collapsed_buttons(string_from_value(
                    value_arg(call, "text")?,
                    "collapsed_buttons",
                )?),
                "button" => toolbar_button_call(widget, call)?,
                "checkbox" => toolbar_checkbox_call(widget, call)?,
                "choice" => toolbar_choice_call(widget, call)?,
                "text" => widget.text(line_from_value(value_arg(call, "text")?, "text")?),
                other => bail!("unknown rat-widget Toolbar method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_toolbar_state_from_value(value: &Value) -> Result<RatWidgetToolbarState> {
    let obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();
    let mut state = ToolbarState::new();

    let state_value = obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    if let Some(state_obj) = state_value.and_then(Value::as_object) {
        if let Some(v) = state_obj.get("focused") {
            state.container.set(bool_from_value(v, "state.focused")?);
        }
        if let Some(v) = state_obj.get("collapsed_active") {
            state.collapsed_active = bool_from_value(v, "state.collapsed_active")?;
        }
        if let Some(v) = state_obj.get("collapsed_focused") {
            state
                .collapsed
                .focus
                .set(bool_from_value(v, "state.collapsed_focused")?);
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

pub fn render_schema_rat_widget_toolbar(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetToolbarState,
) -> Result<()> {
    render_schema_rat_widget_toolbar_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_toolbar_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetToolbarState,
) -> Result<()> {
    let widget = schema_rat_widget_toolbar_from_value(schema_or_props)?;
    let (toolbar, popup) = widget.into_widgets(area, state);
    StatefulWidget::render(toolbar, area, buf, state);
    StatefulWidget::render(popup, area, buf, state);
    Ok(())
}

fn apply_toolbar_tool(widget: RatWidgetToolbar, tool: &Value) -> Result<RatWidgetToolbar> {
    let obj = tool
        .as_object()
        .ok_or_else(|| anyhow!("Toolbar tool must be an object"))?;
    let kind = obj
        .get("type")
        .or_else(|| obj.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or("text");

    match normalize_name(kind).as_str() {
        "collapsedbuttons" | "collapsed" | "collapse" | "more" => {
            let default_text = Value::String("More".to_string());
            let text = obj
                .get("text")
                .or_else(|| obj.get("label"))
                .unwrap_or(&default_text);
            Ok(widget.collapsed_buttons(string_from_value(text, "collapsed_buttons")?))
        }
        "button" => {
            let key = string_from_value(required(obj, &["key", "id"])?, "button.key")?;
            let text =
                string_from_value(required(obj, &["text", "label", "content"])?, "button.text")?;
            let collapsible = obj
                .get("collapsible")
                .map(|v| bool_from_value(v, "button.collapsible"))
                .transpose()?
                .unwrap_or(true);
            Ok(widget.button(key, text, collapsible))
        }
        "checkbox" | "check" => {
            let key = string_from_value(required(obj, &["key", "id"])?, "checkbox.key")?;
            let text = string_from_value(
                required(obj, &["text", "label", "content"])?,
                "checkbox.text",
            )?;
            let checked = obj
                .get("checked")
                .or_else(|| obj.get("value"))
                .map(|v| bool_from_value(v, "checkbox.checked"))
                .transpose()?
                .unwrap_or(false);
            Ok(widget.checkbox(key, text, checked))
        }
        "choice" | "select" => {
            let key = string_from_value(required(obj, &["key", "id"])?, "choice.key")?;
            let items = lines_from_value(required(obj, &["items", "options"])?, "choice.items")?;
            let selected = obj
                .get("selected")
                .or_else(|| obj.get("value"))
                .map(|v| usize_from_value(v, "choice.selected"))
                .transpose()?
                .unwrap_or(0);
            Ok(widget.choice(key, items, selected))
        }
        "text" | "label" => {
            let text = obj
                .get("text")
                .or_else(|| obj.get("label"))
                .or_else(|| obj.get("content"))
                .unwrap_or(tool);
            Ok(widget.text(line_from_value(text, "text")?))
        }
        other => bail!("unknown Toolbar tool type `{other}`"),
    }
}

fn toolbar_button_call(widget: RatWidgetToolbar, call: &Value) -> Result<RatWidgetToolbar> {
    let key = string_from_value(value_arg(call, "key")?, "button.key")?;
    let text = string_from_value(value_arg(call, "text")?, "button.text")?;
    let collapsible = call
        .get("collapsible")
        .map(|v| bool_from_value(v, "button.collapsible"))
        .transpose()?
        .unwrap_or(true);
    Ok(widget.button(key, text, collapsible))
}

fn toolbar_checkbox_call(widget: RatWidgetToolbar, call: &Value) -> Result<RatWidgetToolbar> {
    let key = string_from_value(value_arg(call, "key")?, "checkbox.key")?;
    let text = string_from_value(value_arg(call, "text")?, "checkbox.text")?;
    let checked = call
        .get("checked")
        .or_else(|| call.get("value"))
        .map(|v| bool_from_value(v, "checkbox.checked"))
        .transpose()?
        .unwrap_or(false);
    Ok(widget.checkbox(key, text, checked))
}

fn toolbar_choice_call(widget: RatWidgetToolbar, call: &Value) -> Result<RatWidgetToolbar> {
    let key = string_from_value(value_arg(call, "key")?, "choice.key")?;
    let items = lines_from_value(value_arg(call, "items")?, "choice.items")?;
    let selected = call
        .get("selected")
        .or_else(|| call.get("value"))
        .map(|v| usize_from_value(v, "choice.selected"))
        .transpose()?
        .unwrap_or(0);
    Ok(widget.choice(key, items, selected))
}

fn toolbar_style_from_value(value: &Value) -> Result<ToolbarStyle> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("ToolbarStyle must be an object"))?;
    let mut style = ToolbarStyle::default();

    if let Some(v) = obj.get("style") {
        style.style = style_from_value(v)?;
    }
    if let Some(v) = obj.get("block") {
        style.block = Some(schema_block_from_value(v)?);
    }
    if let Some(v) = obj.get("border_style") {
        style.border_style = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("title_style") {
        style.title_style = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("key_style") {
        style.key_style = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("button") {
        style.button = Some(button_style_from_value(v)?);
    }
    if let Some(v) = obj.get("checkbox") {
        style.checkbox = Some(checkbox_style_from_value(v)?);
    }
    if let Some(v) = obj.get("choice") {
        style.choice = Some(choice_style_from_value(v)?);
    }
    if let Some(v) = obj.get("collapsed") {
        style.collapsed = Some(choice_style_from_value(v)?);
    }

    Ok(style)
}

fn button_style_from_value(value: &Value) -> Result<ButtonStyle> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("ButtonStyle must be an object"))?;
    let mut style = ButtonStyle::default();

    if let Some(v) = obj.get("style") {
        style.style = style_from_value(v)?;
    }
    if let Some(v) = obj.get("block") {
        style.block = Some(schema_block_from_value(v)?);
    }
    if let Some(v) = obj.get("border_style") {
        style.border_style = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("title_style") {
        style.title_style = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("focus").or_else(|| obj.get("focus_style")) {
        style.focus = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("armed").or_else(|| obj.get("armed_style")) {
        style.armed = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("hover").or_else(|| obj.get("hover_style")) {
        style.hover = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("armed_delay") {
        style.armed_delay = Some(duration_from_value(v, "armed_delay")?);
    }

    Ok(style)
}

fn checkbox_style_from_value(value: &Value) -> Result<CheckboxStyle> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("CheckboxStyle must be an object"))?;
    let mut style = CheckboxStyle::default();

    if let Some(v) = obj.get("style") {
        style.style = style_from_value(v)?;
    }
    if let Some(v) = obj.get("focus").or_else(|| obj.get("focus_style")) {
        style.focus = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("block") {
        style.block = Some(schema_block_from_value(v)?);
    }
    if let Some(v) = obj.get("border_style") {
        style.border_style = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("title_style") {
        style.title_style = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("true_str") {
        style.true_str = Some(schema_span_from_value(v)?);
    }
    if let Some(v) = obj.get("false_str") {
        style.false_str = Some(schema_span_from_value(v)?);
    }
    if let Some(v) = obj
        .get("behave_check")
        .or_else(|| obj.get("check_behavior"))
    {
        style.behave_check = Some(checkbox_check_from_value(v)?);
    }

    Ok(style)
}

fn choice_style_from_value(value: &Value) -> Result<ChoiceStyle> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("ChoiceStyle must be an object"))?;
    let mut style = ChoiceStyle::default();

    if let Some(v) = obj.get("style") {
        style.style = style_from_value(v)?;
    }
    if let Some(v) = obj.get("button").or_else(|| obj.get("button_style")) {
        style.button = Some(style_from_value(v)?);
    }
    if let Some(v) = obj
        .get("select")
        .or_else(|| obj.get("select_style"))
        .or_else(|| obj.get("selected_style"))
    {
        style.select = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("select_marker").or_else(|| obj.get("marker")) {
        style.select_marker = Some(char_from_value(v, "select_marker")?);
    }
    if let Some(v) = obj.get("focus").or_else(|| obj.get("focus_style")) {
        style.focus = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("block") {
        style.block = Some(schema_block_from_value(v)?);
    }
    if let Some(v) = obj.get("border_style") {
        style.border_style = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("title_style") {
        style.title_style = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("popup_style") {
        style.popup_style = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("popup_border") {
        style.popup_border = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("popup_block") {
        style.popup_block = Some(schema_block_from_value(v)?);
    }
    if let Some(v) = obj.get("popup_len") {
        style.popup_len = Some(u16_from_value(v, "popup_len")?);
    }
    if let Some(v) = obj
        .get("behave_focus")
        .or_else(|| obj.get("focus_behavior"))
    {
        style.behave_focus = Some(choice_focus_from_value(v)?);
    }
    if let Some(v) = obj
        .get("behave_select")
        .or_else(|| obj.get("select_behavior"))
    {
        style.behave_select = Some(choice_select_from_value(v)?);
    }
    if let Some(v) = obj
        .get("behave_close")
        .or_else(|| obj.get("close_behavior"))
    {
        style.behave_close = Some(choice_close_from_value(v)?);
    }

    Ok(style)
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

fn checkbox_check_from_value(value: &Value) -> Result<CheckboxCheck> {
    match normalize_name(string_value(value, "CheckboxCheck")?).as_str() {
        "single" | "singleclick" => Ok(CheckboxCheck::SingleClick),
        "double" | "doubleclick" => Ok(CheckboxCheck::DoubleClick),
        other => bail!("unknown CheckboxCheck `{other}`"),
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

fn required<'a>(obj: &'a serde_json::Map<String, Value>, keys: &[&str]) -> Result<&'a Value> {
    for key in keys {
        if let Some(value) = obj.get(*key) {
            return Ok(value);
        }
    }
    bail!("missing required property: {}", keys.join("/"))
}

fn value_arg<'a>(call: &'a Value, name: &str) -> Result<&'a Value> {
    call.get(name)
        .or_else(|| call.get("value"))
        .ok_or_else(|| anyhow!("rat-widget Toolbar `{name}` call requires `{name}` or `value`"))
}

fn array_from_value<'a>(value: &'a Value, label: &str) -> Result<&'a [Value]> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| anyhow!("{label} must be an array"))
}

fn string_value<'a>(value: &'a Value, label: &str) -> Result<&'a str> {
    value
        .as_str()
        .ok_or_else(|| anyhow!("{label} must be a string"))
}

fn string_from_value(value: &Value, label: &str) -> Result<String> {
    Ok(match value {
        Value::String(s) => s.clone(),
        Value::Number(_) | Value::Bool(_) => value.to_string(),
        _ => bail!("{label} must be a string, number, or boolean"),
    })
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
    usize::try_from(n).map_err(|_| anyhow!("{label} must fit in usize"))
}

fn u16_from_value(value: &Value, label: &str) -> Result<u16> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{label} must be a non-negative integer"))?;
    u16::try_from(n).map_err(|_| anyhow!("{label} must fit in u16"))
}

fn duration_from_value(value: &Value, label: &str) -> Result<Duration> {
    let millis = value
        .as_u64()
        .ok_or_else(|| anyhow!("{label} must be milliseconds as integer"))?;
    Ok(Duration::from_millis(millis))
}

fn normalize_name(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '_' | '-' | ' ' | ':'))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Phase-10 generic-surface seam for the toolbar's collapsed popup. Phase 14
/// completes toolbar/menu outcome translation and installs the final registry
/// registration; these helpers keep popup rendering from requiring a special
/// Layer implementation.
pub fn render_schema_rat_widget_toolbar_main_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetToolbarState,
) -> Result<()> {
    let widget = schema_rat_widget_toolbar_from_value(schema_or_props)?;
    let (toolbar, _popup) = widget.into_widgets(area, state);
    StatefulWidget::render(toolbar, area, buf, state);
    Ok(())
}

pub fn render_schema_rat_widget_toolbar_collapsed_popup_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetToolbarState,
) -> Result<()> {
    let widget = schema_rat_widget_toolbar_from_value(schema_or_props)?;
    let (_toolbar, popup) = widget.into_widgets(area, state);
    StatefulWidget::render(popup, area, buf, state);
    Ok(())
}

pub fn toolbar_collapsed_popup_active(state: &RatWidgetToolbarState) -> bool {
    state.collapsed_active && state.collapsed.is_popup_active()
}

// ---- Phase 14: final upstream Toolbar event/surface adapter --------------------

pub fn handle_rat_widget_toolbar_event(
    state: &mut RatWidgetToolbarState,
    focused: bool,
    event: &ratatui::crossterm::event::Event,
) -> ToolbarOutcome {
    state.container.set(focused);
    let focus = FocusBuilder::build_for(state);
    // Schema hotkeys are intentionally not reimplemented here. The widget's
    // own focused/mouse/collapsed/choice mechanics remain upstream-owned.
    HandleEvent::handle(
        state,
        event,
        ToolbarKeys::<0> {
            focus: &focus,
            keys: [],
        },
    )
}

pub fn toolbar_outcome_parts(outcome: ToolbarOutcome) -> (Outcome, Option<(&'static str, Value)>) {
    let named = match &outcome {
        ToolbarOutcome::Pressed(tool) => Some(("submit", serde_json::json!({"tool": tool}))),
        ToolbarOutcome::Checked(tool, checked) => Some((
            "change",
            serde_json::json!({"tool": tool, "checked": checked}),
        )),
        ToolbarOutcome::Selected(tool, selected) => Some((
            "change",
            serde_json::json!({"tool": tool, "selected": selected}),
        )),
        _ => None,
    };
    (outcome.into(), named)
}

pub fn rat_widget_toolbar_projection(state: &RatWidgetToolbarState) -> Value {
    serde_json::json!({
        "collapsed_active": state.collapsed_active,
        "collapsed_popup_active": state.collapsed_active && state.collapsed.is_popup_active(),
    })
}
