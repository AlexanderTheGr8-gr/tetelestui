//! Foreground terminal handoff for the built-in fullscreen Linux hosts.
//! The event loop is paused, not a worker thread. Put the child in its own
//! foreground process group so terminal-generated signals reach the child,
//! then restore the parent's process group, terminal settings and TUI.
use super::*;
use ratatui::crossterm::{
    cursor::{Hide, Show},
    event::{DisableMouseCapture, EnableMouseCapture},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use std::{
    io::IsTerminal,
    mem::MaybeUninit,
    os::unix::process::{CommandExt, ExitStatusExt},
};

const NAME: &str = "$process.interactive";
const TTY: libc::c_int = libc::STDIN_FILENO;

fn last_error() -> std::io::Error {
    std::io::Error::last_os_error()
}

fn terminal_group() -> Result<libc::pid_t> {
    // SAFETY: TTY is a valid process file descriptor or the OS returns an error.
    let pgid = unsafe { libc::tcgetpgrp(TTY) };
    if pgid < 0 {
        return Err(last_error().into());
    }
    Ok(pgid)
}

fn set_terminal_group(pgid: libc::pid_t) -> Result<()> {
    // The parent is temporarily a background process when reclaiming its
    // terminal. Block SIGTTOU on this thread during tcsetpgrp, not globally.
    let mut mask = MaybeUninit::<libc::sigset_t>::uninit();
    let mut previous = MaybeUninit::<libc::sigset_t>::uninit();
    // SAFETY: libc initializes the signal sets; both pointers remain valid for
    // the duration of the calls. The old mask is read only after success.
    unsafe {
        if libc::sigemptyset(mask.as_mut_ptr()) != 0
            || libc::sigaddset(mask.as_mut_ptr(), libc::SIGTTOU) != 0
        {
            return Err(last_error().into());
        }
        let error = libc::pthread_sigmask(libc::SIG_BLOCK, mask.as_ptr(), previous.as_mut_ptr());
        if error != 0 {
            return Err(std::io::Error::from_raw_os_error(error).into());
        }
        let result = if libc::tcsetpgrp(TTY, pgid) == 0 {
            Ok(())
        } else {
            Err(last_error())
        };
        let error =
            libc::pthread_sigmask(libc::SIG_SETMASK, previous.as_ptr(), std::ptr::null_mut());
        result?;
        if error != 0 {
            return Err(std::io::Error::from_raw_os_error(error).into());
        }
    }
    Ok(())
}

fn termios() -> Result<libc::termios> {
    let mut settings = MaybeUninit::<libc::termios>::uninit();
    // SAFETY: tcgetattr initializes settings on success.
    unsafe {
        if libc::tcgetattr(TTY, settings.as_mut_ptr()) != 0 {
            return Err(last_error().into());
        }
        Ok(settings.assume_init())
    }
}

struct TerminalHandoff {
    parent: libc::pid_t,
    cooked: Option<libc::termios>,
    restored: bool,
}

impl TerminalHandoff {
    fn suspend() -> Result<Self> {
        if !std::io::stdin().is_terminal()
            || !std::io::stdout().is_terminal()
            || !std::io::stderr().is_terminal()
        {
            bail!(
                "foreground execution requires a controlling terminal on stdin, stdout and stderr"
            );
        }
        // SAFETY: getpgrp has no arguments or caller-owned memory.
        let parent = unsafe { libc::getpgrp() };
        if terminal_group()? != parent {
            bail!("Tetelestui must own the foreground terminal");
        }
        let mut handoff = Self {
            parent,
            cooked: None,
            restored: false,
        };
        execute!(
            std::io::stdout(),
            DisableMouseCapture,
            Show,
            LeaveAlternateScreen
        )?;
        disable_raw_mode()?;
        // Save the original cooked mode: an editor may leave its own raw mode
        // active if interrupted. Do not let that become crossterm's new baseline.
        handoff.cooked = Some(termios()?);
        Ok(handoff)
    }

    fn restore(&mut self) -> Result<()> {
        if self.restored {
            return Ok(());
        }
        if terminal_group()? != self.parent {
            set_terminal_group(self.parent)?;
        }
        if let Some(settings) = &self.cooked {
            // SAFETY: settings was initialized by tcgetattr; the parent has
            // reclaimed the terminal. TCSANOW avoids waiting on child output.
            if unsafe { libc::tcsetattr(TTY, libc::TCSANOW, settings) } != 0 {
                return Err(last_error().into());
            }
        }
        enable_raw_mode()?;
        execute!(
            std::io::stdout(),
            EnterAlternateScreen,
            EnableMouseCapture,
            Hide
        )?;
        self.restored = true;
        Ok(())
    }
}

impl Drop for TerminalHandoff {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

fn child_status(pid: libc::pid_t, options: libc::c_int) -> Result<Option<i32>> {
    loop {
        let mut status = 0;
        // SAFETY: pid is the direct child's ID; waitpid writes a single int.
        let result = unsafe { libc::waitpid(pid, &mut status, options) };
        if result == pid {
            return Ok(Some(status));
        }
        if result == 0 {
            return Ok(None);
        }
        let error = last_error();
        if error.kind() != std::io::ErrorKind::Interrupted {
            return Err(error.into());
        }
    }
}

fn signal_group(pgid: libc::pid_t, signal: libc::c_int) -> Result<()> {
    // SAFETY: pgid is a positive, unreaped child process group ID. A negative
    // argument sends the signal to the group, not to an arbitrary process.
    if unsafe { libc::kill(-pgid, signal) } == 0 {
        return Ok(());
    }
    let error = last_error();
    if error.raw_os_error() == Some(libc::ESRCH) {
        return Ok(());
    }
    Err(error.into())
}

fn terminate_group(pid: libc::pid_t) -> Result<std::process::ExitStatus> {
    signal_group(pid, libc::SIGKILL)?;
    let status = child_status(pid, 0)?.context("foreground child has no exit status")?;
    Ok(std::process::ExitStatus::from_raw(status))
}

fn result(status: std::process::ExitStatus, reason: Option<&str>) -> Value {
    let data = json!({"exit_code":status.code(),"signal":status.signal()});
    if status.success() && reason.is_none() {
        return success(NAME, data);
    }
    let (code, message, state) = match reason {
        Some("timeout") => ("timeout", "foreground process timed out", "timed_out"),
        Some("cancelled") => ("cancelled", "foreground process cancelled", "cancelled"),
        Some("stopped") => (
            "stopped",
            "foreground job suspension is unsupported; stopped process terminated",
            "failed",
        ),
        _ => (
            "exit_status",
            "foreground process exited unsuccessfully",
            "failed",
        ),
    };
    let mut result = failure(NAME, code, message);
    result["status"] = json!(state);
    result["data"] = data;
    result
}

pub(super) fn run(
    mut cmd: Command,
    args: &Map<String, Value>,
    permissions: &OsPermissions,
) -> Result<Value> {
    if ["stdin", "stream", "max_output_bytes"]
        .iter()
        .any(|key| args.contains_key(*key))
    {
        bail!(
            "foreground execution inherits the terminal; use $process.run for capture, streaming or supplied stdin"
        );
    }
    let timeout = if args.contains_key("timeout_ms") {
        Some(Duration::from_millis(
            bound(args, "timeout_ms", 0, 3600000)? as u64,
        ))
    } else {
        None
    };
    let mut terminal = TerminalHandoff::suspend()?;
    let operation = (|| -> Result<Value> {
        // The group is established by Command before exec, eliminating the
        // usual parent/child setpgid race. Do not spawn a shell implicitly.
        let mut child = cmd
            .process_group(0)
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .spawn()?;
        let pid = libc::pid_t::try_from(child.id())?;
        if let Err(error) = set_terminal_group(pid) {
            // A very short-lived child may already have exited before the
            // handoff. Preserve its real result rather than reporting a race.
            if let Some(status) = child.try_wait()? {
                return Ok(result(status, None));
            }
            let _ = terminate_group(pid);
            return Err(error.context("could not hand terminal to foreground process"));
        }
        // A child can attempt to read stdin before tcsetpgrp and get SIGTTIN.
        // Once it owns the terminal, resume that group.
        if let Err(error) = signal_group(pid, libc::SIGCONT) {
            let _ = terminate_group(pid);
            return Err(error);
        }
        let started = Instant::now();
        let mut retried_initial_stop = false;
        loop {
            if let Some(status) = child_status(pid, libc::WNOHANG | libc::WUNTRACED)? {
                if libc::WIFSTOPPED(status) {
                    let signal = libc::WSTOPSIG(status);
                    if !retried_initial_stop && matches!(signal, libc::SIGTTIN | libc::SIGTTOU) {
                        retried_initial_stop = true;
                        signal_group(pid, libc::SIGCONT)?;
                        continue;
                    }
                    // There is no shell-style suspended-job manager. Reap the
                    // stopped job instead of hanging the event loop forever.
                    return Ok(result(terminate_group(pid)?, Some("stopped")));
                }
                return Ok(result(std::process::ExitStatus::from_raw(status), None));
            }
            if permissions.is_cancelled() {
                return Ok(result(terminate_group(pid)?, Some("cancelled")));
            }
            if timeout.is_some_and(|timeout| started.elapsed() >= timeout) {
                return Ok(result(terminate_group(pid)?, Some("timeout")));
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    })();
    // The child has been reaped (or the OS rejected the wait). Restore even on
    // a launch failure, signal termination, timeout or unsupported suspension.
    terminal
        .restore()
        .context("could not restore Tetelestui terminal")?;
    operation
}
