use anyhow::Result;
use ratatui::{
    Frame,
    crossterm::event::{self, Event, KeyCode, KeyEventKind},
    layout::{Constraint, Layout, Rect},
    widgets::Widget,
};
use serde_json::{Value, json};

use tetelestui::builders::{
    logo::logo_from_schema, mascot::mascot_from_schema, paragraph::paragraph_from_schema,
    polyfills::polyfill_call_from_schema,
};

fn main() -> Result<()> {
    let mut terminal = ratatui::init();
    let result = run(&mut terminal);
    ratatui::restore();
    result
}

fn run(terminal: &mut ratatui::DefaultTerminal) -> Result<()> {
    let mut mascot_red_eye = false;

    loop {
        terminal.draw(|frame| draw(frame, mascot_red_eye))?;

        if let Event::Key(key) = event::read()? {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') => break,
                    KeyCode::Char('b') => mascot_red_eye = !mascot_red_eye,
                    _ => {}
                }
            }
        }
    }

    Ok(())
}

fn draw(frame: &mut Frame<'_>, mascot_red_eye: bool) {
    if let Err(err) = try_draw(frame, mascot_red_eye) {
        let error = ratatui::widgets::Paragraph::new(format!("schema error: {err}"));
        frame.render_widget(error, frame.area());
    }
}

fn try_draw(frame: &mut Frame<'_>, mascot_red_eye: bool) -> Result<()> {
    let area = frame.area();

    let rows = Layout::vertical([
        Constraint::Length(4),
        Constraint::Length(18),
        Constraint::Min(5),
    ])
    .split(area);

    let top = Layout::horizontal([Constraint::Length(32), Constraint::Min(20)]).split(rows[0]);

    let middle = Layout::horizontal([Constraint::Length(36), Constraint::Min(20)]).split(rows[1]);

    // 1) Logo from schema
    let logo_schema = json!({
        "type": "rLogo",
        "props": {
            "constructor": "small"
        }
    });
    let logo = logo_from_schema(&logo_schema)?;
    frame.render_widget(logo, centered(top[0], 27, 2));

    // 2) Paragraph from schema, with a Block schema inside its props
    let poly = polyfill_call_from_schema(&json!({
        "method": "mul_add",
        "value": 2.0,
        "a": 10.0,
        "b": 5.0
    }))?;

    let intro_schema = json!({
        "type": "rParagraph",
        "props": {
            "text": [
                "tetelestui schema builders demo",
                "This screen is built from Logo, Mascot, Paragraph, and a polyfill value call.",
                format!("polyfill mul_add result: {}", poly),
                "Press b to toggle mascot eye, q to quit."
            ],
            "block": {
                "constructor": "bordered",
                "title": " Paragraph from schema ",
                "border_type": "rounded",
                "border_style": { "fg": "cyan" }
            },
            "style": { "fg": "white" },
            "wrap": { "trim": true },
            "alignment": "left"
        }
    });
    let intro = paragraph_from_schema(&intro_schema)?;
    frame.render_widget(intro, top[1]);

    // 3) Mascot from schema
    let mascot_schema = json!({
        "type": "rMascot",
        "props": {
            "eye": if mascot_red_eye { "red" } else { "default" }
        }
    });
    let mascot = mascot_from_schema(&mascot_schema)?;
    frame.render_widget(mascot, middle[0]);

    // 4) Paragraph using calls[] style schema
    let calls_schema = json!({
        "type": "rParagraph",
        "props": {
            "text": {
                "lines": [
                    {
                        "spans": [
                            { "content": "Paragraph ", "style": { "fg": "yellow", "bold": true } },
                            { "content": "calls[] ", "style": { "fg": "light_green" } },
                            { "content": "example" }
                        ]
                    },
                    "The builder applies style, alignment, wrap, scroll, and block.",
                    "This is still builder testing, not yet a universal schema renderer."
                ]
            },
            "calls": [
                { "method": "style", "style": { "fg": "white" } },
                { "method": "wrap", "wrap": { "trim": true } },
                { "method": "alignment", "alignment": "center" },
                {
                    "method": "block",
                    "block": {
                        "constructor": "bordered",
                        "title": " calls[] Paragraph ",
                        "border_style": { "fg": "yellow" }
                    }
                }
            ]
        }
    });
    let calls_paragraph = paragraph_from_schema(&calls_schema)?;
    frame.render_widget(calls_paragraph, middle[1]);

    let bottom_schema = json!({
        "type": "rParagraph",
        "props": {
            "text": [
                "Builder coverage:",
                "- RatatuiLogo: new/default/tiny/small/size/calls[]",
                "- RatatuiMascot: new/default/set_eye/calls[]",
                "- Paragraph: new/text/block/style/wrap/scroll/alignment/left/center/right/calls[]",
                "- polyfills.rs: not a widget; example exposes mul_add/round/floor/sin/cos as value calls only"
            ],
            "block": {
                "constructor": "bordered",
                "title": " Notes ",
                "border_type": "plain",
                "border_style": { "fg": "dark_gray" }
            },
            "wrap": { "trim": true }
        }
    });
    frame.render_widget(paragraph_from_schema(&bottom_schema)?, rows[2]);

    Ok(())
}

fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    )
}
