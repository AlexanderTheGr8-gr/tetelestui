# Independent native plugin author example

This is a separate `cdylib` crate, not a custom Tetelestui host. It installs
`xAuthorGreeting` into the normal schema registry. No SDK or extra executable
is necessary. The plugin requires the exact matching Tetelestui source,
locked dependency graph, Rust toolchain, platform and build profile.

From the source root, run `./standalone/plugin_author_example/build.sh`
for a debug executable or append `--release` for a release executable.
The helper builds in a temporary independent Cargo project, seeds the host
lockfile, checks dependencies and puts the library under root `target/`.
Use the printed plugin directory and this example's `schema.json` with the
matching executable. `q` confirms; Escape quits. A debug plugin will not
match a release executable.

For your own crate outside this source kit, adapt `Cargo.toml` so its
Tetelestui dependency points to the matching source directory. Copy the
host lockfile into the independent project and compare its dependency graph
as described in `docs/offline/plugins/index.html`; do not use an unrelated lockfile.
