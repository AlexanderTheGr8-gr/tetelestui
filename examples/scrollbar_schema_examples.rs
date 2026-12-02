use anyhow::Result;
use ratatui::{
    Frame,
    crossterm::event::{self, Event, KeyCode, KeyEventKind},
    layout::{Constraint, Layout, Margin},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
};
use serde_json::json;

use tetelestui::builders::scrollbar::{scrollbar_from_schema, scrollbar_state_from_value};

fn main() -> Result<()> {
    let mut terminal = ratatui::init();
    let result = run(&mut terminal);
    ratatui::restore();
    result
}

fn run(terminal: &mut ratatui::DefaultTerminal) -> Result<()> {
    let mut vertical_pos: usize = 0;
    let mut horizontal_pos: usize = 0;

    loop {
        terminal.draw(|frame| {
            if let Err(err) = render(frame, vertical_pos, horizontal_pos) {
                frame.render_widget(
                    ratatui::widgets::Paragraph::new(format!("{err:#}")),
                    frame.area(),
                );
            }
        })?;

        if let Event::Key(key) = event::read()? {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break Ok(()),
                    KeyCode::Down | KeyCode::Char('j') => {
                        vertical_pos = vertical_pos.saturating_add(1).min(100)
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        vertical_pos = vertical_pos.saturating_sub(1)
                    }
                    KeyCode::Right | KeyCode::Char('l') => {
                        horizontal_pos = horizontal_pos.saturating_add(1).min(100)
                    }
                    KeyCode::Left | KeyCode::Char('h') => {
                        horizontal_pos = horizontal_pos.saturating_sub(1)
                    }
                    _ => {}
                }
            }
        }
    }
}

fn render(frame: &mut Frame, vertical_pos: usize, horizontal_pos: usize) -> Result<()> {
    let layout = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)])
        .spacing(1)
        .split(frame.area());
    let title_area = layout[0];
    let main_area = layout[1];

    let title = Line::from(vec![
        Span::raw("Scrollbar schema builder"),
        Span::raw("  |  arrows/hjkl scroll  |  q quit"),
    ]);
    frame.render_widget(title, title_area);

    let lines: Vec<Line<'static>> = (0..100)
        .map(|i| {
            Line::from(format!(
                "Item {i:03}: this is a long line so horizontal scroll also means something."
            ))
        })
        .collect();

    let paragraph = Paragraph::new(lines)
        .block(Block::new().borders(Borders::RIGHT | Borders::BOTTOM))
        .scroll((vertical_pos as u16, horizontal_pos as u16));
    frame.render_widget(paragraph, main_area);

    let vertical_schema = json!({
        "type": "rScrollbar",
        "props": {
            "orientation": "vertical_right",
            "begin_symbol": "↑",
            "end_symbol": "↓",
            "thumb_style": { "fg": "yellow", "bold": true },
            "track_style": { "fg": "dark_gray" }
        }
    });

    let horizontal_schema = json!({
        "type": "rScrollbar",
        "props": {
            "orientation": "horizontal_bottom",
            "begin_symbol": "←",
            "end_symbol": "→",
            "thumb_style": { "fg": "cyan", "bold": true },
            "track_style": { "fg": "dark_gray" }
        }
    });

    let mut vertical_state = scrollbar_state_from_value(&json!({
        "content_length": 100,
        "position": vertical_pos,
        "viewport_content_length": main_area.height.saturating_sub(1) as usize
    }))?;

    let mut horizontal_state = scrollbar_state_from_value(&json!({
        "content_length": 100,
        "position": horizontal_pos,
        "viewport_content_length": main_area.width.saturating_sub(1) as usize
    }))?;

    let vertical = scrollbar_from_schema(&vertical_schema)?;
    let horizontal = scrollbar_from_schema(&horizontal_schema)?;

    frame.render_stateful_widget(
        vertical,
        main_area.inner(Margin {
            vertical: 1,
            horizontal: 0,
        }),
        &mut vertical_state,
    );
    frame.render_stateful_widget(
        horizontal,
        main_area.inner(Margin {
            vertical: 0,
            horizontal: 1,
        }),
        &mut horizontal_state,
    );

    Ok(())
}
