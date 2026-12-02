use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_statusline::{
    rat_widget_statusline_state_from_value, rat_widget_statusline_state_to_json,
    render_schema_rat_widget_statusline,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    state: rat_widget::statusline::StatusLineState,
    tick: usize,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = statusline_schema();
    let mut app = App {
        state: rat_widget_statusline_state_from_value(&schema)?,
        tick: 0,
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app, &schema))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break Ok(()),
                    KeyCode::Char('u') => {
                        app.tick += 1;
                        app.state.status(1, format!("updates: {}", app.tick));
                    }
                    _ => {}
                }
            }
        }
    }
}

fn render(frame: &mut Frame<'_>, app: &mut App, schema: &Value) {
    if let Err(err) = try_render(frame, app, schema) {
        frame.render_widget(Paragraph::new(format!("{err:#}")), frame.area());
    }
}

fn try_render(frame: &mut Frame<'_>, app: &mut App, schema: &Value) -> Result<()> {
    let [help, body, status, info] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Length(5),
    ])
    .areas(frame.area());

    frame.render_widget(
        Paragraph::new("rat-widget StatusLine schema. u update, q/Esc quit."),
        help,
    );
    frame.render_widget(Paragraph::new("Application body area."), body);
    render_schema_rat_widget_statusline(frame, status, schema, &mut app.state)?;
    frame.render_widget(
        Paragraph::new(serde_json::to_string_pretty(
            &rat_widget_statusline_state_to_json(&app.state),
        )?),
        info,
    );

    Ok(())
}

fn statusline_schema() -> Value {
    load_example_schema_or("rat_widget_statusline", fallback_statusline_schema)
}

fn fallback_statusline_schema() -> Value {
    json!({
        "type": "rwStatusLine",
        "id": "demo_status_line",
        "state": {
            "status": ["NORMAL", "updates: 0", "tetelestui"]
        },
        "props": {
            "layout": ["length:14", "fill", "length:16"],
            "separator": " │ ",
            "style": [
                { "fg": "black", "bg": "cyan", "bold": true },
                { "fg": "white", "bg": "dark_gray" },
                { "fg": "yellow", "bg": "blue", "bold": true }
            ]
        }
    })
}
