use anyhow::Result;
use ratatui::{
    DefaultTerminal, Frame,
    crossterm::event::{self, KeyCode},
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::canvas::schema_canvas_from_value;
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    loop {
        terminal.draw(render)?;
        if let Some(key) = event::read()?.as_key_press_event() {
            if matches!(key.code, KeyCode::Char('q') | KeyCode::Esc) {
                break Ok(());
            }
        }
    }
}

fn render(frame: &mut Frame<'_>) {
    if let Err(err) = try_render(frame) {
        frame.render_widget(Paragraph::new(format!("{err:#}")), frame.area());
    }
}

fn try_render(frame: &mut Frame<'_>) -> Result<()> {
    let [help, body] = frame.area().layout(&Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
    ]));
    frame.render_widget(
        Paragraph::new(
            "Canvas from schema: map, line, rectangle, circle, points, print. q/Esc quit.",
        ),
        help,
    );

    let schema = canvas_schema();

    let canvas = schema_canvas_from_value(&schema)?;
    frame.render_widget(canvas, body);
    Ok(())
}

fn canvas_schema() -> Value {
    load_example_schema_or("canvas", fallback_canvas_schema)
}

fn fallback_canvas_schema() -> Value {
    json!({
        "type": "rCanvas",
        "props": {
            "block": { "type": "rBlock", "props": { "constructor": "bordered", "title": " Schema Canvas ", "border_style": { "fg": "cyan" } } },
            "x_bounds": [-180.0, 180.0],
            "y_bounds": [-90.0, 90.0],
            "background_color": "reset",
            "marker": "braille",
            "paint": [
                { "type": "map", "resolution": "low", "color": "dark_gray" },
                { "type": "layer" },
                { "type": "line", "x1": -120.0, "y1": -20.0, "x2": 120.0, "y2": 40.0, "color": "yellow" },
                { "type": "rectangle", "x": -20.0, "y": -10.0, "width": 40.0, "height": 20.0, "color": "light_green" },
                { "type": "circle", "x": 45.0, "y": 20.0, "radius": 12.0, "color": "red" },
                { "type": "points", "coords": [[0.0, 0.0], [10.0, 10.0], [20.0, 5.0], [30.0, 20.0]], "color": "cyan" },
                { "type": "print", "x": -170.0, "y": 80.0, "text": { "spans": [ { "content": "schema paint ops", "style": { "fg": "white", "bold": true } } ] } }
            ]
        }
    })
}
