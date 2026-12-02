//! Keep the offline manual in step with the schema-facing registries.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
};

use ratatui::{buffer::Buffer, layout::Rect};
use serde::Deserialize;
use serde_json::{Value, json};
use tetelestui::{
    registry::SchemaElementRegistry,
    runtime::{RuntimeCore, RuntimeEvent, RuntimeWidgetAdapter, render_runtime_to_buffer},
    schema::{
        expression::{RESERVED_OPERATORS, resolve_value},
        os_functions::{IO_FUNCTIONS, PURE_FUNCTIONS},
    },
};

fn reference() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs/offline/reference")
}

fn widget_pages() -> BTreeSet<String> {
    let registry = SchemaElementRegistry::core();
    registry
        .registrations()
        .map(|registration| {
            let canonical = registration.canonical_name();
            let page = registration
                .aliases_ref()
                .iter()
                .find(|alias| reference().join(format!("{alias}.html")).is_file())
                .unwrap_or_else(|| panic!("missing widget reference for {canonical}"));
            format!("reference/{page}.html")
        })
        .collect()
}

#[test]
fn registered_widgets_and_functions_have_reference_pages() {
    let pages = widget_pages();
    assert!(!pages.is_empty());
    let reference = reference();
    for &name in PURE_FUNCTIONS.iter().chain(IO_FUNCTIONS.iter()) {
        assert!(
            reference
                .join(format!("fn-{}.html", name.trim_start_matches('$')))
                .is_file(),
            "missing function reference for {name}"
        );
    }
    for name in ["effect", "job.status", "job.wait", "job.cancel"] {
        assert!(
            reference.join(format!("fn-{name}.html")).is_file(),
            "missing reference for {name}"
        );
    }
    for &operator in RESERVED_OPERATORS {
        let page = match operator {
            "$state" => "state-path".to_owned(),
            "$map" => "map".to_owned(),
            "$?" | "$if" => "expr-if".to_owned(),
            "$!if" => "expr-unless".to_owned(),
            "$==" => "expr-eq".to_owned(),
            "$!=" => "expr-ne".to_owned(),
            "$!" => "expr-not".to_owned(),
            "$!!" => "expr-array_not".to_owned(),
            "$&&" => "expr-and".to_owned(),
            "$||" => "expr-or".to_owned(),
            "$>" => "expr-gt".to_owned(),
            "$>=" => "expr-gte".to_owned(),
            "$<" => "expr-lt".to_owned(),
            "$<=" => "expr-lte".to_owned(),
            "$l" => "expr-loop".to_owned(),
            name => format!("expr-{}", name.trim_start_matches('$')),
        };
        assert!(
            reference.join(format!("{page}.html")).is_file(),
            "missing expression reference for {operator}"
        );
    }
}

#[derive(Deserialize)]
struct Example {
    page: String,
    line: usize,
    schema: Value,
    kind: String,
    expected: Option<Value>,
    interaction: Option<Interaction>,
}

#[derive(Deserialize)]
struct Interaction {
    initial: BTreeMap<String, Value>,
    steps: Vec<InteractionStep>,
}

#[derive(Deserialize)]
struct InteractionStep {
    event: String,
    column: Option<u16>,
    row: Option<u16>,
    expect: Option<BTreeMap<String, Value>>,
}

/// The manifest is extracted directly from the HTML pages by Gate 1.
/// No application startup, raw input, or OS worker tasks are dispatched.
#[test]
#[ignore = "requires the documentation example manifest produced by Gate 1"]
fn render_documented_widget_examples() {
    let manifest = std::env::var_os("TETELESTUI_REFERENCE_EXAMPLES")
        .expect("Gate 1 must supply TETELESTUI_REFERENCE_EXAMPLES");
    let examples: Vec<Example> = serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
    let examples: Vec<_> = examples
        .into_iter()
        .filter(|e| e.kind == "widget")
        .collect();
    let expected = widget_pages();
    let covered: BTreeSet<_> = examples
        .iter()
        .map(|example| example.page.clone())
        .collect();
    assert_eq!(
        covered, expected,
        "each registered widget must have a renderable example in its reference page"
    );
    let mut failures = Vec::new();
    let count = examples.len();
    for example in examples {
        let description = format!("{}:{}", example.page, example.line);
        let outcome =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> anyhow::Result<()> {
                let mut canonical = example.schema.clone();
                use_canonical_names(&mut canonical, &SchemaElementRegistry::core());
                let mut original = RuntimeCore::new(example.schema)?;
                let mut canonical = RuntimeCore::new(canonical)?;
                for area in [Rect::new(0, 0, 100, 30), Rect::new(0, 0, 80, 24)] {
                    let mut alias_buffer = Buffer::empty(area);
                    let mut canonical_buffer = Buffer::empty(area);
                    render_runtime_to_buffer(area, &mut alias_buffer, &mut original)?;
                    render_runtime_to_buffer(area, &mut canonical_buffer, &mut canonical)?;
                    assert_eq!(alias_buffer, canonical_buffer, "different alias rendering");
                }
                Ok(())
            }));
        match outcome {
            Ok(Ok(())) => println!("PASS {description}"),
            Ok(Err(error)) => failures.push(format!("{description}: {error:#}")),
            Err(payload) => {
                let message = payload
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| payload.downcast_ref::<&str>().copied())
                    .unwrap_or("unknown panic");
                failures.push(format!("{description}: panic: {message}"));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {count} documented widget examples failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
    println!(
        "Compared all {count} documented widget examples with their canonical spellings at two viewport sizes"
    );
}

// The full original example and its canonical type spellings must both render.
// Only registered type names are replaced; unrelated property values are left alone.
fn use_canonical_names(value: &mut Value, registry: &SchemaElementRegistry) {
    match value {
        Value::Array(values) => {
            for value in values {
                use_canonical_names(value, registry);
            }
        }
        Value::Object(object) => {
            let canonical = object
                .get("type")
                .and_then(Value::as_str)
                .and_then(|name| registry.canonical_name(name))
                .map(str::to_owned);
            if let Some(name) = canonical {
                object.insert("type".to_owned(), Value::String(name));
            }
            // Avoid rewriting any arbitrary application data or widget properties.
            for (key, value) in object.iter_mut() {
                if matches!(
                    key.as_str(),
                    "children" | "root" | "layers" | "nodes" | "layouts"
                ) {
                    if matches!(key.as_str(), "nodes" | "layouts") {
                        if let Some(definitions) = value.as_object_mut() {
                            for node in definitions.values_mut() {
                                use_canonical_names(node, registry);
                            }
                        }
                    } else {
                        use_canonical_names(value, registry);
                    }
                }
            }
        }
        _ => {}
    }
}

#[test]
fn registered_widget_aliases_resolve_to_the_same_registration() {
    let registry = SchemaElementRegistry::core();
    for registration in registry.registrations() {
        let canonical = registration.canonical_name();
        for alias in registration.aliases_ref() {
            assert_eq!(
                registry.canonical_name(alias),
                Some(canonical),
                "alias {alias}"
            );
        }
        assert_eq!(registry.canonical_name(canonical), Some(canonical));
    }
}

#[test]
#[ignore = "requires the documentation example manifest produced by Gate 1"]
fn evaluate_documented_pure_expressions_and_conditional_actions() {
    let manifest = std::env::var_os("TETELESTUI_REFERENCE_EXAMPLES")
        .expect("Gate 1 must supply TETELESTUI_REFERENCE_EXAMPLES");
    let examples: Vec<Example> = serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
    let state = json!({"data":{}, "widgets":{}, "runtime":{}});
    let mut count = 0;
    for example in examples.iter().filter(|e| e.kind == "expression") {
        let op = example
            .schema
            .as_object()
            .unwrap()
            .keys()
            .next()
            .unwrap()
            .as_str();
        assert!(
            RESERVED_OPERATORS.contains(&op) || PURE_FUNCTIONS.contains(&op),
            "{}:{} unexpected operator {op}",
            example.page,
            example.line
        );
        let result = resolve_value(&example.schema, &state)
            .unwrap_or_else(|error| panic!("{}:{}: {error:#}", example.page, example.line));
        // Expected results are recorded beside the actual HTML example.
        if let Some(expected) = &example.expected {
            assert_eq!(&result, expected, "{}:{}", example.page, example.line);
        }
        let alias = match op {
            "$if" => Some("$?"),
            "$eq" => Some("$=="),
            "$ne" => Some("$!="),
            "$not" => Some("$!"),
            "$array_not" => Some("$!!"),
            "$and" => Some("$&&"),
            "$or" => Some("$||"),
            "$gt" => Some("$>"),
            "$gte" => Some("$>="),
            "$lt" => Some("$<"),
            "$lte" => Some("$<="),
            _ => None,
        };
        if let Some(alias) = alias {
            let mut alternate = serde_json::Map::new();
            alternate.insert(alias.to_owned(), example.schema[op].clone());
            assert_eq!(
                resolve_value(&Value::Object(alternate), &state).unwrap(),
                result
            );
        }
        count += 1;
    }
    assert!(count > 0, "no pure expression examples extracted");
    let mut conditional_count = 0;
    for example in examples
        .into_iter()
        .filter(|e| e.kind == "conditional_action")
    {
        use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
        let mut schema = example.schema;
        schema["type"] = json!("rParagraph");
        schema["id"] = json!("root");
        schema["props"] = json!({"text":"Conditional action example"});
        schema["state"] = json!({"widgets":{"ready":false,"message":"Initial"}});
        let mut runtime = RuntimeCore::new(schema).unwrap();
        let area = Rect::new(0, 0, 80, 24);
        render_runtime_to_buffer(area, &mut Buffer::empty(area), &mut runtime).unwrap();
        let f5 = || {
            RuntimeEvent::from_crossterm(Event::Key(KeyEvent::new(
                KeyCode::F(5),
                KeyModifiers::NONE,
            )))
        };
        runtime.dispatch_event(f5());
        assert_eq!(
            runtime.state.get("$/widgets/message"),
            Some(&json!("Initial"))
        );
        runtime.state.set("$/widgets/ready", json!(true));
        runtime.dispatch_event(f5());
        assert_eq!(
            runtime.state.get("$/widgets/message"),
            Some(&json!("Updated"))
        );
        conditional_count += 1;
    }
    assert!(
        conditional_count > 0,
        "no conditional action examples extracted"
    );
    println!(
        "Evaluated {count} expression examples and {conditional_count} conditional action examples"
    );
}

fn assert_interaction_state(
    runtime: &RuntimeCore,
    expected: &BTreeMap<String, Value>,
    description: &str,
) {
    for (path, value) in expected {
        assert_eq!(
            runtime.state.get(path),
            Some(value),
            "{description}: {path}"
        );
    }
}

fn physical_event(step: &InteractionStep) -> crossterm::event::Event {
    use crossterm::event::{
        Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
        MouseEventKind,
    };

    let (kind, name) = step
        .event
        .split_once(':')
        .expect("interaction event syntax");
    if kind == "mouse" {
        let kind = match name {
            "down" => MouseEventKind::Down(MouseButton::Left),
            "up" => MouseEventKind::Up(MouseButton::Left),
            _ => panic!("unsupported mouse event {name}"),
        };
        return Event::Mouse(MouseEvent {
            kind,
            column: step.column.expect("mouse column"),
            row: step.row.expect("mouse row"),
            modifiers: KeyModifiers::NONE,
        });
    }
    let code = match name {
        "enter" => KeyCode::Enter,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "tab" => KeyCode::Tab,
        "backspace" => KeyCode::Backspace,
        "escape" => KeyCode::Esc,
        "space" => KeyCode::Char(' '),
        name if name.len() == 1 => KeyCode::Char(name.chars().next().unwrap()),
        _ => panic!("unsupported key {name}"),
    };
    let mut event = KeyEvent::new(code, KeyModifiers::NONE);
    if kind == "release" {
        event.kind = KeyEventKind::Release;
    } else {
        assert_eq!(kind, "key");
    }
    Event::Key(event)
}

#[test]
#[ignore = "requires the documentation example manifest produced by Gate 1"]
fn interact_with_documented_widget_examples() {
    let manifest = std::env::var_os("TETELESTUI_REFERENCE_EXAMPLES")
        .expect("Gate 1 must supply TETELESTUI_REFERENCE_EXAMPLES");
    let examples: Vec<Example> = serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
    let area = Rect::new(0, 0, 80, 24);
    let mut count = 0;
    for example in examples.into_iter().filter(|e| e.kind == "interaction") {
        let description = format!("{}:{}", example.page, example.line);
        let interaction = example.interaction.expect("missing interaction metadata");
        assert!(
            !interaction.steps.is_empty(),
            "{description}: no input steps"
        );
        let mut canonical = example.schema.clone();
        use_canonical_names(&mut canonical, &SchemaElementRegistry::core());
        for schema in [example.schema, canonical] {
            let mut runtime =
                RuntimeCore::new(schema).unwrap_or_else(|error| panic!("{description}: {error:#}"));
            render_runtime_to_buffer(area, &mut Buffer::empty(area), &mut runtime)
                .unwrap_or_else(|error| panic!("{description}: {error:#}"));
            assert_interaction_state(&runtime, &interaction.initial, &description);
            for (index, step) in interaction.steps.iter().enumerate() {
                let context = format!("{description}, step {} ({})", index + 1, step.event);
                RuntimeWidgetAdapter::handle_crossterm_event(&mut runtime, physical_event(step));
                assert!(!runtime.quit_requested, "{context}: unexpected quit");
                render_runtime_to_buffer(area, &mut Buffer::empty(area), &mut runtime)
                    .unwrap_or_else(|error| panic!("{context}: {error:#}"));
                if let Some(expected) = &step.expect {
                    assert_interaction_state(&runtime, expected, &context);
                }
            }
        }
        count += 1;
        println!("PASS {description}");
    }
    assert!(count >= 4, "missing documented interaction examples");
    println!("Verified {count} documented physical-input sequences with both widget spellings");
}
