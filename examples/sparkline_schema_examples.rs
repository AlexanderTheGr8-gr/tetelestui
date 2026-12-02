use anyhow::Result;
use ratatui::{
    Frame,
    crossterm::event::{self, Event, KeyCode, KeyEventKind},
    layout::{Constraint, Layout},
    text::{Line, Span},
};
use serde_json::json;

use tetelestui::builders::sparkline::sparkline_from_schema;

fn main() -> Result<()> {
    let mut terminal = ratatui::init();
    let result = run(&mut terminal);
    ratatui::restore();
    result
}

fn run(terminal: &mut ratatui::DefaultTerminal) -> Result<()> {
    loop {
        terminal.draw(|frame| {
            if let Err(err) = render(frame) {
                frame.render_widget(
                    ratatui::widgets::Paragraph::new(format!("{err:#}")),
                    frame.area(),
                );
            }
        })?;

        if let Event::Key(key) = event::read()? {
            if key.kind == KeyEventKind::Press
                && matches!(key.code, KeyCode::Char('q') | KeyCode::Esc)
            {
                break Ok(());
            }
        }
    }
}

fn render(frame: &mut Frame) -> Result<()> {
    let areas = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(5),
        Constraint::Length(5),
        Constraint::Fill(1),
    ])
    .spacing(1)
    .split(frame.area());

    frame.render_widget(
        Line::from(vec![
            Span::raw("Sparkline schema builder"),
            Span::raw("  |  q quit"),
        ]),
        areas[0],
    );

    let simple_schema = json!({
        "type": "rSparkline",
        "props": {
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": "Numbers + max + RTL",
                    "border_style": { "fg": "cyan" }
                }
            },
            "data": [0, 2, 3, 4, 1, 4, 10, 8, 7, 3, 1, 6],
            "max": 10,
            "direction": "right_to_left",
            "style": { "fg": "light_green" },
            "bar_set": "nine_levels"
        }
    });

    let styled_bars_schema = json!({
        "type": "rSparkline",
        "props": {
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": "SparklineBar objects + absent values",
                    "border_style": { "fg": "yellow" }
                }
            },
            "data": [
                { "value": 1, "style": { "fg": "red" } },
                { "value": 3 },
                null,
                { "value": 7, "style": { "fg": "cyan", "bold": true } },
                { "value": 10, "style": { "fg": "yellow", "bold": true } },
                { "value": 2 },
                null,
                { "value": 5, "style": { "fg": "light_magenta" } }
            ],
            "max": 10,
            "direction": "left_to_right",
            "style": { "fg": "gray" },
            "absent_value_style": { "fg": "dark_gray" },
            "absent_value_symbol": "·",
            "bar_set": "three_levels"
        }
    });

    frame.render_widget(sparkline_from_schema(&simple_schema)?, areas[1]);
    frame.render_widget(sparkline_from_schema(&styled_bars_schema)?, areas[2]);

    Ok(())
}
