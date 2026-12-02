use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_paired::render_schema_rat_widget_paired;
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    split_mode: usize,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let mut app = App { split_mode: 0 };

    loop {
        terminal.draw(|frame| render(frame, &app))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break Ok(()),
                    KeyCode::Char('s') => app.split_mode = (app.split_mode + 1) % 3,
                    _ => {}
                }
            }
        }
    }
}

fn render(frame: &mut Frame<'_>, app: &App) {
    if let Err(err) = try_render(frame, app) {
        frame.render_widget(Paragraph::new(format!("{err:#}")), frame.area());
    }
}

fn try_render(frame: &mut Frame<'_>, app: &App) -> Result<()> {
    let schema = paired_schema(app.split_mode);
    let [help, body, info] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    frame.render_widget(
        Paragraph::new("rat-widget Paired schema. s cycles split, q/Esc quit."),
        help,
    );
    render_schema_rat_widget_paired(frame, body, &schema)?;
    frame.render_widget(
        Paragraph::new(format!("split mode: {}", app.split_mode)),
        info,
    );

    Ok(())
}

fn paired_schema(split_mode: usize) -> Value {
    let mut schema =
        load_example_schema_or("rat_widget_paired", || fallback_paired_schema(split_mode));
    schema["props"]["split"] = paired_split(split_mode);
    schema
}

fn paired_split(split_mode: usize) -> Value {
    match split_mode {
        0 => json!({ "type": "ratio", "first": 1, "second": 2 }),
        1 => json!({ "type": "fix1", "value": 24 }),
        _ => json!({ "type": "constrain", "first": "30%", "second": "fill" }),
    }
}

fn fallback_paired_schema(split_mode: usize) -> Value {
    json!({
        "type": "rwPaired",
        "props": {
            "split": paired_split(split_mode),
            "spacing": 2,
            "flex": "start",
            "first": {
                "type": "rParagraph",
                "props": {
                    "text": "First paragraph\nBuilt through Paired::new(first, second).",
                    "block": {
                        "type": "rBlock",
                        "props": {
                            "constructor": "bordered",
                            "title": " first ",
                            "border_type": "rounded",
                            "border_style": { "fg": "cyan" }
                        }
                    }
                }
            },
            "second": {
                "type": "rParagraph",
                "props": {
                    "text": "Second paragraph\nSplit, spacing, and flex are schema-controlled.",
                    "block": {
                        "type": "rBlock",
                        "props": {
                            "constructor": "bordered",
                            "title": " second ",
                            "border_type": "rounded",
                            "border_style": { "fg": "yellow" }
                        }
                    }
                }
            }
        }
    })
}
