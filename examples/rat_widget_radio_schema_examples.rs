use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use rat_widget::event::{HandleEvent, RadioOutcome, Regular};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_radio::{
    rat_widget_radio_selected_to_json, rat_widget_radio_state_from_value,
    rat_widget_radio_value_to_json, render_schema_rat_widget_radio,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    radio_state: rat_widget::radio::RadioState<String>,
    last_outcome: String,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = radio_schema();
    let mut app = App {
        radio_state: rat_widget_radio_state_from_value(&schema)?,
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

        let outcome = app.radio_state.handle(&ev, Regular);
        if outcome == RadioOutcome::Value {
            app.last_outcome = "Value".to_string();
        } else {
            app.last_outcome = format!("{outcome:?}");
        }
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
        Paragraph::new("rat-widget Radio schema. Arrows/space select, q/Esc quit."),
        help,
    );
    render_schema_rat_widget_radio(frame, body, schema, &mut app.radio_state)?;
    frame.render_widget(
        Paragraph::new(format!(
            "value: {} | selected: {} | outcome: {}",
            rat_widget_radio_value_to_json(&app.radio_state),
            rat_widget_radio_selected_to_json(&app.radio_state),
            app.last_outcome,
        )),
        info,
    );

    Ok(())
}

fn radio_schema() -> Value {
    load_example_schema_or("rat_widget_radio", fallback_radio_schema)
}

fn fallback_radio_schema() -> Value {
    json!({
        "type": "rwRadio",
        "id": "runtime_mode_radio",
        "state": { "focused": true, "value": "schema" },
        "props": {
            "direction": "horizontal",
            "layout": "spaced",
            "default_value": "schema",
            "items": [
                { "value": "schema", "label": "Schema" },
                { "value": "events", "label": "Events" },
                { "value": "themes", "label": "Themes" }
            ],
            "true_str": { "content": "◉", "style": { "fg": "green", "bold": true } },
            "false_str": { "content": "○", "style": { "fg": "gray" } },
            "style": { "fg": "white" },
            "select_style": { "fg": "yellow", "bold": true },
            "focus_style": { "fg": "black", "bg": "cyan", "bold": true },
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget Radio ",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            }
        }
    })
}
