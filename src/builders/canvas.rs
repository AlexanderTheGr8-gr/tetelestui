//! Schema builder for `ratatui::widgets::canvas::Canvas`.
//!
//! Important: `Canvas::paint` takes a Rust closure. JSON cannot represent arbitrary closures,
//! so this adapter exposes the normal Canvas configuration surface plus a schema list of
//! built-in paint operations (`circle`, `line`, `rectangle`, `points`, `map`, `print`, `layer`,
//! `marker`). For custom Rust `Shape` implementations, the schema runtime will still need a
//! code-side registry later.

use anyhow::{Context as AnyhowContext, Result, anyhow, bail};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::Rect,
    style::Color,
    symbols::Marker,
    text::Line as TextLine,
    widgets::{
        Widget,
        canvas::{Canvas, Circle, Context, Line, Map, MapResolution, Points, Rectangle},
    },
};
use serde_json::Value;

use super::{
    block::schema_block_from_value, color::color_from_value, line::schema_line_from_value,
};

#[derive(Debug, Clone)]
pub struct SchemaCanvas {
    props: Value,
}

impl SchemaCanvas {
    pub fn new(props_or_node: &Value) -> Result<Self> {
        let props = canvas_props(props_or_node)?.clone();
        Ok(Self { props })
    }
}

impl Widget for SchemaCanvas {
    fn render(self, area: Rect, buf: &mut Buffer) {
        // Widget::render cannot return Result. If schema is invalid, draw a tiny diagnostic.
        if let Err(err) = render_canvas_props_to_buffer(area, buf, &self.props) {
            let msg = format!("Canvas schema error: {err:#}");
            let line = TextLine::from(msg);
            line.render(area, buf);
        }
    }
}

pub fn schema_canvas_from_str(schema: &str) -> Result<SchemaCanvas> {
    let value: Value = serde_json::from_str(schema).context("invalid Canvas schema JSON")?;
    schema_canvas_from_value(&value)
}

pub fn schema_canvas_from_value(value: &Value) -> Result<SchemaCanvas> {
    SchemaCanvas::new(value)
}

pub fn render_schema_canvas(
    frame: &mut Frame<'_>,
    area: Rect,
    props_or_node: &Value,
) -> Result<()> {
    let widget = schema_canvas_from_value(props_or_node)?;
    frame.render_widget(widget, area);
    Ok(())
}

pub fn render_schema_canvas_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    props_or_node: &Value,
) -> Result<()> {
    let widget = schema_canvas_from_value(props_or_node)?;
    Widget::render(widget, area, buf);
    Ok(())
}

fn render_canvas_props_to_buffer(area: Rect, buf: &mut Buffer, props: &Value) -> Result<()> {
    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("Canvas props must be an object"))?;

    let mut canvas = Canvas::default();

    if let Some(v) = obj.get("block") {
        canvas = canvas.block(schema_block_from_value(v)?);
    }
    if let Some(v) = obj.get("x_bounds") {
        canvas = canvas.x_bounds(f64_pair(v, "x_bounds")?);
    }
    if let Some(v) = obj.get("y_bounds") {
        canvas = canvas.y_bounds(f64_pair(v, "y_bounds")?);
    }
    if let Some(v) = obj.get("background_color") {
        canvas = canvas.background_color(color_from_value(v)?);
    }
    if let Some(v) = obj.get("marker") {
        canvas = canvas.marker(marker_from_value(v)?);
    }

    let ops = obj
        .get("paint")
        .or_else(|| obj.get("ops"))
        .or_else(|| obj.get("draw"));
    let ops = canvas_ops_from_value(ops.unwrap_or(&Value::Array(Vec::new())))?;

    canvas = canvas.paint(move |ctx| {
        for op in &ops {
            apply_canvas_op(ctx, op);
        }
    });

    Widget::render(canvas, area, buf);
    Ok(())
}

fn canvas_props(value: &Value) -> Result<&Value> {
    if matches!(
        value.get("type").and_then(Value::as_str),
        Some("RatatuiCanvas" | "rCanvas")
    ) {
        Ok(value.get("props").unwrap_or(&Value::Null))
    } else {
        Ok(value)
    }
}

#[derive(Debug, Clone)]
enum CanvasOp {
    Circle {
        x: f64,
        y: f64,
        radius: f64,
        color: Color,
    },
    Line {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        color: Color,
    },
    Rectangle {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        color: Color,
    },
    Points {
        coords: Vec<(f64, f64)>,
        color: Color,
    },
    Map {
        resolution: MapResolution,
        color: Color,
    },
    Print {
        x: f64,
        y: f64,
        line: TextLine<'static>,
    },
    Layer,
    Marker(Marker),
}

fn apply_canvas_op(ctx: &mut Context<'_>, op: &CanvasOp) {
    match op {
        CanvasOp::Circle {
            x,
            y,
            radius,
            color,
        } => ctx.draw(&Circle {
            x: *x,
            y: *y,
            radius: *radius,
            color: *color,
        }),
        CanvasOp::Line {
            x1,
            y1,
            x2,
            y2,
            color,
        } => ctx.draw(&Line {
            x1: *x1,
            y1: *y1,
            x2: *x2,
            y2: *y2,
            color: *color,
        }),
        CanvasOp::Rectangle {
            x,
            y,
            width,
            height,
            color,
        } => ctx.draw(&Rectangle {
            x: *x,
            y: *y,
            width: *width,
            height: *height,
            color: *color,
        }),
        CanvasOp::Points { coords, color } => ctx.draw(&Points {
            coords: coords.as_slice(),
            color: *color,
        }),
        CanvasOp::Map { resolution, color } => ctx.draw(&Map {
            resolution: *resolution,
            color: *color,
        }),
        CanvasOp::Print { x, y, line } => ctx.print(*x, *y, line.clone()),
        CanvasOp::Layer => ctx.layer(),
        CanvasOp::Marker(marker) => ctx.marker(*marker),
    }
}

fn canvas_ops_from_value(value: &Value) -> Result<Vec<CanvasOp>> {
    let arr = value
        .as_array()
        .ok_or_else(|| anyhow!("Canvas paint/ops must be an array"))?;
    arr.iter().map(canvas_op_from_value).collect()
}

fn canvas_op_from_value(value: &Value) -> Result<CanvasOp> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("Canvas op must be an object"))?;
    let kind = obj
        .get("type")
        .or_else(|| obj.get("shape"))
        .or_else(|| obj.get("method"))
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("Canvas op requires type/shape/method"))?;

    match normalize(kind).as_str() {
        "circle" => Ok(CanvasOp::Circle {
            x: req_f64(obj, "x")?,
            y: req_f64(obj, "y")?,
            radius: req_f64(obj, "radius")?,
            color: opt_color(obj, "color", Color::White)?,
        }),
        "line" => Ok(CanvasOp::Line {
            x1: req_f64(obj, "x1")?,
            y1: req_f64(obj, "y1")?,
            x2: req_f64(obj, "x2")?,
            y2: req_f64(obj, "y2")?,
            color: opt_color(obj, "color", Color::White)?,
        }),
        "rectangle" | "rect" => Ok(CanvasOp::Rectangle {
            x: req_f64(obj, "x")?,
            y: req_f64(obj, "y")?,
            width: req_f64(obj, "width")?,
            height: req_f64(obj, "height")?,
            color: opt_color(obj, "color", Color::White)?,
        }),
        "points" => Ok(CanvasOp::Points {
            coords: points_from_value(
                obj.get("coords")
                    .or_else(|| obj.get("points"))
                    .ok_or_else(|| anyhow!("points op requires coords/points"))?,
            )?,
            color: opt_color(obj, "color", Color::White)?,
        }),
        "map" => Ok(CanvasOp::Map {
            resolution: map_resolution_from_value(
                obj.get("resolution")
                    .unwrap_or(&Value::String("low".into())),
            )?,
            color: opt_color(obj, "color", Color::White)?,
        }),
        "print" => Ok(CanvasOp::Print {
            x: req_f64(obj, "x")?,
            y: req_f64(obj, "y")?,
            line: schema_line_from_value(
                obj.get("line")
                    .or_else(|| obj.get("text"))
                    .ok_or_else(|| anyhow!("print op requires line/text"))?,
            )?,
        }),
        "layer" => Ok(CanvasOp::Layer),
        "marker" => Ok(CanvasOp::Marker(marker_from_value(
            obj.get("marker")
                .or_else(|| obj.get("value"))
                .ok_or_else(|| anyhow!("marker op requires marker/value"))?,
        )?)),
        other => bail!("unknown Canvas op `{other}`"),
    }
}

fn marker_from_value(value: &Value) -> Result<Marker> {
    if let Some(s) = value.as_str() {
        return match normalize(s).as_str() {
            "dot" => Ok(Marker::Dot),
            "block" => Ok(Marker::Block),
            "bar" => Ok(Marker::Bar),
            "braille" => Ok(Marker::Braille),
            "halfblock" | "half_block" => Ok(Marker::HalfBlock),
            "quadrant" => Ok(Marker::Quadrant),
            "sextant" => Ok(Marker::Sextant),
            "octant" => Ok(Marker::Octant),
            // other if other.chars().count() == 1 => Ok(Marker::Custom(other.chars().next().unwrap())),
            other => bail!("unknown canvas marker `{other}`"),
        };
    }
    /* if let Some(obj) = value.as_object() {
        if let Some(ch) = obj.get("custom").and_then(Value::as_str) {
            let mut chars = ch.chars();
            let c = chars.next().ok_or_else(|| anyhow!("custom marker cannot be empty"))?;
            if chars.next().is_some() { bail!("custom marker must be one char"); }
            return Ok(Marker::Custom(c));
        }
    } */
    bail!("marker must be a supported string")
}

fn map_resolution_from_value(value: &Value) -> Result<MapResolution> {
    let s = value
        .as_str()
        .ok_or_else(|| anyhow!("map resolution must be a string"))?;
    match normalize(s).as_str() {
        "low" => Ok(MapResolution::Low),
        "high" => Ok(MapResolution::High),
        other => bail!("unknown map resolution `{other}`"),
    }
}

fn points_from_value(value: &Value) -> Result<Vec<(f64, f64)>> {
    let arr = value
        .as_array()
        .ok_or_else(|| anyhow!("points coords must be an array"))?;
    let mut out = Vec::new();
    for item in arr {
        out.push(f64_pair_tuple(item, "points item")?);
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
    Ok([value_as_f64(&arr[0], label)?, value_as_f64(&arr[1], label)?])
}

fn f64_pair_tuple(value: &Value, label: &str) -> Result<(f64, f64)> {
    let arr = value
        .as_array()
        .ok_or_else(|| anyhow!("{label} must be [x,y]"))?;
    if arr.len() != 2 {
        bail!("{label} must have exactly 2 numbers");
    }
    Ok((value_as_f64(&arr[0], label)?, value_as_f64(&arr[1], label)?))
}

fn req_f64(obj: &serde_json::Map<String, Value>, key: &str) -> Result<f64> {
    value_as_f64(obj.get(key).ok_or_else(|| anyhow!("missing `{key}`"))?, key)
}

fn value_as_f64(value: &Value, label: &str) -> Result<f64> {
    value
        .as_f64()
        .ok_or_else(|| anyhow!("{label} must be a number"))
}

fn opt_color(obj: &serde_json::Map<String, Value>, key: &str, default: Color) -> Result<Color> {
    match obj.get(key) {
        Some(v) => color_from_value(v),
        None => Ok(default),
    }
}

fn normalize(s: &str) -> String {
    s.trim()
        .to_ascii_lowercase()
        .replace('-', "_")
        .replace(' ', "_")
}
