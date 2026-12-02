use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_hover::{
    rat_widget_hover_state_from_value, render_schema_rat_widget_hover,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    hover_state: rat_widget::hover::HoverState,
    show_hover: bool,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = hover_schema();
    let mut app = App {
        hover_state: rat_widget_hover_state_from_value(&schema)?,
        show_hover: true,
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app, &schema))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break Ok(()),
                    KeyCode::Char('h') => app.show_hover = !app.show_hover,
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
    let [help, body] =
        Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(frame.area());

    frame.render_widget(
        Paragraph::new("rat-widget Hover schema. h toggles overlay, q/Esc quit."),
        help,
    );
    frame.render_widget(
        Paragraph::new(
            "Base buffer text. The hover overlay is rendered from HoverState's internal buffer.",
        ),
        body,
    );

    if app.show_hover {
        render_schema_rat_widget_hover(frame, frame.area(), schema, &mut app.hover_state)?;
    }

    Ok(())
}

fn hover_schema() -> Value {
    load_example_schema_or("rat_widget_hover", fallback_hover_schema)
}

fn fallback_hover_schema() -> Value {
    json!({
        "type": "rwHover",
        "props": {
            "area": { "x": 8, "y": 4, "width": 52, "height": 7 }
        },
        "children": [
            {
                "type": "rBlock",
                "layout": { "x": 0, "y": 0, "width": 52, "height": 7 },
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget Hover ",
                    "border_type": "rounded",
                    "border_style": { "fg": "yellow" },
                    "style": { "fg": "white", "bg": "black" }
                }
            },
            {
                "type": "rParagraph",
                "layout": { "x": 2, "y": 2, "width": 48, "height": 3 },
                "props": {
                    "text": "This popup is a schema-rendered hover buffer.",
                    "style": { "fg": "cyan", "bg": "black" },
                    "wrap": true
                }
            }
        ]
    })
}
