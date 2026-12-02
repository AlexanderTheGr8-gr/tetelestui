use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use rat_widget::choice::handle_events as handle_choice_events;
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_choice::{
    choice_value_to_json, rat_widget_choice_state_from_value, render_schema_rat_widget_choice,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    choice_state: tetelestui::builders::rat_widget_choice::RatWidgetChoiceState,
    last_outcome: String,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = choice_schema();
    let mut app = App {
        choice_state: rat_widget_choice_state_from_value(&schema)?,
        last_outcome: "none".to_string(),
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app, &schema))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press && matches!(key.code, KeyCode::Char('q')) {
                break Ok(());
            }
        }

        let outcome = handle_choice_events(&mut app.choice_state, true, &ev);
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press
                && matches!(key.code, KeyCode::Esc)
                && !app.choice_state.is_popup_active()
            {
                break Ok(());
            }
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
        Constraint::Length(10),
        Constraint::Fill(1),
    ])
    .areas(frame.area());

    frame.render_widget(
        Paragraph::new("rat-widget Choice schema. Enter/Space opens, arrows select, Esc/q quit."),
        help,
    );
    render_schema_rat_widget_choice(frame, body, schema, &mut app.choice_state)?;
    frame.render_widget(
        Paragraph::new(format!(
            "value: {} | selected: {:?} | popup: {} | outcome: {}",
            choice_value_to_json(&app.choice_state),
            app.choice_state.selected(),
            app.choice_state.is_popup_active(),
            app.last_outcome,
        )),
        info,
    );

    Ok(())
}

fn choice_schema() -> Value {
    load_example_schema_or("rat_widget_choice", fallback_choice_schema)
}

fn fallback_choice_schema() -> Value {
    json!({
        "type": "rwChoice",
        "id": "role_choice",
        "state": {
            "focused": true,
            "value": 1
        },
        "props": {
            "items": [
                { "value": 0, "label": "Admin" },
                { "value": 1, "label": "Editor" },
                { "value": 2, "label": "Viewer" },
                { "value": 3, "label": "Guest" }
            ],
            "default_value": 2,
            "unknown_item": "<unknown>",
            "style": { "fg": "white", "bg": "black" },
            "button_style": { "fg": "yellow" },
            "focus_style": { "fg": "black", "bg": "cyan", "bold": true },
            "select_style": { "fg": "black", "bg": "yellow", "bold": true },
            "select_marker": "▶",
            "popup_len": 4,
            "popup_alignment": "left",
            "behave_focus": "separate_open",
            "behave_select": "mouse_click",
            "behave_close": "single_click",
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget Choice ",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            },
            "popup_block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " roles ",
                    "border_style": { "fg": "yellow" }
                }
            }
        }
    })
}
