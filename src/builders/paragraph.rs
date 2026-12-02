use anyhow::{Result, bail};
use ratatui::{
    buffer::Buffer,
    layout::{Position, Rect},
    text::{Line, Text},
    widgets::{Block, Paragraph, Widget, Wrap},
};
use serde_json::Value;

use crate::builders::{
    alignment::alignment_from_value,
    block::{borrowed_schema_block_from_value, schema_block_from_value},
    line::schema_line_from_value,
    style::style_from_value,
};

/// Build a Paragraph from either a full node:
/// { "type": "rParagraph", "props": { ... } }
/// or directly from props:
/// { "text": "...", "wrap": { "trim": true } }
pub fn paragraph_from_schema(schema_or_props: &Value) -> Result<Paragraph<'static>> {
    let props = schema_or_props.get("props").unwrap_or(schema_or_props);
    paragraph_from_props(props)
}

pub fn paragraph_from_props(props: &Value) -> Result<Paragraph<'static>> {
    paragraph_from_props_with(props, schema_block_from_value)
}

pub(crate) fn borrowed_paragraph_from_schema(value: &Value) -> Result<Paragraph<'_>> {
    paragraph_from_props_with(
        value.get("props").unwrap_or(value),
        borrowed_schema_block_from_value,
    )
}

fn paragraph_from_props_with<'a, 'v>(
    props: &'v Value,
    build_block: impl Fn(&'v Value) -> Result<Block<'a>>,
) -> Result<Paragraph<'a>> {
    if props.is_null() {
        return Ok(Paragraph::new(""));
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("Paragraph props must be an object"))?;

    let empty_text = Value::String(String::new());
    let text_value = obj
        .get("text")
        .or_else(|| obj.get("content"))
        .or_else(|| obj.get("lines"))
        .unwrap_or(&empty_text);

    let text: Text<'a> = text_from_value(text_value)?;
    let mut paragraph = Paragraph::new(text);

    paragraph = apply_paragraph_props_with(paragraph, props, build_block)?;
    Ok(paragraph)
}

pub fn apply_paragraph_props(
    paragraph: Paragraph<'static>,
    props: &Value,
) -> Result<Paragraph<'static>> {
    apply_paragraph_props_with(paragraph, props, schema_block_from_value)
}

fn apply_paragraph_props_with<'a, 'v>(
    mut paragraph: Paragraph<'a>,
    props: &'v Value,
    build_block: impl Fn(&'v Value) -> Result<Block<'a>>,
) -> Result<Paragraph<'a>> {
    let obj = props
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("Paragraph props must be an object"))?;

    if let Some(block) = obj.get("block") {
        paragraph = paragraph.block(build_block(block)?);
    }

    if let Some(style) = obj.get("style") {
        paragraph = paragraph.style(style_from_value(style)?);
    }

    if let Some(wrap) = obj.get("wrap") {
        paragraph = paragraph.wrap(wrap_from_value(wrap)?);
    }

    if let Some(scroll) = obj.get("scroll") {
        paragraph = paragraph.scroll(scroll_from_value(scroll)?);
    }

    if let Some(alignment) = obj.get("alignment") {
        paragraph = paragraph.alignment(alignment_from_value(alignment)?);
    }

    if let Some(calls) = obj.get("calls") {
        let calls = calls
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("Paragraph calls must be an array"))?;

        for call in calls {
            let method = call
                .get("method")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("Paragraph call requires method"))?;

            paragraph = match method.to_ascii_lowercase().as_str() {
                "block" => paragraph.block(build_block(
                    call.get("block")
                        .or_else(|| call.get("value"))
                        .ok_or_else(|| {
                            anyhow::anyhow!("Paragraph block call requires block/value")
                        })?,
                )?),
                "style" => paragraph.style(style_from_value(
                    call.get("style")
                        .or_else(|| call.get("value"))
                        .ok_or_else(|| {
                            anyhow::anyhow!("Paragraph style call requires style/value")
                        })?,
                )?),
                "wrap" => paragraph.wrap(wrap_from_value(
                    call.get("wrap")
                        .or_else(|| call.get("value"))
                        .ok_or_else(|| {
                            anyhow::anyhow!("Paragraph wrap call requires wrap/value")
                        })?,
                )?),
                "scroll" => paragraph.scroll(scroll_from_value(
                    call.get("scroll")
                        .or_else(|| call.get("value"))
                        .ok_or_else(|| {
                            anyhow::anyhow!("Paragraph scroll call requires scroll/value")
                        })?,
                )?),
                "alignment" => paragraph.alignment(alignment_from_value(
                    call.get("alignment")
                        .or_else(|| call.get("value"))
                        .ok_or_else(|| {
                            anyhow::anyhow!("Paragraph alignment call requires alignment/value")
                        })?,
                )?),
                "left_aligned" => paragraph.left_aligned(),
                "centered" => paragraph.centered(),
                "right_aligned" => paragraph.right_aligned(),
                other => bail!("unknown Paragraph method `{other}`"),
            };
        }
    }

    Ok(paragraph)
}

pub fn text_from_value(value: &Value) -> Result<Text<'static>> {
    if value.is_null() {
        return Ok(Text::raw(""));
    }

    if let Some(s) = value.as_str() {
        return Ok(Text::raw(s.to_owned()));
    }

    if let Some(arr) = value.as_array() {
        if is_span_shorthand(arr) {
            let line = schema_line_from_value(&serde_json::json!({"spans": arr}))?;
            return Ok(Text::from(line));
        }
        let mut lines = Vec::with_capacity(arr.len());
        for item in arr {
            lines.push(line_from_value(item)?);
        }
        return Ok(Text::from(lines));
    }

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("Text must be string, array, or object"))?;

    if let Some(raw) = obj.get("raw").or_else(|| obj.get("text")) {
        let s = raw
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("Text raw/text must be a string"))?;
        let mut text = Text::raw(s.to_owned());
        if let Some(style) = obj.get("style") {
            text = text.style(style_from_value(style)?);
        }
        if let Some(alignment) = obj.get("alignment") {
            text = text.alignment(alignment_from_value(alignment)?);
        }
        return Ok(text);
    }

    if let Some(lines) = obj.get("lines") {
        let arr = lines
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("Text lines must be an array"))?;
        let mut parsed = Vec::with_capacity(arr.len());
        for line in arr {
            parsed.push(line_from_value(line)?);
        }
        let mut text = Text::from(parsed);
        if let Some(style) = obj.get("style") {
            text = text.style(style_from_value(style)?);
        }
        if let Some(alignment) = obj.get("alignment") {
            text = text.alignment(alignment_from_value(alignment)?);
        }
        return Ok(text);
    }

    bail!("Text object requires raw/text or lines")
}

fn is_span_shorthand(items: &[Value]) -> bool {
    !items.is_empty()
        && items.iter().all(|item| {
            item.as_object()
                .map(|obj| {
                    (obj.contains_key("content") || obj.contains_key("text"))
                        && !obj.contains_key("spans")
                        && !obj.contains_key("lines")
                })
                .unwrap_or(false)
        })
}

fn line_from_value(value: &Value) -> Result<Line<'static>> {
    if let Some(s) = value.as_str() {
        return Ok(Line::from(s.to_owned()));
    }

    schema_line_from_value(value)
}

pub fn wrap_from_value(value: &Value) -> Result<Wrap> {
    if let Some(trim) = value.as_bool() {
        return Ok(Wrap { trim });
    }

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("Wrap must be bool or object"))?;

    Ok(Wrap {
        trim: obj.get("trim").and_then(Value::as_bool).unwrap_or(false),
    })
}

pub fn scroll_from_value(value: &Value) -> Result<(u16, u16)> {
    if value.is_null() {
        return Ok((0, 0));
    }

    if let Some(arr) = value.as_array() {
        if arr.len() != 2 {
            bail!("Paragraph scroll array must be [y, x]");
        }
        return Ok((
            u16_from_value(&arr[0], "scroll[0]")?,
            u16_from_value(&arr[1], "scroll[1]")?,
        ));
    }

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("Paragraph scroll must be [y,x] or object"))?;

    let y = obj
        .get("y")
        .or_else(|| obj.get("vertical"))
        .map_or(Ok(0), |v| u16_from_value(v, "scroll.y"))?;
    let x = obj
        .get("x")
        .or_else(|| obj.get("horizontal"))
        .map_or(Ok(0), |v| u16_from_value(v, "scroll.x"))?;
    Ok((y, x))
}

pub fn render_schema_paragraph_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
) -> Result<()> {
    let paragraph = borrowed_paragraph_from_schema(schema_or_props)?;
    Widget::render(paragraph, area, buf);
    Ok(())
}

pub fn paragraph_line_count(_paragraph: &Paragraph<'static>, _width: u16) -> Result<usize> {
    bail!(
        "Paragraph::line_count is feature-gated in ratatui; enable unstable-rendered-line-info and add a cfg-specific helper if needed"
    )
}

pub fn paragraph_line_width(_paragraph: &Paragraph<'static>) -> Result<usize> {
    bail!(
        "Paragraph::line_width is feature-gated in ratatui; enable unstable-rendered-line-info and add a cfg-specific helper if needed"
    )
}

fn u16_from_value(value: &Value, label: &str) -> Result<u16> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow::anyhow!("{label} must be a non-negative integer"))?;

    if n > u16::MAX as u64 {
        bail!("{label} must be <= {}", u16::MAX);
    }

    Ok(n as u16)
}
