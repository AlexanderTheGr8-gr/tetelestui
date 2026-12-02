use anyhow::{Context, Result, bail};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Alignment, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Widget,
};
use serde_json::Value;

use super::style::safe_underline_color;

/// Build a Ratatui `Line<'static>` from a JSON string.
///
/// Accepts either a full schema node:
/// `{ "type": "rLine", "props": { ... } }`
///
/// or props directly:
/// `{ "text": "Hello" }`.
pub fn schema_line_from_str(schema: &str) -> Result<Line<'static>> {
    let value: Value = serde_json::from_str(schema).context("invalid Line schema JSON")?;
    schema_line_from_value(&value)
}

/// Build a Ratatui `Line<'static>` from JSON.
pub fn schema_line_from_value(value: &Value) -> Result<Line<'static>> {
    let props = props_object(value)?;
    line_from_props(props)
}

/// Build a Ratatui `Line<'static>` from Line props.
///
/// Supports two schema styles:
///
/// 1. Declarative props:
/// `{ "text": "Hello", "style": { "fg": "yellow" }, "alignment": "center" }`
///
/// 2. Explicit method calls:
/// `{ "calls": [ { "method": "raw", "content": "Hello" }, { "method": "centered" } ] }`
pub fn line_from_props(props: &Value) -> Result<Line<'static>> {
    if let Some(calls) = props.get("calls") {
        return line_from_calls(calls);
    }

    let mut line = if let Some(spans) = props.get("spans") {
        Line::from(spans_from_json(spans)?)
    } else if let Some(span) = props.get("span") {
        Line::from(span_from_json(span)?)
    } else if let Some(content) = string_prop(props, "content")? {
        if let Some(style) = props.get("style") {
            Line::styled(content, style_from_json(style)?)
        } else {
            Line::raw(content)
        }
    } else if let Some(text) = string_prop(props, "text")? {
        if let Some(style) = props.get("style") {
            Line::styled(text, style_from_json(style)?)
        } else {
            Line::raw(text)
        }
    } else {
        Line::default()
    };

    if let Some(spans) = props.get("set_spans") {
        line = line.spans(spans_from_json(spans)?);
    }

    // If constructor did not already consume style, this still matches `.style(...)`.
    if let Some(style) = props.get("style") {
        line = line.style(style_from_json(style)?);
    }

    if let Some(style) = props.get("patch_style") {
        line = line.patch_style(style_from_json(style)?);
    }

    if bool_prop(props, "reset_style")? {
        line = line.reset_style();
    }

    if let Some(alignment) = string_prop(props, "alignment")? {
        line = apply_alignment(line, &alignment)?;
    }

    if let Some(span) = props.get("push_span") {
        line.push_span(span_from_json(span)?);
    }

    if let Some(spans) = props.get("push_spans") {
        for span in spans_from_json(spans)? {
            line.push_span(span);
        }
    }

    Ok(line)
}

/// Render a schema-created Line through a Frame.
pub fn render_schema_line(frame: &mut Frame<'_>, area: Rect, props_or_node: &Value) -> Result<()> {
    let line = schema_line_from_value(props_or_node)?;
    frame.render_widget(line, area);
    Ok(())
}

/// Render a schema-created Line directly into a Buffer.
pub fn render_schema_line_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    props_or_node: &Value,
) -> Result<()> {
    let line = schema_line_from_value(props_or_node)?;
    line.render(area, buf);
    Ok(())
}

/// Build the Line and call `Line::width()`.
pub fn schema_line_width(props_or_node: &Value) -> Result<usize> {
    Ok(schema_line_from_value(props_or_node)?.width())
}

/// Build the Line and convert it into plain text with `String::from(line)`.
pub fn schema_line_to_string(props_or_node: &Value) -> Result<String> {
    Ok(String::from(schema_line_from_value(props_or_node)?))
}

fn line_from_calls(calls: &Value) -> Result<Line<'static>> {
    let calls = calls.as_array().context("Line `calls` must be an array")?;

    let mut line = Line::default();

    for call in calls {
        let obj = call
            .as_object()
            .context("each Line call must be an object")?;
        let method = obj
            .get("method")
            .and_then(Value::as_str)
            .context("Line call requires string `method`")?;

        match method {
            "default" => {
                line = Line::default();
            }
            "raw" => {
                let content = call_string_arg(obj, "content")?;
                line = Line::raw(content);
            }
            "styled" => {
                let content = call_string_arg(obj, "content")?;
                let style = obj
                    .get("style")
                    .map(style_from_json)
                    .transpose()?
                    .unwrap_or_default();
                line = Line::styled(content, style);
            }
            "from_string" | "from_str" | "from" => {
                let content = call_string_arg(obj, "content")?;
                line = Line::from(content);
            }
            "from_span" => {
                let span = obj.get("span").context("from_span requires `span`")?;
                line = Line::from(span_from_json(span)?);
            }
            "from_spans" | "spans" => {
                let spans = obj
                    .get("spans")
                    .context("from_spans/spans requires `spans`")?;
                line = Line::from(spans_from_json(spans)?);
            }
            "set_spans" => {
                let spans = obj.get("spans").context("set_spans requires `spans`")?;
                line = line.spans(spans_from_json(spans)?);
            }
            "style" => {
                let style = obj.get("style").context("style call requires `style`")?;
                line = line.style(style_from_json(style)?);
            }
            "patch_style" => {
                let style = obj
                    .get("style")
                    .context("patch_style call requires `style`")?;
                line = line.patch_style(style_from_json(style)?);
            }
            "reset_style" => {
                line = line.reset_style();
            }
            "alignment" => {
                let alignment = call_string_arg(obj, "alignment")?;
                line = apply_alignment(line, &alignment)?;
            }
            "left_aligned" => {
                line = line.left_aligned();
            }
            "centered" => {
                line = line.centered();
            }
            "right_aligned" => {
                line = line.right_aligned();
            }
            "push_span" => {
                let span = obj.get("span").context("push_span requires `span`")?;
                line.push_span(span_from_json(span)?);
            }
            other => bail!("unsupported Line method `{other}`"),
        }
    }

    Ok(line)
}

fn props_object(value: &Value) -> Result<&Value> {
    if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatatuiLine" | "rLine")
    ) {
        Ok(value.get("props").unwrap_or(&Value::Null))
    } else {
        Ok(value)
    }
}

fn span_from_json(value: &Value) -> Result<Span<'static>> {
    match value {
        Value::String(s) => Ok(Span::raw(s.clone())),
        Value::Object(obj) => {
            let content = obj
                .get("content")
                .or_else(|| obj.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();

            let mut span = if let Some(style) = obj.get("style") {
                Span::styled(content, style_from_json(style)?)
            } else {
                Span::raw(content)
            };

            if let Some(style) = obj.get("patch_style") {
                span = span.patch_style(style_from_json(style)?);
            }

            if obj
                .get("reset_style")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                span = span.reset_style();
            }

            Ok(span)
        }
        _ => bail!("span must be a string or object"),
    }
}

fn spans_from_json(value: &Value) -> Result<Vec<Span<'static>>> {
    let array = value.as_array().context("spans must be an array")?;
    array.iter().map(span_from_json).collect()
}

fn apply_alignment(line: Line<'static>, alignment: &str) -> Result<Line<'static>> {
    match normalized(alignment).as_str() {
        "left" => Ok(line.alignment(Alignment::Left)),
        "center" | "centre" => Ok(line.alignment(Alignment::Center)),
        "right" => Ok(line.alignment(Alignment::Right)),
        other => bail!("unknown Line alignment `{other}`"),
    }
}

fn style_from_json(value: &Value) -> Result<Style> {
    match value {
        Value::String(s) => Ok(Style::default().fg(color_from_str(s)?)),
        Value::Object(obj) => {
            let mut style = Style::default();

            if let Some(fg) = obj.get("fg") {
                style = style.fg(color_from_json(fg)?);
            }
            if let Some(bg) = obj.get("bg") {
                style = style.bg(color_from_json(bg)?);
            }
            if let Some(underline) = obj.get("underline_color") {
                style = safe_underline_color(style, color_from_json(underline)?);
            }

            let mut add = Modifier::empty();
            let mut sub = Modifier::empty();

            modifier_flag(obj, "bold", Modifier::BOLD, &mut add, &mut sub)?;
            modifier_flag(obj, "dim", Modifier::DIM, &mut add, &mut sub)?;
            modifier_flag(obj, "italic", Modifier::ITALIC, &mut add, &mut sub)?;
            modifier_flag(obj, "underlined", Modifier::UNDERLINED, &mut add, &mut sub)?;
            modifier_flag(obj, "slow_blink", Modifier::SLOW_BLINK, &mut add, &mut sub)?;
            modifier_flag(
                obj,
                "rapid_blink",
                Modifier::RAPID_BLINK,
                &mut add,
                &mut sub,
            )?;
            modifier_flag(obj, "reversed", Modifier::REVERSED, &mut add, &mut sub)?;
            modifier_flag(obj, "hidden", Modifier::HIDDEN, &mut add, &mut sub)?;
            modifier_flag(
                obj,
                "crossed_out",
                Modifier::CROSSED_OUT,
                &mut add,
                &mut sub,
            )?;

            if !add.is_empty() {
                style = style.add_modifier(add);
            }
            if !sub.is_empty() {
                style = style.remove_modifier(sub);
            }

            Ok(style)
        }
        _ => bail!("style must be a string color or object"),
    }
}

fn modifier_flag(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    modifier: Modifier,
    add: &mut Modifier,
    sub: &mut Modifier,
) -> Result<()> {
    match obj.get(key) {
        None => Ok(()),
        Some(Value::Bool(true)) => {
            *add |= modifier;
            Ok(())
        }
        Some(Value::Bool(false)) => {
            *sub |= modifier;
            Ok(())
        }
        Some(_) => bail!("style modifier `{key}` must be boolean"),
    }
}

fn color_from_json(value: &Value) -> Result<Color> {
    match value {
        Value::String(s) => color_from_str(s),
        Value::Object(obj) => {
            if let Some(rgb) = obj.get("rgb") {
                let parts = rgb.as_array().context("rgb color must be an array")?;
                if parts.len() != 3 {
                    bail!("rgb color must have exactly 3 numbers");
                }
                return Ok(Color::Rgb(
                    json_u8(&parts[0], "rgb[0]")?,
                    json_u8(&parts[1], "rgb[1]")?,
                    json_u8(&parts[2], "rgb[2]")?,
                ));
            }

            if let Some(indexed) = obj.get("indexed") {
                return Ok(Color::Indexed(json_u8(indexed, "indexed")?));
            }

            bail!("color object must contain `rgb` or `indexed`")
        }
        _ => bail!("color must be a string or object"),
    }
}

fn color_from_str(value: &str) -> Result<Color> {
    Ok(match normalized(value).as_str() {
        "reset" => Color::Reset,
        "black" => Color::Black,
        "red" => Color::Red,
        "green" => Color::Green,
        "yellow" => Color::Yellow,
        "blue" => Color::Blue,
        "magenta" => Color::Magenta,
        "cyan" => Color::Cyan,
        "gray" | "grey" => Color::Gray,
        "darkgray" | "darkgrey" => Color::DarkGray,
        "white" => Color::White,
        "lightred" => Color::LightRed,
        "lightgreen" => Color::LightGreen,
        "lightyellow" => Color::LightYellow,
        "lightblue" => Color::LightBlue,
        "lightmagenta" => Color::LightMagenta,
        "lightcyan" => Color::LightCyan,
        other => bail!("unknown color `{other}`"),
    })
}

fn json_u8(value: &Value, name: &str) -> Result<u8> {
    let n = value
        .as_u64()
        .with_context(|| format!("{name} must be an integer"))?;
    u8::try_from(n).with_context(|| format!("{name} must be between 0 and 255"))
}

fn string_prop(props: &Value, key: &str) -> Result<Option<String>> {
    match props.get(key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => bail!("Line prop `{key}` must be a string"),
    }
}

fn bool_prop(props: &Value, key: &str) -> Result<bool> {
    match props.get(key) {
        None => Ok(false),
        Some(Value::Bool(v)) => Ok(*v),
        Some(_) => bail!("Line prop `{key}` must be boolean"),
    }
}

fn call_string_arg(obj: &serde_json::Map<String, Value>, key: &str) -> Result<String> {
    obj.get(key)
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .with_context(|| format!("Line call requires string `{key}`"))
}

fn normalized(value: &str) -> String {
    value
        .trim()
        .to_ascii_lowercase()
        .replace(['-', '_', ' '], "")
}
