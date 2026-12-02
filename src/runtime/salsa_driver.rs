use std::{collections::HashMap, time::Duration};

use anyhow::Error;
use rat_salsa::{
    RunConfig, SalsaAppContext, SalsaContext, TermInit,
    event::QuitEvent,
    poll::{PollCrossterm, PollQuit, PollTasks, PollTimers},
    timer::{TimeOut, TimerDef, TimerHandle},
};
use ratatui::{DefaultTerminal, crossterm::event::Event as CrosstermEvent};

use super::{
    core::RuntimeCore,
    event::{InternalEvent, RuntimeEvent},
};

/// Application-event envelope used by the rat-salsa runtime host.
#[derive(Debug)]
pub enum SalsaRuntimeEvent {
    Crossterm(CrosstermEvent),
    TimeOut(TimeOut),
    Quit,
    WorkerProbe,
    QueueProbe,
    OsComplete(super::os_work::OsCompletion),
    OsForeground(u64),
}

impl From<CrosstermEvent> for SalsaRuntimeEvent {
    fn from(value: CrosstermEvent) -> Self {
        Self::Crossterm(value)
    }
}
impl From<TimeOut> for SalsaRuntimeEvent {
    fn from(value: TimeOut) -> Self {
        Self::TimeOut(value)
    }
}
impl From<QuitEvent> for SalsaRuntimeEvent {
    fn from(_: QuitEvent) -> Self {
        Self::Quit
    }
}

/// rat-salsa machinery deliberately kept outside RuntimeCore.
#[derive(Debug, Default)]
pub struct SalsaRuntimeHost {
    ctx: SalsaAppContext<SalsaRuntimeEvent, Error>,
    continuation_timers: HashMap<TimerHandle, u64>,
    progress_timer: Option<TimerHandle>,
    foreground_tasks: HashMap<u64, super::os_work::OsTask>,
}

impl SalsaContext<SalsaRuntimeEvent, Error> for SalsaRuntimeHost {
    fn set_salsa_ctx(&mut self, app_ctx: SalsaAppContext<SalsaRuntimeEvent, Error>) {
        self.ctx = app_ctx;
    }
    fn salsa_ctx(&self) -> &SalsaAppContext<SalsaRuntimeEvent, Error> {
        &self.ctx
    }
}

impl SalsaRuntimeHost {
    pub fn run_config(terminal: DefaultTerminal) -> RunConfig<SalsaRuntimeEvent, Error> {
        let mut term_init = TermInit::default();
        term_init.manual = true;
        RunConfig::new(terminal)
            .term_init(term_init)
            .poll(PollCrossterm)
            .poll(PollTimers::default())
            .poll(PollTasks::default())
            .poll(PollQuit)
    }

    /// Convert RuntimeCore delay requests into real rat-salsa one-shot timers.
    pub fn schedule_pending_timers(&mut self, runtime: &mut RuntimeCore) -> usize {
        let pending = runtime.take_pending_timers();
        let count = pending.len();
        for timer in pending {
            let handle =
                self.add_timer(TimerDef::new().timer(Duration::from_millis(timer.delay_ms)));
            self.continuation_timers
                .insert(handle, timer.continuation_id);
        }
        count
    }

    /// Submit newly requested I/O jobs to rat-salsa's task poller.
    pub fn schedule_pending_work(&mut self, runtime: &mut RuntimeCore) {
        self.schedule_pending_timers(runtime);
        if runtime.quit_requested {
            return;
        }
        for task in runtime.take_os_tasks() {
            let id = task.id;
            if task.requires_foreground() {
                // The render callback may hold a mutable terminal borrow. Run
                // this task from a queued event, not here or on a worker.
                self.foreground_tasks.insert(id, task);
                self.queue_event(SalsaRuntimeEvent::OsForeground(id));
                continue;
            }
            if let Err(error) = self.spawn(move || {
                Ok(rat_salsa::Control::Event(SalsaRuntimeEvent::OsComplete(
                    task.run(),
                )))
            }) {
                runtime.finish_os_task(super::os_work::OsCompletion {
                    id,
                    value: Err(format!("worker launch failed: {error}")),
                });
            }
        }
        if runtime.has_os_jobs() && self.progress_timer.is_none() {
            self.progress_timer =
                Some(self.add_timer(TimerDef::new().timer(Duration::from_millis(100))));
        }
    }

    /// Pause event delivery while an interactive child owns the terminal.
    /// Terminal handoff takes place only after permission and argument checks.
    pub fn handle_foreground(&mut self, runtime: &mut RuntimeCore, id: u64) -> bool {
        let Some(task) = self.foreground_tasks.remove(&id) else {
            return false;
        };
        if runtime.quit_requested {
            return false;
        }
        let completion = task.run_foreground();
        self.clear_terminal();
        let changed = runtime.finish_os_task(completion);
        self.schedule_pending_work(runtime);
        changed
    }

    /// Translate a rat-salsa timeout back into a queued internal ResumeActions event.
    pub fn handle_timeout(&mut self, runtime: &mut RuntimeCore, timeout: TimeOut) -> bool {
        if self.progress_timer.as_ref() == Some(&timeout.handle) {
            self.progress_timer = None;
            let changed = runtime.poll_os_progress();
            self.schedule_pending_work(runtime);
            return changed;
        }
        let Some(continuation_id) = self.continuation_timers.remove(&timeout.handle) else {
            return false;
        };
        runtime.dispatch_event(RuntimeEvent::Internal(InternalEvent::ResumeActions {
            continuation_id,
        }));
        self.schedule_pending_work(runtime);
        true
    }
}
