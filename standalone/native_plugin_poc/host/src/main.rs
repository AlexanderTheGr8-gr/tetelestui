//! Isolated Linux-first experiment: use two native Rust plugin registrations.
use std::{env, ffi::c_void, fs, path::{Path, PathBuf}};

use anyhow::{Context, Result, bail, ensure};
use libloading::{Library, Symbol};
use ratatui::{buffer::Buffer, layout::Rect};
use tetelestui::{
    registry::SchemaElementRegistry,
    runtime::{RuntimeCore, render_runtime_to_buffer, run_runtime_terminal},
    schema::load_schema_value_from_path,
};

const ABI_VERSION: u32 = 1;
type AbiVersion = unsafe extern "C" fn() -> u32;
type RegisterPlugin = unsafe extern "C" fn(*mut c_void) -> i32;

fn load_plugins(
    dir: &Path,
    libraries: &mut Vec<Library>,
    registry: &mut SchemaElementRegistry,
) -> Result<usize> {
    let mut paths = fs::read_dir(dir)
        .with_context(|| format!("cannot read plugins directory: {}", dir.display()))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    paths.retain(|path| path.extension().is_some_and(|ext| ext == "so") && path.is_file());
    paths.sort();
    ensure!(!paths.is_empty(), "no .so plugins found in {}", dir.display());

    for path in &paths {
        // SAFETY: Only load trusted libraries. The library remains loaded while
        // any registration/callback/state created by it is still alive.
        let library = unsafe { Library::new(path) }
            .with_context(|| format!("loading {}", path.display()))?;
        // Store it BEFORE asking it to register callbacks: partial registration
        // on failure must not leave dangling code pointers in the registry.
        libraries.push(library);
        let library = libraries.last().expect("just inserted");
        let version: Symbol<AbiVersion> = unsafe { library.get(b"tetelestui_plugin_abi_version\0") }
            .with_context(|| format!("{} has no ABI version", path.display()))?;
        let actual = unsafe { version() };
        ensure!(actual == ABI_VERSION, "{} has ABI {}, expected {}", path.display(), actual, ABI_VERSION);
        let register: Symbol<RegisterPlugin> = unsafe { library.get(b"tetelestui_plugin_register\0") }
            .with_context(|| format!("{} has no registration entry point", path.display()))?;
        let success = unsafe { register((registry as *mut SchemaElementRegistry).cast()) };
        ensure!(success == 1, "{} could not register its widgets", path.display());
        eprintln!("Loaded native plugin: {}", path.display());
    }
    Ok(paths.len())
}

fn smoke_test(runtime: &mut RuntimeCore) -> Result<()> {
    ensure!(runtime.elements.has_registered_type("xGreeting"), "xGreeting missing");
    ensure!(runtime.elements.has_registered_type("xGreetingClone"), "xGreetingClone missing");

    let area = Rect::new(0, 0, 100, 24);
    let mut buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buffer, runtime)?;
    let mut screen = String::new();
    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            if let Some(cell) = buffer.cell((x, y)) {
                screen.push_str(cell.symbol());
            }
        }
        screen.push('\n');
    }
    ensure!(screen.contains("Plugin A: xGreeting"), "first plugin did not render into the shared buffer");
    ensure!(screen.contains("Plugin B: xGreetingClone"), "second plugin did not render into the shared buffer");
    println!("PASS: two separate shared libraries registered and rendered into Tetelestui's normal buffer");
    Ok(())
}

fn main() -> Result<()> {
    let mut plugins_dir = env::var_os("TETELESTUI_PLUGINS_DIR")
        .map(PathBuf::from).unwrap_or_else(|| PathBuf::from("plugins"));
    let mut schema_path = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../schema.json"));
    let mut smoke = false;
    let mut args = env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--smoke" {
            smoke = true;
        } else if arg == "--plugins-dir" {
            plugins_dir = PathBuf::from(args.next().context("--plugins-dir needs a path")?);
        } else if arg.to_string_lossy().starts_with('-') {
            bail!("unknown option: {}", arg.to_string_lossy());
        } else {
            schema_path = PathBuf::from(arg);
        }
    }

    // Declaration order is intentional: runtime/registry MUST drop before the
    // plugin libraries. Rust drops these locals in reverse declaration order.
    let mut libraries = Vec::new();
    let mut registry = SchemaElementRegistry::core();
    let count = load_plugins(&plugins_dir, &mut libraries, &mut registry)?;
    eprintln!("Registered {count} native plugin libraries");

    let schema = load_schema_value_from_path(&schema_path)?;
    let mut runtime = RuntimeCore::new_with_registry(schema, registry)?;
    if smoke {
        smoke_test(&mut runtime)?;
    } else if let Some(result) = run_runtime_terminal(&mut runtime)? {
        println!("{}", serde_json::to_string_pretty(&result)?);
    }
    // Explicitly drop the runtime before unloading plugin code.
    drop(runtime);
    drop(libraries);
    Ok(())
}
