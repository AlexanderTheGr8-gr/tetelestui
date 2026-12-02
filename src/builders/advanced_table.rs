//! Tetelestui-only record table (`TetelestuiAdvancedTable` / `yAdvancedTable`).
//!
//! The widget deliberately reuses rat-widget/rat-ftable for rendering, scrolling,
//! focus and row-set selection.  Only the record-oriented schema model and the
//! optional per-cell horizontal overflow offset are Tetelestui behavior.

use anyhow::{Result, anyhow, bail};
use rat_widget::event::{HandleEvent, Outcome, Regular};
use ratatui::{
    buffer::Buffer,
    crossterm::event::Event,
    layout::{Constraint, Flex, Layout, Rect},
    text::Line,
};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashSet};

use super::rat_widget_table::{self, RatWidgetTableState};

#[derive(Debug, Clone)]
pub struct AdvancedTableState {
    pub table: RatWidgetTableState,
    records: Vec<Value>,
    value_field: Option<String>,
    multiple: bool,
    cell_scroll: bool,
    native_keyboard: bool,
    cell_x_offset: usize,
    column_overflow_limits: Vec<usize>,
    // Opt-in: keep checkmarked rows separate from the native table cursor.
    // The upstream row-set selection supplies the focused/lead row.
    checked_rows: Option<BTreeSet<usize>>,
    range_start: Option<usize>,
    page_overlap: usize,
    cursor_prefix: Option<String>,
    visible_widths: Vec<usize>,
}

impl AdvancedTableState {
    pub fn selected_indices(&self) -> Vec<usize> {
        let mut rows: Vec<_> = if let Some(rows) = &self.checked_rows {
            rows.iter().copied().collect()
        } else {
            self.table.selected().into_iter().collect()
        };
        rows.sort_unstable();
        rows
    }

    pub fn selected_value(&self) -> Value {
        let values: Vec<Value> = self
            .selected_indices()
            .into_iter()
            .filter_map(|idx| self.records.get(idx))
            .map(|row| selected_record_value(row, self.value_field.as_deref()))
            .collect();
        if self.multiple {
            Value::Array(values)
        } else {
            values.into_iter().next().unwrap_or(Value::Null)
        }
    }

    pub fn set_selected_value(&mut self, value: &Value) -> Result<bool> {
        let before = self.selected_indices();
        if let Some(checked) = &mut self.checked_rows {
            checked.clear();
            let wanted: Vec<&Value> = if self.multiple {
                value.as_array().map_or_else(
                    || if value.is_null() { vec![] } else { vec![value] },
                    |values| values.iter().collect(),
                )
            } else if value.is_null() {
                vec![]
            } else {
                vec![value]
            };
            let mut remaining: HashSet<String> = wanted.into_iter().map(Value::to_string).collect();
            for (index, row) in self.records.iter().enumerate() {
                if remaining.is_empty() {
                    break;
                }
                let key = selected_record_value(row, self.value_field.as_deref()).to_string();
                if remaining.remove(&key) {
                    checked.insert(index);
                    if !self.multiple {
                        break;
                    }
                }
            }
            return Ok(before != self.selected_indices());
        }
        self.table.clear_selection();
        let wanted: Vec<&Value> = if self.multiple {
            value
                .as_array()
                .map(|v| v.iter().collect())
                .unwrap_or_else(|| {
                    if value.is_null() {
                        Vec::new()
                    } else {
                        vec![value]
                    }
                })
        } else if value.is_null() {
            Vec::new()
        } else {
            vec![value]
        };

        for wanted in wanted {
            if let Some(idx) = self
                .records
                .iter()
                .position(|row| selected_record_value(row, self.value_field.as_deref()) == *wanted)
            {
                self.table.add_selected(idx);
                if !self.multiple {
                    break;
                }
            }
        }
        Ok(before != self.selected_indices())
    }

    pub fn move_rows(&mut self, delta: isize) -> bool {
        if delta == 0 {
            return false;
        }
        let n = delta.unsigned_abs();
        if delta < 0 {
            self.table.move_up(n, false)
        } else {
            self.table.move_down(n, false)
        }
    }

    pub fn page_rows(&mut self, delta: isize) -> bool {
        if delta == 0 {
            return false;
        }
        let n = self
            .table
            .page_len()
            .saturating_sub(self.page_overlap)
            .max(1)
            .saturating_mul(delta.unsigned_abs());
        if delta < 0 {
            self.table.move_up(n, false)
        } else {
            self.table.move_down(n, false)
        }
    }

    pub fn scroll(&mut self, dx: isize, dy: isize) -> bool {
        let mut changed = false;
        if dy < 0 {
            changed |= self.table.scroll_up(dy.unsigned_abs());
        }
        if dy > 0 {
            changed |= self.table.scroll_down(dy as usize);
        }
        if dx != 0 && self.cell_scroll {
            let next = if dx < 0 {
                self.cell_x_offset.saturating_sub(dx.unsigned_abs())
            } else {
                self.cell_x_offset.saturating_add(dx as usize)
            }
            .min(
                self.column_overflow_limits
                    .iter()
                    .copied()
                    .max()
                    .unwrap_or(0),
            );
            changed |= next != self.cell_x_offset;
            self.cell_x_offset = next;
        } else if dx < 0 {
            changed |= self.table.scroll_left(dx.unsigned_abs());
        } else if dx > 0 {
            changed |= self.table.scroll_right(dx as usize);
        }
        changed
    }

    /// Pan the underlying table horizontally (whole-column viewport), rather
    /// than scrolling long text inside each cell.
    pub fn scroll_table(&mut self, dx: isize, dy: isize) -> bool {
        let mut changed = self.scroll(0, dy);
        if dx < 0 {
            changed |= self.table.scroll_left(dx.unsigned_abs());
        } else if dx > 0 {
            changed |= self.table.scroll_right(dx as usize);
        }
        changed
    }

    pub fn toggle_row(&mut self, row: Option<usize>) -> bool {
        let Some(row) = row.or_else(|| self.table.lead()) else {
            return false;
        };
        if row >= self.records.len() {
            return false;
        }
        if let Some(checked) = &mut self.checked_rows {
            return if checked.contains(&row) {
                checked.remove(&row)
            } else {
                if !self.multiple {
                    checked.clear();
                }
                checked.insert(row)
            };
        }
        let before = self.table.selected();
        if self.multiple {
            self.table.retire_selection();
            if before.contains(&row) {
                self.table.remove_selected(row);
            } else {
                self.table.add_selected(row);
            }
        } else if before.contains(&row) {
            self.table.clear_selection();
        } else {
            // `set_lead(..., false)` intentionally replaces the selection,
            // which is exactly the single-select semantic.
            self.table.set_lead(Some(row), false);
        }
        before != self.table.selected()
    }

    pub fn select_all_rows(&mut self) -> bool {
        if !self.multiple {
            return false;
        }
        let before = self.selected_indices();
        if let Some(checked) = &mut self.checked_rows {
            checked.extend(0..self.records.len());
        } else {
            self.table.retire_selection();
            for idx in 0..self.records.len() {
                self.table.add_selected(idx);
            }
        }
        before != self.selected_indices()
    }

    pub fn clear_selected_rows(&mut self) -> bool {
        let before = self.selected_indices();
        if let Some(checked) = &mut self.checked_rows {
            checked.clear();
        } else {
            self.table.clear_selection();
        }
        before != self.selected_indices()
    }

    pub fn invert_selected_rows(&mut self) -> bool {
        if !self.multiple {
            return false;
        }
        let before = self.selected_indices();
        if let Some(checked) = &mut self.checked_rows {
            *checked = (0..self.records.len())
                .filter(|idx| !checked.contains(idx))
                .collect();
        } else {
            let old = self.table.selected();
            self.table.clear_selection();
            for idx in 0..self.records.len() {
                if !old.contains(&idx) {
                    self.table.add_selected(idx);
                }
            }
        }
        before != self.selected_indices()
    }

    pub fn visible_rows(&self) -> std::ops::Range<usize> {
        let start = self.table.row_offset().min(self.records.len());
        start
            ..start
                .saturating_add(self.table.page_len())
                .min(self.records.len())
    }

    fn change_rows(&mut self, rows: std::ops::Range<usize>, invert: bool, select: bool) -> bool {
        if !self.multiple {
            return false;
        }
        let before = self.selected_indices();
        if let Some(checked) = &mut self.checked_rows {
            for row in rows {
                if (invert && checked.contains(&row)) || (!invert && !select) {
                    checked.remove(&row);
                } else {
                    checked.insert(row);
                }
            }
        } else {
            let selected = self.table.selected();
            self.table.retire_selection();
            for row in rows {
                if (invert && selected.contains(&row)) || (!invert && !select) {
                    self.table.remove_selected(row);
                } else {
                    self.table.add_selected(row);
                }
            }
        }
        before != self.selected_indices()
    }

    pub fn select_visible_rows(&mut self) -> bool {
        self.change_rows(self.visible_rows(), false, true)
    }

    pub fn invert_visible_rows(&mut self) -> bool {
        self.change_rows(self.visible_rows(), true, false)
    }

    /// First invocation stores the lead, second applies an inclusive range.
    /// Deselect only when the entire range was already selected.
    pub fn toggle_range(&mut self) -> bool {
        if !self.multiple {
            return false;
        }
        let Some(lead) = self.table.lead().filter(|row| *row < self.records.len()) else {
            return false;
        };
        if let Some(start) = self.range_start.take() {
            let range = start.min(lead)..start.max(lead).saturating_add(1).min(self.records.len());
            let selected: BTreeSet<_> = self.selected_indices().into_iter().collect();
            let all = range.clone().all(|row| selected.contains(&row));
            self.change_rows(range, false, !all);
        } else {
            self.range_start = Some(lead);
        }
        true
    }

    pub fn screen_cursor_enabled(&self) -> bool {
        self.cursor_prefix.is_none()
    }

    fn normalize_single_selection(&mut self) -> bool {
        if self.multiple {
            return false;
        }
        let selected = self.selected_indices();
        if selected.len() <= 1 {
            return false;
        }
        let keep = self
            .table
            .lead()
            .filter(|row| selected.contains(row))
            .unwrap_or(selected[0]);
        self.table.clear_selection();
        self.table.add_selected(keep);
        self.table.set_lead(Some(keep), false);
        true
    }
}

pub fn advanced_table_state_from_value(node: &Value) -> Result<AdvancedTableState> {
    let mut table = rat_widget_table::rat_widget_table_state_from_value(node)?;
    let (records, value_field, multiple, cell_scroll) = advanced_config(node)?;
    table.rows_changed(records.len());
    let independent = independent_selection(node);
    Ok(AdvancedTableState {
        table,
        records,
        value_field,
        multiple,
        cell_scroll,
        native_keyboard: native_keyboard(node),
        cell_x_offset: 0,
        column_overflow_limits: Vec::new(),
        checked_rows: independent.then(BTreeSet::new),
        range_start: None,
        page_overlap: page_overlap(node),
        cursor_prefix: cursor_prefix(node),
        visible_widths: Vec::new(),
    })
}

pub fn render_advanced_table_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    node: &Value,
    state: &mut AdvancedTableState,
) -> Result<()> {
    let (records, value_field, multiple, cell_scroll) = advanced_config(node)?;
    if state.records != records {
        state.range_start = None;
    }
    state.records = records;
    state.value_field = value_field;
    state.multiple = multiple;
    state.cell_scroll = cell_scroll;
    state.native_keyboard = native_keyboard(node);
    state.page_overlap = page_overlap(node);
    state.cursor_prefix = cursor_prefix(node);
    state.table.rows_changed(state.records.len());
    if let Some(checked) = &mut state.checked_rows {
        checked.retain(|idx| *idx < state.records.len());
    }

    if state
        .range_start
        .is_some_and(|row| row >= state.records.len())
    {
        state.range_start = None;
    }
    if state.cursor_prefix.is_some() && state.table.lead().is_none() && !state.records.is_empty() {
        state.table.set_lead(Some(0), false);
    }
    let clamp_cells = node
        .get("props")
        .unwrap_or(node)
        .pointer("/scroll/clamp_cells")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    state.visible_widths = if clamp_cells {
        actual_column_widths(node, area)?
    } else {
        Vec::new()
    };
    state.column_overflow_limits = if clamp_cells {
        cell_limits_for_widths(node, &state.visible_widths)?
    } else {
        cell_overflow_limits(node, area.width as usize)?
    };
    state.cell_x_offset = state.cell_x_offset.min(
        state
            .column_overflow_limits
            .iter()
            .copied()
            .max()
            .unwrap_or(0),
    );
    let schema = advanced_as_rat_widget_schema(
        node,
        state.cell_x_offset,
        &state.column_overflow_limits,
        state.checked_rows.as_ref(),
        &state.visible_widths,
        state
            .cursor_prefix
            .as_deref()
            .map(|prefix| (prefix, state.table.lead(), state.table.focus.get())),
    )?;
    let mut schema = schema;
    let props = node.get("props").unwrap_or(node);
    if props.get("status_line").and_then(Value::as_bool) == Some(true) {
        let page = estimated_page(node, area)?;
        let percentage = scroll_percentage(state.table.row_offset(), state.records.len(), page);
        let count = state.selected_indices().len();
        let mut status = format!("Selected: {count}/{}", state.records.len());
        if let Some(start) = state.range_start {
            status.push_str(&format!(" | Range: {}", start + 1));
        }
        let column_count = schema["props"]["widths"].as_array().map_or(1, Vec::len);
        let mut cells = vec![Value::String(String::new()); column_count.max(1)];
        cells[0] = json!(format!("Scroll: {percentage}%"));
        if cells.len() > 1 {
            let index = cells.len() - 1;
            cells[index] = json!(status);
        } else {
            cells[0] = json!(format!("Scroll: {percentage}% | {status}"));
        }
        schema["props"]["footer"] = Value::Array(cells);
    }
    rat_widget_table::render_schema_rat_widget_table_to_buffer(
        area,
        buf,
        &schema,
        &mut state.table,
    )?;
    Ok(())
}

pub fn project_advanced_table_state(state: &AdvancedTableState) -> Value {
    json!({
        "selected_rows": state.selected_indices(),
        "value": state.selected_value(),
        "lead": state.table.lead(),
        "anchor": state.table.anchor(),
        "row_offset": state.table.row_offset(),
        "x_offset": if state.cell_scroll { state.cell_x_offset } else { state.table.x_offset() },
        "table_x_offset": state.table.x_offset(),
        "visible_rows": state.visible_rows().collect::<Vec<_>>(),
        "page_len": state.table.page_len(),
        "range_start": state.range_start,
        "scroll_percent": scroll_percentage(state.table.row_offset(),state.records.len(),state.table.page_len()),
    })
}

pub fn handle_advanced_table_event(
    state: &mut AdvancedTableState,
    focused: bool,
    event: &Event,
) -> Outcome {
    state.table.focus.set(focused);
    if !state.native_keyboard && matches!(event, Event::Key(_)) {
        return Outcome::Continue;
    }
    let outcome = HandleEvent::handle(&mut state.table, event, Regular);
    state.normalize_single_selection();
    outcome.into()
}

fn native_keyboard(node: &Value) -> bool {
    node.get("props")
        .unwrap_or(node)
        .get("native_keyboard")
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

fn advanced_config(node: &Value) -> Result<(Vec<Value>, Option<String>, bool, bool)> {
    let props = node.get("props").unwrap_or(node);
    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("yAdvancedTable props must be an object"))?;
    let records = obj
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let value_field = obj
        .get("value_field")
        .and_then(Value::as_str)
        .map(str::to_string);
    let multiple = obj
        .get("multiple")
        .or_else(|| obj.get("multi_select"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let cell_scroll = obj
        .get("cell_scroll")
        .or_else(|| obj.get("overflowing_cell_horizontal"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Ok((records, value_field, multiple, cell_scroll))
}

fn selected_record_value(row: &Value, field: Option<&str>) -> Value {
    match field {
        Some(field) => row.get(field).cloned().unwrap_or(Value::Null),
        None => row.clone(),
    }
}

fn independent_selection(node: &Value) -> bool {
    let props = node.get("props").unwrap_or(node);
    props
        .get("selection")
        .and_then(|selection| selection.get("navigation"))
        .and_then(Value::as_str)
        == Some("cursor")
}

fn page_overlap(node: &Value) -> usize {
    node.get("props")
        .unwrap_or(node)
        .pointer("/scroll/page_overlap")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize
}

fn cursor_prefix(node: &Value) -> Option<String> {
    let props = node.get("props").unwrap_or(node);
    if independent_selection(node)
        && props.pointer("/selection/marker").and_then(Value::as_str) == Some("cursor")
    {
        Some(
            props
                .pointer("/selection/cursor_prefix")
                .and_then(Value::as_str)
                .unwrap_or("> ")
                .to_string(),
        )
    } else {
        None
    }
}

fn scroll_percentage(offset: usize, total: usize, page: usize) -> usize {
    let max = total.saturating_sub(page);
    if max == 0 {
        0
    } else {
        offset.min(max).saturating_mul(100) / max
    }
}

fn estimated_page(node: &Value, area: Rect) -> Result<usize> {
    let props = node.get("props").unwrap_or(node);
    let inner = if let Some(block) = props.get("block") {
        super::block::borrowed_schema_block_from_value(block)?.inner(area)
    } else {
        area
    };
    Ok((inner.height as usize).saturating_sub(2))
}

fn actual_column_widths(node: &Value, area: Rect) -> Result<Vec<usize>> {
    let props = node.get("props").unwrap_or(node);
    let records = props.get("data").and_then(Value::as_array);
    let columns = parse_columns(props.get("columns"), records.and_then(|r| r.first()))?;
    let mut constraints = columns
        .iter()
        .map(|col| rat_widget_table::constraint_from_value(&col.width))
        .collect::<Result<Vec<_>>>()?;
    let checkbox = independent_selection(node) && cursor_prefix(node).is_none();
    if checkbox {
        constraints.insert(0, Constraint::Length(3));
    }
    let inner = if let Some(block) = props.get("block") {
        super::block::borrowed_schema_block_from_value(block)?.inner(area)
    } else {
        area
    };
    let spacing = props
        .get("column_spacing")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .min(i16::MAX as u64) as i16;
    let flex = props
        .get("flex")
        .map(rat_widget_table::flex_from_value)
        .transpose()?
        .unwrap_or(Flex::Legacy);
    let sizes = Layout::horizontal(constraints)
        .spacing(spacing)
        .flex(flex)
        .split(inner);
    let mut widths = sizes
        .iter()
        .skip(usize::from(checkbox))
        .map(|r| r.width as usize)
        .collect::<Vec<_>>();
    if let (Some(first), Some(prefix)) = (widths.first_mut(), cursor_prefix(node)) {
        *first = first.saturating_sub(Line::from(prefix).width());
    }
    Ok(widths)
}

fn max_text_offset(text: &str, width: usize) -> usize {
    if text.is_ascii() {
        return text.len().saturating_sub(width);
    }
    let mut remaining = Line::from(text).width();
    let mut offset = 0;
    for ch in text.chars() {
        if remaining <= width {
            break;
        }
        remaining = remaining.saturating_sub(Line::from(ch.to_string()).width());
        offset += 1;
    }
    offset
}

fn cell_limits_for_widths(node: &Value, widths: &[usize]) -> Result<Vec<usize>> {
    let props = node.get("props").unwrap_or(node);
    let records = props.get("data").and_then(Value::as_array);
    let columns = parse_columns(props.get("columns"), records.and_then(|r| r.first()))?;
    Ok(columns
        .iter()
        .enumerate()
        .map(|(i, col)| {
            records
                .into_iter()
                .flatten()
                .map(|row| {
                    if !col.scroll {
                        return 0;
                    }
                    let text = row.get(&col.key).map(display_value).unwrap_or_default();
                    max_text_offset(&text, widths.get(i).copied().unwrap_or(0))
                })
                .max()
                .unwrap_or(0)
        })
        .collect())
}

/// The offset is shared, but each column stops scrolling as soon as its own
/// longest cell reaches the last fully visible segment. Non-overflowing
/// columns remain stationary. Fixed-width constraints are exact; `min` is a
/// conservative estimate until the table exposes final laid-out cell widths.
fn cell_overflow_limits(node: &Value, available_width: usize) -> Result<Vec<usize>> {
    let props = node.get("props").unwrap_or(node);
    let records = props
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let columns = parse_columns(props.get("columns"), records.first())?;
    let available = available_width.saturating_sub(if independent_selection(node) { 3 } else { 0 });
    let count = columns.len().max(1);
    let fallback_width = available / count;
    Ok(columns
        .iter()
        .map(|col| {
            if !col.scroll {
                return 0;
            }
            let fixed = col
                .width
                .as_str()
                .and_then(|s| s.strip_prefix("length:").or_else(|| s.strip_prefix("min:")))
                .and_then(|n| n.parse::<usize>().ok())
                .or_else(|| {
                    col.width
                        .get("length")
                        .and_then(Value::as_u64)
                        .map(|n| n as usize)
                })
                .or_else(|| {
                    col.width
                        .get("min")
                        .and_then(Value::as_u64)
                        .map(|n| n as usize)
                });
            // For explicitly measured widths use their width, otherwise a safe
            // share of the available table area.
            let visible = fixed.unwrap_or(fallback_width).min(available).max(1);
            let max_len = records
                .iter()
                .map(|row| {
                    row.get(&col.key)
                        .map(display_value)
                        .unwrap_or_default()
                        .chars()
                        .count()
                })
                .max()
                .unwrap_or(0);
            max_len.saturating_sub(visible)
        })
        .collect())
}

fn advanced_as_rat_widget_schema(
    node: &Value,
    cell_x_offset: usize,
    column_overflow_limits: &[usize],
    checked_rows: Option<&BTreeSet<usize>>,
    visible_widths: &[usize],
    cursor: Option<(&str, Option<usize>, bool)>,
) -> Result<Value> {
    let props = node.get("props").unwrap_or(node);
    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("yAdvancedTable props must be an object"))?;
    let records = obj
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut columns = parse_columns(obj.get("columns"), records.first())?;
    let checkbox_marker = checked_rows.is_some() && cursor.is_none();
    if checkbox_marker {
        columns.insert(
            0,
            ColumnSpec {
                key: "__selection_marker".to_string(),
                title: "✓".to_string(),
                width: json!("length:3"),
                scroll: false,
            },
        );
    }

    let mut out = obj.clone();
    for key in [
        "data",
        "columns",
        "value_field",
        "multiple",
        "multi_select",
        "overflowing_cell_horizontal",
    ] {
        out.remove(key);
    }
    out.remove("cell_scroll");
    out.remove("status_line");
    let checked_style = obj.get("selection").and_then(|v| v.get("selected_style"));
    if cursor.is_some() {
        // The native lead remains the navigation cursor, not a selected row.
        out.insert("show_row_focus".into(), json!(false));
        out.insert("select_row_style".into(), Value::Null);
        out.insert("focus_style".into(), Value::Null);
    }

    let rows = records
        .iter()
        .enumerate()
        .map(|(index, record)| {
            let cells = Value::Array(
                columns
                    .iter()
                    .enumerate()
                    .map(|(col_index, col)| {
                        let value = if col.key == "__selection_marker" && checkbox_marker {
                            Value::String(
                                if checked_rows.is_some_and(|rows| rows.contains(&index)) {
                                    "[x]".to_string()
                                } else {
                                    "[ ]".to_string()
                                },
                            )
                        } else {
                            record.get(&col.key).cloned().unwrap_or(Value::Null)
                        };
                        let limit = if !col.scroll || col.key == "__selection_marker" {
                            0
                        } else {
                            let data_col = col_index - usize::from(checkbox_marker);
                            if let Some(width) = visible_widths.get(data_col) {
                                max_text_offset(&display_value(&value), *width)
                            } else {
                                column_overflow_limits.get(data_col).copied().unwrap_or(0)
                            }
                        };
                        let mut text =
                            scroll_text(&display_value(&value), cell_x_offset.min(limit));
                        if col_index == 0 {
                            if let Some((prefix, lead, focused)) = cursor {
                                let marker = if focused && lead == Some(index) {
                                    prefix.to_string()
                                } else {
                                    " ".repeat(Line::from(prefix).width())
                                };
                                text.insert_str(0, &marker);
                            }
                        }
                        Value::String(text)
                    })
                    .collect(),
            );
            if checked_rows.is_some_and(|rows| rows.contains(&index)) {
                if let Some(style) = checked_style {
                    return json!({"cells":cells,"style":style});
                }
            }
            cells
        })
        .collect();
    out.insert("rows".to_string(), Value::Array(rows));

    if !out.contains_key("header") {
        out.insert(
            "header".to_string(),
            Value::Array(
                columns
                    .iter()
                    .map(|c| Value::String(c.title.clone()))
                    .collect(),
            ),
        );
    }
    if !out.contains_key("widths") && !out.contains_key("constraints") {
        out.insert(
            "widths".to_string(),
            Value::Array(columns.iter().map(|c| c.width.clone()).collect()),
        );
    }
    Ok(json!({"type":"RatWidgetTable", "props": Value::Object(out)}))
}

#[derive(Debug, Clone)]
struct ColumnSpec {
    key: String,
    title: String,
    width: Value,
    scroll: bool,
}

fn parse_columns(value: Option<&Value>, first: Option<&Value>) -> Result<Vec<ColumnSpec>> {
    if let Some(value) = value {
        let items = value
            .as_array()
            .ok_or_else(|| anyhow!("yAdvancedTable columns must be an array"))?;
        return items
            .iter()
            .map(|item| match item {
                Value::String(key) => Ok(ColumnSpec {
                    key: key.clone(),
                    title: key.clone(),
                    width: json!({"fill":1}),
                    scroll: true,
                }),
                Value::Object(obj) => {
                    let key = obj
                        .get("key")
                        .and_then(Value::as_str)
                        .ok_or_else(|| anyhow!("advanced table column requires string key"))?
                        .to_string();
                    let title = obj
                        .get("title")
                        .and_then(Value::as_str)
                        .unwrap_or(&key)
                        .to_string();
                    let width = obj
                        .get("width")
                        .cloned()
                        .unwrap_or_else(|| json!({"fill":1}));
                    let scroll = obj.get("scroll").and_then(Value::as_bool).unwrap_or(true);
                    Ok(ColumnSpec {
                        key,
                        title,
                        width,
                        scroll,
                    })
                }
                _ => bail!("advanced table column must be string or object"),
            })
            .collect();
    }
    Ok(first
        .and_then(Value::as_object)
        .map(|obj| {
            obj.keys()
                .map(|key| ColumnSpec {
                    key: key.clone(),
                    title: key.clone(),
                    width: json!({"fill":1}),
                    scroll: true,
                })
                .collect()
        })
        .unwrap_or_default())
}

fn display_value(value: &Value) -> String {
    match value {
        Value::String(v) => v.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}
fn scroll_text(text: &str, offset: usize) -> String {
    text.chars().skip(offset).collect()
}
