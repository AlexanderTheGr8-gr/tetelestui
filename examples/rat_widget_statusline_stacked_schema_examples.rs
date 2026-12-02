use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_statusline_stacked::render_schema_rat_widget_statusline_stacked;
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = statusline_stacked_schema();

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
    let [help, body, status] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    frame.render_widget(
        Paragraph::new("rat-widget StatusLineStacked schema. q/Esc quit."),
        help,
    );
    frame.render_widget(
        Paragraph::new("Render-only stacked status line using start/center/end groups."),
        body,
    );
    render_schema_rat_widget_statusline_stacked(frame, status, schema)?;

    Ok(())
}

fn statusline_stacked_schema() -> Value {
    load_example_schema_or(
        "rat_widget_statusline_stacked",
        fallback_statusline_stacked_schema,
    )
}

fn fallback_statusline_stacked_schema() -> Value {
    json!({
        "type": "rwStatusLineStacked",
        "props": {
            "style": { "fg": "white", "bg": "dark_gray" },
            "center_margin": 2,
            "start": [
                {
                    "text": { "text": " Tetelestui ", "style": { "fg": "black", "bg": "cyan", "bold": true } },
                    "gap": { "text": "$slant_bl_tr", "style": { "fg": "cyan", "bg": "blue" } }
                },
                {
                    "text": { "text": " JSON ", "style": { "fg": "white", "bg": "blue" } },
                    "gap": { "text": "$slant_bl_tr", "style": { "fg": "blue", "bg": "dark_gray" } }
                }
            ],
            "center": { "text": "rat-widget/statusline_stacked", "alignment": "center" },
            "end": [
                {
                    "text": { "text": " ready ", "style": { "fg": "black", "bg": "green", "bold": true } },
                    "gap": { "text": "$slant_bl_tr", "style": { "fg": "green", "bg": "dark_gray" } }
                }
            ]
        }
    })
}
