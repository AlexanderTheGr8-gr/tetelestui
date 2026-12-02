//! Experimental, version-locked native Rust plugins using the existing registry.
//! Not a stable Rust ABI. Only load plugins compiled for the identical build.
use std::{
    env,
    ffi::{CStr, c_char, c_void},
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use libloading::{Library, Symbol};

use crate::{registry::SchemaElementRegistry, runtime::RuntimeCore};

pub const ABI_VERSION: u32 = 1;

/// Shared fingerprint used by plugins compiled against the exact host build.
pub fn build_id() -> &'static str {
    env!("TETELESTUI_NATIVE_BUILD_ID")
}

/// Plugin authors can return this pointer from `tetelestui_plugin_build_id`.
pub fn build_id_cstr() -> &'static CStr {
    CStr::from_bytes_with_nul(concat!(env!("TETELESTUI_NATIVE_BUILD_ID"), "\0").as_bytes())
        .expect("compile-time build ID must be NUL-terminated")
}

type AbiVersion = unsafe extern "C" fn() -> u32;
type AbiBuildId = unsafe extern "C" fn() -> *const c_char;
type RegisterPlugin = unsafe extern "C" fn(*mut c_void) -> i32;
type RegisterRuntime = unsafe extern "C" fn(*mut c_void) -> i32;

/// Owns the registry and all shared libraries until registrations are consumed.
/// On partial failures, registry callbacks are dropped BEFORE their libraries.
/// The caller must drop any resulting RuntimeCore before dropping this owner.
pub struct NativePlugins {
    registry: Option<SchemaElementRegistry>,
    libraries: Vec<Library>,
    paths: Vec<PathBuf>,
}

impl NativePlugins {
    /// --plugins-dir > TETELESTUI_PLUGINS_DIR > ./plugins.
    /// A missing implicit ./plugins is fine; an explicitly selected missing dir is an error.
    pub fn load(cli_dir: Option<PathBuf>) -> Result<Self> {
        let environment_dir = env::var_os("TETELESTUI_PLUGINS_DIR");
        let explicit = cli_dir.is_some() || environment_dir.is_some();
        let dir = cli_dir
            .or_else(|| environment_dir.map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("plugins"));
        let mut plugins = Self {
            registry: Some(SchemaElementRegistry::core()),
            libraries: Vec::new(),
            paths: Vec::new(),
        };
        if !dir.exists() && !explicit {
            return Ok(plugins);
        }
        let mut paths = fs::read_dir(&dir)
            .with_context(|| format!("cannot read plugins directory: {}", dir.display()))?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<std::io::Result<Vec<_>>>()?;
        paths.retain(|path| {
            path.is_file()
                && path.extension() == Some(std::ffi::OsStr::new(env::consts::DLL_EXTENSION))
        });
        paths.sort();
        for path in &paths {
            plugins.load_one(path)?;
        }
        Ok(plugins)
    }

    fn load_one(&mut self, path: &Path) -> Result<()> {
        // SAFETY: Native callbacks have no stable Rust ABI. Compatibility is
        // experimentally gated by version and a build fingerprint, not guaranteed.
        let library = unsafe { Library::new(path) }
            .with_context(|| format!("loading plugin {}", path.display()))?;
        // Store the library before registration so failed/partial registration
        // never drops its callback code before the registry is dropped.
        self.libraries.push(library);
        self.paths.push(path.to_path_buf());
        let library = self.libraries.last().expect("library just inserted");
        let version: Symbol<AbiVersion> =
            unsafe { library.get(b"tetelestui_plugin_abi_version\0") }
                .with_context(|| format!("{} has no plugin ABI version", path.display()))?;
        let actual = unsafe { version() };
        ensure!(
            actual == ABI_VERSION,
            "{}: ABI version {} != {}",
            path.display(),
            actual,
            ABI_VERSION
        );
        let fingerprint: Symbol<AbiBuildId> =
            unsafe { library.get(b"tetelestui_plugin_build_id\0") }
                .with_context(|| format!("{} has no native build ID", path.display()))?;
        let pointer = unsafe { fingerprint() };
        ensure!(!pointer.is_null(), "{}: null build ID", path.display());
        let actual = unsafe { CStr::from_ptr(pointer) };
        ensure!(
            actual.to_bytes() == build_id().as_bytes(),
            "{}: incompatible native build (plugin {}, host {}); rebuild both with matching sources, toolchain, features and profile",
            path.display(),
            actual.to_string_lossy(),
            build_id()
        );
        let register: Symbol<RegisterPlugin> = unsafe {
            library.get(b"tetelestui_plugin_register\0")
        }
        .with_context(|| format!("{} has no plugin registration function", path.display()))?;
        let registry = self.registry.as_mut().expect("registry not consumed");
        let success = unsafe { register((registry as *mut SchemaElementRegistry).cast()) };
        ensure!(
            success == 1,
            "{}: plugin registration failed",
            path.display()
        );
        eprintln!("Loaded native plugin: {}", path.display());
        Ok(())
    }

    /// Optional post-construction hook for Level 1 runtime features such as
    /// custom action handlers. The caller keeps libraries loaded until runtime drop.
    pub fn register_runtime(&self, runtime: &mut RuntimeCore) -> Result<()> {
        for (path, library) in self.paths.iter().zip(&self.libraries) {
            let register: Symbol<RegisterRuntime> =
                match unsafe { library.get(b"tetelestui_plugin_register_runtime\0") } {
                    Ok(register) => register,
                    Err(_) => continue, // Older/widget-only plugins need no runtime hook.
                };
            let success = unsafe { register((runtime as *mut RuntimeCore).cast()) };
            ensure!(
                success == 1,
                "{}: native plugin runtime registration failed",
                path.display()
            );
        }
        Ok(())
    }

    pub fn take_registry(&mut self) -> SchemaElementRegistry {
        self.registry
            .take()
            .expect("native registry already consumed")
    }
}
