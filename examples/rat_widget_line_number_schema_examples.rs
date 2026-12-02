use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_line_number::{
    rat_widget_line_number_start, rat_widget_line_number_state_from_value,
    render_schema_rat_widget_line_number,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    cursor: usize,
    line_numbers: rat_widget::line_number::LineNumberState,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let mut app = App {
        cursor: 4,
        line_numbers: rat_widget_line_number_state_from_value(&line_number_schema(4))?,
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break Ok(()),
                    KeyCode::Up => app.cursor = app.cursor.saturating_sub(1),
                    KeyCode::Down => app.cursor = (app.cursor + 1).min(30),
                    _ => {}
                }
            }
        }
    }
}

fn render(frame: &mut Frame<'_>, app: &mut App) {
    if let Err(err) = try_render(frame, app) {
        frame.render_widget(Paragraph::new(format!("{err:#}")), frame.area());
    }
}

fn try_render(frame: &mut Frame<'_>, app: &mut App) -> Result<()> {
    let [help, body, info] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(12),
        Constraint::Fill(1),
    ])
    .areas(frame.area());

    let [numbers, text] =
        Layout::horizontal([Constraint::Length(8), Constraint::Fill(1)]).areas(body);
    let schema = line_number_schema(app.cursor);

    frame.render_widget(
        Paragraph::new("rat-widget LineNumbers schema. Up/Down moves cursor, q/Esc quit."),
        help,
    );
    render_schema_rat_widget_line_number(frame, numbers, &schema, &mut app.line_numbers)?;
    frame.render_widget(Paragraph::new(sample_text()), text);
    frame.render_widget(
        Paragraph::new(format!(
            "cursor: {} | rendered_start: {}",
            app.cursor,
            rat_widget_line_number_start(&app.line_numbers)
        )),
        info,
    );

    Ok(())
}

fn line_number_schema(cursor: usize) -> Value {
    let mut schema = load_example_schema_or("rat_widget_line_number", || {
        fallback_line_number_schema(cursor)
    });
    schema["props"]["cursor"] = json!(cursor);
    schema
}

fn fallback_line_number_schema(cursor: usize) -> Value {
    json!({
        "type": "rwLineNumber",
        "id": "demo_line_numbers",
        "props": {
            "start": 0,
            "end": 30,
            "cursor": cursor,
            "relative": false,
            "margin": [1, 1],
            "flag_width": 1,
            "flags": ["", "", "▶"],
            "style": { "fg": "dark_gray" },
            "cursor_style": { "fg": "yellow", "bold": true },
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " ln ",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            }
        }
    })
}

fn sample_text() -> &'static str {
    "fn main() {\n    let schema = json!(...);\n    render_schema_rat_widget_line_number(...);\n}\n\nLineNumbers tracks start/end/cursor.\nThe builder keeps rat-widget state intact.\nUse the arrow keys to move the highlighted row."
}
