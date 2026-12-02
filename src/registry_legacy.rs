use anyhow::{Context, Result};
use ratatui::{Frame, buffer::Buffer, layout::Rect};
use serde_json::Value;

use crate::{registry::SchemaElementRegistry, schema::SchemaNode};

/// Compatibility facade retained for callers of the pre-registry API.
///
/// It deliberately owns no type names, aliases, heuristics, or dispatch logic:
/// every operation delegates to the central `SchemaElementRegistry`.
pub struct LegacyWidgetRegistry;

impl LegacyWidgetRegistry {
    pub fn new() -> Self {
        Self
    }

    pub fn render(&self, frame: &mut Frame<'_>, area: Rect, node: &SchemaNode) -> Result<()> {
        let value = serde_json::to_value(node).context("failed to serialize SchemaNode")?;
        self.render_value(frame, area, &value)
    }

    pub fn render_to_buffer(&self, area: Rect, buf: &mut Buffer, node: &SchemaNode) -> Result<()> {
        let value = serde_json::to_value(node).context("failed to serialize SchemaNode")?;
        self.render_value_to_buffer(area, buf, &value)
    }

    pub fn render_value(&self, frame: &mut Frame<'_>, area: Rect, node: &Value) -> Result<()> {
        SchemaElementRegistry::core().render_value(frame, area, node)
    }

    pub fn render_value_to_buffer(&self, area: Rect, buf: &mut Buffer, node: &Value) -> Result<()> {
        SchemaElementRegistry::core().render_value_to_buffer(area, buf, node)
    }
}

impl Default for LegacyWidgetRegistry {
    fn default() -> Self {
        Self::new()
    }
}
