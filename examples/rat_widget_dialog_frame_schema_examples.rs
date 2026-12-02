use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use rat_widget::dialog_frame::{DialogOutcome, handle_events as handle_dialog_frame_events};
use ratatui::{
    DefaultTerminal, Frame,
    widgets::{Clear, Paragraph},
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_dialog_frame::{
    rat_widget_dialog_frame_state_from_value, render_schema_rat_widget_dialog_frame,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    dialog_state: rat_widget::dialog_frame::DialogFrameState,
    last_outcome: String,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = dialog_frame_schema();
    let mut app = App {
        dialog_state: rat_widget_dialog_frame_state_from_value(&schema)?,
        last_outcome: "none".to_string(),
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app, &schema))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press && key.code == KeyCode::Tab {
                let ok_focused = app.dialog_state.ok.focus.get();

                app.dialog_state.ok.focus.set(!ok_focused);
                app.dialog_state.cancel.focus.set(ok_focused);
                app.last_outcome = "Changed focus".to_string();

                continue;
            }

            if key.kind == KeyEventKind::Press
                && matches!(key.code, KeyCode::Char('q') | KeyCode::Esc)
            {
                break Ok(());
            }
        }

        let outcome = handle_dialog_frame_events(&mut app.dialog_state, true, &ev);
        // app.last_outcome = format!("{outcome:?}");
        app.last_outcome = match outcome {
            DialogOutcome::Continue => "Continue",
            DialogOutcome::Unchanged => "Unchanged",
            DialogOutcome::Changed => "Changed",
            DialogOutcome::Ok => "Ok",
            DialogOutcome::Cancel => "Cancel",
        }
        .to_string();
    }
}

fn render(frame: &mut Frame<'_>, app: &mut App, schema: &Value) {
    if let Err(err) = try_render(frame, app, schema) {
        frame.render_widget(Paragraph::new(format!("{err:#}")), frame.area());
    }
}

fn try_render(frame: &mut Frame<'_>, app: &mut App, schema: &Value) -> Result<()> {
    let area = frame.area();
    frame.render_widget(
        Paragraph::new(
            "rat-widget DialogFrame schema. Tab between buttons, Enter/Space press, q/Esc quit.",
        ),
        area,
    );

    render_schema_rat_widget_dialog_frame(frame, area, schema, &mut app.dialog_state)?;

    let content_area = app.dialog_state.widget_area;
    frame.render_widget(Clear, content_area);
    frame.render_widget(
        Paragraph::new(format!(
            "Dialog content rendered into state.widget_area.\n\nLast outcome: {}",
            app.last_outcome,
        )),
        content_area,
    );

    Ok(())
}

fn dialog_frame_schema() -> Value {
    load_example_schema_or("rat_widget_dialog_frame", fallback_dialog_frame_schema)
}

fn fallback_dialog_frame_schema() -> Value {
    json!({
        "type": "rwDialogFrame",
        "id": "confirm_dialog",
        "props": {
            "ok_text": "Apply",
            "cancel_text": "Cancel",
            "left": "percentage:20",
            "right": "percentage:20",
            "top": "length:4",
            "bottom": "length:4",
            "style": { "fg": "white", "bg": "black" },
            "border_style": { "fg": "cyan" },
            "title_style": { "fg": "yellow", "bold": true },
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget DialogFrame ",
                    "border_type": "rounded"
                }
            }
        }
    })
}
