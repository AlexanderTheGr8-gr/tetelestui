use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use rat_widget::splitter::handle_events as handle_split_events;
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::{Block, Borders, Paragraph},
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_splitter::{
    rat_widget_splitter_state_from_value, rat_widget_splitter_state_to_json,
    render_schema_rat_widget_splitter,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    state: rat_widget::splitter::SplitState,
    last_outcome: String,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = splitter_schema();
    let mut app = App {
        state: rat_widget_splitter_state_from_value(&schema)?,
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

        let outcome = handle_split_events(&mut app.state, true, &ev);
        app.last_outcome = format!("{outcome:?}");
    }
}

fn render(frame: &mut Frame<'_>, app: &mut App, schema: &Value) {
    if let Err(err) = try_render(frame, app, schema) {
        frame.render_widget(Paragraph::new(format!("{err:#}")), frame.area());
    }
}

fn try_render(frame: &mut Frame<'_>, app: &mut App, schema: &Value) -> Result<()> {
    let [help, split_area, info] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(6),
    ])
    .areas(frame.area());

    frame.render_widget(
        Paragraph::new("rat-widget Split schema. Ctrl+Arrows resize, Tab select, q/Esc quit."),
        help,
    );
    render_schema_rat_widget_splitter(frame, split_area, schema, &mut app.state)?;

    for (idx, area) in app.state.widget_areas.iter().copied().enumerate() {
        frame.render_widget(
            Paragraph::new(format!("Pane {idx}\narea: {area:?}")).block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(format!(" pane {idx} ")),
            ),
            area,
        );
    }

    frame.render_widget(
        Paragraph::new(format!(
            "outcome: {}\nstate: {}",
            app.last_outcome,
            serde_json::to_string_pretty(&rat_widget_splitter_state_to_json(&app.state))?
        )),
        info,
    );

    Ok(())
}

fn splitter_schema() -> Value {
    load_example_schema_or("rat_widget_splitter", fallback_splitter_schema)
}

fn fallback_splitter_schema() -> Value {
    json!({
        "type": "rwSplitter",
        "id": "demo_splitter",
        "state": {
            "focused": true,
            "area_lengths": [24, 34, 24],
            "focus_marker": 0
        },
        "props": {
            "direction": "horizontal",
            "constraints": ["length:24", "fill", "length:24"],
            "split_type": "full_plain",
            "resize": "full",
            "mark_offset": 2,
            "mark_0": "▲",
            "mark_1": "▼",
            "style": { "fg": "dark_gray" },
            "arrow_style": { "fg": "yellow", "bold": true },
            "drag_style": { "fg": "black", "bg": "cyan", "bold": true },
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget Split ",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            }
        }
    })
}
