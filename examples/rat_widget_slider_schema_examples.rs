use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use rat_widget::slider::handle_events as handle_slider_events;
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_slider::{
    rat_widget_slider_state_from_value, rat_widget_slider_state_to_json,
    render_schema_rat_widget_slider,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    slider_state: rat_widget::slider::SliderState<usize>,
    last_outcome: String,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = slider_schema();
    let mut app = App {
        slider_state: rat_widget_slider_state_from_value(&schema)?,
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

        let outcome = handle_slider_events(&mut app.slider_state, true, &ev);
        app.last_outcome = format!("{outcome:?}");
    }
}

fn render(frame: &mut Frame<'_>, app: &mut App, schema: &Value) {
    if let Err(err) = try_render(frame, app, schema) {
        frame.render_widget(Paragraph::new(format!("{err:#}")), frame.area());
    }
}

fn try_render(frame: &mut Frame<'_>, app: &mut App, schema: &Value) -> Result<()> {
    let [help, slider, info] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(3),
        Constraint::Fill(1),
    ])
    .areas(frame.area());

    frame.render_widget(
        Paragraph::new("rat-widget Slider schema. Arrows/PageUp/PageDown, q/Esc quit."),
        help,
    );
    render_schema_rat_widget_slider(frame, slider, schema, &mut app.slider_state)?;
    frame.render_widget(
        Paragraph::new(format!(
            "outcome: {}\nstate: {}",
            app.last_outcome,
            serde_json::to_string_pretty(&rat_widget_slider_state_to_json(&app.slider_state))?
        )),
        info,
    );

    Ok(())
}

fn slider_schema() -> Value {
    load_example_schema_or("rat_widget_slider", fallback_slider_schema)
}

fn fallback_slider_schema() -> Value {
    json!({
        "type": "rwSlider",
        "id": "volume_slider",
        "state": {
            "value": 42,
            "focused": true
        },
        "props": {
            "direction": "horizontal",
            "range": [0, 100],
            "step": 1,
            "long_step": 10,
            "lower_bound": "0",
            "upper_bound": "100",
            "track_char": "─",
            "horizontal_knob": "●",
            "text_align": "center",
            "style": { "fg": "gray" },
            "bounds_style": { "fg": "dark_gray" },
            "knob_style": { "fg": "yellow", "bold": true },
            "focus_style": { "fg": "cyan", "bold": true },
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget Slider ",
                    "border_type": "rounded"
                }
            }
        }
    })
}
