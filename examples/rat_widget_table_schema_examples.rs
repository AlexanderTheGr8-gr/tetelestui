use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_table::{
    RatWidgetTableState, rat_widget_table_state_from_value, render_schema_rat_widget_table,
    table_selected_rows_to_json,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    table_state: RatWidgetTableState,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = table_schema();
    let mut app = App {
        table_state: rat_widget_table_state_from_value(&schema)?,
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app, &schema))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break Ok(()),
                    KeyCode::Up => {
                        app.table_state.move_up(1, false);
                    }
                    KeyCode::Down => {
                        app.table_state.move_down(1, false);
                    }
                    KeyCode::Home => {
                        app.table_state.move_to(0, false);
                    }
                    KeyCode::End => {
                        app.table_state.move_to(7, false);
                    }
                    KeyCode::Left => {
                        app.table_state.scroll_left(1);
                    }
                    KeyCode::Right => {
                        app.table_state.scroll_right(1);
                    }
                    _ => {}
                }
            }
        }
    }
}

fn render(frame: &mut Frame<'_>, app: &mut App, schema: &Value) {
    if let Err(err) = try_render(frame, app, schema) {
        frame.render_widget(Paragraph::new(format!("{err:#}")), frame.area());
    }
}

fn try_render(frame: &mut Frame<'_>, app: &mut App, schema: &Value) -> Result<()> {
    let [help, body, info] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    frame.render_widget(
        Paragraph::new("rat-widget Table schema. Up/Down select, Left/Right scroll, q/Esc quit."),
        help,
    );
    render_schema_rat_widget_table(frame, body, schema, &mut app.table_state)?;
    frame.render_widget(
        Paragraph::new(format!(
            "selected_rows: {} | row_offset: {} | x_offset: {}",
            table_selected_rows_to_json(&app.table_state),
            app.table_state.row_offset(),
            app.table_state.x_offset(),
        )),
        info,
    );

    Ok(())
}

fn table_schema() -> Value {
    load_example_schema_or("rat_widget_table", fallback_table_schema)
}

fn fallback_table_schema() -> Value {
    json!({
        "type": "rwTable",
        "id": "files_table",
        "state": {
            "focused": true,
            "rows": 8,
            "selected": 0
        },
        "props": {
            "widths": ["length:18", "length:14", "min:20"],
            "header": {
                "style": { "fg": "yellow", "bold": true },
                "cells": ["Name", "Kind", "Status"]
            },
            "rows": [
                ["Cargo.toml", "manifest", "ready"],
                ["src/lib.rs", "rust", "ready"],
                ["builders/mod.rs", "rust", "edited"],
                ["rat_widget_choice.rs", "rust", "new"],
                ["rat_widget_table.rs", "rust", "new"],
                ["examples.sh", "script", "edited"],
                ["choice example", "example", "new"],
                ["table example", "example", "new"]
            ],
            "footer": ["", "", "q/Esc exits"],
            "column_spacing": 2,
            "flex": "legacy",
            "style": { "fg": "white", "bg": "black" },
            "header_style": { "fg": "yellow", "bold": true },
            "select_row_style": { "fg": "black", "bg": "cyan", "bold": true },
            "focus_style": { "fg": "black", "bg": "yellow" },
            "show_row_focus": true,
            "show_empty": true,
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget Table ",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            }
        }
    })
}
