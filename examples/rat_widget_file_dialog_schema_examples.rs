use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_file_dialog::{
    file_dialog_active_to_json, handle_events as handle_file_dialog_events,
    rat_widget_file_dialog_state_from_value, render_schema_rat_widget_file_dialog,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    file_state: rat_widget::file_dialog::FileDialogState,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = file_dialog_schema();
    let mut app = App {
        file_state: rat_widget_file_dialog_state_from_value(&schema)?,
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app, &schema))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') => break Ok(()),
                    KeyCode::Char('o') => app.file_state.open_dialog(".")?,
                    KeyCode::Char('m') => app.file_state.open_many_dialog(".")?,
                    KeyCode::Char('d') => app.file_state.directory_dialog(".")?,
                    KeyCode::Char('s') => app.file_state.save_dialog(".", "tetelestui.txt")?,
                    _ => {}
                }
            }
        }
        let _ = handle_file_dialog_events(&mut app.file_state, true, &ev)?;
    }
}

fn render(frame: &mut Frame<'_>, app: &mut App, schema: &Value) {
    if let Err(err) = try_render(frame, app, schema) {
        frame.render_widget(Paragraph::new(format!("{err:#}")), frame.area());
    }
}

fn try_render(frame: &mut Frame<'_>, app: &mut App, schema: &Value) -> Result<()> {
    let [help, body, info] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(2),
    ])
    .areas(frame.area());

    frame.render_widget(Paragraph::new("rat-widget FileDialog schema. Arrows/Tab/Enter/Esc operate dialog; o/m/d/s reopen modes; q quits."), help);
    render_schema_rat_widget_file_dialog(frame, body, schema, &mut app.file_state)?;
    frame.render_widget(
        Paragraph::new(format!(
            "active: {}",
            file_dialog_active_to_json(&app.file_state)
        )),
        info,
    );

    Ok(())
}

fn file_dialog_schema() -> Value {
    load_example_schema_or("rat_widget_file_dialog", fallback_file_dialog_schema)
}

fn fallback_file_dialog_schema() -> Value {
    json!({
        "type": "rwFileDialog",
        "id": "files_dialog",
        "state": {
            "use_default_roots": true,
            "last_path": ".",
            "active": true,
            "mode": "open",
            "path": ".",
            "roots": [
                { "name": "project", "path": "." }
            ]
        },
        "props": {
            "ok_text": "Open",
            "cancel_text": "Cancel",
            "left": "percentage:8",
            "right": "percentage:8",
            "top": "length:2",
            "bottom": "length:2",
            "style": { "fg": "white", "bg": "black" },
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget FileDialog ",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            }
        }
    })
}
