use anyhow::{Result, anyhow};
use serde_json::{Value, json};
use tetelestui::schema::{ExpressionContext, load_example_schema_or};

fn main() -> Result<()> {
    let schema = load_example_schema_or("expression", fallback_schema);
    let state = schema.get("state").cloned().unwrap_or(Value::Null);
    let ctx = ExpressionContext::new(state);

    let examples = schema
        .get("examples")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("expression example schema must contain examples[]"))?;

    for example in examples {
        let label = example
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or("expression");
        let expr = example
            .get("expr")
            .ok_or_else(|| anyhow!("example {label:?} missing expr"))?;
        let resolved = ctx.resolve(expr)?;

        println!("{label}: {expr} => {resolved}");
    }

    Ok(())
}

fn fallback_schema() -> Value {
    json!({
        "state": {
            "data": {
                "user": "Ada",
                "page": "7"
            },
            "widgets": {
                "sidebar": {
                    "open": true,
                    "child_count": 3
                },
                "name": {}
            },
            "runtime": { "focused": null }
        },
        "examples": [
            {
                "label": "shorthand get",
                "expr": "$/data/user"
            },
            {
                "label": "format",
                "expr": { "$format_0": ["Current user: {{user}}", {"user":"$/data/user"}] }
            },
            {
                "label": "literal object with nested expressions",
                "expr": {
                    "visible": "$/widgets/sidebar/open",
                    "page": { "$int": "$/data/page" }
                }
            }
        ]
    })
}
