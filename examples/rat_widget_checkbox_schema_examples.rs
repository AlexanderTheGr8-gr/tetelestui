use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use rat_widget::checkbox::handle_events as handle_checkbox_events;
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_checkbox::{
    checkbox_value_to_json, rat_widget_checkbox_state_from_value, render_schema_rat_widget_checkbox,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    checkbox_state: rat_widget::checkbox::CheckboxState,
    last_outcome: String,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = checkbox_schema();
    let mut app = App {
        checkbox_state: rat_widget_checkbox_state_from_value(&schema)?,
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

        app.last_outcome = format!(
            "{:?}",
            handle_checkbox_events(&mut app.checkbox_state, true, &ev)
        );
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
        Paragraph::new("rat-widget Checkbox schema. Space/Enter toggles, q/Esc quit."),
        help,
    );
    render_schema_rat_widget_checkbox(frame, body, schema, &mut app.checkbox_state)?;
    frame.render_widget(
        Paragraph::new(format!(
            "outcome: {} | value: {}",
            app.last_outcome,
            checkbox_value_to_json(&app.checkbox_state)
        )),
        info,
    );

    Ok(())
}

fn checkbox_schema() -> Value {
    load_example_schema_or("rat_widget_checkbox", fallback_checkbox_schema)
}

fn fallback_checkbox_schema() -> Value {
    json!({
        "type": "rwCheckbox",
        "id": "recursive_checkbox",
        "state": {
            "focused": true,
            "checked": false,
            "default": false
        },
        "props": {
            "label": "Recursive",
            "true_str": { "content": "[✓]", "style": { "fg": "green", "bold": true } },
            "false_str": { "content": "[ ]", "style": { "fg": "gray" } },
            "behave_check": "single_click",
            "style": { "fg": "white" },
            "focus_style": { "fg": "black", "bg": "cyan", "bold": true },
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget Checkbox ",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            }
        }
    })
}
