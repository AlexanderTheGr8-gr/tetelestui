use color_eyre::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::widgets::{Paragraph, Wrap};
use serde_json::{Value, json};
use tetelestui::builders::block::{render_schema_block, schema_block_inner};

fn main() -> Result<()> {
    color_eyre::install()?;

    let terminal = ratatui::init();
    let result = run(terminal);
    ratatui::restore();

    result
}

fn run(mut terminal: ratatui::DefaultTerminal) -> Result<()> {
    loop {
        terminal.draw(render)?;

        if let Event::Key(key) = event::read()? {
            if key.kind == KeyEventKind::Press && key.code == KeyCode::Char('q') {
                break;
            }
        }
    }

    Ok(())
}

fn render(frame: &mut ratatui::Frame<'_>) {
    let [top, middle, bottom] = Layout::vertical([
        Constraint::Length(8),
        Constraint::Length(8),
        Constraint::Min(8),
    ])
    .areas(frame.area());

    let [a, b] =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(top);
    let [c, d] =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(middle);

    render_block_with_text(
        frame,
        a,
        example_simple(),
        "Normal bordered block, title, rounded border, base/border/title styles.",
    );
    render_block_with_text(
        frame,
        b,
        example_multiple_titles(),
        "Multiple title calls using the ordered `titles` schema hook.",
    );
    render_block_with_text(
        frame,
        c,
        example_custom_borders(),
        "Custom borders, padding, and merge strategy.",
    );
    render_block_with_text(
        frame,
        d,
        example_shadow_popup(),
        "Shadow, padding, RGB color, bottom title.",
    );

    let props = example_inner_area();
    let _ = render_schema_block(frame, bottom, &props);
    if let Ok(inner) = schema_block_inner(&props, bottom) {
        frame.render_widget(
            Paragraph::new("This paragraph is rendered inside the area returned by schema_block_inner(...), which calls Block::inner(area).\n\nPress q to quit.")
                .wrap(Wrap { trim: true })
                .style(Style::new().green()),
            inner,
        );
    }
}

fn render_block_with_text(
    frame: &mut ratatui::Frame<'_>,
    area: Rect,
    props: Value,
    text: &'static str,
) {
    let _ = render_schema_block(frame, area, &props);
    if let Ok(inner) = schema_block_inner(&props, area) {
        frame.render_widget(Paragraph::new(text).wrap(Wrap { trim: true }), inner);
    }
}

fn example_simple() -> Value {
    json!({
        "type": "rBlock",
        "props": {
            "constructor": "bordered",
            "title": "Schema Block",
            "title_alignment": "center",
            "border_type": "rounded",
            "style": { "bg": "black" },
            "border_style": { "fg": "cyan", "bold": true },
            "title_style": { "fg": "yellow", "bold": true },
            "padding": { "horizontal": 2, "vertical": 1 }
        }
    })
}

fn example_multiple_titles() -> Value {
    json!({
        "constructor": "bordered",
        "border_type": "double",
        "border_style": { "fg": "blue" },
        "titles": [
            { "method": "title_top", "line": { "text": "Left", "alignment": "left", "style": { "fg": "green" } } },
            { "method": "title_top", "line": { "text": "Center", "alignment": "center", "style": { "fg": "yellow", "bold": true } } },
            { "method": "title_top", "line": { "text": "Right", "alignment": "right", "style": { "fg": "cyan" } } },
            { "method": "title_bottom", "line": { "spans": [
                { "text": "Status: ", "style": { "fg": "gray" } },
                { "text": "OK", "style": { "fg": "green", "bold": true } }
            ] } }
        ],
        "padding": 1
    })
}

fn example_custom_borders() -> Value {
    json!({
        "constructor": "new",
        "borders": ["left", "right", "bottom"],
        "border_set": "thick",
        "border_style": "magenta",
        "merge_borders": "exact",
        "title_position": "bottom",
        "title": "Only L/R/B borders",
        "padding": { "left": 2, "right": 1, "top": 0, "bottom": 1 }
    })
}

fn example_shadow_popup() -> Value {
    json!({
        "constructor": "bordered",
        "title_top": { "text": "Popup", "alignment": "center", "style": { "fg": { "rgb": [222, 223, 227] }, "bold": true } },
        "title_bottom": "shadow hook",
        "border_type": "rounded",
        "border_style": { "fg": "white" },
        "style": { "bg": "black" },
        "padding": { "horizontal": 2, "vertical": 1 },
        "shadow": {
            "kind": "dark_shade",
            "style": { "fg": "black", "bg": "gray" },
            "offset": { "x": 2, "y": 1 }
        }
    })
}

fn example_inner_area() -> Value {
    json!({
        "constructor": "bordered",
        "title": "inner(area) helper demo",
        "title_alignment": "center",
        "border_type": "rounded",
        "border_style": { "fg": "green" },
        "padding": { "horizontal": 2, "vertical": 1 }
    })
}
