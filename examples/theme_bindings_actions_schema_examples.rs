use anyhow::Result;
use serde_json::{Value, json};
use tetelestui::{
    runtime::{RuntimeCore, RuntimeEvent},
    schema::load_example_schema_or,
};

fn main() -> Result<()> {
    let schema = load_example_schema_or("theme_bindings_actions", fallback_schema);
    let mut runtime = RuntimeCore::new(schema.clone())?;

    if let Some(state) = schema.get("state") {
        runtime = runtime.with_data(state.get("data").cloned().unwrap_or(Value::Null));
        runtime.state.widgets = state.get("widgets").cloned().unwrap_or(Value::Null);
        runtime.rebuild()?;
    }

    println!(
        "resolved schema:\n{}",
        serde_json::to_string_pretty(&runtime.resolved_schema()?)?
    );

    runtime.dispatch_event(RuntimeEvent::named(
        "change",
        Some("name_input".into()),
        json!({ "value": "Alex" }),
    ));
    runtime.dispatch_event(RuntimeEvent::key_with_modifiers("s", ["ctrl"]));

    println!(
        "\nruntime snapshot after change + ctrl+s:\n{}",
        serde_json::to_string_pretty(&runtime.snapshot())?
    );

    Ok(())
}

fn fallback_schema() -> Value {
    json!({
        "state": {
            "data": { "user": "Alexandros", "dirty": false, "saved": false, "messages": [] },
            "runtime": { "focused": "name_input" }
        },
        "theme": {
            "style": {
                "input": { "fg": "white", "bg": "black" },
                "focus": { "fg": "cyan", "bold": true },
                "input_focus": { "base": "focus", "bg": "black" }
            },
            "styles": {
                "textInput": { "style": "$style.input", "focus_style": "$style.input_focus" }
            }
        },
        "actions": {
            "saveAndQuit": [
                { "action": "set", "path": "$/data/saved", "value": true },
                { "action": "quit" }
            ]
        },
        "on": {
            "key:ctrl+s": [ { "action": "saveAndQuit" } ]
        },
        "children": [
            {
                "type": "rwTextInput",
                "id": "name_input",
                "focus": true,
                "bind": "$/data/user",
                "style": "textInput",
                "props": { "focused_style": "$style.input_focus" },
                "on": { "change": [ { "action": "set", "path": "$/data/dirty", "value": true } ] }
            }
        ]
    })
}
