# Experimental dynamic native Rust plugins (Linux)

This isolated **proof of concept** loads **two separate `.so` files**
without linking either plugin into the host executable. Both install normal
`SchemaElementRegistration` callbacks into the **same** `SchemaElementRegistry`
and render through the existing `&mut ratatui::buffer::Buffer` pipeline.

From Tetelestui's project root, test the original isolated host:

```bash
./standalone/native_plugin_poc/run.sh --smoke
./standalone/native_plugin_poc/run.sh
```

The first command renders both widgets to a real Tetelestui buffer without
opening a terminal, then checks that **both** appeared. The second runs the
interactive schema (Enter changes plugin A's message, `q` quits).

- `plugins/greeting` reproduces Example C's `xGreeting` widget.
- `plugins/greeting_clone` supplies a distinct `xGreetingClone` widget.
- `host` dynamically scans `--plugins-dir` (or `TETELESTUI_PLUGINS_DIR`, else
  `./plugins`), verifies the experimental entry-point version and calls both
  libraries' registration functions before creating the runtime.
- `schema.json` shows both widgets in the same layout and runtime.

The launcher builds **three independent artifacts** (host executable and two
`.so` libraries) in the project's ignored `target/native-plugin-poc/` and
installs the `.so` files under `target/native-plugin-poc/installed-plugins/`.
No binary output is placed under `examples/`, `standalone/`, or the source
archive. The plugins use the same Cargo workspace/lockfile and build profile.

## Important limitation

This is an **intentionally unsafe experimental native Rust ABI**. The exported
function uses a C-compatible entry point and an opaque pointer, but then
reinterprets that pointer as Rust's real `SchemaElementRegistry`. It also
returns Rust closure trait objects that are called and dropped by the host.
Rust **does not guarantee** this is binary-safe even when versions agree.

Build the host and all plugins together using the *same* Rust toolchain,
Tetelestui source, Cargo.lock, features and profile; **do not distribute**
these libraries as general-purpose drop-in plugins. The ABI version number
(1) is only a demonstration, **not** a sufficient compatibility check.

The host keeps `.so` handles alive until after the runtime/registry is
destroyed; otherwise a callback's code or drop glue would point into an
unloaded library. Plugin registration failures abort startup.

The original isolated PoC does not change the production `tetelestui` binary.
The later Level 3 integration described below does. The original PoC tests
native loading, two-plugin coexistence and buffer rendering—not complete
Level 1 parity or a stable, public ABI.

## Standard executable integration (Level 3 experiment)

The production `tetelestui` binary now supports `--plugins-dir` and
`TETELESTUI_PLUGINS_DIR`. For three functional libraries, one intentionally incompatible test library,
and regressions covering every Level 1 registry capability category:

```bash
./standalone/native_plugin_poc/test_level3.sh
```

The Level 3 script builds the fixtures as independent temporary Cargo projects outside the repository, seeds their lockfiles from the production lockfile and checks the Tetelestui dependency graph. The old isolated PoC workspace lockfile is not used by this procedure.

The script prints the regular `tetelestui --plugins-dir ... schema.json`
command to run the two original widgets interactively. It installs a third
library (`xNativeParityProbe` / `xNativeParityRelocation`) only to exercise
stateful values, focus/events, both child-rendering paths, surfaces, relocation
and action-handler tests. The additional registrations exercise overlapping surfaces, mouse routing, real upstream ButtonState relocation and plugin-native state destructors. `plugins/incompatible` confirms a mismatched build
fingerprint is rejected before plugin code can register.
The production loader additionally requires the exported
`tetelestui_plugin_build_id` function to match the executable's build ID.
This is still an unsafe, version-locked **experimental** Rust ABI, not a
portable cross-release plugin format.
