use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use rat_widget::combobox::handle_events as handle_combobox_events;
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_combobox::{
    combobox_value_to_json, rat_widget_combobox_state_from_value, render_schema_rat_widget_combobox,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    combobox_state: rat_widget::combobox::ComboboxState,
    last_outcome: String,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = combobox_schema();
    let mut app = App {
        combobox_state: rat_widget_combobox_state_from_value(&schema)?,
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

        let outcome = handle_combobox_events(&mut app.combobox_state, true, &ev);
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press
                && matches!(key.code, KeyCode::Esc)
                && !app.combobox_state.is_popup_active()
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
        Paragraph::new("rat-widget Combobox schema. Enter/Space opens, arrows select, Esc/q quit."),
        help,
    );
    render_schema_rat_widget_combobox(frame, body, schema, &mut app.combobox_state)?;
    frame.render_widget(
        Paragraph::new(format!(
            "value: {} | selected: {:?} | popup: {} | outcome: {}",
            combobox_value_to_json(&app.combobox_state),
            app.combobox_state.selected(),
            app.combobox_state.is_popup_active(),
            app.last_outcome,
        )),
        info,
    );

    Ok(())
}

fn combobox_schema() -> Value {
    load_example_schema_or("rat_widget_combobox", fallback_combobox_schema)
}

fn fallback_combobox_schema() -> Value {
    json!({
        "type": "rwCombobox",
        "id": "role_combo",
        "state": {
            "focused": true,
            "value": "editor",
            "selected": 1
        },
        "props": {
            "items": [
                { "value": "admin", "label": "Admin" },
                { "value": "editor", "label": "Editor" },
                { "value": "viewer", "label": "Viewer" },
                { "value": "guest", "label": "Guest" }
            ],
            "default_value": "viewer",
            "style": { "fg": "white", "bg": "black" },
            "button_style": { "fg": "yellow" },
            "focus_style": { "fg": "black", "bg": "cyan", "bold": true },
            "select_style": { "fg": "black", "bg": "yellow", "bold": true },
            "popup_len": 4,
            "popup_alignment": "left",
            "behave_focus": "separate_open",
            "behave_select": "mouse_click",
            "behave_close": "single_click",
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget Combobox ",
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
