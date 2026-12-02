use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_paragraph::{
    rat_widget_paragraph_col_offset, rat_widget_paragraph_line_offset,
    rat_widget_paragraph_state_from_value, render_schema_rat_widget_paragraph,
    schema_rat_widget_paragraph_line_height, schema_rat_widget_paragraph_line_width,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    paragraph_state: rat_widget::paragraph::ParagraphState,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = paragraph_schema();
    let mut app = App {
        paragraph_state: rat_widget_paragraph_state_from_value(&schema)?,
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app, &schema))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break Ok(()),
                    KeyCode::Down => {
                        let next = app.paragraph_state.line_offset().saturating_add(1);
                        app.paragraph_state.set_line_offset(next);
                    }
                    KeyCode::Up => {
                        let next = app.paragraph_state.line_offset().saturating_sub(1);
                        app.paragraph_state.set_line_offset(next);
                    }
                    KeyCode::Right => {
                        let next = app.paragraph_state.col_offset().saturating_add(2);
                        app.paragraph_state.set_col_offset(next);
                    }
                    KeyCode::Left => {
                        let next = app.paragraph_state.col_offset().saturating_sub(2);
                        app.paragraph_state.set_col_offset(next);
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
        Constraint::Length(3),
    ])
    .areas(frame.area());

    frame.render_widget(
        Paragraph::new("rat-widget Paragraph schema. Arrows scroll, q/Esc quit."),
        help,
    );
    render_schema_rat_widget_paragraph(frame, body, schema, &mut app.paragraph_state)?;
    frame.render_widget(
        Paragraph::new(format!(
            "line_offset: {} | col_offset: {} | line_width: {} | line_height@body: {}",
            rat_widget_paragraph_line_offset(&app.paragraph_state),
            rat_widget_paragraph_col_offset(&app.paragraph_state),
            schema_rat_widget_paragraph_line_width(schema)?,
            schema_rat_widget_paragraph_line_height(schema, body.width)?,
        )),
        info,
    );

    Ok(())
}

fn paragraph_schema() -> Value {
    load_example_schema_or("rat_widget_paragraph", fallback_paragraph_schema)
}

fn fallback_paragraph_schema() -> Value {
    json!({
        "type": "rwParagraph",
        "id": "scrolling_paragraph",
        "state": { "focused": true, "line_offset": 0, "col_offset": 0 },
        "props": {
            "text": {
                "lines": [
                    "Tetelestui drives real rat-widget widgets from JSON.",
                    "This paragraph is stateful and scroll-aware.",
                    "Use ↓ and ↑ to change line offset.",
                    "Use ← and → to change column offset.",
                    "",
                    "The builder reuses existing tetelestui text, block, style, wrap, and alignment schemas.",
                    "Long line: schema adapters should preserve crate APIs instead of replacing widget behavior."
                ]
            },
            "wrap": false,
            "alignment": "left",
            "style": { "fg": "white" },
            "focus_style": { "fg": "black", "bg": "cyan", "bold": true },
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget Paragraph ",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            }
        }
    })
}
