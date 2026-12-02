//! Reusable rat-salsa terminal loop for applications with registered widgets.
use anyhow::{Error, Result};
use rat_salsa::{Control, SalsaContext, run_tui};
use ratatui::{
    DefaultTerminal,
    buffer::Buffer,
    crossterm::{
        event::{DisableMouseCapture, EnableMouseCapture, Event as CrosstermEvent},
        execute,
    },
    layout::Rect,
};
use serde_json::Value;

use super::{
    RuntimeCore, RuntimeWidgetAdapter, SalsaRuntimeEvent, SalsaRuntimeHost,
    render_runtime_to_buffer,
};

/// Run an already configured runtime, taking ownership of the initialized
/// terminal. rat-salsa owns the terminal during its event loop; the caller
/// remains responsible for initialization/restoration when using this entry point.
/// Existing runtime state and registered callbacks are not rehydrated/reset.
pub fn run_runtime_with_terminal(
    terminal: DefaultTerminal,
    runtime: &mut RuntimeCore,
) -> Result<Option<Value>> {
    let mut host = SalsaRuntimeHost::default();
    run_tui(
        runner_init,
        runner_render,
        runner_event,
        runner_error,
        &mut host,
        runtime,
        SalsaRuntimeHost::run_config(terminal),
    )?;
    Ok(runtime.requested_result())
}

fn runner_init(runtime: &mut RuntimeCore, host: &mut SalsaRuntimeHost) -> Result<()> {
    runtime.start_os_runtime();
    host.schedule_pending_work(runtime);
    if runtime.quit_requested {
        host.queue(Control::Quit);
    }
    Ok(())
}

fn runner_render(
    area: Rect,
    buf: &mut Buffer,
    runtime: &mut RuntimeCore,
    host: &mut SalsaRuntimeHost,
) -> Result<()> {
    render_runtime_to_buffer(area, buf, runtime)?;
    // Rendering/rebuilding may itself dispatch focus lifecycle actions.
    host.schedule_pending_work(runtime);
    if runtime.quit_requested {
        host.queue(Control::Quit);
    }
    Ok(())
}

fn runner_event(
    event: &SalsaRuntimeEvent,
    runtime: &mut RuntimeCore,
    host: &mut SalsaRuntimeHost,
) -> Result<Control<SalsaRuntimeEvent>> {
    let control = match event {
        SalsaRuntimeEvent::Crossterm(event) => {
            let resized = matches!(event, CrosstermEvent::Resize(_, _));
            let outcome = RuntimeWidgetAdapter::handle_crossterm_event(runtime, event.clone());
            host.schedule_pending_work(runtime);
            if resized || outcome.changed {
                Control::Changed
            } else if outcome.handled {
                Control::Unchanged
            } else {
                Control::Continue
            }
        }
        SalsaRuntimeEvent::TimeOut(timeout) => {
            if host.handle_timeout(runtime, *timeout) {
                Control::Changed
            } else {
                Control::Unchanged
            }
        }
        SalsaRuntimeEvent::OsComplete(completion) => {
            let changed = runtime.finish_os_task(completion.clone());
            host.schedule_pending_work(runtime);
            if changed {
                Control::Changed
            } else {
                Control::Unchanged
            }
        }
        SalsaRuntimeEvent::OsForeground(id) => {
            host.handle_foreground(runtime, *id);
            Control::Changed
        }
        SalsaRuntimeEvent::WorkerProbe | SalsaRuntimeEvent::QueueProbe => Control::Unchanged,
        SalsaRuntimeEvent::Quit => Control::Quit,
    };
    if runtime.quit_requested {
        Ok(Control::Quit)
    } else {
        Ok(control)
    }
}

fn runner_error(
    error: Error,
    runtime: &mut RuntimeCore,
    _host: &mut SalsaRuntimeHost,
) -> Result<Control<SalsaRuntimeEvent>> {
    runtime.log_message("error", &format!("{error:#}"));
    Err(error)
}

/// Initialize the terminal, drive the runtime, and restore the terminal on
/// success or error. Uses the same timer/task pollers as the production host.
pub fn run_runtime_terminal(runtime: &mut RuntimeCore) -> Result<Option<Value>> {
    let terminal = ratatui::init();
    let result = (|| {
        execute!(std::io::stdout(), EnableMouseCapture)?;
        run_runtime_with_terminal(terminal, runtime)
    })();
    let disable_mouse = execute!(std::io::stdout(), DisableMouseCapture);
    ratatui::restore();
    let value = result?;
    disable_mouse?;
    Ok(value)
}
