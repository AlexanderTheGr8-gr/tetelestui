//! End-to-end Level 3 native-plugin checks. Build fixture libraries first using
//! `standalone/native_plugin_poc/test_level3.sh` to enable these tests.
use std::{env, path::PathBuf};

use anyhow::Result;
use ratatui::{
    buffer::Buffer,
    crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers},
    layout::Rect,
};
use serde_json::{Value, json};
use tetelestui::{
    native_plugins::NativePlugins,
    registry::{NativeStateStore, RelocationContext, SchemaChildrenRenderer},
    runtime::{FocusRequest, RuntimeCore, RuntimeWidgetAdapter, render_runtime_to_buffer},
    schema::load_schema_value_from_path,
};

fn fixture_plugins() -> Result<Option<NativePlugins>> {
    let Some(path) = env::var_os("TETELESTUI_TEST_PLUGINS_DIR") else {
        eprintln!("SKIP: run standalone/native_plugin_poc/test_level3.sh for native plugin tests");
        return Ok(None);
    };
    NativePlugins::load(Some(PathBuf::from(path))).map(Some)
}

#[test]
fn native_plugins_share_the_standard_runtime_buffer() -> Result<()> {
    let Some(mut plugins) = fixture_plugins()? else {
        return Ok(());
    };
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/standalone/native_plugin_poc/schema.json"
    );
    let schema = load_schema_value_from_path(std::path::Path::new(path))?;
    let mut runtime = RuntimeCore::new_with_registry(schema, plugins.take_registry())?;
    assert!(runtime.elements.has_registered_type("xGreeting"));
    assert!(runtime.elements.has_registered_type("xGreetingClone"));
    let area = Rect::new(0, 0, 100, 24);
    let mut buf = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buf, &mut runtime)?;
    let mut screen = String::new();
    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            if let Some(cell) = buf.cell((x, y)) {
                screen.push_str(cell.symbol());
            }
        }
        screen.push('\n');
    }
    assert!(
        screen.contains("Plugin A: xGreeting"),
        "first plugin missing"
    );
    assert!(
        screen.contains("Plugin B: xGreetingClone"),
        "second plugin missing"
    );
    drop(runtime);
    drop(plugins);
    Ok(())
}

struct ChildSpy {
    rendered: usize,
}
impl SchemaChildrenRenderer for ChildSpy {
    fn render_child(&mut self, _area: Rect, _buf: &mut Buffer, _child: &Value) -> Result<()> {
        self.rendered += 1;
        Ok(())
    }
    fn relocate_child(&mut self, _child: &Value, _relocation: RelocationContext) -> Result<()> {
        Ok(())
    }
    fn validate_relocated_surfaces(&mut self, _child: &Value) -> Result<()> {
        Ok(())
    }
}

#[test]
fn native_plugins_exercise_all_level1_registration_capabilities() -> Result<()> {
    let Some(mut plugins) = fixture_plugins()? else {
        return Ok(());
    };
    let registry = plugins.take_registry();
    let cap = registry
        .resolve("xNativeParityProbe")
        .expect("parity fixture not installed")
        .capabilities();
    assert!(cap.stateful && cap.render && cap.state_patch && cap.state_projection);
    assert!(cap.bind_value && cap.focus_projection && cap.screen_cursor && cap.event_handler);
    assert!(cap.focus_navigation);
    assert!(cap.children_layout && cap.children_after_render && cap.active_children);
    assert!(cap.surfaces && cap.special_children_render);
    assert!(
        registry
            .resolve("xNativeParityRelocation")
            .expect("relocation fixture missing")
            .capabilities()
            .relocation
    );

    let node = json!({"type":"xNativeParityProbe", "id":"native_probe"});
    let mut states = NativeStateStore::default();
    assert!(registry.ensure_native_state(
        "xNativeParityProbe",
        "native_probe",
        &node,
        &mut states
    )?);
    let area = Rect::new(0, 0, 32, 5);
    let mut buf = Buffer::empty(area);
    registry.render_value_to_buffer_with_states(area, &mut buf, &node, &mut states)?;
    assert_eq!(buf.cell((0, 0)).unwrap().symbol(), "P");
    assert_eq!(
        registry.active_child_indices("xNativeParityProbe", "native_probe", 2, &states)?,
        Some(vec![0, 1])
    );
    let children = vec![json!({"type":"rParagraph"}), json!({"type":"rParagraph"})];
    assert_eq!(
        registry.layout_children_with_states(
            "xNativeParityProbe",
            area,
            &mut buf,
            &node,
            &children,
            &mut states
        )?,
        Some(vec![area; 2])
    );
    assert!(registry.render_children_after_with_states(
        "xNativeParityProbe",
        area,
        &mut buf,
        &node,
        &mut states
    )?);
    assert_eq!(buf.cell((0, 0)).unwrap().symbol(), "+");

    let mut spy = ChildSpy { rendered: 0 };
    let state = states.state_any_mut("native_probe").unwrap();
    assert!(registry.render_special_children(
        "xNativeParityProbe",
        area,
        &mut buf,
        &node,
        &children,
        state,
        &mut spy
    )?);
    assert_eq!(spy.rendered, 2);
    let state = states.state_any_mut("native_probe").unwrap();
    assert!(registry.apply_state_patch(
        "xNativeParityProbe",
        state,
        &json!({"value":"patched"})
    )?);
    let state = states.state_any("native_probe").unwrap();
    assert_eq!(
        registry
            .project_state("xNativeParityProbe", state)?
            .unwrap()["value"],
        "patched"
    );
    assert_eq!(
        registry.read_value("xNativeParityProbe", state)?,
        Some(json!("patched"))
    );
    assert_eq!(
        registry.screen_cursor("xNativeParityProbe", state)?,
        Some((1, 1))
    );

    let state = states.state_any_mut("native_probe").unwrap();
    assert_eq!(
        registry.write_value("xNativeParityProbe", state, &json!("written"))?,
        Some(true)
    );
    let state = states.state_any_mut("native_probe").unwrap();
    assert!(registry.set_focus("xNativeParityProbe", state, true)?);
    assert_eq!(
        registry.surface_active(
            "xNativeParityProbe",
            "probe_surface",
            states.state_any("native_probe").unwrap()
        )?,
        Some(true)
    );
    assert_eq!(
        registry.surface_hit_area(
            "xNativeParityProbe",
            "probe_surface",
            states.state_any("native_probe").unwrap()
        )?,
        Some(Rect::new(0, 0, 7, 1))
    );
    let key = Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    let state = states.state_any_mut("native_probe").unwrap();
    let result = registry
        .handle_event_result("xNativeParityProbe", state, true, &key)?
        .unwrap();
    assert!(result.outcome.changed());
    assert_eq!(result.named[0].name, "parity.changed");
    assert_eq!(result.bind_value, Some(json!("written!")));
    let state = states.state_any_mut("native_probe").unwrap();
    assert!(registry.render_surface(
        "xNativeParityProbe",
        "probe_surface",
        area,
        &mut buf,
        &node,
        state
    )?);
    assert_eq!(buf.cell((0, 0)).unwrap().symbol(), "S");
    let state = states.state_any_mut("native_probe").unwrap();
    assert!(
        registry
            .handle_surface_event("xNativeParityProbe", "probe_surface", state, true, &key)?
            .is_some()
    );
    registry.validate_relocated_surfaces_for_state(
        "xNativeParityProbe",
        states.state_any("native_probe").unwrap(),
    )?;

    let reloc_node = json!({"type":"xNativeParityRelocation", "id":"native_reloc"});
    assert!(registry.ensure_native_state(
        "xNativeParityRelocation",
        "native_reloc",
        &reloc_node,
        &mut states
    )?);
    assert!(registry.relocate_state(
        "xNativeParityRelocation",
        states.state_any_mut("native_reloc").unwrap(),
        RelocationContext::hidden()
    )?);
    drop(states);
    drop(registry);
    drop(plugins);
    Ok(())
}

#[test]
fn native_plugin_can_register_a_runtime_action_handler() -> Result<()> {
    let Some(mut plugins) = fixture_plugins()? else {
        return Ok(());
    };
    let mut runtime = RuntimeCore::new_with_registry(
        json!({"id":"root", "type":"rFill", "state":{"data": {"native_plugin_action": false}}}),
        plugins.take_registry(),
    )?;
    plugins.register_runtime(&mut runtime)?;
    assert!(runtime.actions.has_handler("plugin.parity_mark"));
    runtime.execute_action(&json!({
        "action": "set", "target": "$/data/native_plugin_action", "value": true
    }));
    runtime.execute_action(&json!({
        "action": "set", "target": "$/data/native_plugin_action", "value": false
    }));
    assert!(
        runtime.actions.has_handler("plugin.parity_mark"),
        "runtime rebuild lost native action"
    );
    let outcomes = runtime.execute_action(&json!({"action": "plugin.parity_mark"}));
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        runtime.state.get("$/data/native_plugin_action"),
        Some(&json!(true))
    );
    drop(runtime);
    drop(plugins);
    Ok(())
}

#[test]
fn native_stateful_plugin_uses_runtime_focus_events_and_bindings() -> Result<()> {
    let Some(mut plugins) = fixture_plugins()? else {
        return Ok(());
    };
    // The probe activates its surface when focused. Keep the destination
    // hidden so the raw key reaches the main widget, not the surface handler.
    let schema = json!({
        "state":{"data":{"probe":"initial", "changed":false, "show_probe_surface":false}},
        "focus":{"initial":"native_probe"},
        "nodes":{"native_probe":{
            "type":"xNativeParityProbe", "focus":true, "bind":"$/data/probe",
            "on":{"parity.changed":{"action":"set", "target":"$/data/changed", "value":true}}
        }},
        "layers":[
            {"id":"base", "root":"native_probe"},
            {"id":"probe_surface", "root":false, "visible":"$/data/show_probe_surface"}
        ]
    });
    let mut runtime = RuntimeCore::new_with_registry(schema, plugins.take_registry())?;
    let area = Rect::new(0, 0, 40, 6);
    let mut buf = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buf, &mut runtime)?;
    assert_eq!(
        runtime.focus.current().map(|id| id.as_str()),
        Some("native_probe")
    );
    assert!(!runtime.layers.is_visible("probe_surface"));
    assert_eq!(
        runtime.registered_value("native_probe")?,
        Some(json!("initial"))
    );

    let outcome = RuntimeWidgetAdapter::handle_crossterm_event(
        &mut runtime,
        Event::Key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::NONE)),
    );
    assert!(
        outcome.handled,
        "external stateful widget did not receive input"
    );
    assert_eq!(
        runtime.registered_value("native_probe")?,
        Some(json!("initial!"))
    );
    assert_eq!(runtime.state.get("$/data/probe"), Some(&json!("initial!")));
    assert_eq!(runtime.state.get("$/data/changed"), Some(&json!(true)));

    render_runtime_to_buffer(area, &mut buf, &mut runtime)?;
    assert_eq!(
        runtime.registered_value("native_probe")?,
        Some(json!("initial!"))
    );
    drop(runtime);
    drop(plugins);
    Ok(())
}

#[test]
fn native_plugin_surface_uses_normal_layers_and_focus() -> Result<()> {
    let Some(mut plugins) = fixture_plugins()? else {
        return Ok(());
    };
    let schema = json!({
        "focus":{"initial":"native_probe"},
        "nodes":{
            "native_probe":{
                "type":"xNativeParityProbe", "focus":true,
                "surfaces":{"probe_surface":"popup"}
            },
            "other":{"type":"rwButton", "focus":true, "props":{"label":"Other"}},
            "root":{"type":"rLayout", "props":{"direction":"vertical", "constraints":["len:3","fill"]},
                    "children":[{"ref":"native_probe"},{"ref":"other"}]}
        },
        "layers":[{"id":"base", "root":"root"},{"id":"popup", "root":false}]
    });
    let mut runtime = RuntimeCore::new_with_registry(schema, plugins.take_registry())?;
    let area = Rect::new(0, 0, 40, 10);
    let mut buf = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buf, &mut runtime)?;
    // The initial render creates native state; the next frame projects focus into it.
    render_runtime_to_buffer(area, &mut buf, &mut runtime)?;
    let schema = runtime.resolved_schema()?;
    let surfaces = runtime.active_surfaces(&schema)?;
    assert_eq!(surfaces.len(), 1);
    assert_eq!(surfaces[0].source.as_str(), "native_probe");
    assert_eq!(surfaces[0].name, "probe_surface");
    assert_eq!(buf.cell((0, 0)).unwrap().symbol(), "S");

    let transition = runtime.request_focus(FocusRequest::Direct("other".into()), "test");
    assert!(transition.changed);
    render_runtime_to_buffer(area, &mut buf, &mut runtime)?;
    let schema = runtime.resolved_schema()?;
    assert!(runtime.active_surfaces(&schema)?.is_empty());
    drop(runtime);
    drop(plugins);
    Ok(())
}

struct TempPluginDir(PathBuf);

impl Drop for TempPluginDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp_plugin_dir(label: &str) -> Result<TempPluginDir> {
    use std::time::{SystemTime, UNIX_EPOCH};
    let unique = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let dir = env::temp_dir().join(format!(
        "tetelestui-native-{label}-{}-{unique}",
        std::process::id()
    ));
    std::fs::create_dir(&dir)?;
    Ok(TempPluginDir(dir))
}

#[test]
fn native_loader_rejects_an_invalid_library_without_panicking() -> Result<()> {
    let dir = temp_plugin_dir("invalid")?;
    let invalid = dir.0.join(format!("broken.{}", env::consts::DLL_EXTENSION));
    std::fs::write(&invalid, b"not a native library")?;
    let error = NativePlugins::load(Some(dir.0.clone()))
        .err()
        .expect("an invalid plugin must be rejected");
    assert!(error.to_string().contains("loading plugin"));
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn native_loader_rejects_duplicate_registration_and_drops_callbacks_safely() -> Result<()> {
    let Some(installed) = env::var_os("TETELESTUI_TEST_PLUGINS_DIR") else {
        eprintln!("SKIP: run standalone/native_plugin_poc/test_level3.sh for native plugin tests");
        return Ok(());
    };
    let dir = temp_plugin_dir("duplicate")?;
    let original = PathBuf::from(installed).join("libtetelestui_plugin_greeting.so");
    std::fs::copy(&original, dir.0.join("a_greeting.so"))?;
    std::fs::copy(&original, dir.0.join("b_greeting.so"))?;
    let error = NativePlugins::load(Some(dir.0.clone()))
        .err()
        .expect("the second registration must conflict");
    assert!(error.to_string().contains("plugin registration failed"));
    Ok(())
}

#[test]
fn native_plugin_children_use_normal_recursive_renderer() -> Result<()> {
    let Some(mut plugins) = fixture_plugins()? else {
        return Ok(());
    };
    let mut runtime = RuntimeCore::new_with_registry(
        json!({
            "layers":[{"id":"base", "root":{
                "type":"xNativeParityProbe", "id":"native_container", "focus":false,
                "children":[{"type":"rParagraph", "props":{"text":"Plugin child"}}]
            }}]
        }),
        plugins.take_registry(),
    )?;
    let area = Rect::new(0, 0, 30, 5);
    let mut buf = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buf, &mut runtime)?;
    assert_eq!(buf.cell((0, 0)).unwrap().symbol(), "P");
    assert_eq!(buf.cell((1, 0)).unwrap().symbol(), "l");
    drop(runtime);
    drop(plugins);
    Ok(())
}

#[test]
fn native_plugin_child_layout_and_after_render_use_normal_pipeline() -> Result<()> {
    let Some(mut plugins) = fixture_plugins()? else {
        return Ok(());
    };
    let mut runtime = RuntimeCore::new_with_registry(
        json!({
            "layers":[{"id":"base", "root":{
                "type":"xNativeParityLayout", "id":"native_layout",
                "children":[{"type":"rParagraph", "props":{"text":"Child"}}]
            }}]
        }),
        plugins.take_registry(),
    )?;
    let area = Rect::new(0, 0, 30, 5);
    let mut buf = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buf, &mut runtime)?;
    assert_eq!(buf.cell((0, 0)).unwrap().symbol(), "L");
    assert_eq!(buf.cell((1, 0)).unwrap().symbol(), "h");
    drop(runtime);
    drop(plugins);
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn native_loader_rejects_mismatched_build_id_before_registration() -> Result<()> {
    let Some(incompatible) = env::var_os("TETELESTUI_TEST_INCOMPATIBLE_PLUGIN") else {
        eprintln!("SKIP: run standalone/native_plugin_poc/test_level3.sh for compatibility tests");
        return Ok(());
    };
    let dir = temp_plugin_dir("incompatible")?;
    std::fs::copy(incompatible, dir.0.join("incompatible.so"))?;
    let error = NativePlugins::load(Some(dir.0.clone()))
        .err()
        .expect("wrong build ID must be rejected before registering any code");
    assert!(error.to_string().contains("incompatible native build"));
    Ok(())
}

#[test]
fn native_plugin_mouse_targets_the_unfocused_widget() -> Result<()> {
    use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    let Some(mut plugins) = fixture_plugins()? else {
        return Ok(());
    };
    let schema = json!({
        "state":{"data":{"probe":"initial"}},
        "focus":{"initial":"other"},
        "nodes":{
            "other":{"type":"rwButton", "focus":true, "props":{"text":"Other"}},
            "native_probe":{
                "type":"xNativeParityProbe", "focus":true, "bind":"$/data/probe"
            },
            "root":{"type":"rLayout", "props":{"direction":"vertical", "constraints":["len:3","fill"]},
                "children":[{"ref":"other"},{"ref":"native_probe"}]}
        },
        "layers":[{"id":"base", "root":"root"}, {"id":"probe_surface", "root":false, "visible":false}]
    });
    let mut runtime = RuntimeCore::new_with_registry(schema, plugins.take_registry())?;
    let area = Rect::new(0, 0, 40, 8);
    let mut buf = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buf, &mut runtime)?;
    assert_eq!(runtime.focus.current().unwrap().as_str(), "other");
    let hit = runtime.mouse.hit_at(2, 4).unwrap();
    assert_eq!(hit.id.as_str(), "native_probe");
    let outcome = RuntimeWidgetAdapter::handle_crossterm_event(
        &mut runtime,
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 2,
            row: 4,
            modifiers: KeyModifiers::NONE,
        }),
    );
    assert!(outcome.handled);
    assert_eq!(runtime.focus.current().unwrap().as_str(), "native_probe");
    assert_eq!(runtime.state.get("$/data/probe"), Some(&json!("initial!")));
    drop(runtime);
    drop(plugins);
    Ok(())
}

#[test]
fn native_plugin_overlapping_surfaces_share_state_and_respect_layer_order() -> Result<()> {
    use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    let Some(mut plugins) = fixture_plugins()? else {
        return Ok(());
    };
    let schema = json!({
        "state":{"data":{"last":"", "upper_visible":true}},
        "nodes":{
            "stack":{"type":"xNativeParityStack", "bind":"$/data/last",
                "surfaces":{"lower":"lower_layer"}},
            "base":{"type":"yOverlay", "children":[
                {"type":"rParagraph", "props":{"text":"BASE"}}, {"ref":"stack"}
            ]},
            "upper_root":{"type":"yOverlay", "children":[
                {"type":"yOverlay", "children":[{"surface":"stack.upper"}]}
            ]}
        },
        "layers":[
            {"id":"base_layer", "root":"base"},
            {"id":"lower_layer", "root":false},
            {"id":"upper_layer", "root":"upper_root", "visible":"$/data/upper_visible"}
        ]
    });
    let mut runtime = RuntimeCore::new_with_registry(schema, plugins.take_registry())?;
    let area = Rect::new(0, 0, 40, 6);
    let mut buf = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buf, &mut runtime)?;
    assert_eq!(buf.cell((0, 0)).unwrap().symbol(), "U");
    assert_eq!(buf.cell((1, 0)).unwrap().symbol(), "A");
    let hit = runtime.mouse.hit_at(0, 0).unwrap();
    assert_eq!(hit.id.as_str(), "stack");
    assert_eq!(hit.surface.as_deref(), Some("upper"));
    let click = || {
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 0,
            row: 0,
            modifiers: KeyModifiers::NONE,
        })
    };
    assert!(RuntimeWidgetAdapter::handle_crossterm_event(&mut runtime, click()).handled);
    assert_eq!(runtime.state.get("$/data/last"), Some(&json!("upper")));
    runtime.state.set("$/data/last", json!(""));
    render_runtime_to_buffer(area, &mut buf, &mut runtime)?;
    let key = Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(RuntimeWidgetAdapter::handle_crossterm_event(&mut runtime, key).handled);
    assert_eq!(runtime.state.get("$/data/last"), Some(&json!("upper")));
    runtime.state.set("$/data/upper_visible", json!(false));
    render_runtime_to_buffer(area, &mut buf, &mut runtime)?;
    assert_eq!(buf.cell((0, 0)).unwrap().symbol(), "L");
    assert_eq!(
        runtime.mouse.hit_at(0, 0).unwrap().surface.as_deref(),
        Some("lower")
    );
    assert!(RuntimeWidgetAdapter::handle_crossterm_event(&mut runtime, click()).handled);
    assert_eq!(runtime.state.get("$/data/last"), Some(&json!("lower")));
    assert_eq!(runtime.registered_value("stack")?, Some(json!("lower")));
    drop(runtime);
    drop(plugins);
    Ok(())
}

#[test]
fn native_plugin_relocation_matches_builtin_button_inside_view() -> Result<()> {
    let Some(mut plugins) = fixture_plugins()? else {
        return Ok(());
    };
    let schema = |widget| {
        json!({
            "nodes":{"view":{"type":"rwView", "focus":true,
                "props":{"layout":{"x":0,"y":0,"width":100,"height":30},"scroll":true},
                "children":[{"id":"button", "type":widget, "focus":false,
                    "placement":{"x":5,"y":4,"width":14,"height":1},
                    "props":{"text":"inside"}}]
            }},
            "layers":[{"id":"base", "root":"view"}]
        })
    };
    let mut runtime = RuntimeCore::new_with_registry(
        schema("xNativeParityRelocatedButton"),
        plugins.take_registry(),
    )?;
    let mut builtin = RuntimeCore::new(schema("rwButton"))?;
    for (width, height) in [(40, 10), (8, 4), (40, 10)] {
        let area = Rect::new(0, 0, width, height);
        let mut buf = Buffer::empty(area);
        let mut reference = Buffer::empty(area);
        render_runtime_to_buffer(area, &mut buf, &mut runtime)?;
        render_runtime_to_buffer(area, &mut reference, &mut builtin)?;
        let actual = runtime
            .native_states
            .get::<rat_widget::button::ButtonState>("button")
            .unwrap();
        let expected = builtin
            .native_states
            .get::<rat_widget::button::ButtonState>("button")
            .unwrap();
        assert_eq!(actual.area, expected.area);
        let hit = |runtime: &RuntimeCore| {
            runtime
                .mouse
                .hits
                .iter()
                .find(|hit| hit.id.as_str() == "button")
                .map(|hit| hit.area)
        };
        assert_eq!(hit(&runtime), hit(&builtin));
        if width == 40 {
            assert!(actual.area.width > 0);
            assert!(area.intersects(actual.area));
        } else {
            let clipped = actual.area.width == 0 || actual.area.height == 0;
            assert!(clipped || !area.intersects(actual.area));
        }
    }
    drop(runtime);
    drop(plugins);
    Ok(())
}

#[test]
fn native_plugin_state_destructor_runs_before_library_owner_is_dropped() -> Result<()> {
    let dir = temp_plugin_dir("state-drop")?;
    for cycle in 0..3 {
        let Some(mut plugins) = fixture_plugins()? else {
            return Ok(());
        };
        let marker = dir.0.join(format!("drop-{cycle}"));
        let schema = json!({
            "id":"probe", "type":"xNativeParityDrop", "props":{"marker":marker}
        });
        let mut runtime = RuntimeCore::new_with_registry(schema, plugins.take_registry())?;
        let area = Rect::new(0, 0, 12, 3);
        let mut buf = Buffer::empty(area);
        render_runtime_to_buffer(area, &mut buf, &mut runtime)?;
        assert!(runtime.native_states.contains("probe"));
        assert!(!marker.exists());
        drop(runtime);
        assert_eq!(std::fs::read(&marker)?.as_slice(), b"state dropped");
        drop(plugins);
    }
    Ok(())
}

#[test]
fn native_plugin_can_own_internal_tab_navigation() -> Result<()> {
    let Some(mut plugins) = fixture_plugins()? else {
        return Ok(());
    };
    let schema = json!({
        "state":{"data":{"probe":"initial"}},
        "focus":{"initial":"probe"},
        "nodes":{
            "probe":{"type":"xNativeParityProbe", "focus":true, "bind":"$/data/probe"},
            "other":{"type":"rwButton", "focus":true, "props":{"text":"Other"}},
            "root":{"type":"rLayout", "props":{"direction":"vertical", "constraints":["len:3","fill"]},
                "children":[{"ref":"probe"},{"ref":"other"}]}
        },
        "layers":[{"id":"base", "root":"root"}, {"id":"probe_surface", "root":false, "visible":false}]
    });
    let mut runtime = RuntimeCore::new_with_registry(schema, plugins.take_registry())?;
    let area = Rect::new(0, 0, 40, 8);
    let mut buf = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buf, &mut runtime)?;
    for (code, modifiers) in [
        (KeyCode::Tab, KeyModifiers::NONE),
        (KeyCode::BackTab, KeyModifiers::SHIFT),
    ] {
        let outcome = RuntimeWidgetAdapter::handle_crossterm_event(
            &mut runtime,
            Event::Key(KeyEvent::new(code, modifiers)),
        );
        assert!(outcome.handled);
        assert_eq!(runtime.focus.current().unwrap().as_str(), "probe");
    }
    assert_eq!(runtime.state.get("$/data/probe"), Some(&json!("initial!!")));
    runtime.request_focus(FocusRequest::Direct("other".into()), "test");
    RuntimeWidgetAdapter::handle_crossterm_event(
        &mut runtime,
        Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
    );
    assert_eq!(runtime.focus.current().unwrap().as_str(), "probe");
    drop(runtime);
    drop(plugins);
    Ok(())
}
