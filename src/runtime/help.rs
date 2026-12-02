//! Built-in application help, with no synthetic schema IDs or focus graph.
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    widgets::{Block, Borders, Clear, Paragraph, Widget, Wrap},
};
use serde_json::Value;

use super::event::RawEvent;

#[derive(Debug, Default)]
pub(crate) struct HelpState {
    open: bool,
    scroll: u16,
    max_scroll: u16,
}

fn key_name(schema: &Value) -> Option<String> {
    let help = schema.get("app").and_then(|app| app.get("help"));
    if help == Some(&Value::Bool(false)) {
        return None;
    }
    let key = help
        .and_then(|help| help.get("key"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .unwrap_or("f1")
        .to_ascii_lowercase();
    if key.starts_with("key:") {
        Some(key)
    } else {
        Some(format!("key:{key}"))
    }
}

fn press(raw: &RawEvent) -> bool {
    raw.payload
        .get("phase")
        .and_then(Value::as_str)
        .unwrap_or("press")
        == "press"
}

impl HelpState {
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    pub(crate) fn should_open(&self, schema: &Value, raw: &RawEvent) -> bool {
        !self.open && press(raw) && key_name(schema).as_deref() == Some(raw.name.as_str())
    }

    pub(crate) fn open(&mut self) {
        self.open = true;
        self.scroll = 0;
        self.max_scroll = 0;
    }

    /// Return Some(redraw) for input consumed by the help panel. System
    /// notifications and non-input events keep their normal runtime routing.
    pub(crate) fn handle_open(&mut self, schema: &Value, raw: &RawEvent) -> Option<bool> {
        if !self.open {
            return None;
        }
        let previous = self.scroll;
        if raw.name.starts_with("key:") {
            if press(raw) {
                if raw.name == "key:escape"
                    || key_name(schema).as_deref() == Some(raw.name.as_str())
                {
                    self.open = false;
                    return Some(true);
                }
                self.scroll = match raw.name.as_str() {
                    "key:up" => self.scroll.saturating_sub(1),
                    "key:down" => self.scroll.saturating_add(1),
                    "key:page_up" => self.scroll.saturating_sub(8),
                    "key:page_down" => self.scroll.saturating_add(8),
                    "key:home" => 0,
                    "key:end" => self.max_scroll,
                    _ => self.scroll,
                };
            }
        } else if raw.name.starts_with("mouse:") {
            self.scroll = match raw.name.as_str() {
                "mouse:scroll_up" => self.scroll.saturating_sub(3),
                "mouse:scroll_down" => self.scroll.saturating_add(3),
                _ => self.scroll,
            };
        } else if raw.name != "paste" {
            return None;
        }
        self.scroll = self.scroll.min(self.max_scroll);
        Some(previous != self.scroll)
    }

    pub(crate) fn render(&mut self, schema: &Value, area: Rect, buf: &mut Buffer) {
        if !self.open || area.width == 0 || area.height == 0 {
            return;
        }
        let app = schema.get("app").unwrap_or(&Value::Null);
        let key = key_name(schema).unwrap_or_else(|| "key:f1".to_string());
        let key = key.trim_start_matches("key:").to_ascii_uppercase();
        let mut lines = Vec::new();
        if let Some(title) = app.get("title").and_then(Value::as_str) {
            lines.push(title.to_string());
        }
        if let Some(version) = app.get("version").and_then(Value::as_str) {
            lines.push(format!("Version: {version}"));
        }
        if let Some(description) = app.get("description").and_then(Value::as_str) {
            lines.push(description.to_string());
        }
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.extend([
            "Tab / Shift+Tab   Move focus (or navigate within a control)".to_string(),
            "F6 / Shift+F6    Change focus group".to_string(),
            "Up / Down        Scroll help".to_string(),
            "PageUp / PageDown Scroll help by page".to_string(),
            format!("Esc / {key}       Close help"),
        ]);
        if let Some(shortcuts) = app
            .get("help")
            .and_then(|help| help.get("shortcuts"))
            .and_then(Value::as_object)
        {
            lines.push(String::new());
            for (key, description) in shortcuts {
                if let Some(description) = description.as_str() {
                    lines.push(format!("{key}   {description}"));
                }
            }
        }
        let width = area.width.min(76);
        let height = area.height.min(24);
        let panel = Rect::new(
            area.x + (area.width - width) / 2,
            area.y + (area.height - height) / 2,
            width,
            height,
        );
        let inner_width = usize::from(width.saturating_sub(2).max(1));
        let text = lines.join("\n");
        let wrapped_lines: usize = text
            .lines()
            .map(|line| line.chars().count().div_ceil(inner_width).max(1))
            .sum();
        self.max_scroll = wrapped_lines
            .saturating_sub(usize::from(height.saturating_sub(2)))
            .min(usize::from(u16::MAX)) as u16;
        self.scroll = self.scroll.min(self.max_scroll);
        Clear.render(panel, buf);
        Paragraph::new(text)
            .block(Block::default().title(" Help ").borders(Borders::ALL))
            .wrap(Wrap { trim: false })
            .scroll((self.scroll, 0))
            .render(panel, buf);
    }
}
