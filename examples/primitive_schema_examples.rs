use anyhow::Result;
use ratatui::{
    DefaultTerminal, Frame,
    crossterm::event::{self, Event, KeyCode, KeyEventKind},
    layout::{Constraint, Layout},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Block, Paragraph, Widget},
};
use serde_json::json;

use tetelestui::builders::{
    border_set::border_set_from_value, borders::borders_from_value, modifier::modifier_from_value,
    padding::padding_from_value,
};

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    loop {
        terminal.draw(render)?;

        if let Event::Key(key) = event::read()? {
            if key.kind == KeyEventKind::Press && key.code == KeyCode::Char('q') {
                break;
            }
        }
    }

    Ok(())
}

fn render(frame: &mut Frame) {
    let area = frame.area();
    let rows = Layout::vertical([
        Constraint::Length(5),
        Constraint::Length(5),
        Constraint::Length(5),
        Constraint::Min(5),
    ])
    .split(area);

    render_modifier_example(frame, rows[0]);
    render_borders_example(frame, rows[1]);
    render_padding_example(frame, rows[2]);
    render_border_set_example(frame, rows[3]);
}

fn render_modifier_example(frame: &mut Frame, area: ratatui::layout::Rect) {
    let modifier_schema = json!(["bold", "italic", "underlined"]);
    let modifier = modifier_from_value(&modifier_schema).expect("valid modifier schema");

    let line = Line::from(vec![
        Span::raw("Modifier schema: "),
        Span::styled(
            "[\"bold\", \"italic\", \"underlined\"]",
            Style::default().fg(Color::Yellow).add_modifier(modifier),
        ),
    ]);

    let block = Block::bordered().title("Modifier");
    let inner = block.inner(area);
    block.render(area, frame.buffer_mut());
    Paragraph::new(line).render(inner, frame.buffer_mut());
}

fn render_borders_example(frame: &mut Frame, area: ratatui::layout::Rect) {
    let borders_schema = json!({
        "top": true,
        "left": true,
        "right": true,
        "bottom": false
    });
    let borders = borders_from_value(&borders_schema).expect("valid borders schema");

    let block = Block::new()
        .title("Borders: top + left + right")
        .borders(borders)
        .border_style(Style::default().fg(Color::Cyan));

    let inner = block.inner(area);
    block.render(area, frame.buffer_mut());
    Paragraph::new("This block intentionally has no bottom border.")
        .render(inner, frame.buffer_mut());
}

fn render_padding_example(frame: &mut Frame, area: ratatui::layout::Rect) {
    let padding_schema = json!({
        "left": 4,
        "right": 2,
        "top": 1,
        "bottom": 0
    });
    let padding = padding_from_value(&padding_schema).expect("valid padding schema");

    let block = Block::bordered()
        .title("Padding")
        .padding(padding)
        .border_style(Style::default().fg(Color::Green));

    let inner = block.inner(area);
    block.render(area, frame.buffer_mut());
    Paragraph::new("The text starts after schema-defined padding.")
        .render(inner, frame.buffer_mut());
}

fn render_border_set_example(frame: &mut Frame, area: ratatui::layout::Rect) {
    let custom_set_schema = json!({
        "top_left": "╔",
        "top_right": "╗",
        "bottom_left": "╚",
        "bottom_right": "╝",
        "vertical_left": "║",
        "vertical_right": "║",
        "horizontal_top": "═",
        "horizontal_bottom": "═"
    });
    let border_set = border_set_from_value(&custom_set_schema).expect("valid border set schema");

    let block = Block::bordered()
        .title("border::Set")
        .border_set(border_set)
        .border_style(Style::default().fg(Color::Magenta));

    let inner = block.inner(area);
    block.render(area, frame.buffer_mut());
    Paragraph::new("Custom border glyphs came from JSON.").render(inner, frame.buffer_mut());
}
