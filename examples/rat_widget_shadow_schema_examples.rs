use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::{Block, Paragraph},
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_shadow::render_schema_rat_widget_shadow;
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = shadow_schema();

    loop {
        terminal.draw(|frame| render(frame, &schema))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press
                && matches!(key.code, KeyCode::Char('q') | KeyCode::Esc)
            {
                break Ok(());
            }
        }
    }
}

fn render(frame: &mut Frame<'_>, schema: &Value) {
    if let Err(err) = try_render(frame, schema) {
        frame.render_widget(Paragraph::new(format!("{err:#}")), frame.area());
    }
}

fn try_render(frame: &mut Frame<'_>, schema: &Value) -> Result<()> {
    let [help, body] =
        Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(frame.area());

    let [_, center, _] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(36),
        Constraint::Fill(1),
    ])
    .areas(body);

    let [_, card, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(7),
        Constraint::Fill(1),
    ])
    .areas(center);

    frame.render_widget(
        Paragraph::new("rat-widget Shadow schema. q/Esc quit."),
        help,
    );
    frame.render_widget(Block::bordered().title(" shadow target "), card);
    render_schema_rat_widget_shadow(frame, card, schema)?;

    Ok(())
}

fn shadow_schema() -> Value {
    load_example_schema_or("rat_widget_shadow", fallback_shadow_schema)
}

fn fallback_shadow_schema() -> Value {
    json!({
        "type": "rwShadow",
        "props": {
            "direction": "bottom_right",
            "style": { "bg": "dark_gray" }
        }
    })
}
