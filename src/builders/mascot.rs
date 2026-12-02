use anyhow::{Result, bail};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    widgets::{MascotEyeColor, RatatuiMascot, Widget},
};
use serde_json::Value;

/// Build a RatatuiMascot from either a full node:
/// { "type": "RatatuiMascot", "props": { ... } }
/// or directly from props:
/// { "eye": "red" }
pub fn mascot_from_schema(schema_or_props: &Value) -> Result<RatatuiMascot> {
    let props = schema_or_props.get("props").unwrap_or(schema_or_props);
    mascot_from_props(props)
}

pub fn mascot_from_props(props: &Value) -> Result<RatatuiMascot> {
    if props.is_null() {
        return Ok(RatatuiMascot::new());
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("RatatuiMascot props must be an object"))?;

    let constructor = obj
        .get("constructor")
        .and_then(Value::as_str)
        .unwrap_or("new");

    let mut mascot = match constructor.to_ascii_lowercase().as_str() {
        "new" | "default" => RatatuiMascot::new(),
        other => bail!("unknown RatatuiMascot constructor `{other}`"),
    };

    if let Some(eye) = obj.get("eye").or_else(|| obj.get("rat_eye")) {
        mascot = mascot.set_eye(mascot_eye_from_value(eye)?);
    }

    if let Some(calls) = obj.get("calls") {
        let calls = calls
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("RatatuiMascot calls must be an array"))?;

        for call in calls {
            let method = call
                .get("method")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("RatatuiMascot call requires method"))?;

            mascot = match method.to_ascii_lowercase().as_str() {
                "set_eye" | "eye" => mascot.set_eye(mascot_eye_from_value(
                    call.get("eye")
                        .or_else(|| call.get("value"))
                        .ok_or_else(|| {
                            anyhow::anyhow!("RatatuiMascot `{method}` call requires eye/value")
                        })?,
                )?),
                "new" | "default" => RatatuiMascot::new(),
                other => bail!("unknown RatatuiMascot method `{other}`"),
            };
        }
    }

    Ok(mascot)
}

pub fn mascot_eye_from_value(value: &Value) -> Result<MascotEyeColor> {
    let s = value
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("MascotEyeColor must be a string"))?;

    match s.to_ascii_lowercase().as_str() {
        "default" | "normal" | "open" => Ok(MascotEyeColor::Default),
        "red" | "blink" | "blinking" => Ok(MascotEyeColor::Red),
        other => bail!("unknown MascotEyeColor `{other}`"),
    }
}

pub fn render_schema_mascot_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
) -> Result<()> {
    let mascot = mascot_from_schema(schema_or_props)?;
    Widget::render(mascot, area, buf);
    Ok(())
}
