use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_toolbar::{
    rat_widget_toolbar_state_from_value, render_schema_rat_widget_toolbar,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    toolbar_state: rat_widget::toolbar::ToolbarState,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = toolbar_schema();
    let mut app = App {
        toolbar_state: rat_widget_toolbar_state_from_value(&schema)?,
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app, &schema))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break Ok(()),
                    _ => {}
                }
            }
        }
    }
}

fn render(frame: &mut Frame<'_>, app: &mut App, schema: &Value) {
    if let Err(err) = try_render(frame, app, schema) {
        frame.render_widget(Paragraph::new(format!("{err:#}")), frame.area());
    }
}

fn try_render(frame: &mut Frame<'_>, app: &mut App, schema: &Value) -> Result<()> {
    let [help, toolbar, info] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(3),
        Constraint::Fill(1),
    ])
    .areas(frame.area());

    frame.render_widget(
        Paragraph::new("rat-widget Toolbar schema. q/Esc quit."),
        help,
    );
    render_schema_rat_widget_toolbar(frame, toolbar, schema, &mut app.toolbar_state)?;
    frame.render_widget(
        Paragraph::new("Toolbar is built from schema tools: button, checkbox, choice, text."),
        info,
    );

    Ok(())
}

fn toolbar_schema() -> Value {
    load_example_schema_or("rat_widget_toolbar", fallback_toolbar_schema)
}

fn fallback_toolbar_schema() -> Value {
    json!({
        "type": "rwToolbar",
        "id": "main_toolbar",
        "state": { "focused": true },
        "props": {
            "spacing": 1,
            "style": { "fg": "white", "bg": "black" },
            "key_style": { "fg": "yellow", "bold": true },
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget Toolbar ",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            },
            "tools": [
                { "type": "collapsed_buttons", "text": "More" },
                { "type": "button", "key": "F1", "text": "Help", "collapsible": true },
                { "type": "button", "key": "F2", "text": "Save", "collapsible": true },
                { "type": "checkbox", "key": "A", "text": "Auto", "checked": true },
                { "type": "choice", "key": "M", "items": ["Dev", "Ops", "Prod"], "selected": 1 },
                { "type": "text", "text": { "spans": [{ "content": " status: ready", "style": { "fg": "green" } }] } }
            ]
        }
    })
}
