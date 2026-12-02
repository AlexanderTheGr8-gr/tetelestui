//! Foreground execution in an attached Windows console. Unlike Unix process
//! groups, the console broadcasts Ctrl+C/Break to its attached processes.
use super::*;
use ratatui::crossterm::{
    cursor::{Hide, Show},
    event::{DisableMouseCapture, EnableMouseCapture},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use std::{
    io::IsTerminal,
    os::windows::io::{AsRawHandle, RawHandle},
    process::{Child, ExitStatus},
};

const NAME: &str = "$process.interactive";
const CTRL_C_EVENT: u32 = 0;
const CTRL_BREAK_EVENT: u32 = 1;
static HANDOFF: Mutex<()> = Mutex::new(());

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetConsoleMode(handle: RawHandle, mode: *mut u32) -> i32;
    fn SetConsoleMode(handle: RawHandle, mode: u32) -> i32;
    fn SetConsoleCtrlHandler(
        handler: Option<unsafe extern "system" fn(u32) -> i32>,
        add: i32,
    ) -> i32;
}

// A process-local callback (not the inheritable ignore-Ctrl+C attribute).
// Never perform I/O or touch runtime state on the system's callback thread.
unsafe extern "system" fn handle_control(event: u32) -> i32 {
    if matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
        1
    } else {
        0
    }
}

struct ControlHandler;

impl ControlHandler {
    fn install() -> Result<Self> {
        // SAFETY: a static callback with the Win32 HandlerRoutine ABI.
        if unsafe { SetConsoleCtrlHandler(Some(handle_control), 1) } == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(Self)
    }
}

impl Drop for ControlHandler {
    fn drop(&mut self) {
        // SAFETY: remove precisely the callback registered by install().
        unsafe { SetConsoleCtrlHandler(Some(handle_control), 0) };
    }
}

fn console_mode(handle: RawHandle) -> Result<u32> {
    let mut mode = 0;
    // SAFETY: the OS validates the borrowed handle and writes one DWORD.
    if unsafe { GetConsoleMode(handle, &mut mode) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(mode)
}

fn set_console_mode(handle: RawHandle, mode: u32) -> Result<()> {
    // SAFETY: the OS validates the borrowed handle; no memory is transferred.
    if unsafe { SetConsoleMode(handle, mode) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

struct TerminalHandoff {
    cooked_input: Option<u32>,
    cooked_output: Option<u32>,
    restored: bool,
}

impl TerminalHandoff {
    fn suspend() -> Result<Self> {
        if !std::io::stdin().is_terminal()
            || !std::io::stdout().is_terminal()
            || !std::io::stderr().is_terminal()
        {
            bail!("foreground execution requires an attached console on stdin, stdout and stderr");
        }
        // Verify that the handles are console handles before changing modes.
        console_mode(std::io::stdin().as_raw_handle())?;
        console_mode(std::io::stdout().as_raw_handle())?;
        let mut handoff = Self {
            cooked_input: None,
            cooked_output: None,
            restored: false,
        };
        execute!(
            std::io::stdout(),
            DisableMouseCapture,
            Show,
            LeaveAlternateScreen
        )?;
        disable_raw_mode()?;
        handoff.cooked_input = Some(console_mode(std::io::stdin().as_raw_handle())?);
        handoff.cooked_output = Some(console_mode(std::io::stdout().as_raw_handle())?);
        Ok(handoff)
    }

    fn restore(&mut self) -> Result<()> {
        if self.restored {
            return Ok(());
        }
        // A terminated editor may leave its own console modes behind. Restore
        // the cooked baseline before re-enabling crossterm's raw mode.
        let input = self.cooked_input.map_or(Ok(()), |mode| {
            set_console_mode(std::io::stdin().as_raw_handle(), mode)
        });
        let output = self.cooked_output.map_or(Ok(()), |mode| {
            set_console_mode(std::io::stdout().as_raw_handle(), mode)
        });
        let raw = enable_raw_mode();
        let screen = execute!(
            std::io::stdout(),
            EnterAlternateScreen,
            EnableMouseCapture,
            Hide
        );
        self.restored = raw.is_ok() && screen.is_ok();
        input?;
        output?;
        raw?;
        screen?;
        Ok(())
    }
}

impl Drop for TerminalHandoff {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

struct RunningChild(Child);

impl RunningChild {
    fn terminate(&mut self) -> Result<ExitStatus> {
        if let Some(status) = self.0.try_wait()? {
            return Ok(status);
        }
        if let Err(error) = self.0.kill() {
            if let Some(status) = self.0.try_wait()? {
                return Ok(status);
            }
            return Err(error.into());
        }
        Ok(self.0.wait()?)
    }
}

impl Drop for RunningChild {
    fn drop(&mut self) {
        // Child::drop does not terminate a process. Do not leave a child using
        // the same console if an unexpected wait error interrupted the handoff.
        let _ = self.terminate();
    }
}

fn result(status: ExitStatus, reason: Option<&str>) -> Value {
    let data = json!({"exit_code":status.code(),"signal":null});
    if status.success() && reason.is_none() {
        return success(NAME, data);
    }
    let (code, message, state) = match reason {
        Some("timeout") => ("timeout", "foreground process timed out", "timed_out"),
        Some("cancelled") => ("cancelled", "foreground process cancelled", "cancelled"),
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
    let _exclusive = HANDOFF
        .try_lock()
        .map_err(|_| anyhow!("another console handoff is active"))?;
    let _handler = ControlHandler::install()?;
    let mut terminal = TerminalHandoff::suspend()?;
    let operation = (|| -> Result<Value> {
        // Inherit the existing console. CREATE_NEW_PROCESS_GROUP would disable
        // Ctrl+C for the child, which is not the desired interactive behavior.
        let mut child = RunningChild(
            cmd.stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::inherit())
                .spawn()?,
        );
        let started = Instant::now();
        loop {
            if let Some(status) = child.0.try_wait()? {
                return Ok(result(status, None));
            }
            if permissions.is_cancelled() {
                return Ok(result(child.terminate()?, Some("cancelled")));
            }
            if timeout.is_some_and(|timeout| started.elapsed() >= timeout) {
                return Ok(result(child.terminate()?, Some("timeout")));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    })();
    let restoration = terminal.restore();
    match (operation, restoration) {
        (Ok(value), Ok(())) => Ok(value),
        (Err(error), Ok(())) => Err(error),
        (Ok(_), Err(error)) => Err(error.context("could not restore the terminal")),
        (Err(error), Err(restoration)) => {
            Err(error.context(format!("could not restore the terminal: {restoration:#}")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::ExitStatusExt;

    #[test]
    fn control_callback_handles_only_interrupts() {
        // SAFETY: pure callback with no external state or pointers.
        unsafe {
            assert_eq!(handle_control(CTRL_C_EVENT), 1);
            assert_eq!(handle_control(CTRL_BREAK_EVENT), 1);
            assert_eq!(handle_control(2), 0); // CTRL_CLOSE_EVENT
        }
    }

    #[test]
    fn foreground_result_uses_windows_exit_status() {
        assert_eq!(result(ExitStatus::from_raw(0), None)["ok"], true);
        let failed = result(ExitStatus::from_raw(3), None);
        assert_eq!(failed["data"]["exit_code"], 3);
        assert_eq!(failed["data"]["signal"], Value::Null);
        assert_eq!(
            result(ExitStatus::from_raw(1), Some("timeout"))["status"],
            "timed_out"
        );
    }
}
