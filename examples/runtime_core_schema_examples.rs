use std::{fs, path::Path};

use anyhow::Result;
use ratatui::{
    DefaultTerminal, Frame,
    crossterm::event::{self, Event, KeyCode, KeyModifiers},
    text::Text,
    widgets::{Block, Borders, Paragraph, Wrap},
};
use serde_json::{Value, json};
use tetelestui::runtime::{RuntimeCore, RuntimeEvent};

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let mut runtime = RuntimeCore::new(load_schema())?;

    loop {
        terminal.draw(|frame| render(frame, &runtime))?;

        if let Event::Key(key) = event::read()? {
            match key.code {
                KeyCode::Char('q') => break Ok(()),
                KeyCode::Tab => {
                    runtime.dispatch_event(RuntimeEvent::key("tab"));
                }
                KeyCode::BackTab => {
                    runtime.dispatch_event(RuntimeEvent::key_with_modifiers("tab", ["shift"]));
                }
                KeyCode::Esc => {
                    runtime.dispatch_event(RuntimeEvent::key("esc"));
                }
                KeyCode::Enter => {
                    runtime.dispatch_event(RuntimeEvent::key("enter"));
                }
                KeyCode::Char(ch) if key.modifiers.contains(KeyModifiers::SHIFT) => {
                    runtime.dispatch_event(RuntimeEvent::key_with_modifiers(
                        ch.to_string(),
                        ["shift"],
                    ));
                }
                KeyCode::Char(ch) => {
                    runtime.dispatch_event(RuntimeEvent::key(ch.to_string()));
                }
                _ => {}
            }
        }
    }
}

fn render(frame: &mut Frame<'_>, runtime: &RuntimeCore) {
    let text = format!(
        "runtime core example\n\nTab / Shift-Tab: move focus\nEnter: submit semantic route\nEsc: close top closeable layer\nq: quit\n\nfocused: {:?}\nvisible layers: {:?}\nids unique: {}\n\n{}",
        runtime.focus.current().map(|id| id.as_str()),
        runtime
            .layers
            .visible_layers()
            .into_iter()
            .map(|layer| layer.id.as_str())
            .collect::<Vec<_>>(),
        runtime.ids.is_unique(),
        serde_json::to_string_pretty(&runtime.snapshot()).unwrap_or_else(|err| err.to_string())
    );

    frame.render_widget(
        Paragraph::new(Text::from(text))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Runtime core "),
            )
            .wrap(Wrap { trim: false }),
        frame.area(),
    );
}

fn load_schema() -> Value {
    let path = Path::new("examples/json/runtime_core_schema.json");
    fs::read_to_string(path)
        .ok()
        .and_then(|content| serde_json::from_str(&content).ok())
        .unwrap_or_else(fallback_schema)
}

fn fallback_schema() -> Value {
    json!({
        "id": "app",
        "focus": { "initial": "name_input" },
        "layers": [
            { "id": "body", "root": "main" },
            { "id": "popup", "root": "help_popup" }
        ],
        "children": [
            {
                "type": "rLayout",
                "id": "main",
                "props": { "direction": "vertical" },
                "children": [
                    { "type": "rwTextInput", "id": "name_input", "focus": { "enabled": true, "order": 10 } },
                    { "type": "rwTextInput", "id": "email_input", "focus": { "enabled": true, "order": 20 } },
                    { "type": "rwButton", "id": "submit_button", "focus": { "enabled": true, "order": 30 } }
                ]
            },
            { "type": "rwPopup", "id": "help_popup", "focus": { "enabled": true, "order": 1 } }
        ]
    })
}
