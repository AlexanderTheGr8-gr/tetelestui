//! Conservative cross-filesystem fallback for regular-file moves. Copy and
//! flush before deleting the source, and keep the destination if removal fails.
use super::*;
use std::{io::ErrorKind, sync::atomic::AtomicU64};

static STAGE_COUNTER: AtomicU64 = AtomicU64::new(1);

pub(super) fn cross_device(error: &std::io::Error) -> bool {
    if error.kind() == ErrorKind::CrossesDevices {
        return true;
    }
    #[cfg(target_os = "linux")]
    if error.raw_os_error() == Some(18) {
        return true;
    } // EXDEV
    #[cfg(windows)]
    if error.raw_os_error() == Some(17) {
        return true;
    } // ERROR_NOT_SAME_DEVICE
    false
}

struct CreatedFile {
    path: PathBuf,
    committed: bool,
}

impl Drop for CreatedFile {
    fn drop(&mut self) {
        if !self.committed {
            // Windows read-only files cannot normally be removed until the
            // read-only attribute is cleared. This file belongs to this copy.
            #[cfg(windows)]
            if let Ok(meta) = fs::symlink_metadata(&self.path) {
                let mut perms = meta.permissions();
                if perms.readonly() {
                    perms.set_readonly(false);
                    let _ = fs::set_permissions(&self.path, perms);
                }
            }
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn stage_file(parent: &Path) -> Result<(fs::File, CreatedFile)> {
    for _ in 0..128 {
        let n = STAGE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(".tetelestui-move-{}-{n}.tmp", std::process::id()));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(file) => {
                return Ok((
                    file,
                    CreatedFile {
                        path,
                        committed: false,
                    },
                ));
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    }
    bail!("could not create a temporary move destination")
}

fn unchanged(before: &fs::Metadata, after: &fs::Metadata) -> bool {
    if !after.is_file()
        || before.len() != after.len()
        || before.modified().ok() != after.modified().ok()
    {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if before.dev() != after.dev()
            || before.ino() != after.ino()
            || before.ctime() != after.ctime()
            || before.ctime_nsec() != after.ctime_nsec()
        {
            return false;
        }
    }
    true
}

/// Copy one regular file, publishing byte progress. Replacement is staged
/// alongside the destination so cancellation cannot destroy the old file.
pub(super) fn copy_file(
    from: &Path,
    to: &Path,
    replace: bool,
    permissions: &OsPermissions,
) -> Result<()> {
    let before = fs::symlink_metadata(from)?;
    if !before.is_file() {
        bail!("copy requires a regular file");
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if before.file_attributes() & 0x400 != 0 {
            bail!("copy does not follow reparse points");
        }
    }
    let existing = match fs::symlink_metadata(to) {
        Ok(meta) if replace && meta.is_file() => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if before.dev() == meta.dev() && before.ino() == meta.ino() {
                    bail!("source and destination refer to the same file");
                }
            }
            true
        }
        Ok(_) => bail!("destination already exists or is not a regular file"),
        Err(error) if error.kind() == ErrorKind::NotFound => false,
        Err(error) => return Err(error.into()),
    };
    let input = fs::File::open(from)?;
    if !unchanged(&before, &input.metadata()?) {
        bail!("source changed before copying");
    }
    let (output, mut created) = if existing {
        stage_file(to.parent().context("destination parent")?)?
    } else {
        (
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(to)?,
            CreatedFile {
                path: to.to_path_buf(),
                committed: false,
            },
        )
    };
    // Close the handle before the cleanup guard removes a cancelled file.
    let mut output = output;
    let mut input = input.take(before.len().saturating_add(1));
    let copied = progress::copy_chunks(
        &mut input,
        &mut output,
        before.len(),
        "copying",
        from,
        permissions,
    )?;
    if copied != before.len()
        || !unchanged(&before, &input.get_ref().metadata()?)
        || !unchanged(&before, &fs::symlink_metadata(from)?)
    {
        bail!("source changed while copying");
    }
    output.set_permissions(before.permissions())?;
    output.sync_all()?;
    drop(output);
    if permissions.is_cancelled() {
        bail!("copy cancelled before commit");
    }
    if existing {
        regular_or_missing(to)?;
        fs::rename(&created.path, to)?;
    }
    created.committed = true;
    Ok(())
}

pub(super) fn move_file(
    from: &Path,
    to: &Path,
    replace: bool,
    permissions: &OsPermissions,
) -> Result<()> {
    let before = fs::symlink_metadata(from)?;
    if !before.is_file() {
        bail!("cross-filesystem move currently supports regular files only");
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if before.file_attributes() & 0x400 != 0 {
            bail!("cross-filesystem move does not follow reparse points");
        }
    }
    let mut input = fs::File::open(from)?;
    if !unchanged(&before, &input.metadata()?) {
        bail!("source changed before copying");
    }
    let existing = match fs::symlink_metadata(to) {
        Ok(meta) if replace && meta.is_file() => true,
        Ok(_) => bail!("destination already exists or is not a regular file"),
        Err(error) if error.kind() == ErrorKind::NotFound => false,
        Err(error) => return Err(error.into()),
    };
    // When replacing an existing file, stage alongside it and only replace
    // it after the whole copy succeeds. Otherwise create_new avoids clobbering.
    let (output, mut created) = if existing {
        stage_file(to.parent().context("destination parent")?)?
    } else {
        (
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(to)?,
            CreatedFile {
                path: to.to_path_buf(),
                committed: false,
            },
        )
    };
    let mut output = output;
    let mut buffer = [0u8; 65536];
    let mut copied = 0u64;
    loop {
        if permissions.is_cancelled() {
            bail!("move cancelled before source removal");
        }
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        copied = copied.saturating_add(n as u64);
        if copied > before.len() {
            bail!("source size changed while copying");
        }
        output.write_all(&buffer[..n])?;
        permissions.report_progress(json!({"phase":"copying_across_filesystems","completed":copied,"total":before.len(),"unit":"bytes"}));
    }
    if copied != before.len()
        || !unchanged(&before, &input.metadata()?)
        || !unchanged(&before, &fs::symlink_metadata(from)?)
    {
        bail!("source changed while copying");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let dest = output.metadata()?;
        if dest.uid() != before.uid() || dest.gid() != before.gid() {
            // If ownership cannot be preserved, leave the original intact.
            std::os::unix::fs::chown(&created.path, Some(before.uid()), Some(before.gid()))?;
        }
    }
    output.set_permissions(before.permissions())?;
    let mut times = fs::FileTimes::new();
    if let Ok(modified) = before.modified() {
        times = times.set_modified(modified);
    }
    if let Ok(accessed) = before.accessed() {
        times = times.set_accessed(accessed);
    }
    output.set_times(times)?;
    output.sync_all()?;
    drop(output);
    drop(input);
    if permissions.is_cancelled() || !unchanged(&before, &fs::symlink_metadata(from)?) {
        bail!("move cancelled or source changed before commit");
    }
    if existing {
        regular_or_missing(to)?;
        fs::rename(&created.path, to)?;
    }
    // The full destination is committed. Never remove it if unlink fails.
    created.committed = true;
    if permissions.is_cancelled() || !unchanged(&before, &fs::symlink_metadata(from)?) {
        bail!(
            "destination copied to {}; source retained because it changed or cancellation was requested",
            to.display()
        );
    }
    fs::remove_file(from).with_context(|| {
        format!(
            "destination copied to {}; source removal failed",
            to.display()
        )
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_reports_bytes_and_preserves_destinations_on_cancellation() {
        let root = env::temp_dir().join(format!(
            "tetelestui-copy-{}-{}",
            std::process::id(),
            STAGE_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let result = (|| -> Result<()> {
            let from = root.join("from");
            let to = root.join("to");
            let new = root.join("new");
            let payload = vec![42u8; 150_000];
            fs::write(&from, &payload)?;
            fs::write(&to, b"original")?;
            let cancelled =
                OsPermissions::parse("all").with_cancellation(Arc::new(AtomicBool::new(true)));
            assert!(copy_file(&from, &to, true, &cancelled).is_err());
            assert!(copy_file(&from, &new, false, &cancelled).is_err());
            assert_eq!(fs::read(&to)?, b"original");
            assert!(!new.exists());
            assert_eq!(fs::read_dir(&root)?.count(), 2);
            let policy = OsPermissions::parse("all");
            copy_file(&from, &to, true, &policy)?;
            assert_eq!(fs::read(&to)?, payload);
            assert_eq!(fs::read(&from)?, payload);
            assert_eq!(progress::snapshot(&policy.progress)["completed"], 150_000);
            assert_eq!(progress::snapshot(&policy.progress)["unit"], "bytes");
            Ok(())
        })();
        let _ = fs::remove_dir_all(&root);
        result.unwrap();
    }

    #[test]
    fn fallback_copies_regular_files_then_removes_source() {
        let root = env::temp_dir().join(format!(
            "tetelestui-move-fallback-{}-{}",
            std::process::id(),
            STAGE_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let result = (|| -> Result<()> {
            let from = root.join("from");
            let to = root.join("to");
            fs::write(&from, b"source")?;
            fs::write(&to, b"original")?;
            let policy = OsPermissions::parse("all");
            assert!(move_file(&from, &to, false, &policy).is_err());
            assert_eq!(fs::read(&to)?, b"original");
            let cancelled =
                OsPermissions::parse("all").with_cancellation(Arc::new(AtomicBool::new(true)));
            assert!(move_file(&from, &to, true, &cancelled).is_err());
            assert_eq!(fs::read(&from)?, b"source");
            assert_eq!(fs::read(&to)?, b"original");
            move_file(&from, &to, true, &policy)?;
            assert!(!from.exists());
            assert_eq!(fs::read(&to)?, b"source");
            fs::write(&from, b"second")?;
            let new = root.join("new");
            move_file(&from, &new, false, &policy)?;
            assert!(!from.exists());
            assert_eq!(fs::read(&new)?, b"second");
            Ok(())
        })();
        let _ = fs::remove_dir_all(&root);
        result.unwrap();
    }
}
