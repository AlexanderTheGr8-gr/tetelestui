//! Gate 2 PTY fixture: verify delayed sequences in the public Level 1 runner.
use anyhow::Result;
use serde_json::json;
use tetelestui::runtime::{RuntimeCore, run_runtime_terminal};

fn main() -> Result<()> {
    let mut runtime = RuntimeCore::new(json!({
        "id":"root", "type":"rParagraph", "global":true,
        "props":{"text":"Level1RunnerReady"},
        "state":{"data":{"marker":"before", "preserved":false}},
        "on":{"key:q":[
            {"action":"delay", "ms":50},
            {"action":"set", "target":"$/data/marker", "value":"resumed"},
            {"action":"delay", "ms":50},
            "return"
        ]}
    }))?;
    runtime.state.set("$/data/preserved", json!(true));
    if std::env::args().any(|arg| arg == "--prequeued") {
        // The continuation is pending before rat-salsa has started.
        runtime.execute_action(&json!({
            "action":"delay", "ms":50,
            "actions":[
                {"action":"set", "target":"$/data/marker", "value":"resumed"},
                {"action":"delay", "ms":50},
                "return"
            ]
        }));
    }
    if let Some(value) = run_runtime_terminal(&mut runtime)? {
        println!("{}", serde_json::to_string(&value)?);
    }
    Ok(())
}
