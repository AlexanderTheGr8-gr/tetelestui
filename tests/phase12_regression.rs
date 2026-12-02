use serde_json::json;
use tetelestui::{
    builders::{rat_widget_button, rat_widget_clipper, rat_widget_form, rat_widget_view},
    registry::SchemaElementRegistry,
    runtime::{RuntimeCore, render_runtime_to_buffer},
};

fn render_result(runtime: &mut RuntimeCore, width: u16, height: u16) -> anyhow::Result<()> {
    use ratatui::{buffer::Buffer, layout::Rect};
    let area = Rect::new(0, 0, width, height);
    let mut buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buffer, runtime)
}

fn render(runtime: &mut RuntimeCore, width: u16, height: u16) {
    render_result(runtime, width, height).unwrap();
}

#[test]
fn phase12_containers_use_generic_special_child_and_relocation_capabilities() {
    let registry = SchemaElementRegistry::core();
    for alias in ["rwView", "rwClipper", "rwForm", "rwHover"] {
        let registration = registry
            .resolve(alias)
            .unwrap_or_else(|| panic!("missing {alias}"));
        let caps = registration.capabilities();
        assert!(caps.stateful, "{alias} must own persistent upstream state");
        assert!(
            caps.special_children_render,
            "{alias} must use generic special child rendering"
        );
    }
    for alias in ["rwView", "rwClipper", "rwForm"] {
        assert!(
            registry.resolve(alias).unwrap().capabilities().relocation,
            "{alias} itself must be relocatable"
        );
    }
}

#[test]
fn view_renders_registered_stateful_child_and_relocates_its_state() {
    let mut runtime = RuntimeCore::new(json!({
        "nodes":{"view":{"type":"rwView","focus":true,
            "props":{"layout":{"x":0,"y":0,"width":100,"height":30},"scroll":true},
            "children":[{"id":"button","type":"rwButton","focus":true,
                "placement":{"x":5,"y":4,"width":14,"height":1},
                "props":{"text":"inside"}}]
        }},
        "layers":[{"id":"base","root":{"ref":"view"}}]
    }))
    .unwrap();
    render(&mut runtime, 40, 10);

    let view = runtime
        .native_states
        .get::<rat_widget_view::RatWidgetViewState>("view")
        .unwrap();
    let button = runtime
        .native_states
        .get::<rat_widget::button::ButtonState>("button")
        .unwrap();
    assert!(view.widget_area.width > 0);
    assert!(button.area.width > 0);
    assert!(view.widget_area.intersects(button.area));
}

#[test]
fn clipper_accepts_parent_specific_placement_and_relocates_child() {
    let mut runtime = RuntimeCore::new(json!({
        "nodes":{"clip":{"type":"rwClipper","focus":true,
            "props":{"scroll":true},
            "children":[{"id":"button","type":"rwButton","focus":true,
                "placement":{"layout_key":7,"x":3,"y":18,"width":12,"height":1},
                "props":{"text":"clip"}}]
        }},
        "layers":[{"id":"base","root":{"ref":"clip"}}]
    }))
    .unwrap();
    render(&mut runtime, 40, 10);
    let clip = runtime
        .native_states
        .get::<rat_widget_clipper::RatWidgetClipperState>("clip")
        .unwrap();
    assert!(clip.widget_area.width > 0);
    assert!(runtime.native_states.contains("button"));
}

#[test]
fn form_uses_upstream_page_layout_for_generic_child() {
    let mut runtime = RuntimeCore::new(json!({
        "nodes":{"form":{"type":"rwForm","focus":true,
            "children":[{"id":"button","type":"rwButton","focus":true,
                "placement":{"layout_key":2,"x":14,"y":0,"width":16,"height":1},
                "props":{"text":"form"}}]
        }},
        "layers":[{"id":"base","root":{"ref":"form"}}]
    }))
    .unwrap();
    render(&mut runtime, 50, 10);
    let form = runtime
        .native_states
        .get::<rat_widget_form::RatWidgetFormState>("form")
        .unwrap();
    assert!(form.widget_area.width > 0);
    assert!(runtime.native_states.contains("button"));
}

#[test]
fn hover_universal_renders_registered_children() {
    let mut runtime = RuntimeCore::new(json!({
        "nodes":{"hover":{"type":"rwHover",
            "props":{"area":{"x":2,"y":2,"width":20,"height":3}},
            "children":[{"id":"fill","type":"rFill","placement":{"x":0,"y":0,"width":20,"height":1},"props":{"symbol":"H"}}]
        }},
        "layers":[{"id":"base","root":{"ref":"hover"}}]
    })).unwrap();
    render(&mut runtime, 40, 10);
    assert!(runtime.native_states.contains("hover"));
}

#[test]
fn unsupported_stateful_child_relocation_is_rejected_clearly() {
    let mut runtime = RuntimeCore::new(json!({
        "nodes":{"view":{"type":"rwView","props":{"layout":{"x":0,"y":0,"width":40,"height":10}},
            "children":[{"id":"slider","type":"rwSlider","placement":{"x":1,"y":1,"width":12,"height":1}}]
        }},
        "layers":[{"id":"base","root":{"ref":"view"}}]
    })).unwrap();
    let err = render_result(&mut runtime, 40, 10).unwrap_err().to_string();
    assert!(
        err.contains("does not provide relocation capability"),
        "unexpected error: {err}"
    );
}

#[test]
fn popup_bearing_child_declares_relocated_surface_support() {
    let registry = SchemaElementRegistry::core();
    for alias in ["rwChoice", "rwCombobox"] {
        let reg = registry.resolve(alias).unwrap();
        assert!(reg.capabilities().relocation);
        let popup = reg.surfaces_ref().get("popup").unwrap();
        assert!(popup.relocated());
    }
}

#[test]
fn phase12_main_playground_renders_relocated_view_probe_at_all_breakpoints() {
    let mut runtime = RuntimeCore::from_json_str(include_str!(
        "../examples/app/interactive_adapters_breakpoints.json"
    ))
    .unwrap();
    for (width, breakpoint) in [(60, "small"), (100, "medium"), (160, "large")] {
        render(&mut runtime, width, 40);
        assert_eq!(runtime.resolved.active_breakpoint(), Some(breakpoint));
        assert!(runtime.resolved.contains_id("phase12_view"));
        assert!(runtime.resolved.contains_id("phase12_view_button"));
        assert!(runtime.native_states.contains("phase12_view"));
        assert!(runtime.native_states.contains("phase12_view_button"));
    }
}

#[test]
fn phase12_containers_do_not_reenter_legacy_type_dispatch() {
    let source = include_str!("../src/runtime/widget_adapter.rs");
    for stale in [
        "WidgetKind::View",
        "WidgetKind::Clipper",
        "WidgetKind::Form",
        "WidgetKind::Hover",
    ] {
        assert!(
            !source.contains(stale),
            "legacy Phase-12 dispatch survived: {stale}"
        );
    }
}
