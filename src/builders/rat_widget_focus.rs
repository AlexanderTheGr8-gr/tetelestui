//! Schema helpers for `rat_widget::focus`.
//!
//! This is runtime support, not a widget builder. It keeps a schema-friendly
//! focus ring and mirrors focused flags into `rat_widget::focus::FocusFlag`.

use anyhow::{Context, Result, anyhow};
use rat_widget::focus::FocusFlag;
use serde_json::{Value, json};

#[derive(Debug, Clone)]
pub struct RatWidgetFocusItem {
    pub id: String,
    pub focus: FocusFlag,
}

#[derive(Debug, Clone, Default)]
pub struct RatWidgetFocusRing {
    pub items: Vec<RatWidgetFocusItem>,
    pub active: usize,
}

pub fn schema_rat_widget_focus_from_str(schema: &str) -> Result<RatWidgetFocusRing> {
    let value: Value =
        serde_json::from_str(schema).context("invalid rat-widget focus schema JSON")?;
    schema_rat_widget_focus_from_value(&value)
}

pub fn schema_rat_widget_focus_from_value(value: &Value) -> Result<RatWidgetFocusRing> {
    rat_widget_focus_ring_from_value(value)
}

pub fn rat_widget_focus_ring_from_value(schema_or_props: &Value) -> Result<RatWidgetFocusRing> {
    let props = focus_props(schema_or_props);
    let obj = props
        .as_object()
        .ok_or_else(|| anyhow!("rat-widget focus props must be an object"))?;

    let active = obj
        .get("active")
        .or_else(|| obj.get("selected"))
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;

    let ids = obj
        .get("items")
        .or_else(|| obj.get("ids"))
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("rat-widget focus props require items/ids array"))?;

    let mut ring = RatWidgetFocusRing {
        items: Vec::new(),
        active,
    };

    for (idx, item) in ids.iter().enumerate() {
        let id = item
            .as_str()
            .or_else(|| item.get("id").and_then(Value::as_str))
            .ok_or_else(|| anyhow!("focus item must be string or object with id"))?
            .to_string();
        let focus = FocusFlag::default();
        focus.set(idx == active);
        ring.items.push(RatWidgetFocusItem { id, focus });
    }

    rat_widget_focus_apply_active(&mut ring, active);
    Ok(ring)
}

pub fn rat_widget_focus_apply_active(ring: &mut RatWidgetFocusRing, active: usize) {
    if ring.items.is_empty() {
        ring.active = 0;
        return;
    }

    ring.active = active.min(ring.items.len().saturating_sub(1));
    for (idx, item) in ring.items.iter().enumerate() {
        item.focus.set(idx == ring.active);
    }
}

pub fn rat_widget_focus_next(ring: &mut RatWidgetFocusRing) {
    if !ring.items.is_empty() {
        rat_widget_focus_apply_active(ring, (ring.active + 1) % ring.items.len());
    }
}

pub fn rat_widget_focus_prev(ring: &mut RatWidgetFocusRing) {
    if !ring.items.is_empty() {
        let next = if ring.active == 0 {
            ring.items.len() - 1
        } else {
            ring.active - 1
        };
        rat_widget_focus_apply_active(ring, next);
    }
}

pub fn rat_widget_focus_ring_to_json(ring: &RatWidgetFocusRing) -> Value {
    json!({
        "active": ring.active,
        "items": ring.items.iter().map(|item| {
            json!({ "id": item.id, "focused": item.focus.get() })
        }).collect::<Vec<_>>()
    })
}

fn focus_props(value: &Value) -> &Value {
    value
}
