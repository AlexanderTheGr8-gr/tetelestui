//! The example gallery is a CLI host, not a new schema action or navigation API.
//! Each schema gets an isolated runtime in the same process. Rust-only demos
//! are explicitly marked external because they have independent executable entry points.
use std::{
    collections::BTreeSet,
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use tetelestui::{
    native_plugins::NativePlugins,
    registry::SchemaElementRegistry,
    runtime::{RuntimeCore, RuntimeWidgetAdapter, run_runtime_terminal},
    schema::{load_schema_value_from_path, resolve_value},
};

const MENU: &str = "examples/gallery.json";
const BACK: &str = "key:f12";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Application,
    Demo,
    Widget,
    Standalone,
    Reference,
    Native,
    RustExample,
    RustHost,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::Application => "App",
            Self::Demo => "Demo",
            Self::Widget => "Widget / fixture",
            Self::Standalone => "OS utility (real files)",
            Self::Reference => "Reference",
            Self::Native => "Native plugin (requires library)",
            Self::RustExample | Self::RustHost => "Rust runner (external)",
        }
    }
}

#[derive(Debug)]
struct Entry {
    path: PathBuf,
    kind: Kind,
}

impl Entry {
    fn label(&self) -> String {
        format!("[{}] {}", self.kind.label(), self.path.display())
    }
}

fn scan(root: &Path, directory: &str, extensions: &[&str], kind: Kind) -> Result<Vec<Entry>> {
    let directory = root.join(directory);
    if !directory.is_dir() {
        return Ok(Vec::new());
    }
    let mut entries = Vec::new();
    for item in fs::read_dir(&directory)? {
        let item = item?;
        let path = item.path();
        if !item.file_type()?.is_file()
            || !path
                .extension()
                .and_then(|v| v.to_str())
                .is_some_and(|ext| extensions.contains(&ext))
            || path
                .file_stem()
                .and_then(|v| v.to_str())
                .is_some_and(|stem| stem.ends_with(".backup"))
        {
            continue;
        }
        entries.push(Entry {
            path: path.strip_prefix(root)?.to_path_buf(),
            kind,
        });
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(entries)
}

fn catalog(root: &Path) -> Result<Vec<Entry>> {
    const SCHEMAS: &[&str] = &["json", "yaml", "yml", "hjson"];
    let mut entries = scan(root, "examples/app", SCHEMAS, Kind::Application)?;
    let demos = if root.join("examples/demos").is_dir() {
        scan(root, "examples/demos", SCHEMAS, Kind::Demo)?
    } else {
        // Binary releases historically place A/B schemas directly in examples/.
        scan(root, "examples", SCHEMAS, Kind::Demo)?
            .into_iter()
            .filter(|entry| entry.path.as_path() != Path::new(MENU))
            .collect()
    };
    entries.extend(demos);
    for (name, kind) in [
        (
            "standalone/ownership_picker/ownership_picker.json",
            Kind::Standalone,
        ),
        (
            "standalone/file_manager/file_manager.json",
            Kind::Standalone,
        ),
        ("Roadmap_Based_Schema_Example.json", Kind::Reference),
    ] {
        if root.join(name).is_file() {
            entries.push(Entry {
                path: name.into(),
                kind,
            });
        }
    }
    entries.extend(scan(root, "examples/json", SCHEMAS, Kind::Widget)?);
    for name in [
        "standalone/native_plugin_poc/schema.json",
        "standalone/plugin_author_example/schema.json",
    ] {
        if root.join(name).is_file() {
            entries.push(Entry {
                path: name.into(),
                kind: Kind::Native,
            });
        }
    }
    if root.join("Cargo.toml").is_file() {
        entries.extend(scan(root, "examples", &["rs"], Kind::RustExample)?);
        let name = "examples/demos/C_custom_widget/Cargo.toml";
        if root.join(name).is_file() {
            entries.push(Entry {
                path: name.into(),
                kind: Kind::RustHost,
            });
        }
    }
    Ok(entries)
}

fn find_root(explicit: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(root) = explicit {
        ensure!(
            root.join(MENU).is_file(),
            "gallery menu not found: {}",
            root.join(MENU).display()
        );
        return Ok(root.canonicalize()?);
    }
    let cwd = env::current_dir()?;
    if cwd.join(MENU).is_file() {
        return Ok(cwd);
    }
    let executable = env::current_exe()?;
    for directory in executable.ancestors().skip(1) {
        if directory.join(MENU).is_file() {
            return Ok(directory.to_path_buf());
        }
    }
    bail!(
        "Example gallery not found. Use tetelestui --gallery PATH with the source or extracted distribution root."
    )
}

fn menu_schema(root: &Path, entries: &[Entry], selected: usize, status: &str) -> Result<Value> {
    let mut schema = load_schema_value_from_path(root.join(MENU))?;
    schema["state"]["data"]["index"] = json!(selected);
    schema["state"]["widgets"]["entries"] =
        json!(entries.iter().map(Entry::label).collect::<Vec<_>>());
    schema["state"]["widgets"]["count"] = json!(entries.len());
    schema["state"]["widgets"]["status"] = json!(status);
    Ok(schema)
}

fn add_preview_ids(
    node: &mut Value,
    registry: &SchemaElementRegistry,
    layers: &mut BTreeSet<String>,
    next: &mut usize,
) {
    let Some(obj) = node.as_object_mut() else {
        return;
    };
    if let Some(registration) = obj
        .get("type")
        .and_then(Value::as_str)
        .and_then(|name| registry.resolve(name))
    {
        if (registration.capabilities().stateful
            || registration.focusable_default_value()
            || obj.contains_key("focus")
            || obj.contains_key("bind")
            || obj.contains_key("on"))
            && !obj.contains_key("id")
        {
            *next += 1;
            obj.insert("id".into(), json!(format!("gallery_fixture_{next}")));
        }
        // Old widget-builder fixtures do not declare destination layers. Use
        // the registration's actual surface names, not a guessed popup type.
        layers.extend(registration.surfaces_ref().keys().cloned());
    }
    if let Some(children) = obj.get_mut("children").and_then(Value::as_array_mut) {
        for child in children {
            add_preview_ids(child, registry, layers, next);
        }
    }
}

fn fixture_preview(mut widget: Value, label: &str) -> Value {
    let mut surface_layers = BTreeSet::new();
    let mut next = 0;
    add_preview_ids(
        &mut widget,
        &SchemaElementRegistry::core(),
        &mut surface_layers,
        &mut next,
    );
    let mut layers = vec![json!({"id":"gallery_fixture_body", "root": {
        "type":"rLayout", "props":{"direction":"vertical", "constraints":["length:2","min:1"]},
        "children":[
            {"type":"rParagraph","props":{"text":format!("{label}\nF12: Return to gallery"),"style":{"fg":"cyan"}}},
            widget
        ]
    }})];
    layers.extend(
        surface_layers
            .into_iter()
            .map(|name| json!({"id":name,"root":false,"surface_order":"activation"})),
    );
    json!({"app":{"help":false}, "layers":layers, "on_global":{"key:escape":"quit"}})
}

fn expression_preview(fixture: &Value) -> Result<Value> {
    let state = fixture
        .get("state")
        .context("expression fixture has no state")?;
    let examples = fixture
        .get("examples")
        .and_then(Value::as_array)
        .context("expression fixture has no examples")?;
    let lines = examples
        .iter()
        .map(|example| {
            let label = example
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("Expression");
            let expression = &example["expr"];
            let result = resolve_value(expression, state)
                .map_or_else(|err| format!("Error: {err:#}"), |v| v.to_string());
            format!("{label}: {expression} = {result}")
        })
        .collect::<Vec<_>>();
    Ok(json!({"type":"rParagraph", "props":{"text":lines.join("\n"), "wrap":true}}))
}

fn prepare_schema(root: &Path, entry: &Entry) -> Result<Value> {
    let mut schema = load_schema_value_from_path(root.join(&entry.path))?;
    if entry.kind == Kind::Widget {
        if schema.get("examples").is_some() && schema.get("type").is_none() {
            schema = fixture_preview(expression_preview(&schema)?, &entry.label());
        } else if schema.get("type").is_some() {
            schema = fixture_preview(schema, &entry.label());
        }
    }
    let obj = schema
        .as_object_mut()
        .context("example schema must be an object")?;
    // Reserve F12 only in the in-memory gallery session. Original files and
    // their existing Escape/quit/return behavior remain untouched.
    let key = if obj.contains_key("on_global") || !obj.contains_key("onGlobal") {
        "on_global"
    } else {
        "onGlobal"
    };
    let handlers = obj
        .entry(key)
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .context("global event bindings must be an object")?;
    handlers.insert(BACK.into(), json!(["event.prevent_default", "quit"]));
    Ok(schema)
}

fn run_schema(schema: Value, native: bool, plugins_dir: Option<&Path>) -> Result<Option<Value>> {
    let mut plugins = if native {
        Some(NativePlugins::load(plugins_dir.map(Path::to_path_buf))?)
    } else {
        None
    };
    let registry = plugins
        .as_mut()
        .map_or_else(SchemaElementRegistry::core, NativePlugins::take_registry);
    let mut runtime = RuntimeCore::new_with_registry(schema, registry)?;
    if let Some(plugins) = &plugins {
        plugins.register_runtime(&mut runtime)?;
    }
    RuntimeWidgetAdapter::hydrate_schema_state(&mut runtime)?;
    // runtime is dropped before plugins, including on errors.
    run_runtime_terminal(&mut runtime)
}

fn run_example(root: &Path, entry: &Entry, plugins_dir: Option<&Path>) -> Result<String> {
    if matches!(entry.kind, Kind::RustExample | Kind::RustHost) {
        let mut command = Command::new("cargo");
        command.current_dir(root).arg("run");
        if entry.kind == Kind::RustHost {
            command.arg("--manifest-path").arg(root.join(&entry.path));
            if env::var_os("CARGO_TARGET_DIR").is_none() {
                command.env("CARGO_TARGET_DIR", root.join("target/custom-widget-demo"));
            }
        } else {
            let name = entry
                .path
                .file_stem()
                .context("missing Rust example name")?;
            command.arg("--example").arg(name);
            if name == "schema_runtime_app_examples" {
                command
                    .arg("--")
                    .arg(root.join("examples/json/schema_runtime_app.json"));
            }
        }
        let status = command
            .status()
            .context("could not start Cargo (Rust-only example)")?;
        ensure!(status.success(), "Rust example exited with {status}");
        return Ok(format!("Closed: {}", entry.path.display()));
    }
    let schema = prepare_schema(root, entry)?;
    let result = run_schema(schema, entry.kind == Kind::Native, plugins_dir)?;
    let suffix = if let Some(value) = result {
        format!(" | Returned: {value}")
    } else {
        String::new()
    };
    let message = format!("Closed: {}{suffix}", entry.path.display());
    // Keep the gallery footer bounded; do not dump child return data to stdout.
    Ok(message.chars().take(240).collect())
}

pub(crate) fn main(args: impl Iterator<Item = OsString>) -> Result<()> {
    let mut args = args;
    let mut explicit = None;
    let mut plugins_dir = None;
    let mut list_only = false;
    while let Some(arg) = args.next() {
        if arg == "--list" {
            list_only = true;
        } else if arg == "--plugins-dir" {
            plugins_dir = Some(PathBuf::from(
                args.next().context("--plugins-dir requires a directory")?,
            ));
        } else if arg == "--help" || arg == "-h" {
            println!("Usage: tetelestui --gallery [ROOT] [--plugins-dir DIR] [--list]");
            return Ok(());
        } else if arg.to_string_lossy().starts_with('-') || explicit.is_some() {
            bail!("Unexpected gallery argument: {}", arg.to_string_lossy());
        } else {
            explicit = Some(PathBuf::from(arg));
        }
    }
    let root = find_root(explicit)?;
    let entries = catalog(&root)?;
    ensure!(
        !entries.is_empty(),
        "No examples found in {}",
        root.display()
    );
    if list_only {
        for entry in &entries {
            println!("{}", entry.label());
        }
        return Ok(());
    }
    let mut selected = 0;
    let mut status = "F12 returns from schema demos. OS utilities operate on the real working directory; Rust runners are external.".to_owned();
    loop {
        let menu = menu_schema(&root, &entries, selected, &status)?;
        let Some(value) = run_schema(menu, false, None)? else {
            return Ok(());
        };
        let Some(index) = value
            .as_u64()
            .and_then(|v| usize::try_from(v).ok())
            .filter(|v| *v < entries.len())
        else {
            status = "No valid example selected.".into();
            continue;
        };
        selected = index;
        status = run_example(&root, &entries[selected], plugins_dir.as_deref())
            .unwrap_or_else(|error| format!("{}: {error:#}", entries[selected].path.display()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{
        buffer::Buffer,
        crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers},
        layout::Rect,
    };
    use tetelestui::runtime::render_runtime_to_buffer;

    fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    }

    #[test]
    fn gallery_catalog_and_menu_selection() -> Result<()> {
        let root = root();
        let entries = catalog(&root)?;
        assert!(entries.iter().any(|entry| entry.path.as_path()
            == Path::new("standalone/ownership_picker/ownership_picker.json")));
        assert!(entries.iter().any(
            |entry| entry.path.as_path() == Path::new("examples/demos/B_delayed_movement.json")
        ));
        assert!(entries.iter().any(|entry| entry.kind == Kind::RustExample));
        assert!(
            entries
                .iter()
                .all(|entry| !entry.path.to_string_lossy().contains(".backup."))
        );
        let schema = menu_schema(&root, &entries, 1, "Test")?;
        let mut runtime = RuntimeCore::new(schema)?;
        let area = Rect::new(0, 0, 100, 30);
        render_runtime_to_buffer(area, &mut Buffer::empty(area), &mut runtime)?;
        RuntimeWidgetAdapter::handle_crossterm_event(
            &mut runtime,
            Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
        );
        RuntimeWidgetAdapter::handle_crossterm_event(
            &mut runtime,
            Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        );
        assert_eq!(runtime.requested_result(), Some(json!(2)));
        Ok(())
    }

    #[test]
    fn preview_fixture_has_surface_destination_and_returns_to_gallery() -> Result<()> {
        let root = root();
        let entry = Entry {
            path: "examples/json/rat_widget_choice.json".into(),
            kind: Kind::Widget,
        };
        let schema = prepare_schema(&root, &entry)?;
        assert!(
            schema["layers"]
                .as_array()
                .unwrap()
                .iter()
                .any(|layer| layer["id"] == "popup")
        );
        let mut runtime = RuntimeCore::new(schema)?;
        let area = Rect::new(0, 0, 100, 30);
        render_runtime_to_buffer(area, &mut Buffer::empty(area), &mut runtime)?;
        RuntimeWidgetAdapter::handle_crossterm_event(
            &mut runtime,
            Event::Key(KeyEvent::new(KeyCode::F(12), KeyModifiers::NONE)),
        );
        assert!(runtime.quit_requested);
        assert_eq!(runtime.requested_result(), None);
        Ok(())
    }
}
