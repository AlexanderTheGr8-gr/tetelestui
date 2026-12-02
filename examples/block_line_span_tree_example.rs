use anyhow::{Context, Result, anyhow, bail};
use ratatui::{
    crossterm::event::{self, Event, KeyCode, KeyEventKind},
    layout::Rect,
    text::Line,
};
use serde_json::{Value, json};
use tetelestui::builders::{block, line, span};
use tetelestui::schema::load_example_schema_or;

fn main() -> anyhow::Result<()> {
    let mut terminal = ratatui::init();
    let result = run(&mut terminal);
    ratatui::restore();

    result
}

fn run(terminal: &mut ratatui::DefaultTerminal) -> Result<()> {
    let schema = demo_schema();

    loop {
        terminal.draw(|frame| {
            let area = frame.area();
            render_tree(frame, area, &schema).expect("schema render failed");
        })?;

        if let Event::Key(key) = event::read()? {
            if key.kind == KeyEventKind::Press && key.code == KeyCode::Char('q') {
                break;
            }
        }
    }

    Ok(())
}

fn demo_schema() -> Value {
    load_example_schema_or("block_line_span_tree", fallback_demo_schema)
}

fn fallback_demo_schema() -> Value {
    json!({
        "type": "rBlock",
        "id": "root_block",
        "props": {
            "constructor": "bordered",
            "title": {
                "spans": [
                    { "content": " tetelestui ", "style": { "fg": "cyan", "bold": true } },
                    { "content": "Block + Line + Span tree", "style": { "fg": "yellow" } }
                ],
                "alignment": "center"
            },
            "title_alignment": "center",
            "border_type": "rounded",
            "border_style": { "fg": "cyan" },
            "padding": { "horizontal": 2, "vertical": 1 }
        },
        "children": [
            {
                "type": "rLine",
                "id": "line_1",
                "props": { "alignment": "left" },
                "children": [
                    { "type": "rSpan", "props": { "content": "Name: ", "style": { "fg": "white", "bold": true } } },
                    { "type": "rSpan", "props": { "content": "Alex", "style": { "fg": "light_green" } } }
                ]
            },
            {
                "type": "rLine",
                "id": "line_2",
                "props": { "alignment": "left" },
                "children": [
                    { "type": "rSpan", "props": { "content": "Status: ", "style": { "fg": "white", "bold": true } } },
                    { "type": "rSpan", "props": { "content": "schema children rendered inside Block::inner()", "style": { "fg": "cyan" } } }
                ]
            },
            {
                "type": "rLine",
                "id": "line_3",
                "props": {
                    "spans": [
                        { "content": "This line uses normal Line.props.spans instead of children. ", "style": { "fg": "gray" } },
                        { "content": "Both forms are normalized by the example runtime.", "style": { "fg": "yellow", "italic": true } }
                    ]
                }
            },
            {
                "type": "rLine",
                "id": "line_4",
                "props": { "alignment": "center" },
                "children": [
                    { "type": "rSpan", "props": { "content": "Press q to quit", "style": { "fg": "magenta", "bold": true } } }
                ]
            }
        ]
    })
}

fn render_tree(frame: &mut ratatui::Frame<'_>, area: Rect, node: &Value) -> Result<()> {
    let node_type = node
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("schema node requires string `type`"))?;

    match node_type {
        "Block" => render_block_node(frame, area, node),
        "Line" => {
            let line = line_node_to_line(node)?;
            frame.render_widget(line, area);
            Ok(())
        }
        "Span" => {
            let span = span::schema_span_from_value(node)?;
            frame.render_widget(span, area);
            Ok(())
        }
        other => bail!("unsupported node type `{other}`"),
    }
}

fn render_block_node(frame: &mut ratatui::Frame<'_>, area: Rect, node: &Value) -> Result<()> {
    let block_widget = block::schema_block_from_value(node)?;
    let inner = block_widget.inner(area);

    frame.render_widget(block_widget, area);

    let children = node
        .get("children")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    for (i, child) in children.iter().enumerate() {
        let y = inner.y + i as u16;
        if y >= inner.y.saturating_add(inner.height) {
            break;
        }

        let child_area = Rect {
            x: inner.x,
            y,
            width: inner.width,
            height: 1,
        };

        render_tree(frame, child_area, child)?;
    }

    Ok(())
}

fn line_node_to_line(node: &Value) -> Result<Line<'static>> {
    let children = node
        .get("children")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    if children.is_empty() {
        return line::schema_line_from_value(node);
    }

    let mut props = node.get("props").cloned().unwrap_or_else(|| json!({}));

    let props_obj = props
        .as_object_mut()
        .context("Line props must be an object when Line has Span children")?;

    let mut span_props = Vec::new();

    for child in children {
        let child_type = child
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("Line child requires string `type`"))?;

        if child_type != "Span" {
            bail!("Line children must be Span nodes, got `{child_type}`");
        }

        // Validate that the Span child is acceptable to the Span builder.
        let _ = span::schema_span_from_value(child)?;

        // The current Line builder accepts span props, not full `{ type: 'Span', props: ... }` nodes.
        span_props.push(child.get("props").cloned().unwrap_or_else(|| json!({})));
    }

    props_obj.insert("spans".to_string(), Value::Array(span_props));

    line::schema_line_from_value(&json!({
        "type": "rLine",
        "props": props
    }))
}
