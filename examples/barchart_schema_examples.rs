use anyhow::Result;
use ratatui::crossterm::event::{self, KeyCode};
use ratatui::layout::{Constraint, Layout};
use ratatui::widgets::{Block, Paragraph};
use ratatui::{DefaultTerminal, Frame};
use serde_json::{Value, json};
use tetelestui::builders::barchart::schema_barchart_from_value;
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    loop {
        terminal.draw(render)?;
        if let Some(key) = event::read()?.as_key_press_event() {
            if matches!(key.code, KeyCode::Char('q') | KeyCode::Esc) {
                break Ok(());
            }
        }
    }
}

fn render(frame: &mut Frame<'_>) {
    if let Err(err) = try_render(frame) {
        frame.render_widget(Paragraph::new(format!("{err:#}")), frame.area());
    }
}

fn try_render(frame: &mut Frame<'_>) -> Result<()> {
    let [top, bottom] = frame.area().layout(&Layout::vertical([
        Constraint::Length(2),
        Constraint::Fill(1),
    ]));

    frame.render_widget(Paragraph::new("BarChart from schema. q/Esc quit."), top);

    let schema = barchart_schema();

    let chart = schema_barchart_from_value(&schema)?;
    frame.render_widget(chart, bottom);

    Ok(())
}

fn barchart_schema() -> Value {
    load_example_schema_or("barchart", fallback_barchart_schema)
}

fn fallback_barchart_schema() -> Value {
    json!({
        "type": "rBarChart",
        "props": {
            "constructor": "grouped",
            "data": [
                {
                    "label": { "spans": [ { "content": "Group A", "style": { "fg": "cyan", "bold": true } } ] },
                    "bars": [
                        { "label": "A0", "value": 4, "text_value": "4", "style": { "fg": "light_green" } },
                        { "label": "A1", "value": 7, "text_value": "7", "style": { "fg": "yellow" } }
                    ]
                },
                {
                    "label": "Group B",
                    "bars": [
                        { "label": "B0", "value": 5, "text_value": "5", "value_style": { "fg": "black", "bg": "white", "bold": true } },
                        { "label": "B1", "value": 9, "text_value": "9" }
                    ]
                }
            ],
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " Schema BarChart ",
                    "border_style": { "fg": "cyan" }
                }
            },
            "bar_width": 5,
            "bar_gap": 1,
            "group_gap": 4,
            "bar_set": "nine_levels",
            "max": 10,
            "bar_style": { "fg": "green" },
            "value_style": { "fg": "white", "bold": true },
            "label_style": { "fg": "gray" },
            "style": { "fg": "white" },
            "direction": "vertical"
        }
    })
}
