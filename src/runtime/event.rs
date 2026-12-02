use ratatui::crossterm::event::{
    Event as CrosstermEvent, KeyCode, KeyEventKind, KeyModifiers, MouseButton as CtMouseButton,
    MouseEventKind as CtMouseEventKind,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{core::RuntimeCore, focus::FocusRequest, ids::NodeId, layers::LayerId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventPhase {
    Raw,
    Named,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyPhase {
    Press,
    Repeat,
    Release,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MouseEventKind {
    Down,
    Up,
    Click,
    Drag,
    Move,
    ScrollUp,
    ScrollDown,
    ScrollLeft,
    ScrollRight,
}

pub fn mouse_event_name(kind: &MouseEventKind) -> String {
    match kind {
        MouseEventKind::Down => "mouse:down",
        MouseEventKind::Up => "mouse:up",
        MouseEventKind::Click => "mouse:click",
        MouseEventKind::Drag => "mouse:drag",
        MouseEventKind::Move => "mouse:move",
        MouseEventKind::ScrollUp => "mouse:scroll_up",
        MouseEventKind::ScrollDown => "mouse:scroll_down",
        MouseEventKind::ScrollLeft => "mouse:scroll_left",
        MouseEventKind::ScrollRight => "mouse:scroll_right",
    }
    .to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawEvent {
    pub name: String,
    pub target: Option<NodeId>,
    #[serde(default)]
    pub payload: Value,
    #[serde(default)]
    pub injected: bool,
    #[serde(skip, default)]
    pub original: Option<CrosstermEvent>,
    #[serde(skip, default)]
    pub capture_done: bool,
    #[serde(skip, default)]
    pub default_done: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NamedEvent {
    pub name: String,
    pub target: Option<NodeId>,
    #[serde(default)]
    pub payload: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum InternalEvent {
    ResumeActions { continuation_id: u64 },
    WorkerComplete { name: String, payload: Value },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RuntimeEvent {
    Raw(RawEvent),
    Named(NamedEvent),
    Internal(InternalEvent),
}

impl RuntimeEvent {
    pub fn key(key: impl Into<String>) -> Self {
        Self::raw_key(key.into(), Vec::new(), KeyPhase::Press)
    }

    pub fn key_with_modifiers(
        key: impl Into<String>,
        modifiers: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self::raw_key(
            key.into(),
            modifiers.into_iter().map(Into::into).collect(),
            KeyPhase::Press,
        )
    }

    pub fn raw_key(key: String, modifiers: Vec<String>, phase: KeyPhase) -> Self {
        let name = key_event_name(&key, &modifiers, phase);
        Self::Raw(RawEvent {
            name,
            target: None,
            payload: json!({ "key": key, "modifiers": modifiers, "phase": key_phase_name(phase) }),
            injected: true,
            original: None,
            capture_done: false,
            default_done: false,
        })
    }

    pub fn named(name: impl Into<String>, target: Option<NodeId>, payload: Value) -> Self {
        Self::Named(NamedEvent {
            name: name.into(),
            target,
            payload,
        })
    }

    pub fn raw_injected(name: impl Into<String>, target: Option<NodeId>, payload: Value) -> Self {
        Self::Raw(RawEvent {
            name: name.into(),
            target,
            payload,
            injected: true,
            original: None,
            capture_done: false,
            default_done: false,
        })
    }

    pub fn from_crossterm(event: CrosstermEvent) -> Self {
        Self::Raw(RawEvent::from_crossterm(event))
    }
}

impl RawEvent {
    pub fn from_crossterm(event: CrosstermEvent) -> Self {
        match &event {
            CrosstermEvent::Key(key) => {
                let phase = match key.kind {
                    KeyEventKind::Press => KeyPhase::Press,
                    KeyEventKind::Repeat => KeyPhase::Repeat,
                    KeyEventKind::Release => KeyPhase::Release,
                };
                let key_name = key_code_name(key.code);
                let mut flags = key.modifiers;
                // BackTab denotes Shift+Tab even on terminals which omit the
                // separate SHIFT modifier flag.
                if key.code == KeyCode::BackTab {
                    flags.insert(KeyModifiers::SHIFT);
                }
                let modifiers = modifier_names(flags);
                Self {
                    name: key_event_name(&key_name, &modifiers, phase),
                    target: None,
                    payload: json!({
                        "key": key_name,
                        "phase": key_phase_name(phase),
                        "modifiers": modifiers,
                    }),
                    injected: false,
                    original: Some(event),
                    capture_done: false,
                    default_done: false,
                }
            }
            CrosstermEvent::Mouse(mouse) => {
                let (kind, button) = normalize_mouse_kind(mouse.kind);
                let modifiers = modifier_names(mouse.modifiers);
                Self {
                    name: mouse_event_name(&kind),
                    target: None,
                    payload: json!({
                        "kind": mouse_event_name(&kind),
                        "button": button,
                        "column": mouse.column,
                        "row": mouse.row,
                        "modifiers": modifiers,
                    }),
                    injected: false,
                    original: Some(event),
                    capture_done: false,
                    default_done: false,
                }
            }
            CrosstermEvent::Resize(width, height) => Self {
                name: "resize".to_string(),
                target: None,
                payload: json!({ "width": width, "height": height }),
                injected: false,
                original: Some(event),
                capture_done: false,
                default_done: false,
            },
            CrosstermEvent::Paste(text) => Self {
                name: "paste".to_string(),
                target: None,
                payload: json!({ "text": text }),
                injected: false,
                original: Some(event),
                capture_done: false,
                default_done: false,
            },
            CrosstermEvent::FocusGained => Self {
                name: "terminal:focus_gained".to_string(),
                target: None,
                payload: Value::Null,
                injected: false,
                original: Some(event),
                capture_done: false,
                default_done: false,
            },
            CrosstermEvent::FocusLost => Self {
                name: "terminal:focus_lost".to_string(),
                target: None,
                payload: Value::Null,
                injected: false,
                original: Some(event),
                capture_done: false,
                default_done: false,
            },
        }
    }
}

pub fn is_reserved_raw_name(name: &str) -> bool {
    name.starts_with("key:")
        || name.starts_with("mouse:")
        || matches!(
            name,
            "paste" | "resize" | "terminal:focus_gained" | "terminal:focus_lost"
        )
}

pub fn key_event_name(key: &str, modifiers: &[String], phase: KeyPhase) -> String {
    let mut parts = modifiers
        .iter()
        .map(|m| m.to_ascii_lowercase())
        .collect::<Vec<_>>();
    parts.push(key.to_ascii_lowercase());
    let body = parts.join("+");
    match phase {
        KeyPhase::Press => format!("key:{body}"),
        KeyPhase::Repeat => format!("key:repeat:{body}"),
        KeyPhase::Release => format!("key:release:{body}"),
    }
}

fn key_phase_name(phase: KeyPhase) -> &'static str {
    match phase {
        KeyPhase::Press => "press",
        KeyPhase::Repeat => "repeat",
        KeyPhase::Release => "release",
    }
}

fn key_code_name(code: KeyCode) -> String {
    match code {
        KeyCode::Backspace => "backspace".to_string(),
        KeyCode::Enter => "enter".to_string(),
        KeyCode::Left => "left".to_string(),
        KeyCode::Right => "right".to_string(),
        KeyCode::Up => "up".to_string(),
        KeyCode::Down => "down".to_string(),
        KeyCode::Home => "home".to_string(),
        KeyCode::End => "end".to_string(),
        KeyCode::PageUp => "page_up".to_string(),
        KeyCode::PageDown => "page_down".to_string(),
        KeyCode::Tab | KeyCode::BackTab => "tab".to_string(),
        KeyCode::Delete => "delete".to_string(),
        KeyCode::Insert => "insert".to_string(),
        KeyCode::F(n) => format!("f{n}"),
        KeyCode::Char(ch) => ch.to_string(),
        KeyCode::Null => "null".to_string(),
        KeyCode::Esc => "escape".to_string(),
        other => format!("{other:?}").to_ascii_lowercase(),
    }
}

pub fn modifier_names(modifiers: KeyModifiers) -> Vec<String> {
    let mut out = Vec::new();
    if modifiers.contains(KeyModifiers::CONTROL) {
        out.push("ctrl".to_string());
    }
    if modifiers.contains(KeyModifiers::ALT) {
        out.push("alt".to_string());
    }
    if modifiers.contains(KeyModifiers::SHIFT) {
        out.push("shift".to_string());
    }
    if modifiers.contains(KeyModifiers::SUPER) {
        out.push("super".to_string());
    }
    if modifiers.contains(KeyModifiers::HYPER) {
        out.push("hyper".to_string());
    }
    if modifiers.contains(KeyModifiers::META) {
        out.push("meta".to_string());
    }
    out
}

fn normalize_mouse_kind(kind: CtMouseEventKind) -> (MouseEventKind, Option<String>) {
    match kind {
        CtMouseEventKind::Down(button) => (MouseEventKind::Down, Some(mouse_button_name(button))),
        CtMouseEventKind::Up(button) => (MouseEventKind::Up, Some(mouse_button_name(button))),
        CtMouseEventKind::Drag(button) => (MouseEventKind::Drag, Some(mouse_button_name(button))),
        CtMouseEventKind::Moved => (MouseEventKind::Move, None),
        CtMouseEventKind::ScrollDown => (MouseEventKind::ScrollDown, None),
        CtMouseEventKind::ScrollUp => (MouseEventKind::ScrollUp, None),
        CtMouseEventKind::ScrollLeft => (MouseEventKind::ScrollLeft, None),
        CtMouseEventKind::ScrollRight => (MouseEventKind::ScrollRight, None),
    }
}

fn mouse_button_name(button: CtMouseButton) -> String {
    match button {
        CtMouseButton::Left => "left",
        CtMouseButton::Right => "right",
        CtMouseButton::Middle => "middle",
    }
    .to_string()
}

pub fn synthetic_mouse_raw(name: &str, target: Option<NodeId>, payload: Value) -> Option<RawEvent> {
    use ratatui::crossterm::event::{MouseEvent, MouseEventKind};
    let button = match payload
        .get("button")
        .and_then(Value::as_str)
        .unwrap_or("left")
    {
        "left" => CtMouseButton::Left,
        "right" => CtMouseButton::Right,
        "middle" => CtMouseButton::Middle,
        _ => CtMouseButton::Left,
    };
    let kind = match name {
        "mouse:down" => MouseEventKind::Down(button),
        "mouse:up" => MouseEventKind::Up(button),
        _ => return None,
    };
    let column = payload.get("column").and_then(Value::as_u64).unwrap_or(0) as u16;
    let row = payload.get("row").and_then(Value::as_u64).unwrap_or(0) as u16;
    let mut modifiers = KeyModifiers::empty();
    if let Some(items) = payload.get("modifiers").and_then(Value::as_array) {
        for item in items.iter().filter_map(Value::as_str) {
            match item {
                "ctrl" => modifiers |= KeyModifiers::CONTROL,
                "alt" => modifiers |= KeyModifiers::ALT,
                "shift" => modifiers |= KeyModifiers::SHIFT,
                "super" => modifiers |= KeyModifiers::SUPER,
                "hyper" => modifiers |= KeyModifiers::HYPER,
                "meta" => modifiers |= KeyModifiers::META,
                _ => {}
            }
        }
    }
    Some(RawEvent {
        name: name.to_string(),
        target,
        payload,
        injected: true,
        original: Some(CrosstermEvent::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers,
        })),
        capture_done: false,
        default_done: false,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventRoute {
    pub target: Option<NodeId>,
    pub layer: Option<LayerId>,
    pub handled_by_runtime: bool,
    pub phase: EventPhase,
    pub name: Option<String>,
    pub payload: Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EventRouter;

impl EventRouter {
    pub fn route(runtime: &mut RuntimeCore, event: RuntimeEvent) -> Vec<EventRoute> {
        let routes = match &event {
            RuntimeEvent::Raw(raw) => route_raw(runtime, raw),
            RuntimeEvent::Named(named) => route_named(runtime, named),
            RuntimeEvent::Internal(_) => Vec::new(),
        };

        runtime.state.push_event(json!({
            "event": event,
            "routes": routes,
        }));
        routes
    }
}

fn route_named(runtime: &mut RuntimeCore, named: &NamedEvent) -> Vec<EventRoute> {
    let target = named
        .target
        .clone()
        .or_else(|| runtime.focus.current().cloned());
    if target
        .as_ref()
        .is_some_and(|target| !runtime.resolved.effective_enabled(target.as_str()))
    {
        return Vec::new();
    }
    vec![EventRoute {
        layer: target
            .as_ref()
            .and_then(|target| runtime.resolved.by_id(target.as_str()))
            .and_then(|node| node.layer.clone()),
        target,
        handled_by_runtime: false,
        phase: EventPhase::Named,
        name: Some(named.name.clone()),
        payload: named.payload.clone(),
    }]
}

fn route_raw(runtime: &mut RuntimeCore, raw: &RawEvent) -> Vec<EventRoute> {
    if raw.name.starts_with("key:") {
        return route_key(runtime, raw);
    }
    if raw.name.starts_with("mouse:") {
        let kind = match raw.name.as_str() {
            "mouse:down" => MouseEventKind::Down,
            "mouse:up" => MouseEventKind::Up,
            "mouse:click" => MouseEventKind::Click,
            "mouse:drag" => MouseEventKind::Drag,
            "mouse:move" => MouseEventKind::Move,
            "mouse:scroll_up" => MouseEventKind::ScrollUp,
            "mouse:scroll_down" => MouseEventKind::ScrollDown,
            "mouse:scroll_left" => MouseEventKind::ScrollLeft,
            "mouse:scroll_right" => MouseEventKind::ScrollRight,
            _ => return generic_raw_route(runtime, raw),
        };
        let column = raw
            .payload
            .get("column")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u16;
        let row = raw.payload.get("row").and_then(Value::as_u64).unwrap_or(0) as u16;
        return super::mouse::route_mouse_event(runtime, kind, column, row, raw.payload.clone());
    }
    if raw.name == "resize" {
        if let (Some(width), Some(height)) = (
            raw.payload.get("width").and_then(Value::as_u64),
            raw.payload.get("height").and_then(Value::as_u64),
        ) {
            let _ = runtime.set_viewport_size(width as u16, height as u16);
        }
    }
    generic_raw_route(runtime, raw)
}

fn generic_raw_route(runtime: &RuntimeCore, raw: &RawEvent) -> Vec<EventRoute> {
    let target = raw
        .target
        .clone()
        .or_else(|| runtime.focus.current().cloned());
    let layer = target
        .as_ref()
        .and_then(|target| runtime.resolved.by_id(target.as_str()))
        .and_then(|node| node.layer.clone());
    vec![EventRoute {
        target,
        layer,
        handled_by_runtime: matches!(
            raw.name.as_str(),
            "resize" | "terminal:focus_gained" | "terminal:focus_lost"
        ),
        phase: EventPhase::Raw,
        name: Some(raw.name.clone()),
        payload: raw.payload.clone(),
    }]
}

fn route_key(runtime: &mut RuntimeCore, raw: &RawEvent) -> Vec<EventRoute> {
    let key = raw
        .payload
        .get("key")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    let phase = raw
        .payload
        .get("phase")
        .and_then(Value::as_str)
        .unwrap_or("press");
    let modifiers = raw
        .payload
        .get("modifiers")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    if phase != "press" {
        return generic_raw_route(runtime, raw);
    }
    // Registered composite widgets may own their internal Tab navigation.
    if key == "tab"
        && runtime.focus.current().is_some_and(|id| {
            runtime
                .native_states
                .type_name(id.as_str())
                .and_then(|name| runtime.elements.resolve(name))
                .is_some_and(|registration| registration.capabilities().focus_navigation)
        })
    {
        return generic_raw_route(runtime, raw);
    }
    let shift_only = modifiers.len() == 1 && modifiers[0].eq_ignore_ascii_case("shift");
    let unmodified = modifiers.is_empty();
    match key.as_str() {
        "tab" if shift_only => {
            focus_request_route(runtime, FocusRequest::Previous, "shift+tab", raw)
        }
        "tab" if unmodified => focus_request_route(runtime, FocusRequest::Next, "tab", raw),
        "f6" if shift_only => {
            focus_request_route(runtime, FocusRequest::PreviousGroup, "shift+f6", raw)
        }
        "f6" if unmodified => focus_request_route(runtime, FocusRequest::NextGroup, "f6", raw),
        _ => generic_raw_route(runtime, raw),
    }
}

fn focus_request_route(
    runtime: &mut RuntimeCore,
    request: FocusRequest,
    reason: &str,
    raw: &RawEvent,
) -> Vec<EventRoute> {
    let transition = runtime.request_focus(request, reason);
    let target = transition.to.clone();
    let layer = target
        .as_ref()
        .and_then(|target| runtime.resolved.by_id(target.as_str()))
        .and_then(|node| node.layer.clone());
    vec![EventRoute {
        target,
        layer,
        handled_by_runtime: true,
        phase: EventPhase::Raw,
        name: Some(raw.name.clone()),
        payload: json!({
            "from": transition.from.as_ref().map(|id| id.as_str()),
            "to": transition.to.as_ref().map(|id| id.as_str()),
            "reason": transition.reason,
            "raw": raw.payload,
        }),
    }]
}
