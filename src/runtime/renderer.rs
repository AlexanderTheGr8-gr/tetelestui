//! Reusable full-frame runtime renderer.
//!
//! Layers are ordered schema render passes. They do not own layout, focus,
//! modality, clearing, Escape handling, or outside-click policy. Registered
//! secondary surfaces are painted into their destination layer after that
//! layer's rooted content.

use anyhow::Result;
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};
use serde_json::Value;

use crate::builders::universal::render_schema_tui_to_buffer_with_registry;

use super::{RuntimeCore, RuntimeWidgetAdapter};

pub fn render_runtime_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    runtime: &mut RuntimeCore,
) -> Result<()> {
    runtime.set_viewport_size(area.width, area.height)?;
    // Library callers can change structural state directly between frames.
    // Rebuild first so the active binding set matches the tree about to render.
    runtime.rebuild()?;
    runtime.sync_bindings_to_native_states()?;
    let schema = runtime.resolved_schema()?;
    RuntimeWidgetAdapter::capture_mouse_routes(runtime, area, &schema)?;
    render_schema_layers_to_buffer(area, buf, runtime, &schema)?;
    // Buffer-only hosts cannot use Frame::set_cursor_position. Paint a single
    // conspicuous caret cell at the native widget's reported screen cursor.
    // This remains visible when focus_style highlights the entire input.
    if runtime.help.is_open() {
        runtime.help.render(&runtime.schema, area, buf);
    } else {
        paint_native_cursor(area, buf, runtime.screen_cursor()?);
    }
    Ok(())
}

fn paint_native_cursor(area: Rect, buf: &mut Buffer, cursor: Option<(u16, u16)>) {
    let Some((x, y)) = cursor else { return };
    if x < area.x
        || y < area.y
        || x >= area.x.saturating_add(area.width)
        || y >= area.y.saturating_add(area.height)
    {
        return;
    }
    if let Some(cell) = buf.cell_mut((x, y)) {
        cell.set_style(
            Style::default()
                .fg(Color::Black)
                .bg(Color::Yellow)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
        );
    }
}

pub fn render_schema_layers_to_buffer(
    root_area: Rect,
    buf: &mut Buffer,
    runtime: &mut RuntimeCore,
    schema: &Value,
) -> Result<()> {
    let declared = runtime
        .schema
        .get("layers")
        .and_then(Value::as_array)
        .is_some_and(|v| !v.is_empty());
    if !declared {
        for root in runtime.resolved.roots().to_vec() {
            let Some(occurrence) = root.occurrence else {
                continue;
            };
            let Some(node) = runtime
                .resolved
                .materialize_visible_subtree(schema, occurrence)?
            else {
                continue;
            };
            render_schema_tui_to_buffer_with_registry(
                root_area,
                buf,
                &node,
                &runtime.elements,
                &mut runtime.native_states,
            )?;
        }
        return Ok(());
    }

    let layers = runtime.layers.layers().to_vec();
    let roots = runtime.resolved.roots().to_vec();
    for layer in layers {
        if !layer.visible {
            continue;
        }
        if let Some(root) = roots
            .iter()
            .find(|root| root.layer.as_ref() == Some(&layer.id))
        {
            if let Some(occurrence) = root.occurrence {
                if let Some(node) = runtime
                    .resolved
                    .materialize_visible_subtree(schema, occurrence)?
                {
                    render_schema_tui_to_buffer_with_registry(
                        root_area,
                        buf,
                        &node,
                        &runtime.elements,
                        &mut runtime.native_states,
                    )?;
                }
            }
        }
        runtime.render_surfaces_for_layer(layer.id.as_str(), root_area, buf, schema)?;
    }
    Ok(())
}

#[cfg(test)]
mod cursor_tests {
    use super::*;

    #[test]
    fn native_cursor_marks_exactly_one_cell_and_clips_to_viewport() {
        let area = Rect::new(5, 3, 8, 2);
        let mut buf = Buffer::empty(area);
        paint_native_cursor(area, &mut buf, Some((7, 4)));
        assert_eq!(buf.cell((7, 4)).unwrap().bg, Color::Yellow);
        assert_ne!(buf.cell((6, 4)).unwrap().bg, Color::Yellow);
        paint_native_cursor(area, &mut buf, Some((999, 999)));
        assert_eq!(buf.cell((7, 4)).unwrap().bg, Color::Yellow);
    }
}
