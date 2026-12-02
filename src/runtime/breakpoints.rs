use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Breakpoint {
    pub id: String,
    pub min_width: Option<u16>,
    pub max_width: Option<u16>,
    pub min_height: Option<u16>,
    pub max_height: Option<u16>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BreakpointSet {
    breakpoints: Vec<Breakpoint>,
    active: Option<String>,
    width: u16,
    height: u16,
}

impl BreakpointSet {
    pub fn from_schema(schema: &Value) -> Result<Self> {
        let Some(value) = schema.as_object().and_then(|obj| obj.get("breakpoints")) else {
            return Ok(Self::default());
        };
        let Some(entries) = value.as_object() else {
            bail!("`breakpoints` must be an object keyed by breakpoint ID");
        };

        let mut breakpoints = Vec::with_capacity(entries.len());
        for (id, value) in entries {
            breakpoints.push(breakpoint_from_value(id, value)?);
        }

        for left_index in 0..breakpoints.len() {
            for right_index in (left_index + 1)..breakpoints.len() {
                let left = &breakpoints[left_index];
                let right = &breakpoints[right_index];
                if left.overlaps(right) {
                    bail!(
                        "breakpoints `{}` and `{}` overlap; multiple matching breakpoints are not allowed",
                        left.id,
                        right.id
                    );
                }
            }
        }

        Ok(Self {
            breakpoints,
            active: None,
            width: 0,
            height: 0,
        })
    }

    pub fn breakpoints(&self) -> &[Breakpoint] {
        &self.breakpoints
    }

    pub fn active(&self) -> Option<&str> {
        self.active.as_deref()
    }

    pub fn width(&self) -> u16 {
        self.width
    }

    pub fn height(&self) -> u16 {
        self.height
    }

    pub fn update_size(&mut self, width: u16, height: u16) -> bool {
        let active = self
            .breakpoints
            .iter()
            .find(|breakpoint| breakpoint.matches(width, height))
            .map(|breakpoint| breakpoint.id.clone());

        let changed = self.width != width || self.height != height || self.active != active;
        self.width = width;
        self.height = height;
        self.active = active;
        changed
    }
}

impl Breakpoint {
    pub fn matches(&self, width: u16, height: u16) -> bool {
        self.min_width.map_or(true, |min| width >= min)
            && self.max_width.map_or(true, |max| width <= max)
            && self.min_height.map_or(true, |min| height >= min)
            && self.max_height.map_or(true, |max| height <= max)
    }

    fn overlaps(&self, other: &Self) -> bool {
        ranges_overlap(
            self.min_width,
            self.max_width,
            other.min_width,
            other.max_width,
        ) && ranges_overlap(
            self.min_height,
            self.max_height,
            other.min_height,
            other.max_height,
        )
    }
}

fn breakpoint_from_value(id: &str, value: &Value) -> Result<Breakpoint> {
    let Some(obj) = value.as_object() else {
        bail!("breakpoint `{id}` must be an object");
    };
    let width = axis_bounds(id, "width", obj)?;
    let height = axis_bounds(id, "height", obj)?;

    Ok(Breakpoint {
        id: id.to_string(),
        min_width: width.0,
        max_width: width.1,
        min_height: height.0,
        max_height: height.1,
    })
}

fn axis_bounds(
    breakpoint_id: &str,
    axis: &str,
    obj: &Map<String, Value>,
) -> Result<(Option<u16>, Option<u16>)> {
    let Some(value) = obj.get(axis) else {
        return Ok((None, None));
    };
    let Some(bounds) = value.as_object() else {
        bail!("breakpoint `{breakpoint_id}` `{axis}` must be an object");
    };
    let min = bound_value(breakpoint_id, axis, "min", bounds.get("min"))?;
    let max = bound_value(breakpoint_id, axis, "max", bounds.get("max"))?;
    if let (Some(min), Some(max)) = (min, max) {
        if min > max {
            bail!("breakpoint `{breakpoint_id}` `{axis}` min ({min}) exceeds max ({max})");
        }
    }
    Ok((min, max))
}

fn bound_value(
    breakpoint_id: &str,
    axis: &str,
    bound: &str,
    value: Option<&Value>,
) -> Result<Option<u16>> {
    let Some(value) = value else {
        return Ok(None);
    };
    let Some(value) = value.as_u64().and_then(|value| u16::try_from(value).ok()) else {
        bail!("breakpoint `{breakpoint_id}` `{axis}.{bound}` must be an integer from 0 to 65535");
    };
    Ok(Some(value))
}

fn ranges_overlap(
    left_min: Option<u16>,
    left_max: Option<u16>,
    right_min: Option<u16>,
    right_max: Option<u16>,
) -> bool {
    left_min.unwrap_or(0) <= right_max.unwrap_or(u16::MAX)
        && right_min.unwrap_or(0) <= left_max.unwrap_or(u16::MAX)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn parses_object_breakpoints_and_selects_matching_id() {
        let schema = json!({
            "breakpoints": {
                "compact": {"width":{"min":0,"max":79},"height":{"min":0}},
                "wide": {"width":{"min":80},"height":{"min":0}}
            }
        });
        let mut set = BreakpointSet::from_schema(&schema).unwrap();
        set.update_size(40, 20);
        assert_eq!(set.active(), Some("compact"));
        set.update_size(120, 20);
        assert_eq!(set.active(), Some("wide"));
    }

    #[test]
    fn overlapping_breakpoints_are_rejected() {
        let schema = json!({
            "breakpoints": {
                "a": {"width":{"min":0,"max":100}},
                "b": {"width":{"min":50,"max":150}}
            }
        });
        let error = BreakpointSet::from_schema(&schema).unwrap_err().to_string();
        assert!(error.contains("overlap"));
    }

    #[test]
    fn touching_non_overlapping_ranges_are_valid() {
        let schema = json!({
            "breakpoints": {
                "a": {"width":{"max":79}},
                "b": {"width":{"min":80}}
            }
        });
        BreakpointSet::from_schema(&schema).unwrap();
    }
}
