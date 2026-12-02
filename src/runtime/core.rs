use std::collections::{BTreeMap, BTreeSet, VecDeque};

use anyhow::{Context, Result};
use ratatui::crossterm::event::Event as CrosstermEvent;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    registry::{
        NativeStateStore, SchemaElementEventOutcome, SchemaElementEventResult,
        SchemaElementRegistry,
    },
    schema::{ThemeCatalog, resolve_schema_value},
};

use super::{
    actions::{
        ActionContinuation, ActionExecutionContext, ActionOutcome, ActionRegistry, PendingTimer,
    },
    bindings::BindingSet,
    breakpoints::BreakpointSet,
    event::{EventRoute, EventRouter, InternalEvent, RawEvent, RuntimeEvent, synthetic_mouse_raw},
    focus::{FocusLifecycleKind, FocusManager, FocusRequest, FocusTransition},
    identity::{SchemaIdentityIndex, normalize_schema_identity_ids, prepare_schema_identity},
    ids::IdIndex,
    layers::LayerStack,
    mouse::{MouseArea, MouseHit, MouseRouteState},
    normalize::normalize_structural_schema,
    props::RuntimePropOverlayStore,
    resolved::ResolvedSchemaTree,
    state::RuntimeState,
    surfaces::{ActiveSurface, SurfaceRuntime},
};

#[derive(Debug, Clone)]
struct MousePress {
    button: Option<String>,
    target: Option<super::ids::NodeId>,
    surface: Option<String>,
    layer: Option<super::layers::LayerId>,
    position: Option<(u16, u16)>,
}

// A physical click is emitted only after matching Down/Up. It must retain
// the original gesture recipient: a popup may close on Up, exposing a wholly
// different widget at the same coordinates before the queued Click runs.
fn completed_physical_click_route(raw: &RawEvent) -> Option<EventRoute> {
    if raw.name != "mouse:click" || raw.injected || !raw.default_done {
        return None;
    }
    let layer = raw
        .payload
        .get("layer")
        .and_then(Value::as_str)
        .map(super::layers::LayerId::from);
    Some(EventRoute {
        target: raw.target.clone(),
        layer,
        handled_by_runtime: false,
        phase: super::event::EventPhase::Raw,
        name: Some(raw.name.clone()),
        payload: raw.payload.clone(),
    })
}

// A failed native delivery must not continue through the ordinary schema
// handler or an element below the popup. The original raw input is retained
// for diagnostics, but its route is explicitly consumed by the runtime.
fn fail_closed_raw_route(raw: &RawEvent) -> EventRoute {
    EventRoute {
        target: None,
        layer: None,
        handled_by_runtime: true,
        phase: super::event::EventPhase::Raw,
        name: Some(raw.name.clone()),
        payload: raw.payload.clone(),
    }
}

// A non-consuming surface can close, move, or change the visibility of other
// surfaces. Re-select the next recipient from the LIVE sorted surfaces, while
// preserving the original turn's eligible identities. Newly opened popups must
// not receive the very event that opened them, and a surface runs at most once.
fn next_live_surface_for_raw(
    live: Vec<ActiveSurface>,
    initially_active: &BTreeSet<(String, u64)>,
    visited: &BTreeSet<String>,
    layers: &LayerStack,
) -> Option<ActiveSurface> {
    live.into_iter().rev().find(|surface| {
        let key = surface.key();
        initially_active.contains(&(key.clone(), surface.activation_order as u64))
            && !visited.contains(&key)
            && layers.is_visible(surface.layer.as_str())
    })
}

#[derive(Debug, Serialize, Deserialize)]
pub struct RuntimeCore {
    pub schema: Value,
    pub ids: IdIndex,
    #[serde(default)]
    pub identity: SchemaIdentityIndex,
    #[serde(default)]
    pub resolved: ResolvedSchemaTree,
    pub state: RuntimeState,
    pub focus: FocusManager,
    pub layers: LayerStack,
    pub breakpoints: BreakpointSet,
    #[serde(default)]
    pub mouse: MouseRouteState,
    pub theme: ThemeCatalog,
    pub bindings: BindingSet,
    #[serde(default)]
    pub runtime_prop_overrides: RuntimePropOverlayStore,
    pub actions: ActionRegistry,
    #[serde(default)]
    pub surfaces: SurfaceRuntime,
    #[serde(skip, default = "default_schema_element_registry")]
    pub elements: SchemaElementRegistry,
    #[serde(skip, default)]
    pub native_states: NativeStateStore,
    pub last_actions: Vec<ActionOutcome>,
    // A native widget may change cursor, selection, scroll or internal focus
    // without changing any JSON binding. Signal a repaint for that host turn.
    #[serde(skip, default)]
    native_visual_changed: bool,
    #[serde(skip, default)]
    pub(crate) help: super::help::HelpState,
    #[serde(default)]
    pub return_override: Option<Value>,
    #[serde(default)]
    pub return_requested: bool,
    #[serde(default)]
    pub quit_requested: bool,
    #[serde(default = "default_focus_history_limit")]
    pub focus_history_limit: usize,
    #[serde(default = "default_action_macro_depth")]
    pub action_macro_depth: usize,
    #[serde(skip, default)]
    event_prevent_default: bool,
    #[serde(skip, default)]
    event_stop_propagation: bool,
    #[serde(skip, default)]
    split_raw_capture: Option<(String, Value, bool, bool)>,
    #[serde(skip, default)]
    event_queue: VecDeque<RuntimeEvent>,
    #[serde(skip, default)]
    dispatching_event: bool,
    #[serde(skip, default)]
    mouse_press: Option<MousePress>,
    // Synthetic Down/Up from an injected Click must agree on one recipient.
    // Its final Click is routed to that recipient, never hit-tested again
    // after the popup has closed or moved.
    #[serde(skip, default)]
    injected_mouse_press: Option<MousePress>,
    #[serde(skip, default)]
    injected_click_route: Option<EventRoute>,
    #[serde(default)]
    pub continuations: BTreeMap<u64, ActionContinuation>,
    #[serde(skip, default)]
    pending_timers: VecDeque<PendingTimer>,
    #[serde(default)]
    next_continuation_id: u64,
    #[serde(skip, default)]
    pub(crate) os_work: super::os_work::OsWork,
}

fn default_focus_history_limit() -> usize {
    200
}
fn default_action_macro_depth() -> usize {
    50
}

fn default_schema_element_registry() -> SchemaElementRegistry {
    SchemaElementRegistry::core()
}

fn app_usize(schema: &Value, key: &str, default: usize) -> usize {
    schema
        .get("app")
        .and_then(Value::as_object)
        .and_then(|app| app.get(key))
        .and_then(Value::as_u64)
        .map(|value| value as usize)
        .unwrap_or(default)
}

fn apply_render_focus_projection(value: &mut Value, focused: Option<&super::ids::NodeId>) {
    match value {
        Value::Array(items) => {
            for item in items {
                apply_render_focus_projection(item, focused);
            }
        }
        Value::Object(obj) => {
            if let Some(id) = obj.get("id").and_then(Value::as_str).map(str::to_string) {
                let is_focused = focused.is_some_and(|focused| focused.as_str() == id);
                let state = obj
                    .entry("state".to_string())
                    .or_insert_with(|| Value::Object(serde_json::Map::new()));
                if let Some(state) = state.as_object_mut() {
                    state.insert("focused".to_string(), Value::Bool(is_focused));
                }
            }
            for child in obj.values_mut() {
                apply_render_focus_projection(child, focused);
            }
        }
        _ => {}
    }
}

impl RuntimeCore {
    pub fn new(schema: Value) -> Result<Self> {
        Self::new_with_registry(schema, SchemaElementRegistry::core())
    }

    /// Construct with application-defined schema elements already registered.
    /// Registration precedes schema validation, focus setup, and materialization.
    pub fn new_with_registry(mut schema: Value, elements: SchemaElementRegistry) -> Result<Self> {
        crate::schema::sugar::expand_path_aliases(&mut schema)?;
        crate::schema::os_functions::OsPermissions::from_schema(&schema)?;
        super::logging::initialize(&schema)?;
        let state = RuntimeState::from_schema(&schema);
        let focus_history_limit = app_usize(&schema, "focus_history_limit", 200);
        let action_macro_depth = app_usize(&schema, "action_macro_depth", 50);
        let mut core = Self {
            schema,
            ids: IdIndex::default(),
            identity: SchemaIdentityIndex::default(),
            resolved: ResolvedSchemaTree::default(),
            state,
            focus: FocusManager::default(),
            layers: LayerStack::default(),
            breakpoints: BreakpointSet::default(),
            mouse: MouseRouteState::default(),
            theme: ThemeCatalog::default(),
            bindings: BindingSet::default(),
            runtime_prop_overrides: RuntimePropOverlayStore::default(),
            actions: ActionRegistry::default(),
            surfaces: SurfaceRuntime::default(),
            elements,
            native_states: NativeStateStore::default(),
            last_actions: Vec::new(),
            native_visual_changed: false,
            help: super::help::HelpState::default(),
            return_override: None,
            return_requested: false,
            quit_requested: false,
            focus_history_limit,
            action_macro_depth,
            event_prevent_default: false,
            event_stop_propagation: false,
            split_raw_capture: None,
            event_queue: VecDeque::new(),
            dispatching_event: false,
            mouse_press: None,
            injected_mouse_press: None,
            injected_click_route: None,
            continuations: BTreeMap::new(),
            pending_timers: VecDeque::new(),
            next_continuation_id: 1,
            os_work: Default::default(),
        };
        if let Err(error) = core.rebuild() {
            core.log_message(
                "error",
                &format!("runtime initialization failed: {error:#}"),
            );
            return Err(error);
        }
        Ok(core)
    }

    /// Append a diagnostic to the optional application log. Logging is not
    /// required for correct runtime operation after successful initialization.
    pub fn log_message(&self, level: &str, message: &str) {
        if let Err(error) = super::logging::write(&self.schema, level, message) {
            eprintln!("Tetelestui logging failed: {error:#}");
        }
    }

    fn record_runtime_error(&mut self, message: String) {
        self.log_message("error", &message);
        self.state.push_event(serde_json::json!({"error": message}));
    }

    fn write_schema_binding(&mut self, id: &str, value: Value) -> bool {
        match self.bindings.try_write_value(&mut self.state, id, value) {
            Ok(changed) => changed,
            Err(error) => {
                let message = format!("binding for `{id}` rejected: {error}");
                self.log_message("warning", &message);
                self.state
                    .push_event(serde_json::json!({"warning": message}));
                false
            }
        }
    }

    pub fn from_json_str(schema: &str) -> Result<Self> {
        let schema = serde_json::from_str(schema).context("invalid runtime schema JSON")?;
        Self::new(schema)
    }

    pub fn with_data(mut self, data: Value) -> Self {
        self.state.data = data;
        self.bindings =
            BindingSet::from_resolved(&self.schema, &self.resolved, &self.state, &self.elements);
        self
    }

    pub fn rebuild(&mut self) -> Result<()> {
        // Keep the normalized source schema expression-bearing. Build the
        // current structural/runtime view from an expression-resolved copy so
        // structural expressions (notably layer roots) can change with state.
        let mut prepared_schema = self.schema.clone();
        normalize_structural_schema(&mut prepared_schema)?;
        // `nodes` keys are public logical IDs, so freeze those inferred IDs into
        // the expression-bearing source schema too. Render/materialization later
        // reads from this source copy and persistent native state must see the
        // same stable IDs as the active identity/resolved indexes.
        normalize_schema_identity_ids(&mut prepared_schema)?;

        let state_snapshot = self.state.snapshot();
        let mut active_schema = resolve_schema_value(&prepared_schema, &state_snapshot)?;
        // An expression may itself yield structural shorthand, so normalize the
        // evaluated copy as well.
        normalize_structural_schema(&mut active_schema)?;
        let identity = prepare_schema_identity(&mut active_schema, &self.elements)?;

        let theme = ThemeCatalog::from_schema(&prepared_schema)?;
        let mut layers = LayerStack::from_schema(&prepared_schema);
        layers.sync_visible_exprs(&state_snapshot);

        let mut breakpoints = BreakpointSet::from_schema(&prepared_schema)?;
        let previous_width = self.breakpoints.width();
        let previous_height = self.breakpoints.height();
        if self.breakpoints.active().is_some() || previous_width != 0 || previous_height != 0 {
            breakpoints.update_size(previous_width, previous_height);
        }

        let resolved =
            ResolvedSchemaTree::resolve(&active_schema, &identity, &layers, &breakpoints)?;
        let ids = IdIndex::from_schema(&active_schema, &layers);
        let bindings =
            BindingSet::from_resolved(&active_schema, &resolved, &self.state, &self.elements);
        let actions = self
            .actions
            .refresh_from_resolved(&active_schema, &resolved);
        let focus_history_limit = app_usize(&prepared_schema, "focus_history_limit", 200);
        let action_macro_depth = app_usize(&prepared_schema, "action_macro_depth", 50);
        let previous_focus = self.focus.clone();
        let mut focus = FocusManager::from_resolved(
            &active_schema,
            &resolved,
            &self.elements,
            focus_history_limit,
        )?;
        focus.inherit_runtime_state(&previous_focus);

        self.focus_history_limit = focus_history_limit;
        self.action_macro_depth = action_macro_depth;
        self.schema = prepared_schema;
        self.identity = identity;
        self.resolved = resolved;
        self.theme = theme;
        self.bindings = bindings;
        self.actions = actions;
        self.layers = layers;
        self.breakpoints = breakpoints;
        self.ids = ids;
        self.focus = focus;

        self.initialize_common_state();
        self.sync_layer_visibility();
        self.sync_common_fields()?;
        self.state.set_focused(self.focus.current());
        Ok(())
    }

    /// Phase-2 bridge for already-migrated dynamic registrations.
    ///
    /// The final raw/named event ordering lands in Phase 8. This method only
    /// proves that RuntimeCore can reach the persistent concrete state through
    /// the registry without type-specific dispatch code.
    pub fn handle_registered_event(
        &mut self,
        id: &str,
        focused: bool,
        event: &CrosstermEvent,
    ) -> Result<Option<SchemaElementEventOutcome>> {
        Ok(self
            .handle_registered_event_result(id, focused, event)?
            .map(|result| result.outcome))
    }

    pub fn handle_registered_event_result(
        &mut self,
        id: &str,
        focused: bool,
        event: &CrosstermEvent,
    ) -> Result<Option<SchemaElementEventResult>> {
        let Some(canonical) = self.native_states.type_name(id).map(str::to_string) else {
            return Ok(None);
        };
        let Some(state) = self.native_states.state_any_mut(id) else {
            return Ok(None);
        };
        self.elements
            .handle_event_result(&canonical, state, focused, event)
    }

    pub fn sync_registered_projection(&mut self, id: &str) -> Result<bool> {
        let Some(canonical) = self.native_states.type_name(id).map(str::to_string) else {
            return Ok(false);
        };

        let (value, projection) = {
            let Some(state) = self.native_states.state_any(id) else {
                return Ok(false);
            };
            (
                self.elements.read_value(&canonical, state)?,
                self.elements.project_state(&canonical, state)?,
            )
        };

        let mut changed = false;
        if let Some(value) = value {
            changed |= self.write_schema_binding(id, value);
        }

        if let Some(Value::Object(fields)) = projection {
            for (field, value) in fields {
                changed |= self.state.set(&format!("$/widgets/{id}/{field}"), value);
            }
        }

        Ok(changed)
    }

    /// Push externally changed bound values into already-created native states.
    /// Native states that do not exist yet hydrate from the bound rendered node
    /// when their registry renderer creates them.
    pub fn sync_bindings_to_native_states(&mut self) -> Result<bool> {
        let bindings = self.bindings.values().to_vec();
        let mut changed = false;
        for binding in bindings {
            let id = binding.node.as_str();
            let Some(value) = self.state.get(&binding.path).cloned() else {
                continue;
            };
            let Some(canonical) = self.native_states.type_name(id).map(str::to_string) else {
                continue;
            };
            let Some(native) = self.native_states.state_any_mut(id) else {
                continue;
            };
            // A redraw is not an external value change. Reapplying an identical
            // value can reset native cursor/selection state (notably Combobox)
            // and fails for temporarily incomplete DateInput values (null).
            if self.elements.read_value(&canonical, native)?.as_ref() == Some(&value) {
                continue;
            }
            if let Some(wrote) = self.elements.write_value(&canonical, native, &value)? {
                changed |= wrote;
            }
        }
        Ok(changed)
    }

    pub fn registered_value(&self, id: &str) -> Result<Option<Value>> {
        let Some(canonical) = self.native_states.type_name(id) else {
            return Ok(None);
        };
        let Some(state) = self.native_states.state_any(id) else {
            return Ok(None);
        };
        self.elements.read_value(canonical, state)
    }

    pub fn set_registered_focus(&mut self, id: &str, focused: bool) -> Result<bool> {
        let Some(canonical) = self.native_states.type_name(id).map(str::to_string) else {
            return Ok(false);
        };
        let Some(state) = self.native_states.state_any_mut(id) else {
            return Ok(false);
        };
        self.elements.set_focus(&canonical, state, focused)
    }

    pub fn resolved_schema(&self) -> Result<Value> {
        let state = self.state.snapshot();
        let expressed = resolve_schema_value(&self.schema, &state)?;
        let themed = self.theme.resolve_schema(&expressed, &self.elements)?;
        let mut resolved =
            self.bindings
                .apply_state_to_resolved_schema(&themed, &self.state, &self.resolved);
        self.runtime_prop_overrides
            .apply_to_schema(&mut resolved, &self.resolved);
        // Compatibility for not-yet-migrated Phase-9 widgets: render-time only.
        // Authoritative focus lives in FocusManager / $/runtime/focused; no
        // serialized per-widget focused-state mirror is maintained.
        apply_render_focus_projection(&mut resolved, self.focus.current());
        Ok(resolved)
    }

    pub fn queue_event(&mut self, event: RuntimeEvent) {
        // A programmatically injected click must traverse the same upstream
        // mechanics as a real pointer gesture: synthetic Down, synthetic Up,
        // then exactly one click notification. The final click is marked as
        // default-complete so it never replays Down/Up recursively.
        if let RuntimeEvent::Raw(raw) = &event {
            if raw.injected && raw.name == "mouse:click" && !raw.default_done {
                if let Some(mut down) =
                    synthetic_mouse_raw("mouse:down", raw.target.clone(), raw.payload.clone())
                {
                    down.injected = true;
                    self.event_queue.push_back(RuntimeEvent::Raw(down));
                }
                if let Some(mut up) =
                    synthetic_mouse_raw("mouse:up", raw.target.clone(), raw.payload.clone())
                {
                    up.injected = true;
                    self.event_queue.push_back(RuntimeEvent::Raw(up));
                }
                let mut click = raw.clone();
                click.default_done = true;
                self.event_queue.push_back(RuntimeEvent::Raw(click));
                return;
            }
        }
        self.event_queue.push_back(event);
    }

    pub fn dispatch_event(&mut self, event: RuntimeEvent) -> Vec<EventRoute> {
        // A completed quit/return terminates this runtime. In particular, do
        // not let previously queued emissions escape into a later host turn.
        if self.quit_requested {
            self.event_queue.clear();
            return Vec::new();
        }
        if !self.dispatching_event {
            self.last_actions.clear();
            self.native_visual_changed = false;
        }
        self.queue_event(event);
        if self.dispatching_event {
            return Vec::new();
        }
        self.dispatching_event = true;
        let mut routes_out = Vec::new();
        let mut turns = 0usize;
        const MAX_QUEUED_EVENTS_PER_TURN: usize = 4096;
        while let Some(event) = self.event_queue.pop_front() {
            turns += 1;
            if turns > MAX_QUEUED_EVENTS_PER_TURN {
                self.record_runtime_error("queued event safety bound exceeded".to_string());
                self.event_queue.clear();
                break;
            }
            let effect_event = if self.help.is_open()
                && matches!(&event, RuntimeEvent::Raw(raw) if raw.name.starts_with("key:") || raw.name.starts_with("mouse:"))
            {
                None
            } else {
                ActionRegistry::event_name(&event)
            };
            routes_out.extend(self.dispatch_one_event(event));
            if let Some(event) = effect_event.as_deref() {
                self.queue_os_effects(event);
            }
            if self.quit_requested {
                // All remaining emissions/continuations belong to the
                // terminated application, not to the next dispatch call.
                self.event_queue.clear();
                break;
            }
        }
        self.dispatching_event = false;
        // Incomplete injected gestures never survive into the next host turn.
        self.injected_mouse_press = None;
        self.injected_click_route = None;
        // An externally captured event belongs to this dispatch turn only;
        // a missing/mismatched captured raw must not leak controls to later turns.
        self.split_raw_capture = None;
        if let Err(error) = self.rebuild() {
            self.record_runtime_error(format!("runtime structure refresh failed: {error}"));
        }
        routes_out
    }

    fn dispatch_one_event(&mut self, event: RuntimeEvent) -> Vec<EventRoute> {
        // Every queued event owns separate controls. For a split raw capture,
        // restore only the snapshot for the matching event; never reuse flags
        // left by a previous queued event or by an unrelated host turn.
        let captured = match &event {
            RuntimeEvent::Raw(raw) if raw.capture_done => self
                .split_raw_capture
                .take()
                .filter(|(name, payload, _, _)| name == &raw.name && payload == &raw.payload),
            _ => None,
        };
        self.begin_event_control();
        if let Some((_, _, prevent_default, stop_propagation)) = captured {
            self.event_prevent_default = prevent_default;
            self.event_stop_propagation = stop_propagation;
        }

        if let RuntimeEvent::Internal(InternalEvent::ResumeActions { continuation_id }) = event {
            if let Some(continuation) = self.continuations.remove(&continuation_id) {
                let actions = self.actions.clone();
                let outcomes = actions.execute_sequence(
                    self,
                    &continuation.actions,
                    &continuation.context,
                    continuation.depth,
                );
                // A continuation can resume behind already queued events in
                // the same turn. Preserve their outcomes in dispatch order.
                self.last_actions.extend(outcomes);
            }
            return Vec::new();
        }

        let raw_for_default = match &event {
            RuntimeEvent::Raw(raw) => Some(raw.clone()),
            _ => None,
        };
        let authored_help_binding = raw_for_default.as_ref().is_some_and(|raw| {
            self.help.should_open(&self.schema, raw) && self.has_help_key_binding(raw)
        });
        if let Some(raw) = raw_for_default.as_ref() {
            if let Some(changed) = self.help.handle_open(&self.schema, raw) {
                self.native_visual_changed |= changed;
                self.mouse_press = None;
                return vec![fail_closed_raw_route(raw)];
            }
            if !raw.capture_done {
                let capture_actions = self.actions.clone();
                let outcomes =
                    capture_actions.dispatch_global_event(self, &raw.name, raw.payload.clone());
                self.last_actions.extend(outcomes);
                if self.quit_requested {
                    return Vec::new();
                }
            }
        }

        // Default help is an application-level modal. Explicit schema bindings
        // retain priority, including pre-existing F1 bindings.
        if let Some(raw) = raw_for_default.as_ref() {
            if !raw.default_done
                && !self.event_default_prevented()
                && self.help.should_open(&self.schema, raw)
                && !authored_help_binding
                && !self.has_help_key_binding(raw)
            {
                self.help.open();
                self.native_visual_changed = true;
                self.mouse_press = None;
                return vec![fail_closed_raw_route(raw)];
            }
        }

        // Global capture can change the active tree and hence the event
        // bindings. Never use its pre-rebuild ActionRegistry to dispatch the
        // following target/surface handlers.
        // Active interactive secondary surfaces receive raw input after global
        // capture but before the ordinary widget/hit route.
        if let Some(raw) = raw_for_default.as_ref() {
            // A split host route may arrive after upstream/default handling.
            // Never send that same physical event through a surface again.
            if !raw.default_done && !self.event_default_prevented() {
                match self.apply_active_surface_raw(raw) {
                    Ok(Some(surface_route)) => {
                        let routes = vec![surface_route];
                        let actions = self.actions.clone();
                        let outcomes = actions.dispatch_routes(self, &routes);
                        self.last_actions.extend(outcomes);
                        self.update_click_provenance(raw, &routes);
                        return routes;
                    }
                    Ok(None) => {}
                    Err(error) => {
                        self.record_runtime_error(format!(
                            "active surface raw routing failed: {error}"
                        ));
                        // An unrouteable pointer event cannot complete an
                        // earlier Down/Up gesture on a potentially stale hit.
                        self.mouse_press = None;
                        // An invalid/failed top surface must not cause the
                        // same pointer/key event to activate content behind it.
                        return vec![fail_closed_raw_route(raw)];
                    }
                }
            }
        }

        if let Some(raw) = raw_for_default.as_ref() {
            if raw.injected && raw.name == "mouse:click" && raw.default_done {
                // This event is the notification after synthetic Down/Up.
                // The popup may already have closed on Up; re-hit-testing here
                // would deliver a second click to the newly exposed widget.
                let Some(route) = self.injected_click_route.take() else {
                    return vec![fail_closed_raw_route(raw)];
                };
                let routes = vec![route];
                let actions = self.actions.clone();
                let outcomes = actions.dispatch_routes(self, &routes);
                self.last_actions.extend(outcomes.clone());
                if !outcomes.is_empty() {
                    self.state
                        .push_event(serde_json::json!({ "actions": outcomes }));
                }
                return routes;
            }
            if let Some(route) = completed_physical_click_route(raw) {
                let routes = vec![route];
                let actions = self.actions.clone();
                let outcomes = actions.dispatch_routes(self, &routes);
                self.last_actions.extend(outcomes.clone());
                if !outcomes.is_empty() {
                    self.state
                        .push_event(serde_json::json!({ "actions": outcomes }));
                }
                return routes;
            }
        }

        // Routing resolves the contextual target first (including mouse hit
        // testing/focus and runtime-owned Tab/F6 behavior). Upstream default
        // handling then runs before target/bubbling schema handlers.
        let routes = EventRouter::route(self, event);
        if self.quit_requested {
            return routes;
        }
        if let Some(raw) = raw_for_default.as_ref() {
            if !raw.default_done
                && !self.event_default_prevented()
                && !routes.iter().any(|route| route.handled_by_runtime)
            {
                match self.apply_registered_raw_default(raw, &routes) {
                    Ok(true) => {
                        // Native widget projections may drive dynamic layer roots,
                        // bindings or event handlers. Refresh before schema bubbling.
                        if let Err(error) = self.rebuild() {
                            self.record_runtime_error(format!(
                                "upstream input structure refresh failed: {error}"
                            ));
                            self.mouse_press = None;
                            return vec![fail_closed_raw_route(raw)];
                        }
                    }
                    Ok(false) => {}
                    Err(error) => {
                        self.record_runtime_error(format!(
                            "upstream input routing failed: {error}"
                        ));
                        // A native adapter may have already consumed input or
                        // mutated its state before its projection failed.
                        // Never bubble that potentially half-applied event to
                        // schema handlers or allow it to complete a click.
                        self.mouse_press = None;
                        return vec![fail_closed_raw_route(raw)];
                    }
                }
            }
        }

        // Upstream default handling may itself update structural bindings.
        let actions = self.actions.clone();
        let outcomes = actions.dispatch_routes(self, &routes);
        self.last_actions.extend(outcomes.clone());
        if !outcomes.is_empty() {
            self.state
                .push_event(serde_json::json!({ "actions": outcomes }));
        }

        if let Some(raw) = raw_for_default.as_ref() {
            self.update_click_provenance(raw, &routes);
        }
        routes
    }

    fn apply_registered_raw_default(
        &mut self,
        raw: &RawEvent,
        routes: &[EventRoute],
    ) -> Result<bool> {
        let Some(event) = raw.original.as_ref() else {
            return Ok(false);
        };
        let target = routes
            .iter()
            .find_map(|route| route.target.clone())
            .or_else(|| raw.target.clone())
            .or_else(|| self.focus.current().cloned());
        let Some(target) = target else {
            return Ok(false);
        };
        if self.native_states.type_name(target.as_str()).is_none() {
            return Ok(false);
        }
        let before_value = self.registered_value(target.as_str())?;
        let focused = self
            .focus
            .current()
            .is_some_and(|current| current == &target);
        let Some(result) = self.handle_registered_event_result(target.as_str(), focused, event)?
        else {
            return Ok(false);
        };
        // An upstream adapter may change native state or emit named outcomes
        // without consuming the raw input. It must still be projected before
        // the event continues to its schema handlers.
        self.apply_registered_event_result(&target, result, before_value)
    }

    /// Apply every upstream outcome, including ones that intentionally leave
    /// raw input unconsumed for the next surface/widget.  This is shared by
    /// ordinary widgets and secondary surfaces so they have the same state,
    /// binding and named-event semantics.
    fn apply_registered_event_result(
        &mut self,
        target: &super::ids::NodeId,
        result: SchemaElementEventResult,
        before_value: Option<Value>,
    ) -> Result<bool> {
        // Upstream event outcomes intentionally distinguish "consumed" from
        // "binding changed". Cursor motion, dialog internal focus and scrolling
        // are native-only changes, invisible to RuntimeState::snapshot().
        // Repainting on a delivered upstream event keeps these visuals in sync
        // even when the widget returns Unchanged/Continue.
        self.native_visual_changed = true;
        let native_changed = result.outcome.changed();
        // Result-producing widgets (for example FileDialog) may return a value
        // that is not otherwise readable from their persistent native state.
        let mut bind_changed = false;
        if let Some(value) = result.bind_value {
            bind_changed |= self.write_schema_binding(target.as_str(), value.clone());
            bind_changed |= self
                .state
                .set(&format!("$/widgets/{}/value", target.as_str()), value);
        }

        let projected_changed = self.sync_registered_projection(target.as_str())?;
        let after_value = self.registered_value(target.as_str())?;
        self.queue_registered_notifications(
            target,
            before_value.as_ref(),
            after_value.as_ref(),
            result
                .named
                .into_iter()
                .map(|named| (named.name, named.payload)),
        );

        Ok(native_changed || bind_changed || projected_changed || before_value != after_value)
    }

    // Named upstream outcomes are independent of the input-consumption flag
    // and of whether the widget's current value changed. In particular, a
    // non-consuming popup may still emit close/cancel events for later dispatch.
    fn queue_registered_notifications(
        &mut self,
        target: &super::ids::NodeId,
        before_value: Option<&Value>,
        after_value: Option<&Value>,
        named: impl IntoIterator<Item = (String, Value)>,
    ) {
        if before_value != after_value {
            if let Some(value) = after_value {
                self.event_queue.push_back(RuntimeEvent::named(
                    "change",
                    Some(target.clone()),
                    serde_json::json!({"value": value}),
                ));
            }
        }
        for (name, payload) in named {
            self.event_queue
                .push_back(RuntimeEvent::named(name, Some(target.clone()), payload));
        }
    }

    fn update_click_provenance(&mut self, raw: &RawEvent, routes: &[EventRoute]) {
        // Both physical and injected gestures record the actual recipient of
        // Down/Up. Injected input already has a queued Click, so only the
        // matched recipient is retained; never enqueue a second Click here.
        if !matches!(raw.name.as_str(), "mouse:down" | "mouse:up") {
            return;
        }
        let route = routes
            .iter()
            .find(|route| route.name.as_deref() == Some(raw.name.as_str()));
        let position = raw
            .payload
            .get("column")
            .and_then(Value::as_u64)
            .and_then(|column| u16::try_from(column).ok())
            .zip(
                raw.payload
                    .get("row")
                    .and_then(Value::as_u64)
                    .and_then(|row| u16::try_from(row).ok()),
            );
        let surface = route
            .and_then(|route| route.payload.get("surface"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        // A popup may consume an outside press just to dismiss itself. That
        // delivery is not a physical hit on the popup and cannot create a
        // mouse:click, even if its source is the currently focused widget.
        let outside_surface = route.is_some_and(|route| {
            route.handled_by_runtime
                && surface.as_ref().is_some_and(|surface_name| {
                    !position.is_some_and(|(column, row)| {
                        self.mouse.hits.iter().any(|hit| {
                            route.target.as_ref() == Some(&hit.id)
                                && hit.surface.as_deref() == Some(surface_name.as_str())
                                && hit.layer == route.layer
                                && hit.area.contains(column, row)
                        })
                    })
                })
        });
        let failed_surface = route.is_some_and(|route| {
            route.payload.get("surface_error").and_then(Value::as_bool) == Some(true)
        });
        if outside_surface || failed_surface {
            // Outside-click dismissal and failed surface routing must not
            // synthesize a second click at the popup or the page behind it.
            if raw.injected {
                self.injected_mouse_press = None;
                self.injected_click_route = None;
            } else {
                self.mouse_press = None;
            }
            return;
        }
        let outside = route.is_some_and(|route| {
            route.payload.get("outside").and_then(Value::as_bool) == Some(true)
        });
        // The focused-widget fallback used by ordinary mouse routing is not
        // a physical hit. Releasing outside must not complete a click on it.
        let target = if outside {
            None
        } else {
            route
                .and_then(|route| route.target.clone())
                .or_else(|| raw.target.clone())
        };
        let layer = if outside {
            None
        } else {
            route.and_then(|route| route.layer.clone())
        };
        let button = raw
            .payload
            .get("button")
            .and_then(Value::as_str)
            .map(str::to_string);
        match raw.name.as_str() {
            "mouse:down" => {
                let press = MousePress {
                    button,
                    target,
                    surface,
                    layer,
                    position,
                };
                if raw.injected {
                    self.injected_click_route = None;
                    self.injected_mouse_press = Some(press);
                } else {
                    self.mouse_press = Some(press);
                }
            }
            "mouse:up" => {
                let press = if raw.injected {
                    self.injected_mouse_press.take()
                } else {
                    self.mouse_press.take()
                };
                let Some(press) = press else {
                    return;
                };
                if press.button != button
                    || press.target != target
                    || press.surface != surface
                    || press.layer != layer
                {
                    return;
                }
                // Background clicks are allowed, but two unrelated unhit
                // positions cannot form one gesture.
                if target.is_none() && (position.is_none() || position != press.position) {
                    return;
                }
                let mut payload = raw.payload.clone();
                if let Some(obj) = payload.as_object_mut() {
                    obj.insert("kind".to_string(), Value::String("mouse:click".to_string()));
                    obj.insert(
                        "surface".to_string(),
                        press
                            .surface
                            .clone()
                            .map(Value::String)
                            .unwrap_or(Value::Null),
                    );
                    obj.insert(
                        "layer".to_string(),
                        press
                            .layer
                            .as_ref()
                            .map(|layer| Value::String(layer.as_str().to_string()))
                            .unwrap_or(Value::Null),
                    );
                }
                if raw.injected {
                    self.injected_click_route = Some(EventRoute {
                        target,
                        layer: press.layer,
                        handled_by_runtime: false,
                        phase: super::event::EventPhase::Raw,
                        name: Some("mouse:click".to_string()),
                        payload,
                    });
                } else {
                    self.event_queue.push_back(RuntimeEvent::Raw(RawEvent {
                        name: "mouse:click".to_string(),
                        target,
                        payload,
                        injected: false,
                        original: None,
                        capture_done: false,
                        default_done: true,
                    }));
                }
            }
            _ => {}
        }
    }

    pub fn begin_event_control(&mut self) {
        self.event_prevent_default = false;
        self.event_stop_propagation = false;
    }
    /// Called by ActionRegistry when a host performs raw capture separately
    /// from the normal event dispatch. Raw capture that occurs during a normal
    /// dispatch uses the current event's controls directly.
    pub(crate) fn begin_external_raw_capture(&mut self, event: &str) -> bool {
        if self.dispatching_event || !super::event::is_reserved_raw_name(event) {
            return false;
        }
        self.split_raw_capture = None;
        self.begin_event_control();
        true
    }

    pub(crate) fn finish_external_raw_capture(&mut self, event: &str, payload: Value) {
        if !self.quit_requested {
            self.split_raw_capture = Some((
                event.to_string(),
                payload,
                self.event_prevent_default,
                self.event_stop_propagation,
            ));
        }
    }
    pub fn prevent_event_default(&mut self) {
        self.event_prevent_default = true;
    }
    pub fn stop_event_propagation(&mut self) {
        self.event_stop_propagation = true;
    }
    pub fn event_default_prevented(&self) -> bool {
        self.event_prevent_default
    }
    pub fn event_propagation_stopped(&self) -> bool {
        self.event_stop_propagation
    }

    pub fn store_action_continuation(
        &mut self,
        actions: Vec<Value>,
        context: ActionExecutionContext,
        depth: usize,
    ) -> u64 {
        let id = self.next_continuation_id.max(1);
        self.next_continuation_id = id.saturating_add(1);
        self.continuations.insert(
            id,
            ActionContinuation {
                id,
                actions,
                context,
                depth,
            },
        );
        id
    }
    pub fn request_continuation_timer(&mut self, continuation_id: u64, delay_ms: u64) {
        self.pending_timers.push_back(PendingTimer {
            continuation_id,
            delay_ms,
        });
    }
    pub fn take_pending_timers(&mut self) -> Vec<PendingTimer> {
        self.pending_timers.drain(..).collect()
    }
    pub fn resume_continuation(&mut self, continuation_id: u64) -> Vec<EventRoute> {
        self.dispatch_event(RuntimeEvent::Internal(InternalEvent::ResumeActions {
            continuation_id,
        }))
    }

    pub fn execute_action(&mut self, action: &Value) -> Vec<ActionOutcome> {
        if self.quit_requested {
            return Vec::new();
        }
        let actions = self.actions.clone();
        let outcomes = actions.execute_value(self, action, &Value::Null, 0);
        self.last_actions = outcomes.clone();
        outcomes
    }

    pub fn sync_layer_visibility(&mut self) -> bool {
        let changed = self.layers.sync_visible_exprs(&self.state.snapshot());

        for layer in self.layers.layers() {
            self.state
                .set_layer_visible(&layer.id, layer.runtime_visible);
        }

        self.resolved.sync_layer_visibility(&self.layers);

        if changed {
            self.sync_focus_to_visible_layer();
        }

        changed
    }

    pub fn set_viewport_size(&mut self, width: u16, height: u16) -> Result<bool> {
        // Breakpoint transitions can change the active structural tree. Stage
        // the entire transition first so a newly-active invalid branch cannot
        // leave `breakpoints` disagreeing with `resolved`/bindings/actions/focus.
        let previous_active = self.breakpoints.active().map(str::to_string);
        let mut next_breakpoints = self.breakpoints.clone();
        let changed = next_breakpoints.update_size(width, height);
        let active_changed = previous_active.as_deref() != next_breakpoints.active();

        if active_changed {
            let previous_focus = self.focus.current().cloned();
            let mut active_schema = resolve_schema_value(&self.schema, &self.state.snapshot())?;
            normalize_structural_schema(&mut active_schema)?;
            let next_identity = prepare_schema_identity(&mut active_schema, &self.elements)?;
            let next_resolved = ResolvedSchemaTree::resolve(
                &active_schema,
                &next_identity,
                &self.layers,
                &next_breakpoints,
            )?;
            let next_bindings = BindingSet::from_resolved(
                &active_schema,
                &next_resolved,
                &self.state,
                &self.elements,
            );
            let next_actions = self
                .actions
                .refresh_from_resolved(&active_schema, &next_resolved);

            let previous_manager = self.focus.clone();
            let mut next_focus = FocusManager::from_resolved(
                &active_schema,
                &next_resolved,
                &self.elements,
                self.focus_history_limit,
            )?;
            next_focus.inherit_runtime_state(&previous_manager);
            if let Some(previous) = previous_focus {
                if next_focus.is_focus_candidate(&previous) {
                    let _ =
                        next_focus.request(FocusRequest::Direct(previous), "breakpoint", |_| false);
                }
            }

            self.breakpoints = next_breakpoints;
            self.identity = next_identity;
            self.resolved = next_resolved;
            self.bindings = next_bindings;
            self.actions = next_actions;
            self.focus = next_focus;
            self.initialize_common_state();
            self.state.set_focused(self.focus.current());
            self.sync_common_fields()?;
        } else {
            self.breakpoints = next_breakpoints;
        }

        self.state
            .set("$/runtime/area/width", serde_json::json!(width));
        self.state
            .set("$/runtime/area/height", serde_json::json!(height));
        self.state.set(
            "$/runtime/breakpoints/active",
            self.breakpoints
                .active()
                .map(|active| Value::String(active.to_string()))
                .unwrap_or(Value::Null),
        );

        Ok(changed)
    }

    /// Initialize omitted common visible/enabled fields for active public IDs.
    /// Explicit schema fields are authoritative and therefore do not acquire
    /// an implicit widget-state binding.
    pub fn initialize_common_state(&mut self) {
        let expressed = resolve_schema_value(&self.schema, &self.state.snapshot())
            .unwrap_or_else(|_| self.schema.clone());
        for node in self.resolved.nodes() {
            let Some(obj) = self
                .resolved
                .source_value(&expressed, node.occurrence)
                .and_then(Value::as_object)
            else {
                continue;
            };
            if let Some(id) = node.id.as_ref() {
                if !obj.contains_key("visible") {
                    self.state.ensure_widget_flag(id.as_str(), "visible", true);
                }
                if !obj.contains_key("enabled") {
                    self.state.ensure_widget_flag(id.as_str(), "enabled", true);
                }
            }
        }
    }

    pub fn sync_common_fields(&mut self) -> Result<()> {
        let expressed = resolve_schema_value(&self.schema, &self.state.snapshot())?;
        self.resolved.sync_registered_active_children(
            &expressed,
            &self.elements,
            &mut self.native_states,
        )?;
        for group in self.resolved.control_group_names(&expressed) {
            self.state.ensure_control_group(&group);
        }
        self.resolved.sync_common_fields(&expressed, &self.state);
        self.bindings =
            BindingSet::from_resolved(&expressed, &self.resolved, &self.state, &self.elements);
        self.actions = self
            .actions
            .refresh_from_resolved(&expressed, &self.resolved);

        let previous_focus = self.focus.clone();
        let mut focus = FocusManager::from_resolved(
            &expressed,
            &self.resolved,
            &self.elements,
            self.focus_history_limit,
        )?;
        focus.inherit_runtime_state(&previous_focus);
        self.focus = focus;
        self.state.set_focused(self.focus.current());
        self.sync_all_native_focus();
        Ok(())
    }

    pub fn request_focus(
        &mut self,
        request: FocusRequest,
        reason: impl Into<String>,
    ) -> FocusTransition {
        let reason = reason.into();
        let mut focus = std::mem::take(&mut self.focus);
        let actions = self.actions.clone();
        let outer_prevent_default = self.event_prevent_default;
        let outer_stop_propagation = self.event_stop_propagation;
        let transition = focus.request(request, reason, |event| {
            // Focus/blur lifecycle handlers form their own cancellable event
            // scope. They must neither consume controls from the event that
            // requested the focus transition nor leak their controls back to it.
            self.begin_event_control();
            let name = match event.kind {
                FocusLifecycleKind::Blur => "blur",
                FocusLifecycleKind::Focus => "focus",
            };
            let payload = serde_json::json!({
                "related_target": event.related_target.as_ref().map(|id| id.as_str()),
            });
            let outcomes =
                actions.dispatch_event_name(self, Some(&event.target), name, payload, true);
            self.last_actions.extend(outcomes);
            self.event_prevent_default
        });
        self.focus = focus;
        if transition.changed {
            if let Some(from) = transition.from.as_ref() {
                let _ = self.set_registered_focus(from.as_str(), false);
            }
            if let Some(to) = transition.to.as_ref() {
                let _ = self.set_registered_focus(to.as_str(), true);
            }
            self.state.set_focused(transition.to.as_ref());
            let payload = serde_json::json!({
                "from": transition.from.as_ref().map(|id| id.as_str()),
                "to": transition.to.as_ref().map(|id| id.as_str()),
                "reason": transition.reason.clone(),
            });
            // `focus_changed` is a separate, non-cancellable named event.
            // Its event controls are local to that notification as well.
            self.begin_event_control();
            let outcomes = actions.dispatch_event_name(
                self,
                transition.to.as_ref(),
                "focus_changed",
                payload,
                true,
            );
            self.last_actions.extend(outcomes);
        }
        self.event_prevent_default = outer_prevent_default;
        self.event_stop_propagation = outer_stop_propagation;
        transition
    }

    pub fn prevent_focus_event_default(&mut self) {
        self.prevent_event_default();
    }

    pub fn sync_all_native_focus(&mut self) {
        let current = self.focus.current().map(|id| id.as_str().to_string());
        let ids: Vec<String> = self
            .focus
            .nodes()
            .iter()
            .map(|node| node.id.as_str().to_string())
            .collect();
        for id in ids {
            let _ = self.set_registered_focus(&id, current.as_deref() == Some(id.as_str()));
        }
    }

    /// A schema author's explicit global or focused-element binding takes
    /// precedence over the default help shortcut.
    fn has_help_key_binding(&self, raw: &RawEvent) -> bool {
        let target = raw.target.as_ref().or_else(|| self.focus.current());
        let ancestors = target
            .map(|id| self.resolved.ancestor_ids(id.as_str()))
            .unwrap_or_default();
        self.actions.bindings.iter().any(|binding| {
            binding.event == raw.name
                && binding
                    .target
                    .as_ref()
                    .is_none_or(|id| target == Some(id) || ancestors.contains(id))
        })
    }

    /// Native widget visual changes in the most recently completed dispatch.
    pub fn native_visual_changed(&self) -> bool {
        self.native_visual_changed
    }

    pub fn screen_cursor(&self) -> Result<Option<(u16, u16)>> {
        let Some(id) = self.focus.current() else {
            return Ok(None);
        };
        let Some(canonical) = self.native_states.type_name(id.as_str()) else {
            return Ok(None);
        };
        let Some(state) = self.native_states.state_any(id.as_str()) else {
            return Ok(None);
        };
        self.elements.screen_cursor(canonical, state)
    }

    pub fn request_quit(&mut self) {
        self.quit_requested = true;
        // Queued events and delayed continuations are scoped to this runtime
        // invocation; none may run after a terminal `quit` or `return`.
        self.event_queue.clear();
        self.split_raw_capture = None;
        self.pending_timers.clear();
        self.continuations.clear();
        self.os_work.cancel_all();
    }

    pub fn set_return_override(&mut self, value: Value) {
        self.return_override = Some(value);
    }

    /// Only `return` produces a value. Plain `quit` always terminates silently,
    /// even when an earlier `set_return` stored an override.
    pub fn requested_result(&self) -> Option<Value> {
        (self.quit_requested && self.return_requested).then(|| self.result_value())
    }

    pub fn request_return(&mut self) {
        self.return_requested = true;
        self.request_quit();
    }

    pub fn result_value(&self) -> Value {
        self.return_override
            .clone()
            .unwrap_or_else(|| self.state.data.clone())
    }

    pub fn snapshot(&self) -> Value {
        serde_json::json!({
            "ids": self.ids,
            "identity": self.identity,
            "resolved": self.resolved,
            "state": self.state,
            "focus": self.focus,
            "layers": self.layers,
            "breakpoints": self.breakpoints,
            "mouse": self.mouse,
            "theme": self.theme,
            "bindings": self.bindings,
            "runtime_prop_overrides": self.runtime_prop_overrides,
            "actions": self.actions,
            "surfaces": self.surfaces,
            "schema_elements": self.elements.describe(),
            "native_states": self.native_states.describe(),
            "last_actions": self.last_actions,
            "continuations": self.continuations,
            "return_override": self.return_override,
            "return_requested": self.return_requested,
            "quit_requested": self.quit_requested,
            "app": {
                "focus_history_limit": self.focus_history_limit,
                "action_macro_depth": self.action_macro_depth
            }
        })
    }

    fn sync_focus_to_visible_layer(&mut self) {
        let _ = self.sync_common_fields();
    }
}

fn sort_active_surface_candidates(candidates: &mut [ActiveSurface], layers: &LayerStack) {
    use std::collections::BTreeSet;

    let manually_placed_layers: BTreeSet<_> = candidates
        .iter()
        .filter(|surface| surface.manual)
        .map(|surface| surface.layer.clone())
        .collect();
    candidates.sort_by(|a, b| {
        let layer_a = layers.get(a.layer.as_str());
        let layer_b = layers.get(b.layer.as_str());
        let order_a = layer_a.map(|layer| layer.order).unwrap_or(usize::MAX);
        let order_b = layer_b.map(|layer| layer.order).unwrap_or(usize::MAX);
        order_a
            .cmp(&order_b)
            .then_with(|| a.layer.as_str().cmp(b.layer.as_str()))
            .then_with(|| {
                let occurrence_order = manually_placed_layers.contains(&a.layer)
                    || layer_a.map(|layer| layer.surface_order)
                        == Some(super::layers::SurfaceOrder::Occurrence);
                let rank_order = if occurrence_order {
                    a.occurrence_order.cmp(&b.occurrence_order)
                } else {
                    a.activation_order.cmp(&b.activation_order)
                };
                rank_order.then_with(|| {
                    a.source
                        .as_str()
                        .cmp(b.source.as_str())
                        .then(a.name.cmp(&b.name))
                })
            })
    });
}

#[derive(Debug, Clone)]
enum ManualSurfaceRoute {
    Automatic,
    Placed(super::layers::LayerId, usize),
    Suppressed,
}

fn resolve_manual_surface_route(
    key: &str,
    sites: &[(super::layers::LayerId, usize, bool)],
    layers: &LayerStack,
) -> Result<ManualSurfaceRoute> {
    // Only active manual sites compete for placement. A hidden alternative
    // must not invalidate a single visible SurfaceRef in another branch.
    let mut active = sites.iter().filter(|(_, _, visible)| *visible);
    if let Some((layer, order, _)) = active.next() {
        if active.next().is_some() {
            anyhow::bail!("surface `{key}` is manually placed more than once in the active tree");
        }
        return Ok(ManualSurfaceRoute::Placed((*layer).clone(), *order));
    }
    if sites.is_empty() {
        return Ok(ManualSurfaceRoute::Automatic);
    }
    // A hidden destination Layer must preserve the manual placement and
    // activation history. A SurfaceRef hidden *inside a visible Layer*
    // suppresses the popup rather than resurrecting automatic routing.
    let mut hidden_layers = sites
        .iter()
        .filter(|(layer, _, _)| !layers.is_visible(layer.as_str()));
    if let Some((layer, order, _)) = hidden_layers.next() {
        if hidden_layers.next().is_some() {
            anyhow::bail!("surface `{key}` has multiple manual destinations in hidden layers");
        }
        return Ok(ManualSurfaceRoute::Placed((*layer).clone(), *order));
    }
    Ok(ManualSurfaceRoute::Suppressed)
}

// Track upstream/native activity independently from the subset of surfaces
// that currently has a render destination. In particular, a temporarily
// hidden manual SurfaceRef must not count as a close-and-reopen transition.
fn record_native_surface_activation(tracker: &mut SurfaceRuntime, active_keys: &[String]) {
    tracker.update_activation(active_keys.iter().cloned());
}

impl RuntimeCore {
    /// Resolve currently active registered secondary surfaces. The source
    /// logical element remains the sole owner of native state/binding/focus.
    pub fn active_surfaces(&mut self, schema: &Value) -> Result<Vec<ActiveSurface>> {
        use std::collections::BTreeMap;
        let nodes = self
            .resolved
            .nodes()
            .iter()
            .enumerate()
            .map(|(order, node)| {
                (
                    order,
                    node.occurrence,
                    node.id.clone(),
                    node.type_name.clone(),
                    node.effective_visible,
                    node.layer.clone(),
                )
            })
            .collect::<Vec<_>>();

        let mut manual: BTreeMap<String, Vec<(super::layers::LayerId, usize, bool)>> =
            BTreeMap::new();
        for (order, occurrence, _, type_name, visible, layer) in &nodes {
            let Some(ty) = type_name.as_deref() else {
                continue;
            };
            let normalized = ty
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect::<String>();
            if !matches!(normalized.as_str(), "ysurfaceref" | "tetelestuisurfaceref") {
                continue;
            }
            let Some(value) = self.resolved.source_value(schema, *occurrence) else {
                continue;
            };
            let Some(source) = value.get("source").and_then(Value::as_str) else {
                continue;
            };
            let Some(name) = value.get("name").and_then(Value::as_str) else {
                continue;
            };
            let Some(layer) = layer.clone() else {
                continue;
            };
            manual
                .entry(format!("{source}.{name}"))
                .or_default()
                .push((layer, *order, *visible));
        }

        let mut pending = Vec::new();
        for (order, occurrence, id, type_name, visible, _) in nodes {
            if !visible {
                continue;
            }
            let (Some(id), Some(type_name)) = (id, type_name) else {
                continue;
            };
            let Some(registration) = self.elements.resolve(&type_name) else {
                continue;
            };
            if registration.surfaces_ref().is_empty() {
                continue;
            }
            let Some(node) = self.resolved.source_value(schema, occurrence).cloned() else {
                continue;
            };
            if self.native_states.type_name(id.as_str()).is_none() {
                let _ = self
                    .elements
                    .native_state_for_node(&node, &mut self.native_states)?;
            }
            for name in registration.surfaces_ref().keys() {
                pending.push((
                    order,
                    id.clone(),
                    type_name.clone(),
                    name.clone(),
                    node.clone(),
                ));
            }
        }

        let mut candidates = Vec::new();
        // Native active-state transitions, not render placement, own the
        // activation sequence. A hidden manual SurfaceRef suppresses painting
        // without closing the upstream popup or reactivating it on show.
        let mut native_active_keys = Vec::new();
        for (order, id, type_name, name, node) in pending {
            let Some(state) = self.native_states.state_any(id.as_str()) else {
                continue;
            };
            if !self
                .elements
                .surface_active(&type_name, &name, state)?
                .unwrap_or(false)
            {
                continue;
            }
            let key = format!("{}.{}", id.as_str(), name);
            native_active_keys.push(key.clone());
            let manual_sites = manual.get(&key).cloned().unwrap_or_default();
            let manual_route = resolve_manual_surface_route(&key, &manual_sites, &self.layers)?;
            let explicit = node
                .get("surfaces")
                .and_then(Value::as_object)
                .and_then(|m| m.get(&name))
                .and_then(Value::as_str);
            if !manual_sites.is_empty() && explicit.is_some() {
                anyhow::bail!(
                    "surface `{key}` has both automatic routing and manual SurfaceRef placement"
                );
            }
            let (layer, occurrence_order, manual_placement) = match manual_route {
                ManualSurfaceRoute::Placed(layer, manual_order) => (layer, manual_order, true),
                ManualSurfaceRoute::Suppressed => continue,
                ManualSurfaceRoute::Automatic => {
                    let layer_name = explicit.unwrap_or(name.as_str());
                    let Some(layer) = self.layers.get(layer_name) else {
                        anyhow::bail!(
                            "active surface `{key}` has no destination Layer `{layer_name}`"
                        );
                    };
                    (layer.id.clone(), order, false)
                }
            };
            let capture = self
                .elements
                .surface_registration(&type_name, &name)
                .map(|s| s.capture())
                .unwrap_or(false);
            candidates.push(ActiveSurface {
                source: id,
                type_name,
                name,
                layer,
                occurrence_order,
                activation_order: 0,
                manual: manual_placement,
                capture,
            });
        }

        record_native_surface_activation(&mut self.surfaces, &native_active_keys);
        for surface in &mut candidates {
            surface.activation_order = self.surfaces.activation(&surface.key());
        }
        // Use one ordering policy for the entire destination layer. Comparing
        // occurrence for mixed manual/automatic pairs but activation for two
        // automatic surfaces can violate transitivity (A < B < C < A).
        // Any manual SurfaceRef in a layer gives explicit placement precedence.
        sort_active_surface_candidates(&mut candidates, &self.layers);
        Ok(candidates)
    }

    pub fn render_surfaces_for_layer(
        &mut self,
        layer_id: &str,
        area: ratatui::layout::Rect,
        buf: &mut ratatui::buffer::Buffer,
        schema: &Value,
    ) -> Result<()> {
        if !self.layers.is_visible(layer_id) {
            return Ok(());
        }
        let surfaces = self.active_surfaces(schema)?;
        for surface in surfaces
            .into_iter()
            .filter(|s| s.layer.as_str() == layer_id)
        {
            let Some(node) = self
                .resolved
                .source_value_by_id(schema, surface.source.as_str())
                .cloned()
            else {
                continue;
            };
            let Some(state) = self.native_states.state_any_mut(surface.source.as_str()) else {
                continue;
            };
            self.elements.render_surface(
                &surface.type_name,
                &surface.name,
                area,
                buf,
                &node,
                state,
            )?;

            // Surface rendering updates the upstream native state's physical
            // popup/menu geometry. Record that exact post-render rectangle in
            // the same order surfaces were painted so mouse routing follows
            // final interaction/paint order.
            let hit_area = self
                .native_states
                .state_any(surface.source.as_str())
                .map(|state| {
                    self.elements
                        .surface_hit_area(&surface.type_name, &surface.name, state)
                })
                .transpose()?
                .flatten();
            if let Some(hit_area) = hit_area.filter(|area| area.width > 0 && area.height > 0) {
                let resolved_node = self.resolved.by_id(surface.source.as_str());
                self.mouse.append_surface_hit(MouseHit {
                    id: surface.source.clone(),
                    type_name: Some(surface.type_name.clone()),
                    path: resolved_node
                        .map(|node| node.placement_path.clone())
                        .unwrap_or_default(),
                    area: MouseArea::from_rect(hit_area),
                    layer: Some(surface.layer.clone()),
                    surface: Some(surface.name.clone()),
                    paint_order: 0,
                    enabled: resolved_node
                        .map(|node| node.effective_enabled)
                        .unwrap_or(true),
                    focusable: self.focus.is_focus_candidate(&surface.source),
                    z: self
                        .layers
                        .get(surface.layer.as_str())
                        .map(|layer| layer.order)
                        .unwrap_or(usize::MAX),
                    depth: 0,
                });
            }
        }
        Ok(())
    }

    fn surface_source_accepts_input(&self, source: &super::ids::NodeId) -> bool {
        // Native popup state may stay active while the source widget is
        // disabled; drawing remains valid, event delivery does not.
        self.resolved
            .by_id(source.as_str())
            .is_some_and(|node| node.effective_visible && node.effective_enabled)
    }

    fn apply_active_surface_raw(&mut self, raw: &RawEvent) -> Result<Option<EventRoute>> {
        let Some(event) = raw.original.as_ref() else {
            return Ok(None);
        };
        let schema = self.resolved_schema()?;
        let initially_active: BTreeSet<_> = self
            .active_surfaces(&schema)?
            .into_iter()
            .filter(|surface| self.layers.is_visible(surface.layer.as_str()))
            .map(|surface| (surface.key(), surface.activation_order as u64))
            .collect();
        let mut visited = BTreeSet::new();
        loop {
            // Recompute routing after each non-consuming upstream outcome:
            // previous handlers can change the resolved tree and destination
            // layer, leaving the initial surface vector stale.
            let schema = self.resolved_schema()?;
            let live = self.active_surfaces(&schema)?;
            let Some(surface) =
                next_live_surface_for_raw(live, &initially_active, &visited, &self.layers)
            else {
                break;
            };
            visited.insert(surface.key());
            // A disabled source remains paintable, but must not receive raw
            // input through its secondary surface (including outside clicks).
            if !self.surface_source_accepts_input(&surface.source) {
                continue;
            }
            let focused = self.focus.current().is_some_and(|id| id == &surface.source);
            let before_value = self.registered_value(surface.source.as_str())?;
            let Some(state) = self.native_states.state_any_mut(surface.source.as_str()) else {
                continue;
            };
            // An earlier (non-consuming) surface may have closed this one.
            // Do not dispatch against a stale activation snapshot.
            if !self
                .elements
                .surface_active(&surface.type_name, &surface.name, &*state)?
                .unwrap_or(false)
            {
                continue;
            }
            let Some(result) = self.elements.handle_surface_event(
                &surface.type_name,
                &surface.name,
                state,
                focused,
                event,
            )?
            else {
                continue;
            };
            let consumed = result.outcome.consumed();
            // Even a non-consuming upstream outcome can change native state,
            // bindings or named events. Apply that outcome before considering
            // lower surfaces or the ordinary widget. A consumed event must
            // stay consumed if projection or rebuilding reports an error.
            match self.apply_registered_event_result(&surface.source, result, before_value) {
                Ok(true) => {
                    if let Err(error) = self.rebuild() {
                        self.record_runtime_error(format!(
                            "surface structure refresh failed: {error}"
                        ));
                        // A broken intermediate tree cannot safely receive
                        // this input on another surface or the main widget.
                        return Err(error);
                    }
                }
                Ok(false) => {}
                Err(error) => {
                    self.record_runtime_error(format!("surface state projection failed: {error}"));
                    // After a native state change with uncertain projection,
                    // fail closed rather than delivering the raw input below.
                    return Err(error);
                }
            }
            if !consumed {
                continue;
            }
            let mut payload = raw.payload.clone();
            if let Some(fields) = payload.as_object_mut() {
                fields.insert("surface".to_string(), Value::String(surface.name.clone()));
            }
            return Ok(Some(EventRoute {
                target: Some(surface.source),
                layer: Some(surface.layer),
                handled_by_runtime: true,
                phase: super::event::EventPhase::Raw,
                name: Some(raw.name.clone()),
                payload,
            }));
        }
        Ok(None)
    }
}

#[cfg(test)]
mod split_raw_capture_tests {
    use super::*;
    use serde_json::json;

    fn captured_key(name: &str) -> RuntimeEvent {
        RuntimeEvent::Raw(RawEvent {
            name: name.to_string(),
            target: None,
            payload: Value::Null,
            injected: false,
            original: None,
            capture_done: true,
            default_done: true,
        })
    }

    #[test]
    fn split_capture_controls_survive_interleaved_event_but_do_not_leak() {
        let mut runtime = RuntimeCore::new(json!({
            "state": {"data": {}},
            "on": {
                "key:a": [
                    {"action":"event.prevent_default"},
                    {"action":"event.stop_propagation"}
                ]
            }
        }))
        .unwrap();

        let actions = runtime.actions.clone();
        actions.dispatch_global_event(&mut runtime, "key:a", Value::Null);
        runtime.queue_event(RuntimeEvent::named("unrelated", None, Value::Null));
        runtime.dispatch_event(captured_key("key:a"));
        assert!(runtime.event_default_prevented());
        assert!(runtime.event_propagation_stopped());

        // A later capture_done must not inherit controls from the first turn.
        runtime.dispatch_event(captured_key("key:a"));
        assert!(!runtime.event_default_prevented());
        assert!(!runtime.event_propagation_stopped());
    }

    #[test]
    fn split_capture_control_does_not_apply_to_a_different_raw_event() {
        let mut runtime = RuntimeCore::new(json!({
            "state": {"data": {}},
            "on": {
                "key:a": {"action":"event.prevent_default"}
            }
        }))
        .unwrap();
        let actions = runtime.actions.clone();
        actions.dispatch_global_event(&mut runtime, "key:a", Value::Null);
        runtime.dispatch_event(captured_key("key:b"));
        assert!(!runtime.event_default_prevented());
    }
}

#[cfg(test)]
mod phase19g_batch6_host_event_tests {
    use super::*;
    use serde_json::json;

    fn captured_key(name: &str, payload: Value) -> RuntimeEvent {
        RuntimeEvent::Raw(RawEvent {
            name: name.to_string(),
            target: None,
            payload,
            injected: false,
            original: None,
            capture_done: true,
            default_done: true,
        })
    }

    #[test]
    fn split_capture_matches_event_payload_as_well_as_name() {
        let mut runtime = RuntimeCore::new(json!({
            "state": {"data": {}},
            "on": {
                "key:a": {"action": "event.prevent_default"}
            }
        }))
        .unwrap();
        let actions = runtime.actions.clone();
        let payload = json!({"key": "a", "modifiers": ["shift"]});
        actions.dispatch_global_event(&mut runtime, "key:a", payload.clone());
        runtime.dispatch_event(captured_key("key:a", payload));
        assert!(runtime.event_default_prevented());
    }

    #[test]
    fn split_capture_from_same_named_event_cannot_apply_to_another_payload() {
        let mut runtime = RuntimeCore::new(json!({
            "state": {"data": {}},
            "on": {
                "key:a": [
                    {"action": "event.prevent_default"},
                    {"action": "event.stop_propagation"}
                ]
            }
        }))
        .unwrap();
        let actions = runtime.actions.clone();
        actions.dispatch_global_event(&mut runtime, "key:a", json!({"sequence": 1}));
        runtime.dispatch_event(captured_key("key:a", json!({"sequence": 2})));
        assert!(!runtime.event_default_prevented());
        assert!(!runtime.event_propagation_stopped());
    }

    #[test]
    fn injected_click_expands_to_upstream_down_up_and_one_nonreplayed_click() {
        let mut runtime = RuntimeCore::new(json!({"state":{"data":{}}})).unwrap();
        runtime.queue_event(RuntimeEvent::Raw(RawEvent {
            name: "mouse:click".to_string(),
            target: None,
            payload: json!({"column": 4, "row": 5, "button": "left"}),
            injected: true,
            original: None,
            capture_done: false,
            default_done: false,
        }));
        let names: Vec<_> = runtime
            .event_queue
            .iter()
            .map(|e| match e {
                RuntimeEvent::Raw(raw) => raw.name.as_str(),
                _ => "unexpected",
            })
            .collect();
        assert_eq!(names, ["mouse:down", "mouse:up", "mouse:click"]);
        let RuntimeEvent::Raw(click) = runtime.event_queue.back().unwrap() else {
            panic!("injected click must terminate with one raw click");
        };
        assert!(
            click.default_done,
            "the final click must not replay native input"
        );
        assert!(
            click.injected,
            "synthetic click must not synthesize a second click"
        );
    }
}

#[cfg(test)]
mod phase19g_batch8_surface_order_tests {
    use super::*;
    use serde_json::json;

    fn candidate(id: &str, occurrence: usize, activation: u64, manual: bool) -> ActiveSurface {
        ActiveSurface {
            source: super::super::ids::NodeId::from(id),
            type_name: "rwCombobox".to_string(),
            name: "popup".to_string(),
            layer: super::super::layers::LayerId::from("popup"),
            occurrence_order: occurrence,
            activation_order: activation.try_into().unwrap(),
            manual,
            capture: false,
        }
    }

    fn activation_layer() -> LayerStack {
        LayerStack::from_schema(&json!({
            "layers": [{"id": "popup", "root": false, "surface_order": "activation"}]
        }))
    }

    #[test]
    fn manual_and_automatic_surface_order_is_consistently_occurrence_based() {
        // The previous pair-dependent comparator produced a cycle here:
        // A < B (occurrence), B < C (occurrence), C < A (activation).
        let mut surfaces = vec![
            candidate("a", 0, 2, false),
            candidate("b", 1, 3, true),
            candidate("c", 2, 1, false),
        ];
        sort_active_surface_candidates(&mut surfaces, &activation_layer());
        assert_eq!(
            surfaces
                .iter()
                .map(|s| s.source.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b", "c"]
        );
    }

    #[test]
    fn automatically_routed_surfaces_keep_activation_order_without_manual_refs() {
        let mut surfaces = vec![
            candidate("a", 0, 3, false),
            candidate("b", 1, 1, false),
            candidate("c", 2, 2, false),
        ];
        sort_active_surface_candidates(&mut surfaces, &activation_layer());
        assert_eq!(
            surfaces
                .iter()
                .map(|s| s.source.as_str())
                .collect::<Vec<_>>(),
            vec!["b", "c", "a"]
        );
    }
}

#[cfg(test)]
mod phase19g_batch9_surface_input_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn disabled_source_never_receives_secondary_surface_raw_input() {
        let runtime = RuntimeCore::new(json!({
            "layers": [{"id": "body", "root": "source"}],
            "nodes": {"source": {"type": "rFill", "enabled": false}}
        }))
        .unwrap();
        let source = super::super::ids::NodeId::from("source");
        assert!(!runtime.surface_source_accepts_input(&source));
    }

    #[test]
    fn enabled_source_is_eligible_for_secondary_surface_input() {
        let runtime = RuntimeCore::new(json!({
            "layers": [{"id": "body", "root": "source"}],
            "nodes": {"source": {"type": "rFill", "enabled": true}}
        }))
        .unwrap();
        let source = super::super::ids::NodeId::from("source");
        assert!(runtime.surface_source_accepts_input(&source));
    }
}

#[cfg(test)]
mod phase19g_batch10_click_provenance_tests {
    use super::*;
    use serde_json::json;

    fn runtime() -> RuntimeCore {
        RuntimeCore::new(json!({"state": {"data": {}}})).unwrap()
    }

    fn mouse_event(name: &str, column: u16, row: u16) -> RawEvent {
        RawEvent {
            name: name.to_string(),
            target: None,
            payload: json!({"button":"left","column":column,"row":row}),
            injected: false,
            original: None,
            capture_done: false,
            default_done: false,
        }
    }

    fn route(
        name: &str,
        target: Option<&str>,
        layer: Option<&str>,
        surface: Option<&str>,
        outside: bool,
    ) -> EventRoute {
        EventRoute {
            target: target.map(super::super::ids::NodeId::from),
            layer: layer.map(super::super::layers::LayerId::from),
            handled_by_runtime: surface.is_some(),
            phase: super::super::event::EventPhase::Raw,
            name: Some(name.to_string()),
            payload: json!({"outside": outside, "surface": surface}),
        }
    }

    fn register_surface_hit(runtime: &mut RuntimeCore, surface: &str) {
        runtime.mouse.hits.push(MouseHit {
            id: super::super::ids::NodeId::from("choice"),
            type_name: None,
            path: String::new(),
            area: MouseArea {
                x: 10,
                y: 10,
                width: 10,
                height: 5,
            },
            layer: Some(super::super::layers::LayerId::from("popup")),
            surface: Some(surface.to_string()),
            paint_order: 0,
            enabled: true,
            focusable: true,
            z: 1,
            depth: 0,
        });
    }

    #[test]
    fn main_widget_to_popup_with_same_logical_id_is_not_a_click() {
        let mut runtime = runtime();
        register_surface_hit(&mut runtime, "popup");
        runtime.update_click_provenance(
            &mouse_event("mouse:down", 2, 2),
            &[route(
                "mouse:down",
                Some("choice"),
                Some("body"),
                None,
                false,
            )],
        );
        runtime.update_click_provenance(
            &mouse_event("mouse:up", 12, 12),
            &[route(
                "mouse:up",
                Some("choice"),
                Some("popup"),
                Some("popup"),
                false,
            )],
        );
        assert!(runtime.event_queue.is_empty());
    }

    #[test]
    fn popup_outside_click_consumed_for_dismissal_never_synthesizes_click() {
        let mut runtime = runtime();
        register_surface_hit(&mut runtime, "popup");
        for name in ["mouse:down", "mouse:up"] {
            runtime.update_click_provenance(
                &mouse_event(name, 2, 2),
                &[route(
                    name,
                    Some("choice"),
                    Some("popup"),
                    Some("popup"),
                    false,
                )],
            );
        }
        assert!(runtime.event_queue.is_empty());
    }

    #[test]
    fn popup_hit_down_and_up_emits_exactly_one_click() {
        let mut runtime = runtime();
        register_surface_hit(&mut runtime, "popup");
        for name in ["mouse:down", "mouse:up"] {
            runtime.update_click_provenance(
                &mouse_event(name, 12, 12),
                &[route(
                    name,
                    Some("choice"),
                    Some("popup"),
                    Some("popup"),
                    false,
                )],
            );
        }
        assert_eq!(runtime.event_queue.len(), 1);
        let Some(RuntimeEvent::Raw(click)) = runtime.event_queue.front() else {
            panic!("expected one synthesized raw click");
        };
        assert_eq!(click.name, "mouse:click");
        assert!(click.default_done);
    }

    #[test]
    fn outside_release_does_not_match_focused_widget_fallback() {
        let mut runtime = runtime();
        runtime.update_click_provenance(
            &mouse_event("mouse:down", 2, 2),
            &[route(
                "mouse:down",
                Some("choice"),
                Some("body"),
                None,
                false,
            )],
        );
        runtime.update_click_provenance(
            &mouse_event("mouse:up", 40, 20),
            &[route("mouse:up", Some("choice"), Some("body"), None, true)],
        );
        assert!(runtime.event_queue.is_empty());
    }

    #[test]
    fn background_click_requires_matching_coordinates() {
        let mut runtime = runtime();
        runtime.update_click_provenance(
            &mouse_event("mouse:down", 2, 2),
            &[route("mouse:down", None, Some("body"), None, true)],
        );
        runtime.update_click_provenance(
            &mouse_event("mouse:up", 3, 2),
            &[route("mouse:up", None, Some("body"), None, true)],
        );
        assert!(runtime.event_queue.is_empty());
        runtime.update_click_provenance(
            &mouse_event("mouse:down", 2, 2),
            &[route("mouse:down", None, Some("body"), None, true)],
        );
        runtime.update_click_provenance(
            &mouse_event("mouse:up", 2, 2),
            &[route("mouse:up", None, Some("body"), None, true)],
        );
        assert_eq!(runtime.event_queue.len(), 1);
    }

    #[test]
    fn completed_popup_click_keeps_its_original_target_after_popup_closes() {
        let mut runtime = runtime();
        register_surface_hit(&mut runtime, "popup");
        for name in ["mouse:down", "mouse:up"] {
            runtime.update_click_provenance(
                &mouse_event(name, 12, 12),
                &[route(
                    name,
                    Some("choice"),
                    Some("popup"),
                    Some("popup"),
                    false,
                )],
            );
        }
        let Some(RuntimeEvent::Raw(click)) = runtime.event_queue.front() else {
            panic!("expected a completed physical click");
        };
        let routed = completed_physical_click_route(click).unwrap();
        assert_eq!(routed.target.as_ref().map(|id| id.as_str()), Some("choice"));
        assert_eq!(
            routed.layer.as_ref().map(|layer| layer.as_str()),
            Some("popup")
        );
        assert_eq!(routed.payload.get("surface"), Some(&json!("popup")));
    }

    #[test]
    fn queued_completed_click_dispatch_preserves_press_target() {
        let mut runtime = runtime();
        let mut click = mouse_event("mouse:click", 12, 12);
        click.default_done = true;
        click.target = Some(super::super::ids::NodeId::from("choice"));
        click.payload["layer"] = json!("popup");
        click.payload["surface"] = json!("popup");
        let routes = runtime.dispatch_event(RuntimeEvent::Raw(click));
        assert_eq!(routes.len(), 1);
        assert_eq!(
            routes[0].target.as_ref().map(|id| id.as_str()),
            Some("choice")
        );
        assert_eq!(
            routes[0].layer.as_ref().map(|layer| layer.as_str()),
            Some("popup")
        );
    }

    #[test]
    fn injected_final_click_continues_through_normal_mouse_routing() {
        let mut raw = mouse_event("mouse:click", 12, 12);
        raw.default_done = true;
        raw.injected = true;
        assert!(completed_physical_click_route(&raw).is_none());
        raw.injected = false;
        assert!(completed_physical_click_route(&raw).is_some());
    }

    #[test]
    fn popup_surface_change_during_one_gesture_cannot_complete_a_click() {
        let mut runtime = runtime();
        register_surface_hit(&mut runtime, "popup");
        register_surface_hit(&mut runtime, "tooltip");
        runtime.update_click_provenance(
            &mouse_event("mouse:down", 12, 12),
            &[route(
                "mouse:down",
                Some("choice"),
                Some("popup"),
                Some("popup"),
                false,
            )],
        );
        runtime.update_click_provenance(
            &mouse_event("mouse:up", 12, 12),
            &[route(
                "mouse:up",
                Some("choice"),
                Some("popup"),
                Some("tooltip"),
                false,
            )],
        );
        assert!(runtime.event_queue.is_empty());
    }
}

#[cfg(test)]
mod phase19g_batch10_manual_surface_tests {
    use super::*;
    use serde_json::json;

    fn layers() -> LayerStack {
        LayerStack::from_schema(&json!({
            "layers": [
                {"id":"body"},
                {"id":"popup", "root":false},
                {"id":"manual", "root":false}
            ]
        }))
    }

    #[test]
    fn hidden_destination_does_not_release_manual_surface_placement() {
        let mut layers = layers();
        layers.set_visible("manual", false);
        let sites = vec![(super::super::layers::LayerId::from("manual"), 6, false)];
        let selected = resolve_manual_surface_route("choice.popup", &sites, &layers).unwrap();
        assert!(matches!(
            selected,
            ManualSurfaceRoute::Placed(layer, 6) if layer.as_str() == "manual"
        ));
    }

    #[test]
    fn hidden_manual_ref_cannot_fall_back_to_automatic_popup_layer() {
        let layers = layers();
        let sites = vec![(super::super::layers::LayerId::from("manual"), 6, false)];
        let selected = resolve_manual_surface_route("choice.popup", &sites, &layers).unwrap();
        assert!(matches!(selected, ManualSurfaceRoute::Suppressed));
    }

    #[test]
    fn visible_manual_ref_wins_and_absent_ref_uses_automatic_routing() {
        let layers = layers();
        let sites = vec![(super::super::layers::LayerId::from("manual"), 6, true)];
        let selected = resolve_manual_surface_route("choice.popup", &sites, &layers).unwrap();
        assert!(matches!(
            selected,
            ManualSurfaceRoute::Placed(layer, 6) if layer.as_str() == "manual"
        ));
        assert!(matches!(
            resolve_manual_surface_route("choice.popup", &[], &layers).unwrap(),
            ManualSurfaceRoute::Automatic
        ));
    }

    #[test]
    fn visible_manual_ref_takes_priority_over_hidden_alternative() {
        let layers = layers();
        let sites = vec![
            (super::super::layers::LayerId::from("manual"), 6, false),
            (super::super::layers::LayerId::from("popup"), 8, true),
        ];
        let selected = resolve_manual_surface_route("choice.popup", &sites, &layers).unwrap();
        assert!(matches!(
            selected,
            ManualSurfaceRoute::Placed(layer, 8) if layer.as_str() == "popup"
        ));
    }

    #[test]
    fn duplicate_manual_refs_fail_instead_of_routing_ambiguously() {
        let layers = layers();
        let sites = vec![
            (super::super::layers::LayerId::from("manual"), 6, true),
            (super::super::layers::LayerId::from("popup"), 8, true),
        ];
        assert!(resolve_manual_surface_route("choice.popup", &sites, &layers).is_err());
    }
}

#[cfg(test)]
mod phase19g_batch11_surface_lifecycle_tests {
    use super::*;
    use serde_json::json;

    fn manual_layers() -> LayerStack {
        LayerStack::from_schema(&json!({
            "layers": [
                {"id":"popup", "root":false, "surface_order":"activation"},
                {"id":"manual", "root":false, "surface_order":"activation"}
            ]
        }))
    }

    #[test]
    fn hidden_manual_reference_preserves_native_popup_activation() {
        let layers = manual_layers();
        let hidden = vec![(super::super::layers::LayerId::from("manual"), 1, false)];
        assert!(matches!(
            resolve_manual_surface_route("choice.popup", &hidden, &layers).unwrap(),
            ManualSurfaceRoute::Suppressed
        ));
        let mut tracker = SurfaceRuntime::default();
        let still_open = vec!["choice.popup".to_string()];
        record_native_surface_activation(&mut tracker, &still_open);
        let first = tracker.activation("choice.popup");
        // There is no paint candidate while the ref is hidden, but native
        // active-state tracking must still see the popup as open.
        record_native_surface_activation(&mut tracker, &still_open);
        assert_eq!(tracker.activation("choice.popup"), first);
        let shown = vec![(super::super::layers::LayerId::from("manual"), 1, true)];
        assert!(matches!(
            resolve_manual_surface_route("choice.popup", &shown, &layers).unwrap(),
            ManualSurfaceRoute::Placed(_, 1)
        ));
        record_native_surface_activation(&mut tracker, &still_open);
        assert_eq!(tracker.activation("choice.popup"), first);
    }

    #[test]
    fn native_close_and_reopen_creates_new_activation() {
        let mut tracker = SurfaceRuntime::default();
        let open = vec!["choice.popup".to_string()];
        record_native_surface_activation(&mut tracker, &open);
        let before = tracker.activation("choice.popup");
        record_native_surface_activation(&mut tracker, &[]);
        record_native_surface_activation(&mut tracker, &open);
        assert!(tracker.activation("choice.popup") > before);
    }

    #[test]
    fn hidden_destination_layer_does_not_deactivate_native_popup() {
        let mut layers = manual_layers();
        let sites = vec![(super::super::layers::LayerId::from("manual"), 3, false)];
        let mut tracker = SurfaceRuntime::default();
        let active = vec!["choice.popup".to_string()];
        record_native_surface_activation(&mut tracker, &active);
        let initial = tracker.activation("choice.popup");
        layers.set_visible("manual", false);
        assert!(matches!(
            resolve_manual_surface_route("choice.popup", &sites, &layers).unwrap(),
            ManualSurfaceRoute::Placed(_, 3)
        ));
        record_native_surface_activation(&mut tracker, &active);
        layers.set_visible("manual", true);
        record_native_surface_activation(&mut tracker, &active);
        assert_eq!(tracker.activation("choice.popup"), initial);
    }
}

#[cfg(test)]
mod phase19g_batch12_live_surface_dispatch_tests {
    use super::*;
    use serde_json::json;

    fn layers() -> LayerStack {
        LayerStack::from_schema(&json!({
            "layers": [
                {"id": "body"},
                {"id": "popup", "root": false},
                {"id": "front", "root": false}
            ]
        }))
    }

    fn candidate(source: &str, layer: &str, order: usize) -> ActiveSurface {
        ActiveSurface {
            source: super::super::ids::NodeId::from(source),
            type_name: "rwCombobox".to_string(),
            name: "popup".to_string(),
            layer: super::super::layers::LayerId::from(layer),
            occurrence_order: order,
            activation_order: order.try_into().unwrap(),
            manual: false,
            capture: false,
        }
    }

    fn eligible(surfaces: &[ActiveSurface]) -> BTreeSet<(String, u64)> {
        surfaces
            .iter()
            .map(|surface| (surface.key(), surface.activation_order as u64))
            .collect()
    }

    #[test]
    fn nonconsuming_popup_reorders_remaining_input_using_live_destination() {
        let original = vec![candidate("a", "body", 0), candidate("b", "popup", 1)];
        let initial = eligible(&original);
        // After another upstream handler, a's surface is moved to the front
        // layer. The initial snapshot would still dispatch b first.
        let live = vec![candidate("b", "popup", 1), candidate("a", "front", 0)];
        let next = next_live_surface_for_raw(live, &initial, &BTreeSet::new(), &layers())
            .expect("one live surface must remain");
        assert_eq!(next.source.as_str(), "a");
        assert_eq!(next.layer.as_str(), "front");
    }

    #[test]
    fn closed_popup_is_not_dispatched_from_an_initial_snapshot() {
        let original = vec![candidate("a", "body", 0), candidate("b", "popup", 1)];
        let initial = eligible(&original);
        let live = vec![candidate("a", "body", 0)];
        let next = next_live_surface_for_raw(live, &initial, &BTreeSet::new(), &layers())
            .expect("the still-open popup must receive the event");
        assert_eq!(next.source.as_str(), "a");
    }

    #[test]
    fn freshly_opened_popup_cannot_receive_the_event_that_opened_it() {
        let original = vec![candidate("a", "body", 0)];
        let initial = eligible(&original);
        let live = vec![candidate("a", "body", 0), candidate("new", "front", 1)];
        let next = next_live_surface_for_raw(live, &initial, &BTreeSet::new(), &layers())
            .expect("the original surface still receives its one opportunity");
        assert_eq!(next.source.as_str(), "a");
    }

    #[test]
    fn reopened_popup_does_not_receive_the_event_from_its_prior_activation() {
        let original = vec![candidate("a", "body", 1)];
        let initial = eligible(&original);
        // Same logical source/surface, but a new native activation sequence.
        let reopened = vec![candidate("a", "body", 2)];
        assert!(
            next_live_surface_for_raw(reopened, &initial, &BTreeSet::new(), &layers(),).is_none()
        );
    }

    #[test]
    fn surface_is_only_dispatched_once_despite_reordering() {
        let a = candidate("a", "front", 0);
        let initial = eligible(&[a.clone()]);
        let visited = BTreeSet::from([a.key()]);
        assert!(next_live_surface_for_raw(vec![a], &initial, &visited, &layers()).is_none());
    }

    #[test]
    fn hidden_destination_cannot_become_a_live_raw_recipient() {
        let mut layers = layers();
        layers.set_visible("front", false);
        let a = candidate("a", "front", 0);
        let initial = eligible(&[a.clone()]);
        assert!(next_live_surface_for_raw(vec![a], &initial, &BTreeSet::new(), &layers).is_none());
    }

    #[test]
    fn native_routing_error_is_fail_closed_and_preserves_the_raw_event() {
        let raw = RawEvent {
            name: "mouse:down".to_string(),
            target: Some(super::super::ids::NodeId::from("old_target")),
            payload: json!({"column": 12, "row": 3}),
            injected: false,
            original: None,
            capture_done: false,
            default_done: false,
        };
        let route = fail_closed_raw_route(&raw);
        assert!(route.handled_by_runtime);
        assert!(route.target.is_none());
        assert_eq!(route.name.as_deref(), Some("mouse:down"));
        assert_eq!(route.payload, raw.payload);
    }

    #[test]
    fn upstream_named_event_queues_without_value_change_or_consumption() {
        let mut runtime = RuntimeCore::new(json!({"state": {"data": {}}})).unwrap();
        let target = super::super::ids::NodeId::from("source");
        let value = json!("unchanged");
        runtime.queue_registered_notifications(
            &target,
            Some(&value),
            Some(&value),
            [("close".to_string(), json!({"reason": "escape"}))],
        );
        assert_eq!(runtime.event_queue.len(), 1);
        assert!(format!("{:?}", runtime.event_queue.front().unwrap()).contains("close"));
    }

    #[test]
    fn value_change_precedes_other_named_upstream_outcomes() {
        let mut runtime = RuntimeCore::new(json!({"state": {"data": {}}})).unwrap();
        let target = super::super::ids::NodeId::from("source");
        let previous = json!("old");
        let current = json!("new");
        runtime.queue_registered_notifications(
            &target,
            Some(&previous),
            Some(&current),
            [("select".to_string(), json!({"index": 3}))],
        );
        let events: Vec<_> = runtime
            .event_queue
            .iter()
            .map(|event| format!("{event:?}"))
            .collect();
        assert_eq!(events.len(), 2);
        assert!(events[0].contains("change"));
        assert!(events[1].contains("select"));
    }
}

#[cfg(test)]
mod phase19g_batch13_injected_click_tests {
    use super::*;
    use serde_json::json;

    fn runtime() -> RuntimeCore {
        RuntimeCore::new(json!({"state": {"data": {}}})).unwrap()
    }

    fn raw(name: &str, column: u16, row: u16) -> RawEvent {
        RawEvent {
            name: name.to_string(),
            target: None,
            payload: json!({"column":column,"row":row,"button":"left"}),
            injected: true,
            original: None,
            capture_done: false,
            default_done: name == "mouse:click",
        }
    }

    fn route(name: &str, surface: Option<&str>) -> EventRoute {
        EventRoute {
            target: Some(super::super::ids::NodeId::from("choice")),
            layer: Some(super::super::layers::LayerId::from(if surface.is_some() {
                "popup"
            } else {
                "body"
            })),
            handled_by_runtime: surface.is_some(),
            phase: super::super::event::EventPhase::Raw,
            name: Some(name.to_string()),
            payload: json!({"surface": surface, "outside": false}),
        }
    }

    #[test]
    fn injected_down_up_records_one_recipient_without_queuing_an_extra_click() {
        let mut runtime = runtime();
        for name in ["mouse:down", "mouse:up"] {
            runtime.update_click_provenance(&raw(name, 12, 12), &[route(name, None)]);
        }
        assert!(runtime.event_queue.is_empty());
        let selected = runtime.injected_click_route.as_ref().unwrap();
        assert_eq!(
            selected.target.as_ref().map(|id| id.as_str()),
            Some("choice")
        );
        assert_eq!(selected.name.as_deref(), Some("mouse:click"));
        assert_eq!(selected.payload.get("kind"), Some(&json!("mouse:click")));
    }

    #[test]
    fn completed_injected_click_uses_press_recipient_after_popup_disappears() {
        let mut runtime = runtime();
        // The press and release actually hit the popup. The previous test
        // omitted this geometry, making both phases outside-click dismissals.
        runtime.mouse.hits.push(MouseHit {
            id: super::super::ids::NodeId::from("choice"),
            type_name: None,
            path: String::new(),
            area: MouseArea {
                x: 10,
                y: 10,
                width: 10,
                height: 5,
            },
            layer: Some(super::super::layers::LayerId::from("popup")),
            surface: Some("popup".to_string()),
            paint_order: 0,
            enabled: true,
            focusable: true,
            z: 1,
            depth: 0,
        });
        for name in ["mouse:down", "mouse:up"] {
            runtime.update_click_provenance(&raw(name, 12, 12), &[route(name, Some("popup"))]);
        }
        assert!(runtime.injected_click_route.is_some());
        runtime.mouse.hits.clear();
        // The popup is gone before the queued Click. Do not re-hit-test and
        // send it to a different widget at the same screen coordinates.
        let routes = runtime.dispatch_one_event(RuntimeEvent::Raw(raw("mouse:click", 12, 12)));
        assert_eq!(routes.len(), 1);
        assert!(!routes[0].handled_by_runtime);
        assert_eq!(
            routes[0].target.as_ref().map(|id| id.as_str()),
            Some("choice")
        );
        assert_eq!(
            routes[0].layer.as_ref().map(|id| id.as_str()),
            Some("popup")
        );
        assert_eq!(routes[0].payload.get("surface"), Some(&json!("popup")));
        assert!(runtime.injected_click_route.is_none());
    }

    #[test]
    fn injected_cross_surface_release_does_not_click_any_underlying_widget() {
        let mut runtime = runtime();
        runtime.update_click_provenance(
            &raw("mouse:down", 12, 12),
            &[route("mouse:down", Some("popup"))],
        );
        runtime.update_click_provenance(&raw("mouse:up", 12, 12), &[route("mouse:up", None)]);
        let routes = runtime.dispatch_one_event(RuntimeEvent::Raw(raw("mouse:click", 12, 12)));
        assert_eq!(routes.len(), 1);
        assert!(routes[0].handled_by_runtime);
        assert!(routes[0].target.is_none());
    }

    #[test]
    fn injected_outside_dismissal_cancels_queued_click() {
        let mut runtime = runtime();
        let mut outside = route("mouse:down", Some("popup"));
        // No popup hit geometry contains these coordinates: surface consumed
        // the outside input to dismiss itself, not to activate its contents.
        runtime.update_click_provenance(&raw("mouse:down", 2, 2), &[outside.clone()]);
        outside.name = Some("mouse:up".to_string());
        runtime.update_click_provenance(&raw("mouse:up", 2, 2), &[outside]);
        let routes = runtime.dispatch_one_event(RuntimeEvent::Raw(raw("mouse:click", 2, 2)));
        assert!(routes[0].handled_by_runtime);
        assert!(routes[0].target.is_none());
    }

    #[test]
    fn expanded_injected_click_marks_both_native_phases_as_injected() {
        let mut runtime = runtime();
        let mut click = raw("mouse:click", 4, 5);
        click.default_done = false;
        runtime.queue_event(RuntimeEvent::Raw(click));
        assert_eq!(runtime.event_queue.len(), 3);
        for event in &runtime.event_queue {
            let RuntimeEvent::Raw(raw) = event else {
                panic!("all phases must be raw")
            };
            assert!(raw.injected);
        }
    }
}
