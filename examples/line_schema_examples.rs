use color_eyre::Result;
use ratatui::{
    DefaultTerminal, Frame,
    crossterm::event::{self, Event, KeyCode, KeyEventKind},
    layout::{Constraint, Layout},
    style::Stylize,
    text::Line,
    widgets::{Block, Borders, Paragraph},
};
use serde_json::json;
use tetelestui::builders::line::{render_schema_line, schema_line_to_string, schema_line_width};

fn main() -> Result<()> {
    color_eyre::install()?;

    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    loop {
        terminal.draw(draw)?;

        if let Event::Key(key) = event::read()? {
            if key.kind == KeyEventKind::Press && key.code == KeyCode::Char('q') {
                break;
            }
        }
    }

    Ok(())
}

fn draw(frame: &mut Frame<'_>) {
    let outer = Block::default()
        .title("Line schema examples — press q to quit")
        .borders(Borders::ALL);
    let inner = outer.inner(frame.area());
    frame.render_widget(outer, frame.area());

    let rows = Layout::vertical([
        Constraint::Length(2),
        Constraint::Length(2),
        Constraint::Length(2),
        Constraint::Length(2),
        Constraint::Length(3),
        Constraint::Min(0),
    ])
    .split(inner);

    let simple = json!({
        "type": "rLine",
        "props": {
            "text": "1. raw/styled Line, centered",
            "style": { "fg": "yellow", "bold": true },
            "alignment": "center"
        }
    });

    let spans = json!({
        "type": "rLine",
        "props": {
            "spans": [
                { "content": "2. spans: ", "style": { "fg": "white" } },
                { "content": "red", "style": { "fg": "red", "bold": true } },
                " + ",
                { "content": "cyan italic", "style": { "fg": "cyan", "italic": true } }
            ],
            "alignment": "left"
        }
    });

    let calls = json!({
        "type": "rLine",
        "props": {
            "calls": [
                { "method": "raw", "content": "3. explicit calls: raw → patch_style → push_span → right_aligned" },
                { "method": "patch_style", "style": { "fg": "green" } },
                { "method": "push_span", "span": { "content": " ✓", "style": { "fg": "light_green", "bold": true } } },
                { "method": "right_aligned" }
            ]
        }
    });

    let reset = json!({
        "type": "rLine",
        "props": {
            "calls": [
                { "method": "styled", "content": "4. styled, then reset_style", "style": { "fg": "magenta", "bg": "black", "bold": true } },
                { "method": "reset_style" },
                { "method": "centered" }
            ]
        }
    });

    let rgb = json!({
        "type": "rLine",
        "props": {
            "text": "5. RGB + underline color + width helper",
            "style": {
                "fg": { "rgb": [222, 223, 227] },
                "underline_color": "cyan",
                "underlined": true
            }
        }
    });

    render_schema_line(frame, rows[0], &simple).expect("simple Line schema failed");
    render_schema_line(frame, rows[1], &spans).expect("spans Line schema failed");
    render_schema_line(frame, rows[2], &calls).expect("calls Line schema failed");
    render_schema_line(frame, rows[3], &reset).expect("reset Line schema failed");
    render_schema_line(frame, rows[4], &rgb).expect("rgb Line schema failed");

    let width = schema_line_width(&rgb).expect("width failed");
    let plain = schema_line_to_string(&spans).expect("to_string failed");
    let info = Paragraph::new(vec![
        Line::from(format!("schema_line_width(example 5) = {width}")),
        Line::from(format!("schema_line_to_string(example 2) = {plain}")),
        Line::from("This is a real Ratatui terminal loop, not println output.".dim()),
    ]);
    frame.render_widget(info, rows[5]);
}
