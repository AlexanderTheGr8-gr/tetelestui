use anyhow::Result;
use ratatui::{
    DefaultTerminal, Frame,
    crossterm::event::{self, KeyCode},
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    widgets::{Block, Paragraph},
};
use serde_json::json;
use tetelestui::builders::clear::render_schema_clear;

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
    let area = frame.area();
    let [help, body] = area.layout(&Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
    ]));
    frame.render_widget(
        Paragraph::new("Clear from schema: popup area is cleared before overdraw. q/Esc quit."),
        help,
    );

    frame.render_widget(
        Paragraph::new("Background text under the popup. Clear resets the popup rectangle before the block is drawn.\n\nLorem ipsum dolor sit amet. This text should not bleed through the popup." )
            .block(Block::bordered().title("Background")),
        body,
    );

    let popup = centered_rect(body, 50, 40);
    render_schema_clear(frame, popup, &json!({ "type": "rClear", "props": {} }))?;
    frame.render_widget(
        Paragraph::new(
            "I am drawn after schema Clear.\nThe background is removed under this area.",
        )
        .style(Style::default().fg(Color::White))
        .block(Block::bordered().title("Popup")),
        popup,
    );

    Ok(())
}

fn centered_rect(area: Rect, percent_x: u16, percent_y: u16) -> Rect {
    let vertical = Layout::vertical([
        Constraint::Percentage((100 - percent_y) / 2),
        Constraint::Percentage(percent_y),
        Constraint::Percentage((100 - percent_y) / 2),
    ])
    .split(area);

    let horizontal = Layout::horizontal([
        Constraint::Percentage((100 - percent_x) / 2),
        Constraint::Percentage(percent_x),
        Constraint::Percentage((100 - percent_x) / 2),
    ])
    .split(vertical[1]);

    horizontal[1]
}
