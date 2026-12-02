use color_eyre::Result;
use ratatui::{
    DefaultTerminal,
    crossterm::event::{self, Event, KeyCode, KeyEventKind},
    layout::{Constraint, Layout},
    style::{Style, Stylize},
    text::Line,
    widgets::{Block, Paragraph},
};
use serde_json::{Value, json};
use tetelestui::builders::span::{
    schema_span_from_value, schema_span_into_line_from_value, span_styled_graphemes_from_value,
    span_to_debug_json, span_width_from_value,
};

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
                break Ok(());
            }
        }
    }
}

fn draw(frame: &mut ratatui::Frame<'_>) {
    let area = frame.area();
    let rows = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Min(3),
    ])
    .split(area);

    let examples = span_examples();

    // Example 1: simple raw/styled direct props.
    let span = schema_span_from_value(&examples[0]).expect("span example 1 should build");
    frame.render_widget(
        Paragraph::new(Line::from(span)).block(Block::bordered().title("1. styled span schema")),
        rows[0],
    );

    // Example 2: ordered calls matching fluent API shape.
    let span = schema_span_from_value(&examples[1]).expect("span example 2 should build");
    frame.render_widget(
        Paragraph::new(Line::from(span)).block(Block::bordered().title("2. calls[] schema")),
        rows[1],
    );

    // Example 3: Span -> centered Line.
    let line = schema_span_into_line_from_value(&examples[2]).expect("span example 3 should build");
    frame.render_widget(
        Paragraph::new(line).block(Block::bordered().title("3. into_centered_line")),
        rows[2],
    );

    // Example 4: RGB + patched style.
    let span = schema_span_from_value(&examples[3]).expect("span example 4 should build");
    frame.render_widget(
        Paragraph::new(Line::from(span)).block(Block::bordered().title("4. RGB + patch_style")),
        rows[3],
    );

    // Small diagnostics proving width/debug/styled_graphemes adapters work.
    let width = span_width_from_value(&examples[1]).expect("width should work");
    let graphemes = span_styled_graphemes_from_value(&examples[1], Some(&json!({ "bg": "black" })))
        .expect("styled_graphemes should work");
    let debug = span_to_debug_json(&schema_span_from_value(&examples[1]).expect("debug span"));

    let diagnostics = vec![
        Line::from("Press q to quit".gray()),
        Line::from(format!("example 2 width: {width}")),
        Line::from(format!("example 2 styled graphemes: {}", graphemes.len())),
        Line::from(format!("example 2 debug json: {debug}")),
    ];

    frame.render_widget(
        Paragraph::new(diagnostics)
            .style(Style::default())
            .block(Block::bordered().title("Span adapter helpers")),
        rows[4],
    );
}

fn span_examples() -> Vec<Value> {
    vec![
        json!({
            "type": "rSpan",
            "props": {
                "constructor": "styled",
                "content": "Hello from Span schema",
                "style": {
                    "fg": "yellow",
                    "bold": true
                }
            }
        }),
        json!({
            "type": "rSpan",
            "props": {
                "constructor": "default",
                "calls": [
                    { "method": "content", "content": "calls[]: content -> style -> patch_style" },
                    { "method": "style", "style": { "fg": "cyan" } },
                    { "method": "patch_style", "style": { "italic": true, "underlined": true } }
                ]
            }
        }),
        json!({
            "type": "rSpan",
            "line_alignment": "center",
            "props": {
                "content": "This Span was converted with into_centered_line()",
                "style": {
                    "fg": "light_green",
                    "bold": true
                }
            }
        }),
        json!({
            "type": "rSpan",
            "props": {
                "content": "RGB foreground, indexed background, patched bold",
                "style": {
                    "fg": { "rgb": [222, 223, 227] },
                    "bg": { "indexed": 24 }
                },
                "patch_style": {
                    "bold": true
                }
            }
        }),
    ]
}
