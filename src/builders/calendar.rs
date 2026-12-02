//! Schema builder for `ratatui::widgets::calendar::Monthly`.
//!
//! Requires the Ratatui `widget-calendar` feature, which is enabled by default
//! when using `ratatui = "0.30"` with default features.

use anyhow::{Context, Result, anyhow, bail};
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::widgets::Widget;
use ratatui::widgets::calendar::{CalendarEventStore, Monthly};
use serde_json::Value;
use time::{Date, Month};

use super::block::schema_block_from_value;
use super::style::style_from_value;

pub type SchemaMonthly = Monthly<'static, CalendarEventStore>;

pub fn schema_monthly_from_str(schema: &str) -> Result<SchemaMonthly> {
    let value: Value =
        serde_json::from_str(schema).context("invalid Monthly calendar schema JSON")?;
    schema_monthly_from_value(&value)
}

pub fn schema_monthly_from_value(value: &Value) -> Result<SchemaMonthly> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatatuiMonthly" | "rMonthly")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    monthly_from_props(props)
}

pub fn monthly_from_props(props: &Value) -> Result<SchemaMonthly> {
    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("Monthly calendar props must be an object"))?;

    let display_date = obj
        .get("display_date")
        .or_else(|| obj.get("date"))
        .map(date_from_value)
        .transpose()?
        .unwrap_or(Date::from_calendar_date(2024, Month::January, 1)?);

    let events = event_store_from_value(obj.get("events"))?;
    let mut monthly = Monthly::new(display_date, events);

    if let Some(v) = obj.get("show_surrounding") {
        if v.as_bool() != Some(false) {
            monthly = monthly.show_surrounding(style_value_or_default(v)?);
        }
    }
    if let Some(v) = obj.get("show_weekdays_header") {
        if v.as_bool() != Some(false) {
            monthly = monthly.show_weekdays_header(style_value_or_default(v)?);
        }
    }
    if let Some(v) = obj.get("show_month_header") {
        if v.as_bool() != Some(false) {
            monthly = monthly.show_month_header(style_value_or_default(v)?);
        }
    }
    if let Some(v) = obj.get("default_style") {
        monthly = monthly.default_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("block") {
        monthly = monthly.block(schema_block_from_value(v)?);
    }

    if let Some(calls) = obj.get("calls") {
        monthly = apply_monthly_calls(monthly, calls)?;
    }

    Ok(monthly)
}

pub fn schema_monthly_width(props_or_node: &Value) -> Result<u16> {
    Ok(schema_monthly_from_value(props_or_node)?.width())
}

pub fn schema_monthly_height(props_or_node: &Value) -> Result<u16> {
    Ok(schema_monthly_from_value(props_or_node)?.height())
}

pub fn render_schema_monthly(
    frame: &mut Frame<'_>,
    area: Rect,
    props_or_node: &Value,
) -> Result<()> {
    let monthly = schema_monthly_from_value(props_or_node)?;
    frame.render_widget(monthly, area);
    Ok(())
}

pub fn render_schema_monthly_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    props_or_node: &Value,
) -> Result<()> {
    let monthly = schema_monthly_from_value(props_or_node)?;
    Widget::render(monthly, area, buf);
    Ok(())
}

fn apply_monthly_calls(mut monthly: SchemaMonthly, calls: &Value) -> Result<SchemaMonthly> {
    let calls = calls
        .as_array()
        .ok_or_else(|| anyhow!("Monthly calls must be an array"))?;
    for call in calls {
        let obj = call
            .as_object()
            .ok_or_else(|| anyhow!("Monthly call must be an object"))?;
        let method = obj
            .get("method")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("Monthly call missing method"))?;
        match method {
            "show_surrounding" => {
                monthly = monthly.show_surrounding(style_value_or_default(call_arg(obj, "style")?)?)
            }
            "show_weekdays_header" => {
                monthly =
                    monthly.show_weekdays_header(style_value_or_default(call_arg(obj, "style")?)?)
            }
            "show_month_header" => {
                monthly =
                    monthly.show_month_header(style_value_or_default(call_arg(obj, "style")?)?)
            }
            "default_style" => {
                monthly = monthly.default_style(style_from_value(call_arg(obj, "style")?)?)
            }
            "block" => monthly = monthly.block(schema_block_from_value(call_arg(obj, "block")?)?),
            other => bail!("unknown Monthly call `{other}`"),
        }
    }
    Ok(monthly)
}

fn event_store_from_value(value: Option<&Value>) -> Result<CalendarEventStore> {
    let mut store = CalendarEventStore::default();
    let Some(value) = value else {
        return Ok(store);
    };

    match value {
        Value::Null => Ok(store),
        Value::Object(obj) => {
            if let Some(today) = obj.get("today") {
                store = CalendarEventStore::today(style_from_value(today)?);
            }
            if let Some(events) = obj.get("items").or_else(|| obj.get("events")) {
                add_events(&mut store, events)?;
            }
            Ok(store)
        }
        Value::Array(_) => {
            add_events(&mut store, value)?;
            Ok(store)
        }
        _ => bail!("events must be null, object, or array"),
    }
}

fn add_events(store: &mut CalendarEventStore, value: &Value) -> Result<()> {
    let arr = value
        .as_array()
        .ok_or_else(|| anyhow!("events must be an array"))?;
    for event in arr {
        let obj = event
            .as_object()
            .ok_or_else(|| anyhow!("calendar event must be an object"))?;
        let date = obj
            .get("date")
            .ok_or_else(|| anyhow!("calendar event missing date"))?;
        let style = obj
            .get("style")
            .ok_or_else(|| anyhow!("calendar event missing style"))?;
        store.add(date_from_value(date)?, style_from_value(style)?);
    }
    Ok(())
}

fn style_value_or_default(value: &Value) -> Result<ratatui::style::Style> {
    match value {
        Value::Bool(true) | Value::Null => Ok(ratatui::style::Style::default()),
        _ => style_from_value(value),
    }
}

fn date_from_value(value: &Value) -> Result<Date> {
    if let Some(s) = value.as_str() {
        // Accept YYYY-MM-DD.
        let mut parts = s.split('-');
        let year: i32 = parts
            .next()
            .ok_or_else(|| anyhow!("date missing year"))?
            .parse()?;
        let month: u8 = parts
            .next()
            .ok_or_else(|| anyhow!("date missing month"))?
            .parse()?;
        let day: u8 = parts
            .next()
            .ok_or_else(|| anyhow!("date missing day"))?
            .parse()?;
        if parts.next().is_some() {
            bail!("date must be YYYY-MM-DD");
        }
        return date_from_ymd(year, month, day);
    }

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("date must be YYYY-MM-DD string or object"))?;
    let year = obj
        .get("year")
        .and_then(Value::as_i64)
        .ok_or_else(|| anyhow!("date.year must be integer"))?;
    let month = obj
        .get("month")
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow!("date.month must be integer"))?;
    let day = obj
        .get("day")
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow!("date.day must be integer"))?;
    let year = i32::try_from(year).map_err(|_| anyhow!("date.year must fit in i32"))?;
    let month = u8::try_from(month).map_err(|_| anyhow!("month must be 1..=12"))?;
    let day = u8::try_from(day).map_err(|_| anyhow!("day must be 1..=31"))?;
    date_from_ymd(year, month, day)
}

fn date_from_ymd(year: i32, month: u8, day: u8) -> Result<Date> {
    let month = Month::try_from(month).map_err(|_| anyhow!("month must be 1..=12"))?;
    Date::from_calendar_date(year, month, day).map_err(Into::into)
}

fn call_arg<'a>(obj: &'a serde_json::Map<String, Value>, key: &str) -> Result<&'a Value> {
    obj.get(key).ok_or_else(|| anyhow!("call missing `{key}`"))
}
