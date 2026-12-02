use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use rat_widget::date_input::handle_events as handle_date_input_events;
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_date_input::{
    date_input_value_to_json, rat_widget_date_input_state_from_value,
    render_schema_rat_widget_date_input, set_date_input_value_from_json,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    date_state: rat_widget::date_input::DateInputState,
    last_outcome: String,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = date_input_schema();
    let mut app = App {
        date_state: rat_widget_date_input_state_from_value(&schema)?,
        last_outcome: "none".to_string(),
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app, &schema))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break Ok(()),
                    KeyCode::Char('t') => {
                        set_date_input_value_from_json(&mut app.date_state, &json!("2026-05-26"))?
                    }
                    KeyCode::Char('n') => {
                        set_date_input_value_from_json(&mut app.date_state, &json!("2027-01-01"))?
                    }
                    _ => {}
                }
            }
        }

        let outcome = handle_date_input_events(&mut app.date_state, true, &ev);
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
        Constraint::Length(3),
        Constraint::Fill(1),
    ])
    .areas(frame.area());

    frame.render_widget(
        Paragraph::new("rat-widget DateInput schema. Edit date, t/n set values, q/Esc quit."),
        help,
    );
    render_schema_rat_widget_date_input(frame, body, schema, &mut app.date_state)?;
    frame.render_widget(
        Paragraph::new(format!(
            "value: {} | invalid: {} | outcome: {}",
            date_input_value_to_json(&app.date_state),
            app.date_state.get_invalid(),
            app.last_outcome,
        )),
        info,
    );

    Ok(())
}

fn date_input_schema() -> Value {
    load_example_schema_or("rat_widget_date_input", fallback_date_input_schema)
}

fn fallback_date_input_schema() -> Value {
    json!({
        "type": "rwDateInput",
        "id": "birthday_input",
        "state": {
            "pattern": "%Y-%m-%d",
            "value": "2026-05-26",
            "default_cursor": true
        },
        "props": {
            "compact": false,
            "style": { "fg": "white", "bg": "black" },
            "focus_style": { "fg": "black", "bg": "cyan", "bold": true },
            "select_style": { "fg": "black", "bg": "yellow" },
            "invalid_style": { "fg": "red", "bold": true },
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget DateInput ",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            }
        }
    })
}
