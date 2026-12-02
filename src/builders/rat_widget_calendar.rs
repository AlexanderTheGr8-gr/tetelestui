//! Schema builder for `rat_widget::calendar::Month`.
//!
//! rat-widget has `Month` and `CalendarState`; there is no single `Calendar`
//! widget. This adapter maps schema `Calendar`/`RatWidgetCalendar` to a
//! single-month `Month<SingleSelection>`.

use anyhow::{Context, Result, anyhow, bail};
use chrono::{Datelike, NaiveDate};
use rat_widget::calendar::{Month, MonthState, selection::SingleSelection};
use ratatui::Frame;
use ratatui_core::{
    buffer::Buffer,
    layout::{Alignment, Rect},
    widgets::StatefulWidget,
};
use serde_json::Value;

use crate::builders::{block::schema_block_from_value, style::style_from_value};

pub type RatWidgetCalendar = Month<'static, SingleSelection>;
pub type RatWidgetCalendarState = MonthState<SingleSelection>;

pub fn schema_rat_widget_calendar_from_str(schema: &str) -> Result<RatWidgetCalendar> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget Calendar schema JSON")?;
    schema_rat_widget_calendar_from_value(&value)
}

pub fn schema_rat_widget_calendar_from_value(value: &Value) -> Result<RatWidgetCalendar> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetCalendar" | "rwCalendar")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_calendar_from_props(props)
}

pub fn rat_widget_calendar_from_props(props: &Value) -> Result<RatWidgetCalendar> {
    let mut widget = Month::new();
    widget = apply_rat_widget_calendar_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_calendar_props(
    mut widget: RatWidgetCalendar,
    props: &Value,
) -> Result<RatWidgetCalendar> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Calendar props must be an object"))?;

    if let Some(v) = obj.get("date").or_else(|| obj.get("start_date")) {
        widget = widget.date(date_from_value(v, "date")?);
    }

    if let Some(v) = obj.get("hide_year") {
        widget = if bool_from_value(v, "hide_year")? {
            widget.hide_year()
        } else {
            widget.show_year()
        };
    }
    if let Some(v) = obj.get("show_year") {
        widget = if bool_from_value(v, "show_year")? {
            widget.show_year()
        } else {
            widget.hide_year()
        };
    }

    if let Some(v) = obj.get("hide_month") {
        widget = if bool_from_value(v, "hide_month")? {
            widget.hide_month()
        } else {
            widget.show_month()
        };
    }
    if let Some(v) = obj.get("show_month") {
        widget = if bool_from_value(v, "show_month")? {
            widget.show_month()
        } else {
            widget.hide_month()
        };
    }

    if let Some(v) = obj.get("hide_weekdays") {
        widget = if bool_from_value(v, "hide_weekdays")? {
            widget.hide_weekdays()
        } else {
            widget.show_weekdays()
        };
    }
    if let Some(v) = obj.get("show_weekdays") {
        widget = if bool_from_value(v, "show_weekdays")? {
            widget.show_weekdays()
        } else {
            widget.hide_weekdays()
        };
    }

    if let Some(v) = obj.get("style") {
        widget = widget.style(style_from_value(v)?);
    }
    if let Some(v) = obj
        .get("select_style")
        .or_else(|| obj.get("selected_style"))
        .or_else(|| obj.get("selection_style"))
    {
        widget = widget.select_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("focus_style").or_else(|| obj.get("focused_style")) {
        widget = widget.focus_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("day_style") {
        widget = widget.day_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("week_style").or_else(|| obj.get("weeknum_style")) {
        widget = widget.week_style(style_from_value(v)?);
    }
    if let Some(v) = obj
        .get("weekday_style")
        .or_else(|| obj.get("week_day_style"))
    {
        widget = widget.weekday_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("title_style").or_else(|| obj.get("month_style")) {
        widget = widget.title_style(style_from_value(v)?);
    }
    if let Some(v) = obj
        .get("title_align")
        .or_else(|| obj.get("title_alignment"))
    {
        widget = widget.title_align(alignment_from_value(v, "title_align")?);
    }
    if let Some(v) = obj.get("block") {
        widget = widget.block(schema_block_from_value(v)?);
    }

    if let Some(calls) = obj.get("calls") {
        let calls = calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget Calendar calls must be an array"))?;

        for call in calls {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget Calendar call requires method/call"))?;

            widget = match normalize_name(method).as_str() {
                "date" | "startdate" => {
                    widget.date(date_from_value(value_arg(call, "date")?, "date")?)
                }
                "hideyear" => widget.hide_year(),
                "showyear" => widget.show_year(),
                "hidemonth" => widget.hide_month(),
                "showmonth" => widget.show_month(),
                "hideweekdays" => widget.hide_weekdays(),
                "showweekdays" => widget.show_weekdays(),
                "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                "selectstyle" | "selectedstyle" | "selectionstyle" => {
                    widget.select_style(style_from_value(value_arg(call, "select_style")?)?)
                }
                "focusstyle" | "focusedstyle" => {
                    widget.focus_style(style_from_value(value_arg(call, "focus_style")?)?)
                }
                "daystyle" => widget.day_style(style_from_value(value_arg(call, "day_style")?)?),
                "weekstyle" | "weeknumstyle" => {
                    widget.week_style(style_from_value(value_arg(call, "week_style")?)?)
                }
                "weekdaystyle" => {
                    widget.weekday_style(style_from_value(value_arg(call, "weekday_style")?)?)
                }
                "titlestyle" | "monthstyle" => {
                    widget.title_style(style_from_value(value_arg(call, "title_style")?)?)
                }
                "titlealign" | "titlealignment" => widget.title_align(alignment_from_value(
                    value_arg(call, "title_align")?,
                    "title_align",
                )?),
                "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
                other => bail!("unknown rat-widget Calendar method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_calendar_state_from_value(value: &Value) -> Result<RatWidgetCalendarState> {
    let obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let id = obj
        .and_then(|o| o.get("id"))
        .or_else(|| props_obj.and_then(|o| o.get("id")))
        .and_then(Value::as_str);

    let mut state = if let Some(id) = id {
        MonthState::named(id)
    } else {
        MonthState::new()
    };

    let state_value = obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    if let Some(state_obj) = state_value.and_then(Value::as_object) {
        if let Some(v) = state_obj.get("focused") {
            state.focus.set(bool_from_value(v, "state.focused")?);
        }
        if let Some(v) = state_obj
            .get("date")
            .or_else(|| state_obj.get("start_date"))
        {
            state.set_start_date(date_from_value(v, "state.date")?);
        }
        if let Some(v) = state_obj
            .get("selected")
            .or_else(|| state_obj.get("selected_date"))
        {
            let selected = date_from_value(v, "state.selected")?;
            if selected.year() != state.start_date().year()
                || selected.month() != state.start_date().month()
            {
                state.set_start_date(selected);
            }
            <MonthState<SingleSelection>>::select_date(&mut state, selected);
        }
    }

    if let Some(v) = obj
        .and_then(|o| o.get("focused"))
        .or_else(|| props_obj.and_then(|o| o.get("focused")))
    {
        state.focus.set(bool_from_value(v, "focused")?);
    }

    Ok(state)
}

pub fn render_schema_rat_widget_calendar(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetCalendarState,
) -> Result<()> {
    render_schema_rat_widget_calendar_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_calendar_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetCalendarState,
) -> Result<()> {
    let widget = schema_rat_widget_calendar_from_value(schema_or_props)?;
    StatefulWidget::render(widget, area, buf, state);
    Ok(())
}

pub fn calendar_selected_date_to_json(state: &RatWidgetCalendarState) -> Value {
    state
        .selected_date()
        .map(|d| Value::String(d.format("%Y-%m-%d").to_string()))
        .unwrap_or(Value::Null)
}

pub fn rat_widget_calendar_state_to_json(state: &RatWidgetCalendarState) -> Value {
    serde_json::json!({
        "start_date": state.start_date().format("%Y-%m-%d").to_string(),
        "selected": calendar_selected_date_to_json(state),
    })
}

pub fn apply_rat_widget_calendar_state_from_value(
    state: &mut RatWidgetCalendarState,
    value: &Value,
) -> Result<()> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Calendar state update must be an object"))?;
    if let Some(v) = obj.get("focused") {
        state.focus.set(bool_from_value(v, "state.focused")?);
    }
    if let Some(v) = obj.get("date").or_else(|| obj.get("start_date")) {
        state.set_start_date(date_from_value(v, "state.date")?);
    }
    if let Some(v) = obj.get("selected").or_else(|| obj.get("selected_date")) {
        let selected = date_from_value(v, "state.selected")?;
        if selected.year() != state.start_date().year()
            || selected.month() != state.start_date().month()
        {
            state.set_start_date(selected);
        }
        <MonthState<SingleSelection>>::select_date(state, selected);
    }
    Ok(())
}

pub fn set_calendar_selected_date_from_json(
    state: &mut RatWidgetCalendarState,
    value: &Value,
) -> Result<bool> {
    let date = date_from_value(value, "calendar selected date")?;
    if date.year() != state.start_date().year() || date.month() != state.start_date().month() {
        state.set_start_date(date);
    }
    Ok(<MonthState<SingleSelection>>::select_date(state, date))
}

fn date_from_value(value: &Value, label: &str) -> Result<NaiveDate> {
    if let Some(s) = value.as_str() {
        return NaiveDate::parse_from_str(s, "%Y-%m-%d")
            .with_context(|| format!("{label} must be YYYY-MM-DD"));
    }

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("{label} must be YYYY-MM-DD or {{year, month, day}}"))?;

    let year = i32_from_value(
        obj.get("year")
            .ok_or_else(|| anyhow!("{label}.year is required"))?,
        "year",
    )?;
    let month = u32_from_value(
        obj.get("month")
            .ok_or_else(|| anyhow!("{label}.month is required"))?,
        "month",
    )?;
    let day = u32_from_value(
        obj.get("day")
            .ok_or_else(|| anyhow!("{label}.day is required"))?,
        "day",
    )?;

    NaiveDate::from_ymd_opt(year, month, day)
        .ok_or_else(|| anyhow!("invalid {label}: {year:04}-{month:02}-{day:02}"))
}

fn alignment_from_value(value: &Value, label: &str) -> Result<Alignment> {
    let text = value
        .as_str()
        .ok_or_else(|| anyhow!("{label} must be a string"))?
        .trim()
        .to_ascii_lowercase();

    match text.as_str() {
        "left" => Ok(Alignment::Left),
        "center" | "centre" | "centered" => Ok(Alignment::Center),
        "right" => Ok(Alignment::Right),
        other => bail!("unknown {label} `{other}`"),
    }
}

fn value_arg<'a>(call: &'a Value, name: &str) -> Result<&'a Value> {
    call.get(name)
        .or_else(|| call.get("value"))
        .ok_or_else(|| anyhow!("rat-widget Calendar `{name}` call requires `{name}` or `value`"))
}

fn bool_from_value(value: &Value, label: &str) -> Result<bool> {
    value
        .as_bool()
        .ok_or_else(|| anyhow!("{label} must be boolean"))
}

fn i32_from_value(value: &Value, label: &str) -> Result<i32> {
    value
        .as_i64()
        .and_then(|v| i32::try_from(v).ok())
        .ok_or_else(|| anyhow!("{label} must be an i32 integer"))
}

fn u32_from_value(value: &Value, label: &str) -> Result<u32> {
    value
        .as_u64()
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| anyhow!("{label} must be a u32 integer"))
}

fn normalize_name(value: &str) -> String {
    value
        .trim()
        .to_ascii_lowercase()
        .replace(['_', '-', ' '], "")
}
