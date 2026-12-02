//! Schema builder for `rat_widget::tabbed::Tabbed`.
//!
//! `Tabbed` renders only the tab chrome. Render the selected tab body inside
//! `TabbedState::widget_area` after layout and before the tab overlay.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::tabbed::{
    LayoutWidget, TabPlacement, TabType, Tabbed, TabbedState, TabbedStyle, TabbedWidget,
};
use ratatui::{
    Frame,
    crossterm::event::{Event as CrosstermEvent, KeyCode, KeyEventKind, KeyModifiers},
};
use ratatui_core::{buffer::Buffer, layout::Rect, text::Line, widgets::StatefulWidget};
use serde_json::{Value, json};

use crate::builders::{
    block::schema_block_from_value, line::schema_line_from_value, style::style_from_value,
};

pub type RatWidgetTabbed = Tabbed<'static>;
pub type RatWidgetTabbedState = TabbedState;
pub type RatWidgetTabbedLayout = LayoutWidget<'static>;
pub type RatWidgetTabbedWidget = TabbedWidget<'static>;

pub fn schema_rat_widget_tabbed_from_str(schema: &str) -> Result<RatWidgetTabbed> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget Tabbed schema JSON")?;
    schema_rat_widget_tabbed_from_value(&value)
}

pub fn schema_rat_widget_tabbed_from_value(value: &Value) -> Result<RatWidgetTabbed> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetTabbed" | "rwTabbed")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_tabbed_from_props(props)
}

pub fn rat_widget_tabbed_from_props(props: &Value) -> Result<RatWidgetTabbed> {
    let mut widget = Tabbed::new();
    widget = apply_rat_widget_tabbed_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_tabbed_props(
    mut widget: RatWidgetTabbed,
    props: &Value,
) -> Result<RatWidgetTabbed> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Tabbed props must be an object"))?;

    if let Some(v) = obj
        .get("tabs")
        .or_else(|| obj.get("items"))
        .or_else(|| obj.get("titles"))
    {
        widget = widget.tabs(lines_from_value(v, "Tabbed tabs")?);
    }
    if let Some(v) = obj.get("tab_type").or_else(|| obj.get("type_style")) {
        widget = widget.tab_type(tab_type_from_value(v)?);
    }
    if let Some(v) = obj.get("placement").or_else(|| obj.get("position")) {
        widget = widget.placement(tab_placement_from_value(v)?);
    }
    if let Some(v) = obj.get("closeable").or_else(|| obj.get("closable")) {
        widget = widget.closeable(bool_from_value(v, "closeable")?);
    }
    if let Some(v) = obj.get("block") {
        widget = widget.block(schema_block_from_value(v)?);
    }
    if let Some(v) = obj.get("styles") {
        widget = widget.styles(tabbed_style_from_value(v)?);
    }
    if let Some(v) = obj.get("style") {
        widget = widget.style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("tab_style").or_else(|| obj.get("tab")) {
        widget = widget.tab_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("hover_style").or_else(|| obj.get("hover")) {
        widget = widget.hover_style(style_from_value(v)?);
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

    if let Some(calls) = obj.get("calls") {
        for call in array_from_value(calls, "rat-widget Tabbed calls")? {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget Tabbed call requires method/call"))?;

            widget = match normalize_name(method).as_str() {
                "new" | "default" => Tabbed::new(),
                "tabs" | "items" | "titles" => {
                    widget.tabs(lines_from_value(value_arg(call, "tabs")?, "Tabbed tabs")?)
                }
                "tabtype" => widget.tab_type(tab_type_from_value(value_arg(call, "tab_type")?)?),
                "placement" | "position" => {
                    widget.placement(tab_placement_from_value(value_arg(call, "placement")?)?)
                }
                "closeable" | "closable" => {
                    widget.closeable(bool_from_value(value_arg(call, "closeable")?, "closeable")?)
                }
                "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
                "styles" => widget.styles(tabbed_style_from_value(value_arg(call, "styles")?)?),
                "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                "tabstyle" | "tab" => {
                    widget.tab_style(style_from_value(value_arg(call, "tab_style")?)?)
                }
                "hoverstyle" | "hover" => {
                    widget.hover_style(style_from_value(value_arg(call, "hover_style")?)?)
                }
                "selectstyle" | "selectedstyle" | "select" => {
                    widget.select_style(style_from_value(value_arg(call, "select_style")?)?)
                }
                "focusstyle" | "focusedstyle" | "focus" => {
                    widget.focus_style(style_from_value(value_arg(call, "focus_style")?)?)
                }
                other => bail!("unknown rat-widget Tabbed method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_tabbed_state_from_value(value: &Value) -> Result<RatWidgetTabbedState> {
    let obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let id = obj
        .and_then(|o| o.get("id"))
        .or_else(|| props_obj.and_then(|o| o.get("id")))
        .and_then(Value::as_str);

    let mut state = if let Some(id) = id {
        TabbedState::named(id)
    } else {
        TabbedState::new()
    };

    let state_value = obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    if let Some(state_obj) = state_value.and_then(Value::as_object) {
        apply_tabbed_state_object(&mut state, state_obj)?;
    }

    if let Some(v) = obj
        .and_then(|o| o.get("focused"))
        .or_else(|| props_obj.and_then(|o| o.get("focused")))
    {
        state.focus.set(bool_from_value(v, "focused")?);
    }

    Ok(state)
}

pub fn apply_rat_widget_tabbed_state_from_value(
    state: &mut RatWidgetTabbedState,
    value: &Value,
) -> Result<()> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Tabbed state update must be an object"))?;
    apply_tabbed_state_object(state, obj)
}

pub fn render_schema_rat_widget_tabbed(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetTabbedState,
) -> Result<()> {
    render_schema_rat_widget_tabbed_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_tabbed_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetTabbedState,
) -> Result<()> {
    if let Some(content) = selected_tab_content(schema_or_props, state) {
        let widget_area =
            render_schema_rat_widget_tabbed_layout_to_buffer(area, buf, schema_or_props, state)?;
        crate::registry::SchemaElementRegistry::core().render_value_to_buffer(
            widget_area,
            buf,
            content,
        )?;
        render_schema_rat_widget_tabbed_tabs_to_buffer(area, buf, schema_or_props, state)?;
        return Ok(());
    }

    let widget = schema_rat_widget_tabbed_from_value(schema_or_props)?;
    StatefulWidget::render(widget, area, buf, state);
    Ok(())
}

pub fn render_schema_rat_widget_tabbed_layout_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetTabbedState,
) -> Result<Rect> {
    let widget = schema_rat_widget_tabbed_from_value(schema_or_props)?;
    let (layout, _) = widget.into_widgets();
    StatefulWidget::render(layout, area, buf, state);
    Ok(state.widget_area)
}

pub fn render_schema_rat_widget_tabbed_tabs_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetTabbedState,
) -> Result<()> {
    let widget = schema_rat_widget_tabbed_from_value(schema_or_props)?;
    let (_, tabs) = widget.into_widgets();
    StatefulWidget::render(tabs, area, buf, state);
    Ok(())
}

pub fn handle_tabbed_event_with_defaults(
    state: &mut RatWidgetTabbedState,
    focused: bool,
    event: &CrosstermEvent,
) -> rat_widget::event::Outcome {
    if focused {
        if let CrosstermEvent::Key(key) = event {
            if key.kind == KeyEventKind::Press {
                let next = (key.code == KeyCode::Tab
                    && (key.modifiers == KeyModifiers::CONTROL
                        || key.modifiers == (KeyModifiers::CONTROL | KeyModifiers::ALT)))
                    || (key.code == KeyCode::PageDown && key.modifiers == KeyModifiers::CONTROL);
                let prev = (key.code == KeyCode::BackTab
                    && key.modifiers.contains(KeyModifiers::CONTROL))
                    || (key.code == KeyCode::Tab
                        && key.modifiers.contains(KeyModifiers::CONTROL)
                        && key.modifiers.contains(KeyModifiers::SHIFT))
                    || (key.code == KeyCode::PageUp && key.modifiers == KeyModifiers::CONTROL);
                if next || prev {
                    let count = state.tab_title_areas.len();
                    if count > 0 {
                        let current = state.selected().unwrap_or(0).min(count - 1);
                        let selected = if next {
                            (current + 1) % count
                        } else {
                            current.checked_sub(1).unwrap_or(count - 1)
                        };
                        state.select(Some(selected));
                        return rat_widget::event::Outcome::Changed;
                    }
                }
            }
        }
    }
    let outcome = rat_widget::tabbed::handle_events(state, focused, event);
    outcome.into()
}

pub fn rat_widget_tabbed_state_to_json(state: &RatWidgetTabbedState) -> Value {
    json!({
        "area": rect_to_json(state.area),
        "block_area": rect_to_json(state.block_area),
        "widget_area": rect_to_json(state.widget_area),
        "tab_title_area": rect_to_json(state.tab_title_area),
        "tab_title_areas": state.tab_title_areas.iter().map(|r| rect_to_json(*r)).collect::<Vec<_>>(),
        "tab_title_close_areas": state.tab_title_close_areas.iter().map(|r| rect_to_json(*r)).collect::<Vec<_>>(),
        "selected": state.selected(),
    })
}

pub fn rat_widget_tabbed_selected(state: &RatWidgetTabbedState) -> Option<usize> {
    state.selected()
}

fn selected_tab_content<'a>(
    schema_or_props: &'a Value,
    state: &RatWidgetTabbedState,
) -> Option<&'a Value> {
    let props = schema_or_props.get("props").unwrap_or(schema_or_props);
    let contents = props
        .get("contents")
        .or_else(|| props.get("content"))
        .or_else(|| schema_or_props.get("children"))
        .and_then(Value::as_array)?;
    let selected = state
        .selected()
        .unwrap_or(0)
        .min(contents.len().saturating_sub(1));
    contents.get(selected)
}

fn apply_tabbed_state_object(
    state: &mut RatWidgetTabbedState,
    obj: &serde_json::Map<String, Value>,
) -> Result<()> {
    if let Some(v) = obj.get("selected") {
        if v.is_null() {
            state.select(None);
        } else {
            state.select(Some(usize_from_value(v, "state.selected")?));
        }
    }
    if let Some(v) = obj.get("focused").or_else(|| obj.get("focus")) {
        state.focus.set(bool_from_value(v, "state.focused")?);
    }
    Ok(())
}

fn tabbed_style_from_value(value: &Value) -> Result<TabbedStyle> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("TabbedStyle must be an object"))?;
    let mut style = TabbedStyle::default();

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
    if let Some(v) = obj.get("tab_style").or_else(|| obj.get("tab")) {
        style.tab = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("hover_style").or_else(|| obj.get("hover")) {
        style.hover = Some(style_from_value(v)?);
    }
    if let Some(v) = obj
        .get("select_style")
        .or_else(|| obj.get("selected_style"))
        .or_else(|| obj.get("select"))
    {
        style.select = Some(style_from_value(v)?);
    }
    if let Some(v) = obj
        .get("focus_style")
        .or_else(|| obj.get("focused_style"))
        .or_else(|| obj.get("focus"))
    {
        style.focus = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("tab_type") {
        style.tab_type = Some(tab_type_from_value(v)?);
    }
    if let Some(v) = obj.get("placement").or_else(|| obj.get("position")) {
        style.placement = Some(tab_placement_from_value(v)?);
    }

    Ok(style)
}

fn tab_type_from_value(value: &Value) -> Result<TabType> {
    match normalize_name(string_value(value, "TabType")?).as_str() {
        "attached" => Ok(TabType::Attached),
        "glued" => Ok(TabType::Glued),
        other => bail!("unknown TabType `{other}`"),
    }
}

fn tab_placement_from_value(value: &Value) -> Result<TabPlacement> {
    match normalize_name(string_value(value, "TabPlacement")?).as_str() {
        "top" => Ok(TabPlacement::Top),
        "left" => Ok(TabPlacement::Left),
        "right" => Ok(TabPlacement::Right),
        "bottom" => Ok(TabPlacement::Bottom),
        other => bail!("unknown TabPlacement `{other}`"),
    }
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

fn value_arg<'a>(call: &'a Value, name: &str) -> Result<&'a Value> {
    call.get(name)
        .or_else(|| call.get("value"))
        .ok_or_else(|| anyhow!("rat-widget Tabbed `{name}` call requires `{name}` or `value`"))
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

fn rect_to_json(rect: Rect) -> Value {
    json!({
        "x": rect.x,
        "y": rect.y,
        "width": rect.width,
        "height": rect.height,
    })
}

fn normalize_name(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '_' | '-' | ' ' | ':'))
        .flat_map(char::to_lowercase)
        .collect()
}
