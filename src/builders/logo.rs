use anyhow::{Result, bail};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    widgets::{RatatuiLogo, RatatuiLogoSize, Widget},
};
use serde_json::Value;

/// Build a RatatuiLogo from either a full node:
/// { "type": "RatatuiLogo", "props": { ... } }
/// or directly from props:
/// { "size": "small" }
pub fn logo_from_schema(schema_or_props: &Value) -> Result<RatatuiLogo> {
    let props = schema_or_props.get("props").unwrap_or(schema_or_props);
    logo_from_props(props)
}

pub fn logo_from_props(props: &Value) -> Result<RatatuiLogo> {
    if props.is_null() {
        return Ok(RatatuiLogo::default());
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("RatatuiLogo props must be an object"))?;

    let constructor = obj
        .get("constructor")
        .and_then(Value::as_str)
        .unwrap_or("default");

    let mut logo = match constructor.to_ascii_lowercase().as_str() {
        "default" => RatatuiLogo::default(),
        "tiny" => RatatuiLogo::tiny(),
        "small" => RatatuiLogo::small(),
        "new" => {
            // let size = obj.get("size").unwrap_or(&Value::String("tiny".into()));
            let default_size = Value::String("tiny".into());
            let size = obj.get("size").unwrap_or(&default_size);
            RatatuiLogo::new(logo_size_from_value(size)?)
        }
        other => bail!("unknown RatatuiLogo constructor `{other}`"),
    };

    if let Some(size) = obj.get("size") {
        logo = logo.size(logo_size_from_value(size)?);
    }

    if let Some(calls) = obj.get("calls") {
        let calls = calls
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("RatatuiLogo calls must be an array"))?;

        for call in calls {
            let method = call
                .get("method")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("RatatuiLogo call requires method"))?;

            logo = match method.to_ascii_lowercase().as_str() {
                "size" | "new" => logo.size(logo_size_from_value(call.get("size").ok_or_else(
                    || anyhow::anyhow!("RatatuiLogo `{method}` call requires size"),
                )?)?),
                "tiny" => RatatuiLogo::tiny(),
                "small" => RatatuiLogo::small(),
                other => bail!("unknown RatatuiLogo method `{other}`"),
            };
        }
    }

    Ok(logo)
}

pub fn logo_size_from_value(value: &Value) -> Result<RatatuiLogoSize> {
    let s = value
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("RatatuiLogo size must be a string"))?;

    match s.to_ascii_lowercase().as_str() {
        "tiny" => Ok(RatatuiLogoSize::Tiny),
        "small" => Ok(RatatuiLogoSize::Small),
        other => bail!("unknown RatatuiLogo size `{other}`"),
    }
}

pub fn render_schema_logo_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
) -> Result<()> {
    let logo = logo_from_schema(schema_or_props)?;
    Widget::render(logo, area, buf);
    Ok(())
}
