use anyhow::Result;
use ratatui::{
    DefaultTerminal, Frame,
    crossterm::event::{self, KeyCode},
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::chart::schema_chart_from_value;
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
    frame.render_widget(Paragraph::new("Chart from schema. q/Esc quit."), help);

    let schema = chart_schema();

    let chart = schema_chart_from_value(&schema)?;
    frame.render_widget(chart, body);
    Ok(())
}

fn chart_schema() -> Value {
    load_example_schema_or("chart", fallback_chart_schema)
}

fn fallback_chart_schema() -> Value {
    json!({
        "type": "rChart",
        "props": {
            "datasets": [
                {
                    "name": { "spans": [ { "content": "line", "style": { "fg": "cyan", "bold": true } } ] },
                    "graph_type": "Line",
                    "marker": "braille",
                    "style": { "fg": "cyan" },
                    "data": [[0.0, 1.0], [1.0, 3.0], [2.0, 2.0], [3.0, 5.0], [4.0, 4.0], [5.0, 7.0]]
                },
                {
                    "name": "scatter",
                    "graph_type": "Scatter",
                    "marker": "dot",
                    "style": { "fg": "yellow" },
                    "data": [[0.5, 5.0], [1.5, 2.0], [2.5, 6.0], [3.5, 3.0], [4.5, 8.0]]
                }
            ],
            "block": { "type": "rBlock", "props": { "constructor": "bordered", "title": " Schema Chart ", "border_style": { "fg": "cyan" } } },
            "style": { "fg": "white" },
            "x_axis": {
                "title": { "spans": [ { "content": "X", "style": { "fg": "red", "bold": true } } ] },
                "bounds": [0.0, 5.0],
                "labels": ["0", "2.5", "5"],
                "labels_alignment": "center",
                "style": { "fg": "gray" }
            },
            "y_axis": {
                "title": "Y",
                "bounds": [0.0, 10.0],
                "labels": ["0", "5", "10"],
                "style": { "fg": "gray" }
            },
            "hidden_legend_constraints": [{ "ratio": [1, 3] }, { "ratio": [1, 4] }],
            "legend_position": "top_right"
        }
    })
}
