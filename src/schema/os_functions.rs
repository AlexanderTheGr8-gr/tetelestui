//! Schema-facing OS functions. Pure functions never perform I/O; I/O is only
//! evaluated by an explicitly scheduled worker, never by the renderer.
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    env, fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

mod archive;
#[cfg(target_os = "linux")]
mod foreground;
#[cfg(windows)]
mod foreground_windows;
mod gzip;
pub(crate) mod progress;
mod transfer;
mod watch;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
mod windows_trash;

const MAX_ENTRIES: usize = 1_000_000;
const DEFAULT_ENTRIES: usize = 100_000;
const MAX_BYTES: usize = 64 * 1024 * 1024;
const DEFAULT_BYTES: usize = 4 * 1024 * 1024;

pub const PURE_FUNCTIONS: &[&str] = &[
    "$path.join",
    "$path.info",
    "$path.normalize",
    "$path.basename",
    "$path.extension",
    "$path.parent",
    "$path.ancestors",
    "$path.relative",
    "$path.is_absolute",
    "$array.unique",
    "$array.concat",
    "$text.split",
    "$text.join",
    "$text.trim",
    "$text.replace",
    "$json.encode",
    "$json.decode",
    "$format.bytes",
];

pub const IO_FUNCTIONS: &[&str] = &[
    "$fs.list",
    "$fs.search",
    "$fs.exists",
    "$fs.stat",
    "$fs.read",
    "$fs.readlink",
    "$fs.size",
    "$fs.compare",
    "$fs.hash",
    "$fs.tail",
    "$fs.access",
    "$fs.watch",
    "$fs.copy",
    "$fs.move",
    "$fs.rename",
    "$fs.delete",
    "$fs.mkdir",
    "$fs.write",
    "$fs.overwrite",
    "$fs.touch",
    "$fs.link",
    "$fs.chmod",
    "$fs.chown",
    "$fs.trash",
    "$fs.restore",
    "$fs.trash.list",
    "$os.users",
    "$os.groups",
    "$os.env",
    "$os.info",
    "$os.disks",
    "$os.metrics",
    "$os.env.set",
    "$os.env.unset",
    "$os.open",
    "$os.clipboard.read",
    "$os.clipboard.write",
    "$os.notify",
    "$process.run",
    "$process.spawn",
    "$process.interactive",
    "$process.kill",
    "$process.list",
    "$service.list",
    "$service.status",
    "$service.start",
    "$service.stop",
    "$service.restart",
    "$net.interfaces",
    "$archive.list",
    "$archive.create",
    "$archive.extract",
];

pub fn is_function(name: &str) -> bool {
    PURE_FUNCTIONS.contains(&name) || IO_FUNCTIONS.contains(&name)
}

pub fn is_io(name: &str) -> bool {
    IO_FUNCTIONS.contains(&name)
}

pub fn contains_function(value: &Value) -> bool {
    match value {
        Value::Array(items) => items.iter().any(contains_function),
        Value::Object(fields) => fields
            .iter()
            .any(|(key, value)| is_function(key) || contains_function(value)),
        _ => false,
    }
}

/// Foreground I/O is handled by the terminal host, never a worker.
pub(crate) fn contains_foreground(value: &Value) -> bool {
    match value {
        Value::Array(items) => items.iter().any(contains_foreground),
        Value::Object(fields) => fields
            .iter()
            .any(|(key, value)| key == "$process.interactive" || contains_foreground(value)),
        _ => false,
    }
}

pub(crate) fn contains_background_io(value: &Value) -> bool {
    match value {
        Value::Array(items) => items.iter().any(contains_background_io),
        Value::Object(fields) => fields.iter().any(|(key, value)| {
            (is_io(key) && key != "$process.interactive") || contains_background_io(value)
        }),
        _ => false,
    }
}

pub fn contains_io(value: &Value) -> bool {
    match value {
        Value::Array(values) => values.iter().any(contains_io),
        Value::Object(fields) => fields.iter().any(|(key, value)| {
            key != "$effect"
                && !(is_io(key) && value.get("on").is_some())
                && (is_io(key) || contains_io(value))
        }),
        _ => false,
    }
}

/// Schema-local grants for permission-requiring OS operations. Basic metadata
/// queries are available without grants; ordinary OS permissions still apply.
/// This is not a security sandbox for child processes or native plugins.
#[derive(Debug, Clone)]
pub struct OsPermissions {
    categories: BTreeSet<String>,
    cancelled: Option<Arc<AtomicBool>>,
    environment: EnvironmentOverlay,
    progress: progress::SharedProgress,
    foreground: bool,
}

pub(crate) type EnvironmentOverlay = Arc<Mutex<BTreeMap<String, Option<String>>>>;

impl Default for OsPermissions {
    fn default() -> Self {
        Self::parse("")
    }
}

impl OsPermissions {
    /// An omitted or empty app.permissions array grants no extra capabilities.
    /// The permission-free operations remain available in either case.
    pub fn from_schema(schema: &Value) -> Result<Self> {
        let Some(value) = schema.get("app").and_then(|app| app.get("permissions")) else {
            return Ok(Self::default());
        };
        let entries = value
            .as_array()
            .context("app.permissions must be an array of strings")?;
        let mut policy = Self::parse("");
        for entry in entries {
            let entry = entry
                .as_str()
                .context("app.permissions entries must be strings")?;
            let name = entry.strip_prefix('$').unwrap_or(entry);
            if !matches!(
                entry,
                "all" | "read" | "write" | "process" | "system" | "service" | "desktop"
            ) && !IO_FUNCTIONS
                .iter()
                .any(|op| op.strip_prefix('$') == Some(name))
                && !matches!(name, "file.output" | "file.append")
            {
                bail!("unknown app.permissions entry `{entry}`");
            }
            policy.categories.insert(name.to_owned());
        }
        Ok(policy)
    }

    pub fn parse(text: &str) -> Self {
        Self {
            categories: text
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.strip_prefix('$').unwrap_or(s).to_owned())
                .collect(),
            cancelled: None,
            environment: Default::default(),
            progress: Default::default(),
            foreground: false,
        }
    }

    pub(crate) fn with_cancellation(mut self, cancelled: Arc<AtomicBool>) -> Self {
        self.cancelled = Some(cancelled);
        self
    }

    pub(crate) fn with_environment(mut self, environment: EnvironmentOverlay) -> Self {
        self.environment = environment;
        self
    }

    pub(crate) fn with_progress(mut self, progress: progress::SharedProgress) -> Self {
        self.progress = progress;
        self
    }

    pub(crate) fn with_foreground(mut self) -> Self {
        self.foreground = true;
        self
    }

    fn report_progress(&self, value: Value) {
        progress::set(&self.progress, value);
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
    }

    pub(crate) fn allows_operation(&self, name: &str) -> bool {
        !requires_permission(name)
            || self.categories.contains("all")
            || self.categories.contains(capability(name))
            || self
                .categories
                .contains(name.strip_prefix('$').unwrap_or(name))
    }
}

/// Keep the default grant set explicit: new I/O operations require a grant
/// unless deliberately added here. Pure functions are evaluated separately.
pub fn requires_permission(name: &str) -> bool {
    let name = name.strip_prefix('$').unwrap_or(name);
    !matches!(
        name,
        "fs.list"
            | "fs.search"
            | "fs.exists"
            | "fs.stat"
            | "fs.readlink"
            | "fs.size"
            | "fs.access"
            | "os.info"
    )
}

pub fn capability(name: &str) -> &'static str {
    match name {
        "$fs.list" | "$fs.search" | "$fs.exists" | "$fs.stat" | "$fs.read" | "$fs.readlink"
        | "$fs.size" | "$fs.compare" | "$fs.hash" | "$fs.tail" | "$fs.access"
        | "$fs.trash.list" | "$os.env" | "$archive.list" | "$fs.watch" => "read",
        "$fs.copy" | "$fs.move" | "$fs.rename" | "$fs.delete" | "$fs.mkdir" | "$fs.write"
        | "$fs.overwrite" | "$fs.touch" | "$fs.link" | "$fs.chmod" | "$fs.chown" | "$fs.trash"
        | "$fs.restore" | "file.output" | "file.append" | "$archive.create"
        | "$archive.extract" => "write",
        "$process.run"
        | "$process.spawn"
        | "$process.interactive"
        | "process.spawn"
        | "$process.kill"
        | "$os.env.set"
        | "$os.env.unset" => "process",
        "$service.start" | "$service.stop" | "$service.restart" => "service",
        "$os.open" | "$os.clipboard.read" | "$os.clipboard.write" | "$os.notify" => "desktop",
        _ => "system",
    }
}

pub fn contains_mutation(value: &Value) -> bool {
    match value {
        Value::Array(items) => items.iter().any(contains_mutation),
        Value::Object(fields) => fields.iter().any(|(name, value)| {
            (is_io(name)
                && matches!(
                    capability(name),
                    "write" | "process" | "service" | "desktop"
                )
                && name != "$os.clipboard.read")
                || contains_mutation(value)
        }),
        _ => false,
    }
}

fn arguments(value: &Value, names: &[&str]) -> Result<Map<String, Value>> {
    if let Some(fields) = value.as_object() {
        return Ok(fields.clone());
    }
    let mut fields = Map::new();
    if names.len() == 1 {
        // A single array-valued argument (e.g. $array.unique) is not unpacked.
        fields.insert(names[0].into(), value.clone());
    } else if let Some(items) = value.as_array() {
        if items.len() > names.len() {
            bail!("too many positional arguments");
        }
        for (name, item) in names.iter().zip(items) {
            fields.insert((*name).into(), item.clone());
        }
    } else if let Some(name) = names.first() {
        fields.insert((*name).into(), value.clone());
    } else if !value.is_null() {
        bail!("this function accepts no positional arguments");
    }
    Ok(fields)
}

fn required<'a>(args: &'a Map<String, Value>, name: &str) -> Result<&'a Value> {
    args.get(name).ok_or_else(|| anyhow!("missing `{name}`"))
}

fn string<'a>(args: &'a Map<String, Value>, name: &str) -> Result<&'a str> {
    required(args, name)?
        .as_str()
        .ok_or_else(|| anyhow!("`{name}` must be a string"))
}

fn flag(args: &Map<String, Value>, name: &str, default: bool) -> Result<bool> {
    match args.get(name) {
        None => Ok(default),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| anyhow!("`{name}` must be boolean")),
    }
}

fn bound(args: &Map<String, Value>, name: &str, default: usize, max: usize) -> Result<usize> {
    match args.get(name) {
        None => Ok(default),
        Some(v) => v
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n <= max)
            .ok_or_else(|| anyhow!("`{name}` must be between 0 and {max}")),
    }
}

fn path_text(path: &Path) -> Result<String> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("path is not representable as a JSON string"))
}

fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if out.file_name().is_some_and(|name| name != "..") {
                    out.pop();
                } else if !out.has_root() {
                    out.push("..");
                }
            }
            _ => out.push(part.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

fn absolute(args: &Map<String, Value>, path: &str) -> Result<PathBuf> {
    if path.is_empty() {
        bail!("path must not be empty");
    }
    let path = PathBuf::from(path);
    if path.is_absolute() {
        return Ok(path);
    }
    let cwd = match args.get("cwd") {
        Some(v) => {
            let dir = PathBuf::from(v.as_str().ok_or_else(|| anyhow!("cwd must be a string"))?);
            if dir.is_absolute() {
                dir
            } else {
                env::current_dir()?.join(dir)
            }
        }
        None => env::current_dir()?,
    };
    let path = cwd.join(path);
    path_text(&path)?;
    Ok(path)
}

fn path_arg(args: &Map<String, Value>, key: &str) -> Result<PathBuf> {
    absolute(args, string(args, key)?)
}

fn paths_arg(args: &Map<String, Value>, key: &str) -> Result<Vec<PathBuf>> {
    let value = required(args, key)?;
    let values: Vec<&Value> = value
        .as_array()
        .map_or_else(|| vec![value], |items| items.iter().collect());
    if values.len() > MAX_ENTRIES {
        bail!("too many paths");
    }
    values
        .into_iter()
        .map(|v| {
            absolute(
                args,
                v.as_str().ok_or_else(|| anyhow!("path must be a string"))?,
            )
        })
        .collect()
}

pub fn evaluate_pure(name: &str, value: &Value) -> Result<Value> {
    match name {
        "$path.join" => {
            let parts = value
                .as_array()
                .or_else(|| value.get("parts").and_then(Value::as_array))
                .context("parts must be an array")?;
            let mut path = PathBuf::new();
            for part in parts {
                path.push(part.as_str().context("path part must be a string")?);
            }
            Ok(json!(path_text(&path)?))
        }
        "$path.relative" => {
            let args = arguments(value, &["path", "base"])?;
            let path = lexical(Path::new(string(&args, "path")?));
            let base = lexical(Path::new(string(&args, "base")?));
            // Lexical relative paths require the same root/drive and path kind.
            let p: Vec<_> = path.components().collect();
            let b: Vec<_> = base.components().collect();
            if path.is_absolute() != base.is_absolute()
                || p.first().is_some_and(|x| matches!(x, Component::Prefix(_)))
                    != b.first().is_some_and(|x| matches!(x, Component::Prefix(_)))
            {
                bail!("path and base must use the same root kind");
            }
            let common = p.iter().zip(&b).take_while(|(a, b)| a == b).count();
            if common == 0 && (path.is_absolute() || base.has_root()) {
                bail!("paths have different roots");
            }
            let mut out = PathBuf::new();
            for _ in common..b.len() {
                out.push("..");
            }
            for item in &p[common..] {
                out.push(item.as_os_str());
            }
            Ok(json!(path_text(&lexical(&out))?))
        }
        "$path.info" | "$path.normalize" | "$path.basename" | "$path.extension"
        | "$path.parent" | "$path.ancestors" | "$path.is_absolute" => {
            let args = arguments(value, &["path"])?;
            let path = Path::new(string(&args, "path")?);
            let basename = path.file_name().and_then(|v| v.to_str());
            let extension = path.extension().and_then(|v| v.to_str());
            let parent = path.parent().map(path_text).transpose()?;
            match name {
                "$path.normalize" => Ok(json!(path_text(&lexical(path))?)),
                "$path.basename" => Ok(json!(basename)),
                "$path.extension" => Ok(json!(extension)),
                "$path.parent" => Ok(json!(parent)),
                "$path.is_absolute" => Ok(json!(path.is_absolute())),
                "$path.ancestors" => Ok(json!(
                    path.ancestors()
                        .map(path_text)
                        .collect::<Result<Vec<_>>>()?
                )),
                _ => Ok(
                    json!({"path":path_text(path)?, "basename":basename,"extension":extension,"parent":parent,"absolute":path.is_absolute()}),
                ),
            }
        }
        "$array.unique" => {
            let args = arguments(value, &["items"])?;
            let items = required(&args, "items")?
                .as_array()
                .context("items must be an array")?;
            let mut seen = HashSet::new();
            Ok(Value::Array(
                items
                    .iter()
                    .filter(|v| seen.insert(v.to_string()))
                    .cloned()
                    .collect(),
            ))
        }
        "$array.concat" => {
            let items = value
                .as_array()
                .or_else(|| value.get("arrays").and_then(Value::as_array))
                .context("arrays must be an array of arrays")?;
            let mut out = Vec::new();
            for item in items {
                out.extend(
                    item.as_array()
                        .context("each member must be an array")?
                        .iter()
                        .cloned(),
                );
            }
            Ok(Value::Array(out))
        }
        "$text.split" | "$text.join" => {
            let args = arguments(value, &["value", "separator"])?;
            let sep = string(&args, "separator")?;
            if name == "$text.split" {
                Ok(json!(
                    string(&args, "value")?.split(sep).collect::<Vec<_>>()
                ))
            } else {
                let values = required(&args, "value")?
                    .as_array()
                    .context("value must be an array")?;
                let values = values
                    .iter()
                    .map(|v| v.as_str().context("each member must be a string"))
                    .collect::<Result<Vec<_>>>()?;
                Ok(json!(values.join(sep)))
            }
        }
        "$text.trim" => Ok(json!(
            value
                .as_str()
                .or_else(|| value.get("value").and_then(Value::as_str))
                .context("value must be a string")?
                .trim()
        )),
        "$text.replace" => {
            let args = arguments(value, &["value", "from", "to"])?;
            Ok(json!(
                string(&args, "value")?.replace(string(&args, "from")?, string(&args, "to")?)
            ))
        }
        "$json.encode" => Ok(json!(serde_json::to_string(value)?)),
        "$json.decode" => Ok(serde_json::from_str(
            value.as_str().context("JSON text must be a string")?,
        )?),
        "$format.bytes" => {
            let bytes = value
                .as_f64()
                .or_else(|| value.get("bytes").and_then(Value::as_f64))
                .filter(|n| *n >= 0.0 && n.is_finite())
                .context("bytes must be nonnegative")?;
            let mut size = bytes;
            let mut unit = 0;
            let units = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
            while size >= 1024.0 && unit + 1 < units.len() {
                size /= 1024.0;
                unit += 1;
            }
            Ok(json!(if unit == 0 {
                format!("{size:.0} B")
            } else {
                format!("{size:.1} {}", units[unit])
            }))
        }
        _ => bail!("unknown pure function {name}"),
    }
}

pub fn success(name: &str, data: Value) -> Value {
    json!({"ok":true,"status":"success","operation":name.trim_start_matches('$'),"data":data,"errors":[]})
}

pub fn failure(name: &str, code: &str, message: impl ToString) -> Value {
    json!({"ok":false,"status":"failed","operation":name.trim_start_matches('$'),"data":null,"errors":[{"code":code,"message":message.to_string()}]})
}

fn batch(name: &str, data: Vec<Value>, errors: Vec<Value>) -> Value {
    let status = if errors.is_empty() {
        "success"
    } else if data.is_empty() {
        "failed"
    } else {
        "partial"
    };
    json!({"ok":errors.is_empty(),"status":status,"operation":name.trim_start_matches('$'),"data":data,"errors":errors})
}

fn cancelled_result(name: &str, data: Vec<Value>, mut errors: Vec<Value>) -> Value {
    errors.push(json!({"code":"cancelled","message":"operation cancelled; completed items are not rolled back"}));
    json!({"ok":false,"status":"cancelled","operation":name.trim_start_matches('$'),"data":data,"errors":errors})
}

fn item_error(path: &Path, error: impl ToString) -> Value {
    json!({"path":path.to_string_lossy(),"code":"io_error","message":error.to_string()})
}

pub fn evaluate_io(name: &str, value: &Value, permissions: &OsPermissions) -> Value {
    if permissions.is_cancelled() {
        return cancelled_result(name, Vec::new(), Vec::new());
    }
    if !permissions.allows_operation(name) {
        return failure(
            name,
            "permission_denied",
            format!("`{name}` is not permitted by app.permissions"),
        );
    }
    if name == "$process.interactive" && !permissions.foreground {
        return failure(
            name,
            "terminal_required",
            "foreground execution requires the terminal host",
        );
    }
    match io_impl(name, value, permissions) {
        Ok(value) => value,
        Err(_) if permissions.is_cancelled() => cancelled_result(name, Vec::new(), Vec::new()),
        Err(error) => failure(name, "operation_failed", format!("{error:#}")),
    }
}

#[derive(Default)]
struct Accounts {
    users: BTreeMap<u32, String>,
    groups: BTreeMap<u32, String>,
}

#[cfg(target_os = "linux")]
fn account_lines(kind: &str) -> Result<String> {
    if let Ok(output) = checked_command("getent", &[kind]) {
        return Ok(output);
    }
    let file = if kind == "passwd" {
        "/etc/passwd"
    } else {
        "/etc/group"
    };
    Ok(fs::read_to_string(file)?)
}

impl Accounts {
    fn load() -> Self {
        #[cfg(target_os = "linux")]
        {
            let names = |kind| {
                account_lines(kind)
                    .unwrap_or_default()
                    .lines()
                    .filter_map(|line| {
                        let mut fields = line.split(':');
                        let name = fields.next()?.to_owned();
                        fields.next()?;
                        let id = fields.next()?.parse().ok()?;
                        Some((id, name))
                    })
                    .collect()
            };
            Self {
                users: names("passwd"),
                groups: names("group"),
            }
        }
        #[cfg(not(target_os = "linux"))]
        Self::default()
    }
}

fn metadata(path: &Path, follow: bool, accounts: &Accounts) -> Result<Value> {
    let meta = if follow {
        fs::metadata(path)?
    } else {
        fs::symlink_metadata(path)?
    };
    let name = path
        .file_name()
        .map(|v| v.to_str().context("non-UTF-8 name"))
        .transpose()?
        .unwrap_or("");
    let kind = if meta.file_type().is_symlink() {
        "symlink"
    } else if meta.is_dir() {
        "directory"
    } else if meta.is_file() {
        "file"
    } else {
        "other"
    };
    let modified = meta
        .modified()
        .ok()
        .map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339());
    let mut record = json!({"name":name,"path":path_text(path)?,"kind":kind,"size":meta.len(),"modified":modified,"hidden":name.starts_with('.'),"symlink":meta.file_type().is_symlink(),"readonly":meta.permissions().readonly(),"uid":null,"gid":null,"user":null,"group":null,"mode":null,"owner":null});
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        record["hidden"] = json!(name.starts_with('.') || meta.file_attributes() & 0x2 != 0);
        // Never descend into junctions or other reparse points on a scan.
        if !follow && meta.file_attributes() & 0x400 != 0 {
            record["kind"] = json!("symlink");
            record["symlink"] = json!(true);
        }
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        let uid = meta.uid();
        let gid = meta.gid();
        let user = accounts
            .users
            .get(&uid)
            .cloned()
            .unwrap_or_else(|| uid.to_string());
        let group = accounts
            .groups
            .get(&gid)
            .cloned()
            .unwrap_or_else(|| gid.to_string());
        record["uid"] = json!(uid);
        record["gid"] = json!(gid);
        record["owner"] = json!(format!("{user}:{group}"));
        record["user"] = json!(user);
        record["group"] = json!(group);
        record["mode"] = json!(format!("{:04o}", meta.mode() & 0o7777));
    }
    let _ = accounts;
    Ok(record)
}

/// Simple glob matching (* and ?) on Unicode scalar values; no shell expansion.
fn glob_matches(pattern: &str, text: &str) -> bool {
    let p: Vec<_> = pattern.chars().collect();
    let t: Vec<_> = text.chars().collect();
    let (mut i, mut j, mut star, mut retry) = (0, 0, None, 0);
    while j < t.len() {
        if i < p.len() && (p[i] == '?' || p[i] == t[j]) {
            i += 1;
            j += 1;
        } else if i < p.len() && p[i] == '*' {
            star = Some(i);
            i += 1;
            retry = j;
        } else if let Some(s) = star {
            retry += 1;
            j = retry;
            i = s + 1;
        } else {
            return false;
        }
    }
    while i < p.len() && p[i] == '*' {
        i += 1;
    }
    i == p.len()
}

fn list(name: &str, args: &Map<String, Value>, permissions: &OsPermissions) -> Result<Value> {
    let root = path_arg(args, "path")?;
    let root_metadata = fs::symlink_metadata(&root)?;
    if root_metadata.file_type().is_symlink() {
        bail!("directory root must not be a symbolic link");
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if root_metadata.file_attributes() & 0x400 != 0 {
            bail!("directory root must not be a reparse point");
        }
    }
    if !root_metadata.is_dir() {
        bail!("path must be a directory");
    }
    let root = fs::canonicalize(root)?;
    if args.contains_key("include_ancestors") {
        bail!("include_ancestors is no longer supported; use a separate direction:up scan");
    }
    let direction = match args.get("direction") {
        None => "down",
        Some(value) => value.as_str().context("direction must be up or down")?,
    };
    if !matches!(direction, "up" | "down") {
        bail!("direction must be up or down");
    }
    let recursive = flag(
        args,
        "recursive",
        direction == "down" && name == "$fs.search",
    )?;
    if direction == "up" && recursive {
        bail!("upward traversal cannot be combined with recursive:true");
    }
    let hidden = flag(args, "hidden", false)?;
    if flag(args, "follow_symlinks", false)? {
        bail!("following directory symlinks is not supported yet");
    }
    let include_root = flag(args, "include_root", false)?;
    let max_depth = bound(args, "max_depth", 128, 1024)?;
    let limit = bound(args, "limit", DEFAULT_ENTRIES, MAX_ENTRIES)?;
    let kind = match args.get("kind") {
        None => "any",
        Some(value) => value.as_str().context("kind must be a string")?,
    };
    if !matches!(kind, "any" | "file" | "directory" | "symlink" | "other") {
        bail!("invalid kind");
    }
    let pattern = args
        .get("pattern")
        .map(|value| value.as_str().context("pattern must be a string"))
        .transpose()?;
    let accounts = Accounts::load();
    let mut data = Vec::new();
    let mut errors = Vec::new();
    if direction == "up" {
        // Inspect only the directory itself (if requested) and its parent
        // chain. Never enumerate the contents of any of these directories.
        let mut visited = 0usize;
        for (depth, path) in root.ancestors().enumerate() {
            if depth == 0 && !include_root {
                continue;
            }
            if permissions.is_cancelled() {
                return Ok(cancelled_result(name, data, errors));
            }
            if depth > max_depth {
                errors.push(item_error(path, "depth limit reached"));
                break;
            }
            visited += 1;
            match metadata(path, false, &accounts) {
                Ok(row) => {
                    if (kind == "any" || row["kind"] == kind)
                        && (hidden || row["hidden"] != true)
                        && pattern.is_none_or(|p| {
                            row["name"]
                                .as_str()
                                .is_some_and(|name| glob_matches(p, name))
                        })
                    {
                        if data.len() >= limit {
                            errors.push(item_error(path, "entry limit reached"));
                            break;
                        }
                        data.push(row);
                    }
                }
                Err(error) => errors.push(item_error(path, error)),
            }
        }
        data.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
        permissions.report_progress(
            json!({"phase":"scanning","completed":visited,"total":null,"unit":"entries"}),
        );
        return Ok(batch(name, data, errors));
    }
    if include_root {
        if data.len() >= limit {
            errors.push(item_error(&root, "entry limit reached"));
            return Ok(batch(name, data, errors));
        }
        match metadata(&root, false, &accounts) {
            Ok(row) => data.push(row),
            Err(error) => errors.push(item_error(&root, error)),
        }
    }
    let mut todo = vec![(root.clone(), 0usize)];
    let mut visited = 0usize;
    'walk: while let Some((dir, depth)) = todo.pop() {
        if permissions.is_cancelled() {
            return Ok(cancelled_result(name, data, errors));
        }
        if depth >= max_depth {
            errors.push(item_error(&dir, "depth limit reached"));
            continue;
        }
        let entries = match fs::read_dir(&dir) {
            Ok(v) => v,
            Err(e) => {
                errors.push(item_error(&dir, e));
                continue;
            }
        };
        for entry in entries {
            if permissions.is_cancelled() {
                return Ok(cancelled_result(name, data, errors));
            }
            visited += 1;
            if visited % 128 == 0 {
                permissions.report_progress(
                    json!({"phase":"scanning","completed":visited,"total":null,"unit":"entries"}),
                );
            }
            if visited > MAX_ENTRIES {
                errors.push(item_error(&dir, "scan entry limit reached"));
                break 'walk;
            }
            let entry = match entry {
                Ok(v) => v,
                Err(e) => {
                    errors.push(item_error(&dir, e));
                    continue;
                }
            };
            let path = entry.path();
            let file_name = entry.file_name();
            let Some(file_name) = file_name.to_str() else {
                errors.push(item_error(&path, "non-UTF-8 filename"));
                continue;
            };
            if !hidden && file_name.starts_with('.') {
                continue;
            }
            match metadata(&path, false, &accounts) {
                Ok(row) => {
                    if !hidden && row["hidden"] == true {
                        continue;
                    }
                    if recursive && row["kind"] == "directory" {
                        todo.push((path.clone(), depth + 1));
                    }
                    if (kind == "any" || row["kind"] == kind)
                        && pattern.is_none_or(|p| glob_matches(p, file_name))
                    {
                        // `limit` counts matching records, not visited entries.
                        // A full result is only truncated when another match exists.
                        if data.len() >= limit {
                            errors.push(item_error(&path, "entry limit reached"));
                            break 'walk;
                        }
                        data.push(row);
                    }
                }
                Err(e) => errors.push(item_error(&path, e)),
            }
        }
    }
    data.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    permissions.report_progress(
        json!({"phase":"scanning","completed":visited,"total":null,"unit":"entries"}),
    );
    Ok(batch(name, data, errors))
}

fn read_bounded(path: &Path, max: usize, permissions: &OsPermissions) -> Result<Vec<u8>> {
    if !fs::metadata(path)?.is_file() {
        bail!("read requires a regular file");
    }
    let file = fs::File::open(path)?;
    let total = file.metadata()?.len().min(max as u64 + 1);
    let mut input = file.take(max as u64 + 1);
    let mut output = Vec::new();
    progress::copy_chunks(&mut input, &mut output, total, "reading", path, permissions)?;
    if output.len() > max {
        bail!("file exceeds max_bytes ({max})");
    }
    Ok(output)
}

fn regular_or_missing(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(()),
        Ok(_) => bail!("destination must be a regular file, not a directory or symbolic link"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

fn directory_size(path: &Path, recursive: bool, permissions: &OsPermissions) -> Result<u64> {
    fn traversable_directory(meta: &fs::Metadata) -> bool {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return false;
            }
        }
        meta.is_dir()
    }
    let meta = fs::symlink_metadata(path)?;
    if !traversable_directory(&meta) {
        permissions.report_progress(json!({"phase":"measuring","completed":1,"total":1,"unit":"entries","bytes":meta.len()}));
        return Ok(meta.len());
    }
    if !recursive {
        bail!("directory size requires recursive:true");
    }
    let mut count = 0usize;
    let mut total = 0u64;
    let mut pending = vec![path.to_path_buf()];
    while let Some(dir) = pending.pop() {
        if permissions.is_cancelled() {
            bail!("directory size cancelled");
        }
        for entry in fs::read_dir(dir)? {
            if permissions.is_cancelled() {
                bail!("directory size cancelled");
            }
            let path = entry?.path();
            count += 1;
            if count > MAX_ENTRIES {
                bail!("directory size entry limit reached");
            }
            let meta = fs::symlink_metadata(&path)?;
            if traversable_directory(&meta) {
                pending.push(path);
            } else {
                total = total.saturating_add(meta.len());
            }
            if count % 128 == 0 {
                permissions.report_progress(json!({"phase":"measuring","completed":count,"total":null,"unit":"entries","bytes":total}));
            }
        }
    }
    permissions.report_progress(
        json!({"phase":"measuring","completed":count,"total":count,"unit":"entries","bytes":total}),
    );
    Ok(total)
}

fn copy_tree(
    from: &Path,
    to: &Path,
    recursive: bool,
    replace: bool,
    depth: usize,
    permissions: &OsPermissions,
) -> Result<()> {
    if permissions.is_cancelled() {
        bail!("copy cancelled");
    }
    if depth > 128 {
        bail!("copy depth limit reached");
    }
    let meta = fs::symlink_metadata(from)?;
    if meta.file_type().is_symlink() {
        bail!("copy does not follow symbolic links");
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            bail!("copy does not follow reparse points");
        }
    }
    if meta.is_dir() {
        if !recursive {
            bail!("directory copy requires recursive:true");
        }
        fs::create_dir(to)?; // no directory merges / destructive replacement
        for entry in fs::read_dir(from)? {
            if permissions.is_cancelled() {
                bail!("copy cancelled");
            }
            let entry = entry?;
            copy_tree(
                &entry.path(),
                &to.join(entry.file_name()),
                true,
                false,
                depth + 1,
                permissions,
            )?;
        }
    } else if meta.is_file() {
        transfer::copy_file(from, to, replace, permissions)?;
    } else {
        bail!("source must be a regular file or directory");
    }
    Ok(())
}

fn destination(path: PathBuf, policy: &str) -> Result<Option<PathBuf>> {
    let exists = |p: &Path| fs::symlink_metadata(p).is_ok();
    if !exists(&path) {
        return Ok(Some(path));
    }
    match policy {
        "skip" => Ok(None),
        "replace" => {
            regular_or_missing(&path)?;
            Ok(Some(path))
        }
        "unique" => {
            let name = path
                .file_name()
                .and_then(|v| v.to_str())
                .context("destination filename")?;
            for i in 1..=10000 {
                let candidate = path.with_file_name(format!("{name}.{i}"));
                if !exists(&candidate) {
                    return Ok(Some(candidate));
                }
            }
            bail!("unique destination limit reached");
        }
        "error" => bail!("destination already exists"),
        _ => bail!("invalid on_conflict policy"),
    }
}

fn transfer(name: &str, args: &Map<String, Value>, permissions: &OsPermissions) -> Result<Value> {
    let sources = paths_arg(args, "from")?;
    let to = if name == "$fs.rename" {
        None
    } else {
        Some(path_arg(args, "to")?)
    };
    if let Some(to) = &to {
        if !fs::symlink_metadata(to)?.is_dir() {
            bail!("to must be an existing directory (not a symlink)");
        }
    }
    let policy = args
        .get("on_conflict")
        .and_then(Value::as_str)
        .unwrap_or("error");
    if !matches!(policy, "error" | "skip" | "replace" | "unique") {
        bail!("invalid on_conflict policy");
    }
    let recursive = flag(args, "recursive", false)?;
    let mut data = Vec::new();
    let mut errors = Vec::new();
    let total = sources.len();
    for (index, from) in sources.into_iter().enumerate() {
        if permissions.is_cancelled() {
            return Ok(cancelled_result(name, data, errors));
        }
        let result = (|| -> Result<Value> {
            let basename = from.file_name().context("source must have a basename")?;
            let target = if let Some(to) = &to {
                to.join(basename)
            } else {
                let new_name = string(args, "name")?;
                let mut components = Path::new(new_name).components();
                if !matches!(components.next(), Some(Component::Normal(_)))
                    || components.next().is_some()
                    || new_name.contains('/')
                    || new_name.contains('\\')
                {
                    bail!("name must be one basename");
                }
                from.with_file_name(new_name)
            };
            if from == target
                || (target.exists()
                    && fs::canonicalize(&from).ok() == fs::canonicalize(&target).ok())
            {
                bail!("source and destination are identical");
            }
            if fs::symlink_metadata(&from)?.is_dir() {
                let parent = target.parent().context("target parent")?;
                if fs::canonicalize(parent)?.starts_with(fs::canonicalize(&from)?) {
                    bail!("cannot move/copy a directory inside itself");
                }
            }
            let Some(target) = destination(target, policy)? else {
                return Ok(json!({"from":path_text(&from)?,"ok":true,"skipped":true}));
            };
            if name == "$fs.copy" {
                copy_tree(
                    &from,
                    &target,
                    recursive,
                    policy == "replace",
                    0,
                    permissions,
                )?;
            } else if let Err(error) = fs::rename(&from, &target) {
                if name == "$fs.move" && transfer::cross_device(&error) {
                    transfer::move_file(&from, &target, policy == "replace", permissions)?;
                } else {
                    return Err(error.into());
                }
            }
            Ok(json!({"from":path_text(&from)?,"to":path_text(&target)?,"ok":true}))
        })();
        match result {
            Ok(v) => data.push(v),
            Err(e) => errors.push(item_error(&from, e)),
        }
        permissions.report_progress(
            json!({"phase":"transferring","completed":index+1,"total":total,"unit":"paths"}),
        );
        if permissions.is_cancelled() {
            return Ok(cancelled_result(name, data, errors));
        }
    }
    Ok(batch(name, data, errors))
}

#[cfg(target_os = "linux")]
fn optional_id(value: Option<&Value>, names: &BTreeMap<u32, String>) -> Result<Option<u32>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.is_empty() => Ok(None),
        Some(v) => {
            let id = v
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .or_else(|| {
                    v.as_str().and_then(|s| {
                        s.parse().ok().or_else(|| {
                            names
                                .iter()
                                .find_map(|(id, name)| (name == s).then_some(*id))
                        })
                    })
                })
                .filter(|n| *n != u32::MAX)
                .context("unknown or invalid account ID/name")?;
            Ok(Some(id))
        }
    }
}

fn mutate_paths(
    name: &str,
    args: &Map<String, Value>,
    permissions: &OsPermissions,
) -> Result<Value> {
    let paths = paths_arg(args, "path")?;
    let recursive = flag(args, "recursive", false)?;
    if recursive && name != "$fs.delete" {
        bail!("recursive mutation requires an explicit list of paths for this function");
    }
    #[cfg(target_os = "linux")]
    let owners = if name == "$fs.chown" {
        let needs_names = [args.get("user"), args.get("group")]
            .into_iter()
            .flatten()
            .any(|v| {
                v.as_str()
                    .is_some_and(|s| !s.is_empty() && s.parse::<u32>().is_err())
            });
        let accounts = if needs_names {
            Accounts::load()
        } else {
            Accounts::default()
        };
        Some((
            optional_id(args.get("user"), &accounts.users)?,
            optional_id(args.get("group"), &accounts.groups)?,
        ))
    } else {
        None
    };
    let mut data = Vec::new();
    let mut errors = Vec::new();
    let total = paths.len();
    for (index, path) in paths.into_iter().enumerate() {
        if permissions.is_cancelled() {
            return Ok(cancelled_result(name, data, errors));
        }
        let result = (|| -> Result<()> {
            match name {
                "$fs.delete" => {
                    let meta = fs::symlink_metadata(&path)?;
                    if meta.is_dir() {
                        if fs::canonicalize(&path)?.parent().is_none() {
                            bail!("refusing to delete filesystem root");
                        }
                        if recursive {
                            fs::remove_dir_all(&path)?;
                        } else {
                            fs::remove_dir(&path)?;
                        }
                    } else {
                        fs::remove_file(&path)?;
                    }
                }
                "$fs.mkdir" => {
                    if flag(args, "parents", false)? {
                        fs::create_dir_all(&path)?;
                    } else {
                        fs::create_dir(&path)?;
                    }
                }
                "$fs.touch" => {
                    regular_or_missing(&path)?;
                    let file = fs::OpenOptions::new()
                        .write(true)
                        .create(true)
                        .truncate(false)
                        .open(&path)?;
                    file.set_modified(std::time::SystemTime::now())?;
                }
                "$fs.chmod" => {
                    #[cfg(target_os = "linux")]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let mode = u32::from_str_radix(string(args, "mode")?, 8)?;
                        if mode > 0o7777 {
                            bail!("mode exceeds 07777");
                        }
                        if fs::symlink_metadata(&path)?.file_type().is_symlink() {
                            bail!("chmod does not follow symlinks");
                        }
                        fs::set_permissions(&path, fs::Permissions::from_mode(mode))?;
                    }
                    #[cfg(not(target_os = "linux"))]
                    bail!("POSIX chmod is Linux-only");
                }
                "$fs.chown" => {
                    #[cfg(target_os = "linux")]
                    {
                        let (uid, gid) = owners.context("ownership arguments")?;
                        if uid.is_some() || gid.is_some() {
                            std::os::unix::fs::lchown(&path, uid, gid)?;
                        }
                    }
                    #[cfg(not(target_os = "linux"))]
                    bail!("POSIX chown is Linux-only");
                }
                "$fs.trash" => {
                    #[cfg(target_os = "linux")]
                    {
                        checked_command("gio", &["trash", "--", &path_text(&path)?])?;
                    }
                    #[cfg(windows)]
                    windows_trash::trash(&path)?;
                    #[cfg(not(any(target_os = "linux", windows)))]
                    bail!("system trash is not implemented on this platform");
                }
                _ => bail!("unsupported path mutation"),
            }
            Ok(())
        })();
        match result {
            Ok(()) => data.push(json!({"path":path_text(&path)?,"ok":true})),
            Err(e) => errors.push(item_error(&path, e)),
        }
        permissions.report_progress(
            json!({"phase":"mutating","completed":index+1,"total":total,"unit":"paths"}),
        );
    }
    Ok(batch(name, data, errors))
}

fn checked_command(program: &str, args: &[&str]) -> Result<String> {
    let args = arguments(
        &json!({"program":program,"args":args,"timeout_ms":10000,"max_output_bytes":MAX_BYTES}),
        &["program", "args"],
    )?;
    let out = process("$process.run", &args, &OsPermissions::default())?;
    if out["ok"] != true {
        bail!(
            "{program} failed: {} {}",
            out["errors"],
            out["data"]["stderr"]
        );
    }
    if out["data"]["truncated"] == true {
        bail!("{program} output too large or incomplete");
    }
    Ok(out["data"]["stdout"]
        .as_str()
        .unwrap_or_default()
        .to_owned())
}

fn process(name: &str, args: &Map<String, Value>, permissions: &OsPermissions) -> Result<Value> {
    let mut cmd = Command::new(string(args, "program")?);
    for (key, value) in permissions
        .environment
        .lock()
        .map_err(|_| anyhow!("environment lock poisoned"))?
        .iter()
    {
        if let Some(value) = value {
            cmd.env(key, value);
        } else {
            cmd.env_remove(key);
        }
    }
    if let Some(items) = args.get("args") {
        for arg in items.as_array().context("args must be an array")? {
            cmd.arg(arg.as_str().context("process argument must be a string")?);
        }
    }
    if let Some(cwd) = args.get("cwd") {
        cmd.current_dir(cwd.as_str().context("cwd must be a string")?);
    }
    if let Some(env) = args.get("env") {
        for (key, value) in env.as_object().context("env must be an object")? {
            if value.is_null() {
                cmd.env_remove(key);
            } else {
                cmd.env(
                    key,
                    value
                        .as_str()
                        .context("environment value must be a string or null")?,
                );
            }
        }
    }
    if name == "$process.interactive" {
        #[cfg(target_os = "linux")]
        return foreground::run(cmd, args, permissions);
        #[cfg(windows)]
        return foreground_windows::run(cmd, args, permissions);
        #[cfg(not(any(target_os = "linux", windows)))]
        bail!("foreground interactive execution is supported on Linux and Windows");
    }
    let streaming = flag(args, "stream", false)?;
    if name == "$process.spawn" {
        if streaming {
            bail!("stream is only supported by $process.run");
        }
        let mut child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let pid = child.id();
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        return Ok(success(name, json!({"pid":pid})));
    }
    let timeout = Duration::from_millis(bound(args, "timeout_ms", 30000, 3600000)? as u64);
    let max = bound(args, "max_output_bytes", DEFAULT_BYTES, MAX_BYTES)?;
    let stdin = args
        .get("stdin")
        .map(|v| v.as_str().context("stdin must be a string"))
        .transpose()?
        .map(str::to_owned);
    let mut child = cmd
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(input) = stdin {
        if let Some(mut pipe) = child.stdin.take() {
            std::thread::spawn(move || {
                let _ = pipe.write_all(input.as_bytes());
            });
        }
    }
    fn drain(
        mut reader: impl Read,
        max: usize,
        stream: Option<(progress::SharedProgress, bool)>,
    ) -> std::io::Result<(Vec<u8>, bool)> {
        let mut bytes = Vec::new();
        let mut buf = [0; 8192];
        let mut truncated = false;
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            if let Some((progress, stdout)) = &stream {
                progress::stream_chunk(progress, *stdout, &buf[..n]);
            }
            let keep = n.min(max.saturating_sub(bytes.len()));
            bytes.extend_from_slice(&buf[..keep]);
            truncated |= keep < n;
        }
        Ok((bytes, truncated))
    }
    let stdout = child.stdout.take().context("stdout pipe")?;
    let stderr = child.stderr.take().context("stderr pipe")?;
    if streaming {
        progress::begin_stream(&permissions.progress);
    }
    let stdout_progress = streaming.then(|| (permissions.progress.clone(), true));
    let stderr_progress = streaming.then(|| (permissions.progress.clone(), false));
    let out = std::thread::spawn(move || drain(stdout, max, stdout_progress));
    let err = std::thread::spawn(move || drain(stderr, max, stderr_progress));
    let start = Instant::now();
    let (status, timed_out, cancelled) = loop {
        if let Some(status) = child.try_wait()? {
            break (status, false, false);
        }
        if permissions.is_cancelled() {
            let _ = child.kill();
            break (child.wait()?, false, true);
        }
        if start.elapsed() >= timeout {
            let _ = child.kill();
            break (child.wait()?, true, false);
        }
        std::thread::sleep(Duration::from_millis(15));
    };
    // A descendant may retain an inherited pipe after the direct child exits.
    // Do not wait indefinitely for that descendant: detach its reader instead.
    let drain_deadline = Instant::now() + Duration::from_millis(500);
    while (!out.is_finished() || !err.is_finished()) && Instant::now() < drain_deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    let (out, ot) = if out.is_finished() {
        out.join().map_err(|_| anyhow!("stdout reader failed"))??
    } else {
        (Vec::new(), true)
    };
    let (err, et) = if err.is_finished() {
        err.join().map_err(|_| anyhow!("stderr reader failed"))??
    } else {
        (Vec::new(), true)
    };
    let data = json!({"stdout":String::from_utf8_lossy(&out),"stderr":String::from_utf8_lossy(&err),"exit_code":status.code(),"truncated":ot||et});
    if timed_out || cancelled || !status.success() {
        let mut v = failure(
            name,
            if cancelled {
                "cancelled"
            } else if timed_out {
                "timeout"
            } else {
                "exit_status"
            },
            if cancelled {
                "process cancelled"
            } else if timed_out {
                "process timed out"
            } else {
                "process exited unsuccessfully"
            },
        );
        v["data"] = data;
        if timed_out {
            v["status"] = json!("timed_out");
        }
        if cancelled {
            v["status"] = json!("cancelled");
        }
        Ok(v)
    } else {
        Ok(success(name, data))
    }
}

fn io_impl(name: &str, value: &Value, permissions: &OsPermissions) -> Result<Value> {
    let data = match name {
        "$archive.list" | "$archive.create" | "$archive.extract" => {
            return archive::run(name, value, permissions);
        }
        "$fs.list" | "$fs.search" => return list(name, &arguments(value, &["path"])?, permissions),
        "$fs.watch" => return watch::run(value, permissions),
        "$fs.copy" | "$fs.move" => {
            return transfer(name, &arguments(value, &["from", "to"])?, permissions);
        }
        "$fs.rename" => return transfer(name, &arguments(value, &["from", "name"])?, permissions),
        "$fs.delete" | "$fs.mkdir" | "$fs.touch" | "$fs.trash" => {
            return mutate_paths(name, &arguments(value, &["path"])?, permissions);
        }
        "$fs.chmod" => {
            return mutate_paths(name, &arguments(value, &["path", "mode"])?, permissions);
        }
        "$fs.chown" => {
            return mutate_paths(
                name,
                &arguments(value, &["path", "user", "group"])?,
                permissions,
            );
        }
        "$fs.exists" | "$fs.stat" | "$fs.read" | "$fs.readlink" | "$fs.size" | "$fs.hash"
        | "$fs.tail" | "$fs.access" => {
            let args = arguments(value, &["path"])?;
            let path = path_arg(&args, "path")?;
            match name {
                "$fs.exists" => match fs::symlink_metadata(path) {
                    Ok(_) => json!(true),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!(false),
                    Err(e) => return Err(e.into()),
                },
                "$fs.stat" => metadata(
                    &path,
                    flag(&args, "follow_symlinks", false)?,
                    &Accounts::load(),
                )?,
                "$fs.read" => json!(String::from_utf8(read_bounded(
                    &path,
                    bound(&args, "max_bytes", DEFAULT_BYTES, MAX_BYTES)?,
                    permissions
                )?)?),
                "$fs.readlink" => json!(path_text(&fs::read_link(path)?)?),
                "$fs.size" => json!(directory_size(
                    &path,
                    flag(&args, "recursive", false)?,
                    permissions
                )?),
                "$fs.hash" => {
                    #[cfg(target_os = "linux")]
                    {
                        if !fs::metadata(&path)?.is_file() {
                            bail!("hash requires a regular file");
                        }
                        let s =
                            checked_command("sha256sum", &["--zero", "--", &path_text(&path)?])?;
                        json!(s.split_whitespace().next().context("hash missing")?)
                    }
                    #[cfg(windows)]
                    {
                        windows::hash(&path, permissions)?
                    }
                    #[cfg(not(any(target_os = "linux", windows)))]
                    bail!("SHA-256 backend is not implemented on this platform");
                }
                "$fs.tail" => {
                    let text = String::from_utf8(read_bounded(
                        &path,
                        bound(&args, "max_bytes", DEFAULT_BYTES, MAX_BYTES)?,
                        permissions,
                    )?)?;
                    let count = bound(&args, "lines", 50, 100000)?;
                    let lines: Vec<_> = text.lines().collect();
                    json!(lines[lines.len().saturating_sub(count)..])
                }
                "$fs.access" => {
                    #[cfg(target_os = "linux")]
                    {
                        let mode = string(&args, "mode")?;
                        let flag = match mode {
                            "read" => "-r",
                            "write" => "-w",
                            "execute" => "-x",
                            _ => bail!("invalid access mode"),
                        };
                        json!(Command::new("test").arg(flag).arg(path).status()?.success())
                    }
                    #[cfg(windows)]
                    {
                        windows::access(&path, string(&args, "mode")?)?
                    }
                    #[cfg(not(any(target_os = "linux", windows)))]
                    bail!("access query is not implemented on this platform");
                }
                _ => unreachable!(),
            }
        }
        "$fs.compare" => {
            let args = arguments(value, &["left", "right"])?;
            let left_path = path_arg(&args, "left")?;
            let right_path = path_arg(&args, "right")?;
            if !fs::metadata(&left_path)?.is_file() || !fs::metadata(&right_path)?.is_file() {
                bail!("compare requires regular files");
            }
            let mut left = fs::File::open(&left_path)?;
            let mut right = fs::File::open(&right_path)?;
            let size = left.metadata()?.len();
            if size != right.metadata()?.len() {
                json!(false)
            } else {
                let mut a = [0u8; 65536];
                let mut b = [0u8; 65536];
                let mut completed = 0u64;
                let equal = loop {
                    if permissions.is_cancelled() {
                        bail!("comparison cancelled");
                    }
                    if completed == size {
                        // Both files must still end where their metadata said.
                        if left.read(&mut a[..1])? != 0 || right.read(&mut b[..1])? != 0 {
                            bail!("file size changed during comparison");
                        }
                        permissions.report_progress(json!({"phase":"comparing","completed":completed,"total":size,"unit":"bytes"}));
                        break true;
                    }
                    let n = (size - completed).min(a.len() as u64) as usize;
                    left.read_exact(&mut a[..n])?;
                    right.read_exact(&mut b[..n])?;
                    completed += n as u64;
                    permissions.report_progress(json!({"phase":"comparing","completed":completed,"total":size,"unit":"bytes"}));
                    if a[..n] != b[..n] {
                        break false;
                    }
                };
                json!(equal)
            }
        }
        "$fs.write" | "$fs.overwrite" => {
            let args = arguments(value, &["path", "text"])?;
            let path = path_arg(&args, "path")?;
            regular_or_missing(&path)?;
            let text = string(&args, "text")?;
            let mut file = fs::OpenOptions::new()
                .create(true)
                .write(true)
                .append(name == "$fs.write")
                .truncate(name == "$fs.overwrite")
                .open(&path)?;
            file.write_all(text.as_bytes())?;
            json!({"path":path_text(&path)?,"bytes":text.len()})
        }
        "$fs.link" => {
            let args = arguments(value, &["from", "to"])?;
            let from = path_arg(&args, "from")?;
            let to = path_arg(&args, "to")?;
            if flag(&args, "hard", false)? {
                fs::hard_link(from, &to)?;
            } else {
                #[cfg(unix)]
                std::os::unix::fs::symlink(from, &to)?;
                #[cfg(windows)]
                {
                    if from.is_dir() {
                        std::os::windows::fs::symlink_dir(from, &to)?;
                    } else {
                        std::os::windows::fs::symlink_file(from, &to)?;
                    }
                }
                #[cfg(not(any(unix, windows)))]
                bail!("symbolic links unsupported");
            }
            json!({"path":path_text(&to)?})
        }
        "$fs.trash.list" | "$fs.restore" => {
            #[cfg(target_os = "linux")]
            {
                if name == "$fs.trash.list" {
                    json!(checked_command("gio", &["trash", "--list"])?)
                } else {
                    let args = arguments(value, &["id"])?;
                    let id = string(&args, "id")?;
                    if !id.starts_with("trash:///") {
                        bail!("restore ID must be a trash:/// URI");
                    }
                    checked_command("gio", &["trash", "--restore", "--", id])?;
                    json!(id)
                }
            }
            #[cfg(windows)]
            {
                windows::trash_query(name, value, permissions)?
            }
            #[cfg(not(any(target_os = "linux", windows)))]
            bail!("system trash is not implemented on this platform");
        }
        "$os.env" => {
            let args = arguments(value, &["name"])?;
            let key = string(&args, "name")?;
            let overlay = permissions
                .environment
                .lock()
                .map_err(|_| anyhow!("environment lock poisoned"))?;
            json!(
                overlay
                    .get(key)
                    .cloned()
                    .unwrap_or_else(|| env::var(key).ok())
            )
        }
        "$os.env.set" | "$os.env.unset" => {
            let args = arguments(
                value,
                if name == "$os.env.set" {
                    &["name", "value"][..]
                } else {
                    &["name"][..]
                },
            )?;
            let key = string(&args, "name")?;
            if key.is_empty() || key.contains('=') || key.contains('\0') {
                bail!("invalid environment variable name");
            }
            let val = if name == "$os.env.unset" {
                None
            } else {
                let value = required(&args, "value")?;
                if value.is_null() {
                    None
                } else {
                    Some(
                        value
                            .as_str()
                            .context("environment value must be a string or null")?
                            .to_owned(),
                    )
                }
            };
            if val.as_deref().is_some_and(|v| v.contains('\0')) {
                bail!("invalid environment value");
            }
            permissions
                .environment
                .lock()
                .map_err(|_| anyhow!("environment lock poisoned"))?
                .insert(key.to_owned(), val.clone());
            json!({"name":key,"value":val})
        }
        "$os.info" => {
            json!({"os":env::consts::OS,"arch":env::consts::ARCH,"hostname":env::var("HOSTNAME").or_else(|_|env::var("COMPUTERNAME")).ok(),"user":env::var("USER").or_else(|_|env::var("USERNAME")).ok(),"cwd":path_text(&env::current_dir()?)?})
        }
        "$os.users" | "$os.groups" => {
            #[cfg(target_os = "linux")]
            {
                let kind = if name == "$os.users" {
                    "passwd"
                } else {
                    "group"
                };
                let text = account_lines(kind)?;
                Value::Array(text.lines().filter_map(|line| {
                    let f:Vec<_>=line.split(':').collect();
                    if kind=="passwd" && f.len()>=7 {Some(json!({"name":f[0],"uid":f[2].parse::<u32>().ok()?,"gid":f[3].parse::<u32>().ok()?,"home":f[5],"shell":f[6]}))}
                    else if kind=="group" && f.len()>=4 {Some(json!({"name":f[0],"gid":f[2].parse::<u32>().ok()?,"members":f[3].split(',').filter(|s|!s.is_empty()).collect::<Vec<_>>()}))} else {None}
                }).collect())
            }
            #[cfg(windows)]
            {
                windows::query(name, value, permissions)?
            }
            #[cfg(not(any(target_os = "linux", windows)))]
            bail!("account query backend is not implemented on this platform");
        }
        "$process.run" | "$process.spawn" | "$process.interactive" => {
            return process(name, &arguments(value, &["program", "args"])?, permissions);
        }
        "$process.kill" => {
            let args = arguments(value, &["pid", "signal"])?;
            let pid = required(&args, "pid")?
                .as_u64()
                .filter(|n| *n > 1 && *n <= i32::MAX as u64)
                .context("pid must be greater than 1")?;
            #[cfg(target_os = "linux")]
            {
                let signal = args.get("signal").and_then(Value::as_str).unwrap_or("TERM");
                if !matches!(signal, "TERM" | "KILL" | "INT" | "HUP") {
                    bail!("unsupported signal");
                }
                checked_command("kill", &[&format!("-{signal}"), "--", &pid.to_string()])?;
            }
            #[cfg(windows)]
            {
                checked_command("taskkill", &["/PID", &pid.to_string()])?;
            }
            #[cfg(not(any(target_os = "linux", windows)))]
            bail!("process termination unsupported");
            json!({"pid":pid})
        }
        "$os.disks" | "$os.metrics" | "$process.list" | "$net.interfaces" | "$service.list"
        | "$service.status" | "$service.start" | "$service.stop" | "$service.restart" => {
            #[cfg(target_os = "linux")]
            {
                match name {
                    "$os.disks" => {
                        let text = checked_command("df", &["-Pk"])?;
                        Value::Array(text.lines().skip(1).filter_map(|line| { let f:Vec<_>=line.split_whitespace().collect(); if f.len()<6 {return None;} Some(json!({"filesystem":f[0],"total":f[1].parse::<u64>().ok()?.saturating_mul(1024),"used":f[2].parse::<u64>().ok()?.saturating_mul(1024),"free":f[3].parse::<u64>().ok()?.saturating_mul(1024),"mount":f[5..].join(" ")})) }).collect())
                    }
                    "$os.metrics" => {
                        json!({"loadavg":fs::read_to_string("/proc/loadavg")?,"meminfo":fs::read_to_string("/proc/meminfo")?,"cpu_count":std::thread::available_parallelism().ok().map(|n|n.get())})
                    }
                    "$process.list" => {
                        let mut rows = Vec::new();
                        for item in fs::read_dir("/proc")? {
                            let Ok(item) = item else { continue };
                            let Some(pid) = item
                                .file_name()
                                .to_str()
                                .and_then(|s| s.parse::<u32>().ok())
                            else {
                                continue;
                            };
                            let Ok(comm) = fs::read_to_string(item.path().join("comm")) else {
                                continue;
                            };
                            rows.push(json!({"pid":pid,"name":comm.trim()}));
                        }
                        rows.sort_by_key(|row| row["pid"].as_u64());
                        Value::Array(rows)
                    }
                    "$net.interfaces" => {
                        serde_json::from_str(&checked_command("ip", &["-j", "address", "show"])?)?
                    }
                    "$service.list" => json!(
                        checked_command(
                            "systemctl",
                            &[
                                "list-units",
                                "--type=service",
                                "--all",
                                "--no-pager",
                                "--no-legend"
                            ]
                        )?
                        .lines()
                        .collect::<Vec<_>>()
                    ),
                    _ => {
                        let args = arguments(value, &["name"])?;
                        let service = string(&args, "name")?;
                        let verb = name.rsplit('.').next().unwrap_or("status");
                        json!(checked_command(
                            "systemctl",
                            &[verb, "--no-pager", "--", service]
                        )?)
                    }
                }
            }
            #[cfg(windows)]
            {
                windows::query(name, value, permissions)?
            }
            #[cfg(not(any(target_os = "linux", windows)))]
            bail!("system query/control backend is not implemented on this platform");
        }
        "$os.open" | "$os.clipboard.read" | "$os.clipboard.write" | "$os.notify" => {
            #[cfg(target_os = "linux")]
            {
                match name {
                    "$os.open" => {
                        let args = arguments(value, &["target"])?;
                        let target = string(&args, "target")?;
                        // URLs are limited to HTTP(S); other strings are paths.
                        let target =
                            if target.starts_with("https://") || target.starts_with("http://") {
                                target.to_owned()
                            } else {
                                path_text(&absolute(&args, target)?)?
                            };
                        let mut child = Command::new("xdg-open")
                            .arg(target)
                            .stdin(Stdio::null())
                            .stdout(Stdio::null())
                            .stderr(Stdio::null())
                            .spawn()?;
                        std::thread::spawn(move || {
                            let _ = child.wait();
                        });
                        json!(true)
                    }
                    "$os.clipboard.read" => json!(checked_command("wl-paste", &["--no-newline"])?),
                    "$os.clipboard.write" => {
                        let args = arguments(value, &["text"])?;
                        let mut child = Command::new("wl-copy")
                            .stdin(Stdio::piped())
                            .stdout(Stdio::null())
                            .stderr(Stdio::null())
                            .spawn()?;
                        child
                            .stdin
                            .take()
                            .context("clipboard pipe")?
                            .write_all(string(&args, "text")?.as_bytes())?;
                        if !child.wait()?.success() {
                            bail!("clipboard write failed");
                        }
                        json!(true)
                    }
                    _ => {
                        let args = arguments(value, &["title", "message"])?;
                        checked_command(
                            "notify-send",
                            &["--", string(&args, "title")?, string(&args, "message")?],
                        )?;
                        json!(true)
                    }
                }
            }
            #[cfg(windows)]
            {
                windows::query(name, value, permissions)?
            }
            #[cfg(not(any(target_os = "linux", windows)))]
            bail!("desktop backend is not implemented on this platform");
        }
        _ => bail!("unsupported I/O function {name}"),
    };
    Ok(success(name, data))
}
