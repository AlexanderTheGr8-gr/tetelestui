use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use rat_widget::clipper::handle_events as handle_clipper_events;
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_clipper::{
    clipper_offsets_to_json, rat_widget_clipper_state_from_value, render_schema_rat_widget_clipper,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    clipper_state: rat_widget::clipper::ClipperState<usize>,
    last_outcome: String,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = clipper_schema();
    let mut app = App {
        clipper_state: rat_widget_clipper_state_from_value(&schema)?,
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

        let outcome = handle_clipper_events(&mut app.clipper_state, true, &ev);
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
        Constraint::Length(8),
        Constraint::Fill(1),
    ])
    .areas(frame.area());

    frame.render_widget(
        Paragraph::new("rat-widget Clipper schema. Mouse wheel/Page keys scroll, q/Esc quit."),
        help,
    );
    render_schema_rat_widget_clipper(frame, body, schema, &mut app.clipper_state)?;
    frame.render_widget(
        Paragraph::new(format!(
            "offsets: {} | outcome: {}",
            clipper_offsets_to_json(&app.clipper_state),
            app.last_outcome,
        )),
        info,
    );

    Ok(())
}

fn clipper_schema() -> Value {
    load_example_schema_or("rat_widget_clipper", fallback_clipper_schema)
}

fn fallback_clipper_schema() -> Value {
    json!({
        "type": "rwClipper",
        "id": "settings_clipper",
        "state": {
            "focused": true,
            "vertical_offset": 0
        },
        "props": {
            "auto_label": true,
            "scroll": true,
            "style": { "fg": "white", "bg": "black" },
            "label_style": { "fg": "cyan" },
            "label_alignment": "left",
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget Clipper ",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            }
        },
        "children": [
            { "type": "rParagraph", "layout_key": 0, "label": "intro", "layout": { "x": 1, "y": 0, "width": 48, "height": 1 }, "props": { "text": "Visible child area is clipped and scrollable." } },
            { "type": "rwButton", "layout_key": 1, "label": "save", "layout": { "x": 1, "y": 2, "width": 20, "height": 3 }, "state": { "focused": true }, "props": { "label": "Save", "style": { "fg": "white" }, "focus_style": { "fg": "black", "bg": "green" } } },
            { "type": "rwCheckbox", "layout_key": 2, "label": "alpha", "layout": { "x": 1, "y": 6, "width": 24, "height": 1 }, "state": { "checked": true }, "props": { "text": "Enable alpha", "focus_style": { "fg": "black", "bg": "cyan" } } },
            { "type": "rwCheckbox", "layout_key": 3, "label": "beta", "layout": { "x": 1, "y": 9, "width": 24, "height": 1 }, "state": { "checked": false }, "props": { "text": "Enable beta", "focus_style": { "fg": "black", "bg": "cyan" } } },
            { "type": "rParagraph", "layout_key": 4, "label": "footer", "layout": { "x": 1, "y": 13, "width": 48, "height": 2 }, "props": { "text": "This paragraph lives below the initial viewport." } }
        ]
    })
}
