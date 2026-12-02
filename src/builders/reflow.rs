//! Reflow note for tetelestui.
//!
//! `ratatui-widgets/src/reflow.rs` is an internal module in Ratatui, not a public widget API.
//! It provides internal line-composition helpers used by widgets such as Paragraph. Because it is
//! not re-exported by `ratatui`, a downstream schema crate cannot legally call it through the public
//! crate API.
//!
//! Therefore this file intentionally does not expose a real builder. Reflow behavior should be
//! reached through public widgets that expose wrapping/truncation configuration, e.g. Paragraph.

use anyhow::{Result, bail};
use serde_json::Value;

pub fn reflow_from_schema(_schema: &Value) -> Result<()> {
    bail!(
        "Ratatui reflow is internal; use a public widget such as Paragraph with wrap/scroll props"
    )
}
