use anyhow::Result;
use ratatui::{
    DefaultTerminal, Frame,
    crossterm::event::{self, KeyCode},
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::json;
use tetelestui::builders::gauge::{render_schema_gauge, render_schema_line_gauge};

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
    let [help, gauge1, gauge2, line1, line2, tail] = frame.area().layout(&Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Fill(1),
    ]));

    frame.render_widget(
        Paragraph::new("Gauge + LineGauge from schema. q/Esc quit."),
        help,
    );

    render_schema_gauge(
        frame,
        gauge1,
        &json!({
            "type": "rGauge",
            "props": {
                "block": { "type": "rBlock", "props": { "constructor": "bordered", "title": "percent + unicode" } },
                "percent": 67,
                "label": { "text": "67% complete", "style": { "fg": "white", "bold": true } },
                "style": { "fg": "dark_gray" },
                "gauge_style": { "fg": "light_green", "bg": "black" },
                "use_unicode": true
            }
        }),
    )?;

    render_schema_gauge(
        frame,
        gauge2,
        &json!({
            "type": "rGauge",
            "props": {
                "calls": [
                    { "method": "block", "block": { "type": "rBlock", "props": { "constructor": "bordered", "title": "calls[] ratio" } } },
                    { "method": "ratio", "value": 0.34 },
                    { "method": "gauge_style", "style": { "fg": "yellow", "bg": "black" } },
                    { "method": "use_unicode", "value": false }
                ]
            }
        }),
    )?;

    render_schema_line_gauge(
        frame,
        line1,
        &json!({
            "type": "rLineGauge",
            "props": {
                "block": { "type": "rBlock", "props": { "constructor": "bordered", "title": "LineGauge" } },
                "ratio": 0.78,
                "label": "left label",
                "filled_symbol": "━",
                "unfilled_symbol": "─",
                "filled_style": { "fg": "cyan", "bold": true },
                "unfilled_style": { "fg": "dark_gray" }
            }
        }),
    )?;

    render_schema_line_gauge(
        frame,
        line2,
        &json!({
            "type": "rLineGauge",
            "props": {
                "ratio": 0.45,
                "line_set": "double",
                "label": { "text": "deprecated line_set still mapped", "style": { "fg": "yellow" } },
                "gauge_style": { "fg": "magenta" }
            }
        }),
    )?;

    frame.render_widget(
        Paragraph::new("Gauge builder covers Gauge and LineGauge public setters."),
        tail,
    );
    Ok(())
}
