use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_menu::{
    rat_widget_menu_selected, rat_widget_menu_state_from_value, render_schema_rat_widget_menu,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    menu_state: rat_widget::menu::MenuLineState,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = menu_schema();
    let mut app = App {
        menu_state: rat_widget_menu_state_from_value(&schema)?,
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app, &schema))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break Ok(()),
                    KeyCode::Left => {
                        app.menu_state.prev_item();
                    }
                    KeyCode::Right => {
                        app.menu_state.next_item();
                    }
                    KeyCode::Char('f') => {
                        app.menu_state.navigate('f');
                    }
                    KeyCode::Char('e') => {
                        app.menu_state.navigate('e');
                    }
                    KeyCode::Char('v') => {
                        app.menu_state.navigate('v');
                    }
                    KeyCode::Char('h') => {
                        app.menu_state.navigate('h');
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
    let [help, menu, info] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(3),
        Constraint::Fill(1),
    ])
    .areas(frame.area());

    frame.render_widget(
        Paragraph::new("rat-widget MenuLine schema. Left/Right or f/e/v/h select, q/Esc quit."),
        help,
    );
    render_schema_rat_widget_menu(frame, menu, schema, &mut app.menu_state)?;
    frame.render_widget(
        Paragraph::new(format!(
            "selected: {:?}",
            rat_widget_menu_selected(&app.menu_state)
        )),
        info,
    );

    Ok(())
}

fn menu_schema() -> Value {
    load_example_schema_or("rat_widget_menu", fallback_menu_schema)
}

fn fallback_menu_schema() -> Value {
    json!({
        "type": "rwMenuLine",
        "id": "demo_menu_line",
        "state": {
            "focused": true,
            "selected": 0
        },
        "props": {
            "title": "Tetelestui",
            "items": ["_File", "_Edit", "_View", "_Help"],
            "style": { "fg": "white", "bg": "black" },
            "highlight_style": { "fg": "yellow", "bold": true },
            "right_style": { "fg": "cyan" },
            "title_style": { "fg": "cyan", "bold": true },
            "focus_style": { "fg": "black", "bg": "cyan", "bold": true },
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget MenuLine ",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            }
        }
    })
}
