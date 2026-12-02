use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use rat_widget::msgdialog::handle_dialog_events;
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_msgdialog::{
    apply_msgdialog_state_from_value, rat_widget_msgdialog_active,
    rat_widget_msgdialog_message_to_json, rat_widget_msgdialog_state_from_value,
    render_schema_rat_widget_msgdialog,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    dialog: rat_widget::msgdialog::MsgDialogState,
    last_outcome: String,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = msgdialog_schema();
    let mut app = App {
        dialog: rat_widget_msgdialog_state_from_value(&schema)?,
        last_outcome: "none".to_string(),
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app, &schema))?;

        let ev = event::read()?;
        let outcome = handle_dialog_events(&mut app.dialog, &ev);
        app.last_outcome = format!("{outcome:?}");

        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') => break Ok(()),
                    KeyCode::Char('m') => apply_msgdialog_state_from_value(
                        &mut app.dialog,
                        &json!({
                            "active": true,
                            "title": "Schema message",
                            "message": ["# Reopened", "Press Enter/Esc to close."]
                        }),
                    )?,
                    KeyCode::Char('a') => apply_msgdialog_state_from_value(
                        &mut app.dialog,
                        &json!({
                            "append": "Appended line from state update."
                        }),
                    )?,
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
    let [help, body, info] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(3),
    ])
    .areas(frame.area());

    frame.render_widget(
        Paragraph::new(
            "rat-widget MsgDialog schema. m reopen, a append, Enter/Esc close dialog, q quit.",
        ),
        help,
    );
    frame.render_widget(Paragraph::new("Base content under the modal dialog."), body);
    frame.render_widget(
        Paragraph::new(format!(
            "active: {} | outcome: {}\nstate: {}",
            rat_widget_msgdialog_active(&app.dialog),
            app.last_outcome,
            rat_widget_msgdialog_message_to_json(&app.dialog),
        )),
        info,
    );
    render_schema_rat_widget_msgdialog(frame, frame.area(), schema, &mut app.dialog)?;

    Ok(())
}

fn msgdialog_schema() -> Value {
    load_example_schema_or("rat_widget_msgdialog", fallback_msgdialog_schema)
}

fn fallback_msgdialog_schema() -> Value {
    json!({
        "type": "rwMsgDialog",
        "state": {
            "active": true,
            "title": "rat-widget MsgDialog",
            "message": ["# Tetelestui", "Schema-built modal message dialog."]
        },
        "props": {
            "markdown": true,
            "hide_paragraph_focus": true,
            "width": "70%",
            "height": "min:10",
            "style": { "fg": "white", "bg": "black" },
            "markdown_header_1": { "fg": "cyan", "bold": true },
            "markdown_header_n": { "fg": "yellow", "bold": true },
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" },
                    "title_style": { "fg": "cyan", "bold": true },
                    "padding": { "left": 1, "right": 1, "top": 1, "bottom": 1 }
                }
            },
            "button_style": {
                "style": { "fg": "white", "bg": "black" },
                "focus_style": { "fg": "black", "bg": "cyan", "bold": true },
                "armed_style": { "fg": "black", "bg": "yellow", "bold": true }
            }
        }
    })
}
