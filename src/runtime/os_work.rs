//! Worker requests carry only owned JSON data and the optional schema operation allowlist.
//! Native widget state and action continuations remain on the runtime thread.
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use super::{RuntimeCore, RuntimeEvent, RuntimeState, actions::ActionExecutionContext};
use crate::schema::{
    expression::resolve_action_value,
    os_functions::{self, OsPermissions},
};
use serde_json::{Value, json};

#[derive(Debug)]
pub struct OsTask {
    pub id: u64,
    expression: Value,
    snapshot: Value,
    permissions: OsPermissions,
    cancelled: Arc<AtomicBool>,
}

#[derive(Debug, Clone)]
pub struct OsCompletion {
    pub id: u64,
    pub value: Result<Value, String>,
}

impl OsTask {
    pub(crate) fn requires_foreground(&self) -> bool {
        os_functions::contains_foreground(&self.expression)
    }

    pub(crate) fn run_foreground(mut self) -> OsCompletion {
        self.permissions = self.permissions.with_foreground();
        self.run()
    }

    pub fn run(self) -> OsCompletion {
        let value = if self.cancelled.load(Ordering::Relaxed) {
            {
                let mut result =
                    os_functions::failure("job", "cancelled", "operation cancelled before start");
                result["status"] = json!("cancelled");
                Ok(result)
            }
        } else {
            resolve_action_value(&self.expression, &self.snapshot, &self.permissions)
                .map_err(|error| format!("{error:#}"))
        };
        OsCompletion { id: self.id, value }
    }
}

#[derive(Debug)]
enum Destination {
    Set(String),
    Function {
        into: Option<String>,
        result: Option<String>,
        io: bool,
    },
    Effect(String),
}

#[derive(Debug)]
struct Frame {
    actions: Vec<Value>,
    context: ActionExecutionContext,
    depth: usize,
}

#[derive(Debug)]
struct Pending {
    destination: Destination,
    operation: String,
    job: String,
    continue_on_error: bool,
    frames: VecDeque<Frame>,
    cancelled: Arc<AtomicBool>,
    progress: os_functions::progress::SharedProgress,
    last_progress: Value,
}

#[derive(Debug, Default)]
pub(crate) struct OsWork {
    next_id: u64,
    pending: BTreeMap<u64, Pending>,
    queue: VecDeque<OsTask>,
    last_waiting: Option<(u64, u64)>,
    wait_generation: u64,
    environment: os_functions::EnvironmentOverlay,
    started: bool,
    // Only retain metadata for a bounded number of jobs.
    finished: VecDeque<String>,
}

impl OsWork {
    pub fn waiting(&self) -> Option<(u64, u64)> {
        self.last_waiting
    }

    fn signal_wait(&mut self, id: u64) {
        self.wait_generation = self.wait_generation.saturating_add(1);
        self.last_waiting = Some((id, self.wait_generation));
    }

    pub fn append_frame(
        &mut self,
        id: u64,
        actions: &[Value],
        context: &ActionExecutionContext,
        depth: usize,
    ) {
        if let Some(job) = self.pending.get_mut(&id) {
            if !actions.is_empty() {
                job.frames.push_back(Frame {
                    actions: actions.to_vec(),
                    context: context.clone(),
                    depth,
                });
            }
        }
    }

    pub fn cancel_all(&mut self) {
        for pending in self.pending.values() {
            pending.cancelled.store(true, Ordering::Relaxed);
        }
        self.queue.clear();
        self.pending.clear();
        self.last_waiting = None;
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

fn checked_destination(value: Option<&Value>) -> Result<Option<String>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    let path = value
        .as_str()
        .ok_or("result/into requires a literal state path")?;
    RuntimeState::check_schema_write(path, None)?;
    if matches!(
        path.trim_end_matches('/'),
        "$/data" | "$/widgets" | "/data" | "/widgets"
    ) {
        return Err("asynchronous results require a nested state path".into());
    }
    Ok(Some(path.to_string()))
}

fn boolean_option(value: Option<&Value>, default: bool, name: &str) -> Result<bool, String> {
    match value {
        None => Ok(default),
        Some(v) => v.as_bool().ok_or_else(|| format!("{name} must be boolean")),
    }
}

impl RuntimeCore {
    /// Emit the startup event exactly once, after host initialization and any
    /// application/plugin registration. Non-terminal embedders can call this too.
    pub fn start_os_runtime(&mut self) {
        if self.os_work.started || self.quit_requested {
            return;
        }
        self.os_work.started = true;
        let mut effects = Vec::new();
        collect_effects(&self.schema, "app.ready", &mut effects);
        if !effects.is_empty()
            || self
                .actions
                .bindings
                .iter()
                .any(|binding| binding.event == "app.ready")
        {
            self.dispatch_event(RuntimeEvent::named("app.ready", None, Value::Null));
        }
    }

    pub fn take_os_tasks(&mut self) -> Vec<OsTask> {
        self.os_work.queue.drain(..).collect()
    }

    fn schedule_os(
        &mut self,
        expression: Value,
        operation: String,
        destination: Destination,
        job: Option<String>,
        wait: bool,
        continue_on_error: bool,
    ) -> Result<u64, String> {
        if self.quit_requested {
            return Err("runtime has quit".into());
        }
        if os_functions::contains_foreground(&expression) {
            if os_functions::contains_background_io(&expression) {
                return Err(
                    "foreground and background I/O must use separate action expressions".into(),
                );
            }
            if !wait && !matches!(&destination, Destination::Effect(_)) {
                return Err("foreground execution does not support await:false".into());
            }
        }
        let permissions =
            OsPermissions::from_schema(&self.schema).map_err(|error| error.to_string())?;
        if self.os_work.pending.len() >= 4 {
            return Err("at most four OS jobs may be active".into());
        }
        let id = self.os_work.next_id.saturating_add(1);
        let job = job.unwrap_or_else(|| format!("os-{id}"));
        if !valid_id(&job) {
            return Err(
                "job ID must be 1–128 letters, digits, dots, underscores or hyphens".into(),
            );
        }
        if self.os_work.pending.values().any(|p| p.job == job) {
            return Err(format!("job `{job}` is already active"));
        }
        self.os_work.next_id = id;
        let cancelled = Arc::new(AtomicBool::new(false));
        let progress: os_functions::progress::SharedProgress = Default::default();
        let running = json!({"ok":false,"status":"running","job":job,"operation":operation.trim_start_matches('$'),"data":null,"errors":[]});
        if let Destination::Function {
            result: Some(path), ..
        } = &destination
        {
            if !wait {
                self.state.set_from_schema(path, running.clone())?;
            }
        }
        self.state.set(&format!("$/runtime/jobs/{job}"), running);
        self.os_work.queue.push_back(OsTask {
            id,
            expression,
            snapshot: self.state.snapshot(),
            permissions: permissions
                .with_cancellation(cancelled.clone())
                .with_environment(self.os_work.environment.clone())
                .with_progress(progress.clone()),
            cancelled: cancelled.clone(),
        });
        self.os_work.pending.insert(
            id,
            Pending {
                destination,
                operation,
                job,
                continue_on_error,
                frames: VecDeque::new(),
                cancelled,
                progress,
                last_progress: Value::Null,
            },
        );
        if wait {
            self.os_work.signal_wait(id);
        }
        Ok(id)
    }

    /// `set.value` can contain arbitrary lazy expressions involving I/O.
    /// Validate the destination BEFORE running the expression.
    pub(crate) fn schedule_os_set(
        &mut self,
        path: String,
        expression: Value,
        job: Option<String>,
    ) -> Result<u64, String> {
        checked_destination(Some(&Value::String(path.clone())))?;
        self.schedule_os(
            expression,
            "expression".into(),
            Destination::Set(path),
            job,
            true,
            true,
        )
    }

    /// New dollar-prefixed functions may also be standalone action calls.
    pub(crate) fn schedule_os_function(&mut self, name: &str, raw: &Value) -> Result<u64, String> {
        let mut arg = raw.clone();
        let (into, result, job, wait, on_error) = if let Some(fields) = arg.as_object_mut() {
            let into = checked_destination(fields.remove("into").as_ref())?;
            let result = checked_destination(fields.remove("result").as_ref())?;
            let job = fields
                .remove("job")
                .map(|v| v.as_str().map(str::to_owned).ok_or("job must be a string"))
                .transpose()?;
            let wait = boolean_option(fields.remove("await").as_ref(), true, "await")?;
            let on_error = match fields.remove("on_error").as_ref().and_then(Value::as_str) {
                None | Some("stop") => false,
                Some("continue") => true,
                _ => return Err("on_error must be stop or continue".into()),
            };
            if fields.contains_key("on") {
                return Err("use an effect in a property, not a triggered action".into());
            }
            (into, result, job, wait, on_error)
        } else {
            (None, None, None, true, false)
        };
        self.schedule_os(
            json!({(name):arg}),
            name.to_owned(),
            Destination::Function {
                into,
                result,
                io: os_functions::is_io(name),
            },
            job,
            wait,
            on_error,
        )
    }

    /// Read bounded worker snapshots on the runtime thread. The terminal host
    /// polls only while jobs are active; rapid updates may be coalesced.
    pub(crate) fn has_os_jobs(&self) -> bool {
        !self.os_work.pending.is_empty()
    }

    pub fn poll_os_progress(&mut self) -> bool {
        let updates: Vec<_> = self
            .os_work
            .pending
            .values_mut()
            .filter_map(|pending| {
                let progress = os_functions::progress::snapshot(&pending.progress);
                if progress.is_null() || progress == pending.last_progress {
                    return None;
                }
                pending.last_progress = progress.clone();
                Some((pending.job.clone(), pending.operation.clone(), progress))
            })
            .collect();
        let changed = !updates.is_empty();
        for (job, operation, progress) in updates {
            if self.quit_requested {
                break;
            }
            self.state
                .set(&format!("$/runtime/jobs/{job}/progress"), progress.clone());
            self.dispatch_event(RuntimeEvent::named("job.progress", None, json!({"job":job,"operation":operation.trim_start_matches('$'),"progress":progress})));
        }
        changed
    }

    pub fn finish_os_task(&mut self, completion: OsCompletion) -> bool {
        let Some(mut pending) = self.os_work.pending.remove(&completion.id) else {
            return false;
        };
        if self.quit_requested {
            return false;
        }
        let mut result = match completion.value {
            Ok(value) => value,
            Err(error) => os_functions::failure(&pending.operation, "expression_error", error),
        };
        let is_envelope = result.get("ok").and_then(Value::as_bool).is_some()
            && result.get("status").is_some()
            && result.get("operation").is_some();
        let mut envelope = if is_envelope {
            result.clone()
        } else {
            os_functions::success(&pending.operation, result.clone())
        };
        envelope["job"] = json!(pending.job);
        let progress = os_functions::progress::snapshot(&pending.progress);
        if !progress.is_null() {
            envelope["progress"] = progress.clone();
        }
        if is_envelope {
            result["job"] = json!(pending.job);
            if !progress.is_null() {
                result["progress"] = progress.clone();
            }
        }
        let successful = envelope["ok"].as_bool().unwrap_or(false);
        let writes: Result<(), String> = (|| {
            match &pending.destination {
                Destination::Set(path) => {
                    self.state.set_from_schema(path, result)?;
                }
                Destination::Function {
                    into,
                    result: target,
                    io,
                } => {
                    if successful {
                        if let Some(path) = into {
                            let data = if *io {
                                envelope["data"].clone()
                            } else {
                                result
                            };
                            self.state.set_from_schema(path, data)?;
                        }
                    }
                    if let Some(path) = target {
                        self.state.set_from_schema(path, envelope.clone())?;
                    }
                }
                Destination::Effect(id) => {
                    self.state.set(&format!("$/runtime/effects/{id}"), result);
                }
            }
            Ok(())
        })();
        if let Err(error) = writes {
            envelope = os_functions::failure(&pending.operation, "state_write_rejected", error);
            envelope["job"] = json!(pending.job);
        }
        let successful = envelope["ok"].as_bool().unwrap_or(false);
        // The result may contain very large row arrays. Keep only job metadata
        // in the automatic runtime mirror; authors opt in to storing the data.
        let mut summary = json!({"ok":successful,"status":envelope["status"],"job":pending.job,"operation":envelope["operation"],"errors":envelope["errors"]});
        if !progress.is_null() {
            summary["progress"] = progress;
        }
        self.state
            .set(&format!("$/runtime/jobs/{}", pending.job), summary);
        self.os_work.finished.retain(|id| id != &pending.job);
        self.os_work.finished.push_back(pending.job.clone());
        while self.os_work.finished.len() > 128 {
            if let Some(id) = self.os_work.finished.pop_front() {
                if !self.os_work.pending.values().any(|p| p.job == id) {
                    self.state.unset(&format!("$/runtime/jobs/{id}"));
                }
            }
        }
        if !successful {
            self.log_message(
                "warning",
                &format!("OS job {}: {}", pending.job, envelope["errors"]),
            );
        }
        if let Err(error) = self.rebuild() {
            self.log_message("error", &format!("OS result refresh failed: {error:#}"));
            return true;
        }
        if successful || pending.continue_on_error {
            while let Some(frame) = pending.frames.pop_front() {
                if self.quit_requested {
                    break;
                }
                let before = self.os_work.waiting();
                let actions = self.actions.clone();
                let outcomes =
                    actions.execute_sequence(self, &frame.actions, &frame.context, frame.depth);
                self.last_actions.extend(outcomes);
                if let Some((id, _)) = self
                    .os_work
                    .waiting()
                    .filter(|signal| Some(*signal) != before)
                {
                    if let Some(next) = self.os_work.pending.get_mut(&id) {
                        next.frames.append(&mut pending.frames);
                    }
                    break;
                }
            }
        }
        if !self.quit_requested {
            let event = if envelope["status"] == "cancelled" {
                "job.cancelled"
            } else if successful {
                "job.completed"
            } else {
                "job.failed"
            };
            self.dispatch_event(RuntimeEvent::named(event, None, envelope));
        }
        true
    }

    /// Effects are declared in the schema (not in data or event bodies). Only
    /// an explicitly matching event can queue I/O. Rendering reads the cache.
    pub(crate) fn queue_os_effects(&mut self, event: &str) {
        if self.quit_requested {
            return;
        }
        let mut effects = Vec::new();
        collect_effects(&self.schema, event, &mut effects);
        let mut seen = std::collections::BTreeSet::new();
        for (id, expression) in effects {
            if !valid_id(&id) || !seen.insert(id.clone()) {
                self.log_message("warning", &format!("invalid or duplicate effect ID `{id}`"));
                continue;
            }
            if event == "app.ready" && os_functions::contains_mutation(&expression) {
                self.log_message(
                    "warning",
                    &format!("mutating effect `{id}` requires an explicit non-startup trigger"),
                );
                continue;
            }
            let job = format!("effect-{id}");
            if self.os_work.pending.values().any(|p| p.job == job) {
                continue;
            }
            if let Err(error) = self.schedule_os(
                expression,
                "effect".into(),
                Destination::Effect(id),
                Some(job),
                false,
                true,
            ) {
                self.log_message("warning", &error);
            }
        }
    }

    pub(crate) fn wait_for_os_job(&mut self, job: &str) -> Result<(), String> {
        if let Some(id) = self
            .os_work
            .pending
            .iter()
            .find_map(|(id, p)| (p.job == job).then_some(*id))
        {
            self.os_work.signal_wait(id);
            Ok(())
        } else if self.state.get(&format!("$/runtime/jobs/{job}")).is_some() {
            Ok(())
        } else {
            Err(format!("unknown job `{job}`"))
        }
    }

    pub(crate) fn cancel_os_job(&mut self, job: &str) -> Value {
        if let Some(pending) = self.os_work.pending.values().find(|p| p.job == job) {
            pending.cancelled.store(true, Ordering::Relaxed);
            os_functions::success("$job.cancel", json!({"job":job,"requested":true}))
        } else {
            os_functions::failure(
                "$job.cancel",
                "unknown_job",
                format!("no active job `{job}`"),
            )
        }
    }
}

fn matches_event(on: &Value, event: &str) -> bool {
    on.as_str() == Some(event)
        || on
            .as_array()
            .is_some_and(|items| items.iter().any(|v| v.as_str() == Some(event)))
}

fn collect_effects(value: &Value, event: &str, out: &mut Vec<(String, Value)>) {
    match value {
        Value::Array(items) => {
            for item in items {
                collect_effects(item, event, out);
            }
        }
        Value::Object(fields) => {
            if fields.len() == 1 {
                if let Some((key, arg)) = fields.iter().next() {
                    if key == "$effect" || os_functions::is_io(key) && arg.get("on").is_some() {
                        if let (Some(id), Some(on)) =
                            (arg.get("id").and_then(Value::as_str), arg.get("on"))
                        {
                            if matches_event(on, event) {
                                let expression = if key == "$effect" {
                                    arg.get("run").cloned()
                                } else {
                                    let mut args = arg.clone();
                                    if let Some(args) = args.as_object_mut() {
                                        args.remove("id");
                                        args.remove("on");
                                        args.remove("initial");
                                    }
                                    Some(json!({(key):args}))
                                };
                                if let Some(expression) = expression {
                                    out.push((id.to_owned(), expression));
                                }
                            }
                        }
                        return;
                    }
                }
            }
            for (key, child) in fields {
                if !matches!(
                    key.as_str(),
                    "state" | "data_files" | "actions" | "on" | "on_global" | "onGlobal"
                ) {
                    collect_effects(child, event, out);
                }
            }
        }
        _ => {}
    }
}
