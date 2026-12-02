//! Schema builder for `ratatui::widgets::Table` plus its directly necessary
//! `Row`, `Cell`, `Constraint`, `HighlightSpacing`, and `TableState` values.
//!
//! This is an adapter: JSON props -> normal Ratatui `Table` builder calls.
//!
//! Public Table configuration hooks covered:
//! - `new` / `rows`
//! - `header`, `footer`
//! - `widths`
//! - `column_spacing`
//! - `block`
//! - `style`
//! - `highlight_style` / `row_highlight_style`
//! - `column_highlight_style`
//! - `cell_highlight_style`
//! - `highlight_symbol`
//! - `highlight_spacing`
//! - `flex`
//! - state helper for `TableState`

use anyhow::{Context, Result, anyhow, bail};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Constraint, Flex, Rect},
    text::{Line, Text},
    widgets::{Cell, HighlightSpacing, Row, StatefulWidget, Table, TableState, Widget},
};
use serde_json::Value;

use super::{
    block::schema_block_from_value, line::schema_line_from_value, style::style_from_value,
};

pub fn schema_table_from_str(schema: &str) -> Result<Table<'static>> {
    let value: Value = serde_json::from_str(schema).context("invalid Table schema JSON")?;
    schema_table_from_value(&value)
}

pub fn schema_table_from_value(value: &Value) -> Result<Table<'static>> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatatuiTable" | "rTable")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };
    table_from_props(props)
}

pub fn table_from_props(props: &Value) -> Result<Table<'static>> {
    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("Table props must be an object"))?;

    let rows = rows_from_value(obj.get("rows").unwrap_or(&Value::Array(vec![])))?;
    let widths = widths_from_value(obj.get("widths").unwrap_or(&Value::Array(vec![])))?;
    let mut table = Table::new(rows, widths);

    if let Some(calls) = obj.get("calls") {
        table = apply_table_calls(table, calls)?;
    }

    if let Some(v) = obj.get("rows") {
        table = table.rows(rows_from_value(v)?);
    }
    if let Some(v) = obj.get("header") {
        table = table.header(row_from_value(v)?);
    }
    if let Some(v) = obj.get("footer") {
        table = table.footer(row_from_value(v)?);
    }
    if let Some(v) = obj.get("widths") {
        table = table.widths(widths_from_value(v)?);
    }
    if let Some(v) = obj.get("column_spacing") {
        table = table.column_spacing(u16_from_value(v, "Table column_spacing")?);
    }
    if let Some(v) = obj.get("block") {
        table = table.block(schema_block_from_value(v)?);
    }
    if let Some(v) = obj.get("style") {
        table = table.style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("highlight_style") {
        table = table.highlight_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("row_highlight_style") {
        table = table.row_highlight_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("column_highlight_style") {
        table = table.column_highlight_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("cell_highlight_style") {
        table = table.cell_highlight_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("highlight_symbol") {
        table = table.highlight_symbol(text_from_value(v, "Table highlight_symbol")?);
    }
    if let Some(v) = obj.get("highlight_spacing") {
        table = table.highlight_spacing(highlight_spacing_from_value(v)?);
    }
    if let Some(v) = obj.get("flex") {
        table = table.flex(flex_from_value(v)?);
    }

    Ok(table)
}

pub fn schema_table_state_from_value(value: &Value) -> Result<TableState> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("TableState schema must be an object"))?;
    let mut state = TableState::default();

    if let Some(v) = obj.get("offset") {
        state = state.with_offset(usize_from_value(v, "TableState offset")?);
    }
    if let Some(v) = obj.get("selected").or_else(|| obj.get("selected_row")) {
        state = state.with_selected(option_usize_from_value(v, "TableState selected")?);
    }
    if let Some(v) = obj.get("selected_column") {
        state =
            state.with_selected_column(option_usize_from_value(v, "TableState selected_column")?);
    }

    Ok(state)
}

pub fn render_schema_table(frame: &mut Frame<'_>, area: Rect, props_or_node: &Value) -> Result<()> {
    let table = schema_table_from_value(props_or_node)?;
    frame.render_widget(table, area);
    Ok(())
}

pub fn render_schema_table_stateful(
    frame: &mut Frame<'_>,
    area: Rect,
    props_or_node: &Value,
    state: &mut TableState,
) -> Result<()> {
    let table = schema_table_from_value(props_or_node)?;
    frame.render_stateful_widget(table, area, state);
    Ok(())
}

pub fn render_schema_table_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    props_or_node: &Value,
) -> Result<()> {
    let table = schema_table_from_value(props_or_node)?;
    ratatui::widgets::Widget::render(table, area, buf);
    Ok(())
}

fn apply_table_calls(mut table: Table<'static>, calls: &Value) -> Result<Table<'static>> {
    let calls = calls
        .as_array()
        .ok_or_else(|| anyhow!("Table calls must be an array"))?;
    for call in calls {
        let obj = call
            .as_object()
            .ok_or_else(|| anyhow!("Table call must be an object"))?;
        let method = obj
            .get("method")
            .or_else(|| obj.get("call"))
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("Table call missing string method"))?;
        table =
            match method {
                "rows" => table.rows(rows_from_value(call_arg(obj, method, &["rows", "value"])?)?),
                "header" => table.header(row_from_value(call_arg(
                    obj,
                    method,
                    &["row", "header", "value"],
                )?)?),
                "footer" => table.footer(row_from_value(call_arg(
                    obj,
                    method,
                    &["row", "footer", "value"],
                )?)?),
                "widths" => table.widths(widths_from_value(call_arg(
                    obj,
                    method,
                    &["widths", "value"],
                )?)?),
                "column_spacing" => table.column_spacing(u16_from_value(
                    call_arg(obj, method, &["spacing", "value"])?,
                    method,
                )?),
                "block" => table.block(schema_block_from_value(call_arg(
                    obj,
                    method,
                    &["block", "value"],
                )?)?),
                "style" => table.style(style_from_value(call_arg(
                    obj,
                    method,
                    &["style", "value"],
                )?)?),
                "highlight_style" => table.highlight_style(style_from_value(call_arg(
                    obj,
                    method,
                    &["style", "value"],
                )?)?),
                "row_highlight_style" => table.row_highlight_style(style_from_value(call_arg(
                    obj,
                    method,
                    &["style", "value"],
                )?)?),
                "column_highlight_style" => table.column_highlight_style(style_from_value(
                    call_arg(obj, method, &["style", "value"])?,
                )?),
                "cell_highlight_style" => table.cell_highlight_style(style_from_value(call_arg(
                    obj,
                    method,
                    &["style", "value"],
                )?)?),
                "highlight_symbol" => table.highlight_symbol(text_from_value(
                    call_arg(obj, method, &["symbol", "text", "value"])?,
                    method,
                )?),
                "highlight_spacing" => table.highlight_spacing(highlight_spacing_from_value(
                    call_arg(obj, method, &["spacing", "value"])?,
                )?),
                "flex" => table.flex(flex_from_value(call_arg(obj, method, &["flex", "value"])?)?),
                other => bail!("unknown Table schema method `{other}`"),
            };
    }
    Ok(table)
}

pub fn rows_from_value(value: &Value) -> Result<Vec<Row<'static>>> {
    match value {
        Value::Array(items) => items.iter().map(row_from_value).collect(),
        Value::Null => Ok(vec![]),
        _ => bail!("Table rows must be an array"),
    }
}

pub fn row_from_value(value: &Value) -> Result<Row<'static>> {
    match value {
        Value::Array(cells) => Ok(Row::new(
            cells
                .iter()
                .map(cell_from_value)
                .collect::<Result<Vec<_>>>()?,
        )),
        Value::String(s) => Ok(Row::new(vec![Cell::new(s.clone())])),
        Value::Object(obj) => {
            let cells_value = obj
                .get("cells")
                .or_else(|| obj.get("columns"))
                .or_else(|| obj.get("items"));
            let mut row = if let Some(cells_value) = cells_value {
                let cells = cells_value
                    .as_array()
                    .ok_or_else(|| anyhow!("Row cells/columns/items must be an array"))?;
                Row::new(
                    cells
                        .iter()
                        .map(cell_from_value)
                        .collect::<Result<Vec<_>>>()?,
                )
            } else if let Some(text) = obj.get("text").or_else(|| obj.get("content")) {
                Row::new(vec![Cell::new(text_from_value(text, "Row text/content")?)])
            } else {
                Row::new(Vec::<Cell<'static>>::new())
            };
            if let Some(v) = obj.get("height") {
                row = row.height(u16_from_value(v, "Row height")?);
            }
            if let Some(v) = obj.get("bottom_margin") {
                row = row.bottom_margin(u16_from_value(v, "Row bottom_margin")?);
            }
            if let Some(v) = obj.get("style") {
                row = row.style(style_from_value(v)?);
            }
            Ok(row)
        }
        _ => bail!("Row schema must be array, string, or object"),
    }
}

pub fn cell_from_value(value: &Value) -> Result<Cell<'static>> {
    match value {
        Value::String(s) => Ok(Cell::new(s.clone())),
        Value::Number(_) | Value::Bool(_) => Ok(Cell::new(value.to_string())),
        Value::Object(obj) => {
            let mut cell = if let Some(v) = obj
                .get("text")
                .or_else(|| obj.get("content"))
                .or_else(|| obj.get("value"))
            {
                Cell::new(text_from_value(v, "Cell text/content/value")?)
            } else if let Some(v) = obj.get("line") {
                Cell::new(schema_line_from_value(v)?)
            } else {
                Cell::new("")
            };
            if let Some(v) = obj.get("style") {
                cell = cell.style(style_from_value(v)?);
            }
            if let Some(calls) = obj.get("calls") {
                cell = apply_cell_calls(cell, calls)?;
            }
            Ok(cell)
        }
        _ => bail!("Cell schema must be string, number, bool, or object"),
    }
}

fn apply_cell_calls(mut cell: Cell<'static>, calls: &Value) -> Result<Cell<'static>> {
    let calls = calls
        .as_array()
        .ok_or_else(|| anyhow!("Cell calls must be an array"))?;
    for call in calls {
        let obj = call
            .as_object()
            .ok_or_else(|| anyhow!("Cell call must be an object"))?;
        let method = obj
            .get("method")
            .or_else(|| obj.get("call"))
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("Cell call missing string method"))?;
        cell = match method {
            "content" => cell.content(text_from_value(
                call_arg(obj, method, &["content", "text", "value"])?,
                method,
            )?),
            "style" => cell.style(style_from_value(call_arg(
                obj,
                method,
                &["style", "value"],
            )?)?),
            other => bail!("unknown Cell schema method `{other}`"),
        };
    }
    Ok(cell)
}

pub fn widths_from_value(value: &Value) -> Result<Vec<Constraint>> {
    match value {
        Value::Array(items) => items.iter().map(constraint_from_value).collect(),
        Value::Null => Ok(vec![]),
        _ => bail!("Table widths must be an array"),
    }
}

pub fn constraint_from_value(value: &Value) -> Result<Constraint> {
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

pub fn highlight_spacing_from_value(value: &Value) -> Result<HighlightSpacing> {
    let s = value
        .as_str()
        .ok_or_else(|| anyhow!("HighlightSpacing must be a string"))?;
    match normalize_name(s).as_str() {
        "always" => Ok(HighlightSpacing::Always),
        "whenselected" | "selected" | "when_selected" => Ok(HighlightSpacing::WhenSelected),
        "never" | "none" => Ok(HighlightSpacing::Never),
        other => bail!("unknown HighlightSpacing `{other}`"),
    }
}

pub fn flex_from_value(value: &Value) -> Result<Flex> {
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

fn text_from_value(value: &Value, context: &str) -> Result<Text<'static>> {
    match value {
        Value::Null => Ok(Text::from("")),
        Value::String(s) => Ok(Text::from(s.clone())),
        Value::Number(_) | Value::Bool(_) => Ok(Text::from(value.to_string())),
        Value::Array(lines) => Ok(Text::from(
            lines
                .iter()
                .map(|v| line_from_value(v, context))
                .collect::<Result<Vec<_>>>()?,
        )),
        Value::Object(obj) => {
            if matches!(
                obj.get("type").and_then(Value::as_str),
                Some("RatatuiLine" | "rLine")
            ) || obj.contains_key("spans")
                || obj.contains_key("text")
            {
                Ok(Text::from(schema_line_from_value(value)?))
            } else if let Some(lines) = obj.get("lines") {
                text_from_value(lines, context)
            } else {
                bail!("{context} text object must be Line-like or contain lines")
            }
        }
    }
}

fn line_from_value(value: &Value, context: &str) -> Result<Line<'static>> {
    match value {
        Value::String(s) => Ok(Line::from(s.clone())),
        _ => schema_line_from_value(value).with_context(|| format!("invalid Line in {context}")),
    }
}

fn call_arg<'a>(
    obj: &'a serde_json::Map<String, Value>,
    method: &str,
    keys: &[&str],
) -> Result<&'a Value> {
    for key in keys {
        if let Some(v) = obj.get(*key) {
            return Ok(v);
        }
    }
    bail!("{method} call requires one of: {}", keys.join(", "))
}

fn option_usize_from_value(value: &Value, context: &str) -> Result<Option<usize>> {
    match value {
        Value::Null => Ok(None),
        Value::Number(_) => Ok(Some(usize_from_value(value, context)?)),
        Value::Object(obj) => {
            if obj.get("none").and_then(Value::as_bool) == Some(true) {
                Ok(None)
            } else if let Some(v) = obj.get("some").or_else(|| obj.get("index")) {
                option_usize_from_value(v, context)
            } else {
                bail!("{context} object must contain none=true, some, or index")
            }
        }
        _ => bail!("{context} must be a non-negative integer or null"),
    }
}

fn usize_from_value(value: &Value, context: &str) -> Result<usize> {
    value
        .as_u64()
        .map(|n| n as usize)
        .ok_or_else(|| anyhow!("{context} must be a non-negative integer"))
}

fn u16_from_value(value: &Value, context: &str) -> Result<u16> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{context} must be a non-negative integer"))?;
    u16::try_from(n).map_err(|_| anyhow!("{context} must fit in u16"))
}

fn u32_from_value(value: &Value, context: &str) -> Result<u32> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{context} must be a non-negative integer"))?;
    u32::try_from(n).map_err(|_| anyhow!("{context} must fit in u32"))
}

fn normalize_name(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '_' | '-' | ' '))
        .flat_map(char::to_lowercase)
        .collect()
}
