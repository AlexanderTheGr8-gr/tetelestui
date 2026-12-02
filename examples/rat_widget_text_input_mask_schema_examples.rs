use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use rat_widget::text_input_mask::handle_events as handle_masked_input_events;
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_text_input_mask::{
    rat_widget_text_input_mask_state_from_value, render_schema_rat_widget_text_input_mask,
    schema_rat_widget_text_input_mask_width, set_text_input_mask_value_from_json,
    text_input_mask_value_to_json,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    mask_state: rat_widget::text_input_mask::MaskedInputState,
    last_outcome: String,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = text_input_mask_schema();
    let mut app = App {
        mask_state: rat_widget_text_input_mask_state_from_value(&schema)?,
        last_outcome: "none".to_string(),
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app, &schema))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break Ok(()),
                    KeyCode::Char('1') => set_text_input_mask_value_from_json(
                        &mut app.mask_state,
                        &json!("1234 5678 9012 3456"),
                    )?,
                    KeyCode::Char('0') => {
                        app.mask_state.clear();
                    }
                    _ => {}
                };
            }
        }

        let outcome = handle_masked_input_events(&mut app.mask_state, true, &ev);
        app.last_outcome = format!("{outcome:?}");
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
        Constraint::Length(3),
        Constraint::Fill(1),
    ])
    .areas(frame.area());

    frame.render_widget(
        Paragraph::new("rat-widget TextInputMask schema. Digits only, 1 set, 0 clear, q/Esc quit."),
        help,
    );
    render_schema_rat_widget_text_input_mask(frame, body, schema, &mut app.mask_state)?;
    frame.render_widget(
        Paragraph::new(format!(
            "value: {} | mask: {} | width: {} | outcome: {}",
            text_input_mask_value_to_json(&app.mask_state),
            app.mask_state.mask(),
            schema_rat_widget_text_input_mask_width(schema, &app.mask_state)?,
            app.last_outcome,
        )),
        info,
    );

    Ok(())
}

fn text_input_mask_schema() -> Value {
    load_example_schema_or(
        "rat_widget_text_input_mask",
        fallback_text_input_mask_schema,
    )
}

fn fallback_text_input_mask_schema() -> Value {
    json!({
        "type": "rwTextInputMask",
        "id": "card_input",
        "focused": true,
        "state": {
            "mask": "dddd dddd dddd dddd",
            "value": "4111 1111 1111 1111",
            "default_cursor": true
        },
        "props": {
            "compact": false,
            "style": { "fg": "white", "bg": "black" },
            "focus_style": { "fg": "black", "bg": "cyan", "bold": true },
            "select_style": { "fg": "black", "bg": "yellow" },
            "invalid_style": { "fg": "red", "bold": true },
            "cursor_style": { "fg": "black", "bg": "white" },
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget TextInputMask ",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            }
        }
    })
}
