# Tetelestui

A schema-driven terminal UI engine for JSON, YAML and HJSON, built on Ratatui, rat-widget and rat-salsa. Describe terminal applications using widgets, layouts, expressions, state bindings, events and actions, without writing a Rust host for each application.

## Run

Once a release is published, extract its native Linux binary archive from the repository’s Releases page, then run in a terminal:

```sh
./tetelestui --gallery
./tetelestui /path/to/app.json
```

With the executable on your PATH, `tetelestui` without arguments discovers a default schema (`tetelestui.json`, `schema.json`, or the supported YAML/HJSON variants). `--out=result.json` stores a returned result separately from terminal output. A schema's `quit` action exits without returning data.

## Build and verify from source

Use the matching Rust toolchain, Cargo, Python 3.11+ and Bash in a native Linux terminal environment. From the repository root:

```sh
cargo build --locked --release --bin tetelestui
./target/release/tetelestui --gallery
./run_tests.sh
./scripts/build_release.sh
```

The release script verifies the optimized executable and compatible native plugins, packages the distribution and plugin-author source kit, and verifies the extracted candidates before writing release assets to `target/dist/`.

## Documentation and examples

Open [docs/offline/index.html](docs/offline/index.html) locally in a browser. The full manual is self-contained and is also shipped in the distribution; no web server is required.

- [The Basics](docs/offline/basics/index.html): schema structure, state, focus, events and invocation.
- [Reference](docs/offline/reference/index.html): widgets, properties, expressions, actions and OS functions.
- [Examples and gallery](docs/offline/basics/examples.html): runnable schemas, including file management and the Linux ownership picker.
- [Level 3 native plugins](docs/offline/plugins/index.html): build a matching Rust shared library and install it without rebuilding the host executable.
- [Release procedure](docs/offline/plugins/release.html): package contents and verification.
- [Roadmap](Project_Roadmap.txt) and [implementation checklist](Project_Checklist.md): contract and current verification status.

Linux is the tested runtime target and the only current release-builder target. Windows backends exist but Windows compilation, runtime behavior and distribution remain experimental. Level 3 plugins are trusted native code with strict build-specific ABI compatibility. Review schemas that perform actual OS operations before running them.


## License

Tetelestui is licensed under the [BSD-2-Clause License](LICENSE).

Copyright (c) 2026, AlexanderTheGr8-gr.