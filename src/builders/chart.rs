//! Schema builder for `ratatui::widgets::Chart`.
//!
//! Covers the normal public configuration surface of Chart plus its direct value types:
//! `Dataset`, `Axis`, `GraphType`, `LegendPosition`, data points, constraints, and styles.

use anyhow::{Context, Result, anyhow, bail};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::Constraint,
    symbols::Marker,
    text::Line,
    widgets::{Axis, Block, Chart, Dataset, GraphType, LegendPosition, Widget},
};
use serde_json::Value;
use std::{
    collections::{HashMap, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    str::FromStr,
    sync::{LazyLock, Mutex},
};

use super::{
    block::{borrowed_schema_block_from_value, schema_block_from_value},
    line::schema_line_from_value,
    style::style_from_value,
};

pub fn schema_chart_from_str(schema: &str) -> Result<Chart<'static>> {
    let value: Value = serde_json::from_str(schema).context("invalid Chart schema JSON")?;
    schema_chart_from_value(&value)
}

pub fn schema_chart_from_value(value: &Value) -> Result<Chart<'static>> {
    chart_from_props(chart_props(value))
}

fn chart_props(value: &Value) -> &Value {
    if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatatuiChart" | "rChart")
    ) {
        value.get("props").unwrap_or(&Value::Null)
    } else {
        value
    }
}

/// Legacy owned-configuration builder: the returned static Chart allocates
/// point storage for the lifetime of the process. Prefer the render helpers for repeatedly changing data.
pub fn chart_from_props(props: &Value) -> Result<Chart<'static>> {
    let datasets = chart_dataset_values(props)?
        .iter()
        .map(dataset_from_value)
        .collect::<Result<Vec<_>>>()?;
    chart_with_datasets(props, datasets, schema_block_from_value)
}

fn chart_dataset_values(props: &Value) -> Result<&[Value]> {
    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("Chart props must be an object"))?;
    match obj.get("datasets").or_else(|| obj.get("data")) {
        Some(value) => value
            .as_array()
            .map(Vec::as_slice)
            .ok_or_else(|| anyhow!("Chart datasets/data must be an array")),
        None => Ok(&[]),
    }
}

fn chart_with_datasets<'a, 'v>(
    props: &'v Value,
    datasets: Vec<Dataset<'a>>,
    build_block: impl Fn(&'v Value) -> Result<Block<'a>>,
) -> Result<Chart<'a>> {
    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("Chart props must be an object"))?;
    let mut chart = Chart::new(datasets);

    if let Some(v) = obj.get("block") {
        chart = chart.block(build_block(v)?);
    }
    if let Some(v) = obj.get("style") {
        chart = chart.style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("x_axis") {
        chart = chart.x_axis(axis_from_value(v)?);
    }
    if let Some(v) = obj.get("y_axis") {
        chart = chart.y_axis(axis_from_value(v)?);
    }
    if let Some(v) = obj.get("hidden_legend_constraints") {
        chart = chart.hidden_legend_constraints(constraint_pair_from_value(v)?);
    }
    if let Some(v) = obj.get("legend_position") {
        chart = chart.legend_position(legend_position_option_from_value(v)?);
    }

    if let Some(v) = obj.get("calls") {
        let calls = v
            .as_array()
            .ok_or_else(|| anyhow!("Chart calls must be an array"))?;
        for call in calls {
            let c = call
                .as_object()
                .ok_or_else(|| anyhow!("Chart call must be an object"))?;
            let method = c
                .get("method")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("Chart call missing method"))?;
            chart = match normalize(method).as_str() {
                "block" => chart.block(build_block(arg(c, "block", "value")?)?),
                "style" => chart.style(style_from_value(arg(c, "style", "value")?)?),
                "x_axis" => chart.x_axis(axis_from_value(arg(c, "axis", "value")?)?),
                "y_axis" => chart.y_axis(axis_from_value(arg(c, "axis", "value")?)?),
                "hidden_legend_constraints" => chart.hidden_legend_constraints(
                    constraint_pair_from_value(arg(c, "constraints", "value")?)?,
                ),
                "legend_position" => chart.legend_position(legend_position_option_from_value(
                    arg(c, "position", "value")?,
                )?),
                other => bail!("unknown Chart schema method `{other}`"),
            };
        }
    }

    Ok(chart)
}

// Keep the coordinates alive for exactly one render. Chart borrows slices
// from this storage instead of allocating permanent data for each frame.
fn chart_points(props: &Value) -> Result<Vec<Vec<(f64, f64)>>> {
    chart_dataset_values(props)?
        .iter()
        .map(
            |dataset| match dataset.get("data").or_else(|| dataset.get("points")) {
                Some(points) => points_from_value(points),
                None => Ok(Vec::new()),
            },
        )
        .collect()
}

fn chart_with_points<'a>(props: &'a Value, points: &'a [Vec<(f64, f64)>]) -> Result<Chart<'a>> {
    let datasets = chart_dataset_values(props)?
        .iter()
        .zip(points)
        .map(|(dataset, coords)| dataset_with_points(dataset, coords))
        .collect::<Result<Vec<_>>>()?;
    chart_with_datasets(props, datasets, borrowed_schema_block_from_value)
}

pub fn render_schema_chart(
    frame: &mut Frame<'_>,
    area: ratatui::layout::Rect,
    props_or_node: &Value,
) -> Result<()> {
    let props = chart_props(props_or_node);
    let points = chart_points(props)?;
    let chart = chart_with_points(props, &points)?;
    frame.render_widget(chart, area);
    Ok(())
}

pub fn render_schema_chart_to_buffer(
    area: ratatui::layout::Rect,
    buf: &mut Buffer,
    props_or_node: &Value,
) -> Result<()> {
    let props = chart_props(props_or_node);
    let points = chart_points(props)?;
    let chart = chart_with_points(props, &points)?;
    Widget::render(chart, area, buf);
    Ok(())
}

pub fn datasets_from_value(value: &Value) -> Result<Vec<Dataset<'static>>> {
    let arr = value
        .as_array()
        .ok_or_else(|| anyhow!("Chart datasets/data must be an array"))?;
    arr.iter().map(dataset_from_value).collect()
}

/// Compatibility builder returning a static dataset. For ordinary rendering,
/// use render_schema_chart or render_schema_chart_to_buffer instead.
pub fn dataset_from_value(value: &Value) -> Result<Dataset<'static>> {
    let points: &'static [(f64, f64)] = match value.get("data").or_else(|| value.get("points")) {
        Some(points) => intern_static_points(points_from_value(points)?),
        None => &[],
    };
    dataset_with_points(value, points)
}

// Only the compatibility builder needs process-lifetime coordinates. Reuse
// identical series without changing their order or floating-point bit patterns.
type StaticPoints = &'static [(f64, f64)];
static STATIC_POINTS: LazyLock<Mutex<HashMap<u64, Vec<StaticPoints>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn intern_static_points(points: Vec<(f64, f64)>) -> StaticPoints {
    if points.is_empty() {
        return &[];
    }
    let mut hasher = DefaultHasher::new();
    points.len().hash(&mut hasher);
    for (x, y) in &points {
        x.to_bits().hash(&mut hasher);
        y.to_bits().hash(&mut hasher);
    }
    let mut cache = STATIC_POINTS
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    // Resolve hash collisions against the retained slices, without keeping
    // a duplicate copy of every dataset as a cache key.
    let bucket = cache.entry(hasher.finish()).or_default();
    if let Some(&existing) = bucket.iter().find(|existing| {
        existing.len() == points.len()
            && existing.iter().zip(&points).all(|((ax, ay), (bx, by))| {
                ax.to_bits() == bx.to_bits() && ay.to_bits() == by.to_bits()
            })
    }) {
        return existing;
    }
    let stored: StaticPoints = Box::leak(points.into_boxed_slice());
    bucket.push(stored);
    stored
}

fn dataset_with_points<'a>(value: &Value, points: &'a [(f64, f64)]) -> Result<Dataset<'a>> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("Dataset must be an object"))?;
    let mut dataset = Dataset::default();

    if let Some(v) = obj.get("name") {
        dataset = dataset.name(schema_line_from_value(v)?);
    }
    if obj.contains_key("data") || obj.contains_key("points") {
        dataset = dataset.data(points);
    }
    if let Some(v) = obj.get("marker") {
        dataset = dataset.marker(marker_from_value(v)?);
    }
    if let Some(v) = obj.get("graph_type") {
        dataset = dataset.graph_type(graph_type_from_value(v)?);
    }
    if let Some(v) = obj.get("style") {
        dataset = dataset.style(style_from_value(v)?);
    }

    Ok(dataset)
}

pub fn axis_from_value(value: &Value) -> Result<Axis<'static>> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("Axis must be an object"))?;
    let mut axis = Axis::default();
    if let Some(v) = obj.get("title") {
        axis = axis.title(schema_line_from_value(v)?);
    }
    if let Some(v) = obj.get("bounds") {
        axis = axis.bounds(f64_pair(v, "axis.bounds")?);
    }
    if let Some(v) = obj.get("labels") {
        axis = axis.labels(lines_from_value(v)?);
    }
    if let Some(v) = obj.get("style") {
        axis = axis.style(style_from_value(v)?);
    }
    if let Some(v) = obj.get("labels_alignment") {
        axis = axis.labels_alignment(alignment_from_value(v)?);
    }
    Ok(axis)
}

fn lines_from_value(value: &Value) -> Result<Vec<Line<'static>>> {
    let arr = value
        .as_array()
        .ok_or_else(|| anyhow!("labels must be an array"))?;
    arr.iter().map(schema_line_from_value).collect()
}

pub fn graph_type_from_value(value: &Value) -> Result<GraphType> {
    let s = value
        .as_str()
        .ok_or_else(|| anyhow!("GraphType must be a string"))?;
    GraphType::from_str(s).map_err(|_| anyhow!("unknown GraphType `{s}`"))
}

pub fn legend_position_option_from_value(value: &Value) -> Result<Option<LegendPosition>> {
    if value.is_null() || value.as_bool() == Some(false) {
        return Ok(None);
    }
    Ok(Some(legend_position_from_value(value)?))
}

pub fn legend_position_from_value(value: &Value) -> Result<LegendPosition> {
    let s = value
        .as_str()
        .ok_or_else(|| anyhow!("LegendPosition must be string/null/false"))?;
    match normalize(s).as_str() {
        "top" => Ok(LegendPosition::Top),
        "top_right" | "topright" => Ok(LegendPosition::TopRight),
        "top_left" | "topleft" => Ok(LegendPosition::TopLeft),
        "left" => Ok(LegendPosition::Left),
        "right" => Ok(LegendPosition::Right),
        "bottom" => Ok(LegendPosition::Bottom),
        "bottom_right" | "bottomright" => Ok(LegendPosition::BottomRight),
        "bottom_left" | "bottomleft" => Ok(LegendPosition::BottomLeft),
        other => bail!("unknown LegendPosition `{other}`"),
    }
}

pub fn constraint_pair_from_value(value: &Value) -> Result<(Constraint, Constraint)> {
    if let Some(arr) = value.as_array() {
        if arr.len() != 2 {
            bail!("hidden_legend_constraints array must have 2 constraints");
        }
        return Ok((
            constraint_from_value(&arr[0])?,
            constraint_from_value(&arr[1])?,
        ));
    }
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("hidden_legend_constraints must be [w,h] or object"))?;
    Ok((
        constraint_from_value(
            obj.get("width")
                .or_else(|| obj.get("w"))
                .ok_or_else(|| anyhow!("missing width/w constraint"))?,
        )?,
        constraint_from_value(
            obj.get("height")
                .or_else(|| obj.get("h"))
                .ok_or_else(|| anyhow!("missing height/h constraint"))?,
        )?,
    ))
}

pub fn constraint_from_value(value: &Value) -> Result<Constraint> {
    if let Some(n) = value.as_u64() {
        return Ok(Constraint::Length(
            u16::try_from(n).map_err(|_| anyhow!("length must fit in u16"))?,
        ));
    }
    if let Some(obj) = value.as_object() {
        if let Some(v) = obj.get("length") {
            return Ok(Constraint::Length(u16_from_value(v, "length")?));
        }
        if let Some(v) = obj.get("min") {
            return Ok(Constraint::Min(u16_from_value(v, "min")?));
        }
        if let Some(v) = obj.get("max") {
            return Ok(Constraint::Max(u16_from_value(v, "max")?));
        }
        if let Some(v) = obj.get("percentage") {
            return Ok(Constraint::Percentage(u16_from_value(v, "percentage")?));
        }
        if let Some(v) = obj.get("fill") {
            return Ok(Constraint::Fill(u16_from_value(v, "fill")?));
        }
        if let Some(v) = obj.get("ratio") {
            let arr = v.as_array().ok_or_else(|| anyhow!("ratio must be [n,d]"))?;
            if arr.len() != 2 {
                bail!("ratio must have 2 values");
            }
            return Ok(Constraint::Ratio(
                u32_from_value(&arr[0], "ratio[0]")?,
                u32_from_value(&arr[1], "ratio[1]")?,
            ));
        }
    }
    bail!("constraint must be number or object")
}

fn marker_from_value(value: &Value) -> Result<Marker> {
    let s = value
        .as_str()
        .ok_or_else(|| anyhow!("Marker must be a string"))?;
    match normalize(s).as_str() {
        "dot" => Ok(Marker::Dot),
        "block" => Ok(Marker::Block),
        "bar" => Ok(Marker::Bar),
        "braille" => Ok(Marker::Braille),
        "halfblock" | "half_block" => Ok(Marker::HalfBlock),
        "quadrant" => Ok(Marker::Quadrant),
        "sextant" => Ok(Marker::Sextant),
        "octant" => Ok(Marker::Octant),
        // other if other.chars().count() == 1 => Ok(Marker::Custom(other.chars().next().unwrap())),
        other => bail!("unknown Marker `{other}`"),
    }
}

fn alignment_from_value(value: &Value) -> Result<ratatui::layout::Alignment> {
    let s = value
        .as_str()
        .ok_or_else(|| anyhow!("alignment must be string"))?;
    match normalize(s).as_str() {
        "left" => Ok(ratatui::layout::Alignment::Left),
        "center" | "centre" => Ok(ratatui::layout::Alignment::Center),
        "right" => Ok(ratatui::layout::Alignment::Right),
        other => bail!("unknown alignment `{other}`"),
    }
}

fn points_from_value(value: &Value) -> Result<Vec<(f64, f64)>> {
    let arr = value
        .as_array()
        .ok_or_else(|| anyhow!("data points must be an array"))?;
    let mut out = Vec::new();
    for item in arr {
        out.push(f64_pair_tuple(item, "data point")?);
    }
    Ok(out)
}

fn f64_pair(value: &Value, label: &str) -> Result<[f64; 2]> {
    let arr = value
        .as_array()
        .ok_or_else(|| anyhow!("{label} must be [a,b]"))?;
    if arr.len() != 2 {
        bail!("{label} must have exactly 2 numbers");
    }
    Ok([
        f64_from_value(&arr[0], label)?,
        f64_from_value(&arr[1], label)?,
    ])
}

fn f64_pair_tuple(value: &Value, label: &str) -> Result<(f64, f64)> {
    let arr = value
        .as_array()
        .ok_or_else(|| anyhow!("{label} must be [x,y]"))?;
    if arr.len() != 2 {
        bail!("{label} must have exactly 2 numbers");
    }
    Ok((
        f64_from_value(&arr[0], label)?,
        f64_from_value(&arr[1], label)?,
    ))
}

fn f64_from_value(value: &Value, label: &str) -> Result<f64> {
    value
        .as_f64()
        .ok_or_else(|| anyhow!("{label} must be number"))
}
fn u16_from_value(value: &Value, label: &str) -> Result<u16> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{label} must be a non-negative integer"))?;
    u16::try_from(n).map_err(|_| anyhow!("{label} must fit in u16"))
}
fn u32_from_value(value: &Value, label: &str) -> Result<u32> {
    let n = value
        .as_u64()
        .ok_or_else(|| anyhow!("{label} must be a non-negative integer"))?;
    u32::try_from(n).map_err(|_| anyhow!("{label} must fit in u32"))
}
fn arg<'a>(obj: &'a serde_json::Map<String, Value>, a: &str, b: &str) -> Result<&'a Value> {
    obj.get(a)
        .or_else(|| obj.get(b))
        .ok_or_else(|| anyhow!("missing {a}/{b}"))
}
fn normalize(s: &str) -> String {
    s.trim()
        .to_ascii_lowercase()
        .replace('-', "_")
        .replace(' ', "_")
}

#[cfg(test)]
mod static_points_tests {
    use super::*;

    #[test]
    fn identical_static_datasets_reuse_coordinates() {
        let first = intern_static_points(vec![(0.0, 1.0), (2.0, 3.0)]);
        let same = intern_static_points(vec![(0.0, 1.0), (2.0, 3.0)]);
        let changed = intern_static_points(vec![(-0.0, 1.0), (2.0, 3.0)]);
        assert!(std::ptr::eq(first, same));
        assert!(!std::ptr::eq(first, changed));
        assert_eq!(changed[0].0.to_bits(), (-0.0_f64).to_bits());
        assert!(intern_static_points(vec![]).is_empty());
    }
}
