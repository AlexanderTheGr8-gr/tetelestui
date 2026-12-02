// Share the rat-salsa application loop with the development example.
mod gallery;
#[path = "../examples/schema_runtime_app_examples.rs"]
mod schema_runtime_app_examples;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|arg| arg == "--gallery") {
        return gallery::main(args);
    }
    schema_runtime_app_examples::main_with_plugins()
}
