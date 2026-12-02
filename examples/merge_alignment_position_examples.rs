use anyhow::{Result, anyhow};
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::symbols::border;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use serde_json::{Value, json};
use tetelestui::builders::{
    alignment::alignment_from_value, border_set::border_set_from_value,
    borders::borders_from_value, color::color_from_value,
    merge_strategy::merge_strategy_from_value, modifier::modifier_from_value,
    padding::padding_from_value, position::title_position_from_value, style::style_from_value,
};

fn main() -> Result<()> {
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
    let area = frame.area();
    let [top, bottom] = Layout::vertical([Constraint::Length(9), Constraint::Fill(1)]).areas(area);

    render_schema_driven_block(frame, top).expect("schema block should build");
    render_schema_values_panel(frame, bottom).expect("schema values panel should build");
}

fn render_schema_driven_block(frame: &mut ratatui::Frame<'_>, area: Rect) -> Result<()> {
    let schema = json!({
        "block": {
            "title": {
                "spans": [
                    { "content": " schema primitives ", "style": { "fg": "black", "bg": "cyan", "bold": true } },
                    { "content": " MergeStrategy + Alignment + Position ", "style": { "fg": "yellow", "italic": true } }
                ]
            },
            "title_alignment": "center",
            "title_position": "bottom",
            "borders": ["top", "left", "right", "bottom"],
            "border_set": "rounded",
            "border_style": { "fg": "cyan", "bold": true },
            "style": { "bg": "black" },
            "padding": { "horizontal": 2, "vertical": 1 },
            "merge_borders": "exact"
        },
        "content": {
            "alignment": "center",
            "text_color": "light_green",
            "modifier": ["bold"],
            "lines": [
                "This example uses every primitive schema builder created so far.",
                "Block title_alignment uses Alignment; title_position uses Position.",
                "The block also uses Borders, Padding, border::Set, Style, Color, Modifier, and MergeStrategy."
            ]
        }
    });

    let block_schema = schema
        .get("block")
        .ok_or_else(|| anyhow!("missing block schema"))?;
    let content_schema = schema
        .get("content")
        .ok_or_else(|| anyhow!("missing content schema"))?;

    let block = block_from_schema(block_schema)?;
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let paragraph = paragraph_from_schema(content_schema)?;
    frame.render_widget(paragraph, inner);

    // Draw a second block that intentionally overlaps the first block's lower-right
    // area, so the selected MergeStrategy is exercised by the renderer.
    let overlay = json!({
        "title": "overlay exact merge",
        "title_alignment": "right",
        "title_position": "top",
        "borders": "all",
        "border_set": "thick",
        "border_style": { "fg": "yellow" },
        "padding": { "left": 1, "right": 1 },
        "merge_borders": { "strategy": "exact" }
    });

    let overlay_area = Rect::new(area.x + area.width.saturating_sub(32), area.y + 4, 30, 4);
    frame.render_widget(block_from_schema(&overlay)?, overlay_area);

    Ok(())
}

fn render_schema_values_panel(frame: &mut ratatui::Frame<'_>, area: Rect) -> Result<()> {
    let schema = json!({
        "outer_border_set": {
            "top_left": "╔", "top_right": "╗", "bottom_left": "╚", "bottom_right": "╝",
            "vertical_left": "║", "vertical_right": "║", "horizontal_top": "═", "horizontal_bottom": "═"
        },
        "outer_borders": "all",
        "outer_padding": { "symmetric": [1, 0] },
        "outer_style": { "fg": "white" },
        "outer_border_style": { "fg": { "rgb": [190, 120, 255] }, "bold": true },
        "title_alignment": { "alignment": "left" },
        "title_position": { "position": "top" },
        "merge_borders": { "merge_strategy": "fuzzy" },
        "note_style": { "fg": "gray", "italic": true },
        "note_modifier": { "underlined": true }
    });

    let title_alignment = alignment_from_value(&schema["title_alignment"])?;
    let title_position = title_position_from_value(&schema["title_position"])?;
    let merge_strategy = merge_strategy_from_value(&schema["merge_borders"])?;
    let note_style = style_from_value(&schema["note_style"])?
        .add_modifier(modifier_from_value(&schema["note_modifier"])?);

    let block = Block::bordered()
        .title(Line::from(vec![
            Span::styled(" direct primitive-builder values ", note_style),
            Span::styled(
                " q to quit ",
                Style::default().fg(color_from_value(&json!("cyan"))?),
            ),
        ]))
        .title_alignment(title_alignment)
        .title_position(title_position)
        .borders(borders_from_value(&schema["outer_borders"])? | Borders::TOP)
        .border_set(border_set_from_value(&schema["outer_border_set"])?)
        .padding(padding_from_value(&schema["outer_padding"])?)
        .style(style_from_value(&schema["outer_style"])?)
        .border_style(style_from_value(&schema["outer_border_style"])?)
        .merge_borders(merge_strategy);

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let text = vec![
        Line::from("All primitive builders are used as real values, not mocked strings."),
        Line::from("The lower block uses a custom border::Set object and fuzzy merge strategy."),
    ];
    frame.render_widget(Paragraph::new(text), inner);

    Ok(())
}

fn block_from_schema(schema: &Value) -> Result<Block<'static>> {
    let title = line_from_schema(schema.get("title").unwrap_or(&json!("schema block")))?;

    let mut block = Block::new()
        .title(title)
        .title_alignment(alignment_from_value(
            schema.get("title_alignment").unwrap_or(&json!("left")),
        )?)
        .title_position(title_position_from_value(
            schema.get("title_position").unwrap_or(&json!("top")),
        )?)
        .borders(borders_from_value(
            schema.get("borders").unwrap_or(&json!("all")),
        )?)
        .border_set(border_set_from_value(
            schema.get("border_set").unwrap_or(&json!("plain")),
        )?)
        .padding(padding_from_value(
            schema.get("padding").unwrap_or(&json!(null)),
        )?)
        .merge_borders(merge_strategy_from_value(
            schema.get("merge_borders").unwrap_or(&json!("replace")),
        )?);

    if let Some(style) = schema.get("style") {
        block = block.style(style_from_value(style)?);
    }
    if let Some(style) = schema.get("border_style") {
        block = block.border_style(style_from_value(style)?);
    }

    Ok(block)
}

fn paragraph_from_schema(schema: &Value) -> Result<Paragraph<'static>> {
    let alignment = alignment_from_value(schema.get("alignment").unwrap_or(&json!("left")))?;
    let color = color_from_value(schema.get("text_color").unwrap_or(&json!("white")))?;
    let modifier = modifier_from_value(schema.get("modifier").unwrap_or(&json!([])))?;

    let style = Style::default().fg(color).add_modifier(modifier);
    let lines = schema
        .get("lines")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("content.lines must be an array"))?
        .iter()
        .map(|line| Line::styled(line.as_str().unwrap_or_default().to_owned(), style))
        .collect::<Vec<_>>();

    Ok(Paragraph::new(lines).alignment(alignment))
}

fn line_from_schema(value: &Value) -> Result<Line<'static>> {
    if let Some(text) = value.as_str() {
        return Ok(Line::from(text.to_owned()));
    }

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("line schema must be string or object"))?;

    let mut line = if let Some(spans) = obj.get("spans").and_then(Value::as_array) {
        let spans = spans
            .iter()
            .map(span_from_schema)
            .collect::<Result<Vec<_>>>()?;
        Line::from(spans)
    } else {
        Line::from(
            obj.get("content")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        )
    };

    if let Some(alignment) = obj.get("alignment") {
        line = line.alignment(alignment_from_value(alignment)?);
    }
    if let Some(style) = obj.get("style") {
        line = line.style(style_from_value(style)?);
    }

    Ok(line)
}

fn span_from_schema(value: &Value) -> Result<Span<'static>> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("span schema must be object"))?;
    let content = obj
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let style = obj
        .get("style")
        .map(style_from_value)
        .transpose()?
        .unwrap_or_default();
    Ok(Span::styled(content, style))
}
