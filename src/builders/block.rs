//! Schema builder for `ratatui::widgets::Block`.
//!
//! This file does not modify Ratatui widgets. It is an adapter that turns JSON
//! props into normal `Block` builder-method calls.
//!
//! Supported Block hooks:
//! - `constructor`: "new" | "bordered"
//! - `title`, `title_top`, `title_bottom`
//! - `titles`: ordered array of title calls
//! - `title_style`
//! - `title_alignment`
//! - `title_position`
//! - `border_style`
//! - `style`
//! - `borders`
//! - `border_type`
//! - `border_set`
//! - `padding`
//! - `merge_borders`
//! - public helper for `inner(area)` via `schema_block_inner`

use anyhow::{Context, Result, anyhow, bail};
use ratatui::layout::{Alignment, Offset, Rect};
use ratatui::style::{Color, Modifier, Style, Styled, Stylize};
use ratatui::symbols::{border, merge::MergeStrategy};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Padding, TitlePosition, Widget};
use ratatui::{Frame, buffer::Buffer};
use serde_json::Value;

/// Builds a [`Block`] from a JSON string containing either a node:
///
/// ```json
/// { "type": "rBlock", "props": { "constructor": "bordered" } }
/// ```
///
/// or directly the props object:
///
/// ```json
/// { "constructor": "bordered" }
/// ```
pub fn schema_block_from_str(schema: &str) -> Result<Block<'static>> {
    let value: Value = serde_json::from_str(schema).context("invalid Block schema JSON")?;
    schema_block_from_value(&value)
}

/// Builds a [`Block`] from a JSON value containing either `{ type, props }` or props directly.
pub fn schema_block_from_value(value: &Value) -> Result<Block<'static>> {
    block_from_value_with(value, static_str_field)
}

/// The runtime borrows custom border symbols only until the widget is rendered.
pub(crate) fn borrowed_schema_block_from_value(value: &Value) -> Result<Block<'_>> {
    block_from_value_with(value, borrowed_str_field)
}

fn block_from_value_with<'a, 'v>(
    value: &'v Value,
    symbol: impl Fn(&'v serde_json::Map<String, Value>, &str) -> Result<&'a str>,
) -> Result<Block<'a>> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatatuiBlock" | "rBlock")
    ) {
        let Some(props) = value.get("props") else {
            return Ok(Block::new());
        };
        props
    } else {
        value
    };

    block_from_props_with(props, symbol)
}

/// Builds a [`Block`] from only the props object.
pub fn block_from_props(props: &Value) -> Result<Block<'static>> {
    block_from_props_with(props, static_str_field)
}

fn block_from_props_with<'a, 'v>(
    props: &'v Value,
    symbol: impl Fn(&'v serde_json::Map<String, Value>, &str) -> Result<&'a str>,
) -> Result<Block<'a>> {
    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("Block props must be an object"))?;

    let constructor = obj
        .get("constructor")
        .and_then(Value::as_str)
        .unwrap_or("new");

    let mut block = match constructor {
        "new" | "default" => Block::new(),
        "bordered" => Block::bordered(),
        other => bail!("unknown Block constructor `{other}`"),
    };

    // Simple single-call hooks.
    if let Some(v) = obj.get("title") {
        for line in one_or_many_lines(v, "title")? {
            let line: Line<'a> = line;
            block = block.title(line);
        }
    }

    if let Some(v) = obj.get("title_top") {
        for line in one_or_many_lines(v, "title_top")? {
            let line: Line<'a> = line;
            block = block.title_top(line);
        }
    }

    if let Some(v) = obj.get("title_bottom") {
        for line in one_or_many_lines(v, "title_bottom")? {
            let line: Line<'a> = line;
            block = block.title_bottom(line);
        }
    }

    // Ordered title calls. This is the most exact schema representation because
    // `Block` supports repeated title calls and order matters.
    if let Some(v) = obj.get("titles") {
        let titles = v
            .as_array()
            .ok_or_else(|| anyhow!("Block `titles` must be an array"))?;

        for title in titles {
            let title_obj = title
                .as_object()
                .ok_or_else(|| anyhow!("each Block `titles` item must be an object"))?;

            let method = title_obj
                .get("method")
                .or_else(|| title_obj.get("call"))
                .and_then(Value::as_str)
                .unwrap_or("title");

            let line_value = title_obj
                .get("line")
                .or_else(|| title_obj.get("text"))
                .ok_or_else(|| anyhow!("Block title item requires `line` or `text`"))?;

            let line: Line<'a> = line_from_json(line_value)?;

            block = match method {
                "title" => block.title(line),
                "title_top" | "top" => block.title_top(line),
                "title_bottom" | "bottom" => block.title_bottom(line),
                other => bail!("unknown Block title method `{other}`"),
            };
        }
    }

    if let Some(v) = obj.get("title_style") {
        block = block.title_style(style_from_json(v)?);
    }

    if let Some(v) = obj.get("title_alignment") {
        block = block.title_alignment(alignment_from_json(v)?);
    }

    if let Some(v) = obj.get("title_position") {
        block = block.title_position(title_position_from_json(v)?);
    }

    if let Some(v) = obj.get("border_style") {
        block = block.border_style(style_from_json(v)?);
    }

    if let Some(v) = obj.get("style") {
        block = block.style(style_from_json(v)?);
    }

    if let Some(v) = obj.get("borders") {
        block = block.borders(borders_from_json(v)?);
    }

    if let Some(v) = obj.get("border_type") {
        block = block.border_type(border_type_from_json(v)?);
    }

    if let Some(v) = obj.get("border_set") {
        block = block.border_set(border_set_from_json(v, symbol)?);
    }

    if let Some(v) = obj.get("padding") {
        block = block.padding(padding_from_json(v)?);
    }

    if let Some(v) = obj.get("merge_borders") {
        block = block.merge_borders(merge_strategy_from_json(v)?);
    }

    Ok(block)
}

/// Calls the public `Block::inner(area)` functionality from schema props.
pub fn schema_block_inner(props_or_node: &Value, area: Rect) -> Result<Rect> {
    Ok(borrowed_schema_block_from_value(props_or_node)?.inner(area))
}

/// Render helper when the schema runtime wants to render a Block directly into a frame.
pub fn render_schema_block(frame: &mut Frame<'_>, area: Rect, props_or_node: &Value) -> Result<()> {
    let block = borrowed_schema_block_from_value(props_or_node)?;
    frame.render_widget(block, area);
    Ok(())
}

/// Render helper when the caller already has a buffer.
pub fn render_schema_block_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    props_or_node: &Value,
) -> Result<()> {
    let block = borrowed_schema_block_from_value(props_or_node)?;
    Widget::render(block, area, buf);
    Ok(())
}

fn one_or_many_lines(v: &Value, key: &str) -> Result<Vec<Line<'static>>> {
    if let Some(arr) = v.as_array() {
        if is_span_shorthand(arr) {
            return Ok(vec![
                line_from_json(&serde_json::json!({"spans": arr}))
                    .with_context(|| format!("invalid Block `{key}` span shorthand"))?,
            ]);
        }
        arr.iter()
            .map(line_from_json)
            .collect::<Result<Vec<_>>>()
            .with_context(|| format!("invalid Block `{key}` line array"))
    } else {
        Ok(vec![
            line_from_json(v).with_context(|| format!("invalid Block `{key}` line"))?,
        ])
    }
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

fn line_from_json(v: &Value) -> Result<Line<'static>> {
    if let Some(s) = v.as_str() {
        return Ok(Line::from(s.to_owned()));
    }

    let obj = v
        .as_object()
        .ok_or_else(|| anyhow!("line must be a string or object"))?;

    let mut line = if let Some(spans) = obj.get("spans") {
        let spans = spans
            .as_array()
            .ok_or_else(|| anyhow!("line.spans must be an array"))?;

        let parsed_spans = spans
            .iter()
            .map(span_from_json)
            .collect::<Result<Vec<_>>>()?;

        Line::from(parsed_spans)
    } else {
        let text = obj
            .get("text")
            .or_else(|| obj.get("content"))
            .and_then(Value::as_str)
            .unwrap_or_default();

        Line::from(text.to_owned())
    };

    if let Some(v) = obj.get("style") {
        line = line.style(style_from_json(v)?);
    }

    if let Some(v) = obj.get("alignment") {
        line = line.alignment(alignment_from_json(v)?);
    }

    Ok(line)
}

fn span_from_json(v: &Value) -> Result<Span<'static>> {
    if let Some(s) = v.as_str() {
        return Ok(Span::raw(s.to_owned()));
    }

    let obj = v
        .as_object()
        .ok_or_else(|| anyhow!("span must be a string or object"))?;

    let text = obj
        .get("text")
        .or_else(|| obj.get("content"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();

    if let Some(v) = obj.get("style") {
        Ok(Span::styled(text, style_from_json(v)?))
    } else {
        Ok(Span::raw(text))
    }
}

fn alignment_from_json(v: &Value) -> Result<Alignment> {
    let s = expect_str(v, "alignment")?;
    match normalized(s).as_str() {
        "left" => Ok(Alignment::Left),
        "center" | "centre" => Ok(Alignment::Center),
        "right" => Ok(Alignment::Right),
        other => bail!("unknown alignment `{other}`"),
    }
}

fn title_position_from_json(v: &Value) -> Result<TitlePosition> {
    let s = expect_str(v, "title_position")?;
    match normalized(s).as_str() {
        "top" => Ok(TitlePosition::Top),
        "bottom" => Ok(TitlePosition::Bottom),
        other => bail!("unknown title_position `{other}`"),
    }
}

fn borders_from_json(v: &Value) -> Result<Borders> {
    if let Some(s) = v.as_str() {
        let s = normalized(s);
        return match s.as_str() {
            "none" => Ok(Borders::NONE),
            "all" => Ok(Borders::ALL),
            _ => parse_border_parts(s.split(['|', ',', ' ']).filter(|p| !p.is_empty())),
        };
    }

    if let Some(arr) = v.as_array() {
        return parse_border_parts(
            arr.iter()
                .map(|item| expect_str(item, "borders[]"))
                .collect::<Result<Vec<_>>>()?
                .into_iter(),
        );
    }

    if let Some(obj) = v.as_object() {
        let mut borders = Borders::NONE;
        if obj.get("top").and_then(Value::as_bool).unwrap_or(false) {
            borders |= Borders::TOP;
        }
        if obj.get("right").and_then(Value::as_bool).unwrap_or(false) {
            borders |= Borders::RIGHT;
        }
        if obj.get("bottom").and_then(Value::as_bool).unwrap_or(false) {
            borders |= Borders::BOTTOM;
        }
        if obj.get("left").and_then(Value::as_bool).unwrap_or(false) {
            borders |= Borders::LEFT;
        }
        return Ok(borders);
    }

    bail!("borders must be a string, array, or object")
}

fn parse_border_parts<'a>(parts: impl IntoIterator<Item = &'a str>) -> Result<Borders> {
    let mut borders = Borders::NONE;
    for part in parts {
        match normalized(part).as_str() {
            "none" => {}
            "all" => borders |= Borders::ALL,
            "top" => borders |= Borders::TOP,
            "right" => borders |= Borders::RIGHT,
            "bottom" => borders |= Borders::BOTTOM,
            "left" => borders |= Borders::LEFT,
            other => bail!("unknown border flag `{other}`"),
        }
    }
    Ok(borders)
}

fn border_type_from_json(v: &Value) -> Result<BorderType> {
    let s = expect_str(v, "border_type")?;
    match normalized(s).as_str() {
        "plain" => Ok(BorderType::Plain),
        "rounded" => Ok(BorderType::Rounded),
        "double" => Ok(BorderType::Double),
        "thick" => Ok(BorderType::Thick),
        "quadrantinside" | "quadrant_inside" | "quadrant-inside" => Ok(BorderType::QuadrantInside),
        "quadrantoutside" | "quadrant_outside" | "quadrant-outside" => {
            Ok(BorderType::QuadrantOutside)
        }
        other => bail!("unknown border_type `{other}`"),
    }
}

fn border_set_from_json<'a, 'v>(
    v: &'v Value,
    symbol: impl Fn(&'v serde_json::Map<String, Value>, &str) -> Result<&'a str>,
) -> Result<border::Set<'a>> {
    if let Some(s) = v.as_str() {
        return match normalized(s).as_str() {
            "plain" => Ok(border::PLAIN),
            "rounded" => Ok(border::ROUNDED),
            "double" => Ok(border::DOUBLE),
            "thick" => Ok(border::THICK),
            "quadrantinside" | "quadrant_inside" | "quadrant-inside" => Ok(border::QUADRANT_INSIDE),
            "quadrantoutside" | "quadrant_outside" | "quadrant-outside" => {
                Ok(border::QUADRANT_OUTSIDE)
            }
            other => bail!("unknown border_set `{other}`"),
        };
    }

    let obj = v
        .as_object()
        .ok_or_else(|| anyhow!("border_set must be a string or object"))?;

    Ok(border::Set {
        top_left: symbol(obj, "top_left")?,
        top_right: symbol(obj, "top_right")?,
        bottom_left: symbol(obj, "bottom_left")?,
        bottom_right: symbol(obj, "bottom_right")?,
        vertical_left: symbol(obj, "vertical_left")?,
        vertical_right: symbol(obj, "vertical_right")?,
        horizontal_top: symbol(obj, "horizontal_top")?,
        horizontal_bottom: symbol(obj, "horizontal_bottom")?,
    })
}

fn padding_from_json(v: &Value) -> Result<Padding> {
    if let Some(n) = v.as_u64() {
        let n = u16_checked(n, "padding")?;
        return Ok(Padding::new(n, n, n, n));
    }

    if let Some(s) = v.as_str() {
        return match normalized(s).as_str() {
            "zero" | "none" => Ok(Padding::ZERO),
            other => bail!("unknown padding string `{other}`"),
        };
    }

    let obj = v
        .as_object()
        .ok_or_else(|| anyhow!("padding must be a number, string, or object"))?;

    if let Some(all) = obj.get("all").and_then(Value::as_u64) {
        let all = u16_checked(all, "padding.all")?;
        return Ok(Padding::new(all, all, all, all));
    }

    if let Some(horizontal) = obj.get("horizontal").and_then(Value::as_u64) {
        let h = u16_checked(horizontal, "padding.horizontal")?;
        let vertical = obj
            .get("vertical")
            .and_then(Value::as_u64)
            .map(|n| u16_checked(n, "padding.vertical"))
            .transpose()?
            .unwrap_or(0);
        return Ok(Padding::new(h, h, vertical, vertical));
    }

    if let Some(vertical) = obj.get("vertical").and_then(Value::as_u64) {
        let v = u16_checked(vertical, "padding.vertical")?;
        return Ok(Padding::new(0, 0, v, v));
    }

    let left = obj
        .get("left")
        .and_then(Value::as_u64)
        .map(|n| u16_checked(n, "padding.left"))
        .transpose()?
        .unwrap_or(0);
    let right = obj
        .get("right")
        .and_then(Value::as_u64)
        .map(|n| u16_checked(n, "padding.right"))
        .transpose()?
        .unwrap_or(0);
    let top = obj
        .get("top")
        .and_then(Value::as_u64)
        .map(|n| u16_checked(n, "padding.top"))
        .transpose()?
        .unwrap_or(0);
    let bottom = obj
        .get("bottom")
        .and_then(Value::as_u64)
        .map(|n| u16_checked(n, "padding.bottom"))
        .transpose()?
        .unwrap_or(0);

    Ok(Padding::new(left, right, top, bottom))
}

fn merge_strategy_from_json(v: &Value) -> Result<MergeStrategy> {
    let s = expect_str(v, "merge_borders")?;
    match normalized(s).as_str() {
        "replace" => Ok(MergeStrategy::Replace),
        "exact" => Ok(MergeStrategy::Exact),
        "fuzzy" => Ok(MergeStrategy::Fuzzy),
        other => bail!("unknown merge_borders strategy `{other}`"),
    }
}

fn offset_from_json(v: &Value) -> Result<Offset> {
    if let Some(arr) = v.as_array() {
        if arr.len() != 2 {
            bail!("offset array must have exactly 2 numbers");
        }
        return Ok(Offset::new(
            i32_checked(value_i64(&arr[0], "offset[0]")?, "offset[0]")?,
            i32_checked(value_i64(&arr[1], "offset[1]")?, "offset[1]")?,
        ));
    }

    let obj = v
        .as_object()
        .ok_or_else(|| anyhow!("offset must be an array or object"))?;

    let x = obj
        .get("x")
        .map(|v| value_i64(v, "offset.x"))
        .transpose()?
        .unwrap_or(0);
    let y = obj
        .get("y")
        .map(|v| value_i64(v, "offset.y"))
        .transpose()?
        .unwrap_or(0);

    Ok(Offset::new(
        i32_checked(x, "offset.x")?,
        i32_checked(y, "offset.y")?,
    ))
}

fn style_from_json(v: &Value) -> Result<Style> {
    if v.is_null() {
        return Ok(Style::new());
    }

    if let Some(s) = v.as_str() {
        // Allow the common shorthand: "red" means fg red.
        return Ok(Style::new().fg(color_from_json(&Value::String(s.to_owned()))?));
    }

    let obj = v
        .as_object()
        .ok_or_else(|| anyhow!("style must be a string or object"))?;

    let mut style = Style::new();

    if let Some(v) = obj.get("fg").or_else(|| obj.get("foreground")) {
        style = style.fg(color_from_json(v)?);
    }

    if let Some(v) = obj.get("bg").or_else(|| obj.get("background")) {
        style = style.bg(color_from_json(v)?);
    }

    if truthy(obj.get("bold")) {
        style = style.add_modifier(Modifier::BOLD);
    }
    if truthy(obj.get("dim")) || truthy(obj.get("dimmed")) {
        style = style.add_modifier(Modifier::DIM);
    }
    if truthy(obj.get("italic")) {
        style = style.add_modifier(Modifier::ITALIC);
    }
    if truthy(obj.get("underlined")) || truthy(obj.get("underline")) {
        style = style.add_modifier(Modifier::UNDERLINED);
    }
    if truthy(obj.get("slow_blink")) || truthy(obj.get("slow-blink")) {
        style = style.add_modifier(Modifier::SLOW_BLINK);
    }
    if truthy(obj.get("rapid_blink")) || truthy(obj.get("rapid-blink")) {
        style = style.add_modifier(Modifier::RAPID_BLINK);
    }
    if truthy(obj.get("reversed")) || truthy(obj.get("reverse")) {
        style = style.add_modifier(Modifier::REVERSED);
    }
    if truthy(obj.get("hidden")) {
        style = style.add_modifier(Modifier::HIDDEN);
    }
    if truthy(obj.get("crossed_out"))
        || truthy(obj.get("crossed-out"))
        || truthy(obj.get("strikethrough"))
    {
        style = style.add_modifier(Modifier::CROSSED_OUT);
    }

    if let Some(v) = obj.get("add_modifier").or_else(|| obj.get("add_modifiers")) {
        style = style.add_modifier(modifiers_from_json(v)?);
    }

    if let Some(v) = obj
        .get("remove_modifier")
        .or_else(|| obj.get("remove_modifiers"))
    {
        style = style.remove_modifier(modifiers_from_json(v)?);
    }

    Ok(style)
}

fn modifiers_from_json(v: &Value) -> Result<Modifier> {
    if let Some(s) = v.as_str() {
        return parse_modifier_parts(s.split(['|', ',', ' ']).filter(|p| !p.is_empty()));
    }

    let arr = v
        .as_array()
        .ok_or_else(|| anyhow!("modifier list must be a string or array"))?;

    parse_modifier_parts(
        arr.iter()
            .map(|item| expect_str(item, "modifier[]"))
            .collect::<Result<Vec<_>>>()?
            .into_iter(),
    )
}

fn parse_modifier_parts<'a>(parts: impl IntoIterator<Item = &'a str>) -> Result<Modifier> {
    let mut modifiers = Modifier::empty();
    for part in parts {
        modifiers |= match normalized(part).as_str() {
            "bold" => Modifier::BOLD,
            "dim" | "dimmed" => Modifier::DIM,
            "italic" => Modifier::ITALIC,
            "underlined" | "underline" => Modifier::UNDERLINED,
            "slowblink" | "slow_blink" | "slow-blink" => Modifier::SLOW_BLINK,
            "rapidblink" | "rapid_blink" | "rapid-blink" => Modifier::RAPID_BLINK,
            "reversed" | "reverse" => Modifier::REVERSED,
            "hidden" => Modifier::HIDDEN,
            "crossedout" | "crossed_out" | "crossed-out" | "strikethrough" => Modifier::CROSSED_OUT,
            other => bail!("unknown modifier `{other}`"),
        };
    }
    Ok(modifiers)
}

fn color_from_json(v: &Value) -> Result<Color> {
    if let Some(s) = v.as_str() {
        return match normalized(s).as_str() {
            "reset" => Ok(Color::Reset),
            "black" => Ok(Color::Black),
            "red" => Ok(Color::Red),
            "green" => Ok(Color::Green),
            "yellow" => Ok(Color::Yellow),
            "blue" => Ok(Color::Blue),
            "magenta" => Ok(Color::Magenta),
            "cyan" => Ok(Color::Cyan),
            "gray" | "grey" => Ok(Color::Gray),
            "darkgray" | "dark_gray" | "darkgrey" | "dark_grey" => Ok(Color::DarkGray),
            "lightred" | "light_red" => Ok(Color::LightRed),
            "lightgreen" | "light_green" => Ok(Color::LightGreen),
            "lightyellow" | "light_yellow" => Ok(Color::LightYellow),
            "lightblue" | "light_blue" => Ok(Color::LightBlue),
            "lightmagenta" | "light_magenta" => Ok(Color::LightMagenta),
            "lightcyan" | "light_cyan" => Ok(Color::LightCyan),
            "white" => Ok(Color::White),
            other => bail!("unknown color `{other}`"),
        };
    }

    let obj = v
        .as_object()
        .ok_or_else(|| anyhow!("color must be a string or object"))?;

    if let Some(rgb) = obj.get("rgb") {
        let arr = rgb
            .as_array()
            .ok_or_else(|| anyhow!("rgb must be an array"))?;
        if arr.len() != 3 {
            bail!("rgb array must have exactly 3 numbers");
        }
        return Ok(Color::Rgb(
            u8_checked(value_u64(&arr[0], "rgb[0]")?, "rgb[0]")?,
            u8_checked(value_u64(&arr[1], "rgb[1]")?, "rgb[1]")?,
            u8_checked(value_u64(&arr[2], "rgb[2]")?, "rgb[2]")?,
        ));
    }

    if let Some(indexed) = obj.get("indexed") {
        return Ok(Color::Indexed(u8_checked(
            value_u64(indexed, "indexed")?,
            "indexed",
        )?));
    }

    bail!("color object must contain `rgb` or `indexed`")
}

fn expect_str<'a>(v: &'a Value, label: &str) -> Result<&'a str> {
    v.as_str()
        .ok_or_else(|| anyhow!("{label} must be a string"))
}

fn string_field<'a>(obj: &'a serde_json::Map<String, Value>, key: &str) -> Result<Option<&'a str>> {
    obj.get(key)
        .map(|v| {
            v.as_str()
                .ok_or_else(|| anyhow!("border_set.{key} must be a string"))
        })
        .transpose()
}

fn truthy(v: Option<&Value>) -> bool {
    v.and_then(Value::as_bool).unwrap_or(false)
}

fn normalized(s: &str) -> String {
    s.trim().to_ascii_lowercase().replace('-', "_")
}

fn value_u64(v: &Value, label: &str) -> Result<u64> {
    v.as_u64()
        .ok_or_else(|| anyhow!("{label} must be an unsigned number"))
}

fn value_i64(v: &Value, label: &str) -> Result<i64> {
    v.as_i64()
        .ok_or_else(|| anyhow!("{label} must be a signed number"))
}

fn u8_checked(n: u64, label: &str) -> Result<u8> {
    u8::try_from(n).map_err(|_| anyhow!("{label} must be <= 255"))
}

fn u16_checked(n: u64, label: &str) -> Result<u16> {
    u16::try_from(n).map_err(|_| anyhow!("{label} must be <= 65535"))
}

fn i32_checked(n: i64, label: &str) -> Result<i32> {
    i32::try_from(n).map_err(|_| anyhow!("{label} must fit in i32"))
}

fn borrowed_str_field<'v>(obj: &'v serde_json::Map<String, Value>, key: &str) -> Result<&'v str> {
    match obj.get(key) {
        None => Ok(""),
        Some(Value::String(s)) => Ok(s),
        Some(_) => anyhow::bail!("border set field `{key}` must be a string"),
    }
}

fn static_str_field(obj: &serde_json::Map<String, Value>, key: &str) -> Result<&'static str> {
    match obj.get(key) {
        None => Ok(""),
        Some(Value::String(s)) => Ok(super::static_text::intern(s)),
        Some(_) => anyhow::bail!("border set field `{key}` must be a string"),
    }
}
