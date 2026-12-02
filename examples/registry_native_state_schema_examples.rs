use anyhow::Result;
use ratatui::{
    buffer::Buffer,
    crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers},
    layout::Rect,
};
use serde_json::json;
use tetelestui::registry::{NativeStateStore, SchemaElementEventOutcome, SchemaElementRegistry};

fn main() -> Result<()> {
    let registry = SchemaElementRegistry::core();
    let mut states = NativeStateStore::default();
    let area = Rect::new(0, 0, 40, 3);
    let mut buf = Buffer::empty(area);

    println!(
        "Phase-2 registrations:\n{}",
        serde_json::to_string_pretty(&registry.describe())?
    );

    // Stateless registered leaf.
    let fill = json!({"type":"rFill","props":{"symbol":"."}});
    registry.render_value_to_buffer_with_states(area, &mut buf, &fill, &mut states)?;

    // Stateful TextInput: render creates persistent native state once.
    let input = json!({"type":"rwTextInput","id":"name","props":{}});
    registry.render_value_to_buffer_with_states(area, &mut buf, &input, &mut states)?;

    {
        let state = registry
            .native_state_for_node(&input, &mut states)?
            .expect("rwTextInput is stateful");
        registry.set_focus("rwTextInput", state, true)?;
        let outcome = registry
            .handle_event(
                "rwTextInput",
                state,
                true,
                &Event::Key(KeyEvent::new(KeyCode::Char('A'), KeyModifiers::NONE)),
            )?
            .unwrap_or(SchemaElementEventOutcome::Continue);
        println!("TextInput event outcome: {outcome:?}");
    }

    // A second render uses exactly the same TextInputState.
    registry.render_value_to_buffer_with_states(area, &mut buf, &input, &mut states)?;
    let input_state = registry
        .native_state_for_node(&input, &mut states)?
        .expect("rwTextInput state exists");
    println!(
        "TextInput value after re-render: {}",
        registry
            .read_value("rwTextInput", input_state)?
            .unwrap_or_default()
    );

    // Checkbox proves another concrete state type can live in the same store.
    let checkbox = json!({"type":"rwCheckbox","id":"enabled","props":{"text":"Enabled"}});
    registry.render_value_to_buffer_with_states(area, &mut buf, &checkbox, &mut states)?;
    {
        let state = registry
            .native_state_for_node(&checkbox, &mut states)?
            .expect("rwCheckbox is stateful");
        registry.set_focus("rwCheckbox", state, true)?;
        let outcome = registry
            .handle_event(
                "rwCheckbox",
                state,
                true,
                &Event::Key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE)),
            )?
            .unwrap_or(SchemaElementEventOutcome::Continue);
        println!("Checkbox event outcome: {outcome:?}");
    }

    let checkbox_state = registry
        .native_state_for_node(&checkbox, &mut states)?
        .expect("rwCheckbox state exists");
    println!(
        "Checkbox value: {}",
        registry
            .read_value("rwCheckbox", checkbox_state)?
            .unwrap_or_default()
    );

    println!("Persistent state store: {}", states.describe());
    Ok(())
}
