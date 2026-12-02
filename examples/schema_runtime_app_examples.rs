use std::{
    env,
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    time::Duration,
};

use anyhow::{Error, Result, bail};
use rat_salsa::{Control, SalsaContext, run_tui, timer::TimerDef};
use ratatui::{
    DefaultTerminal,
    buffer::Buffer,
    crossterm::{
        event::{DisableMouseCapture, EnableMouseCapture, Event as CrosstermEvent},
        execute,
    },
    layout::{Constraint, Layout, Rect},
    widgets::{Block, Borders, Paragraph, Widget, Wrap},
};
use serde_json::{Value, json};
use tetelestui::{
    native_plugins::NativePlugins,
    registry::SchemaElementRegistry,
    runtime::{
        RuntimeCore, RuntimeWidgetAdapter, SalsaRuntimeEvent, SalsaRuntimeHost,
        render_runtime_to_buffer,
    },
    schema::{load_schema_value_from_inline_source, load_schema_value_from_path},
};

pub(crate) fn main() -> Result<()> {
    main_impl(false)
}

pub(crate) fn main_with_plugins() -> Result<()> {
    main_impl(true)
}

fn main_impl(plugins_enabled: bool) -> Result<()> {
    if plugins_enabled {
        let mut args = env::args_os().skip(1);
        if let Some(arg) = args.next() {
            if args.next().is_none() {
                if arg == "--version" {
                    println!("tetelestui {}", env!("CARGO_PKG_VERSION"));
                    return Ok(());
                }
                if arg == "--native-build-id" {
                    println!("{}", tetelestui::native_plugins::build_id());
                    return Ok(());
                }
                if arg == "--help" || arg == "-h" {
                    println!(
                        "Usage: tetelestui [SCHEMA] [--out PATH] [--plugins-dir DIR] [--debug]\n\
                         With no schema argument, use TETELESTUI_SCHEMA_PATH, TETELESTUI_SCHEMA, \
                         or search the working directory, user config directory and executable directory.\n\
                         --gallery [ROOT]   Browse and run the bundled examples\n\
                         --version          Print package version\n\
                         --native-build-id  Print experimental native plugin build ID"
                    );
                    return Ok(());
                }
            }
        }
    }
    let (schema, source, debug_enabled, output_path, plugins_dir) =
        load_schema_for_runtime(plugins_enabled)?;
    // Keep these handles alive until the entire runtime (including all native
    // callback state and registry registrations) has been destroyed.
    let mut plugins = if plugins_enabled {
        Some(NativePlugins::load(plugins_dir)?)
    } else {
        None
    };
    let registry = plugins
        .as_mut()
        .map_or_else(SchemaElementRegistry::core, NativePlugins::take_registry);
    if let Some(path) = &output_path {
        fs::write(path, "")?;
    }
    let terminal = ratatui::init();
    execute!(std::io::stdout(), EnableMouseCapture)?;
    let result = run(
        terminal,
        schema,
        source,
        debug_enabled,
        registry,
        plugins.as_ref(),
    );
    execute!(std::io::stdout(), DisableMouseCapture)?;
    ratatui::restore();

    if let Some(value) = result? {
        let encoded = serde_json::to_string_pretty(&value)?;
        if let Some(path) = output_path {
            fs::write(path, encoded)?;
        } else {
            println!("{encoded}");
        }
    }

    Ok(())
}

struct RuntimeAppState {
    runtime: RuntimeCore,
    debug: RuntimeDebugState,
    result: Option<Value>,
    render_error: bool,
}

fn run(
    terminal: DefaultTerminal,
    schema: Value,
    source: String,
    debug_enabled: bool,
    registry: SchemaElementRegistry,
    plugins: Option<&NativePlugins>,
) -> Result<Option<Value>> {
    let debug = RuntimeDebugState::new(source, debug_enabled);
    debug.reset_log()?;

    let mut runtime = RuntimeCore::new_with_registry(schema, registry)?;
    if let Some(plugins) = plugins {
        plugins.register_runtime(&mut runtime)?;
    }
    RuntimeWidgetAdapter::hydrate_schema_state(&mut runtime)?;
    debug.write_snapshot(&runtime);

    let mut state = RuntimeAppState {
        runtime,
        debug,
        result: None,
        render_error: false,
    };
    let mut host = SalsaRuntimeHost::default();

    run_tui(
        salsa_init,
        salsa_render,
        salsa_event,
        salsa_error,
        &mut host,
        &mut state,
        SalsaRuntimeHost::run_config(terminal),
    )?;

    Ok(state.result)
}

fn salsa_init(state: &mut RuntimeAppState, host: &mut SalsaRuntimeHost) -> Result<()> {
    state.runtime.start_os_runtime();
    // Debug-only host probes prove that timers/tasks can wake the event loop
    // without terminal input; they do not alter schema/runtime semantics.
    if state.debug.enabled {
        host.add_timer(TimerDef::new().timer(Duration::from_millis(25)));
        host.spawn(|| Ok(Control::Event(SalsaRuntimeEvent::WorkerProbe)))
            .map_err(|err| anyhow::anyhow!("failed to spawn Phase-1 worker probe: {err}"))?;
        host.queue_event(SalsaRuntimeEvent::QueueProbe);
    }

    host.schedule_pending_work(&mut state.runtime);
    if state.runtime.quit_requested {
        state.result = requested_result(&state.runtime);
        host.queue(Control::Quit);
    }

    Ok(())
}

fn salsa_render(
    area: Rect,
    buf: &mut Buffer,
    state: &mut RuntimeAppState,
    host: &mut SalsaRuntimeHost,
) -> Result<()> {
    state.debug.render_count += 1;

    let [app_area, debug_area] = if state.debug.enabled {
        Layout::vertical([Constraint::Min(1), Constraint::Length(13)]).areas(area)
    } else {
        [area, Rect::default()]
    };

    match render_runtime_to_buffer(app_area, buf, &mut state.runtime) {
        Ok(()) => state.render_error = false,
        Err(err) => {
            state.render_error = true;
            state.debug.last_outcome = format!("render error: {err:#}");
            state
                .runtime
                .log_message("error", &state.debug.last_outcome);
            state.debug.write_snapshot(&state.runtime);
            render_error_to_buffer(app_area, buf, format!("{err:#}"));
        }
    }

    host.schedule_pending_work(&mut state.runtime);
    if state.runtime.quit_requested {
        state.result = requested_result(&state.runtime);
        host.queue(Control::Quit);
    }

    if state.debug.enabled {
        render_debug_to_buffer(debug_area, buf, &state.runtime, &state.debug, host);
    }

    Ok(())
}

fn salsa_event(
    event: &SalsaRuntimeEvent,
    state: &mut RuntimeAppState,
    host: &mut SalsaRuntimeHost,
) -> Result<Control<SalsaRuntimeEvent>> {
    match event {
        SalsaRuntimeEvent::Crossterm(ev) => {
            // A broken schema/render pass must not trap the user in an error
            // screen whose normal schema key handlers can no longer run.
            if state.render_error && is_error_screen_exit(ev) {
                return Ok(Control::Quit);
            }
            state.debug.event_count += 1;
            state.debug.last_event = format!("{ev:?}");

            let resized = matches!(ev, CrosstermEvent::Resize(_, _));
            let outcome =
                RuntimeWidgetAdapter::handle_crossterm_event(&mut state.runtime, ev.clone());
            host.schedule_pending_work(&mut state.runtime);
            state.debug.last_outcome = format!("{outcome:?}");
            state.debug.write_snapshot(&state.runtime);

            if state.runtime.quit_requested {
                state.result = requested_result(&state.runtime);
                return Ok(Control::Quit);
            }

            if resized || outcome.changed {
                Ok(Control::Changed)
            } else if outcome.handled {
                Ok(Control::Unchanged)
            } else {
                Ok(Control::Continue)
            }
        }
        SalsaRuntimeEvent::TimeOut(timeout) => {
            state.debug.timer_count += 1;
            state.debug.last_event = format!("TimeOut({timeout:?})");
            let resumed = host.handle_timeout(&mut state.runtime, *timeout);
            state.debug.last_outcome = if resumed {
                "Phase-8 delayed action continuation resumed".to_string()
            } else {
                "timer probe / unrelated timeout".to_string()
            };
            state.debug.write_snapshot(&state.runtime);
            if state.runtime.quit_requested {
                state.result = requested_result(&state.runtime);
                return Ok(Control::Quit);
            }
            Ok(if resumed {
                Control::Changed
            } else {
                Control::Unchanged
            })
        }
        SalsaRuntimeEvent::OsComplete(completion) => {
            let changed = state.runtime.finish_os_task(completion.clone());
            host.schedule_pending_work(&mut state.runtime);
            state.debug.write_snapshot(&state.runtime);
            if state.runtime.quit_requested {
                state.result = requested_result(&state.runtime);
                return Ok(Control::Quit);
            }
            Ok(if changed {
                Control::Changed
            } else {
                Control::Unchanged
            })
        }
        SalsaRuntimeEvent::OsForeground(id) => {
            host.handle_foreground(&mut state.runtime, *id);
            state.debug.write_snapshot(&state.runtime);
            if state.runtime.quit_requested {
                state.result = requested_result(&state.runtime);
                return Ok(Control::Quit);
            }
            Ok(Control::Changed)
        }
        SalsaRuntimeEvent::QueueProbe => {
            state.debug.queue_count += 1;
            state.debug.last_event = "QueueProbe".to_string();
            state.debug.last_outcome = "phase-1 application queue probe".to_string();
            state.debug.write_snapshot(&state.runtime);
            Ok(Control::Unchanged)
        }
        SalsaRuntimeEvent::WorkerProbe => {
            state.debug.worker_count += 1;
            state.debug.last_event = "WorkerProbe".to_string();
            state.debug.last_outcome = "phase-1 worker probe".to_string();
            state.debug.write_snapshot(&state.runtime);
            Ok(Control::Unchanged)
        }
        SalsaRuntimeEvent::Quit => {
            // PollQuit deliberately gives the application one final event before
            // termination. Do not replace an already selected Tetelestui result.
            state.debug.quit_event_count += 1;
            state.debug.last_event = "QuitEvent".to_string();
            state.debug.last_outcome = "rat-salsa pre-termination quit event".to_string();
            state.debug.write_snapshot(&state.runtime);
            Ok(Control::Quit)
        }
    }
}

fn salsa_error(
    error: Error,
    state: &mut RuntimeAppState,
    host: &mut SalsaRuntimeHost,
) -> Result<Control<SalsaRuntimeEvent>> {
    state.runtime.log_message("error", &format!("{error:#}"));
    Err(error)
}

/// Only `return` emits data: its override, or the current `$/data`.
/// `quit` exits without a result or printed payload.
fn requested_result(runtime: &RuntimeCore) -> Option<Value> {
    runtime.requested_result()
}

fn load_schema_for_runtime(
    plugins_enabled: bool,
) -> Result<(Value, String, bool, Option<PathBuf>, Option<PathBuf>)> {
    let mut debug = env_debug_enabled();
    let mut schema_path: Option<PathBuf> = None;
    let mut output_path: Option<PathBuf> = None;
    let mut plugins_dir: Option<PathBuf> = None;
    let mut args = env::args_os().skip(1);

    while let Some(arg) = args.next() {
        let as_text = arg.to_string_lossy();
        if arg == "--debug" {
            debug = true;
        } else if arg == "--out" {
            output_path =
                Some(PathBuf::from(args.next().ok_or_else(|| {
                    anyhow::anyhow!("--out requires a file path")
                })?));
        } else if let Some(path) = as_text.strip_prefix("--out=") {
            output_path = Some(PathBuf::from(path));
        } else if plugins_enabled && arg == "--plugins-dir" {
            plugins_dir =
                Some(PathBuf::from(args.next().ok_or_else(|| {
                    anyhow::anyhow!("--plugins-dir requires a directory")
                })?));
        } else if plugins_enabled && as_text.starts_with("--plugins-dir=") {
            plugins_dir = Some(PathBuf::from(&as_text["--plugins-dir=".len()..]));
        } else if arg == "--" {
            continue;
        } else if as_text.starts_with('-') {
            bail!("unknown option: {as_text}");
        } else if schema_path.is_none() {
            schema_path = Some(PathBuf::from(arg));
        } else {
            bail!("only one schema path may be provided");
        }
    }

    if let Some(path) =
        schema_path.or_else(|| env::var_os("TETELESTUI_SCHEMA_PATH").map(PathBuf::from))
    {
        let schema = load_schema_value_from_path(&path)?;
        return Ok((
            schema,
            path.display().to_string(),
            debug,
            output_path,
            plugins_dir,
        ));
    }

    if let Ok(source) = env::var("TETELESTUI_SCHEMA") {
        if !source.trim().is_empty() {
            let schema = load_schema_value_from_inline_source(&source)?;
            return Ok((
                schema,
                "TETELESTUI_SCHEMA".to_string(),
                debug,
                output_path,
                plugins_dir,
            ));
        }
    }

    let mut directories = vec![env::current_dir()?];
    if let Some(config_home) = env::var_os("XDG_CONFIG_HOME") {
        directories.push(PathBuf::from(config_home).join("tetelestui"));
    } else if let Some(home) = env::var_os("HOME") {
        directories.push(PathBuf::from(home).join(".config/tetelestui"));
    }
    if let Ok(executable) = env::current_exe() {
        if let Some(parent) = executable.parent() {
            directories.push(parent.to_path_buf());
        }
    }
    for directory in directories {
        for stem in ["tetelestui", "schema"] {
            for ext in ["json", "yaml", "yml", "hjson"] {
                let path = directory.join(format!("{stem}.{ext}"));
                if path.is_file() {
                    let schema = load_schema_value_from_path(&path)?;
                    return Ok((
                        schema,
                        path.display().to_string(),
                        debug,
                        output_path,
                        plugins_dir,
                    ));
                }
            }
        }
    }
    bail!(
        "No schema found. Pass a schema path, set TETELESTUI_SCHEMA or \
TETELESTUI_SCHEMA_PATH, or place tetelestui.(json|yaml|yml|hjson) / \
schema.(json|yaml|yml|hjson) in the current directory, user config directory, \
or beside the executable."
    )
}

fn env_debug_enabled() -> bool {
    env::var("TETELESTUI_RUNTIME_DEBUG")
        .map(|value| matches!(value.as_str(), "1" | "true" | "TRUE" | "yes" | "YES"))
        .unwrap_or(false)
}

fn is_error_screen_exit(event: &CrosstermEvent) -> bool {
    use ratatui::crossterm::event::{KeyCode, KeyEventKind};
    matches!(event, CrosstermEvent::Key(key) if key.kind == KeyEventKind::Press
        && matches!(key.code, KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q')))
}

fn render_error_to_buffer(area: Rect, buf: &mut Buffer, message: String) {
    Paragraph::new(format!("{message}\n\nPress Esc or q to quit."))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" schema runtime app error "),
        )
        .wrap(Wrap { trim: false })
        .render(area, buf);
}

fn render_debug_to_buffer(
    area: Rect,
    buf: &mut Buffer,
    runtime: &RuntimeCore,
    debug: &RuntimeDebugState,
    host: &SalsaRuntimeHost,
) {
    Paragraph::new(debug_text(runtime, debug, host))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" runtime debug "),
        )
        .wrap(Wrap { trim: false })
        .render(area, buf);
}

#[derive(Debug)]
struct RuntimeDebugState {
    enabled: bool,
    schema_source: String,
    event_count: usize,
    render_count: usize,
    timer_count: usize,
    worker_count: usize,
    queue_count: usize,
    quit_event_count: usize,
    last_event: String,
    last_outcome: String,
    log_path: PathBuf,
}

impl RuntimeDebugState {
    fn new(schema_source: String, enabled: bool) -> Self {
        Self {
            enabled,
            schema_source,
            event_count: 0,
            render_count: 0,
            timer_count: 0,
            worker_count: 0,
            queue_count: 0,
            quit_event_count: 0,
            last_event: "<none>".to_string(),
            last_outcome: "<none>".to_string(),
            log_path: env::var_os("TETELESTUI_DEBUG_LOG")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("logs/schema_runtime_app_debug.log")),
        }
    }

    fn reset_log(&self) -> Result<()> {
        if !self.enabled {
            return Ok(());
        }
        if let Some(parent) = self
            .log_path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(
            &self.log_path,
            format!(
                "schema_runtime_app debug\nsource: {}\n\n",
                self.schema_source
            ),
        )?;
        Ok(())
    }

    fn write_snapshot(&self, runtime: &RuntimeCore) {
        if !self.enabled {
            return;
        }

        let row = json!({
            "event_count": self.event_count,
            "render_count": self.render_count,
            "timer_count": self.timer_count,
            "worker_count": self.worker_count,
            "queue_count": self.queue_count,
            "quit_event_count": self.quit_event_count,
            "last_event": self.last_event,
            "last_outcome": self.last_outcome,
            "focus": runtime.focus.current().map(|id| id.as_str().to_string()),
            "focus_nodes": runtime.focus.nodes().iter().map(|node| json!({
                "id": node.id.as_str(),
                "order": node.order,
                "group": node.group,
                "focusable": node.focusable,
                "eligible": node.eligible,
            })).collect::<Vec<_>>(),
            "bindings": runtime.bindings.values().iter().map(|binding| json!({
                "node": binding.node.as_str(),
                "path": binding.path,
                "prop": binding.prop,
            })).collect::<Vec<_>>(),
            "data": runtime.state.data,
            "widgets": runtime.state.widgets,
            "last_actions": runtime.last_actions,
        });

        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log_path)
        {
            let _ = writeln!(file, "{}", compact_json(&row, 8_000));
        }
    }
}

fn debug_text(runtime: &RuntimeCore, debug: &RuntimeDebugState, host: &SalsaRuntimeHost) -> String {
    let focus = runtime
        .focus
        .current()
        .map(|id| id.as_str().to_string())
        .unwrap_or_else(|| "<none>".to_string());
    let focus_nodes = runtime
        .focus
        .nodes()
        .iter()
        .map(|node| format!("{}:{}", node.id.as_str(), node.order))
        .collect::<Vec<_>>()
        .join(", ");
    let bindings = runtime
        .bindings
        .values()
        .iter()
        .map(|binding| {
            format!(
                "{} -> {} ({})",
                binding.node,
                binding.path,
                binding.prop.as_deref().unwrap_or("value")
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    let current_meta = runtime
        .focus
        .current()
        .and_then(|id| runtime.resolved.by_id(id.as_str()))
        .map(|meta| {
            let parent = meta
                .parent
                .and_then(|occurrence| runtime.resolved.node(occurrence))
                .and_then(|parent| parent.id.as_ref())
                .map(|id| id.as_str());
            format!(
                "type={:?} source={} placement={} parent={parent:?}",
                meta.type_name, meta.source_path, meta.placement_path
            )
        })
        .unwrap_or_else(|| "<none>".to_string());

    format!(
        "source: {} | log: {}\n\
         salsa renders: {} | local renders: {} | events: {} | timers: {} | workers: {} | queued: {} | quit-events: {} | last render: {:?} | last event: {:?}\n\
         focused: {} | focus nodes: {}\n\
         current meta: {}\n\
         bindings: {}\n\
         last event: {}\n\
         last outcome: {}\n\
         data: {}\n\
         widgets: {}",
        debug.schema_source,
        debug.log_path.display(),
        host.count(),
        debug.render_count,
        debug.event_count,
        debug.timer_count,
        debug.worker_count,
        debug.queue_count,
        debug.quit_event_count,
        host.last_render(),
        host.last_event(),
        focus,
        focus_nodes,
        current_meta,
        bindings,
        debug.last_event,
        debug.last_outcome,
        compact_json(&runtime.state.data, 1_500),
        compact_json(&runtime.state.widgets, 1_500),
    )
}

fn compact_json(value: &Value, max_len: usize) -> String {
    let mut out = serde_json::to_string(value).unwrap_or_else(|_| "<json error>".to_string());
    if out.len() > max_len {
        out.truncate(max_len);
        out.push_str("...");
    }
    out
}

fn fallback_schema() -> Value {
    // Canonical fallback used only when the normal playground file is absent.
    json!({
        "id": "todo_app_fallback",
        "global": true,
        "state": {
            "data": { "title": "Fallback schema", "status": "examples/json/schema_runtime_app.json was not found", "saved": true, "help_open": false, "todos": ["fallback item"] },
            "widgets": { "draft_input": { "value": "" } }
        },
        "focus": { "initial": "draft_input" },
        "actions": {
            "submitTodo": [
                { "action": "array.push", "path": "$/data/todos", "value": "$/widgets/draft_input/value" },
                { "action": "set", "path": "$/widgets/draft_input/value", "value": "" }
            ]
        },
        "on": { "key:q": { "action": "quit" } },
        "children": [{
            "type": "rLayout",
            "props": { "direction": "vertical", "constraints": ["len:5", "fill"], "spacing": 1, "margin": 1 },
            "children": [
                {
                    "type": "rwTextInput",
                    "id": "draft_input",
                    "focus": { "enabled": true, "order": 10 },
                    "bind": "$/widgets/draft_input",
                    "bind_prop": "state",
                    "props": { "block": { "type": "rBlock", "props": { "constructor": "bordered", "title": " Fallback input " } } }
                },
                {
                    "type": "rwButton",
                    "id": "submit_button",
                    "focus": { "enabled": true, "order": 20 },
                    "bind": "$/widgets/submit_button",
                    "bind_prop": "state",
                    "props": { "text": "Add", "block": { "type": "rBlock", "props": { "constructor": "bordered", "title": " Enter " } } },
                    "on": { "submit": { "action": "submitTodo" } }
                }
            ]
        }]
    })
}

#[cfg(test)]
mod error_screen_tests {
    use super::is_error_screen_exit;
    use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

    #[test]
    fn error_screen_has_emergency_exit_keys() {
        for key in [KeyCode::Esc, KeyCode::Char('q'), KeyCode::Char('Q')] {
            assert!(is_error_screen_exit(&Event::Key(KeyEvent::new(
                key,
                KeyModifiers::NONE,
            ))));
        }
        assert!(!is_error_screen_exit(&Event::Key(KeyEvent::new(
            KeyCode::Char('a'),
            KeyModifiers::NONE,
        ))));
    }
}
