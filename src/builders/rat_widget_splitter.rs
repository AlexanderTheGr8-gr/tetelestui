//! Schema builder for `rat_widget::splitter::Split`.

use anyhow::{Context, Result, anyhow, bail};
use rat_widget::splitter::{
    ResizeConstraint, Split, SplitResize, SplitState, SplitStyle, SplitType,
};
use ratatui::{Frame, widgets::BorderType};
use ratatui_core::{
    buffer::Buffer,
    layout::{Constraint, Direction, Rect},
    widgets::StatefulWidget,
};
use serde_json::{Value, json};

use crate::builders::{block::schema_block_from_value, style::style_from_value};

pub type RatWidgetSplitter = Split<'static>;
pub type RatWidgetSplitterState = SplitState;
pub type RatWidgetSplit = Split<'static>;
pub type RatWidgetSplitState = SplitState;

pub fn schema_rat_widget_splitter_from_str(schema: &str) -> Result<RatWidgetSplitter> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget Split schema JSON")?;
    schema_rat_widget_splitter_from_value(&value)
}

pub fn schema_rat_widget_splitter_from_value(value: &Value) -> Result<RatWidgetSplitter> {
    let props = if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatWidgetSplitter" | "rwSplitter")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    };

    rat_widget_splitter_from_props(props)
}

pub fn rat_widget_splitter_from_props(props: &Value) -> Result<RatWidgetSplitter> {
    if props.is_null() {
        return Ok(Split::new());
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Split props must be an object"))?;

    let constructor = obj
        .get("constructor")
        .or_else(|| obj.get("new"))
        .and_then(Value::as_str)
        .unwrap_or("new");

    let mut widget = match normalize_name(constructor).as_str() {
        "new" | "default" => Split::new(),
        "horizontal" => Split::horizontal(),
        "vertical" => Split::new().direction(Direction::Vertical),
        other => bail!("unknown rat-widget Split constructor `{other}`"),
    };

    widget = apply_rat_widget_splitter_props(widget, props)?;
    Ok(widget)
}

pub fn apply_rat_widget_splitter_props(
    mut widget: RatWidgetSplitter,
    props: &Value,
) -> Result<RatWidgetSplitter> {
    if props.is_null() {
        return Ok(widget);
    }

    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Split props must be an object"))?;

    let mut constraint_count = 0usize;

    if let Some(v) = obj.get("direction").or_else(|| obj.get("orientation")) {
        widget = widget.direction(direction_from_value(v)?);
    }

    if let Some(v) = obj.get("constraints").or_else(|| obj.get("layout")) {
        let constraints = constraints_from_value(v)?;
        constraint_count = constraints.len();
        widget = widget.constraints(constraints);
    }

    if let Some(v) = obj.get("resize_constraints") {
        for (idx, item) in v
            .as_array()
            .ok_or_else(|| anyhow!("resize_constraints must be an array"))?
            .iter()
            .enumerate()
        {
            if idx >= constraint_count {
                bail!("resize_constraints[{idx}] has no matching constraint");
            }
            widget = widget.resize_constraint(idx, resize_constraint_from_value(item)?);
        }
    }

    if let Some(v) = obj.get("split_type").or_else(|| obj.get("type_style")) {
        widget = widget.split_type(split_type_from_value(v)?);
    }
    if let Some(v) = obj.get("resize") {
        widget = widget.resize(split_resize_from_value(v)?);
    }
    if let Some(v) = obj.get("join") {
        widget = widget.join(border_type_from_value(v)?);
    }
    if let Some(v) = obj.get("join_0").or_else(|| obj.get("join_start")) {
        widget = widget.join_0(border_type_from_value(v)?);
    }
    if let Some(v) = obj.get("join_1").or_else(|| obj.get("join_end")) {
        widget = widget.join_1(border_type_from_value(v)?);
    }
    if let Some(v) = obj.get("block") {
        widget = widget.block(schema_block_from_value(v)?);
    }
    if let Some(v) = obj.get("style") {
        widget = widget.style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("arrow_style") {
        widget = widget.arrow_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("drag_style") {
        widget = widget.drag_style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("mark_offset") {
        widget = widget.mark_offset(u16_from_value(v, "mark_offset")?);
    }
    if let Some(v) = obj.get("mark_0").or_else(|| obj.get("mark0")) {
        widget = widget.mark_0(static_str_from_value(v, "mark_0")?);
    }
    if let Some(v) = obj.get("mark_1").or_else(|| obj.get("mark1")) {
        widget = widget.mark_1(static_str_from_value(v, "mark_1")?);
    }
    if let Some(v) = obj.get("styles") {
        widget = widget.styles(split_style_from_value(v)?);
    }

    if let Some(calls) = obj.get("calls") {
        for call in calls
            .as_array()
            .ok_or_else(|| anyhow!("rat-widget Split calls must be an array"))?
        {
            let method = call
                .get("method")
                .or_else(|| call.get("call"))
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("rat-widget Split call requires method/call"))?;

            widget = match normalize_name(method).as_str() {
                "new" | "default" => Split::new(),
                "horizontal" => Split::horizontal(),
                "vertical" => Split::new().direction(Direction::Vertical),
                "direction" | "orientation" => {
                    widget.direction(direction_from_value(value_arg(call, "direction")?)?)
                }
                "constraints" | "layout" => {
                    let constraints = constraints_from_value(value_arg(call, "constraints")?)?;
                    constraint_count = constraints.len();
                    widget.constraints(constraints)
                }
                "resizeconstraint" => {
                    let idx = usize_from_value(value_arg(call, "index")?, "index")?;
                    if idx >= constraint_count {
                        bail!("resize_constraint index {idx} has no matching constraint");
                    }
                    widget.resize_constraint(
                        idx,
                        resize_constraint_from_value(value_arg(call, "constraint")?)?,
                    )
                }
                "splittype" => {
                    widget.split_type(split_type_from_value(value_arg(call, "split_type")?)?)
                }
                "resize" => widget.resize(split_resize_from_value(value_arg(call, "resize")?)?),
                "join" => widget.join(border_type_from_value(value_arg(call, "join")?)?),
                "join0" | "joinstart" => {
                    widget.join_0(border_type_from_value(value_arg(call, "join_0")?)?)
                }
                "join1" | "joinend" => {
                    widget.join_1(border_type_from_value(value_arg(call, "join_1")?)?)
                }
                "block" => widget.block(schema_block_from_value(value_arg(call, "block")?)?),
                "styles" => widget.styles(split_style_from_value(value_arg(call, "styles")?)?),
                "style" => widget.style(style_from_value(value_arg(call, "style")?)?),
                "arrowstyle" => {
                    widget.arrow_style(style_from_value(value_arg(call, "arrow_style")?)?)
                }
                "dragstyle" => widget.drag_style(style_from_value(value_arg(call, "drag_style")?)?),
                "markoffset" => widget.mark_offset(u16_from_value(
                    value_arg(call, "mark_offset")?,
                    "mark_offset",
                )?),
                "mark0" => {
                    widget.mark_0(static_str_from_value(value_arg(call, "mark_0")?, "mark_0")?)
                }
                "mark1" => {
                    widget.mark_1(static_str_from_value(value_arg(call, "mark_1")?, "mark_1")?)
                }
                other => bail!("unknown rat-widget Split method `{other}`"),
            };
        }
    }

    Ok(widget)
}

pub fn rat_widget_splitter_state_from_value(value: &Value) -> Result<RatWidgetSplitterState> {
    let root_obj = value.as_object();
    let props = value.get("props").unwrap_or(value);
    let props_obj = props.as_object();

    let id = root_obj
        .and_then(|o| o.get("id"))
        .or_else(|| props_obj.and_then(|o| o.get("id")))
        .and_then(Value::as_str);

    let mut state = if let Some(id) = id {
        SplitState::named(id)
    } else {
        SplitState::new()
    };

    let state_value = root_obj
        .and_then(|o| o.get("state"))
        .or_else(|| props_obj.and_then(|o| o.get("state")));

    if let Some(obj) = state_value.and_then(Value::as_object) {
        apply_splitter_state_object(&mut state, obj)?;
    }

    Ok(state)
}

pub fn apply_rat_widget_splitter_state_from_value(
    state: &mut RatWidgetSplitterState,
    value: &Value,
) -> Result<()> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget Split state update must be an object"))?;
    apply_splitter_state_object(state, obj)
}

pub fn render_schema_rat_widget_splitter(
    frame: &mut Frame<'_>,
    area: Rect,
    schema_or_props: &Value,
    state: &mut RatWidgetSplitterState,
) -> Result<()> {
    render_schema_rat_widget_splitter_to_buffer(area, frame.buffer_mut(), schema_or_props, state)
}

pub fn render_schema_rat_widget_splitter_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetSplitterState,
) -> Result<()> {
    let widget = schema_rat_widget_splitter_from_value(schema_or_props)?;
    StatefulWidget::render(widget, area, buf, state);
    Ok(())
}

pub fn render_schema_rat_widget_splitter_layout_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetSplitterState,
) -> Result<Vec<Rect>> {
    let widget = schema_rat_widget_splitter_from_value(schema_or_props)?;
    let (layout, _split) = widget.into_widgets();
    StatefulWidget::render(layout, area, buf, state);
    Ok(state.widget_areas.clone())
}

pub fn render_schema_rat_widget_splitter_chrome_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    schema_or_props: &Value,
    state: &mut RatWidgetSplitterState,
) -> Result<()> {
    let widget = schema_rat_widget_splitter_from_value(schema_or_props)?;
    let (_layout, split) = widget.into_widgets();
    StatefulWidget::render(split, area, buf, state);
    Ok(())
}

pub fn rat_widget_splitter_state_to_json(state: &RatWidgetSplitterState) -> Value {
    json!({
        "area": rect_to_json(state.area),
        "inner": rect_to_json(state.inner),
        "widget_areas": state.widget_areas.iter().map(|r| rect_to_json(*r)).collect::<Vec<_>>(),
        "splitline_areas": state.splitline_areas.iter().map(|r| rect_to_json(*r)).collect::<Vec<_>>(),
        "mark_offset": state.mark_offset,
        "direction": direction_to_str(state.direction),
        "split_type": format!("{:?}", state.split_type),
        "resize": format!("{:?}", state.resize),
        "area_lengths": state.area_lengths(),
        "hidden_lengths": state.hidden_lengths(),
        "focus_marker": state.focus_marker,
    })
}

fn apply_splitter_state_object(
    state: &mut RatWidgetSplitterState,
    obj: &serde_json::Map<String, Value>,
) -> Result<()> {
    if let Some(v) = obj.get("area_lengths").or_else(|| obj.get("lengths")) {
        state.set_area_lengths(u16_vec_from_value(v, "area_lengths")?);
    }
    if let Some(v) = obj.get("hidden_lengths") {
        state.set_hidden_lengths(u16_vec_from_value(v, "hidden_lengths")?);
    }
    if let Some(v) = obj.get("focused").or_else(|| obj.get("focus")) {
        state.focus.set(bool_from_value(v, "focused")?);
    }
    if let Some(v) = obj.get("focus_marker") {
        state.focus_marker = if v.is_null() {
            None
        } else {
            Some(usize_from_value(v, "focus_marker")?)
        };
    }
    if let Some(v) = obj.get("set_area_len") {
        let (idx, len) = indexed_u16_from_value(v, "set_area_len")?;
        state.set_area_len(idx, len);
    }
    if let Some(v) = obj.get("set_split_pos") {
        let (idx, pos) = indexed_u16_from_value(v, "set_split_pos")?;
        state.set_split_pos(idx, pos);
    }

    Ok(())
}

fn split_style_from_value(value: &Value) -> Result<SplitStyle> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("SplitStyle must be an object"))?;
    let mut style = SplitStyle::default();

    if let Some(v) = obj.get("style") {
        style.style = style_from_value(v)?;
    }
    if let Some(v) = obj.get("block") {
        style.block = Some(schema_block_from_value(v)?);
    }
    if let Some(v) = obj.get("border_style") {
        style.border_style = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("title_style") {
        style.title_style = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("arrow_style") {
        style.arrow_style = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("drag_style") {
        style.drag_style = Some(style_from_value(v)?);
    }
    if let Some(v) = obj.get("horizontal_mark") {
        style.horizontal_mark = Some(static_str_from_value(v, "horizontal_mark")?);
    }
    if let Some(v) = obj.get("vertical_mark") {
        style.vertical_mark = Some(static_str_from_value(v, "vertical_mark")?);
    }

    Ok(style)
}

fn constraints_from_value(value: &Value) -> Result<Vec<Constraint>> {
    value
        .as_array()
        .ok_or_else(|| anyhow!("Split constraints must be an array"))?
        .iter()
        .map(constraint_from_value)
        .collect()
}

fn constraint_from_value(value: &Value) -> Result<Constraint> {
    if let Some(n) = value.as_u64() {
        return Ok(Constraint::Length(u16_checked(n, "constraint length")?));
    }
    if let Some(s) = value.as_str() {
        return constraint_from_str(s);
    }
    if let Some(obj) = value.as_object() {
        if let Some(v) = obj.get("length").or_else(|| obj.get("len")) {
            return Ok(Constraint::Length(u16_from_value(v, "length")?));
        }
        if let Some(v) = obj.get("min") {
            return Ok(Constraint::Min(u16_from_value(v, "min")?));
        }
        if let Some(v) = obj.get("max") {
            return Ok(Constraint::Max(u16_from_value(v, "max")?));
        }
        if let Some(v) = obj.get("percentage").or_else(|| obj.get("percent")) {
            return Ok(Constraint::Percentage(u16_from_value(v, "percentage")?));
        }
        if let Some(v) = obj.get("fill") {
            return Ok(Constraint::Fill(u16_from_value(v, "fill")?));
        }
        if let Some(v) = obj.get("ratio") {
            let arr = v
                .as_array()
                .ok_or_else(|| anyhow!("ratio must be [numerator, denominator]"))?;
            if arr.len() != 2 {
                bail!("ratio must contain exactly two values");
            }
            return Ok(Constraint::Ratio(
                u32_from_value(&arr[0], "ratio numerator")?,
                u32_from_value(&arr[1], "ratio denominator")?,
            ));
        }
    }
    bail!("constraint must be number, string, or object")
}

fn constraint_from_str(input: &str) -> Result<Constraint> {
    let s = input.trim().to_ascii_lowercase().replace(['-', ' '], "_");
    if s == "fill" {
        return Ok(Constraint::Fill(1));
    }
    if let Some(n) = s.strip_prefix("fill:").or_else(|| s.strip_prefix("fill_")) {
        return Ok(Constraint::Fill(parse_u16(n, "fill")?));
    }
    if let Some(n) = s.strip_prefix("len:").or_else(|| s.strip_prefix("length:")) {
        return Ok(Constraint::Length(parse_u16(n, "length")?));
    }
    if let Some(n) = s.strip_prefix("min:") {
        return Ok(Constraint::Min(parse_u16(n, "min")?));
    }
    if let Some(n) = s.strip_prefix("max:") {
        return Ok(Constraint::Max(parse_u16(n, "max")?));
    }
    if let Some(n) = s
        .strip_prefix("percentage:")
        .or_else(|| s.strip_prefix("percent:"))
        .or_else(|| s.strip_prefix("percentage_"))
        .or_else(|| s.strip_prefix("percent_"))
    {
        return Ok(Constraint::Percentage(parse_u16(n, "percentage")?));
    }
    if let Some(n) = s.strip_suffix('%') {
        return Ok(Constraint::Percentage(parse_u16(n, "percentage")?));
    }
    if let Some((a, b)) = s.split_once('/') {
        return Ok(Constraint::Ratio(
            parse_u32(a, "ratio numerator")?,
            parse_u32(b, "ratio denominator")?,
        ));
    }
    Ok(Constraint::Length(parse_u16(&s, "constraint length")?))
}

fn direction_from_value(value: &Value) -> Result<Direction> {
    let name = value
        .as_str()
        .ok_or_else(|| anyhow!("direction must be a string"))?;
    match normalize_name(name).as_str() {
        "horizontal" | "h" => Ok(Direction::Horizontal),
        "vertical" | "v" => Ok(Direction::Vertical),
        other => bail!("unknown Direction `{other}`"),
    }
}

fn direction_to_str(direction: Direction) -> &'static str {
    match direction {
        Direction::Horizontal => "horizontal",
        Direction::Vertical => "vertical",
    }
}

fn split_type_from_value(value: &Value) -> Result<SplitType> {
    let name = value
        .as_str()
        .ok_or_else(|| anyhow!("split_type must be a string"))?;
    match normalize_name(name).as_str() {
        "fullempty" | "empty" => Ok(SplitType::FullEmpty),
        "fullplain" | "plain" => Ok(SplitType::FullPlain),
        "fulldouble" | "double" => Ok(SplitType::FullDouble),
        "fullthick" | "thick" => Ok(SplitType::FullThick),
        "fullquadrantinside" | "quadrantinside" => Ok(SplitType::FullQuadrantInside),
        "fullquadrantoutside" | "quadrantoutside" => Ok(SplitType::FullQuadrantOutside),
        "scroll" => Ok(SplitType::Scroll),
        "widget" => Ok(SplitType::Widget),
        other => bail!("unknown SplitType `{other}`"),
    }
}

fn split_resize_from_value(value: &Value) -> Result<SplitResize> {
    let name = value
        .as_str()
        .ok_or_else(|| anyhow!("resize must be a string"))?;
    match normalize_name(name).as_str() {
        "neighbours" | "neighbors" => Ok(SplitResize::Neighbours),
        "full" => Ok(SplitResize::Full),
        other => bail!("unknown SplitResize `{other}`"),
    }
}

fn resize_constraint_from_value(value: &Value) -> Result<ResizeConstraint> {
    let name = value
        .as_str()
        .ok_or_else(|| anyhow!("resize_constraint must be a string"))?;
    match normalize_name(name).as_str() {
        "fixed" => Ok(ResizeConstraint::Fixed),
        "scaleproportional" | "proportional" | "scale" => Ok(ResizeConstraint::ScaleProportional),
        "scaleequal" | "equal" => Ok(ResizeConstraint::ScaleEqual),
        other => bail!("unknown ResizeConstraint `{other}`"),
    }
}

fn border_type_from_value(value: &Value) -> Result<BorderType> {
    let name = value
        .as_str()
        .ok_or_else(|| anyhow!("border type must be a string"))?;
    match normalize_name(name).as_str() {
        "plain" => Ok(BorderType::Plain),
        "rounded" => Ok(BorderType::Rounded),
        "double" => Ok(BorderType::Double),
        "thick" => Ok(BorderType::Thick),
        "quadrantinside" => Ok(BorderType::QuadrantInside),
        "quadrantoutside" => Ok(BorderType::QuadrantOutside),
        other => bail!("unknown BorderType `{other}`"),
    }
}

fn indexed_u16_from_value(value: &Value, field: &str) -> Result<(usize, u16)> {
    if let Some(arr) = value.as_array() {
        if arr.len() != 2 {
            bail!("{field} must be [index, value]");
        }
        return Ok((
            usize_from_value(&arr[0], "index")?,
            u16_from_value(&arr[1], field)?,
        ));
    }

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("{field} must be [index, value] or object"))?;
    let idx = usize_from_value(
        obj.get("index")
            .or_else(|| obj.get("idx"))
            .ok_or_else(|| anyhow!("{field} requires index"))?,
        "index",
    )?;
    let val = u16_from_value(
        obj.get("value")
            .or_else(|| obj.get("len"))
            .or_else(|| obj.get("pos"))
            .ok_or_else(|| anyhow!("{field} requires value"))?,
        field,
    )?;
    Ok((idx, val))
}

fn u16_vec_from_value(value: &Value, field: &str) -> Result<Vec<u16>> {
    value
        .as_array()
        .ok_or_else(|| anyhow!("{field} must be an array"))?
        .iter()
        .map(|v| u16_from_value(v, field))
        .collect()
}

fn value_arg<'a>(call: &'a Value, name: &str) -> Result<&'a Value> {
    call.get(name)
        .or_else(|| call.get("value"))
        .ok_or_else(|| anyhow!("rat-widget Split `{name}` call requires `{name}` or `value`"))
}

fn static_str_from_value(value: &Value, field: &str) -> Result<&'static str> {
    let s = value
        .as_str()
        .ok_or_else(|| anyhow!("{field} must be a string"))?;
    Ok(super::static_text::intern(s))
}

fn bool_from_value(value: &Value, field: &str) -> Result<bool> {
    value
        .as_bool()
        .ok_or_else(|| anyhow!("{field} must be a bool"))
}

fn usize_from_value(value: &Value, field: &str) -> Result<usize> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{field} must be a non-negative integer"))?;
    if n > usize::MAX as u64 {
        bail!("{field} exceeds usize::MAX");
    }
    Ok(n as usize)
}

fn u16_from_value(value: &Value, field: &str) -> Result<u16> {
    u16_checked(
        value
            .as_u64()
            .ok_or_else(|| anyhow!("{field} must be a non-negative integer"))?,
        field,
    )
}

fn u32_from_value(value: &Value, field: &str) -> Result<u32> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{field} must be a non-negative integer"))?;
    if n > u32::MAX as u64 {
        bail!("{field} exceeds u32::MAX");
    }
    Ok(n as u32)
}

fn u16_checked(n: u64, field: &str) -> Result<u16> {
    if n > u16::MAX as u64 {
        bail!("{field} exceeds u16::MAX");
    }
    Ok(n as u16)
}

fn parse_u16(input: &str, field: &str) -> Result<u16> {
    input
        .trim()
        .parse::<u16>()
        .with_context(|| format!("invalid {field}"))
}

fn parse_u32(input: &str, field: &str) -> Result<u32> {
    input
        .trim()
        .parse::<u32>()
        .with_context(|| format!("invalid {field}"))
}

fn rect_to_json(rect: Rect) -> Value {
    json!({ "x": rect.x, "y": rect.y, "width": rect.width, "height": rect.height })
}

fn normalize_name(name: &str) -> String {
    name.trim()
        .to_ascii_lowercase()
        .replace(['-', '_', ' '], "")
}
