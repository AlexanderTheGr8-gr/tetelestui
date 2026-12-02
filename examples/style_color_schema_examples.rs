use anyhow::Result;
use ratatui::{
    DefaultTerminal, Frame,
    crossterm::event::{self, Event, KeyCode, KeyEventKind},
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Block, Paragraph, Widget},
};
use serde_json::json;

use tetelestui::builders::{
    color::{color_from_value, color_to_value},
    style::{style_from_value, style_to_value},
};

fn main() -> Result<()> {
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
                return Ok(());
            }
        }
    }
}

fn draw(frame: &mut Frame) {
    let area = frame.area();
    let chunks = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(7),
        Constraint::Length(8),
        Constraint::Min(0),
    ])
    .split(area);

    render_header(frame, chunks[0]);
    render_color_examples(frame, chunks[1]);
    render_style_examples(frame, chunks[2]);
    render_round_trip(frame, chunks[3]);
}

fn render_header(frame: &mut Frame, area: Rect) {
    let block = Block::bordered()
        .title(" tetelestui Style + Color schema example ")
        .border_style(Color::Cyan);
    Paragraph::new("This is a real Ratatui app. Press q to quit.")
        .block(block)
        .render(area, frame.buffer_mut());
}

fn render_color_examples(frame: &mut Frame, area: Rect) {
    let schemas = [
        json!("red"),
        json!({ "name": "light_blue" }),
        json!({ "rgb": [255, 128, 64] }),
        json!({ "hex": "#44cc88" }),
        json!({ "indexed": 201 }),
        json!({ "calls": [ { "method": "from_str", "value": "yellow" } ] }),
    ];

    let mut lines = Vec::new();
    lines.push(Line::from("Color builder forms:"));

    for schema in schemas {
        match color_from_value(&schema) {
            Ok(color) => lines.push(Line::from(vec![
                Span::raw(format!("{:34} => ", schema)),
                Span::styled("sample", Style::new().fg(color)),
            ])),
            Err(err) => lines.push(Line::from(format!("{schema} => ERROR: {err}"))),
        }
    }

    Paragraph::new(lines)
        .block(Block::bordered().title(" Color "))
        .render(area, frame.buffer_mut());
}

fn render_style_examples(frame: &mut Frame, area: Rect) {
    let schemas = [
        json!({ "fg": "cyan", "bold": true }),
        json!({ "fg": { "rgb": [255, 180, 0] }, "italic": true }),
        json!({ "bg": "blue", "fg": "white", "reversed": false }),
        json!({ "underline_color": "yellow", "underlined": true }),
        json!({ "add_modifier": ["bold", "italic"], "fg": "light_green" }),
        json!({ "calls": [
            { "method": "fg", "color": "magenta" },
            { "method": "bg", "color": { "indexed": 236 } },
            { "method": "bold" }
        ]}),
    ];

    let mut lines = Vec::new();
    lines.push(Line::from("Style builder forms:"));

    for schema in schemas {
        match style_from_value(&schema) {
            Ok(style) => lines.push(Line::from(vec![
                Span::raw(format!("{:52} => ", schema)),
                Span::styled("styled sample", style),
            ])),
            Err(err) => lines.push(Line::from(format!("{schema} => ERROR: {err}"))),
        }
    }

    Paragraph::new(lines)
        .block(Block::bordered().title(" Style "))
        .render(area, frame.buffer_mut());
}

fn render_round_trip(frame: &mut Frame, area: Rect) {
    let style_schema = json!({
        "fg": { "hex": "#00ffff" },
        "bg": { "indexed": 235 },
        "bold": true,
        "underlined": true,
        "underline_color": "yellow"
    });

    let color_schema = json!({ "rgb": { "r": 180, "g": 120, "b": 255 } });

    let style = style_from_value(&style_schema).unwrap_or_default();
    let color = color_from_value(&color_schema).unwrap_or(Color::Reset);

    let lines = vec![
        Line::from("Round-trip helpers:"),
        Line::from(format!("input style schema: {style_schema}")),
        Line::from(format!("style_to_value(...): {}", style_to_value(style))),
        Line::from(format!("input color schema: {color_schema}")),
        Line::from(format!("color_to_value(...): {}", color_to_value(color))),
        Line::from(vec![
            Span::raw("rendered: "),
            Span::styled("style sample", style),
            Span::raw("  "),
            Span::styled("color sample", Style::new().fg(color)),
        ]),
    ];

    Paragraph::new(lines)
        .block(Block::bordered().title(" Conversion helpers "))
        .render(area, frame.buffer_mut());
}
