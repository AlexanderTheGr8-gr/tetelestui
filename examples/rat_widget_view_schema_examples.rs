use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_view::{
    rat_widget_view_state_from_value, render_schema_rat_widget_view, view_offsets_to_json,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    view_state: rat_widget::view::ViewState,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = view_schema();
    let mut app = App {
        view_state: rat_widget_view_state_from_value(&schema)?,
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app, &schema))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break Ok(()),
                    KeyCode::Down | KeyCode::Char('j') => {
                        let offset = app.view_state.vertical_offset().saturating_add(1);
                        app.view_state.set_vertical_offset(offset);
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        let offset = app.view_state.vertical_offset().saturating_sub(1);
                        app.view_state.set_vertical_offset(offset);
                    }
                    KeyCode::Right | KeyCode::Char('l') => {
                        let offset = app.view_state.horizontal_offset().saturating_add(2);
                        app.view_state.set_horizontal_offset(offset);
                    }
                    KeyCode::Left | KeyCode::Char('h') => {
                        let offset = app.view_state.horizontal_offset().saturating_sub(2);
                        app.view_state.set_horizontal_offset(offset);
                    }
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
    let [help, body, info] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(2),
    ])
    .areas(frame.area());

    frame.render_widget(
        Paragraph::new("rat-widget View schema. arrows/hjkl scroll, q/Esc quit."),
        help,
    );
    render_schema_rat_widget_view(frame, body, schema, &mut app.view_state)?;
    frame.render_widget(
        Paragraph::new(format!(
            "offsets: {}",
            view_offsets_to_json(&app.view_state)
        )),
        info,
    );

    Ok(())
}

fn view_schema() -> Value {
    load_example_schema_or("rat_widget_view", fallback_view_schema)
}

fn fallback_view_schema() -> Value {
    json!({
        "type": "rwView",
        "state": { "focused": true },
        "props": {
            "view_size": { "width": 96, "height": 28 },
            "scroll": true,
            "style": { "fg": "white", "bg": "black" },
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget View ",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            }
        },
        "children": [
            { "type": "rParagraph", "layout": { "x": 1, "y": 1, "width": 70, "height": 2 }, "props": { "text": "This content is rendered into a View buffer from schema." } },
            { "type": "rwButton", "id": "view_button", "layout": { "x": 1, "y": 4, "width": 18, "height": 3 }, "state": { "focused": true }, "props": { "text": "Schema Button", "block": { "constructor": "bordered" } } },
            { "type": "rwCheckbox", "id": "view_checkbox", "layout": { "x": 1, "y": 8, "width": 22, "height": 1 }, "state": { "checked": true }, "props": { "text": "Schema Checkbox", "checked": true } },
            { "type": "rParagraph", "layout": { "x": 1, "y": 12, "width": 84, "height": 1 }, "props": { "text": "Line 12: scroll down to reveal more view content." } },
            { "type": "rParagraph", "layout": { "x": 1, "y": 16, "width": 84, "height": 1 }, "props": { "text": "Line 16: horizontal scrolling is visible on wider content." } },
            { "type": "rParagraph", "layout": { "x": 1, "y": 22, "width": 90, "height": 1 }, "props": { "text": "Line 22: final schema-rendered paragraph inside the rat-widget View." } }
        ]
    })
}
