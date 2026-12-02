use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use rat_widget::textarea::handle_events as handle_textarea_events;
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_textarea::{
    rat_widget_textarea_state_from_value, render_schema_rat_widget_textarea,
    schema_rat_widget_textarea_height, schema_rat_widget_textarea_width,
    set_textarea_value_from_json, textarea_state_to_json,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    textarea_state: rat_widget::textarea::TextAreaState,
    last_outcome: String,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = textarea_schema();
    let mut app = App {
        textarea_state: rat_widget_textarea_state_from_value(&schema)?,
        last_outcome: "none".to_string(),
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app, &schema))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Esc => break Ok(()),
                    KeyCode::Char('1') => set_textarea_value_from_json(
                        &mut app.textarea_state,
                        &json!("First line\nSecond line\nThird line"),
                    )?,
                    KeyCode::Char('0') => {
                        app.textarea_state.clear();
                    }
                    _ => {}
                };
            }
        }

        let outcome = handle_textarea_events(&mut app.textarea_state, true, &ev);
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
        Constraint::Fill(1),
        Constraint::Length(4),
    ])
    .areas(frame.area());

    frame.render_widget(
        Paragraph::new("rat-widget TextArea schema. Type/edit, 1 set, 0 clear, Esc quit."),
        help,
    );
    render_schema_rat_widget_textarea(frame, body, schema, &mut app.textarea_state)?;
    frame.render_widget(
        Paragraph::new(format!(
            "state: {}\nwidth: {} | height: {} | outcome: {}",
            textarea_state_to_json(&app.textarea_state),
            schema_rat_widget_textarea_width(schema)?,
            schema_rat_widget_textarea_height(schema)?,
            app.last_outcome,
        )),
        info,
    );

    Ok(())
}

fn textarea_schema() -> Value {
    load_example_schema_or("rat_widget_textarea", fallback_textarea_schema)
}

fn fallback_textarea_schema() -> Value {
    json!({
        "type": "rwTextArea",
        "id": "notes_area",
        "focused": true,
        "state": {
            "value": "edit me\nwith multiple lines",
            "text_wrap": { "mode": "word", "width": 8 },
            "tab_width": 4,
            "expand_tabs": true,
            "auto_indent": true,
            "auto_quote": true
        },
        "props": {
            "style": { "fg": "white", "bg": "black" },
            "focus_style": { "fg": "black", "bg": "cyan", "bold": true },
            "select_style": { "fg": "black", "bg": "yellow" },
            "cursor_style": { "fg": "black", "bg": "white" },
            "text_wrap": { "mode": "word", "width": 8 },
            "vscroll": true,
            "hscroll": true,
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget TextArea ",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            }
        }
    })
}
