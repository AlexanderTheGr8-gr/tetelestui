use anyhow::Result;
use ratatui::{
    DefaultTerminal, Frame,
    crossterm::event::{self, KeyCode},
    layout::{Constraint, Layout},
    widgets::{ListState, Paragraph},
};
use serde_json::{Value, json};
use tetelestui::builders::list::{
    render_schema_list_stateful, schema_list_is_empty, schema_list_len,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    selected: usize,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let mut app = App { selected: 1 };
    loop {
        terminal.draw(|frame| render(frame, &mut app))?;
        if let Some(key) = event::read()?.as_key_press_event() {
            match key.code {
                KeyCode::Char('q') | KeyCode::Esc => break Ok(()),
                KeyCode::Up => app.selected = app.selected.saturating_sub(1),
                KeyCode::Down => app.selected = (app.selected + 1).min(5),
                _ => {}
            }
        }
    }
}

fn render(frame: &mut Frame<'_>, app: &mut App) {
    if let Err(err) = try_render(frame, app) {
        frame.render_widget(Paragraph::new(format!("{err:#}")), frame.area());
    }
}

fn try_render(frame: &mut Frame<'_>, app: &mut App) -> Result<()> {
    let [help, body, info] = frame.area().layout(&Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(3),
    ]));

    frame.render_widget(
        Paragraph::new("List from schema. Up/Down select, q/Esc quit."),
        help,
    );

    let schema = list_schema();
    let mut state = ListState::default().with_selected(Some(app.selected));
    render_schema_list_stateful(frame, body, &schema, &mut state)?;

    frame.render_widget(
        Paragraph::new(format!(
            "len: {} | empty: {} | selected: {}",
            schema_list_len(&schema)?,
            schema_list_is_empty(&schema)?,
            app.selected
        )),
        info,
    );

    Ok(())
}

fn list_schema() -> Value {
    load_example_schema_or("list", fallback_list_schema)
}

fn fallback_list_schema() -> Value {
    json!({
        "type": "rList",
        "props": {
            "items": [
                "plain string item",
                { "content": "styled item", "style": { "fg": "cyan", "bold": true } },
                { "line": { "spans": [
                    { "content": "line with ", "style": { "fg": "white" } },
                    { "content": "spans", "style": { "fg": "yellow", "bold": true } }
                ] } },
                { "lines": ["multi", "line", "item"], "style": { "fg": "light_green" } },
                "another item",
                "last item"
            ],
            "block": { "type": "rBlock", "props": { "constructor": "bordered", "title": "schema List" } },
            "style": { "fg": "gray" },
            "highlight_symbol": { "text": "➜ ", "style": { "fg": "yellow", "bold": true } },
            "highlight_style": { "fg": "black", "bg": "yellow" },
            "repeat_highlight_symbol": true,
            "highlight_spacing": "always",
            "direction": "top_to_bottom",
            "scroll_padding": 1
        }
    })
}
