use anyhow::Result;
use ratatui::layout::Rect;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    RuntimeCore,
    event::{EventRoute, MouseEventKind, RuntimeEvent},
    ids::NodeId,
    mouse::MouseRouteState,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdapterKey {
    Char(char),
    Backspace,
    Delete,
    Enter,
    Esc,
    Tab,
    BackTab,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    F(u8),
    Other,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterModifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterKeyEvent {
    pub key: AdapterKey,
    pub modifiers: AdapterModifiers,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdapterOutcome {
    pub handled: bool,
    pub changed: bool,
    pub target: Option<NodeId>,
    pub named: Option<String>,
    pub routes: Vec<EventRoute>,
}

pub struct RuntimeWidgetAdapter;

impl RuntimeWidgetAdapter {
    pub fn hydrate_schema_state(runtime: &mut RuntimeCore) -> Result<()> {
        runtime.state = super::state::RuntimeState::from_schema(&runtime.schema);
        runtime.rebuild()?;
        Self::sync_runtime_projection(runtime);
        Ok(())
    }

    pub fn sync_runtime_projection(runtime: &mut RuntimeCore) {
        runtime.sync_layer_visibility();

        // FocusManager is authoritative. Registered native FocusFlags are only
        // projections; there is deliberately no type-specific focus classifier
        // and no per-widget focused-state mirror.
        runtime.sync_all_native_focus();
    }

    pub fn capture_mouse_routes(
        runtime: &mut RuntimeCore,
        viewport: Rect,
        rendered_schema: &Value,
    ) -> Result<()> {
        let mouse = MouseRouteState::from_resolved(
            rendered_schema,
            viewport,
            &runtime.layers,
            &runtime.resolved,
            &runtime.focus,
            &runtime.elements,
            &mut runtime.native_states,
        )?;
        runtime.mouse = mouse;
        Ok(())
    }

    pub fn handle_key(runtime: &mut RuntimeCore, event: AdapterKeyEvent) -> AdapterOutcome {
        Self::route_runtime_event(runtime, event.to_runtime_event())
    }

    pub fn route_runtime_event(
        runtime: &mut RuntimeCore,
        event: Option<RuntimeEvent>,
    ) -> AdapterOutcome {
        let Some(event) = event else {
            return Self::ignored();
        };
        let before = runtime.state.snapshot();
        let routes = runtime.dispatch_event(event);
        Self::sync_runtime_projection(runtime);
        let target = routes
            .iter()
            .find_map(|route| route.target.clone())
            .or_else(|| runtime.focus.current().cloned());
        let changed = before != runtime.state.snapshot()
            || runtime.last_actions.iter().any(|outcome| outcome.changed)
            || runtime.native_visual_changed();
        AdapterOutcome {
            handled: !routes.is_empty(),
            changed,
            target,
            named: routes.iter().find_map(|route| route.name.clone()),
            routes,
        }
    }

    pub fn ignored() -> AdapterOutcome {
        AdapterOutcome {
            handled: false,
            changed: false,
            target: None,
            named: None,
            routes: Vec::new(),
        }
    }

    pub fn handle_crossterm_event(
        runtime: &mut RuntimeCore,
        event: ratatui::crossterm::event::Event,
    ) -> AdapterOutcome {
        use ratatui::crossterm::event::Event as CrosstermEvent;

        // Registered upstream widgets must receive the original Crossterm event.
        // Registry capability introspection, including focus delegation to a
        // registered child, is the only authority for choosing this path.
        if let Some(target) = registered_crossterm_target(runtime, &event) {
            let mut runtime_event = RuntimeEvent::from_crossterm(event);
            if let RuntimeEvent::Raw(raw) = &mut runtime_event {
                raw.target = Some(target);
            }
            return Self::route_runtime_event(runtime, Some(runtime_event));
        }

        // A secondary surface may have its own handler even when the main
        // element has none. Keep the physical event available to the runtime
        // before it considers the ordinary widget or global schema bindings.
        // Converting it into an injected event would discard its original
        // Crossterm payload and bypass native surface handling.
        if let CrosstermEvent::Mouse(mouse) = &event {
            if mouse_kind(runtime, mouse.kind).is_none() {
                return Self::ignored();
            }
        }
        Self::route_runtime_event(runtime, Some(RuntimeEvent::from_crossterm(event)))
    }
}

fn registered_crossterm_target(
    runtime: &RuntimeCore,
    event: &ratatui::crossterm::event::Event,
) -> Option<NodeId> {
    use ratatui::crossterm::event::Event as CrosstermEvent;

    let focused_or_hit = match event {
        CrosstermEvent::Mouse(mouse) => runtime
            .mouse
            .hit_at(mouse.column, mouse.row)
            .map(|hit| hit.id.clone())
            .or_else(|| runtime.focus.current().cloned()),
        _ => runtime.focus.current().cloned(),
    }?;

    let target = event_target_for_focus(runtime, &focused_or_hit).unwrap_or(focused_or_hit);
    let meta = runtime.resolved.by_id(target.as_str())?;
    let registration = meta
        .type_name
        .as_deref()
        .and_then(|type_name| runtime.elements.resolve(type_name))?;

    registration.capabilities().event_handler.then_some(target)
}

impl AdapterKeyEvent {
    pub fn to_runtime_event(self) -> Option<RuntimeEvent> {
        let modifiers = self.modifiers.names();
        match self.key {
            AdapterKey::Char(ch) => Some(RuntimeEvent::raw_key(
                ch.to_string(),
                modifiers,
                super::event::KeyPhase::Press,
            )),
            AdapterKey::Backspace => Some(RuntimeEvent::key_with_modifiers("backspace", modifiers)),
            AdapterKey::Delete => Some(RuntimeEvent::key_with_modifiers("delete", modifiers)),
            AdapterKey::Enter => Some(RuntimeEvent::key_with_modifiers("enter", modifiers)),
            AdapterKey::Esc => Some(RuntimeEvent::key_with_modifiers("escape", modifiers)),
            AdapterKey::Tab => Some(RuntimeEvent::key_with_modifiers("tab", modifiers)),
            AdapterKey::BackTab => Some(RuntimeEvent::key_with_modifiers("tab", ["shift"])),
            AdapterKey::Left => Some(RuntimeEvent::key_with_modifiers("left", modifiers)),
            AdapterKey::Right => Some(RuntimeEvent::key_with_modifiers("right", modifiers)),
            AdapterKey::Up => Some(RuntimeEvent::key_with_modifiers("up", modifiers)),
            AdapterKey::Down => Some(RuntimeEvent::key_with_modifiers("down", modifiers)),
            AdapterKey::Home => Some(RuntimeEvent::key_with_modifiers("home", modifiers)),
            AdapterKey::End => Some(RuntimeEvent::key_with_modifiers("end", modifiers)),
            AdapterKey::PageUp => Some(RuntimeEvent::key_with_modifiers("page_up", modifiers)),
            AdapterKey::PageDown => Some(RuntimeEvent::key_with_modifiers("page_down", modifiers)),
            AdapterKey::F(n) => Some(RuntimeEvent::key_with_modifiers(format!("f{n}"), modifiers)),
            AdapterKey::Other => None,
        }
    }
}

impl AdapterModifiers {
    pub fn names(self) -> Vec<String> {
        let mut out = Vec::new();
        if self.ctrl {
            out.push("ctrl".to_string());
        }
        if self.alt {
            out.push("alt".to_string());
        }
        if self.shift {
            out.push("shift".to_string());
        }
        out
    }
}

impl From<ratatui::crossterm::event::KeyEvent> for AdapterKeyEvent {
    fn from(event: ratatui::crossterm::event::KeyEvent) -> Self {
        use ratatui::crossterm::event::{KeyCode, KeyModifiers};

        let key = match event.code {
            KeyCode::Backspace => AdapterKey::Backspace,
            KeyCode::Enter => AdapterKey::Enter,
            KeyCode::Left => AdapterKey::Left,
            KeyCode::Right => AdapterKey::Right,
            KeyCode::Up => AdapterKey::Up,
            KeyCode::Down => AdapterKey::Down,
            KeyCode::Home => AdapterKey::Home,
            KeyCode::End => AdapterKey::End,
            KeyCode::PageUp => AdapterKey::PageUp,
            KeyCode::PageDown => AdapterKey::PageDown,
            KeyCode::Tab => AdapterKey::Tab,
            KeyCode::BackTab => AdapterKey::BackTab,
            KeyCode::Delete => AdapterKey::Delete,
            KeyCode::Esc => AdapterKey::Esc,
            KeyCode::Char(ch) => AdapterKey::Char(ch),
            KeyCode::F(n) => AdapterKey::F(n),
            _ => AdapterKey::Other,
        };

        Self {
            key,
            modifiers: AdapterModifiers {
                ctrl: event.modifiers.contains(KeyModifiers::CONTROL),
                alt: event.modifiers.contains(KeyModifiers::ALT),
                shift: event.modifiers.contains(KeyModifiers::SHIFT),
            },
        }
    }
}

fn event_target_for_focus(runtime: &RuntimeCore, id: &NodeId) -> Option<NodeId> {
    explicit_event_target(runtime, id).or_else(|| first_registered_event_child(runtime, id))
}

fn explicit_event_target(runtime: &RuntimeCore, id: &NodeId) -> Option<NodeId> {
    let node = schema_node_by_id(&runtime.schema, runtime, id)?;
    let focus = node.get("focus")?.as_object()?;
    focus
        .get("delegate")
        .or_else(|| focus.get("event_target"))
        .or_else(|| focus.get("eventTarget"))
        .or_else(|| focus.get("target"))
        .and_then(Value::as_str)
        .map(NodeId::from)
}

fn first_registered_event_child(runtime: &RuntimeCore, id: &NodeId) -> Option<NodeId> {
    let parent = runtime.resolved.by_id(id.as_str())?;
    parent.children.iter().find_map(|occurrence| {
        let child = runtime.resolved.node(*occurrence)?;
        let child_id = child.id.clone()?;
        child
            .type_name
            .as_deref()
            .and_then(|type_name| runtime.elements.resolve(type_name))
            .is_some_and(|registration| registration.capabilities().event_handler)
            .then_some(child_id)
    })
}

fn schema_node_by_id<'a>(
    schema: &'a Value,
    runtime: &RuntimeCore,
    id: &NodeId,
) -> Option<&'a Value> {
    runtime.resolved.source_value_by_id(schema, id.as_str())
}

fn mouse_kind(
    runtime: &RuntimeCore,
    kind: ratatui::crossterm::event::MouseEventKind,
) -> Option<MouseEventKind> {
    use ratatui::crossterm::event::MouseEventKind as CrosstermMouseKind;

    match kind {
        CrosstermMouseKind::Down(_) => Some(MouseEventKind::Down),
        CrosstermMouseKind::Up(_) => Some(MouseEventKind::Up),
        CrosstermMouseKind::Drag(_) => Some(MouseEventKind::Drag),
        CrosstermMouseKind::Moved if mouse_move_tracking_enabled(runtime) => {
            Some(MouseEventKind::Move)
        }
        CrosstermMouseKind::Moved => None,
        CrosstermMouseKind::ScrollUp => Some(MouseEventKind::ScrollUp),
        CrosstermMouseKind::ScrollDown => Some(MouseEventKind::ScrollDown),
        CrosstermMouseKind::ScrollLeft => Some(MouseEventKind::ScrollLeft),
        CrosstermMouseKind::ScrollRight => Some(MouseEventKind::ScrollRight),
    }
}

fn mouse_move_tracking_enabled(runtime: &RuntimeCore) -> bool {
    runtime
        .state
        .get("$/runtime/mouse/track_move")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}
