//! Bounded worker progress. Workers never touch the TUI or runtime state.
use super::*;

const STREAM_TAIL_BYTES: usize = 16 * 1024;

#[derive(Debug, Default)]
pub(crate) struct Progress {
    value: Value,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    stdout_bytes: u64,
    stderr_bytes: u64,
    streaming: bool,
}

pub(crate) type SharedProgress = Arc<Mutex<Progress>>;

pub(crate) fn snapshot(progress: &SharedProgress) -> Value {
    let Ok(progress) = progress.lock() else {
        return Value::Null;
    };
    if !progress.streaming {
        return progress.value.clone();
    }
    json!({
        "phase":"running_process",
        "stdout_bytes":progress.stdout_bytes,
        "stderr_bytes":progress.stderr_bytes,
        "stdout_tail":String::from_utf8_lossy(&progress.stdout),
        "stderr_tail":String::from_utf8_lossy(&progress.stderr),
        "stdout_tail_truncated":progress.stdout_bytes > progress.stdout.len() as u64,
        "stderr_tail_truncated":progress.stderr_bytes > progress.stderr.len() as u64
    })
}

pub(super) fn set(progress: &SharedProgress, value: Value) {
    if let Ok(mut progress) = progress.lock() {
        progress.value = value;
        progress.streaming = false;
    }
}

pub(super) fn begin_stream(progress: &SharedProgress) {
    if let Ok(mut progress) = progress.lock() {
        *progress = Progress {
            streaming: true,
            ..Progress::default()
        };
    }
}

pub(super) fn stream_chunk(progress: &SharedProgress, stdout: bool, bytes: &[u8]) {
    if let Ok(mut progress) = progress.lock() {
        let tail = if stdout {
            progress.stdout_bytes = progress.stdout_bytes.saturating_add(bytes.len() as u64);
            &mut progress.stdout
        } else {
            progress.stderr_bytes = progress.stderr_bytes.saturating_add(bytes.len() as u64);
            &mut progress.stderr
        };
        let keep = bytes.len().min(STREAM_TAIL_BYTES);
        let discard = tail
            .len()
            .saturating_add(keep)
            .saturating_sub(STREAM_TAIL_BYTES);
        tail.drain(..discard);
        tail.extend_from_slice(&bytes[bytes.len() - keep..]);
    }
}

/// Copy bytes in bounded chunks. Used for ordinary files and bounded reads;
/// the caller decides how to commit or discard the output on failure.
pub(super) fn copy_chunks(
    input: &mut impl Read,
    output: &mut impl Write,
    total: u64,
    phase: &str,
    path: &Path,
    permissions: &OsPermissions,
) -> Result<u64> {
    let mut buffer = [0u8; 65536];
    let mut completed = 0u64;
    loop {
        if permissions.is_cancelled() {
            bail!("{phase} cancelled");
        }
        let n = match input.read(&mut buffer) {
            Ok(n) => n,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.into()),
        };
        if n == 0 {
            break;
        }
        output.write_all(&buffer[..n])?;
        completed += n as u64;
        permissions.report_progress(json!({"phase":phase,"completed":completed,"total":total.max(completed),"unit":"bytes","path":path.to_string_lossy()}));
    }
    if permissions.is_cancelled() {
        bail!("{phase} cancelled");
    }
    permissions.report_progress(json!({"phase":phase,"completed":completed,"total":completed,"unit":"bytes","path":path.to_string_lossy()}));
    Ok(completed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_copy_reports_progress_and_checks_cancellation_between_chunks() {
        struct CancelOnWrite {
            bytes: usize,
            cancel: Arc<AtomicBool>,
        }
        impl Write for CancelOnWrite {
            fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
                self.bytes += data.len();
                self.cancel.store(true, Ordering::Relaxed);
                Ok(data.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let permissions = OsPermissions::parse("all").with_cancellation(cancel.clone());
        let data = vec![3u8; 150_000];
        let mut writer = CancelOnWrite { bytes: 0, cancel };
        let mut input = data.as_slice();
        assert!(
            copy_chunks(
                &mut input,
                &mut writer,
                data.len() as u64,
                "copying",
                Path::new("file"),
                &permissions
            )
            .is_err()
        );
        assert_eq!(writer.bytes, 65536);
        assert_eq!(snapshot(&permissions.progress)["completed"], 65536);
        assert_eq!(snapshot(&permissions.progress)["unit"], "bytes");
    }
}
