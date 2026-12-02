//! Bounded polling watcher. A watch is an ordinary cancellable OS job,
//! so all state publication goes through the same job-progress path.
use super::*;

const MAX_REPORTED_CHANGES: usize = 128;

#[derive(Debug, PartialEq, Eq)]
struct Stamp {
    kind: &'static str,
    size: u64,
    modified: Option<std::time::SystemTime>,
    readonly: bool,
}

fn kind(meta: &fs::Metadata) -> &'static str {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return "symlink";
        }
    }
    if meta.file_type().is_symlink() {
        "symlink"
    } else if meta.is_dir() {
        "directory"
    } else if meta.is_file() {
        "file"
    } else {
        "other"
    }
}

fn scan(
    root: &Path,
    recursive: bool,
    hidden: bool,
    max_depth: usize,
    limit: usize,
    permissions: &OsPermissions,
) -> Result<BTreeMap<String, Stamp>> {
    let mut entries = BTreeMap::new();
    let mut todo = vec![(root.to_path_buf(), 0usize)];
    let mut visited = 0usize;
    while let Some((path, depth)) = todo.pop() {
        if permissions.is_cancelled() {
            bail!("watch cancelled");
        }
        visited += 1;
        if visited > limit {
            bail!("watch entry limit reached");
        }
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        if depth != 0 && !hidden {
            if path
                .file_name()
                .and_then(|v| v.to_str())
                .is_some_and(|v| v.starts_with('.'))
            {
                continue;
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x2 != 0 {
                    continue;
                }
            }
        }
        let kind = kind(&meta);
        entries.insert(
            path_text(&path)?,
            Stamp {
                kind,
                size: meta.len(),
                modified: meta.modified().ok(),
                readonly: meta.permissions().readonly(),
            },
        );
        if kind == "directory" && (depth == 0 || recursive) {
            if depth >= max_depth {
                bail!("watch depth limit reached");
            }
            let children = match fs::read_dir(&path) {
                Ok(children) => children,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
            };
            for child in children {
                if permissions.is_cancelled() {
                    bail!("watch cancelled");
                }
                let child = child?;
                if visited.saturating_add(todo.len()) >= limit {
                    bail!("watch entry limit reached");
                }
                todo.push((child.path(), depth + 1));
            }
        }
    }
    Ok(entries)
}

fn changes(before: &BTreeMap<String, Stamp>, after: &BTreeMap<String, Stamp>) -> (Vec<Value>, u64) {
    let mut result = Vec::new();
    let mut count = 0u64;
    let mut record = |path: &str, change: &str| {
        count += 1;
        if result.len() < MAX_REPORTED_CHANGES {
            result.push(json!({"path":path,"change":change}));
        }
    };
    for (path, stamp) in after {
        match before.get(path) {
            None => record(path, "created"),
            Some(previous) if previous != stamp => record(path, "modified"),
            _ => {}
        }
    }
    for path in before.keys() {
        if !after.contains_key(path) {
            record(path, "removed");
        }
    }
    (result, count)
}

pub(super) fn run(value: &Value, permissions: &OsPermissions) -> Result<Value> {
    let args = arguments(value, &["path"])?;
    let root = path_arg(&args, "path")?;
    // Watch an existing root initially. Deletion and recreation of that root
    // during the watch are reported by subsequent scans.
    fs::symlink_metadata(&root)?;
    let recursive = flag(&args, "recursive", false)?;
    let hidden = flag(&args, "hidden", false)?;
    let max_depth = bound(&args, "max_depth", 128, 1024)?;
    let limit = bound(&args, "limit", DEFAULT_ENTRIES, MAX_ENTRIES)?;
    let interval = Duration::from_millis(bound(&args, "interval_ms", 1000, 60000)? as u64);
    if interval < Duration::from_millis(250) {
        bail!("interval_ms must be at least 250");
    }
    let timeout = Duration::from_millis(bound(&args, "timeout_ms", 300000, 86400000)? as u64);
    let start = Instant::now();
    let mut before = scan(&root, recursive, hidden, max_depth, limit, permissions)?;
    let mut revision = 0u64;
    let mut total = 0u64;
    permissions.report_progress(json!({"phase":"watching","revision":revision,"changes":[],"change_count":0,"total_changes":total,"truncated":false}));
    loop {
        let next = Instant::now() + interval;
        while Instant::now() < next {
            if permissions.is_cancelled() {
                return Ok(cancelled_result("$fs.watch", Vec::new(), Vec::new()));
            }
            if !timeout.is_zero() && start.elapsed() >= timeout {
                return Ok(success(
                    "$fs.watch",
                    json!({"path":path_text(&root)?,"revisions":revision,"total_changes":total}),
                ));
            }
            std::thread::sleep(
                next.saturating_duration_since(Instant::now())
                    .min(Duration::from_millis(100)),
            );
        }
        let after = scan(&root, recursive, hidden, max_depth, limit, permissions)?;
        let (rows, count) = changes(&before, &after);
        if count > 0 {
            revision = revision.saturating_add(1);
            total = total.saturating_add(count);
            permissions.report_progress(json!({"phase":"watching","revision":revision,"changes":rows,"change_count":count,"total_changes":total,"truncated":count>MAX_REPORTED_CHANGES as u64}));
        }
        before = after;
    }
}
