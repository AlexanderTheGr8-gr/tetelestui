use anyhow::{Result, anyhow, bail};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Widget,
};
use serde_json::{Map, Value, json};

use super::style::safe_underline_color;

/// Build a Ratatui `Span<'static>` from either:
///
/// 1. a full schema node:
///    `{ "type": "rSpan", "props": { ... } }`
///
/// 2. a props object directly:
///    `{ "content": "hello", "style": { "fg": "cyan" } }`
///
/// 3. a string shorthand:
///    `"hello"`
pub fn schema_span_from_str(schema: &str) -> Result<Span<'static>> {
    let value: Value = serde_json::from_str(schema)?;
    schema_span_from_value(&value)
}

pub fn schema_span_from_value(value: &Value) -> Result<Span<'static>> {
    match value {
        Value::String(s) => Ok(Span::raw(s.clone())),
        Value::Object(obj)
            if matches!(
                obj.get("type").and_then(Value::as_str),
                Some("RatatuiSpan" | "rSpan")
            ) =>
        {
            let props = obj.get("props").unwrap_or(&Value::Null);
            span_from_props(props)
        }
        Value::Object(_) => span_from_props(value),
        _ => {
            bail!("Span schema must be a string, object props, or {{ type: 'rSpan', props: ... }}")
        }
    }
}

/// Convert Span props into `Span<'static>`.
///
/// Supported direct props:
/// - `constructor`: `"default" | "raw" | "styled" | "from"`
/// - `content` / `text`: string
/// - `style`: style object or color string
/// - `patch_style`: style object or color string
/// - `reset_style`: bool
/// - `calls`: ordered method-call array
///
/// Supported call methods:
/// - `raw`
/// - `styled`
/// - `from`
/// - `content`
/// - `style`
/// - `patch_style`
/// - `reset_style`
///
/// Query/adapter helpers are separate:
/// - `span_width_from_value`
/// - `span_styled_graphemes_from_value`
/// - `schema_span_into_line_from_value`
pub fn span_from_props(props: &Value) -> Result<Span<'static>> {
    if props.is_null() {
        return Ok(Span::default());
    }

    if let Some(s) = props.as_str() {
        return Ok(Span::raw(s.to_owned()));
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("Span props must be an object or string"))?;

    let mut span = match obj
        .get("constructor")
        .and_then(Value::as_str)
        .unwrap_or("raw")
    {
        "default" => Span::default(),
        "raw" => Span::raw(content_from_obj(obj)?.unwrap_or_default()),
        "from" => Span::from(content_from_obj(obj)?.unwrap_or_default()),
        "styled" => Span::styled(
            content_from_obj(obj)?.unwrap_or_default(),
            style_from_json(obj.get("style").unwrap_or(&Value::Null))?,
        ),
        other => bail!("unknown Span constructor `{other}`"),
    };

    // Declarative/simple props, applied before ordered calls.
    if let Some(content) = content_from_obj(obj)? {
        span = span.content(content);
    }

    if let Some(style) = obj.get("style") {
        if obj.get("constructor").and_then(Value::as_str) != Some("styled") {
            span = span.style(style_from_json(style)?);
        }
    }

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

    if let Some(calls) = obj.get("calls") {
        span = apply_span_calls(span, calls)?;
    }

    Ok(span)
}

pub fn render_schema_span(frame: &mut Frame<'_>, area: Rect, props_or_node: &Value) -> Result<()> {
    let span = schema_span_from_value(props_or_node)?;
    frame.render_widget(span, area);
    Ok(())
}

pub fn render_schema_span_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    props_or_node: &Value,
) -> Result<()> {
    let span = schema_span_from_value(props_or_node)?;
    span.render(area, buf);
    Ok(())
}

pub fn span_width_from_str(schema: &str) -> Result<usize> {
    let value: Value = serde_json::from_str(schema)?;
    span_width_from_value(&value)
}

pub fn span_width_from_value(value: &Value) -> Result<usize> {
    Ok(schema_span_from_value(value)?.width())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaStyledGrapheme {
    pub symbol: String,
    pub style: Style,
}

/// JSON-accessible wrapper around `Span::styled_graphemes(base_style)`.
pub fn span_styled_graphemes_from_value(
    value: &Value,
    base_style: Option<&Value>,
) -> Result<Vec<SchemaStyledGrapheme>> {
    let span = schema_span_from_value(value)?;
    let base_style = match base_style {
        Some(value) => style_from_json(value)?,
        None => Style::default(),
    };

    Ok(span
        .styled_graphemes(base_style)
        .map(|g| SchemaStyledGrapheme {
            symbol: g.symbol.to_owned(),
            style: g.style,
        })
        .collect())
}

/// JSON-accessible wrapper around:
/// - `Span::into_left_aligned_line()`
/// - `Span::into_centered_line()`
/// - `Span::into_right_aligned_line()`
///
/// Accepts either:
/// - `{ "type": "rSpan", "props": { ... }, "line_alignment": "center" }`
/// - `{ "content": "hello", "line_alignment": "right" }`
pub fn schema_span_into_line_from_value(value: &Value) -> Result<Line<'static>> {
    let alignment = value
        .as_object()
        .and_then(|obj| obj.get("line_alignment").or_else(|| obj.get("alignment")))
        .and_then(Value::as_str)
        .unwrap_or("left");

    let span = schema_span_from_value(value)?;

    match alignment {
        "left" | "start" => Ok(span.into_left_aligned_line()),
        "center" | "centered" => Ok(span.into_centered_line()),
        "right" | "end" => Ok(span.into_right_aligned_line()),
        other => bail!("unknown Span-to-Line alignment `{other}`"),
    }
}

pub fn schema_span_into_line_from_str(schema: &str) -> Result<Line<'static>> {
    let value: Value = serde_json::from_str(schema)?;
    schema_span_into_line_from_value(&value)
}

/// Export a Span back into a simple JSON shape for debugging/tests.
pub fn span_to_debug_json(span: &Span<'_>) -> Value {
    json!({
        "content": span.content.to_string(),
        "style": style_to_json(span.style),
        "width": span.width()
    })
}

fn apply_span_calls(mut span: Span<'static>, calls: &Value) -> Result<Span<'static>> {
    let calls = calls
        .as_array()
        .ok_or_else(|| anyhow!("Span `calls` must be an array"))?;

    for call in calls {
        let obj = call
            .as_object()
            .ok_or_else(|| anyhow!("each Span call must be an object"))?;

        let method = obj
            .get("method")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("each Span call needs a string `method`"))?;

        match method {
            "raw" => {
                span = Span::raw(required_content(obj, method)?);
            }
            "from" => {
                span = Span::from(required_content(obj, method)?);
            }
            "styled" => {
                let content = required_content(obj, method)?;
                let style = style_from_json(
                    obj.get("style")
                        .ok_or_else(|| anyhow!("Span call `styled` needs `style`"))?,
                )?;
                span = Span::styled(content, style);
            }
            "content" => {
                span = span.content(required_content(obj, method)?);
            }
            "style" => {
                let style = style_from_json(
                    obj.get("style")
                        .ok_or_else(|| anyhow!("Span call `style` needs `style`"))?,
                )?;
                span = span.style(style);
            }
            "patch_style" => {
                let style = style_from_json(
                    obj.get("style")
                        .ok_or_else(|| anyhow!("Span call `patch_style` needs `style`"))?,
                )?;
                span = span.patch_style(style);
            }
            "reset_style" => {
                span = span.reset_style();
            }
            other => bail!("unknown Span method call `{other}`"),
        }
    }

    Ok(span)
}

fn content_from_obj(obj: &Map<String, Value>) -> Result<Option<String>> {
    match obj.get("content").or_else(|| obj.get("text")) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(other) => bail!("Span content/text must be a string, got {other:?}"),
    }
}

fn required_content(obj: &Map<String, Value>, method: &str) -> Result<String> {
    content_from_obj(obj)?.ok_or_else(|| anyhow!("Span call `{method}` needs `content` or `text`"))
}

pub fn style_from_json(value: &Value) -> Result<Style> {
    match value {
        Value::Null => Ok(Style::default()),
        Value::String(_) => Ok(Style::default().fg(color_from_json(value)?)),
        Value::Object(obj) => {
            if obj.get("reset").and_then(Value::as_bool).unwrap_or(false) {
                return Ok(Style::reset());
            }

            let mut style = Style::default();

            if let Some(v) = obj.get("fg").or_else(|| obj.get("foreground")) {
                style = style.fg(color_from_json(v)?);
            }

            if let Some(v) = obj.get("bg").or_else(|| obj.get("background")) {
                style = style.bg(color_from_json(v)?);
            }

            if let Some(v) = obj.get("underline_color") {
                style = safe_underline_color(style, color_from_json(v)?);
            }

            let modifiers = [
                ("bold", Modifier::BOLD),
                ("dim", Modifier::DIM),
                ("italic", Modifier::ITALIC),
                ("underlined", Modifier::UNDERLINED),
                ("slow_blink", Modifier::SLOW_BLINK),
                ("rapid_blink", Modifier::RAPID_BLINK),
                ("reversed", Modifier::REVERSED),
                ("hidden", Modifier::HIDDEN),
                ("crossed_out", Modifier::CROSSED_OUT),
            ];

            for (key, modifier) in modifiers {
                if obj.get(key).and_then(Value::as_bool).unwrap_or(false) {
                    style = style.add_modifier(modifier);
                }
            }

            if let Some(remove) = obj.get("remove_modifiers").and_then(Value::as_array) {
                let mut to_remove = Modifier::empty();
                for item in remove {
                    let name = item
                        .as_str()
                        .ok_or_else(|| anyhow!("remove_modifiers entries must be strings"))?;
                    to_remove |= modifier_from_str(name)?;
                }
                style = style.remove_modifier(to_remove);
            }

            Ok(style)
        }
        _ => bail!("style must be null, a color string, or an object"),
    }
}

fn color_from_json(value: &Value) -> Result<Color> {
    match value {
        Value::String(s) => color_from_str(s),
        Value::Object(obj) => {
            if let Some(rgb) = obj.get("rgb") {
                let arr = rgb
                    .as_array()
                    .ok_or_else(|| anyhow!("rgb color must be an array [r, g, b]"))?;
                if arr.len() != 3 {
                    bail!("rgb color must have exactly 3 entries");
                }
                return Ok(Color::Rgb(
                    json_u8(&arr[0])?,
                    json_u8(&arr[1])?,
                    json_u8(&arr[2])?,
                ));
            }

            if let Some(indexed) = obj.get("indexed") {
                return Ok(Color::Indexed(json_u8(indexed)?));
            }

            bail!("color object must contain `rgb` or `indexed`");
        }
        _ => bail!("color must be a string or object"),
    }
}

fn color_from_str(s: &str) -> Result<Color> {
    match normalize_key(s).as_str() {
        "reset" => Ok(Color::Reset),
        "black" => Ok(Color::Black),
        "red" => Ok(Color::Red),
        "green" => Ok(Color::Green),
        "yellow" => Ok(Color::Yellow),
        "blue" => Ok(Color::Blue),
        "magenta" => Ok(Color::Magenta),
        "cyan" => Ok(Color::Cyan),
        "gray" | "grey" => Ok(Color::Gray),
        "darkgray" | "darkgrey" => Ok(Color::DarkGray),
        "lightred" => Ok(Color::LightRed),
        "lightgreen" => Ok(Color::LightGreen),
        "lightyellow" => Ok(Color::LightYellow),
        "lightblue" => Ok(Color::LightBlue),
        "lightmagenta" => Ok(Color::LightMagenta),
        "lightcyan" => Ok(Color::LightCyan),
        "white" => Ok(Color::White),
        other => bail!("unknown color `{other}`"),
    }
}

fn modifier_from_str(s: &str) -> Result<Modifier> {
    match normalize_key(s).as_str() {
        "bold" => Ok(Modifier::BOLD),
        "dim" => Ok(Modifier::DIM),
        "italic" => Ok(Modifier::ITALIC),
        "underlined" | "underline" => Ok(Modifier::UNDERLINED),
        "slowblink" => Ok(Modifier::SLOW_BLINK),
        "rapidblink" => Ok(Modifier::RAPID_BLINK),
        "reversed" | "reverse" => Ok(Modifier::REVERSED),
        "hidden" => Ok(Modifier::HIDDEN),
        "crossedout" | "crossed" | "strikethrough" => Ok(Modifier::CROSSED_OUT),
        other => bail!("unknown modifier `{other}`"),
    }
}

fn normalize_key(s: &str) -> String {
    s.trim().to_ascii_lowercase().replace(['_', '-', ' '], "")
}

fn json_u8(value: &Value) -> Result<u8> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("expected u8 number, got {value:?}"))?;
    u8::try_from(n).map_err(|_| anyhow!("number {n} does not fit into u8"))
}

fn style_to_json(style: Style) -> Value {
    let mut obj = Map::new();

    if let Some(fg) = style.fg {
        obj.insert("fg".to_string(), color_to_json(fg));
    }
    if let Some(bg) = style.bg {
        obj.insert("bg".to_string(), color_to_json(bg));
    }
    if let Some(underline_color) = style.underline_color {
        obj.insert(
            "underline_color".to_string(),
            color_to_json(underline_color),
        );
    }

    let add = style.add_modifier;
    for (key, modifier) in [
        ("bold", Modifier::BOLD),
        ("dim", Modifier::DIM),
        ("italic", Modifier::ITALIC),
        ("underlined", Modifier::UNDERLINED),
        ("slow_blink", Modifier::SLOW_BLINK),
        ("rapid_blink", Modifier::RAPID_BLINK),
        ("reversed", Modifier::REVERSED),
        ("hidden", Modifier::HIDDEN),
        ("crossed_out", Modifier::CROSSED_OUT),
    ] {
        if add.contains(modifier) {
            obj.insert(key.to_string(), Value::Bool(true));
        }
    }

    Value::Object(obj)
}

fn color_to_json(color: Color) -> Value {
    match color {
        Color::Reset => json!("reset"),
        Color::Black => json!("black"),
        Color::Red => json!("red"),
        Color::Green => json!("green"),
        Color::Yellow => json!("yellow"),
        Color::Blue => json!("blue"),
        Color::Magenta => json!("magenta"),
        Color::Cyan => json!("cyan"),
        Color::Gray => json!("gray"),
        Color::DarkGray => json!("dark_gray"),
        Color::LightRed => json!("light_red"),
        Color::LightGreen => json!("light_green"),
        Color::LightYellow => json!("light_yellow"),
        Color::LightBlue => json!("light_blue"),
        Color::LightMagenta => json!("light_magenta"),
        Color::LightCyan => json!("light_cyan"),
        Color::White => json!("white"),
        Color::Rgb(r, g, b) => json!({ "rgb": [r, g, b] }),
        Color::Indexed(i) => json!({ "indexed": i }),
    }
}
