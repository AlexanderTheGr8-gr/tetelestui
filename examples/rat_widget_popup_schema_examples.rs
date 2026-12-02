use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout, Rect},
    widgets::{Block, Borders, Clear, Paragraph},
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_popup::{
    rat_widget_popup_state_from_value, render_schema_rat_widget_popup,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    popup_state: rat_widget::popup::PopupCoreState,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let mut app = App {
        popup_state: rat_widget_popup_state_from_value(&json!({ "active": true }))?,
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break Ok(()),
                    KeyCode::Char('p') => app.popup_state.active.set(!app.popup_state.active.get()),
                    _ => {}
                }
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
    let [help, body, info] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(2),
    ])
    .areas(frame.area());

    let [_, target, _] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(24),
        Constraint::Fill(1),
    ])
    .areas(body);

    frame.render_widget(
        Paragraph::new("rat-widget Popup schema. p toggle popup, q/Esc quit."),
        help,
    );
    frame.render_widget(
        Paragraph::new("target widget")
            .block(Block::default().borders(Borders::ALL).title(" target ")),
        target,
    );

    let schema = popup_schema(target, frame.area());
    let popup_size = Rect::new(0, 0, 40, 6);
    render_schema_rat_widget_popup(frame, popup_size, &schema, &mut app.popup_state)?;

    if app.popup_state.active.get() {
        frame.render_widget(Clear, app.popup_state.area);
        frame.render_widget(
            Paragraph::new(
                "PopupCore computed this area from placement, alignment, offset, and boundary.",
            )
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" rat-widget Popup "),
            ),
            app.popup_state.area,
        );
    }

    frame.render_widget(
        Paragraph::new(format!(
            "active: {} | popup area: {:?}",
            app.popup_state.active.get(),
            app.popup_state.area,
        )),
        info,
    );

    Ok(())
}

fn popup_schema(target: Rect, boundary: Rect) -> Value {
    let mut schema = load_example_schema_or("rat_widget_popup", || {
        fallback_popup_schema(target, boundary)
    });
    schema["props"]["relative_to"] = rect_value(target);
    schema["props"]["boundary"] = rect_value(boundary);
    schema
}

fn rect_value(rect: Rect) -> Value {
    json!([rect.x, rect.y, rect.width, rect.height])
}

fn fallback_popup_schema(target: Rect, boundary: Rect) -> Value {
    json!({
        "type": "rwPopup",
        "props": {
            "placement": "below_or_above",
            "alignment": "center",
            "relative_to": rect_value(target),
            "boundary": rect_value(boundary),
            "offset": [0, 1]
        }
    })
}
