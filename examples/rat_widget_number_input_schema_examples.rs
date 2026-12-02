use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use rat_widget::number_input::handle_events as handle_number_input_events;
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_number_input::{
    number_input_value_to_json, rat_widget_number_input_state_from_value,
    render_schema_rat_widget_number_input, schema_rat_widget_number_input_width,
    set_number_input_value_from_json,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    number_state: rat_widget::number_input::NumberInputState,
    last_outcome: String,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = number_input_schema();
    let mut app = App {
        number_state: rat_widget_number_input_state_from_value(&schema)?,
        last_outcome: "none".to_string(),
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app, &schema))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break Ok(()),
                    KeyCode::Char('1') => {
                        set_number_input_value_from_json(&mut app.number_state, &json!(1234.56))?
                    }
                    KeyCode::Char('0') => {
                        set_number_input_value_from_json(&mut app.number_state, &Value::Null)?
                    }
                    _ => {}
                }
            }
        }

        let outcome = handle_number_input_events(&mut app.number_state, true, &ev);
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
        Paragraph::new("rat-widget NumberInput schema. Edit number, 1 set, 0 clear, q/Esc quit."),
        help,
    );
    render_schema_rat_widget_number_input(frame, body, schema, &mut app.number_state)?;
    frame.render_widget(
        Paragraph::new(format!(
            "value: {} | invalid: {} | width: {} | outcome: {}",
            number_input_value_to_json(&app.number_state),
            app.number_state.get_invalid(),
            schema_rat_widget_number_input_width(schema, &app.number_state)?,
            app.last_outcome,
        )),
        info,
    );

    Ok(())
}

fn number_input_schema() -> Value {
    load_example_schema_or("rat_widget_number_input", fallback_number_input_schema)
}

fn fallback_number_input_schema() -> Value {
    json!({
        "type": "rwNumberInput",
        "id": "amount_input",
        "state": {
            "pattern": "####0.00",
            "value": 42.50,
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
                    "title": " rat-widget NumberInput ",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            }
        }
    })
}
