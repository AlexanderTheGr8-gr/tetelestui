use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    widgets::Paragraph,
};
use serde_json::{Value, json};
use tetelestui::builders::rat_widget_calendar::{
    calendar_selected_date_to_json, rat_widget_calendar_state_from_value,
    render_schema_rat_widget_calendar, set_calendar_selected_date_from_json,
};
use tetelestui::schema::load_example_schema_or;

fn main() -> Result<()> {
    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();
    result
}

struct App {
    calendar_state:
        rat_widget::calendar::MonthState<rat_widget::calendar::selection::SingleSelection>,
}

fn run(mut terminal: DefaultTerminal) -> Result<()> {
    let schema = calendar_schema();
    let mut app = App {
        calendar_state: rat_widget_calendar_state_from_value(&schema)?,
    };

    loop {
        terminal.draw(|frame| render(frame, &mut app, &schema))?;

        let ev = event::read()?;
        if let Event::Key(key) = &ev {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break Ok(()),
                    KeyCode::Char('1') => {
                        set_calendar_selected_date_from_json(
                            &mut app.calendar_state,
                            &json!("2026-05-01"),
                        )?;
                    }
                    KeyCode::Char('2') => {
                        set_calendar_selected_date_from_json(
                            &mut app.calendar_state,
                            &json!("2026-05-15"),
                        )?;
                    }
                    KeyCode::Char('3') => {
                        set_calendar_selected_date_from_json(
                            &mut app.calendar_state,
                            &json!("2026-05-26"),
                        )?;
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
    let [help, body, info] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(10),
        Constraint::Fill(1),
    ])
    .areas(frame.area());

    frame.render_widget(
        Paragraph::new("rat-widget Calendar schema. 1/2/3 select dates, q/Esc quit."),
        help,
    );
    render_schema_rat_widget_calendar(frame, body, schema, &mut app.calendar_state)?;
    frame.render_widget(
        Paragraph::new(format!(
            "selected_date: {}",
            calendar_selected_date_to_json(&app.calendar_state),
        )),
        info,
    );

    Ok(())
}

fn calendar_schema() -> Value {
    load_example_schema_or("rat_widget_calendar", fallback_calendar_schema)
}

fn fallback_calendar_schema() -> Value {
    json!({
        "type": "rwCalendar",
        "id": "month_calendar",
        "state": {
            "focused": true,
            "date": "2026-05-01",
            "selected": "2026-05-26"
        },
        "props": {
            "date": "2026-05-01",
            "show_year": true,
            "show_month": true,
            "show_weekdays": true,
            "title_align": "center",
            "style": { "fg": "white", "bg": "black" },
            "select_style": { "fg": "black", "bg": "yellow", "bold": true },
            "focus_style": { "fg": "black", "bg": "cyan", "bold": true },
            "title_style": { "fg": "yellow", "bold": true },
            "weekday_style": { "fg": "cyan" },
            "block": {
                "type": "rBlock",
                "props": {
                    "constructor": "bordered",
                    "title": " rat-widget Month ",
                    "border_type": "rounded",
                    "border_style": { "fg": "cyan" }
                }
            }
        }
    })
}
