//! Minimal host that adds a widget before loading the real schema.
mod registry;

use anyhow::Result;
use tetelestui::{
    registry::SchemaElementRegistry,
    runtime::{RuntimeCore, run_runtime_terminal},
    schema::load_schema_value_from_path,
};

fn main() -> Result<()> {
    let schema_path = concat!(env!("CARGO_MANIFEST_DIR"), "/schema.json");
    let schema = load_schema_value_from_path(schema_path)?;

    let mut elements = SchemaElementRegistry::core();
    registry::install(&mut elements)?;
    let mut runtime = RuntimeCore::new_with_registry(schema, elements)?;

    if let Some(result) = run_runtime_terminal(&mut runtime)? {
        println!("{}", serde_json::to_string_pretty(&result)?);
    }
    Ok(())
}
