use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use rat_widget::text_input::handle_events as handle_text_input_events;
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_text_input::{
    rat_widget_text_input_state_from_value, render_schema_rat_widget_text_input,
    schema_rat_widget_text_input_width, set_text_input_value_from_json, text_input_value_to_json,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    input_state: rat_widget::text_input::TextInputState,
    last_outcome: String,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = text_input_schema();
    let mut app = App {
        input_state: rat_widget_text_input_state_from_value(&schema)?,
        last_outcome: "none".to_string(),
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app, &schema))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break Ok(()),
                    KeyCode::Char('1') => set_text_input_value_from_json(
                        &mut app.input_state,
                        &json!("schema value"),
                    )?,
                    KeyCode::Char('0') => {
                        app.input_state.clear();
                    }
                    _ => {}
                };
            }
        }

        let outcome = handle_text_input_events(&mut app.input_state, true, &ev);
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
        Paragraph::new("rat-widget TextInput schema. Type, 1 set, 0 clear, q/Esc quit."),
        help,
    );
    render_schema_rat_widget_text_input(frame, body, schema, &mut app.input_state)?;
    frame.render_widget(
        Paragraph::new(format!(
            "value: {} | invalid: {} | width: {} | outcome: {}",
            text_input_value_to_json(&app.input_state),
            app.input_state.invalid(),
            schema_rat_widget_text_input_width(schema)?,
            app.last_outcome,
        )),
        info,
    );

    Ok(())
}

fn text_input_schema() -> Value {
    load_example_schema_or("rat_widget_text_input", fallback_text_input_schema)
}

fn fallback_text_input_schema() -> Value {
    json!({
        "type": "rwTextInput",
        "id": "name_input",
        "focused": true,
        "state": {
            "value": "edit me"
        },
        "props": {
            "style": { "fg": "white", "bg": "black" },
            "focus_style": { "fg": "black", "bg": "cyan", "bold": true },
            "select_style": { "fg": "black", "bg": "yellow" },
            "invalid_style": { "fg": "red", "bold": true },
            "cursor_style": { "fg": "black", "bg": "white" },
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget TextInput ",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            }
        }
    })
}
