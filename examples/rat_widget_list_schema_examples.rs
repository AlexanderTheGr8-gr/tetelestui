use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_list::{
    rat_widget_list_offset, rat_widget_list_selected, rat_widget_list_state_from_value,
    render_schema_rat_widget_list,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    list_state: rat_widget::list::ListState,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = list_schema();
    let mut app = App {
        list_state: rat_widget_list_state_from_value(&schema)?,
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app, &schema))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break Ok(()),
                    KeyCode::Up => {
                        app.list_state.move_up(1);
                    }
                    KeyCode::Down => {
                        app.list_state.move_down(1);
                    }
                    KeyCode::Home => {
                        app.list_state.move_to(0);
                    }
                    KeyCode::End => {
                        app.list_state.move_to(7);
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
    let [help, body, info] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(12),
        Constraint::Fill(1),
    ])
    .areas(frame.area());

    frame.render_widget(
        Paragraph::new("rat-widget List schema. Up/Down/Home/End move selection, q/Esc quit."),
        help,
    );
    render_schema_rat_widget_list(frame, body, schema, &mut app.list_state)?;
    frame.render_widget(
        Paragraph::new(format!(
            "selected: {:?} | offset: {}",
            rat_widget_list_selected(&app.list_state),
            rat_widget_list_offset(&app.list_state)
        )),
        info,
    );

    Ok(())
}

fn list_schema() -> Value {
    load_example_schema_or("rat_widget_list", fallback_list_schema)
}

fn fallback_list_schema() -> Value {
    json!({
        "type": "rwList",
        "id": "demo_rat_widget_list",
        "state": {
            "focused": true,
            "rows": 8,
            "selected": 0,
            "scroll_selection": true
        },
        "props": {
            "items": [
                "calendar", "clipper", "combobox", "date_input",
                "dialog_frame", "file_dialog", "form", "hover"
            ],
            "highlight_symbol": "▶ ",
            "highlight_spacing": "always",
            "scroll_padding": 1,
            "direction": "top_to_bottom",
            "style": { "fg": "white", "bg": "black" },
            "select_style": { "fg": "black", "bg": "yellow", "bold": true },
            "focus_style": { "fg": "black", "bg": "cyan", "bold": true },
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget List ",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            }
        }
    })
}
