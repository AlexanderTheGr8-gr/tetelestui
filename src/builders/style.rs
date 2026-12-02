use anyhow::{Context, Result, anyhow, bail};
use ratatui::style::{Color, Modifier, Style};
use serde_json::{Map, Value, json};

use super::color::{color_from_value, color_to_value};

pub fn safe_underline_color(style: Style, color: Color) -> Style {
    #[cfg(windows)]
    {
        let _ = color;
        style
    }

    #[cfg(not(windows))]
    {
        style.underline_color(color)
    }
}

/// Build a Ratatui Style from schema JSON.
///
/// Supported schema forms:
///
/// ```json
/// "red"
/// { "fg": "cyan", "bg": "black", "bold": true }
/// { "foreground": { "rgb": [255, 0, 0] }, "underline_color": "yellow" }
/// { "add_modifier": ["bold", "italic"], "sub_modifier": ["dim"] }
/// { "calls": [ { "method": "fg", "color": "cyan" }, { "method": "bold" } ] }
/// ```
pub fn schema_style_from_str(schema: &str) -> Result<Style> {
    let value: Value = serde_json::from_str(schema).context("invalid style schema JSON")?;
    style_from_value(&value)
}

pub fn style_from_value(value: &Value) -> Result<Style> {
    match value {
        Value::Null => Ok(Style::default()),
        Value::String(_) | Value::Number(_) => Ok(Style::default().fg(color_from_value(value)?)),
        Value::Object(obj) => {
            if let Some(calls) = obj.get("calls") {
                return style_from_calls(calls);
            }
            style_from_object(obj)
        }
        _ => bail!("style schema must be null, string, number, or object"),
    }
}

pub fn style_to_value(style: Style) -> Value {
    let mut obj = Map::new();

    if let Some(fg) = style.fg {
        obj.insert("fg".to_string(), color_to_value(fg));
    }
    if let Some(bg) = style.bg {
        obj.insert("bg".to_string(), color_to_value(bg));
    }
    if let Some(underline_color) = style.underline_color {
        obj.insert(
            "underline_color".to_string(),
            color_to_value(underline_color),
        );
    }

    insert_modifier_flags(&mut obj, style.add_modifier, true);

    if !style.sub_modifier.is_empty() {
        obj.insert(
            "sub_modifier".to_string(),
            modifier_to_value(style.sub_modifier),
        );
    }

    Value::Object(obj)
}

fn style_from_object(obj: &Map<String, Value>) -> Result<Style> {
    let mut style = if truthy(obj, "reset")? {
        Style::reset()
    } else {
        Style::default()
    };

    if truthy(obj, "new")? {
        style = Style::new();
    }

    if let Some(v) = obj.get("fg").or_else(|| obj.get("foreground")) {
        style = style.fg(color_from_value(v)?);
    }
    if let Some(v) = obj.get("bg").or_else(|| obj.get("background")) {
        style = style.bg(color_from_value(v)?);
    }
    if let Some(v) = obj.get("underline_color").or_else(|| obj.get("underline")) {
        style = safe_underline_color(style, color_from_value(v)?);
    }

    let add_from_flags = modifier_from_boolean_flags(obj, true)?;
    if !add_from_flags.is_empty() {
        style = style.add_modifier(add_from_flags);
    }

    if let Some(v) = obj.get("add_modifier").or_else(|| obj.get("add_modifiers")) {
        style = style.add_modifier(modifier_from_value(v)?);
    }
    if let Some(v) = obj
        .get("remove_modifier")
        .or_else(|| obj.get("sub_modifier"))
        .or_else(|| obj.get("sub_modifiers"))
    {
        style = style.remove_modifier(modifier_from_value(v)?);
    }

    if let Some(v) = obj.get("patch") {
        style = style.patch(style_from_value(v)?);
    }

    Ok(style)
}

fn style_from_calls(calls: &Value) -> Result<Style> {
    let calls = calls
        .as_array()
        .ok_or_else(|| anyhow!("style calls must be an array"))?;
    let mut style = Style::default();

    for call in calls {
        let obj = call
            .as_object()
            .ok_or_else(|| anyhow!("style call must be an object"))?;
        let method = obj
            .get("method")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("style call missing string method"))?;

        match method {
            "new" | "default" => style = Style::new(),
            "reset" => style = Style::reset(),
            "fg" | "foreground" => {
                let color = call_color_arg(obj, method)?;
                style = style.fg(color);
            }
            "bg" | "background" => {
                let color = call_color_arg(obj, method)?;
                style = style.bg(color);
            }
            "underline_color" | "underline" => {
                let color = call_color_arg(obj, method)?;
                style = safe_underline_color(style, color);
            }
            "add_modifier" | "add_modifiers" => {
                let modifier = call_modifier_arg(obj, method)?;
                style = style.add_modifier(modifier);
            }
            "remove_modifier" | "sub_modifier" | "remove_modifiers" | "sub_modifiers" => {
                let modifier = call_modifier_arg(obj, method)?;
                style = style.remove_modifier(modifier);
            }
            "patch" => {
                let value = obj
                    .get("style")
                    .or_else(|| obj.get("value"))
                    .ok_or_else(|| anyhow!("patch call requires style/value"))?;
                style = style.patch(style_from_value(value)?);
            }
            "bold" => style = style.add_modifier(Modifier::BOLD),
            "dim" => style = style.add_modifier(Modifier::DIM),
            "italic" => style = style.add_modifier(Modifier::ITALIC),
            "underlined" | "underline_modifier" => style = style.add_modifier(Modifier::UNDERLINED),
            "slow_blink" => style = style.add_modifier(Modifier::SLOW_BLINK),
            "rapid_blink" => style = style.add_modifier(Modifier::RAPID_BLINK),
            "reversed" => style = style.add_modifier(Modifier::REVERSED),
            "hidden" => style = style.add_modifier(Modifier::HIDDEN),
            "crossed_out" => style = style.add_modifier(Modifier::CROSSED_OUT),
            other => bail!("unknown Style schema method `{other}`"),
        }
    }

    Ok(style)
}

fn call_color_arg(obj: &Map<String, Value>, method: &str) -> Result<Color> {
    let value = obj
        .get("color")
        .or_else(|| obj.get("value"))
        .or_else(|| obj.get(method))
        .ok_or_else(|| anyhow!("{method} call requires color/value"))?;
    color_from_value(value)
}

fn call_modifier_arg(obj: &Map<String, Value>, method: &str) -> Result<Modifier> {
    let value = obj
        .get("modifier")
        .or_else(|| obj.get("modifiers"))
        .or_else(|| obj.get("value"))
        .ok_or_else(|| anyhow!("{method} call requires modifier/modifiers/value"))?;
    modifier_from_value(value)
}

pub fn modifier_from_value(value: &Value) -> Result<Modifier> {
    match value {
        Value::String(s) => modifier_from_name(s),
        Value::Array(items) => {
            let mut out = Modifier::empty();
            for item in items {
                out |= modifier_from_value(item)?;
            }
            Ok(out)
        }
        Value::Object(obj) => modifier_from_boolean_flags(obj, false),
        _ => bail!("modifier must be a string, array, or object"),
    }
}

pub fn modifier_to_value(modifier: Modifier) -> Value {
    let mut names = Vec::new();
    for (name, flag) in modifier_names() {
        if modifier.contains(flag) {
            names.push(Value::String(name.to_string()));
        }
    }
    Value::Array(names)
}

fn modifier_from_boolean_flags(obj: &Map<String, Value>, only_true: bool) -> Result<Modifier> {
    let mut out = Modifier::empty();
    for (name, flag) in modifier_names() {
        if let Some(value) = obj.get(name) {
            let enabled = value
                .as_bool()
                .ok_or_else(|| anyhow!("modifier flag `{name}` must be boolean"))?;
            if enabled || !only_true {
                if enabled {
                    out |= flag;
                }
            }
        }
    }
    Ok(out)
}

fn insert_modifier_flags(obj: &mut Map<String, Value>, modifier: Modifier, value: bool) {
    for (name, flag) in modifier_names() {
        if modifier.contains(flag) {
            obj.insert(name.to_string(), Value::Bool(value));
        }
    }
}

fn modifier_from_name(name: &str) -> Result<Modifier> {
    let normalized = name
        .trim()
        .to_ascii_lowercase()
        .replace('-', "_")
        .replace(' ', "_");
    match normalized.as_str() {
        "bold" => Ok(Modifier::BOLD),
        "dim" => Ok(Modifier::DIM),
        "italic" => Ok(Modifier::ITALIC),
        "underlined" | "underline" => Ok(Modifier::UNDERLINED),
        "slow_blink" => Ok(Modifier::SLOW_BLINK),
        "rapid_blink" => Ok(Modifier::RAPID_BLINK),
        "reversed" | "reverse" => Ok(Modifier::REVERSED),
        "hidden" => Ok(Modifier::HIDDEN),
        "crossed_out" | "crossedout" | "strike" | "strikethrough" => Ok(Modifier::CROSSED_OUT),
        "none" | "empty" => Ok(Modifier::empty()),
        other => bail!("unknown modifier `{other}`"),
    }
}

fn modifier_names() -> [(&'static str, Modifier); 9] {
    [
        ("bold", Modifier::BOLD),
        ("dim", Modifier::DIM),
        ("italic", Modifier::ITALIC),
        ("underlined", Modifier::UNDERLINED),
        ("slow_blink", Modifier::SLOW_BLINK),
        ("rapid_blink", Modifier::RAPID_BLINK),
        ("reversed", Modifier::REVERSED),
        ("hidden", Modifier::HIDDEN),
        ("crossed_out", Modifier::CROSSED_OUT),
    ]
}

fn truthy(obj: &Map<String, Value>, key: &str) -> Result<bool> {
    match obj.get(key) {
        None => Ok(false),
        Some(Value::Bool(v)) => Ok(*v),
        Some(_) => bail!("`{key}` must be boolean"),
    }
}
