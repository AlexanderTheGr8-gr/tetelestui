use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use rat_widget::tabbed::handle_events as handle_tabbed_events;
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_tabbed::{
    rat_widget_tabbed_state_from_value, rat_widget_tabbed_state_to_json,
    render_schema_rat_widget_tabbed_layout_to_buffer,
    render_schema_rat_widget_tabbed_tabs_to_buffer,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    state: rat_widget::tabbed::TabbedState,
    last_outcome: String,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = tabbed_schema();
    let mut app = App {
        state: rat_widget_tabbed_state_from_value(&schema)?,
        last_outcome: "none".to_string(),
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app, &schema))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press
                && matches!(key.code, KeyCode::Char('q') | KeyCode::Esc)
            {
                break Ok(());
            }
        }

        let outcome = handle_tabbed_events(&mut app.state, true, &ev);
        app.last_outcome = format!("{outcome:?}");
    }
}

fn render(frame: &mut Frame<'_>, app: &mut App, schema: &Value) {
    if let Err(err) = try_render(frame, app, schema) {
        frame.render_widget(Paragraph::new(format!("{err:#}")), frame.area());
    }
}

fn try_render(frame: &mut Frame<'_>, app: &mut App, schema: &Value) -> Result<()> {
    let [help, tabs_area, info] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(8),
    ])
    .areas(frame.area());

    frame.render_widget(
        Paragraph::new("rat-widget Tabbed schema. Arrows switch tabs, q/Esc quit."),
        help,
    );

    let body_area = render_schema_rat_widget_tabbed_layout_to_buffer(
        tabs_area,
        frame.buffer_mut(),
        schema,
        &mut app.state,
    )?;

    frame.render_widget(Paragraph::new(tab_body(app.state.selected())), body_area);

    render_schema_rat_widget_tabbed_tabs_to_buffer(
        tabs_area,
        frame.buffer_mut(),
        schema,
        &mut app.state,
    )?;

    frame.render_widget(
        Paragraph::new(format!(
            "outcome: {}\nstate: {}",
            app.last_outcome,
            serde_json::to_string_pretty(&rat_widget_tabbed_state_to_json(&app.state))?
        )),
        info,
    );

    Ok(())
}

fn tab_body(selected: Option<usize>) -> &'static str {
    match selected {
        Some(0) => "Overview\n\nThis content is rendered inside TabbedState::widget_area.",
        Some(1) => "Details\n\nThe schema controls tabs, placement, block, and styles.",
        Some(2) => "Logs\n\nMouse clicks and arrow keys update TabbedState.",
        _ => "No selected tab.",
    }
}

fn tabbed_schema() -> Value {
    load_example_schema_or("rat_widget_tabbed", fallback_tabbed_schema)
}

fn fallback_tabbed_schema() -> Value {
    json!({
        "type": "rwTabbed",
        "id": "demo_tabbed",
        "state": {
            "selected": 0,
            "focused": true
        },
        "props": {
            "tab_type": "attached",
            "placement": "top",
            "closeable": true,
            "tabs": ["Overview", "Details", "Logs"],
            "style": { "fg": "gray" },
            "tab_style": { "fg": "white" },
            "hover_style": { "fg": "yellow" },
            "select_style": { "fg": "cyan", "bold": true },
            "focus_style": { "fg": "black", "bg": "cyan", "bold": true },
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget Tabbed ",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            }
        }
    })
}
