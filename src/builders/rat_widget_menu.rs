//! Schema builder for `rat_widget::menu::MenuLine`.
//!
//! This adapter exposes the rat-widget/rat-menu public builder API without
//! replacing menu internals.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::event::{HandleEvent, MenuOutcome, Popup, Regular};
use rat_widget::menu::{
    MenuBuilder, MenuLine, MenuLineState, MenuStructure, Menubar, MenubarState, PopupConstraint,
    PopupMenu, PopupMenuState, StaticMenu,
};
use ratatui::Frame;
use ratatui_core::{buffer::Buffer, layout::Rect, widgets::StatefulWidget};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};

use crate::builders::{
    block::schema_block_from_value, line::schema_line_from_value, style::style_from_value,
};

pub type RatWidgetMenu = MenuLine<'static>;
pub type RatWidgetMenuState = MenuLineState;
pub type RatWidgetMenuLine = MenuLine<'static>;
pub type RatWidgetMenuLineState = MenuLineState;

pub fn schema_rat_widget_menu_from_str(schema: &str) -> Result<RatWidgetMenu> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget MenuLine schema JSON")?;
    schema_rat_widget_menu_from_value(&value)
}

pub fn schema_rat_widget_menu_from_value(value: &Value) -> Result<RatWidgetMenu> {
    menu_from_value_with(value, static_str_from_value)
}

fn menu_from_value_with<'a, 'v>(
    value: &'v Value,
    text: impl Fn(&'v Value, &str) -> Result<&'a str> + Copy,
) -> Result<MenuLine<'a>> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetMenuLine" | "rwMenuLine")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    apply_menu_props_with(MenuLine::new(), props, text)
}

pub fn rat_widget_menu_from_props(props: &Value) -> Result<RatWidgetMenu> {
    let mut widget = MenuLine::new();
    widget = apply_rat_widget_menu_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_menu_props(widget: RatWidgetMenu, props: &Value) -> Result<RatWidgetMenu> {
    apply_menu_props_with(widget, props, static_str_from_value)
}

fn apply_menu_props_with<'a, 'v>(
    mut widget: MenuLine<'a>,
    props: &'v Value,
    text: impl Fn(&'v Value, &str) -> Result<&'a str> + Copy,
) -> Result<MenuLine<'a>> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget MenuLine props must be an object"))?;

    if let Some(v) = obj.get("title") {
        widget = widget.title(line_or_string(v)?);
    }

    if let Some(v) = obj.get("items").or_else(|| obj.get("menus")) {
        widget = apply_items_with(widget, v, text)?;
    }

    if let Some(v) = obj.get("style") {
        widget = widget.style(style_from_value(v)?);
    }

    if let Some(v) = obj.get("block") {
        widget = widget.block(schema_block_from_value(v)?);
    }

    if let Some(v) = obj.get("highlight_style").or_else(|| obj.get("highlight")) {
        widget = widget.highlight_style(style_from_value(v)?);
    }

    if let Some(v) = obj.get("disabled_style").or_else(|| obj.get("disabled")) {
        widget = widget.disabled_style(style_from_value(v)?);
    }

    if let Some(v) = obj.get("right_style").or_else(|| obj.get("right")) {
        widget = widget.right_style(style_from_value(v)?);
    }

    if let Some(v) = obj.get("title_style") {
        widget = widget.title_style(style_from_value(v)?);
    }

    if let Some(v) = obj.get("focus_style").or_else(|| obj.get("focus")) {
        widget = widget.focus_style(style_from_value(v)?);
    }

    if let Some(calls) = obj.get("calls") {
        for call in calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget MenuLine calls must be an array"))?
        {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget MenuLine call requires method/call"))?;

            widget = match normalize(method).as_str() {
                "new" | "default" => MenuLine::new(),
                "title" => widget.title(line_or_string(value_arg(call, "title")?)?),
                "itemparsed" => widget.item_parsed(text(value_arg(call, "item")?, "item")?),
                "itemstr" => widget.item_str(text(value_arg(call, "item")?, "item")?),
                "itemstring" | "item" => {
                    widget.item_string(string_from_value(value_arg(call, "item")?, "item")?)
                }
                "items" | "menus" => apply_items_with(widget, value_arg(call, "items")?, text)?,
                "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
                "highlightstyle" | "highlight" => {
                    widget.highlight_style(style_from_value(value_arg(call, "highlight_style")?)?)
                }
                "disabledstyle" | "disabled" => {
                    widget.disabled_style(style_from_value(value_arg(call, "disabled_style")?)?)
                }
                "rightstyle" | "right" => {
                    widget.right_style(style_from_value(value_arg(call, "right_style")?)?)
                }
                "titlestyle" => {
                    widget.title_style(style_from_value(value_arg(call, "title_style")?)?)
                }
                "focusstyle" | "focus" => {
                    widget.focus_style(style_from_value(value_arg(call, "focus_style")?)?)
                }
                other => bail!("unknown rat-widget MenuLine method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_menu_state_from_value(value: &Value) -> Result<RatWidgetMenuState> {
    let obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let id = obj
        .and_then(|o| o.get("id"))
        .or_else(|| props_obj.and_then(|o| o.get("id")))
        .and_then(Value::as_str);

    let mut state = if let Some(id) = id {
        MenuLineState::named(id)
    } else {
        MenuLineState::new()
    };

    let state_value = obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    if let Some(state_obj) = state_value.and_then(Value::as_object) {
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
    }

    if let Some(v) = obj
        .and_then(|o| o.get("focused"))
        .or_else(|| props_obj.and_then(|o| o.get("focused")))
    {
        state.focus.set(bool_from_value(v, "focused")?);
    }

    Ok(state)
}

pub fn render_schema_rat_widget_menu(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetMenuState,
) -> Result<()> {
    render_schema_rat_widget_menu_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_menu_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetMenuState,
) -> Result<()> {
    let widget = menu_from_value_with(schema_or_props, borrowed_str_from_value)?;
    StatefulWidget::render(widget, area, buf, state);
    Ok(())
}

pub fn schema_rat_widget_menu_width(schema_or_props: &Value) -> Result<u16> {
    Ok(menu_from_value_with(schema_or_props, borrowed_str_from_value)?.width())
}

pub fn rat_widget_menu_selected(state: &RatWidgetMenuState) -> Option<usize> {
    state.selected()
}

fn apply_items_with<'a, 'v>(
    mut widget: MenuLine<'a>,
    value: &'v Value,
    text: impl Fn(&'v Value, &str) -> Result<&'a str> + Copy,
) -> Result<MenuLine<'a>> {
    let items = value
        .as_array()
        .ok_or_else(|| anyhow!("MenuLine items must be an array"))?;

    for item in items {
        widget = apply_item_with(widget, item, text)?;
    }

    Ok(widget)
}

fn apply_item_with<'a, 'v>(
    widget: MenuLine<'a>,
    value: &'v Value,
    item_text: impl Fn(&'v Value, &str) -> Result<&'a str>,
) -> Result<MenuLine<'a>> {
    if value.is_string() {
        return Ok(widget.item_parsed(item_text(value, "item")?));
    }

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("MenuLine item must be string or object"))?;

    let text = obj
        .get("text")
        .or_else(|| obj.get("label"))
        .or_else(|| obj.get("item"))
        .ok_or_else(|| anyhow!("MenuLine item object requires text/label/item"))?;

    if obj.get("parsed").and_then(Value::as_bool).unwrap_or(true) {
        Ok(widget.item_parsed(item_text(text, "item.text")?))
    } else if obj
        .get("borrowed")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        Ok(widget.item_str(item_text(text, "item.text")?))
    } else {
        Ok(widget.item_string(string_from_value(text, "item.text")?))
    }
}

fn line_or_string<'a>(value: &Value) -> Result<ratatui::text::Line<'a>> {
    if let Some(s) = value.as_str() {
        Ok(ratatui::text::Line::from(s.to_string()))
    } else {
        schema_line_from_value(value)
    }
}

fn string_from_value(value: &Value, label: &str) -> Result<String> {
    value
        .as_str()
        .map(ToOwned::to_owned)
        .ok_or_else(|| anyhow!("{label} must be a string"))
}

fn static_str_from_value(value: &Value, label: &str) -> Result<&'static str> {
    Ok(super::static_text::intern(borrowed_str_from_value(
        value, label,
    )?))
}

fn borrowed_str_from_value<'v>(value: &'v Value, label: &str) -> Result<&'v str> {
    value
        .as_str()
        .ok_or_else(|| anyhow!("{label} must be a string"))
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

fn value_arg<'a>(call: &'a Value, name: &str) -> Result<&'a Value> {
    call.get(name)
        .or_else(|| call.get("value"))
        .ok_or_else(|| anyhow!("rat-widget MenuLine `{name}` call requires `{name}` or `value`"))
}

fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| *c != '_' && *c != '-' && !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase()
}

// ---- Phase 14: complete upstream menu adapters ---------------------------------

pub type RatWidgetPopupMenu = PopupMenu<'static>;
pub type RatWidgetPopupMenuState = PopupMenuState;
pub type RatWidgetMenubar = Menubar<'static>;
pub type RatWidgetMenubarState = MenubarState;

/// Translate upstream rat-menu outcomes into Tetelestui's generic event result.
/// Navigation stays entirely upstream; only semantic outcomes are named here.
pub fn menu_outcome_parts(
    outcome: MenuOutcome,
) -> (rat_widget::event::Outcome, Option<(&'static str, Value)>) {
    use rat_widget::event::Outcome;
    let named = match &outcome {
        MenuOutcome::Selected(n) => Some(("change", serde_json::json!({"selected": n}))),
        MenuOutcome::Activated(n) => Some(("submit", serde_json::json!({"selected": n}))),
        MenuOutcome::MenuSelected(menu, item) => Some((
            "change",
            serde_json::json!({"menu": menu, "selected": item}),
        )),
        MenuOutcome::MenuActivated(menu, item) => Some((
            "submit",
            serde_json::json!({"menu": menu, "selected": item}),
        )),
        MenuOutcome::Hide => Some(("close", Value::Null)),
        _ => None,
    };
    (outcome.into(), named)
}

pub fn handle_rat_widget_menu_line_event(
    state: &mut RatWidgetMenuLineState,
    focused: bool,
    event: &ratatui::crossterm::event::Event,
) -> MenuOutcome {
    state.focus.set(focused);
    HandleEvent::handle(state, event, Regular)
}

pub fn schema_rat_widget_popup_menu_from_value(value: &Value) -> Result<RatWidgetPopupMenu> {
    popup_menu_from_value_with(value, static_str_from_value)
}

fn popup_menu_from_value_with<'a, 'v>(
    value: &'v Value,
    item_text: impl Fn(&'v Value, &str) -> Result<&'a str>,
) -> Result<PopupMenu<'a>> {
    let props = value.get("props").unwrap_or(value);
    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rwPopupMenu props must be an object"))?;
    let mut widget = PopupMenu::new();
    if let Some(items) = obj.get("items") {
        for item in items
            .as_array()
            .ok_or_else(|| anyhow!("rwPopupMenu items must be an array"))?
        {
            if item.is_string() {
                widget = widget.item_parsed(item_text(item, "item")?);
            } else if let Some(o) = item.as_object() {
                let text = o
                    .get("text")
                    .or_else(|| o.get("label"))
                    .ok_or_else(|| anyhow!("rwPopupMenu item requires text/label"))?;
                widget = widget.item_parsed(item_text(text, "item.text")?);
            } else {
                bail!("rwPopupMenu item must be string/object");
            }
        }
    }
    if let Some(v) = obj.get("style") {
        widget = widget.style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("block") {
        widget = widget.block(schema_block_from_value(v)?);
    }
    if let Some(v) = obj.get("highlight_style") {
        widget = widget.highlight_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("disabled_style") {
        widget = widget.disabled_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("right_style") {
        widget = widget.right_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("focus_style") {
        widget = widget.focus_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("menu_width") {
        widget = widget.menu_width(
            u16::try_from(
                v.as_u64()
                    .ok_or_else(|| anyhow!("menu_width must be numeric"))?,
            )
            .map_err(|_| anyhow!("menu_width out of range"))?,
        );
    }
    if let Some(v) = obj.get("offset").and_then(Value::as_array) {
        if v.len() == 2 {
            widget = widget.offset((
                v[0].as_i64().unwrap_or(0) as i16,
                v[1].as_i64().unwrap_or(0) as i16,
            ));
        }
    }
    Ok(widget)
}

pub fn rat_widget_popup_menu_state_from_value(value: &Value) -> Result<RatWidgetPopupMenuState> {
    let mut state = PopupMenuState::new();
    let props = value.get("props").unwrap_or(value);
    let state_v = value.get("state").or_else(|| props.get("state"));
    if let Some(o) = state_v.and_then(Value::as_object) {
        if let Some(v) = o.get("selected") {
            state.select(if v.is_null() {
                None
            } else {
                Some(usize_from_value(v, "state.selected")?)
            });
        }
        if let Some(v) = o.get("active") {
            state.set_active(bool_from_value(v, "state.active")?);
        }
        if let Some(v) = o.get("popup_z").and_then(Value::as_u64) {
            state.set_popup_z(v as u16);
        }
    }
    Ok(state)
}

pub fn render_schema_rat_widget_popup_menu_surface_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    node: &Value,
    state: &mut RatWidgetPopupMenuState,
) -> Result<()> {
    let widget = popup_menu_from_value_with(node, borrowed_str_from_value)?
        .constraint(PopupConstraint::Position(area.x, area.y))
        .boundary(buf.area);
    StatefulWidget::render(widget, area, buf, state);
    Ok(())
}

pub fn popup_menu_active(state: &RatWidgetPopupMenuState) -> bool {
    state.is_active()
}

pub fn handle_rat_widget_popup_menu_event(
    state: &mut RatWidgetPopupMenuState,
    focused: bool,
    event: &ratatui::crossterm::event::Event,
) -> MenuOutcome {
    state.focus.set(focused);
    HandleEvent::handle(state, event, Popup)
}

#[derive(Debug)]
struct SchemaMenu<'a> {
    roots: Vec<(&'a str, Vec<&'a str>)>,
}

impl<'a, 'v: 'a> MenuStructure<'a> for SchemaMenu<'v> {
    fn menus(&'a self, menu: &mut MenuBuilder<'a>) {
        for (label, _) in &self.roots {
            menu.item_parsed(label);
        }
    }

    fn submenu(&'a self, n: usize, submenu: &mut MenuBuilder<'a>) {
        if let Some((_, items)) = self.roots.get(n) {
            for item in items {
                submenu.item_parsed(item);
            }
        }
    }
}

fn menu_structure_from_props(props: &Value) -> Result<SchemaMenu<'_>> {
    let menus = props
        .get("menus")
        .or_else(|| props.get("items"))
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("rwMenubar requires props.menus array"))?;
    let mut roots = Vec::with_capacity(menus.len());
    for menu in menus {
        let o = menu
            .as_object()
            .ok_or_else(|| anyhow!("rwMenubar menu must be an object"))?;
        let label = o
            .get("label")
            .or_else(|| o.get("text"))
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("rwMenubar menu requires label"))?;
        let items = o
            .get("items")
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("rwMenubar menu requires items"))?
            .iter()
            .map(|v| {
                v.as_str()
                    .ok_or_else(|| anyhow!("rwMenubar submenu item must be string"))
            })
            .collect::<Result<Vec<_>>>()?;
        roots.push((label, items));
    }
    Ok(SchemaMenu { roots })
}

// Compatibility for callers requesting a widget that outlives the source JSON.
// Normal rendering uses the borrowed structure above instead.
type StaticMenuKey = Vec<(&'static str, Vec<&'static str>)>;
static STATIC_MENUS: LazyLock<Mutex<HashMap<StaticMenuKey, &'static StaticMenu>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn static_menu_from_props(props: &Value) -> Result<&'static StaticMenu> {
    let structure = menu_structure_from_props(props)?;
    let key: StaticMenuKey = structure
        .roots
        .into_iter()
        .map(|(label, items)| {
            (
                super::static_text::intern(label),
                items.into_iter().map(super::static_text::intern).collect(),
            )
        })
        .collect();
    let mut cache = STATIC_MENUS
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if let Some(&menu) = cache.get(&key) {
        return Ok(menu);
    }
    let roots = key
        .iter()
        .map(|(label, items)| {
            let items: &'static [&'static str] = Box::leak(items.clone().into_boxed_slice());
            (*label, items)
        })
        .collect::<Vec<_>>();
    let menu: &'static StaticMenu = Box::leak(Box::new(StaticMenu {
        menu: Box::leak(roots.into_boxed_slice()),
    }));
    cache.insert(key, menu);
    Ok(menu)
}

pub fn schema_rat_widget_menubar_from_value(value: &Value) -> Result<RatWidgetMenubar> {
    let props = value.get("props").unwrap_or(value);
    let structure = static_menu_from_props(props)?;
    menubar_from_props(props, structure)
}

fn menubar_from_props<'a>(
    props: &Value,
    structure: &'a dyn MenuStructure<'a>,
) -> Result<Menubar<'a>> {
    let mut widget = Menubar::new(structure);
    if let Some(v) = props.get("style") {
        widget = widget.style(style_from_value(v)?);
    }
    if let Some(v) = props.get("block") {
        widget = widget.block(schema_block_from_value(v)?);
    }
    if let Some(v) = props.get("right_style") {
        widget = widget.right_style(style_from_value(v)?);
    }
    if let Some(v) = props.get("focus_style") {
        widget = widget.focus_style(style_from_value(v)?);
    }
    // Popup styles belong to the Menubar configuration, not MenubarPopup.
    // v3.2.1 exposes popup_focus_style and popup_right_style here.
    if let Some(v) = props
        .get("submenu_focus_style")
        .or_else(|| props.get("submenu_highlight_style"))
    {
        widget = widget.popup_focus_style(style_from_value(v)?);
    }
    if let Some(v) = props.get("submenu_key_style") {
        widget = widget.popup_right_style(style_from_value(v)?);
    }
    if let Some(v) = props.get("popup_width").and_then(Value::as_u64) {
        widget = widget.popup_width(v as u16);
    }
    if let Some(v) = props.get("popup_offset").and_then(Value::as_array) {
        if v.len() == 2 {
            widget = widget.popup_offset((
                v[0].as_i64().unwrap_or(0) as i16,
                v[1].as_i64().unwrap_or(0) as i16,
            ));
        }
    }
    Ok(widget)
}

pub fn rat_widget_menubar_state_from_value(value: &Value) -> Result<RatWidgetMenubarState> {
    let mut state = MenubarState::new();
    let props = value.get("props").unwrap_or(value);
    let st = value.get("state").or_else(|| props.get("state"));
    if let Some(o) = st.and_then(Value::as_object) {
        if let Some(v) = o.get("popup_active") {
            state.set_popup_active(bool_from_value(v, "state.popup_active")?);
        }
        if let Some(v) = o.get("popup_z").and_then(Value::as_u64) {
            state.set_popup_z(v as u16);
        }
    }
    Ok(state)
}

pub fn render_schema_rat_widget_menubar_main_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    node: &Value,
    state: &mut RatWidgetMenubarState,
) -> Result<()> {
    let props = node.get("props").unwrap_or(node);
    let structure = menu_structure_from_props(props)?;
    let (main, _popup) = menubar_from_props(props, &structure)?.into_widgets();
    StatefulWidget::render(main, area, buf, state);
    Ok(())
}

pub fn render_schema_rat_widget_menubar_popup_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    node: &Value,
    state: &mut RatWidgetMenubarState,
) -> Result<()> {
    // The Menubar carries its popup styles into the paired popup widget.
    let props = node.get("props").unwrap_or(node);
    let structure = menu_structure_from_props(props)?;
    let (_main, popup) = menubar_from_props(props, &structure)?.into_widgets();
    StatefulWidget::render(popup, area, buf, state);
    Ok(())
}

pub fn menubar_popup_active(state: &RatWidgetMenubarState) -> bool {
    state.popup_active()
}

pub fn handle_rat_widget_menubar_event(
    state: &mut RatWidgetMenubarState,
    focused: bool,
    event: &ratatui::crossterm::event::Event,
) -> MenuOutcome {
    state.bar.focus.set(focused);
    HandleEvent::handle(state, event, Popup)
}

#[cfg(test)]
mod static_menu_tests {
    use super::*;

    #[test]
    fn identical_static_menus_reuse_the_structure() {
        let first = serde_json::json!({"menus":[{"label":"_File","items":["_Open","_Quit"]}]});
        let same = serde_json::json!({"items":[{"text":"_File","items":["_Open","_Quit"]}]});
        let changed = serde_json::json!({"menus":[{"label":"_File","items":["_Quit","_Open"]}]});
        let first = static_menu_from_props(&first).unwrap();
        assert!(std::ptr::eq(first, static_menu_from_props(&same).unwrap()));
        assert!(!std::ptr::eq(
            first,
            static_menu_from_props(&changed).unwrap()
        ));
    }
}
