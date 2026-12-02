//! Test fixture registering all Level 1 capability categories across a native library boundary.
use std::{ffi::c_void, panic::{AssertUnwindSafe, catch_unwind}, path::PathBuf};

use anyhow::Result;
use ratatui::{
    crossterm::event::{Event as CrosstermEvent, KeyCode, KeyEventKind, MouseEventKind},
    layout::Rect,
    widgets::{Paragraph, Widget},
};
use serde_json::{Value, json};
use tetelestui::{
    runtime::{ActionCall, ActionOutcome, RuntimeCore},
    builders::{
        rat_widget_button::{rat_widget_button_state_from_value, render_schema_rat_widget_button_to_buffer},
        rat_widget_view::{RatWidgetViewState, rat_widget_view_state_from_value},
    },
    registry::{
        SchemaChildrenRenderer, SchemaElementEventOutcome, SchemaElementEventResult,
        SchemaElementNamedEvent, SchemaElementRegistration, SchemaElementRegistry,
    },
};

#[derive(Default)]
struct ProbeState {
    value: String,
    focused: bool,
}

// Test-only state with a destructor implemented inside the shared library.
struct DropProbe(PathBuf);

impl Drop for DropProbe {
    fn drop(&mut self) {
        // Avoid panicking in a destructor. The test asserts that this file
        // was actually created, so a write failure still fails the test.
        let _ = std::fs::write(&self.0, b"state dropped");
    }
}

#[derive(Default)]
struct StackProbe {
    value: String,
}

fn stack_click(
    state: &mut StackProbe,
    event: &CrosstermEvent,
    name: &str,
) -> Result<SchemaElementEventResult> {
    let activate = match event {
        CrosstermEvent::Mouse(mouse) => matches!(mouse.kind, MouseEventKind::Down(_)),
        CrosstermEvent::Key(key) => key.code == KeyCode::Enter && key.kind == KeyEventKind::Press,
        _ => false,
    };
    if activate {
        state.value = name.into();
        return Ok(SchemaElementEventResult {
            outcome: SchemaElementEventOutcome::Changed,
            named: vec![SchemaElementNamedEvent::new("stack.clicked", json!(name))],
            bind_value: Some(json!(name)),
        });
    }
    Ok(SchemaElementEventResult::plain(SchemaElementEventOutcome::Continue))
}

fn install(registry: &mut SchemaElementRegistry) -> Result<()> {
    registry.register(
        SchemaElementRegistration::stateful::<ProbeState>(
            "NativeParityProbe",
            |_| Ok(ProbeState { value: "initial".into(), focused: false }),
            |area, buf, _node, state| {
                Paragraph::new(format!("PARITY: {}", state.value)).render(area, buf);
                Ok(())
            },
        )
        .aliases(&["xNativeParityProbe"])
        .focusable_default(true)
        .focus_navigation(true)
        .state_patch(|state: &mut ProbeState, patch| {
            if let Some(value) = patch.get("value").and_then(Value::as_str) {
                state.value = value.into();
            }
            Ok(())
        })
        .state_projection(|state: &ProbeState| Ok(json!({"value": state.value, "focused": state.focused})))
        .value_adapter(
            |state: &ProbeState| Ok(json!(state.value)),
            |state: &mut ProbeState, value| {
                let next = value.as_str().unwrap_or_default();
                let changed = state.value != next;
                state.value = next.to_string();
                Ok(changed)
            },
        )
        .focus_projection(|state: &mut ProbeState, focused| {
            state.focused = focused;
            Ok(())
        })
        .screen_cursor(|_state: &ProbeState| Some((1, 1)))
        .event_handler_result(|state: &mut ProbeState, _focused, _event| {
            state.value.push('!');
            Ok(SchemaElementEventResult {
                outcome: SchemaElementEventOutcome::Changed,
                named: vec![SchemaElementNamedEvent::new("parity.changed", json!(true))],
                bind_value: Some(json!(state.value)),
            })
        })
        .stateful_children_layout(|area, _buf, _node, children, _state: &mut ProbeState| {
            Ok(vec![area; children.len()])
        })
        .children_after_render(|area, buf, _node, _state: &mut ProbeState| {
            if area.width > 0 && area.height > 0 { buf[(area.x, area.y)].set_symbol("+"); }
            Ok(())
        })
        .active_children(|_state: &ProbeState, count| Ok((0..count).collect()))
        .special_children_renderer(
            |area, buf, _node, children, _state: &mut ProbeState,
             renderer: &mut dyn SchemaChildrenRenderer| {
                for child in children {
                    renderer.render_child(area, buf, child)?;
                }
                Ok(())
            },
        )
        .surface(
            "probe_surface",
            |state: &ProbeState| state.focused,
            |area, buf, _node, _state: &mut ProbeState| {
                Paragraph::new("SURFACE").render(area, buf);
                Ok(())
            },
            Some(|_state: &mut ProbeState, _focused, _event: &CrosstermEvent| {
                Ok(SchemaElementEventResult::plain(SchemaElementEventOutcome::Unchanged))
            }),
            false,
            true,
        )
        .surface_hit_area("probe_surface", |_state: &ProbeState| Some(Rect::new(0, 0, 7, 1))),
    )?;

    // Exercise registered child layout through the actual universal renderer.
    // NativeParityProbe deliberately uses special_children_renderer instead.
    registry.register(
        SchemaElementRegistration::stateful::<ProbeState>(
            "NativeParityLayout",
            |_| Ok(ProbeState::default()),
            |_area, _buf, _node, _state| Ok(()),
        )
        .aliases(&["xNativeParityLayout"])
        .stateful_children_layout(|area, _buf, _node, children, _state: &mut ProbeState| {
            Ok(vec![area; children.len()])
        })
        .children_after_render(|area, buf, _node, _state: &mut ProbeState| {
            if area.width > 0 && area.height > 0 {
                buf[(area.x, area.y)].set_symbol("L");
            }
            Ok(())
        })
        .active_children(|_state: &ProbeState, count| Ok((0..count).collect())),
    )?;

    // Relocation is another Level 1 capability; exercise it using the same
    // real native state type as the built-in rwView registration.
    registry.register(
        SchemaElementRegistration::stateful::<RatWidgetViewState>(
            "NativeParityRelocation",
            rat_widget_view_state_from_value,
            |_area, _buf, _node, _state| Ok(()),
        )
        .aliases(&["xNativeParityRelocation"])
        .relocatable::<RatWidgetViewState>(),
    )?;
    // Two independently routed surfaces on one logical state. Only their
    // respective marker cells are painted; the rest of the buffer is untouched.
    registry.register(
        SchemaElementRegistration::stateful::<StackProbe>(
            "NativeParityStack",
            |_| Ok(StackProbe::default()),
            |_area, _buf, _node, _state| Ok(()),
        )
        .aliases(&["xNativeParityStack"])
        .value_adapter(
            |state: &StackProbe| Ok(json!(state.value)),
            |state: &mut StackProbe, value| {
                let next = value.as_str().unwrap_or_default();
                let changed = state.value != next;
                state.value = next.into();
                Ok(changed)
            },
        )
        .surface(
            "lower",
            |_state: &StackProbe| true,
            |area, buf, _node, _state: &mut StackProbe| {
                if area.width > 0 && area.height > 0 {
                    buf[(area.x, area.y)].set_symbol("L");
                }
                Ok(())
            },
            Some(|state: &mut StackProbe, _focused, event: &CrosstermEvent| stack_click(state, event, "lower")),
            false,
            false,
        )
        .surface_hit_area("lower", |_state: &StackProbe| Some(Rect::new(0, 0, 1, 1)))
        .surface(
            "upper",
            |_state: &StackProbe| true,
            |area, buf, _node, _state: &mut StackProbe| {
                if area.width > 0 && area.height > 0 {
                    buf[(area.x, area.y)].set_symbol("U");
                }
                Ok(())
            },
            Some(|state: &mut StackProbe, _focused, event: &CrosstermEvent| stack_click(state, event, "upper")),
            false,
            false,
        )
        .surface_hit_area("upper", |_state: &StackProbe| Some(Rect::new(0, 0, 1, 1))),
    )?;

    // Use a real upstream relocatable state and renderer, not an invented
    // geometry model. Compare it against rwButton in the host-side tests.
    registry.register(
        SchemaElementRegistration::stateful::<rat_widget::button::ButtonState>(
            "NativeParityRelocatedButton",
            rat_widget_button_state_from_value,
            |area, buf, node, state| {
                render_schema_rat_widget_button_to_buffer(area, buf, node.get("props").unwrap_or(node), state)
            },
        )
        .aliases(&["xNativeParityRelocatedButton"])
        .relocatable::<rat_widget::button::ButtonState>(),
    )?;
    registry.register(
        SchemaElementRegistration::stateful::<DropProbe>(
            "NativeParityDrop",
            |node| {
                let path = node.pointer("/props/marker").and_then(Value::as_str)
                    .ok_or_else(|| anyhow::anyhow!("drop fixture requires props.marker"))?;
                Ok(DropProbe(PathBuf::from(path)))
            },
            |_area, _buf, _node, _state| Ok(()),
        )
        .aliases(&["xNativeParityDrop"]),
    )?;
    Ok(())
}

#[unsafe(no_mangle)]
pub extern "C" fn tetelestui_plugin_abi_version() -> u32 { 1 }

#[unsafe(no_mangle)]
pub extern "C" fn tetelestui_plugin_build_id() -> *const std::ffi::c_char {
    tetelestui::native_plugins::build_id_cstr().as_ptr()
}

/// # Safety
/// The registry pointer must belong to the exact matching Tetelestui native build.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tetelestui_plugin_register(opaque_registry: *mut c_void) -> i32 {
    if opaque_registry.is_null() { return 0; }
    let result = catch_unwind(AssertUnwindSafe(|| {
        let registry = unsafe { &mut *opaque_registry.cast::<SchemaElementRegistry>() };
        install(registry)
    }));
    match result {
        Ok(Ok(())) => 1,
        Ok(Err(err)) => { eprintln!("native parity probe registration failed: {err:#}"); 0 }
        Err(_) => { eprintln!("native parity probe registration panicked"); 0 }
    }
}

fn parity_action(runtime: &mut RuntimeCore, call: &ActionCall) -> ActionOutcome {
    let changed = runtime.state.set("$/data/native_plugin_action", json!(true));
    ActionOutcome {
        action: call.name.clone(),
        target: call.target.clone(),
        changed,
        message: None,
    }
}

/// # Safety
/// The runtime pointer must belong to the exact matching Tetelestui native build.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tetelestui_plugin_register_runtime(opaque_runtime: *mut c_void) -> i32 {
    if opaque_runtime.is_null() { return 0; }
    let result = catch_unwind(AssertUnwindSafe(|| {
        let runtime = unsafe { &mut *opaque_runtime.cast::<RuntimeCore>() };
        runtime.actions.register_handler("plugin.parity_mark", parity_action);
    }));
    if result.is_ok() { 1 } else { 0 }
}
