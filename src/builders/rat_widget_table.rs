//! Schema builder for `rat_widget::table::Table`.
//!
//! This adapter uses rat-widget/rat-ftable's preformatted ratatui-compatible
//! row data path and does not replace table internals.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::event::{HandleEvent, Outcome, Regular};
use rat_widget::table::{
    Table, TableState,
    selection::RowSetSelection,
    textdata::{Cell, Row},
};
use ratatui::{Frame, crossterm::event::Event};
use ratatui_core::{
    buffer::Buffer,
    layout::{Constraint, Flex, Rect},
    style::Style,
    widgets::StatefulWidget,
};
use serde_json::Value;

use crate::builders::{
    block::schema_block_from_value, paragraph::text_from_value, style::style_from_value,
};

pub type RatWidgetTable = Table<'static, RowSetSelection>;
pub type RatWidgetTableState = TableState<RowSetSelection>;

pub fn schema_rat_widget_table_from_str(schema: &str) -> Result<RatWidgetTable> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget Table schema JSON")?;
    schema_rat_widget_table_from_value(&value)
}

pub fn schema_rat_widget_table_from_value(value: &Value) -> Result<RatWidgetTable> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetTable" | "rwTable")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_table_from_props(props)
}

pub fn rat_widget_table_from_props(props: &Value) -> Result<RatWidgetTable> {
    let empty_rows = Value::Array(vec![]);
    let empty_widths = Value::Array(vec![]);
    let props_obj = props.as_object();

    let rows_value = props_obj
        .and_then(|o| o.get("rows").or_else(|| o.get("data")))
        .unwrap_or(&empty_rows);
    let widths_value = props_obj
        .and_then(|o| o.get("widths").or_else(|| o.get("constraints")))
        .unwrap_or(&empty_widths);

    let rows = rows_from_value(rows_value)?;
    let widths = widths_from_value(widths_value)?;
    let mut widget: RatWidgetTable = Table::new_ratatui(rows, widths);
    widget = apply_rat_widget_table_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_table_props<Selection>(
    mut widget: Table<'static, Selection>,
    props: &Value,
) -> Result<Table<'static, Selection>> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Table props must be an object"))?;

    if let Some(v) = obj.get("rows").or_else(|| obj.get("data")) {
        widget = widget.rows(rows_from_value(v)?);
    }

    if let Some(v) = obj.get("header") {
        widget = widget.header(row_from_value(v)?);
    }

    if let Some(v) = obj.get("footer") {
        widget = widget.footer(row_from_value(v)?);
    }

    if let Some(v) = obj.get("widths").or_else(|| obj.get("constraints")) {
        widget = widget.widths(widths_from_value(v)?);
    }

    if let Some(v) = obj.get("no_row_count") {
        widget = widget.no_row_count(bool_from_value(v, "no_row_count")?);
    }

    if let Some(v) = obj.get("flex") {
        widget = widget.flex(flex_from_value(v)?);
    }

    if let Some(v) = obj.get("column_spacing") {
        widget = widget.column_spacing(u16_from_value(v, "column_spacing")?);
    }

    if let Some(v) = obj.get("block") {
        widget = widget.block(schema_block_from_value(v)?);
    }

    if let Some(v) = obj.get("border_style") {
        widget = widget.border_style(style_from_value(v)?);
    }

    if let Some(v) = obj.get("title_style") {
        widget = widget.title_style(style_from_value(v)?);
    }

    if let Some(v) = obj.get("style") {
        widget = widget.style(style_from_value(v)?);
    }

    if let Some(v) = obj.get("header_style") {
        widget = widget.header_style(option_style_from_value(v)?);
    }

    if let Some(v) = obj.get("footer_style") {
        widget = widget.footer_style(option_style_from_value(v)?);
    }

    if let Some(v) = obj.get("auto_styles") {
        widget = widget.auto_styles(bool_from_value(v, "auto_styles")?);
    }

    if let Some(v) = obj
        .get("select_row_style")
        .or_else(|| obj.get("selected_row_style"))
    {
        widget = widget.select_row_style(option_style_from_value(v)?);
    }

    if let Some(v) = obj.get("show_row_focus") {
        widget = widget.show_row_focus(bool_from_value(v, "show_row_focus")?);
    }

    // .get("cursor_style")
    // .or_else(|| obj.get("lead_style"))
    // .or_else(|| obj.get("focus_style"))
    if let Some(v) = obj.get("focus_style") {
        widget = widget.focus_style(option_style_from_value(v)?);
    }

    if let Some(v) = obj.get("show_empty") {
        widget = widget.show_empty(bool_from_value(v, "show_empty")?);
    }

    if let Some(v) = obj.get("show_empty_str").or_else(|| obj.get("empty_str")) {
        widget = widget.show_empty_str(string_owned(v, "show_empty_str")?);
    }

    if let Some(calls) = obj.get("calls") {
        let calls = calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget Table calls must be an array"))?;

        for call in calls {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget Table call requires method/call"))?;

            widget =
                match normalize_name(method).as_str() {
                    "rows" | "data" => widget.rows(rows_from_value(value_arg(call, "rows")?)?),
                    "header" => widget.header(row_from_value(value_arg(call, "header")?)?),
                    "footer" => widget.footer(row_from_value(value_arg(call, "footer")?)?),
                    "widths" | "constraints" => {
                        widget.widths(widths_from_value(value_arg(call, "widths")?)?)
                    }
                    "norowcount" => widget.no_row_count(bool_from_value(
                        value_arg(call, "no_row_count")?,
                        "no_row_count",
                    )?),
                    "flex" => widget.flex(flex_from_value(value_arg(call, "flex")?)?),
                    "columnspacing" => widget.column_spacing(u16_from_value(
                        value_arg(call, "column_spacing")?,
                        "column_spacing",
                    )?),
                    "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
                    "borderstyle" => {
                        widget.border_style(style_from_value(value_arg(call, "border_style")?)?)
                    }
                    "titlestyle" => {
                        widget.title_style(style_from_value(value_arg(call, "title_style")?)?)
                    }
                    "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                    "headerstyle" => widget
                        .header_style(option_style_from_value(value_arg(call, "header_style")?)?),
                    "footerstyle" => widget
                        .footer_style(option_style_from_value(value_arg(call, "footer_style")?)?),
                    "autostyles" => widget.auto_styles(bool_from_value(
                        value_arg(call, "auto_styles")?,
                        "auto_styles",
                    )?),
                    "selectrowstyle" | "selectedrowstyle" => widget.select_row_style(
                        option_style_from_value(value_arg(call, "select_row_style")?)?,
                    ),
                    "showrowfocus" => widget.show_row_focus(bool_from_value(
                        value_arg(call, "show_row_focus")?,
                        "show_row_focus",
                    )?),
                    // "focusstyle" | "cursorstyle" | "leadstyle" => widget.focus_style(option_style_from_value(value_arg(call, "focus_style")?)?),
                    "focusstyle" => widget
                        .focus_style(option_style_from_value(value_arg(call, "focus_style")?)?),
                    "showempty" => widget.show_empty(bool_from_value(
                        value_arg(call, "show_empty")?,
                        "show_empty",
                    )?),
                    "showemptystr" | "emptystr" => widget.show_empty_str(string_owned(
                        value_arg(call, "show_empty_str")?,
                        "show_empty_str",
                    )?),
                    other => bail!("unknown rat-widget Table method `{other}`"),
                };
        }
    }

    Ok(widget)
}

pub fn rat_widget_table_state_from_value(value: &Value) -> Result<RatWidgetTableState> {
    let obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let id = obj
        .and_then(|o| o.get("id"))
        .or_else(|| props_obj.and_then(|o| o.get("id")))
        .and_then(Value::as_str);

    let mut state = if let Some(id) = id {
        TableState::named(id)
    } else {
        TableState::new()
    };

    let state_value = obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    if let Some(state_obj) = state_value.and_then(Value::as_object) {
        apply_table_state_object(&mut state, state_obj)?;
    }

    if let Some(v) = obj
        .and_then(|o| o.get("focused"))
        .or_else(|| props_obj.and_then(|o| o.get("focused")))
    {
        state.focus.set(bool_from_value(v, "focused")?);
    }

    Ok(state)
}

pub fn render_schema_rat_widget_table(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetTableState,
) -> Result<()> {
    render_schema_rat_widget_table_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_table_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetTableState,
) -> Result<()> {
    let widget = schema_rat_widget_table_from_value(schema_or_props)?;
    StatefulWidget::render(widget, area, buf, state);
    Ok(())
}

pub fn apply_rat_widget_table_state_from_value(
    state: &mut RatWidgetTableState,
    value: &Value,
) -> Result<()> {
    let patch = value.get("state").unwrap_or(value);
    let obj = patch
        .as_object()
        .ok_or_else(|| anyhow!("rwTable state patch must be an object"))?;
    apply_table_state_object(state, obj)
}

pub fn rat_widget_table_state_to_json(state: &RatWidgetTableState) -> Value {
    let mut selected: Vec<_> = state.selected().into_iter().collect();
    selected.sort_unstable();
    json_object(&[
        (
            "selected_rows",
            Value::Array(
                selected
                    .into_iter()
                    .map(|v| Value::from(v as u64))
                    .collect(),
            ),
        ),
        (
            "lead",
            state
                .lead()
                .map(|v| Value::from(v as u64))
                .unwrap_or(Value::Null),
        ),
        (
            "anchor",
            state
                .anchor()
                .map(|v| Value::from(v as u64))
                .unwrap_or(Value::Null),
        ),
        ("row_offset", Value::from(state.row_offset() as u64)),
        ("x_offset", Value::from(state.x_offset() as u64)),
    ])
}

pub fn set_rat_widget_table_selected_rows_from_json(
    state: &mut RatWidgetTableState,
    value: &Value,
) -> Result<bool> {
    let before = table_selected_rows_to_json(state);
    apply_selection_value(state, value)?;
    Ok(before != table_selected_rows_to_json(state))
}

pub fn handle_rat_widget_table_event(
    state: &mut RatWidgetTableState,
    focused: bool,
    event: &Event,
) -> Outcome {
    state.focus.set(focused);
    let outcome = HandleEvent::handle(state, event, Regular);
    outcome.into()
}

fn json_object(entries: &[(&str, Value)]) -> Value {
    Value::Object(
        entries
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.clone()))
            .collect(),
    )
}

pub fn table_selected_rows_to_json(state: &RatWidgetTableState) -> Value {
    let mut rows: Vec<_> = state.selected().into_iter().collect();
    rows.sort_unstable();
    Value::Array(
        rows.into_iter()
            .map(|row| Value::from(row as u64))
            .collect(),
    )
}

fn apply_table_state_object(
    state: &mut RatWidgetTableState,
    obj: &serde_json::Map<String, Value>,
) -> Result<()> {
    if let Some(v) = obj.get("focused") {
        state.focus.set(bool_from_value(v, "state.focused")?);
    }
    if let Some(v) = obj.get("rows") {
        state.rows_changed(usize_from_value(v, "state.rows")?);
    }
    if let Some(v) = obj
        .get("selected_rows")
        .or_else(|| obj.get("selected"))
        .or_else(|| obj.get("selection"))
    {
        apply_selection_value(state, v)?;
    }
    if let Some(v) = obj.get("row_offset").or_else(|| obj.get("y")) {
        state.set_row_offset(usize_from_value(v, "state.row_offset")?);
    }
    if let Some(v) = obj.get("x_offset").or_else(|| obj.get("x")) {
        state.set_x_offset(usize_from_value(v, "state.x_offset")?);
    }
    Ok(())
}

fn apply_selection_value(state: &mut RatWidgetTableState, value: &Value) -> Result<()> {
    state.clear_selection();

    match value {
        Value::Null => {}
        Value::Number(_) => {
            state.set_lead(Some(usize_from_value(value, "state.selected")?), false);
        }
        Value::Array(items) => {
            for item in items {
                state.add_selected(usize_from_value(item, "state.selected_rows[]")?);
            }
        }
        Value::Object(obj) => {
            if let Some(v) = obj.get("rows") {
                let rows = v
                    .as_array()
                    .ok_or_else(|| anyhow!("state.selection.rows must be an array"))?;
                for row in rows {
                    state.add_selected(usize_from_value(row, "state.selection.rows[]")?);
                }
            }
            if let Some(v) = obj.get("anchor") {
                state.set_lead(Some(usize_from_value(v, "state.selection.anchor")?), false);
            }
            if let Some(v) = obj.get("lead") {
                state.set_lead(Some(usize_from_value(v, "state.selection.lead")?), true);
            }
        }
        _ => bail!("state.selected_rows must be null, number, array, or object"),
    }

    Ok(())
}

fn rows_from_value(value: &Value) -> Result<Vec<Row<'static>>> {
    match value {
        Value::Array(items) => items.iter().map(row_from_value).collect(),
        Value::Null => Ok(vec![]),
        _ => bail!("Table rows must be an array"),
    }
}

fn row_from_value(value: &Value) -> Result<Row<'static>> {
    match value {
        Value::Array(cells) => Ok(Row::new(
            cells
                .iter()
                .map(cell_from_value)
                .collect::<Result<Vec<_>>>()?,
        )),
        Value::String(_) | Value::Number(_) | Value::Bool(_) | Value::Null => {
            Ok(Row::new(vec![cell_from_value(value)?]))
        }
        Value::Object(obj) => {
            let cells_value = obj
                .get("cells")
                .or_else(|| obj.get("columns"))
                .or_else(|| obj.get("items"))
                .ok_or_else(|| anyhow!("Table row object requires cells/columns/items"))?;
            let mut row = match cells_value {
                Value::Array(cells) => Row::new(
                    cells
                        .iter()
                        .map(cell_from_value)
                        .collect::<Result<Vec<_>>>()?,
                ),
                _ => bail!("Table row cells must be an array"),
            };
            if let Some(v) = obj.get("height") {
                row = row.height(u16_from_value(v, "row.height")?);
            }
            if let Some(v) = obj.get("top_margin") {
                row = row.top_margin(u16_from_value(v, "row.top_margin")?);
            }
            if let Some(v) = obj.get("bottom_margin") {
                row = row.bottom_margin(u16_from_value(v, "row.bottom_margin")?);
            }
            if let Some(v) = obj.get("style") {
                row = row.style(Some(style_from_value(v)?));
            }
            Ok(row)
        }
    }
}

fn cell_from_value(value: &Value) -> Result<Cell<'static>> {
    match value {
        Value::Object(obj) => {
            let content = obj
                .get("content")
                .or_else(|| obj.get("text"))
                .or_else(|| obj.get("value"))
                .unwrap_or(&Value::Null);
            let mut cell = Cell::new(cell_text_from_value(content)?);
            if let Some(v) = obj.get("style") {
                cell = cell.style(Some(style_from_value(v)?));
            }
            Ok(cell)
        }
        _ => Ok(Cell::new(cell_text_from_value(value)?)),
    }
}

// Keep scalar table cells consistent with rTable without broadening the
// Text parser used by paragraphs and other widgets.
fn cell_text_from_value(value: &Value) -> Result<ratatui::text::Text<'static>> {
    match value {
        Value::Number(_) | Value::Bool(_) => Ok(ratatui::text::Text::raw(value.to_string())),
        _ => text_from_value(value),
    }
}

fn widths_from_value(value: &Value) -> Result<Vec<Constraint>> {
    match value {
        Value::Array(items) => items.iter().map(constraint_from_value).collect(),
        Value::Null => Ok(vec![]),
        _ => bail!("Table widths must be an array"),
    }
}

pub(super) fn constraint_from_value(value: &Value) -> Result<Constraint> {
    match value {
        Value::Number(_) => Ok(Constraint::Length(u16_from_value(
            value,
            "Constraint length",
        )?)),
        Value::String(s) => constraint_from_string(s),
        Value::Object(obj) => {
            if let Some(v) = obj.get("length") {
                return Ok(Constraint::Length(u16_from_value(v, "Constraint length")?));
            }
            if let Some(v) = obj.get("min") {
                return Ok(Constraint::Min(u16_from_value(v, "Constraint min")?));
            }
            if let Some(v) = obj.get("max") {
                return Ok(Constraint::Max(u16_from_value(v, "Constraint max")?));
            }
            if let Some(v) = obj.get("percentage").or_else(|| obj.get("percent")) {
                return Ok(Constraint::Percentage(u16_from_value(
                    v,
                    "Constraint percentage",
                )?));
            }
            if let Some(v) = obj.get("fill") {
                return Ok(Constraint::Fill(u16_from_value(v, "Constraint fill")?));
            }
            if let Some(v) = obj.get("ratio") {
                return ratio_constraint_from_value(v);
            }
            bail!("Constraint object must contain length/min/max/percentage/fill/ratio")
        }
        _ => bail!("Constraint must be number, string, or object"),
    }
}

fn constraint_from_string(s: &str) -> Result<Constraint> {
    let s = s.trim().to_lowercase();
    if let Some(n) = s.strip_suffix('%') {
        return Ok(Constraint::Percentage(
            n.trim()
                .parse::<u16>()
                .context("invalid percentage constraint")?,
        ));
    }
    if let Some((a, b)) = s.split_once('/') {
        return Ok(Constraint::Ratio(
            a.trim().parse::<u32>().context("invalid ratio numerator")?,
            b.trim()
                .parse::<u32>()
                .context("invalid ratio denominator")?,
        ));
    }
    if let Some(n) = s.strip_prefix("length:").or_else(|| s.strip_prefix("len:")) {
        return Ok(Constraint::Length(
            n.trim()
                .parse::<u16>()
                .context("invalid length constraint")?,
        ));
    }
    if let Some(n) = s.strip_prefix("min:") {
        return Ok(Constraint::Min(
            n.trim().parse::<u16>().context("invalid min constraint")?,
        ));
    }
    if let Some(n) = s.strip_prefix("max:") {
        return Ok(Constraint::Max(
            n.trim().parse::<u16>().context("invalid max constraint")?,
        ));
    }
    if let Some(n) = s.strip_prefix("fill:") {
        return Ok(Constraint::Fill(
            n.trim().parse::<u16>().context("invalid fill constraint")?,
        ));
    }
    Ok(Constraint::Length(s.parse::<u16>().context(
        "unknown constraint string; use 10, 30%, 1/3, length:10, min:5, max:20, fill:1",
    )?))
}

fn ratio_constraint_from_value(value: &Value) -> Result<Constraint> {
    match value {
        Value::Array(items) if items.len() == 2 => Ok(Constraint::Ratio(
            u32_from_value(&items[0], "Constraint ratio numerator")?,
            u32_from_value(&items[1], "Constraint ratio denominator")?,
        )),
        Value::Object(obj) => Ok(Constraint::Ratio(
            u32_from_value(
                obj.get("numerator")
                    .or_else(|| obj.get("num"))
                    .unwrap_or(&Value::from(1)),
                "Constraint ratio numerator",
            )?,
            u32_from_value(
                obj.get("denominator")
                    .or_else(|| obj.get("den"))
                    .unwrap_or(&Value::from(1)),
                "Constraint ratio denominator",
            )?,
        )),
        Value::String(s) => constraint_from_string(s),
        _ => bail!("ratio must be [numerator,denominator], object, or `a/b` string"),
    }
}

pub(super) fn flex_from_value(value: &Value) -> Result<Flex> {
    let s = value
        .as_str()
        .ok_or_else(|| anyhow!("Flex must be a string"))?;
    match normalize_name(s).as_str() {
        "legacy" => Ok(Flex::Legacy),
        "start" => Ok(Flex::Start),
        "end" => Ok(Flex::End),
        "center" | "centre" => Ok(Flex::Center),
        "spacebetween" => Ok(Flex::SpaceBetween),
        "spaceevenly" => Ok(Flex::SpaceEvenly),
        "spacearound" => Ok(Flex::SpaceAround),
        other => bail!("unknown Flex `{other}`"),
    }
}

fn option_style_from_value(value: &Value) -> Result<Option<Style>> {
    if value.is_null() {
        Ok(None)
    } else {
        Ok(Some(style_from_value(value)?))
    }
}

fn value_arg<'a>(call: &'a Value, name: &str) -> Result<&'a Value> {
    call.get(name)
        .or_else(|| call.get("value"))
        .ok_or_else(|| anyhow!("rat-widget Table `{name}` call requires `{name}` or `value`"))
}

fn string_owned(value: &Value, label: &str) -> Result<String> {
    value
        .as_str()
        .map(ToOwned::to_owned)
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
    Ok(n as usize)
}

fn u16_from_value(value: &Value, label: &str) -> Result<u16> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{label} must be a non-negative integer"))?;
    u16::try_from(n).map_err(|_| anyhow!("{label} must fit in u16"))
}

fn u32_from_value(value: &Value, label: &str) -> Result<u32> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{label} must be a non-negative integer"))?;
    u32::try_from(n).map_err(|_| anyhow!("{label} must fit in u32"))
}

fn normalize_name(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '_' | '-' | ' '))
        .flat_map(char::to_lowercase)
        .collect()
}
