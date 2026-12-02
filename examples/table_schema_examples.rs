use anyhow::Result;
use ratatui::{
    DefaultTerminal,
    crossterm::event::{self, Event, KeyCode, KeyEventKind},
    widgets::TableState,
};
use serde_json::{Value, json};
use tetelestui::builders::table::{render_schema_table_stateful, schema_table_state_from_value};

fn main() -> Result<()> {
    let mut terminal = ratatui::init();
    let result = run(&mut terminal);
    ratatui::restore();
    result
}

fn run(terminal: &mut DefaultTerminal) -> Result<()> {
    let table_schema = json!({
        "type": "rTable",
        "props": {
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": {
                        "spans": [
                            { "content": " Table schema builder ", "style": { "fg": "cyan", "bold": true } },
                            { "content": " ↑/↓ select, q quit ", "style": { "fg": "yellow" } }
                        ],
                        "alignment": "center"
                    },
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            },
            "widths": [
                { "length": 6 },
                { "percentage": 28 },
                { "percentage": 20 },
                { "fill": 1 }
            ],
            "column_spacing": 1,
            "flex": "legacy",
            "highlight_symbol": "» ",
            "highlight_spacing": "always",
            "style": { "fg": "gray" },
            "row_highlight_style": { "fg": "black", "bg": "yellow", "bold": true },
            "column_highlight_style": { "fg": "light_green" },
            "cell_highlight_style": { "fg": "black", "bg": "light_cyan" },
            "header": {
                "cells": ["ID", "Widget", "Coverage", "Note"],
                "style": { "fg": "white", "bold": true, "underlined": true },
                "bottom_margin": 1
            },
            "footer": {
                "cells": [
                    { "content": "", "style": { "fg": "dark_gray" } },
                    { "content": "footer", "style": { "fg": "dark_gray" } },
                    { "content": "schema", "style": { "fg": "dark_gray" } },
                    { "content": "TableState is app/runtime state, not widget config", "style": { "fg": "dark_gray", "italic": true } }
                ]
            },
            "rows": [
                ["1", { "content": "Tabs", "style": { "fg": "cyan", "bold": true } }, "normal surface", "new/titles/select/style/highlight/divider/padding/block"],
                ["2", { "content": "Table", "style": { "fg": "light_green", "bold": true } }, "normal surface", "rows/header/footer/widths/block/highlights/flex"],
                ["3", "Row", "included", "style/height/bottom_margin/cells"],
                ["4", "Cell", "included", "content/style via string, line-like, or calls[]"],
                ["5", "Constraint", "included", "length/min/max/percentage/ratio/fill"],
                ["6", "State", "helper", "TableState selection is created separately"]
            ]
        }
    });

    let state_schema = json!({
        "selected": 0,
        "selected_column": 1,
        "offset": 0
    });
    let mut state = schema_table_state_from_value(&state_schema)?;
    let row_count = table_schema["props"]["rows"]
        .as_array()
        .map(Vec::len)
        .unwrap_or(0);

    loop {
        terminal.draw(|frame| {
            let area = frame.area();
            render_schema_table_stateful(frame, area, &table_schema, &mut state)
                .expect("valid Table schema");
        })?;

        if let Event::Key(key) = event::read()? {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') => break,
                    KeyCode::Down => select_next(&mut state, row_count),
                    KeyCode::Up => select_previous(&mut state, row_count),
                    KeyCode::Right => select_next_column(&mut state, 4),
                    KeyCode::Left => select_previous_column(&mut state, 4),
                    _ => {}
                }
            }
        }
    }

    Ok(())
}

fn select_next(state: &mut TableState, len: usize) {
    if len == 0 {
        return;
    }
    let next = state.selected().map_or(0, |i| (i + 1) % len);
    state.select(Some(next));
}

fn select_previous(state: &mut TableState, len: usize) {
    if len == 0 {
        return;
    }
    let previous = state
        .selected()
        .map_or(0, |i| if i == 0 { len - 1 } else { i - 1 });
    state.select(Some(previous));
}

fn select_next_column(state: &mut TableState, len: usize) {
    if len == 0 {
        return;
    }
    let next = state.selected_column().map_or(0, |i| (i + 1) % len);
    state.select_column(Some(next));
}

fn select_previous_column(state: &mut TableState, len: usize) {
    if len == 0 {
        return;
    }
    let previous = state
        .selected_column()
        .map_or(0, |i| if i == 0 { len - 1 } else { i - 1 });
    state.select_column(Some(previous));
}
