//! Schema builder for `rat_widget::list::List`.
//!
//! This adapter uses rat-widget's state and selection model while reusing the
//! existing tetelestui JSON list-item builders.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::list::{List as RatList, ListState as RatListState, ListStyle};
use ratatui::{
    Frame,
    widgets::{HighlightSpacing, ListDirection},
};
use ratatui_core::{buffer::Buffer, layout::Rect, widgets::StatefulWidget};
use serde_json::Value;

use crate::builders::{
    block::schema_block_from_value,
    list::{list_direction_from_value, list_items_from_value},
    style::style_from_value,
};

pub type RatWidgetList = RatList<'static>;
pub type RatWidgetListState = RatListState;

pub fn schema_rat_widget_list_from_str(schema: &str) -> Result<RatWidgetList> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget List schema JSON")?;
    schema_rat_widget_list_from_value(&value)
}

pub fn schema_rat_widget_list_from_value(value: &Value) -> Result<RatWidgetList> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetList" | "rwList")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_list_from_props(props)
}

pub fn rat_widget_list_from_props(props: &Value) -> Result<RatWidgetList> {
    match props {
        Value::Null => Ok(RatList::new(
            Vec::<ratatui::widgets::ListItem<'static>>::new(),
        )),
        Value::Array(_) => Ok(RatList::new(list_items_from_value(props)?)),
        Value::Object(obj) => {
            if let Some(calls) = obj.get("calls") {
                return rat_widget_list_from_calls(calls);
            }

            let mut widget = if let Some(v) = obj.get("items").or_else(|| obj.get("data")) {
                RatList::new(list_items_from_value(v)?)
            } else {
                RatList::new(Vec::<ratatui::widgets::ListItem<'static>>::new())
            };

            if let Some(v) = obj.get("items_set") {
                widget = widget.items(list_items_from_value(v)?);
            }

            widget = apply_rat_widget_list_props(widget, props)?;
            Ok(widget)
        }
        _ => bail!("rat-widget List props must be an object or item array"),
    }
}

pub fn apply_rat_widget_list_props(
    mut widget: RatWidgetList,
    props: &Value,
) -> Result<RatWidgetList> {
    if props.is_null() || props.is_array() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget List props must be an object"))?;

    let mut styles = ListStyle::default();
    let mut use_styles = false;

    if let Some(v) = obj.get("block") {
        styles.block = Some(schema_block_from_value(v)?);
        use_styles = true;
    }

    if let Some(v) = obj.get("style") {
        styles.style = style_from_value(v)?;
        use_styles = true;
    }

    if let Some(v) = obj
        .get("select_style")
        .or_else(|| obj.get("selected_style"))
        .or_else(|| obj.get("select"))
    {
        styles.select = Some(style_from_value(v)?);
        use_styles = true;
    }

    if let Some(v) = obj
        .get("focus_style")
        .or_else(|| obj.get("focused_style"))
        .or_else(|| obj.get("focus"))
    {
        styles.focus = Some(style_from_value(v)?);
        use_styles = true;
    }

    if let Some(v) = obj.get("border_style") {
        styles.border_style = Some(style_from_value(v)?);
        use_styles = true;
    }

    if let Some(v) = obj.get("title_style") {
        styles.title_style = Some(style_from_value(v)?);
        use_styles = true;
    }

    if let Some(v) = obj.get("scroll_padding") {
        styles.scroll_padding = Some(usize_from_value(v, "scroll_padding")?);
        use_styles = true;
    }

    if let Some(v) = obj.get("highlight_spacing") {
        styles.highlight_spacing = Some(highlight_spacing_from_value(v)?);
        use_styles = true;
    }

    if let Some(v) = obj.get("highlight_symbol") {
        styles.highlight_symbol = Some(static_str_from_value(v, "highlight_symbol")?);
        use_styles = true;
    }

    if let Some(v) = obj.get("repeat_highlight_symbol") {
        styles.repeat_highlight_symbol = Some(bool_from_value(v, "repeat_highlight_symbol")?);
        use_styles = true;
    }

    if use_styles {
        widget = widget.styles(styles);
    }

    if let Some(v) = obj.get("direction") {
        widget = widget.direction(list_direction_from_value(v)?);
    }

    Ok(widget)
}

pub fn rat_widget_list_state_from_value(value: &Value) -> Result<RatWidgetListState> {
    let obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let id = obj
        .and_then(|o| o.get("id"))
        .or_else(|| props_obj.and_then(|o| o.get("id")))
        .and_then(Value::as_str);

    let mut state = if let Some(id) = id {
        RatListState::named(id)
    } else {
        RatListState::new()
    };

    let inferred_rows = props_obj
        .and_then(|o| o.get("items").or_else(|| o.get("data")))
        .and_then(Value::as_array)
        .map(Vec::len);

    if let Some(rows) = inferred_rows {
        state.rows_changed(rows);
    }

    let state_value = obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    if let Some(state_obj) = state_value.and_then(Value::as_object) {
        if let Some(v) = state_obj.get("rows") {
            state.rows_changed(usize_from_value(v, "state.rows")?);
        }
        if let Some(v) = state_obj.get("offset") {
            state.set_offset(usize_from_value(v, "state.offset")?);
        }
        if let Some(v) = state_obj.get("selected") {
            if v.is_null() {
                state.select(None);
            } else {
                state.select(Some(usize_from_value(v, "state.selected")?));
            }
        }
        if let Some(v) = state_obj.get("focused") {
            state.focus.set(bool_from_value(v, "state.focused")?);
        }
        if let Some(v) = state_obj.get("scroll_selection") {
            state.set_scroll_selection(bool_from_value(v, "state.scroll_selection")?);
        }
    }

    if let Some(v) = obj
        .and_then(|o| o.get("focused"))
        .or_else(|| props_obj.and_then(|o| o.get("focused")))
    {
        state.focus.set(bool_from_value(v, "focused")?);
    }

    Ok(state)
}

pub fn render_schema_rat_widget_list(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetListState,
) -> Result<()> {
    render_schema_rat_widget_list_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_list_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetListState,
) -> Result<()> {
    let widget = schema_rat_widget_list_from_value(schema_or_props)?;
    StatefulWidget::render(widget, area, buf, state);
    Ok(())
}

pub fn schema_rat_widget_list_len(schema_or_props: &Value) -> Result<usize> {
    Ok(schema_rat_widget_list_from_value(schema_or_props)?.len())
}

pub fn schema_rat_widget_list_is_empty(schema_or_props: &Value) -> Result<bool> {
    Ok(schema_rat_widget_list_from_value(schema_or_props)?.is_empty())
}

pub fn rat_widget_list_selected(state: &RatWidgetListState) -> Option<usize> {
    state.selected()
}

pub fn rat_widget_list_offset(state: &RatWidgetListState) -> usize {
    state.offset()
}

pub fn rat_widget_list_rows(state: &RatWidgetListState) -> usize {
    state.rows()
}

pub fn rat_widget_list_state_to_json(state: &RatWidgetListState) -> Value {
    serde_json::json!({
        "selected": state.selected(),
        "offset": state.offset(),
        "rows": state.rows(),
    })
}

pub fn rat_widget_list_value_to_json(state: &RatWidgetListState) -> Value {
    state
        .selected()
        .map_or(Value::Null, |selected| serde_json::json!(selected))
}

pub fn set_rat_widget_list_value_from_json(
    state: &mut RatWidgetListState,
    value: &Value,
) -> Result<bool> {
    let before = state.selected();
    if value.is_null() {
        state.select(None);
    } else {
        state.select(Some(usize_from_value(value, "list selection")?));
    }
    Ok(before != state.selected())
}

pub fn apply_rat_widget_list_state_from_value(
    state: &mut RatWidgetListState,
    value: &Value,
) -> Result<()> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget List state update must be an object"))?;
    if let Some(v) = obj.get("rows") {
        state.rows_changed(usize_from_value(v, "state.rows")?);
    }
    if let Some(v) = obj.get("offset") {
        state.set_offset(usize_from_value(v, "state.offset")?);
    }
    if let Some(v) = obj.get("selected") {
        if v.is_null() {
            state.select(None);
        } else {
            state.select(Some(usize_from_value(v, "state.selected")?));
        }
    }
    if let Some(v) = obj.get("focused") {
        state.focus.set(bool_from_value(v, "state.focused")?);
    }
    if let Some(v) = obj.get("scroll_selection") {
        state.set_scroll_selection(bool_from_value(v, "state.scroll_selection")?);
    }
    Ok(())
}

fn rat_widget_list_from_calls(calls: &Value) -> Result<RatWidgetList> {
    let calls = calls
        .as_array()
        .ok_or_else(|| anyhow!("rat-widget List calls must be an array"))?;

    let mut widget = RatList::new(Vec::<ratatui::widgets::ListItem<'static>>::new());

    for call in calls {
        let method = call
            .get("method")
            .or_else(|| call.get("call"))
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("rat-widget List call requires method/call"))?;

        widget = match normalize(method).as_str() {
            "new" | "items" => RatList::new(list_items_from_value(value_arg(call, "items")?)?),
            "itemsset" => widget.items(list_items_from_value(value_arg(call, "items")?)?),
            "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
            "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
            "selectstyle" | "selectedstyle" | "select" => {
                widget.select_style(style_from_value(value_arg(call, "select_style")?)?)
            }
            "focusstyle" | "focusedstyle" | "focus" => {
                widget.focus_style(style_from_value(value_arg(call, "focus_style")?)?)
            }
            "direction" => widget.direction(direction_from_value(value_arg(call, "direction")?)?),
            other => bail!("unknown rat-widget List method `{other}`"),
        };
    }

    Ok(widget)
}

fn direction_from_value(value: &Value) -> Result<ListDirection> {
    list_direction_from_value(value)
}

fn highlight_spacing_from_value(value: &Value) -> Result<HighlightSpacing> {
    let s = value
        .as_str()
        .ok_or_else(|| anyhow!("HighlightSpacing must be a string"))?;

    match normalize(s).as_str() {
        "always" => Ok(HighlightSpacing::Always),
        "whenselected" | "selected" => Ok(HighlightSpacing::WhenSelected),
        "never" => Ok(HighlightSpacing::Never),
        other => bail!("unknown HighlightSpacing `{other}`"),
    }
}

fn usize_from_value(value: &Value, label: &str) -> Result<usize> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{label} must be a number"))?;
    usize::try_from(n).map_err(|_| anyhow!("{label} is out of usize range"))
}

fn bool_from_value(value: &Value, label: &str) -> Result<bool> {
    value
        .as_bool()
        .ok_or_else(|| anyhow!("{label} must be bool"))
}

fn static_str_from_value(value: &Value, label: &str) -> Result<&'static str> {
    let s = value
        .as_str()
        .ok_or_else(|| anyhow!("{label} must be a string"))?;
    Ok(super::static_text::intern(s))
}

fn value_arg<'a>(call: &'a Value, name: &str) -> Result<&'a Value> {
    call.get(name)
        .or_else(|| call.get("value"))
        .ok_or_else(|| anyhow!("rat-widget List `{name}` call requires `{name}` or `value`"))
}

fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| *c != '_' && *c != '-' && !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase()
}
