//! A standalone author example: normal registry registration in a cdylib.
use std::{ffi::c_void, panic::{AssertUnwindSafe, catch_unwind}};

use anyhow::Result;
use ratatui::{style::{Color, Modifier, Style}, widgets::{Block, Borders, Paragraph, Widget}};
use serde_json::Value;
use tetelestui::registry::{SchemaElementRegistration, SchemaElementRegistry};

fn install(elements: &mut SchemaElementRegistry) -> Result<()> {
    elements.register(
        SchemaElementRegistration::stateless(
            "AuthorGreetingPanel",
            |area, buf, node: &Value| {
                let props = node.get("props").unwrap_or(node);
                let message = props.get("message").and_then(Value::as_str).unwrap_or("Hello!");
                let widget = Paragraph::new(message.to_owned())
                    .style(Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))
                    .block(Block::default().borders(Borders::ALL).title("Custom Rust widget"));
                Widget::render(widget, area, buf);
                Ok(())
            },
        ).aliases(&["xAuthorGreeting"]),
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
/// `opaque_registry` must point to this build's exact SchemaElementRegistry layout.
/// The host must retain this library until *after* the registry/runtime is dropped.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tetelestui_plugin_register(opaque_registry: *mut c_void) -> i32 {
    if opaque_registry.is_null() { return 0; }
    let result = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Experimental native Rust ABI; both sides must share the same
        // Rust toolchain, Tetelestui source, dependencies, features and profile.
        let registry = unsafe { &mut *opaque_registry.cast::<SchemaElementRegistry>() };
        install(registry)
    }));
    match result {
        Ok(Ok(())) => 1,
        Ok(Err(error)) => { eprintln!("xAuthorGreeting registration failed: {error:#}"); 0 }
        Err(_) => { eprintln!("xAuthorGreeting registration panicked"); 0 }
    }
}
