use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use rat_widget::button::handle_events as handle_button_events;
use rat_widget::event::ButtonOutcome;
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_button::{
    rat_widget_button_state_from_value, render_schema_rat_widget_button,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    button_state: rat_widget::button::ButtonState,
    press_count: usize,
    last_outcome: String,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = button_schema();
    let mut app = App {
        button_state: rat_widget_button_state_from_value(&schema)?,
        press_count: 0,
        last_outcome: "none".to_string(),
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app, &schema))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press
                && matches!(key.code, KeyCode::Char('q') | KeyCode::Esc)
            {
                break Ok(());
            }
        }

        let outcome = handle_button_events(&mut app.button_state, true, &ev);
        if outcome == ButtonOutcome::Pressed {
            app.press_count += 1;
        }
        app.last_outcome = format!("{outcome:?}");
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
        Constraint::Length(5),
        Constraint::Fill(1),
    ])
    .areas(frame.area());

    frame.render_widget(
        Paragraph::new("rat-widget Button schema. Space/Enter presses, q/Esc quit."),
        help,
    );
    render_schema_rat_widget_button(frame, body, schema, &mut app.button_state)?;
    frame.render_widget(
        Paragraph::new(format!(
            "outcome: {} | press_count: {}",
            app.last_outcome, app.press_count
        )),
        info,
    );

    Ok(())
}

fn button_schema() -> Value {
    load_example_schema_or("rat_widget_button", fallback_button_schema)
}

fn fallback_button_schema() -> Value {
    json!({
        "type": "rwButton",
        "id": "save_button",
        "state": {
            "focused": true
        },
        "props": {
            "label": "Save",
            "alignment": "center",
            "style": { "fg": "white", "bg": "black" },
            "focus_style": { "fg": "black", "bg": "green", "bold": true },
            "armed_style": { "fg": "black", "bg": "yellow", "bold": true },
            "hover_style": { "fg": "black", "bg": "cyan" },
            "armed_delay_ms": 80,
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget Button ",
                    "border_type": "rounded",
                    "border_style": { "fg": "green" }
                }
            }
        }
    })
}
