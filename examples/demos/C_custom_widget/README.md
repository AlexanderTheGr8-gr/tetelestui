# C — Add a custom Rust widget without editing Tetelestui core

This is a **source-level extension**, not a separately loadable `.so` or a JSON-only plugin. A schema-only binary can render only widget types registered into that executable. To add a Rust widget, compile a host linked against the Tetelestui Rust library.

This independent Cargo application runs with `run.sh` which sets `CARGO_TARGET_DIR` to the parent project’s ignored `target/custom-widget-demo` directory, so no compiled dependencies accumulate inside the standalone application.

This mini-project uses your **existing buildable Tetelestui folder**, and the local path dependency in `Cargo.toml` (`../../..`) points to that root. You do **not** need to copy the whole source into this directory, publish a crate, or create a prebuilt `dist/` folder.

From the Tetelestui project root: ```./examples/demos/C_custom_widget/run.sh```

- `src/registry.rs`: new `GreetingPanel` registration, with schema alias `xGreeting`.
- `src/main.rs`: example executable; registers the new type before constructing the runtime with `RuntimeCore::new_with_registry(...)`, then uses the reusable terminal runner.
- `schema.json`: uses `type: "xGreeting"`, includes one ordinary `rwButton` that changes the custom widget text.

**Enter** changes the message, **q** quits. The custom widget is intentionally stateless (simple first extension); native input widgets use `SchemaElementRegistration::stateful` and additional adapters/event/focus callbacks.

A prebuilt Tetelestui executable by itself does not expose a stable dynamic-plugin ABI; registering a new native Rust widget requires building an application that includes its code.
