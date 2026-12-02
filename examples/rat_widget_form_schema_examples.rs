use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use rat_widget::form::handle_events as handle_form_events;
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_form::{
    form_page_to_json, rat_widget_form_state_from_value, render_schema_rat_widget_form,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    form_state: rat_widget::form::FormState<usize>,
    last_outcome: String,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = form_schema();
    let mut app = App {
        form_state: rat_widget_form_state_from_value(&schema)?,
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

        let outcome = handle_form_events(&mut app.form_state, true, &ev);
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
        Constraint::Length(12),
        Constraint::Fill(1),
    ])
    .areas(frame.area());

    frame.render_widget(
        Paragraph::new("rat-widget Form schema. Alt-PageUp/Alt-PageDown changes page, q/Esc quit."),
        help,
    );
    render_schema_rat_widget_form(frame, body, schema, &mut app.form_state)?;
    frame.render_widget(
        Paragraph::new(format!(
            "page: {} | outcome: {}",
            form_page_to_json(&app.form_state),
            app.last_outcome,
        )),
        info,
    );

    Ok(())
}

fn form_schema() -> Value {
    load_example_schema_or("rat_widget_form", fallback_form_schema)
}

fn fallback_form_schema() -> Value {
    json!({
        "type": "rwForm",
        "id": "profile_form",
        "state": {
            "focused": true,
            "page": 0
        },
        "props": {
            "show_navigation": true,
            "auto_label": true,
            "style": { "fg": "white", "bg": "black" },
            "nav_style": { "fg": "yellow" },
            "nav_hover_style": { "fg": "black", "bg": "yellow", "bold": true },
            "title_style": { "fg": "cyan", "bold": true },
            "label_style": { "fg": "cyan" },
            "label_alignment": "right",
            "next_page_mark": "Next",
            "prev_page_mark": "Prev",
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget Form ",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            },
            "layout": {
                "page_size": { "width": 64, "height": 6 },
                "page_count": 2,
                "widgets": [
                    {
                        "key": 0,
                        "label": "Name",
                        "label_area": { "x": 1, "y": 1, "width": 12, "height": 1 },
                        "rect": { "x": 15, "y": 1, "width": 30, "height": 1 }
                    },
                    {
                        "key": 1,
                        "label": "Mail",
                        "label_area": { "x": 1, "y": 3, "width": 12, "height": 1 },
                        "rect": { "x": 15, "y": 3, "width": 30, "height": 1 }
                    },
                    {
                        "key": 2,
                        "label": "Save",
                        "label_area": { "x": 1, "y": 5, "width": 12, "height": 1 },
                        "rect": { "x": 15, "y": 5, "width": 16, "height": 3 }
                    },
                    {
                        "key": 3,
                        "label": "Notes",
                        "label_area": { "x": 1, "y": 8, "width": 12, "height": 1 },
                        "rect": { "x": 15, "y": 8, "width": 40, "height": 3 }
                    }
                ]
            }
        },
        "children": [
            {
                "type": "rParagraph",
                "layout_key": 0,
                "props": { "text": "Alex" }
            },
            {
                "type": "rwCheckbox",
                "layout_key": 1,
                "state": { "checked": true },
                "props": {
                    "text": "receive updates",
                    "checked": true,
                    "focus_style": { "fg": "black", "bg": "cyan" }
                }
            },
            {
                "type": "rwButton",
                "layout_key": 2,
                "props": {
                    "label": "Save",
                    "alignment": "center",
                    "focus_style": { "fg": "black", "bg": "green", "bold": true }
                }
            },
            {
                "type": "rwParagraph",
                "layout_key": 3,
                "props": {
                    "text": "Second page content rendered through FormBuffer.",
                    "wrap": true,
                    "focus_style": { "fg": "black", "bg": "cyan" }
                }
            }
        ]
    })
}
