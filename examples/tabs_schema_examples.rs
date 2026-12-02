use anyhow::Result;
use ratatui::{
    DefaultTerminal,
    crossterm::event::{self, Event, KeyCode, KeyEventKind},
    layout::{Constraint, Layout},
    widgets::{Block, Paragraph},
};
use serde_json::{Value, json};
use tetelestui::builders::tabs::schema_tabs_from_value;

fn main() -> Result<()> {
    let mut terminal = ratatui::init();
    let result = run(&mut terminal);
    ratatui::restore();
    result
}

fn run(terminal: &mut DefaultTerminal) -> Result<()> {
    let mut selected = 0usize;
    let base_tabs_schema = json!({
        "type": "rTabs",
        "props": {
            "titles": [
                { "spans": [
                    { "content": "Home", "style": { "fg": "light_green", "bold": true } }
                ]},
                { "spans": [
                    { "content": "Logs", "style": { "fg": "cyan" } }
                ]},
                { "spans": [
                    { "content": "Settings", "style": { "fg": "yellow" } }
                ]}
            ],
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " Tabs schema builder ",
                    "title_alignment": "center",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            },
            "style": { "fg": "gray" },
            "highlight_style": { "fg": "black", "bg": "yellow", "bold": true },
            "divider": { "content": " • ", "style": { "fg": "dark_gray" } },
            "padding": { "left": " ", "right": " " }
        }
    });

    let calls_tabs_schema = json!({
        "type": "rTabs",
        "props": {
            "calls": [
                {
                    "method": "titles",
                    "titles": ["calls[]", "method", "schema", "works"]
                },
                { "method": "select", "index": 2 },
                { "method": "style", "style": { "fg": "white" } },
                { "method": "highlight_style", "style": { "fg": "black", "bg": "light_green", "bold": true } },
                { "method": "divider", "value": " | " },
                { "method": "padding", "left": "<", "right": ">" }
            ]
        }
    });

    loop {
        terminal.draw(|frame| {
            let area = frame.area();
            let chunks = Layout::vertical([
                Constraint::Length(5),
                Constraint::Length(1),
                Constraint::Length(1),
                Constraint::Min(3),
            ])
            .split(area);

            let mut schema: Value = base_tabs_schema.clone();
            schema["props"]["select"] = json!(selected);

            let tabs = schema_tabs_from_value(&schema).expect("valid Tabs schema");
            frame.render_widget(tabs, chunks[0]);

            let method_tabs =
                schema_tabs_from_value(&calls_tabs_schema).expect("valid calls[] Tabs schema");
            frame.render_widget(method_tabs, chunks[1]);

            frame.render_widget(
                Paragraph::new("←/→ changes the selected tab from schema. q quits."),
                chunks[2],
            );

            let body = match selected {
                0 => "Home body. The selected index is written into schema before rendering.",
                1 => "Logs body. Titles are schema Lines, and the divider is a schema Span.",
                _ => "Settings body. Block, Style, Line, and Span builders are reused.",
            };
            frame.render_widget(Paragraph::new(body).block(Block::bordered()), chunks[3]);
        })?;

        if let Event::Key(key) = event::read()? {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') => break,
                    KeyCode::Right => selected = (selected + 1) % 3,
                    KeyCode::Left => selected = if selected == 0 { 2 } else { selected - 1 },
                    _ => {}
                }
            }
        }
    }

    Ok(())
}
