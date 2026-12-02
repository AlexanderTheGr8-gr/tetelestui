#![cfg(target_os = "linux")]

use ratatui::{
    buffer::Buffer,
    crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers},
    layout::Rect,
};
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
use tetelestui::runtime::{
    RuntimeCore, RuntimeEvent, RuntimeWidgetAdapter, render_runtime_to_buffer,
};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "tetelestui-ownership-picker-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        fs::create_dir(path.join("nested")).unwrap();
        fs::write(path.join("file"), "first").unwrap();
        fs::write(path.join("nested/child"), "second").unwrap();
        Self(path)
    }

    fn runtime(&self) -> RuntimeCore {
        let mut schema: Value = serde_json::from_str(include_str!(
            "../standalone/ownership_picker/ownership_picker.json"
        ))
        .unwrap();
        // Change only the scan roots, avoiding a process-global cwd change
        // while Rust tests execute concurrently.
        fn replace_scan_roots(value: &mut Value, path: &str) {
            match value {
                Value::Object(object) => {
                    if let Some(scan) = object.get_mut("$fs.list") {
                        scan["path"] = json!(path);
                    }
                    for child in object.values_mut() {
                        replace_scan_roots(child, path);
                    }
                }
                Value::Array(items) => {
                    for child in items {
                        replace_scan_roots(child, path);
                    }
                }
                _ => {}
            }
        }
        replace_scan_roots(&mut schema, self.0.to_str().unwrap());
        RuntimeCore::new(schema).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn render(runtime: &mut RuntimeCore) {
    let area = Rect::new(0, 0, 120, 25);
    let mut buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buffer, runtime).unwrap();
}

fn screen(runtime: &mut RuntimeCore) -> String {
    let area = Rect::new(0, 0, 120, 25);
    let mut buffer = Buffer::empty(area);
    render_runtime_to_buffer(area, &mut buffer, runtime).unwrap();
    let mut text = String::new();
    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            text.push_str(buffer.cell((x, y)).unwrap().symbol());
        }
        text.push('\n');
    }
    text
}

fn finish_one_scan(runtime: &mut RuntimeCore) {
    let tasks = runtime.take_os_tasks();
    assert_eq!(tasks.len(), 1);
    for task in tasks {
        assert!(runtime.finish_os_task(task.run()));
    }
    render(runtime);
}

fn finish_startup(runtime: &mut RuntimeCore) {
    finish_one_scan(runtime);
    assert_eq!(runtime.state.get("$/widgets/ready"), Some(&json!(false)));
    finish_one_scan(runtime);
    assert_eq!(runtime.state.get("$/widgets/ready"), Some(&json!(true)));
}

fn physical_key(runtime: &mut RuntimeCore, code: KeyCode, modifiers: KeyModifiers) {
    RuntimeWidgetAdapter::handle_crossterm_event(
        runtime,
        Event::Key(KeyEvent::new(code, modifiers)),
    );
}

#[test]
fn one_schema_switches_screens_filters_selects_and_cancels() {
    let fixture = Fixture::new();
    let file = fixture.0.join("file");
    let metadata = fs::metadata(&file).unwrap();
    let mut runtime = fixture.runtime();
    render(&mut runtime);
    runtime.start_os_runtime();
    finish_startup(&mut runtime);
    assert_eq!(runtime.focus.current().unwrap().as_str(), "user");
    assert!(screen(&mut runtime).starts_with("Enter: Confirm"));
    for id in ["user", "group"] {
        let hit = runtime
            .mouse
            .hits
            .iter()
            .find(|hit| hit.id.as_str() == id && hit.surface.is_none())
            .unwrap();
        assert!(hit.area.width >= 16 && hit.area.width < 114);
    }
    assert_eq!(
        runtime.focus.nodes().iter().filter(|n| n.eligible).count(),
        2
    );
    assert!(
        runtime
            .state
            .get("$/widgets/users")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["value"]["id"] == json!(metadata.uid()))
    );
    assert!(
        runtime
            .state
            .get("$/widgets/groups")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["value"]["id"] == json!(metadata.gid()))
    );
    physical_key(&mut runtime, KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(runtime.focus.current().unwrap().as_str(), "group");
    physical_key(&mut runtime, KeyCode::Char('*'), KeyModifiers::SHIFT);
    assert_eq!(
        runtime.state.get("$/widgets/picker/recursive"),
        Some(&json!(true))
    );
    // Include a different numeric UID in the available choices. This exercises
    // filtering without requiring a second actual account or chown privileges.
    let different = json!({"id":metadata.uid() ^ 1,"name":"different_account_longer_than_default"});
    runtime.execute_action(&json!({"action":"array.push","target":"$/widgets/users","value":{"value":different.clone(),"label":different["name"]}}));
    render(&mut runtime);
    let user_hit = runtime
        .mouse
        .hits
        .iter()
        .find(|hit| hit.id.as_str() == "user" && hit.surface.is_none())
        .unwrap();
    assert!(user_hit.area.width >= 40 && user_hit.area.width < 114);
    runtime.execute_action(
        &json!({"action":"set","target":"$/widgets/picker/user","value":different.clone()}),
    );
    render(&mut runtime);
    assert_eq!(runtime.state.get("$/widgets/picker/user"), Some(&different));
    physical_key(&mut runtime, KeyCode::Enter, KeyModifiers::NONE);
    assert!(!runtime.quit_requested);
    assert_eq!(
        runtime.state.get("$/widgets/screen"),
        Some(&json!("scanning"))
    );
    assert!(!runtime.layers.is_visible("ownership"));
    assert!(!runtime.layers.is_visible("popup"));
    assert!(!runtime.layers.is_visible("paths"));
    assert!(runtime.layers.is_visible("scanning"));
    assert!(screen(&mut runtime).contains("Scanning files"));
    // Simulate a live worker progress snapshot without relying on scan timing.
    runtime.state.set(
        "$/runtime/jobs/scan_paths/progress",
        json!({"phase":"scanning","completed":128,"total":null,"unit":"entries"}),
    );
    assert!(screen(&mut runtime).contains("Entries inspected: 128"));
    // A second Enter during the scan must not confirm or queue a mutation.
    physical_key(&mut runtime, KeyCode::Enter, KeyModifiers::NONE);
    finish_one_scan(&mut runtime);
    assert_eq!(runtime.state.get("$/widgets/screen"), Some(&json!("paths")));
    assert!(!runtime.layers.is_visible("scanning"));
    assert!(runtime.layers.is_visible("paths"));
    assert_eq!(runtime.state.get("$/widgets/scan"), Some(&Value::Null));
    assert!(screen(&mut runtime).starts_with("Enter: Confirm"));
    assert_eq!(runtime.focus.current().unwrap().as_str(), "paths_table");
    assert_eq!(
        runtime.focus.nodes().iter().filter(|n| n.eligible).count(),
        1
    );
    assert_eq!(
        runtime
            .state
            .get("$/widgets/rows")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        2
    );
    // Exercise native physical input: local table bindings must not cause
    // both the upstream table and schema actions to move the lead.
    physical_key(&mut runtime, KeyCode::Down, KeyModifiers::NONE);
    assert_eq!(
        runtime.state.get("$/widgets/paths_table/lead"),
        Some(&json!(1))
    );
    physical_key(&mut runtime, KeyCode::Char(' '), KeyModifiers::NONE);
    assert_eq!(
        runtime
            .state
            .get("$/widgets/picker/selected_paths")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    physical_key(&mut runtime, KeyCode::Char('A'), KeyModifiers::SHIFT);
    assert_eq!(
        runtime
            .state
            .get("$/widgets/picker/selected_paths")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        2
    );
    runtime.dispatch_event(RuntimeEvent::key("escape"));
    assert!(runtime.quit_requested);
    assert!(runtime.requested_result().is_none());
    assert!(runtime.take_os_tasks().is_empty());
    let after = fs::metadata(&file).unwrap();
    assert_eq!((after.uid(), after.gid()), (metadata.uid(), metadata.gid()));
}

#[test]
fn ownership_picker_can_quit_during_startup_or_acknowledge_no_matches() {
    let fixture = Fixture::new();
    let mut cancelled = fixture.runtime();
    cancelled.start_os_runtime();
    cancelled.dispatch_event(RuntimeEvent::key("escape"));
    assert!(cancelled.quit_requested);
    assert!(cancelled.take_os_tasks().is_empty());
    assert!(cancelled.requested_result().is_none());

    let mut runtime = fixture.runtime();
    render(&mut runtime);
    runtime.start_os_runtime();
    finish_startup(&mut runtime);
    physical_key(&mut runtime, KeyCode::Enter, KeyModifiers::NONE);
    finish_one_scan(&mut runtime);
    assert_eq!(runtime.state.get("$/widgets/rows"), Some(&json!([])));
    assert_eq!(
        runtime.state.get("$/widgets/screen"),
        Some(&json!("notice"))
    );
    assert!(!runtime.quit_requested);
    assert!(!runtime.layers.is_visible("paths"));
    assert!(runtime.layers.is_visible("notice"));
    assert_eq!(runtime.focus.current().unwrap().as_str(), "acknowledge");
    assert!(screen(&mut runtime).contains("No files need an ownership change."));
    assert!(runtime.take_os_tasks().is_empty());
    physical_key(&mut runtime, KeyCode::Enter, KeyModifiers::NONE);
    assert!(runtime.quit_requested);
    assert!(runtime.take_os_tasks().is_empty());
    assert!(runtime.requested_result().is_none());
    assert_eq!(runtime.state.data, json!({}));
    assert_eq!(
        runtime.state.get("$/widgets/picker/selected_paths"),
        Some(&json!([]))
    );
    assert_eq!(
        runtime.state.get("$/widgets/picker/result"),
        Some(&Value::Null)
    );
}

#[test]
fn ownership_picker_scan_failure_requires_acknowledgement() {
    let fixture = Fixture::new();
    let mut runtime = fixture.runtime();
    render(&mut runtime);
    runtime.start_os_runtime();
    finish_startup(&mut runtime);
    // The scan root disappears after loading the initial owner choices.
    fs::remove_dir_all(&fixture.0).unwrap();
    physical_key(&mut runtime, KeyCode::Enter, KeyModifiers::NONE);
    assert!(runtime.layers.is_visible("scanning"));
    finish_one_scan(&mut runtime);
    assert!(!runtime.quit_requested);
    assert!(runtime.layers.is_visible("notice"));
    assert!(!runtime.layers.is_visible("paths"));
    assert!(screen(&mut runtime).contains("Directory scan failed."));
    assert_eq!(runtime.focus.current().unwrap().as_str(), "acknowledge");
    physical_key(&mut runtime, KeyCode::Enter, KeyModifiers::NONE);
    assert!(runtime.quit_requested);
    assert!(runtime.requested_result().is_none());
    assert!(runtime.take_os_tasks().is_empty());
}
