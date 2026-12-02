use anyhow::Result;
use ratatui::{
    DefaultTerminal, Frame,
    crossterm::event::{self, KeyCode},
    layout::{Constraint, Layout},
    widgets::{Block, Paragraph},
};
use serde_json::json;
use tetelestui::builders::fill::render_schema_fill;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    loop {
        terminal.draw(render)?;
        if let Some(key) = event::read()?.as_key_press_event() {
            if matches!(key.code, KeyCode::Char('q') | KeyCode::Esc) {
                break Ok(());
            }
        }
    }
}

fn render(frame: &mut Frame<'_>) {
    if let Err(err) = try_render(frame) {
        frame.render_widget(Paragraph::new(format!("{err:#}")), frame.area());
    }
}

fn try_render(frame: &mut Frame<'_>) -> Result<()> {
    let [help, top, mid, bottom] = frame.area().layout(&Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(5),
        Constraint::Length(5),
        Constraint::Fill(1),
    ]));

    frame.render_widget(Paragraph::new("Fill from schema. q/Esc quit."), help);

    render_schema_fill(
        frame,
        top,
        &json!({
            "type": "rFill",
            "props": { "symbol": "·", "style": { "fg": "dark_gray" } }
        }),
    )?;
    frame.render_widget(Block::bordered().title("background fill"), top);

    render_schema_fill(
        frame,
        mid,
        &json!({
            "type": "rFill",
            "props": {
                "calls": [
                    { "method": "new", "symbol": "#" },
                    { "method": "style", "style": { "fg": "cyan", "bold": true } }
                ]
            }
        }),
    )?;
    frame.render_widget(Block::bordered().title("calls[] fill"), mid);

    frame.render_widget(
        Paragraph::new("Fill is small: new(symbol) + style(style)."),
        bottom,
    );
    Ok(())
}
