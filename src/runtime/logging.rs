//! Optional application diagnostic file (`app.logs`).
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

fn log_path(schema: &Value) -> Result<Option<&Path>> {
    match schema.get("app").and_then(|app| app.get("logs")) {
        None | Some(Value::Null | Value::Bool(false)) => Ok(None),
        Some(Value::String(path)) if !path.trim().is_empty() => Ok(Some(Path::new(path))),
        _ => bail!("app.logs must be a nonempty file path, false, or null"),
    }
}

pub(crate) fn initialize(schema: &Value) -> Result<()> {
    let Some(path) = log_path(schema)? else {
        return Ok(());
    };
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("cannot create log directory {}", parent.display()))?;
    }
    write(schema, "info", "application started")
}

pub(crate) fn write(schema: &Value, level: &str, message: &str) -> Result<()> {
    let Some(path) = log_path(schema)? else {
        return Ok(());
    };
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("cannot open application log {}", path.display()))?;
    let entry = json!({
        "time": chrono::Utc::now().to_rfc3339(),
        "level": level,
        "message": message,
    });
    // Encode the whole entry before writing so messages containing newlines
    // stay on one JSONL record, without dumping the application's state.
    let line = format!("{entry}\n");
    file.write_all(line.as_bytes())
        .with_context(|| format!("cannot write application log {}", path.display()))
}
