use anyhow::Result;
use ratatui::crossterm::event::{self, KeyCode};
use ratatui::layout::{Constraint, Layout};
use ratatui::widgets::Paragraph;
use ratatui::{DefaultTerminal, Frame};
use serde_json::{Value, json};
use tetelestui::builders::calendar::schema_monthly_from_value;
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
    let [top, main] = frame.area().layout(&Layout::vertical([
        Constraint::Length(2),
        Constraint::Fill(1),
    ]));

    frame.render_widget(
        Paragraph::new("Monthly calendar from schema. q/Esc quit."),
        top,
    );

    let schema = calendar_schema();

    let monthly = schema_monthly_from_value(&schema)?;
    frame.render_widget(monthly, main);

    Ok(())
}

fn calendar_schema() -> Value {
    load_example_schema_or("calendar", fallback_calendar_schema)
}

fn fallback_calendar_schema() -> Value {
    json!({
        "type": "rMonthly",
        "props": {
            "display_date": "2024-06-29",
            "events": {
                "today": { "fg": "red", "bold": true },
                "items": [
                    { "date": "2024-06-29", "style": { "fg": "blue", "italic": true, "bold": true } },
                    { "date": "2024-06-01", "style": { "fg": "yellow", "underlined": true } }
                ]
            },
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " Schema Monthly ",
                    "border_style": { "fg": "cyan" },
                    "padding": { "left": 1, "right": 1, "top": 1, "bottom": 0 }
                }
            },
            "show_surrounding": { "fg": "dark_gray" },
            "show_month_header": { "bold": true, "fg": "yellow" },
            "show_weekdays_header": { "italic": true, "fg": "light_green" },
            "default_style": { "fg": "white" }
        }
    })
}
