use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{builders::advanced_table::AdvancedTableState, schema::resolve_value};

use super::{
    core::RuntimeCore,
    event::{EventPhase, EventRoute, InternalEvent, RuntimeEvent, is_reserved_raw_name},
    identity::OccurrenceHandle,
    ids::NodeId,
    resolved::ResolvedSchemaTree,
    state::{RuntimePath, RuntimeState},
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActionTarget {
    Node(NodeId),
    StatePath(String),
    Group(String),
    Occurrence(OccurrenceHandle),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionCall {
    pub name: String,
    pub target: Option<ActionTarget>,
    pub target_explicit: bool,
    pub path: Option<String>,
    pub args: Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ActionExecutionContext {
    pub self_id: Option<NodeId>,
    pub target: Option<ActionTarget>,
    #[serde(default)]
    pub data: Value,
    #[serde(default)]
    pub macro_args: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionContinuation {
    pub id: u64,
    pub actions: Vec<Value>,
    pub context: ActionExecutionContext,
    pub depth: usize,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PendingTimer {
    pub continuation_id: u64,
    pub delay_ms: u64,
}

pub type ActionHandler = fn(&mut RuntimeCore, &ActionCall) -> ActionOutcome;

#[derive(Debug, Clone, Copy)]
struct ActionRegistration {
    handler: ActionHandler,
    may_change_structure: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventBinding {
    pub target: Option<NodeId>,
    pub event: String,
    pub actions: Vec<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionOutcome {
    pub action: String,
    pub target: Option<ActionTarget>,
    pub changed: bool,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ActionRegistry {
    pub macros: BTreeMap<String, Vec<Value>>,
    pub bindings: Vec<EventBinding>,
    #[serde(skip, default)]
    handlers: BTreeMap<String, ActionRegistration>,
}

impl ActionRegistry {
    pub fn from_schema(schema: &Value) -> Self {
        let mut registry = Self::default();
        registry.install_core_handlers();
        collect_macros(schema, &mut registry);
        collect_event_bindings(schema, None, &mut registry.bindings);
        registry
    }

    /// Build event bindings from the active resolved tree. This keeps event
    /// dispatch aligned with the same Ref/breakpoint placement used by render,
    /// focus and mouse routing.
    pub fn from_resolved(schema: &Value, resolved: &ResolvedSchemaTree) -> Self {
        let mut registry = Self::default();
        registry.install_core_handlers();
        collect_macros(schema, &mut registry);
        collect_document_global_bindings(schema, &mut registry.bindings);

        for node in resolved.nodes() {
            if !node.structurally_active {
                continue;
            }
            let Some(obj) = resolved
                .source_value(schema, node.occurrence)
                .and_then(Value::as_object)
            else {
                continue;
            };

            let global = obj
                .get("global")
                .or_else(|| obj.get("global_events"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let local_target = if global { None } else { node.id.clone() };

            if let Some(on) = obj.get("on").and_then(Value::as_object) {
                if local_target.is_some() || global {
                    collect_on_object(on, local_target, &mut registry.bindings);
                }
            }
            if let Some(on) = obj
                .get("on_global")
                .or_else(|| obj.get("onGlobal"))
                .and_then(Value::as_object)
            {
                collect_on_object(on, None, &mut registry.bindings);
            }
        }

        registry
    }

    pub fn event_name(event: &RuntimeEvent) -> Option<String> {
        match event {
            RuntimeEvent::Raw(raw) => Some(raw.name.clone()),
            RuntimeEvent::Named(named) => Some(named.name.clone()),
            RuntimeEvent::Internal(_) => None,
        }
    }

    pub fn payload(event: &RuntimeEvent) -> Value {
        match event {
            RuntimeEvent::Raw(raw) => raw.payload.clone(),
            RuntimeEvent::Named(named) => named.payload.clone(),
            RuntimeEvent::Internal(_) => Value::Null,
        }
    }

    pub fn register_handler(
        &mut self,
        name: impl Into<String>,
        handler: ActionHandler,
    ) -> Option<ActionHandler> {
        self.register_handler_with_structure(name, handler, true)
    }

    pub fn register_handler_with_structure(
        &mut self,
        name: impl Into<String>,
        handler: ActionHandler,
        may_change_structure: bool,
    ) -> Option<ActionHandler> {
        self.handlers
            .insert(
                name.into(),
                ActionRegistration {
                    handler,
                    may_change_structure,
                },
            )
            .map(|registration| registration.handler)
    }

    pub fn has_handler(&self, name: &str) -> bool {
        self.handlers.contains_key(name)
    }

    /// Rebuild schema-derived macros/bindings while preserving dynamically
    /// registered Rust handlers (including deliberate overrides of core names).
    /// Runtime structural rebuilds must not erase plugin/application actions.
    pub fn refresh_from_resolved(&self, schema: &Value, resolved: &ResolvedSchemaTree) -> Self {
        let mut next = Self::from_resolved(schema, resolved);
        for (name, registration) in &self.handlers {
            next.handlers.insert(name.clone(), *registration);
        }
        next
    }

    fn install_core_handlers(&mut self) {
        for (name, handler, may_change_structure) in core_action_handlers() {
            self.handlers.insert(
                name.to_string(),
                ActionRegistration {
                    handler,
                    may_change_structure,
                },
            );
        }
    }

    pub fn dispatch_global_event(
        &self,
        runtime: &mut RuntimeCore,
        event: &str,
        payload: Value,
    ) -> Vec<ActionOutcome> {
        let split_capture = runtime.begin_external_raw_capture(event);
        let context = ActionExecutionContext {
            data: payload.clone(),
            ..Default::default()
        };
        let mut outcomes = Vec::new();
        // A handler can rebuild the active tree. Take the candidate order at
        // capture time, but do not execute bindings removed by that rebuild.
        let candidates: Vec<_> = self
            .bindings
            .iter()
            .filter(|binding| binding.is_global_match(event))
            .cloned()
            .collect();
        for binding in candidates {
            if runtime.quit_requested || runtime.event_propagation_stopped() {
                break;
            }
            if !runtime.actions.bindings.contains(&binding) {
                continue;
            }
            let active_actions = runtime.actions.clone();
            outcomes.extend(active_actions.execute_sequence(
                runtime,
                &binding.actions,
                &context,
                0,
            ));
        }
        if split_capture {
            runtime.finish_external_raw_capture(event, payload);
        }
        outcomes
    }

    pub fn dispatch_routes(
        &self,
        runtime: &mut RuntimeCore,
        routes: &[EventRoute],
    ) -> Vec<ActionOutcome> {
        let mut outcomes = Vec::new();
        for route in routes {
            if runtime.quit_requested {
                break;
            }
            if let Some(name) = &route.name {
                // A preceding route or default outcome may have rebuilt the
                // structure. Use the currently registered event bindings.
                let current_actions = runtime.actions.clone();
                match route.phase {
                    EventPhase::Raw => {
                        // Raw global capture has already run before default handling.
                        if route.target.is_some() && !runtime.event_propagation_stopped() {
                            outcomes.extend(current_actions.dispatch_event_name(
                                runtime,
                                route.target.as_ref(),
                                name,
                                route.payload.clone(),
                                false,
                            ));
                        }
                    }
                    EventPhase::Named => {
                        outcomes.extend(current_actions.dispatch_event_name(
                            runtime,
                            route.target.as_ref(),
                            name,
                            route.payload.clone(),
                            true,
                        ));
                    }
                }
            }
        }
        outcomes
    }

    pub fn dispatch_event_name(
        &self,
        runtime: &mut RuntimeCore,
        target: Option<&NodeId>,
        event: &str,
        payload: Value,
        include_global: bool,
    ) -> Vec<ActionOutcome> {
        let mut outcomes = Vec::new();
        if let Some(target) = target {
            let mut chain =
                Vec::with_capacity(1 + runtime.resolved.ancestor_ids(target.as_str()).len());
            chain.push(target.clone());
            chain.extend(runtime.resolved.ancestor_ids(target.as_str()));
            for current in chain {
                if runtime.quit_requested || runtime.event_propagation_stopped() {
                    break;
                }
                // The route's original target (or an ancestor) may no longer
                // exist after a state action. Never bubble through detached
                // ancestors or run stale handlers in the old active branch.
                if !runtime.resolved.contains_id(target.as_str()) {
                    break;
                }
                if current != *target
                    && !runtime
                        .resolved
                        .ancestor_ids(target.as_str())
                        .contains(&current)
                {
                    continue;
                }
                let context = ActionExecutionContext {
                    self_id: Some(current.clone()),
                    target: Some(ActionTarget::Node(current.clone())),
                    data: payload.clone(),
                    macro_args: Value::Null,
                };
                let candidates: Vec<_> = self
                    .bindings
                    .iter()
                    .filter(|binding| binding.matches_exact(&current, event))
                    .cloned()
                    .collect();
                for binding in candidates {
                    if runtime.quit_requested || runtime.event_propagation_stopped() {
                        break;
                    }
                    if !runtime.actions.bindings.contains(&binding) {
                        continue;
                    }
                    let active_actions = runtime.actions.clone();
                    outcomes.extend(active_actions.execute_sequence(
                        runtime,
                        &binding.actions,
                        &context,
                        0,
                    ));
                }
            }
        }
        if include_global && !runtime.event_propagation_stopped() && !runtime.quit_requested {
            // Global bindings may also have been replaced by a local handler.
            let current_actions = runtime.actions.clone();
            outcomes.extend(current_actions.dispatch_global_event(runtime, event, payload));
        }
        outcomes
    }

    pub fn execute_value(
        &self,
        runtime: &mut RuntimeCore,
        value: &Value,
        payload: &Value,
        depth: usize,
    ) -> Vec<ActionOutcome> {
        let context = ActionExecutionContext {
            data: payload.clone(),
            ..Default::default()
        };
        self.execute_sequence(runtime, std::slice::from_ref(value), &context, depth)
    }

    pub fn execute_sequence(
        &self,
        runtime: &mut RuntimeCore,
        actions: &[Value],
        context: &ActionExecutionContext,
        depth: usize,
    ) -> Vec<ActionOutcome> {
        let mut outcomes = Vec::new();
        let mut index = 0usize;
        while index < actions.len() {
            // `quit` and `return` are terminal actions, including inside
            // macros and resumable action sequences.
            if runtime.quit_requested {
                break;
            }
            let expanded = substitute_context(&actions[index], context);
            if action_name(&expanded) == Some("delay") {
                let ms = action_delay_ms(runtime, &expanded);
                let mut remaining = actions[index + 1..].to_vec();
                if let Some(extra) = expanded
                    .as_object()
                    .and_then(|o| o.get("actions").or_else(|| o.get("then")))
                {
                    if let Some(items) = extra.as_array() {
                        remaining.splice(0..0, items.clone());
                    } else {
                        remaining.insert(0, extra.clone());
                    }
                }
                let id = runtime.store_action_continuation(remaining, context.clone(), depth);
                runtime.request_continuation_timer(id, ms);
                let outcome = ActionOutcome::ok(
                    "delay",
                    None,
                    false,
                    Some(format!("scheduled continuation {id} in {ms}ms")),
                );
                record_action_outcome(runtime, &outcome);
                outcomes.push(outcome);
                break;
            }
            let previous_waiting = runtime.os_work.waiting();
            let results = self.execute_value_with_context(runtime, &actions[index], context, depth);
            let failed_os_call = results.iter().any(|outcome| outcome.action == "error")
                && (crate::schema::os_functions::contains_io(&expanded)
                    || expanded
                        .as_object()
                        .is_some_and(|o| o.contains_key("$job.wait")));
            outcomes.extend(results);
            if let Some((id, _)) = runtime
                .os_work
                .waiting()
                .filter(|signal| Some(*signal) != previous_waiting)
            {
                runtime
                    .os_work
                    .append_frame(id, &actions[index + 1..], context, depth);
                break;
            }
            if failed_os_call {
                break;
            }
            index += 1;
        }
        outcomes
    }

    pub fn execute_value_with_context(
        &self,
        runtime: &mut RuntimeCore,
        value: &Value,
        context: &ActionExecutionContext,
        depth: usize,
    ) -> Vec<ActionOutcome> {
        if depth > runtime.action_macro_depth {
            return vec![logged_action_error(
                runtime,
                "macro expansion depth exceeded",
            )];
        }
        let expanded = substitute_context(value, context);
        if let Some(fields) = expanded.as_object().filter(|fields| fields.len() == 1) {
            if let Some((name, arg)) = fields.iter().next() {
                if matches!(name.as_str(), "$if" | "$?" | "$!if" | "$switch") {
                    let snapshot = runtime.state.snapshot();
                    let selected = if name == "$switch" {
                        crate::schema::expression::select_switch_branch(arg, |condition| {
                            resolve_value(condition, &snapshot)
                        })
                    } else {
                        (|| -> anyhow::Result<Option<&Value>> {
                            let parts = arg
                                .as_array()
                                .filter(|parts| (2..=3).contains(&parts.len()))
                                .ok_or_else(|| anyhow::anyhow!(
                                    "conditional action requires condition, true branch and optional false branch"
                                ))?;
                            let condition =
                                truthy(&resolve_value(&parts[0], &snapshot)?) ^ (name == "$!if");
                            Ok(parts.get(if condition { 1 } else { 2 }))
                        })()
                    };
                    let branch = match selected {
                        Ok(Some(branch)) if !branch.is_null() => branch,
                        Ok(_) => return Vec::new(),
                        Err(error) => return vec![logged_action_error(runtime, error.to_string())],
                    };
                    return self.execute_sequence(
                        runtime,
                        branch
                            .as_array()
                            .map(Vec::as_slice)
                            .unwrap_or_else(|| std::slice::from_ref(branch)),
                        context,
                        depth + 1,
                    );
                }
                if name == "$set" && arg.is_object() {
                    return execute_batch_set(runtime, arg.as_object().expect("checked object"));
                }
                if crate::schema::os_functions::is_function(name) {
                    let outcome = match runtime.schedule_os_function(name, arg) {
                        Ok(id) => ActionOutcome::ok(
                            name,
                            None,
                            true,
                            Some(format!("scheduled OS job {id}")),
                        ),
                        Err(error) => ActionOutcome::error(error),
                    };
                    record_action_outcome(runtime, &outcome);
                    return vec![outcome];
                }
                if matches!(name.as_str(), "$job.cancel" | "$job.wait") {
                    let job = resolved_arg(runtime, Some(arg.get("job").unwrap_or(arg)));
                    let Some(job) = job.as_str() else {
                        return vec![logged_action_error(runtime, "job action requires a job ID")];
                    };
                    let outcome = if name == "$job.wait" {
                        match runtime.wait_for_os_job(job) {
                            Ok(()) => ActionOutcome::ok(name, None, false, None),
                            Err(error) => ActionOutcome::error(error),
                        }
                    } else {
                        let result = runtime.cancel_os_job(job);
                        if let Some(path) = arg.get("result").and_then(Value::as_str) {
                            if let Err(error) = runtime.state.set_from_schema(path, result.clone())
                            {
                                return vec![logged_action_error(runtime, error)];
                            }
                        }
                        if result["ok"] == true {
                            ActionOutcome::ok(name, None, true, None)
                        } else {
                            ActionOutcome::error(result["errors"].to_string())
                        }
                    };
                    record_action_outcome(runtime, &outcome);
                    return vec![outcome];
                }
            }
        }
        let expanded = match compact_action(&expanded) {
            Ok(Some(canonical)) => canonical,
            Ok(None) => expanded,
            Err(error) => return vec![logged_action_error(runtime, error)],
        };
        let expanded = resolve_dynamic_action_target(runtime, &expanded);
        let Ok(mut call) = ActionCall::from_value(&expanded) else {
            return vec![logged_action_error(runtime, "invalid action call")];
        };
        if !call.target_explicit {
            call.target = context
                .target
                .clone()
                .or_else(|| context.self_id.clone().map(ActionTarget::Node));
        }
        if let Some(macro_body) = self.macros.get(&call.name) {
            let mut macro_context = context.clone();
            macro_context.target = call.target.clone();
            macro_context.macro_args = call.macro_args();
            return self.execute_sequence(runtime, macro_body, &macro_context, depth + 1);
        }
        if call.name == "set" {
            if let Some(value) = call
                .args
                .get("value")
                .filter(|value| crate::schema::os_functions::contains_io(value))
            {
                let Some(path) = state_path(runtime, &call) else {
                    return vec![logged_action_error(
                        runtime,
                        "set requires path or state target",
                    )];
                };
                let job = call
                    .args
                    .get("job")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let outcome = match runtime.schedule_os_set(path, value.clone(), job) {
                    Ok(id) => ActionOutcome::ok(
                        "set",
                        call.target.clone(),
                        true,
                        Some(format!("scheduled OS expression {id}")),
                    ),
                    Err(error) => ActionOutcome::error(error),
                };
                record_action_outcome(runtime, &outcome);
                return vec![outcome];
            }
        }
        if crate::schema::os_functions::contains_io(&call.args) {
            return vec![logged_action_error(
                runtime,
                "I/O expressions must be evaluated by set.value, a standalone function action, or an explicitly triggered property",
            )];
        }
        let Some(registration) = self.handlers.get(&call.name).copied() else {
            return vec![logged_action_error(
                runtime,
                format!("unknown action `{}`", call.name),
            )];
        };
        let handler = registration.handler;
        if let Some(ActionTarget::Group(group)) = &call.target {
            let group_schema =
                crate::schema::resolve_schema_value(&runtime.schema, &runtime.state.snapshot())
                    .unwrap_or_else(|_| runtime.schema.clone());
            let members = runtime.resolved.group_members(&group_schema, group);
            let mut outcomes = Vec::with_capacity(members.len());
            for (occurrence, id) in members {
                if runtime.quit_requested {
                    break;
                }
                let mut member_call = call.clone();
                member_call.target = Some(
                    id.map(ActionTarget::Node)
                        .unwrap_or(ActionTarget::Occurrence(occurrence)),
                );
                let outcome = handler(runtime, &member_call);
                record_action_outcome(runtime, &outcome);
                outcomes.push(outcome);
            }
            if registration.may_change_structure && outcomes.iter().any(|outcome| outcome.changed) {
                if let Err(error) = runtime.rebuild() {
                    outcomes.push(logged_action_error(
                        runtime,
                        format!("runtime structure refresh failed: {error}"),
                    ));
                }
            }
            return outcomes;
        }
        let outcome = handler(runtime, &call);
        record_action_outcome(runtime, &outcome);
        if registration.may_change_structure && outcome.changed {
            if let Err(error) = runtime.rebuild() {
                return vec![
                    outcome,
                    logged_action_error(
                        runtime,
                        format!("runtime structure refresh failed: {error}"),
                    ),
                ];
            }
        }
        vec![outcome]
    }
}

impl EventBinding {
    fn matches_exact(&self, target: &NodeId, event: &str) -> bool {
        self.event == event && self.target.as_ref() == Some(target)
    }

    fn is_global_match(&self, event: &str) -> bool {
        self.event == event && self.target.is_none()
    }
}

impl ActionCall {
    pub fn from_value(value: &Value) -> Result<Self, ()> {
        if let Some(name) = value.as_str() {
            return Ok(Self {
                name: name.to_string(),
                target: None,
                target_explicit: false,
                path: None,
                args: Value::Object(Map::new()),
            });
        }
        let obj = value.as_object().ok_or(())?;
        let name = obj
            .get("action")
            .and_then(Value::as_str)
            .ok_or(())?
            .to_string();
        let target_explicit = obj.contains_key("target");
        let target = obj.get("target").and_then(parse_target_value);
        let path = obj.get("path").and_then(Value::as_str).map(str::to_string);
        let mut args = Map::new();
        for (key, value) in obj {
            if !matches!(key.as_str(), "action" | "target") {
                args.insert(key.clone(), value.clone());
            }
        }
        Ok(Self {
            name,
            target,
            target_explicit,
            path,
            args: Value::Object(args),
        })
    }

    fn macro_args(&self) -> Value {
        let mut obj = self.args.as_object().cloned().unwrap_or_default();
        if let Some(target) = &self.target {
            obj.insert("target".to_string(), target_to_value(target));
        }
        if let Some(path) = &self.path {
            obj.insert("path".to_string(), Value::String(path.clone()));
        }
        Value::Object(obj)
    }
}

impl ActionOutcome {
    fn ok(
        action: &str,
        target: Option<ActionTarget>,
        changed: bool,
        message: Option<String>,
    ) -> Self {
        Self {
            action: action.to_string(),
            target,
            changed,
            message,
        }
    }

    fn error(message: impl Into<String>) -> Self {
        Self {
            action: "error".to_string(),
            target: None,
            changed: false,
            message: Some(message.into()),
        }
    }
}

fn record_action_outcome(runtime: &RuntimeCore, outcome: &ActionOutcome) {
    if let Some(message) = outcome.message.as_deref() {
        let level = if outcome.action == "error" {
            "error"
        } else if message.starts_with("warning:") {
            "warning"
        } else {
            "info"
        };
        runtime.log_message(level, message);
    }
}

fn logged_action_error(runtime: &RuntimeCore, message: impl Into<String>) -> ActionOutcome {
    let outcome = ActionOutcome::error(message);
    record_action_outcome(runtime, &outcome);
    outcome
}

fn core_action_handlers() -> Vec<(&'static str, ActionHandler, bool)> {
    vec![
        ("log", log_action, false),
        ("set", set_value, true),
        ("unset", unset_value, true),
        ("toggle", toggle_value, true),
        ("prop.set", prop_set, false),
        ("prop.unset", prop_unset, false),
        ("props.patch", props_patch, false),
        ("array.push", array_push, true),
        ("array.pop", array_pop, true),
        ("array.insert", array_insert, true),
        ("array.remove", array_remove, true),
        ("math.plus", math_plus, true),
        ("math.minus", math_minus, true),
        ("math.multiply", math_multiply, true),
        ("math.divide", math_divide, true),
        ("emit", emit, false),
        ("focus", focus_normal, false),
        ("force_focus", focus_force, false),
        ("blur", blur, false),
        ("focus_next", focus_next, false),
        ("focus_prev", focus_prev, false),
        ("focus_group_next", focus_group_next, false),
        ("focus_group_prev", focus_group_prev, false),
        ("layer.show", layer_show, true),
        ("layer.hide", layer_hide, true),
        ("layer.toggle", layer_toggle, true),
        ("quit", quit_action, false),
        ("set_return", set_return_action, false),
        ("return", return_action, false),
        ("event.prevent_default", prevent_default_action, false),
        ("event.stop_propagation", stop_propagation_action, false),
        ("file.output", file_output, false),
        ("file.append", file_append, false),
        ("process.spawn", process_spawn, false),
        ("delay", delay_direct, false),
        (
            "table.selection.select_all",
            table_selection_select_all,
            true,
        ),
        ("table.selection.clear", table_selection_clear, true),
        (
            "table.selection.select_visible",
            table_selection_select_visible,
            true,
        ),
        (
            "table.selection.invert_visible",
            table_selection_invert_visible,
            true,
        ),
        ("table.selection.range", table_selection_range, true),
        ("table.selection.invert", table_selection_invert, true),
        ("table.move", table_move, true),
        ("table.page", table_page, true),
        ("table.scroll", table_scroll, true),
        (
            "table.selection.toggle_row",
            table_selection_toggle_row,
            true,
        ),
    ]
}

fn advanced_table_target_id(call: &ActionCall) -> Result<String, String> {
    match call.target.as_ref() {
        Some(ActionTarget::Node(id)) => Ok(id.as_str().to_string()),
        _ => Err("table action requires an element target".to_string()),
    }
}

fn with_advanced_table_state(
    runtime: &mut RuntimeCore,
    call: &ActionCall,
    action: &str,
    mutate: impl FnOnce(&mut AdvancedTableState) -> bool,
) -> ActionOutcome {
    let id = match advanced_table_target_id(call) {
        Ok(id) => id,
        Err(err) => return ActionOutcome::error(err),
    };
    let changed = {
        let Some(state) = runtime.native_states.get_mut::<AdvancedTableState>(&id) else {
            return ActionOutcome::error(format!(
                "{action} target `{id}` is not an active yAdvancedTable native state"
            ));
        };
        mutate(state)
    };
    let projected = runtime.sync_registered_projection(&id).unwrap_or(false);
    ActionOutcome::ok(action, call.target.clone(), changed || projected, None)
}

fn signed_arg(runtime: &RuntimeCore, call: &ActionCall, default: isize) -> isize {
    resolved_arg(
        runtime,
        call.args
            .get("delta")
            .or_else(|| call.args.get("amount"))
            .or_else(|| call.args.get("value")),
    )
    .as_i64()
    .map(|v| v as isize)
    .unwrap_or(default)
}

fn resolved_string_arg(runtime: &RuntimeCore, call: &ActionCall, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| call.args.get(*key))
        .map(|value| resolved_arg(runtime, Some(value)))
        .and_then(|value| value.as_str().map(str::to_string))
}

fn table_move(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let raw = signed_arg(runtime, call, 1);
    let delta = match resolved_string_arg(runtime, call, &["direction"]).as_deref() {
        Some("up" | "previous" | "prev") => -(raw.unsigned_abs() as isize),
        Some("down" | "next") => raw.unsigned_abs() as isize,
        _ => raw,
    };
    with_advanced_table_state(runtime, call, "table.move", |state| state.move_rows(delta))
}

fn table_page(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let raw = signed_arg(runtime, call, 1);
    let amount = raw.unsigned_abs() as isize;
    let delta = match resolved_string_arg(runtime, call, &["direction"]).as_deref() {
        Some("up" | "previous" | "prev") => -amount,
        Some("down" | "next") => amount,
        _ => raw,
    };
    with_advanced_table_state(runtime, call, "table.page", |state| state.page_rows(delta))
}

fn table_scroll(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let amount = resolved_arg(runtime, call.args.get("amount"))
        .as_i64()
        .unwrap_or(1)
        .unsigned_abs() as isize;
    let (mut dx, mut dy) = (
        resolved_arg(runtime, call.args.get("dx"))
            .as_i64()
            .unwrap_or(0) as isize,
        resolved_arg(runtime, call.args.get("dy"))
            .as_i64()
            .unwrap_or(0) as isize,
    );
    match resolved_string_arg(runtime, call, &["direction"]).as_deref() {
        Some("left") => dx = -amount,
        Some("right") => dx = amount,
        Some("up") => dy = -amount,
        Some("down") => dy = amount,
        _ => {}
    }
    let pan_table = resolved_string_arg(runtime, call, &["scope"]).as_deref() == Some("table");
    with_advanced_table_state(runtime, call, "table.scroll", |state| {
        if pan_table {
            state.scroll_table(dx, dy)
        } else {
            state.scroll(dx, dy)
        }
    })
}

fn table_selection_toggle_row(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let row = resolved_arg(
        runtime,
        call.args.get("row").or_else(|| call.args.get("index")),
    )
    .as_u64()
    .map(|v| v as usize);
    let advance = resolved_arg(runtime, call.args.get("advance"))
        .as_bool()
        .unwrap_or(false);
    with_advanced_table_state(runtime, call, "table.selection.toggle_row", |state| {
        let changed = state.toggle_row(row);
        if advance && changed {
            state.move_rows(1) || changed
        } else {
            changed
        }
    })
}

fn table_selection_select_all(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    with_advanced_table_state(runtime, call, "table.selection.select_all", |state| {
        state.select_all_rows()
    })
}

fn table_selection_select_visible(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    with_advanced_table_state(runtime, call, "table.selection.select_visible", |state| {
        state.select_visible_rows()
    })
}
fn table_selection_invert_visible(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    with_advanced_table_state(runtime, call, "table.selection.invert_visible", |state| {
        state.invert_visible_rows()
    })
}
fn table_selection_range(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    with_advanced_table_state(runtime, call, "table.selection.range", |state| {
        state.toggle_range()
    })
}

fn table_selection_clear(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    with_advanced_table_state(runtime, call, "table.selection.clear", |state| {
        state.clear_selected_rows()
    })
}

fn table_selection_invert(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    with_advanced_table_state(runtime, call, "table.selection.invert", |state| {
        state.invert_selected_rows()
    })
}

fn log_action(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let message = resolved_arg(runtime, call.args.get("message"));
    let Some(message) = message.as_str() else {
        return ActionOutcome::error("log requires a message string");
    };
    let level = match call.args.get("level") {
        Some(value) => resolved_arg(runtime, Some(value)),
        None => Value::String("info".to_string()),
    };
    let Some(level) = level.as_str() else {
        return ActionOutcome::error("log level must be info, warning, or error");
    };
    if !matches!(level, "info" | "warning" | "error") {
        return ActionOutcome::error("log level must be info, warning, or error");
    }
    runtime.log_message(level, message);
    ActionOutcome::ok("log", call.target.clone(), false, None)
}

/// Scalar shorthands take the same handler, permissions, macro and dynamic
/// target path as their canonical calls. Object $set is the atomic batch form.
fn compact_action(value: &Value) -> Result<Option<Value>, String> {
    let Some(fields) = value.as_object().filter(|fields| fields.len() == 1) else {
        return Ok(None);
    };
    let Some((name, arg)) = fields.iter().next() else {
        return Ok(None);
    };
    let valid_target = |target: &Value| target.is_string() || crate::schema::is_expression(target);
    match name.as_str() {
        "$set" => {
            let parts = arg
                .as_array()
                .filter(|parts| parts.len() == 2 && valid_target(&parts[0]))
                .ok_or_else(|| {
                    "$set requires [target, value] or an assignment object".to_owned()
                })?;
            Ok(Some(
                json!({"action":"set", "target":parts[0], "value":parts[1]}),
            ))
        }
        "$toggle" | "$focus" => {
            if !valid_target(arg) {
                return Err(format!("{name} requires a target string or expression"));
            }
            Ok(Some(json!({"action":&name[1..], "target":arg})))
        }
        _ => Ok(None),
    }
}

/// Resolve all values against one pre-batch snapshot, validate all writes,
/// then commit once. An overlapping destination would make the final state
/// order-dependent and is rejected. I/O requires the ordinary single set path.
fn execute_batch_set(
    runtime: &mut RuntimeCore,
    assignments: &Map<String, Value>,
) -> Vec<ActionOutcome> {
    let result = (|| -> Result<RuntimeState, String> {
        let snapshot = runtime.state.snapshot();
        let mut next = runtime.state.clone();
        let mut destinations: Vec<RuntimePath> = Vec::new();
        for (path, expression) in assignments {
            if !matches!(
                path.strip_prefix("$/")
                    .and_then(|path| path.split('/').next()),
                Some("data" | "widgets" | "runtime")
            ) {
                return Err(format!(
                    "$set batch requires an absolute state path: {path}"
                ));
            }
            let parsed =
                RuntimePath::parse(path).ok_or_else(|| format!("invalid state path `{path}`"))?;
            if destinations.iter().any(|other| {
                other.space == parsed.space
                    && (other.segments.starts_with(&parsed.segments)
                        || parsed.segments.starts_with(&other.segments))
            }) {
                return Err(format!("overlapping $set batch destination `{path}`"));
            }
            if crate::schema::os_functions::contains_io(expression) {
                return Err("$set batch values cannot contain I/O; use a single set action".into());
            }
            let value = resolve_value(expression, &snapshot).map_err(|error| error.to_string())?;
            next.set_from_schema(path, value)?;
            destinations.push(parsed);
        }
        Ok(next)
    })();
    let next = match result {
        Ok(next) => next,
        Err(error) => return vec![logged_action_error(runtime, error)],
    };
    let changed = next.data != runtime.state.data
        || next.widgets != runtime.state.widgets
        || next.runtime != runtime.state.runtime;
    if changed {
        let previous = std::mem::replace(&mut runtime.state, next);
        if let Err(error) = runtime.rebuild() {
            runtime.state = previous;
            let restored = runtime.rebuild();
            let message = match restored {
                Ok(()) => format!("$set batch structure refresh failed: {error}"),
                Err(restore_error) => format!(
                    "$set batch structure refresh failed: {error}; rollback refresh failed: {restore_error}"
                ),
            };
            return vec![logged_action_error(runtime, message)];
        }
    }
    let outcome = ActionOutcome::ok("$set", None, changed, None);
    record_action_outcome(runtime, &outcome);
    vec![outcome]
}

fn set_value(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let Some(path) = state_path(runtime, call) else {
        return ActionOutcome::error("set requires path or state target");
    };
    let raw = call.args.get("value").unwrap_or(&Value::Null);
    let value = if crate::schema::os_functions::contains_function(raw) {
        match resolve_value(raw, &runtime.state.snapshot()) {
            Ok(value) => value,
            Err(error) => return ActionOutcome::error(error.to_string()),
        }
    } else {
        resolved_arg(runtime, Some(raw))
    };
    let changed = match runtime.state.set_from_schema(&path, value) {
        Ok(changed) => changed,
        Err(error) => return ActionOutcome::error(error),
    };
    ActionOutcome::ok("set", call.target.clone(), changed, None)
}

fn toggle_value(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let Some(path) = state_path(runtime, call) else {
        return ActionOutcome::error("toggle requires path or state target");
    };
    let next = !truthy(runtime.state.get(&path).unwrap_or(&Value::Bool(false)));
    let changed = match runtime.state.set_from_schema(&path, Value::Bool(next)) {
        Ok(changed) => changed,
        Err(error) => return ActionOutcome::error(error),
    };
    ActionOutcome::ok("toggle", call.target.clone(), changed, None)
}

fn array_value(runtime: &RuntimeCore, path: &str, op: &str) -> Result<Vec<Value>, ActionOutcome> {
    match runtime.state.get(path) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => Ok(items.clone()),
        Some(_) => Err(ActionOutcome::error(format!(
            "{op} target must be an array, null, or missing"
        ))),
    }
}

fn resolved_index(runtime: &RuntimeCore, call: &ActionCall) -> Option<i64> {
    call.args
        .get("index")
        .map(|value| resolved_arg(runtime, Some(value)))
        .and_then(|value| value.as_i64())
}

fn insert_index(index: Option<i64>, len: usize) -> usize {
    let Some(index) = index else {
        return len;
    };
    if index >= 0 {
        let index = index as usize;
        return if index > len { len } else { index };
    }
    let distance = index.unsigned_abs() as usize;
    if distance > len { len } else { len - distance }
}

fn remove_index(index: i64, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    if index >= 0 {
        let index = index as usize;
        return Some(if index >= len { len - 1 } else { index });
    }
    let distance = index.unsigned_abs() as usize;
    Some(if distance > len {
        len - 1
    } else {
        len - distance
    })
}

fn array_push(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let Some(path) = state_path(runtime, call) else {
        return ActionOutcome::error("array.push requires path or state target");
    };
    let mut arr = match array_value(runtime, &path, "array.push") {
        Ok(arr) => arr,
        Err(error) => return error,
    };
    arr.push(resolved_arg(runtime, call.args.get("value")));
    let changed = match runtime.state.set_from_schema(&path, Value::Array(arr)) {
        Ok(changed) => changed,
        Err(error) => return ActionOutcome::error(error),
    };
    ActionOutcome::ok("array.push", call.target.clone(), changed, None)
}

fn array_remove(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let Some(path) = state_path(runtime, call) else {
        return ActionOutcome::error("array.remove requires path or state target");
    };
    let mut arr = match array_value(runtime, &path, "array.remove") {
        Ok(arr) => arr,
        Err(error) => return error,
    };

    if let Some(index) = resolved_index(runtime, call) {
        if let Some(index) = remove_index(index, arr.len()) {
            arr.remove(index);
        }
    } else if call.args.get("value").is_some() {
        let value = resolved_arg(runtime, call.args.get("value"));
        if let Some(index) = arr.iter().position(|item| item == &value) {
            arr.remove(index);
        }
    } else {
        arr.pop();
    }

    let changed = match runtime.state.set_from_schema(&path, Value::Array(arr)) {
        Ok(changed) => changed,
        Err(error) => return ActionOutcome::error(error),
    };
    ActionOutcome::ok("array.remove", call.target.clone(), changed, None)
}

fn unset_value(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let Some(path) = state_path(runtime, call) else {
        return ActionOutcome::error("unset requires path or state target");
    };
    let changed = match runtime.state.unset_from_schema(&path) {
        Ok(changed) => changed,
        Err(error) => return ActionOutcome::error(error),
    };
    ActionOutcome::ok("unset", call.target.clone(), changed, None)
}

fn array_pop(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let Some(path) = state_path(runtime, call) else {
        return ActionOutcome::error("array.pop requires path or state target");
    };
    let mut arr = match array_value(runtime, &path, "array.pop") {
        Ok(arr) => arr,
        Err(error) => return error,
    };
    arr.pop();
    let changed = match runtime.state.set_from_schema(&path, Value::Array(arr)) {
        Ok(changed) => changed,
        Err(error) => return ActionOutcome::error(error),
    };
    ActionOutcome::ok("array.pop", call.target.clone(), changed, None)
}

fn array_insert(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let Some(path) = state_path(runtime, call) else {
        return ActionOutcome::error("array.insert requires path or state target");
    };
    let mut arr = match array_value(runtime, &path, "array.insert") {
        Ok(arr) => arr,
        Err(error) => return error,
    };
    let index = insert_index(resolved_index(runtime, call), arr.len());
    let value = resolved_arg(runtime, call.args.get("value"));
    arr.insert(index, value);
    let changed = match runtime.state.set_from_schema(&path, Value::Array(arr)) {
        Ok(changed) => changed,
        Err(error) => return ActionOutcome::error(error),
    };
    ActionOutcome::ok("array.insert", call.target.clone(), changed, None)
}

fn numeric_action(runtime: &mut RuntimeCore, call: &ActionCall, op: &str) -> ActionOutcome {
    let Some(path) = state_path(runtime, call) else {
        return ActionOutcome::error(format!("{op} requires path or state target"));
    };
    let current = runtime
        .state
        .get(&path)
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let operand = resolved_arg(
        runtime,
        call.args.get("value").or_else(|| call.args.get("operand")),
    )
    .as_f64()
    .unwrap_or(0.0);
    let divide_by_zero = op == "math.divide" && operand == 0.0;
    let next = match op {
        "math.plus" => current + operand,
        "math.minus" => current - operand,
        "math.multiply" => current * operand,
        "math.divide" if divide_by_zero => 0.0,
        "math.divide" => current / operand,
        _ => current,
    };
    let changed = match runtime.state.set_from_schema(&path, json!(next)) {
        Ok(changed) => changed,
        Err(error) => return ActionOutcome::error(error),
    };
    let message = divide_by_zero
        .then(|| "warning: division by zero; result set to 0 and execution continues".to_string());
    ActionOutcome::ok(op, call.target.clone(), changed, message)
}
fn math_plus(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    numeric_action(runtime, call, "math.plus")
}
fn math_minus(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    numeric_action(runtime, call, "math.minus")
}
fn math_multiply(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    numeric_action(runtime, call, "math.multiply")
}
fn math_divide(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    numeric_action(runtime, call, "math.divide")
}

fn prop_target_occurrence(runtime: &RuntimeCore, call: &ActionCall) -> Option<OccurrenceHandle> {
    match &call.target {
        Some(ActionTarget::Node(id)) => runtime.resolved.occurrence_for_id(id.as_str()),
        Some(ActionTarget::Occurrence(occurrence)) => Some(*occurrence),
        _ => None,
    }
}

fn prop_set(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let Some(occurrence) = prop_target_occurrence(runtime, call) else {
        return ActionOutcome::error("prop.set requires an active element or group target");
    };
    let path = call.path.clone().or_else(|| {
        resolved_arg(runtime, call.args.get("path"))
            .as_str()
            .map(str::to_string)
    });
    let Some(path) = path else {
        return ActionOutcome::error("prop.set requires a props-relative path");
    };
    let value = resolved_arg(runtime, call.args.get("value"));
    let changed = runtime.runtime_prop_overrides.set(occurrence, &path, value);
    ActionOutcome::ok("prop.set", call.target.clone(), changed, None)
}

fn prop_unset(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let Some(occurrence) = prop_target_occurrence(runtime, call) else {
        return ActionOutcome::error("prop.unset requires an active element or group target");
    };
    let path = call.path.clone().or_else(|| {
        resolved_arg(runtime, call.args.get("path"))
            .as_str()
            .map(str::to_string)
    });
    let Some(path) = path else {
        return ActionOutcome::error("prop.unset requires a props-relative path");
    };
    let changed = runtime.runtime_prop_overrides.unset(occurrence, &path);
    ActionOutcome::ok("prop.unset", call.target.clone(), changed, None)
}

fn props_patch(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let Some(occurrence) = prop_target_occurrence(runtime, call) else {
        return ActionOutcome::error("props.patch requires an active element or group target");
    };
    let patch = resolved_arg(
        runtime,
        call.args
            .get("props")
            .or_else(|| call.args.get("value"))
            .or_else(|| call.args.get("patch")),
    );
    if !patch.is_object() {
        return ActionOutcome::error("props.patch requires an object patch");
    }
    let changed = runtime.runtime_prop_overrides.patch(occurrence, &patch);
    ActionOutcome::ok("props.patch", call.target.clone(), changed, None)
}

fn emit(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let name =
        resolved_string_arg(runtime, call, &["name"]).unwrap_or_else(|| "custom".to_string());
    let payload = resolved_arg(
        runtime,
        call.args.get("payload").or_else(|| call.args.get("value")),
    );
    let target = match &call.target {
        Some(ActionTarget::Node(id)) => Some(id.clone()),
        _ => None,
    };
    let event = if is_reserved_raw_name(&name) {
        RuntimeEvent::raw_injected(name, target, payload)
    } else {
        RuntimeEvent::named(name, target, payload)
    };
    runtime.queue_event(event);
    ActionOutcome::ok("emit", call.target.clone(), true, None)
}

fn focus_normal(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    focus(runtime, call, false)
}
fn focus_force(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    focus(runtime, call, true)
}

fn focus(runtime: &mut RuntimeCore, call: &ActionCall, force: bool) -> ActionOutcome {
    let id = match &call.target {
        Some(ActionTarget::Node(id)) => id.clone(),
        _ => resolved_string_arg(runtime, call, &["id", "target"])
            .map(NodeId::from)
            .unwrap_or_else(|| NodeId::from("")),
    };
    let request = if force {
        super::focus::FocusRequest::Force(id.clone())
    } else {
        super::focus::FocusRequest::Direct(id.clone())
    };
    let transition = runtime.request_focus(request, if force { "force_focus" } else { "focus" });
    ActionOutcome::ok(
        if force { "force_focus" } else { "focus" },
        Some(ActionTarget::Node(id)),
        transition.changed,
        None,
    )
}

fn blur(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let transition = runtime.request_focus(super::focus::FocusRequest::Blur, "blur");
    ActionOutcome::ok("blur", call.target.clone(), transition.changed, None)
}

fn focus_next(runtime: &mut RuntimeCore, _call: &ActionCall) -> ActionOutcome {
    let transition = runtime.request_focus(super::focus::FocusRequest::Next, "focus_next");
    ActionOutcome::ok(
        "focus_next",
        transition.to.clone().map(ActionTarget::Node),
        transition.changed,
        None,
    )
}

fn focus_prev(runtime: &mut RuntimeCore, _call: &ActionCall) -> ActionOutcome {
    let transition = runtime.request_focus(super::focus::FocusRequest::Previous, "focus_prev");
    ActionOutcome::ok(
        "focus_prev",
        transition.to.clone().map(ActionTarget::Node),
        transition.changed,
        None,
    )
}

fn focus_group_next(runtime: &mut RuntimeCore, _call: &ActionCall) -> ActionOutcome {
    let transition =
        runtime.request_focus(super::focus::FocusRequest::NextGroup, "focus_group_next");
    ActionOutcome::ok(
        "focus_group_next",
        transition.to.clone().map(ActionTarget::Node),
        transition.changed,
        None,
    )
}

fn focus_group_prev(runtime: &mut RuntimeCore, _call: &ActionCall) -> ActionOutcome {
    let transition = runtime.request_focus(
        super::focus::FocusRequest::PreviousGroup,
        "focus_group_prev",
    );
    ActionOutcome::ok(
        "focus_group_prev",
        transition.to.clone().map(ActionTarget::Node),
        transition.changed,
        None,
    )
}

fn set_layer(runtime: &mut RuntimeCore, call: &ActionCall, visible: bool) -> ActionOutcome {
    let Some(layer) = layer_name(runtime, call) else {
        return ActionOutcome::error("layer action requires layer or target");
    };
    let changed = runtime.layers.set_visible(&layer, visible);
    if changed {
        runtime
            .state
            .set_layer_visible(&super::layers::LayerId::from(layer.as_str()), visible);
    }
    ActionOutcome::ok(call.name.as_str(), call.target.clone(), changed, None)
}

fn layer_show(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    set_layer(runtime, call, true)
}
fn layer_hide(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    set_layer(runtime, call, false)
}
fn layer_toggle(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let Some(layer) = layer_name(runtime, call) else {
        return ActionOutcome::error("layer.toggle requires layer or target");
    };
    let visible = runtime
        .layers
        .get(&layer)
        .map(|l| l.runtime_visible)
        .unwrap_or(false);
    set_layer(runtime, call, !visible)
}
fn quit_action(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    runtime.request_quit();
    ActionOutcome::ok("quit", call.target.clone(), true, None)
}
fn set_return_action(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let value = resolved_arg(
        runtime,
        call.args.get("value").or_else(|| call.args.get("payload")),
    );
    runtime.set_return_override(value);
    ActionOutcome::ok("set_return", call.target.clone(), true, None)
}
fn return_action(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    if call.args.get("value").is_some() || call.args.get("payload").is_some() {
        runtime.set_return_override(resolved_arg(
            runtime,
            call.args.get("value").or_else(|| call.args.get("payload")),
        ));
    }
    runtime.request_return();
    ActionOutcome::ok("return", call.target.clone(), true, None)
}
fn prevent_default_action(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    runtime.prevent_event_default();
    ActionOutcome::ok("event.prevent_default", call.target.clone(), true, None)
}
fn stop_propagation_action(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    runtime.stop_event_propagation();
    ActionOutcome::ok("event.stop_propagation", call.target.clone(), true, None)
}
fn delay_direct(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let ms = delay_ms_from_args(runtime, &call.args);
    let actions = call
        .args
        .get("actions")
        .or_else(|| call.args.get("then"))
        .map(|v| v.as_array().cloned().unwrap_or_else(|| vec![v.clone()]))
        .unwrap_or_default();
    let id = runtime.store_action_continuation(actions, ActionExecutionContext::default(), 0);
    runtime.request_continuation_timer(id, ms);
    ActionOutcome::ok(
        "delay",
        call.target.clone(),
        false,
        Some(format!("scheduled continuation {id} in {ms}ms")),
    )
}

fn file_output(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let append = resolved_arg(runtime, call.args.get("append"))
        .as_bool()
        .unwrap_or(false);
    file_write(runtime, call, append)
}
fn file_append(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    file_write(runtime, call, true)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileFormat {
    Json,
    Yaml,
    Hjson,
}

impl FileFormat {
    fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "json" => Some(Self::Json),
            "yaml" | "yml" => Some(Self::Yaml),
            "hjson" => Some(Self::Hjson),
            _ => None,
        }
    }

    fn from_path(path: &str) -> Option<Self> {
        Path::new(path)
            .extension()
            .and_then(|extension| extension.to_str())
            .and_then(Self::parse)
    }

    fn canonical_extension(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Yaml => "yaml",
            Self::Hjson => "hjson",
        }
    }

    fn path_has_matching_extension(self, path: &str) -> bool {
        let Some(extension) = Path::new(path)
            .extension()
            .and_then(|extension| extension.to_str())
        else {
            return false;
        };
        match self {
            Self::Yaml => matches!(extension.to_ascii_lowercase().as_str(), "yaml" | "yml"),
            _ => extension.eq_ignore_ascii_case(self.canonical_extension()),
        }
    }

    fn encode(self, payload: &Value) -> Result<String, String> {
        match self {
            Self::Json => serde_json::to_string_pretty(payload)
                .map(|encoded| encoded + "\n")
                .map_err(|error| error.to_string()),
            Self::Yaml => serde_saphyr::to_string(payload).map_err(|error| error.to_string()),
            Self::Hjson => nu_json::to_string(payload)
                .map(|encoded| encoded + "\n")
                .map_err(|error| error.to_string()),
        }
    }
}

fn file_write(runtime: &mut RuntimeCore, call: &ActionCall, append: bool) -> ActionOutcome {
    if let Err(error) = check_os_permission(runtime, &call.name) {
        return ActionOutcome::error(error);
    }
    // File action arguments are deliberately resolved at execution time. This
    // also applies after a delayed continuation resumes.
    let path_source = call
        .args
        .get("path")
        .cloned()
        .or_else(|| call.path.as_ref().map(|path| Value::String(path.clone())));
    let path_value = resolved_arg(runtime, path_source.as_ref());
    let Some(mut path) = path_value.as_str().map(str::to_string) else {
        return ActionOutcome::error("file action requires string path");
    };
    if path.is_empty() {
        return ActionOutcome::error("file action path must not be empty");
    }

    let payload = resolved_arg(
        runtime,
        call.args.get("payload").or_else(|| call.args.get("value")),
    );
    let explicit_format = resolved_arg(runtime, call.args.get("format"));

    let format = if explicit_format.is_null() {
        let Some(format) = FileFormat::from_path(&path) else {
            return ActionOutcome::error(
                "file action requires explicit format or a .json/.yaml/.yml/.hjson extension",
            );
        };
        format
    } else {
        let Some(name) = explicit_format.as_str() else {
            return ActionOutcome::error("file action format must resolve to a string");
        };
        let Some(format) = FileFormat::parse(name) else {
            return ActionOutcome::error(format!("unsupported file format `{name}`"));
        };
        if !format.path_has_matching_extension(&path) {
            path.push('.');
            path.push_str(format.canonical_extension());
        }
        format
    };

    let encoded = match format.encode(&payload) {
        Ok(encoded) => encoded,
        Err(error) => return ActionOutcome::error(error),
    };

    let result = if append {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .and_then(|mut file| file.write_all(encoded.as_bytes()))
    } else {
        fs::write(&path, encoded)
    };

    match result {
        Ok(()) => ActionOutcome::ok(call.name.as_str(), call.target.clone(), true, Some(path)),
        Err(error) => ActionOutcome::error(error.to_string()),
    }
}

fn check_os_permission(runtime: &RuntimeCore, name: &str) -> Result<(), String> {
    let permissions = crate::schema::os_functions::OsPermissions::from_schema(&runtime.schema)
        .map_err(|error| error.to_string())?;
    if permissions.allows_operation(name) {
        Ok(())
    } else {
        Err(format!("`{name}` is not permitted by app.permissions"))
    }
}

/// Start an external process without blocking the TUI. The schema must supply
/// an executable and a list of arguments; no shell is used implicitly.
/// Standard streams are redirected so a GUI process cannot corrupt the TUI.
fn process_spawn(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    if let Err(error) = check_os_permission(runtime, "process.spawn") {
        return ActionOutcome::error(error);
    }
    let program = resolved_arg(runtime, call.args.get("program"));
    let Some(program) = program.as_str().filter(|s| !s.trim().is_empty()) else {
        return ActionOutcome::error("process.spawn requires nonempty `program` string");
    };
    let args = resolved_arg(runtime, call.args.get("args"));
    let args = match args {
        Value::Null => Vec::new(),
        Value::Array(items) => {
            let mut values = Vec::with_capacity(items.len());
            for item in items {
                let Some(value) = item.as_str() else {
                    return ActionOutcome::error("process.spawn args must be an array of strings");
                };
                values.push(value.to_owned());
            }
            values
        }
        _ => return ActionOutcome::error("process.spawn args must be an array of strings"),
    };
    let cwd = resolved_arg(runtime, call.args.get("cwd"));
    if !cwd.is_null() && !cwd.is_string() {
        return ActionOutcome::error("process.spawn cwd must be a directory string");
    }
    let mut command = Command::new(program);
    command
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(cwd) = cwd.as_str() {
        command.current_dir(cwd);
    }
    match command.spawn() {
        Ok(mut child) => {
            let pid = child.id();
            // Reap the child when it exits, without blocking the TUI thread.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            ActionOutcome::ok(
                "process.spawn",
                call.target.clone(),
                false,
                Some(format!("started process {} (pid {})", program, pid)),
            )
        }
        Err(error) => ActionOutcome::error(format!("failed to start `{program}`: {error}")),
    }
}

fn resolved_arg(runtime: &RuntimeCore, value: Option<&Value>) -> Value {
    let value = value.cloned().unwrap_or(Value::Null);
    resolve_value(&value, &runtime.state.snapshot()).unwrap_or(value)
}

fn collect_macros(schema: &Value, registry: &mut ActionRegistry) {
    if let Some(actions) = schema
        .as_object()
        .and_then(|obj| obj.get("actions"))
        .and_then(Value::as_object)
    {
        for (name, value) in actions {
            if let Some(items) = value.as_array() {
                registry.macros.insert(name.clone(), items.clone());
            } else {
                registry.macros.insert(name.clone(), vec![value.clone()]);
            }
        }
    }
}

fn collect_document_global_bindings(schema: &Value, out: &mut Vec<EventBinding>) {
    let Some(obj) = schema.as_object() else {
        return;
    };

    // If the document itself is a schema element it is already represented in
    // the resolved tree and must not be collected twice.
    let is_element = obj.contains_key("type")
        || obj.contains_key("ref")
        || obj.contains_key("layout")
        || obj.contains_key("surface");
    if !is_element {
        if let Some(on) = obj.get("on").and_then(Value::as_object) {
            collect_on_object(on, None, out);
        }
        if let Some(on) = obj
            .get("on_global")
            .or_else(|| obj.get("onGlobal"))
            .and_then(Value::as_object)
        {
            collect_on_object(on, None, out);
        }
    }
}

fn collect_event_bindings(
    value: &Value,
    inherited_target: Option<NodeId>,
    out: &mut Vec<EventBinding>,
) {
    let Some(obj) = value.as_object() else {
        if let Some(items) = value.as_array() {
            for item in items {
                collect_event_bindings(item, inherited_target.clone(), out);
            }
        }
        return;
    };

    let target = obj
        .get("id")
        .and_then(Value::as_str)
        .map(NodeId::from)
        .or(inherited_target);

    let global = obj
        .get("global")
        .or_else(|| obj.get("global_events"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let binding_target = if global { None } else { target.clone() };

    if let Some(on) = obj.get("on").and_then(Value::as_object) {
        collect_on_object(on, binding_target, out);
    }

    if let Some(on) = obj
        .get("on_global")
        .or_else(|| obj.get("onGlobal"))
        .and_then(Value::as_object)
    {
        collect_on_object(on, None, out);
    }

    for key in ["children", "root", "nodes", "layouts"] {
        if let Some(child) = obj.get(key) {
            collect_event_bindings(child, target.clone(), out);
        }
    }
}

fn collect_on_object(on: &Map<String, Value>, target: Option<NodeId>, out: &mut Vec<EventBinding>) {
    for (event, actions) in on {
        let actions = if let Some(items) = actions.as_array() {
            items.clone()
        } else {
            vec![actions.clone()]
        };
        out.push(EventBinding {
            target: target.clone(),
            event: event.clone(),
            actions,
        });
    }
}

fn resolve_dynamic_action_target(runtime: &RuntimeCore, value: &Value) -> Value {
    let Some(obj) = value.as_object() else {
        return value.clone();
    };
    let Some(target) = obj.get("target") else {
        return value.clone();
    };
    if target.is_string() || target.is_null() {
        return value.clone();
    }

    let resolved = if let Some(group) = target.as_object().and_then(|target| target.get("group")) {
        let group = resolved_arg(runtime, Some(group));
        group
            .as_str()
            .map(|group| json!({"group": group}))
            .unwrap_or_else(|| target.clone())
    } else if crate::schema::is_expression(target) {
        resolved_arg(runtime, Some(target))
    } else {
        target.clone()
    };

    let mut output = obj.clone();
    output.insert("target".to_string(), resolved);
    Value::Object(output)
}

fn parse_target(value: &str) -> ActionTarget {
    if value.starts_with("$/") || value.starts_with("$!/") || value.starts_with('/') {
        ActionTarget::StatePath(value.to_string())
    } else {
        ActionTarget::Node(NodeId::from(value))
    }
}

fn parse_target_value(value: &Value) -> Option<ActionTarget> {
    if let Some(value) = value.as_str() {
        return Some(parse_target(value));
    }
    value
        .as_object()
        .and_then(|obj| obj.get("group"))
        .and_then(Value::as_str)
        .map(|group| ActionTarget::Group(group.to_string()))
}

fn target_to_value(target: &ActionTarget) -> Value {
    match target {
        ActionTarget::Node(id) => Value::String(id.as_str().to_string()),
        ActionTarget::StatePath(path) => Value::String(path.clone()),
        ActionTarget::Group(group) => json!({ "group": group }),
        ActionTarget::Occurrence(occurrence) => json!({ "occurrence": occurrence.index() }),
    }
}

fn state_path(runtime: &RuntimeCore, call: &ActionCall) -> Option<String> {
    if let Some(path) = &call.path {
        return Some(path.clone());
    }
    if let Some(path) = call.args.get("path") {
        if let Some(path) = resolved_arg(runtime, Some(path)).as_str() {
            return Some(path.to_string());
        }
    }

    let field_value = resolved_arg(runtime, call.args.get("field"));
    let field = field_value.as_str();
    match &call.target {
        Some(ActionTarget::StatePath(path)) => Some(append_field(path, field)),
        Some(ActionTarget::Node(id)) => {
            Some(append_field(&format!("$/widgets/{}", id.as_str()), field))
        }
        _ => None,
    }
}

fn append_field(path: &str, field: Option<&str>) -> String {
    match field {
        Some(field) if !field.is_empty() => {
            format!("{}/{}", path.trim_end_matches('/'), escape_pointer(field))
        }
        _ => path.to_string(),
    }
}

fn layer_name(runtime: &RuntimeCore, call: &ActionCall) -> Option<String> {
    resolved_string_arg(runtime, call, &["layer"]).or_else(|| match &call.target {
        Some(ActionTarget::Node(id)) => Some(id.as_str().to_string()),
        Some(ActionTarget::StatePath(path)) => path
            .trim_start_matches("$/runtime/layers/")
            .split('/')
            .next()
            .filter(|layer| !layer.is_empty())
            .map(str::to_string),
        _ => None,
    })
}

fn action_name(value: &Value) -> Option<&str> {
    value.as_str().or_else(|| {
        value
            .as_object()
            .and_then(|o| o.get("action"))
            .and_then(Value::as_str)
    })
}

fn delay_ms_from_args(runtime: &RuntimeCore, args: &Value) -> u64 {
    let Some(obj) = args.as_object() else {
        return 0;
    };
    if let Some(value) = obj.get("ms").or_else(|| obj.get("milliseconds")) {
        return resolved_arg(runtime, Some(value))
            .as_f64()
            .unwrap_or(0.0)
            .max(0.0)
            .round() as u64;
    }
    obj.get("s")
        .or_else(|| obj.get("seconds"))
        .map(|value| {
            resolved_arg(runtime, Some(value))
                .as_f64()
                .unwrap_or(0.0)
                .max(0.0)
                * 1000.0
        })
        .unwrap_or(0.0)
        .round() as u64
}
fn action_delay_ms(runtime: &RuntimeCore, value: &Value) -> u64 {
    delay_ms_from_args(runtime, value)
}
fn substitute_context(value: &Value, context: &ActionExecutionContext) -> Value {
    match value {
        Value::String(s) if s == "$self" => context
            .self_id
            .as_ref()
            .map(|id| Value::String(id.as_str().into()))
            .unwrap_or(Value::Null),
        Value::String(s) if s == "$target" => context
            .target
            .as_ref()
            .map(target_to_value)
            .unwrap_or(Value::Null),
        Value::String(s) if s == "$data" => context
            .macro_args
            .get("data")
            .cloned()
            .unwrap_or_else(|| context.data.clone()),
        Value::String(s) if is_macro_arg(s) => context
            .macro_args
            .get(s.trim_start_matches('$'))
            .cloned()
            .unwrap_or_else(|| value.clone()),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| substitute_context(item, context))
                .collect(),
        ),
        Value::Object(obj) => Value::Object(
            obj.iter()
                .map(|(k, v)| (k.clone(), substitute_context(v, context)))
                .collect(),
        ),
        _ => value.clone(),
    }
}
fn is_macro_arg(value: &str) -> bool {
    value.starts_with('$')
        && !value.starts_with("$/")
        && !value.starts_with("$!/")
        && !value.starts_with("$style.")
        && !matches!(value, "$self" | "$target" | "$data")
        && value.len() > 1
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(v) => *v,
        Value::Number(n) => n.as_f64().map(|v| v != 0.0).unwrap_or(false),
        Value::String(s) => !s.is_empty(),
        Value::Array(v) => !v.is_empty(),
        Value::Object(v) => !v.is_empty(),
    }
}

fn escape_pointer(segment: &str) -> String {
    segment.replace('~', "~0").replace('/', "~1")
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use crate::runtime::{NodeId, RuntimeCore, RuntimeEvent};

    #[test]
    fn registered_core_actions_have_reference_pages() {
        let reference =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/offline/reference");
        for (name, _, _) in super::core_action_handlers() {
            assert!(
                reference.join(format!("{name}.html")).is_file(),
                "missing action reference for {name}"
            );
        }
    }

    #[test]
    fn named_event_bubbles_through_resolved_ref_placement_parent() {
        let schema = json!({
            "layers": [{ "id": "body", "root": "parent" }],
            "nodes": {
                "child": { "type": "rFill" },
                "parent": {
                    "type": "yOverlay",
                    "on": {
                        "ping": { "action": "set", "path": "$/data/bubbled", "value": true }
                    },
                    "children": [{ "ref": "child" }]
                }
            }
        });

        let mut runtime = RuntimeCore::new(schema).unwrap();
        runtime.dispatch_event(RuntimeEvent::named(
            "ping",
            Some(NodeId::from("child")),
            Value::Null,
        ));

        assert_eq!(
            runtime.state.get("$/data/bubbled"),
            Some(&Value::Bool(true))
        );
        assert_eq!(
            runtime
                .resolved
                .parent_of_id("child")
                .and_then(|node| node.id.as_ref())
                .map(NodeId::as_str),
            Some("parent")
        );
    }

    #[test]
    fn event_bindings_follow_active_breakpoint_tree() {
        let schema = json!({
            "breakpoints": { "wide": { "width": { "min": 80 } } },
            "layers": [{
                "id": "body",
                "root": { "wide": "wide", "default": "compact" }
            }],
            "nodes": {
                "compact": {
                    "type": "rFill",
                    "on": { "ping": { "action": "set", "path": "$/data/compact", "value": true } }
                },
                "wide": {
                    "type": "rFill",
                    "on": { "ping": { "action": "set", "path": "$/data/wide", "value": true } }
                }
            }
        });

        let mut runtime = RuntimeCore::new(schema).unwrap();
        assert!(runtime.actions.bindings.iter().any(|binding| {
            binding
                .target
                .as_ref()
                .is_some_and(|id| id.as_str() == "compact")
        }));
        assert!(!runtime.actions.bindings.iter().any(|binding| {
            binding
                .target
                .as_ref()
                .is_some_and(|id| id.as_str() == "wide")
        }));

        runtime.set_viewport_size(120, 40).unwrap();
        assert!(runtime.actions.bindings.iter().any(|binding| {
            binding
                .target
                .as_ref()
                .is_some_and(|id| id.as_str() == "wide")
        }));
        assert!(!runtime.actions.bindings.iter().any(|binding| {
            binding
                .target
                .as_ref()
                .is_some_and(|id| id.as_str() == "compact")
        }));
    }
}
