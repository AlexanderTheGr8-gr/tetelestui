use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
use tetelestui::{
    runtime::RuntimeCore,
    schema::{
        os_functions::{OsPermissions, evaluate_io},
        resolve_value,
    },
};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "tetelestui-os-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn path(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn os_file_operations_have_distinct_semantics_without_launcher_permission() {
    let dir = Scratch::new();
    let permissions = OsPermissions::parse("all");
    let file = dir.path("a.txt");
    let dest = dir.path("backup");
    let restricted = OsPermissions::from_schema(&json!({"app":{"permissions":["read"]}})).unwrap();
    assert_eq!(
        evaluate_io("$fs.write", &json!([file, "A"]), &restricted)["errors"][0]["code"],
        "permission_denied"
    );
    assert!(!dir.0.join("a.txt").exists());
    for text in ["A", "B"] {
        assert_eq!(
            evaluate_io("$fs.write", &json!([file, text]), &permissions)["ok"],
            true
        );
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), "AB");
    assert_eq!(
        evaluate_io("$fs.overwrite", &json!([file, "C"]), &permissions)["ok"],
        true
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "C");
    fs::create_dir(&dest).unwrap();
    assert_eq!(
        evaluate_io("$fs.copy", &json!([file, dest]), &permissions)["ok"],
        true
    );
    assert_eq!(
        evaluate_io("$fs.rename", &json!([file, "b.txt"]), &permissions)["ok"],
        true
    );
    assert_eq!(
        evaluate_io("$fs.move", &json!([dir.path("b.txt"), dest]), &permissions)["ok"],
        true
    );
    assert_eq!(fs::read_to_string(dir.0.join("backup/b.txt")).unwrap(), "C");
    assert!(!dir.0.join("b.txt").exists());
    let rows = evaluate_io(
        "$fs.list",
        &json!({"path":dir.path("backup"),"kind":"file"}),
        &permissions,
    );
    assert_eq!(rows["ok"], true);
    assert_eq!(rows["data"].as_array().unwrap().len(), 2);
    assert!(
        rows["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["kind"] == "file")
    );
}

#[test]
fn directory_scans_have_exclusive_directions() {
    let dir = Scratch::new();
    let permissions = OsPermissions::default();
    fs::create_dir(dir.0.join("child")).unwrap();
    fs::create_dir(dir.0.join("child/deeper")).unwrap();
    fs::write(dir.0.join("parent_file"), "parent").unwrap();
    fs::write(dir.0.join("child/local"), "local").unwrap();
    fs::write(dir.0.join("child/deeper/nested"), "nested").unwrap();
    let child = fs::canonicalize(dir.0.join("child")).unwrap();
    let child_path = child.to_str().unwrap();
    let up = evaluate_io(
        "$fs.list",
        &json!({"path":child_path,"direction":"up","include_root":true,"hidden":true,"kind":"directory"}),
        &permissions,
    );
    assert_eq!(up["ok"], true);
    let expected: std::collections::BTreeSet<_> = child
        .ancestors()
        .map(|path| path.to_str().unwrap().to_owned())
        .collect();
    let actual: std::collections::BTreeSet<_> = up["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["path"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(actual, expected);
    assert!(
        up["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["kind"] == "directory")
    );
    let parents_only = evaluate_io(
        "$fs.list",
        &json!({"path":child_path,"direction":"up","hidden":true}),
        &permissions,
    );
    assert_eq!(parents_only["ok"], true);
    assert_eq!(
        parents_only["data"].as_array().unwrap().len(),
        expected.len() - 1
    );
    assert!(
        !parents_only["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["path"] == child_path)
    );
    let filtered = evaluate_io(
        "$fs.list",
        &json!({"path":child_path,"direction":"up","include_root":true,"hidden":true,"kind":"file"}),
        &permissions,
    );
    assert_eq!(filtered["data"], json!([]));
    for (recursive, count) in [(false, 1), (true, 2)] {
        let down = evaluate_io(
            "$fs.list",
            &json!({"path":child_path,"direction":"down","recursive":recursive,"kind":"file"}),
            &permissions,
        );
        assert_eq!(down["ok"], true);
        assert_eq!(down["data"].as_array().unwrap().len(), count);
        assert!(
            down["data"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row["path"] != dir.path("parent_file"))
        );
    }
    let search = evaluate_io(
        "$fs.search",
        &json!({"path":child_path,"direction":"up","include_root":true,"hidden":true}),
        &permissions,
    );
    assert_eq!(search["ok"], true);
    // Ancestor metadata (notably /tmp mtime) can change while other
    // tests run. Compare identities and kinds rather than snapshots.
    let found: std::collections::BTreeSet<_> = search["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["path"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(found, expected);
    assert!(
        search["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["kind"] == "directory")
    );
    for invalid in [
        json!({"direction":"up","recursive":true}),
        json!({"direction":"both"}),
        json!({"include_ancestors":true}),
    ] {
        let mut args = invalid;
        args["path"] = json!(child_path);
        assert_eq!(evaluate_io("$fs.list", &args, &permissions)["ok"], false);
    }
}

#[test]
fn directory_scan_limit_counts_matches_not_excluded_entries() {
    let dir = Scratch::new();
    let permissions = OsPermissions::default();
    fs::create_dir(dir.0.join("nested")).unwrap();
    fs::write(dir.0.join("ignore.bin"), "ignored").unwrap();
    fs::write(dir.0.join(".hidden.txt"), "hidden").unwrap();
    fs::write(dir.0.join("nested/match.txt"), "match").unwrap();
    let path = dir.path(".");
    for name in ["$fs.list", "$fs.search"] {
        let none = evaluate_io(
            name,
            &json!({"path":path,"recursive":true,"kind":"file","pattern":"*.absent","limit":0}),
            &permissions,
        );
        assert_eq!(none["ok"], true, "{none}");
        assert_eq!(none["data"], json!([]));
        let exact = evaluate_io(
            name,
            &json!({"path":path,"recursive":true,"kind":"file","pattern":"*.txt","limit":1}),
            &permissions,
        );
        assert_eq!(exact["ok"], true, "{exact}");
        assert_eq!(exact["data"].as_array().unwrap().len(), 1);
        assert_eq!(exact["data"][0]["name"], "match.txt");
        // The explicit root is included even if it does not match the filter.
        let root_only = evaluate_io(
            name,
            &json!({"path":path,"recursive":true,"include_root":true,"kind":"file","pattern":"*.absent","limit":1}),
            &permissions,
        );
        assert_eq!(root_only["ok"], true, "{root_only}");
        assert_eq!(root_only["data"].as_array().unwrap().len(), 1);
        assert_eq!(root_only["data"][0]["kind"], "directory");
        let truncated = evaluate_io(
            name,
            &json!({"path":path,"recursive":true,"hidden":true,"kind":"file","pattern":"*.txt","limit":1}),
            &permissions,
        );
        assert_eq!(truncated["status"], "partial", "{truncated}");
        assert_eq!(truncated["data"].as_array().unwrap().len(), 1);
        assert_eq!(truncated["errors"][0]["message"], "entry limit reached");
        for invalid in [json!({"kind":3}), json!({"pattern":false})] {
            let mut args = invalid;
            args["path"] = json!(path);
            let error = evaluate_io(name, &args, &permissions);
            assert_eq!(error["ok"], false, "{error}");
        }
    }
}

#[cfg(unix)]
#[test]
fn directory_scan_does_not_follow_symbolic_links() {
    use std::os::unix::fs::symlink;

    let dir = Scratch::new();
    let external = Scratch::new();
    fs::write(external.0.join("outside.txt"), "external").unwrap();
    symlink(&external.0, dir.0.join("link")).unwrap();
    let permissions = OsPermissions::default();
    let rows = evaluate_io(
        "$fs.search",
        &json!({"path":dir.path("."),"recursive":true}),
        &permissions,
    );
    assert_eq!(rows["ok"], true, "{rows}");
    assert_eq!(rows["data"].as_array().unwrap().len(), 1);
    assert_eq!(rows["data"][0]["name"], "link");
    assert_eq!(rows["data"][0]["kind"], "symlink");
    assert_eq!(
        evaluate_io("$fs.list", &json!(dir.path("link")), &permissions)["ok"],
        false
    );
}

#[test]
fn bounded_reads_comparison_and_directory_measurement() {
    let dir = Scratch::new();
    let permissions = OsPermissions::parse("all");
    let text = "a".repeat(150_000);
    let a = dir.path("a.txt");
    let b = dir.path("b.txt");
    fs::write(&a, &text).unwrap();
    fs::write(&b, &text).unwrap();
    assert_eq!(
        evaluate_io(
            "$fs.read",
            &json!({"path":a,"max_bytes":150_000}),
            &permissions
        )["data"],
        text
    );
    assert_eq!(
        evaluate_io(
            "$fs.read",
            &json!({"path":a,"max_bytes":149_999}),
            &permissions
        )["ok"],
        false
    );
    assert_eq!(
        evaluate_io("$fs.compare", &json!([a, b]), &permissions)["data"],
        true
    );
    fs::write(&b, format!("{}b", "a".repeat(149_999))).unwrap();
    assert_eq!(
        evaluate_io("$fs.compare", &json!([a, b]), &permissions)["data"],
        false
    );
    assert_eq!(
        evaluate_io(
            "$fs.size",
            &json!({"path":dir.0.to_str().unwrap(),"recursive":true}),
            &permissions
        )["data"],
        300_000
    );
}

#[test]
fn pure_functions_and_io_render_guard() {
    assert_eq!(
        resolve_value(&json!({"$array.unique":[1,2,1]}), &Value::Null).unwrap(),
        json!([1, 2])
    );
    assert_eq!(
        resolve_value(&json!({"$json.decode":"[1,2]"}), &Value::Null).unwrap(),
        json!([1, 2])
    );
    assert!(resolve_value(&json!({"$fs.exists":"."}), &Value::Null).is_err());
    assert_eq!(
        resolve_value(
            &json!({"$effect":{"id":"demo","on":"app.ready","run":{"$fs.list":"."},"initial":[]}}),
            &Value::Null
        )
        .unwrap(),
        json!([])
    );
}

#[test]
fn worker_completion_resumes_action_sequence() {
    let mut runtime = RuntimeCore::new(json!({"type":"rParagraph","id":"root","props":{"text":"Test"},"state":{"data":{"ready":false}},"on_global":{"app.ready":[
        {"$array.unique":{"items":[1,2,1],"into":"$/data/unique","job":"unique"}},
        {"$if":[{"$eq":["$/data/unique",[1,2]]},{"action":"set","target":"$/data/ready","value":true},null]}
    ]}})).unwrap();
    runtime.start_os_runtime();
    runtime.start_os_runtime();
    assert_eq!(runtime.state.get("$/data/ready"), Some(&json!(false)));
    let jobs = runtime.take_os_tasks();
    assert_eq!(jobs.len(), 1);
    for job in jobs {
        assert!(runtime.finish_os_task(job.run()));
    }
    assert_eq!(runtime.state.get("$/data/ready"), Some(&json!(true)));
    assert_eq!(
        runtime.state.get("$/runtime/jobs/unique/ok"),
        Some(&json!(true))
    );
}

#[cfg(target_os = "linux")]
#[test]
fn ownership_can_preserve_either_attribute() {
    use std::os::unix::fs::MetadataExt;
    let dir = Scratch::new();
    let file = dir.path("a");
    fs::write(&file, "test").unwrap();
    let before = fs::metadata(&file).unwrap();
    let permissions = OsPermissions::parse("write");
    assert_eq!(
        evaluate_io(
            "$fs.chown",
            &json!({"path":file,"user":null,"group":before.gid()}),
            &permissions
        )["ok"],
        true
    );
    let after = fs::metadata(&file).unwrap();
    assert_eq!((before.uid(), before.gid()), (after.uid(), after.gid()));
}

#[test]
fn advanced_table_range_and_cell_clamp() {
    use ratatui::{buffer::Buffer, layout::Rect};
    use tetelestui::builders::advanced_table::{
        advanced_table_state_from_value, project_advanced_table_state,
        render_advanced_table_to_buffer,
    };
    let node = json!({"type":"yAdvancedTable","id":"paths","props":{
        "columns":[{"key":"owner","width":"length:8","scroll":false},{"key":"path","width":"length:12"}],
        "data":[{"owner":"a:b","path":"short"},{"owner":"a:b","path":"012345678901234567890"},{"owner":"a:b","path":"abcdefghijklmnop"}],
        "value_field":"path","multiple":true,"selection":{"mode":"multi","navigation":"cursor","marker":"cursor"},
        "cell_scroll":true,"scroll":{"clamp_cells":true,"page_overlap":2},"status_line":true
    }});
    let area = Rect::new(0, 0, 21, 7);
    let mut buffer = Buffer::empty(area);
    let mut state = advanced_table_state_from_value(&node).unwrap();
    state.table.focus.set(true);
    render_advanced_table_to_buffer(area, &mut buffer, &node, &mut state).unwrap();
    state.table.set_lead(Some(0), false);
    assert!(state.toggle_range());
    state.table.set_lead(Some(2), false);
    assert!(state.toggle_range());
    assert_eq!(state.selected_indices(), vec![0, 1, 2]);
    assert!(state.toggle_range());
    state.table.set_lead(Some(0), false);
    assert!(state.toggle_range());
    assert!(state.selected_indices().is_empty());
    assert!(state.select_visible_rows());
    assert_eq!(state.selected_indices(), vec![0, 1, 2]);
    assert!(state.invert_visible_rows());
    assert!(state.selected_indices().is_empty());
    assert!(state.scroll(100, 0));
    render_advanced_table_to_buffer(area, &mut buffer, &node, &mut state).unwrap();
    assert_eq!(project_advanced_table_state(&state)["x_offset"], 9);
}

#[test]
fn schema_permissions_are_required_for_sensitive_operations() {
    let scratch = Scratch::new();
    let file = scratch.path("a.txt");
    let args = json!([file, "abc"]);
    for (app, allowed) in [
        (json!({}), false),
        (json!({"permissions": ["write"]}), true),
        (json!({"permissions": ["$fs.write"]}), true),
        (json!({"permissions": ["fs.write"]}), true),
        (json!({"permissions": ["all"]}), true),
        (json!({"permissions": ["read"]}), false),
        (json!({"permissions": ["$fs.overwrite"]}), false),
        (json!({"permissions": []}), false),
    ] {
        let permissions = OsPermissions::from_schema(&json!({"app":app})).unwrap();
        assert_eq!(evaluate_io("$fs.write", &args, &permissions)["ok"], allowed);
        assert_eq!(
            evaluate_io("$fs.exists", &json!(file), &permissions)["ok"],
            true
        );
        if allowed {
            assert_eq!(fs::read_to_string(&file).unwrap(), "abc");
            fs::remove_file(&file).unwrap();
        } else {
            assert!(!scratch.0.join("a.txt").exists());
        }
    }
    for value in [json!(false), json!(null), json!([1]), json!(["wrtie"])] {
        let error = RuntimeCore::new(
            json!({"type":"rParagraph","props":{"text":"Test"},"app":{"permissions":value}}),
        )
        .err()
        .expect("invalid allowlist");
        assert!(error.to_string().contains("app.permissions"));
    }
}

#[test]
fn schema_permissions_apply_to_workers_and_legacy_actions() {
    let scratch = Scratch::new();
    let file = scratch.path("modern.txt");
    let old = scratch.path("legacy.json");
    for allowed in [true, false] {
        let mut schema = json!({
            "type":"rParagraph", "props":{"text":"Test"},
            "on_global":{"app.ready":[
                {"$fs.overwrite":{"path":file,"text":"A","result":"$/data/out","on_error":"continue"}},
                {"action":"file.output","path":old,"payload":true}
            ]}
        });
        if allowed {
            schema["app"] = json!({"permissions":["all"]});
        }
        let mut runtime = RuntimeCore::new(schema).unwrap();
        runtime.start_os_runtime();
        let tasks = runtime.take_os_tasks();
        assert_eq!(tasks.len(), 1);
        for task in tasks {
            assert!(runtime.finish_os_task(task.run()));
        }
        assert_eq!(runtime.state.get("$/data/out/ok"), Some(&json!(allowed)));
        assert_eq!(scratch.0.join("modern.txt").exists(), allowed);
        assert_eq!(scratch.0.join("legacy.json").exists(), allowed);
        if allowed {
            fs::remove_file(&file).unwrap();
            fs::remove_file(&old).unwrap();
        }
        let results = runtime.actions.clone().execute_value(
            &mut runtime,
            &json!({"action":"process.spawn"}),
            &Value::Null,
            0,
        );
        let message = results[0].message.as_deref().unwrap();
        assert!(message.contains(if allowed {
            "program"
        } else {
            "app.permissions"
        }));
    }
}

#[test]
fn archive_round_trip_binary_files_directories_and_limits() {
    let dir = Scratch::new();
    let source = dir.path("source");
    fs::create_dir_all(dir.0.join("source/empty")).unwrap();
    fs::create_dir_all(dir.0.join("source/nested")).unwrap();
    let data: Vec<u8> = (0..4097).map(|i| (i % 256) as u8).collect();
    fs::write(dir.0.join("source/nested/data.bin"), &data).unwrap();
    let archive = dir.path("files.tar");
    let result = evaluate_io(
        "$archive.create",
        &json!([source, archive]),
        &OsPermissions::parse("all"),
    );
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(result["data"]["entries"], 4);
    let original = fs::read(&archive).unwrap();
    let list = evaluate_io(
        "$archive.list",
        &json!(archive),
        &OsPermissions::parse("all"),
    );
    assert_eq!(list["ok"], true, "{list}");
    assert_eq!(list["data"].as_array().unwrap().len(), 4);
    assert!(
        list["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["path"] == "source/nested/data.bin"
                && e["size"].as_u64() == Some(data.len() as u64))
    );
    let output = dir.path("restored");
    let result = evaluate_io(
        "$archive.extract",
        &json!([archive, output]),
        &OsPermissions::parse("all"),
    );
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(
        fs::read(dir.0.join("restored/source/nested/data.bin")).unwrap(),
        data
    );
    assert!(dir.0.join("restored/source/empty").is_dir());
    // Existing destinations are never overwritten or merged.
    assert_eq!(
        evaluate_io(
            "$archive.create",
            &json!([source, archive]),
            &OsPermissions::parse("all")
        )["ok"],
        false
    );
    assert_eq!(
        evaluate_io(
            "$archive.extract",
            &json!([archive, output]),
            &OsPermissions::parse("all")
        )["ok"],
        false
    );
    assert_eq!(fs::read(&archive).unwrap(), original);
    let denied = OsPermissions::from_schema(&json!({"app":{"permissions":["read"]}})).unwrap();
    assert_eq!(
        evaluate_io(
            "$archive.extract",
            &json!([archive, dir.path("denied")]),
            &denied
        )["errors"][0]["code"],
        "permission_denied"
    );
    assert_eq!(
        evaluate_io(
            "$archive.extract",
            &json!({"path":archive,"to":dir.path("limited"),"max_bytes":100}),
            &OsPermissions::parse("all")
        )["ok"],
        false
    );
    assert!(!dir.0.join("limited").exists());
    assert_eq!(
        evaluate_io(
            "$archive.create",
            &json!({"from":source,"to":dir.path("too-small.tar"),"limit":1}),
            &OsPermissions::parse("all")
        )["ok"],
        false
    );
    assert!(!dir.0.join("too-small.tar").exists());
}

#[test]
fn archive_rejects_traversal_links_and_invalid_headers_before_extraction() {
    let dir = Scratch::new();
    let file = dir.path("file.txt");
    let archive = dir.path("valid.tar");
    fs::write(&file, "test").unwrap();
    assert_eq!(
        evaluate_io(
            "$archive.create",
            &json!([file, archive]),
            &OsPermissions::parse("all")
        )["ok"],
        true
    );
    let bytes = fs::read(&archive).unwrap();
    for (i, path, kind) in [
        (0, "../escape.txt", b'0'),
        (1, "/absolute.txt", b'0'),
        (2, "C:escape.txt", b'0'),
        (3, "link", b'2'),
        (4, "link", b'1'),
        (5, "device", b'3'),
    ] {
        let mut invalid = bytes.clone();
        invalid[..100].fill(0);
        invalid[..path.len()].copy_from_slice(path.as_bytes());
        invalid[156] = kind;
        invalid[148..156].fill(b' ');
        let checksum: u64 = invalid[..512].iter().map(|b| u64::from(*b)).sum();
        invalid[148..156].copy_from_slice(format!("{checksum:06o}\0 ").as_bytes());
        let path = dir.path(&format!("invalid-{i}.tar"));
        fs::write(&path, invalid).unwrap();
        let target = dir.path(&format!("output-{i}"));
        let result = evaluate_io(
            "$archive.extract",
            &json!([path, target]),
            &OsPermissions::parse("all"),
        );
        assert_eq!(result["ok"], false, "{result}");
        assert!(!std::path::Path::new(&target).exists());
    }
    let path = dir.path("corrupt.tar");
    let mut invalid = bytes;
    invalid[0] ^= 1;
    fs::write(&path, invalid).unwrap();
    assert_eq!(
        evaluate_io("$archive.list", &json!(path), &OsPermissions::parse("all"))["ok"],
        false
    );
    assert!(!dir.0.join("escape.txt").exists());
}

#[cfg(windows)]
#[test]
fn windows_hash_and_process_query() {
    let dir = Scratch::new();
    let path = dir.path("test [literal].txt");
    fs::write(&path, b"abc").unwrap();
    let permissions = OsPermissions::parse("all");
    let hash = evaluate_io("$fs.hash", &json!(path), &permissions);
    assert_eq!(hash["ok"], true, "{hash}");
    assert_eq!(
        hash["data"],
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let processes = evaluate_io("$process.list", &json!({}), &permissions);
    assert_eq!(processes["ok"], true, "{processes}");
    assert!(
        processes["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["pid"].as_u64() == Some(u64::from(std::process::id())))
    );
}

#[cfg(target_os = "linux")]
#[test]
fn archive_ustar_interoperates_with_system_tar() {
    use std::process::Command;
    let scratch = Scratch::new();
    let base = scratch.path("source");
    let nested = format!("{}/{}", "a".repeat(80), "b".repeat(40));
    fs::create_dir_all(scratch.0.join("source").join(&nested)).unwrap();
    fs::write(
        scratch.0.join("source").join(&nested).join("file.bin"),
        [0, 1, 2, 255],
    )
    .unwrap();
    let external = scratch.path("external.tar");
    let status = Command::new("tar")
        .args(["--format=ustar", "-cf", &external, "-C"])
        .arg(&scratch.0)
        .arg("source")
        .status()
        .unwrap();
    assert!(status.success());
    let target = scratch.path("output");
    let permissions = OsPermissions::parse("all");
    let result = evaluate_io("$archive.extract", &json!([external, target]), &permissions);
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(
        fs::read(
            scratch
                .0
                .join("output/source")
                .join(&nested)
                .join("file.bin")
        )
        .unwrap(),
        vec![0, 1, 2, 255]
    );
    let own = scratch.path("own.tar");
    let result = evaluate_io("$archive.create", &json!([base, own]), &permissions);
    assert_eq!(result["ok"], true, "{result}");
    let output = Command::new("tar").args(["-tf", &own]).output().unwrap();
    assert!(output.status.success());
    let listing = String::from_utf8(output.stdout).unwrap();
    let expected = format!("source/{nested}/file.bin");
    assert!(listing.lines().any(|name| name == expected.as_str()));
}

#[test]
fn permission_free_metadata_and_explicit_sensitive_grants() {
    use tetelestui::schema::os_functions::{IO_FUNCTIONS, requires_permission};
    let scratch = Scratch::new();
    let file = scratch.path("metadata.txt");
    fs::write(&file, "content").unwrap();
    for schema in [json!({}), json!({"app":{"permissions":[]}})] {
        let permissions = OsPermissions::from_schema(&schema).unwrap();
        for name in IO_FUNCTIONS
            .iter()
            .copied()
            .filter(|name| requires_permission(name))
        {
            // Deliberately pass invalid arguments. Denial must happen BEFORE I/O
            // or argument interpretation (and before any external process).
            assert_eq!(
                evaluate_io(name, &Value::Null, &permissions)["errors"][0]["code"],
                "permission_denied",
                "{name}"
            );
        }
        assert_eq!(
            evaluate_io("$fs.exists", &json!(file), &permissions)["data"],
            true
        );
        assert_eq!(
            evaluate_io("$fs.stat", &json!(file), &permissions)["ok"],
            true
        );
        assert_eq!(
            evaluate_io("$fs.list", &json!(scratch.0), &permissions)["ok"],
            true
        );
        assert_eq!(
            evaluate_io("$os.info", &Value::Null, &permissions)["ok"],
            true
        );
    }
    let read = OsPermissions::from_schema(&json!({"app":{"permissions":["$fs.read"]}})).unwrap();
    assert_eq!(
        evaluate_io("$fs.read", &json!(file), &read)["data"],
        "content"
    );
    assert_eq!(
        evaluate_io("$fs.overwrite", &json!([file, "changed"]), &read)["errors"][0]["code"],
        "permission_denied"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "content");
}

#[test]
fn watcher_publishes_changes_before_completion_and_can_be_cancelled() {
    use std::{
        thread,
        time::{Duration, Instant},
    };
    let scratch = Scratch::new();
    let path = scratch.path("watched.txt");
    fs::write(&path, "old").unwrap();
    let mut runtime = RuntimeCore::new(json!({
        "app":{"permissions":["$fs.watch"]},
        "type":"rParagraph","props":{"text":"Watch"},
        "on_global":{"app.ready":{"$fs.watch":{
            "path":path,"interval_ms":250,"timeout_ms":8000,"job":"watch","await":false,
            "result":"$/data/watch_result"
        }}}
    }))
    .unwrap();
    runtime.start_os_runtime();
    let tasks = runtime.take_os_tasks();
    assert_eq!(tasks.len(), 1);
    let worker = thread::spawn(move || tasks.into_iter().next().unwrap().run());
    let wait_for = |runtime: &mut RuntimeCore, expected: u64| {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            runtime.poll_os_progress();
            if runtime
                .state
                .get("$/runtime/jobs/watch/progress/revision")
                .and_then(Value::as_u64)
                == Some(expected)
            {
                return true;
            }
            thread::sleep(Duration::from_millis(20));
        }
        false
    };
    let started = wait_for(&mut runtime, 0);
    fs::write(&path, "new and longer").unwrap();
    let changed = started && wait_for(&mut runtime, 1);
    let recorded = runtime
        .state
        .get("$/runtime/jobs/watch/progress/changes")
        .cloned();
    runtime.execute_action(&json!({"$job.cancel":"watch"}));
    assert!(runtime.finish_os_task(worker.join().unwrap()));
    assert!(started && changed, "watch did not publish live progress");
    assert_eq!(recorded.unwrap()[0]["change"], "modified");
    assert_eq!(
        runtime.state.get("$/data/watch_result/status"),
        Some(&json!("cancelled"))
    );
}

#[cfg(target_os = "linux")]
#[test]
fn regular_file_move_across_actual_devices_when_available() {
    use std::os::unix::fs::MetadataExt;
    let source = Scratch::new();
    let shm = std::path::Path::new("/dev/shm");
    let Ok(meta) = fs::metadata(shm) else {
        eprintln!("cross-device fixture unavailable");
        return;
    };
    if meta.dev() == fs::metadata(&source.0).unwrap().dev() {
        eprintln!("no distinct test filesystem");
        return;
    }
    let directory = shm.join(source.0.file_name().unwrap());
    if let Err(error) = fs::create_dir(&directory) {
        eprintln!("cross-device fixture unavailable: {error}");
        return;
    }
    let dest = Scratch(directory);
    let path = source.path("original.txt");
    fs::write(&path, "cross-device move").unwrap();
    let before = fs::metadata(&path).unwrap();
    let result = evaluate_io(
        "$fs.move",
        &json!([path, dest.0]),
        &OsPermissions::parse("$fs.move"),
    );
    assert_eq!(result["ok"], true, "{result}");
    assert!(!std::path::Path::new(&path).exists());
    let moved = dest.0.join("original.txt");
    assert_eq!(fs::read_to_string(&moved).unwrap(), "cross-device move");
    let after = fs::metadata(moved).unwrap();
    assert_eq!(
        (before.uid(), before.gid(), before.mode() & 0o7777),
        (after.uid(), after.gid(), after.mode() & 0o7777)
    );
}

#[test]
fn gzip_archive_round_trip_and_checksum_validation() {
    let scratch = Scratch::new();
    let permissions = OsPermissions::parse("all");
    fs::create_dir(scratch.0.join("source")).unwrap();
    // Multiple chunks, both highly compressible and irregular data.
    let data: Vec<u8> = (0..400_000u32)
        .map(|n| {
            if n < 180_000 {
                42
            } else {
                (n.wrapping_mul(2654435761) >> 17) as u8
            }
        })
        .collect();
    fs::write(scratch.0.join("source/data.bin"), &data).unwrap();
    let archive = scratch.path("files.tar.gz");
    let result = evaluate_io(
        "$archive.create",
        &json!([scratch.path("source"), archive]),
        &permissions,
    );
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(result["data"]["path"], archive);
    let original = fs::read(&archive).unwrap();
    assert_eq!(&original[..3], &[0x1f, 0x8b, 8]);
    let list = evaluate_io("$archive.list", &json!(archive), &permissions);
    assert_eq!(list["ok"], true, "{list}");
    assert_eq!(list["data"].as_array().unwrap().len(), 2);
    let result = evaluate_io(
        "$archive.extract",
        &json!([archive, scratch.path("restored")]),
        &permissions,
    );
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(
        fs::read(scratch.0.join("restored/source/data.bin")).unwrap(),
        data
    );
    let result = evaluate_io(
        "$archive.extract",
        &json!({"path":archive,"to":scratch.path("limited"),"max_bytes":100,"limit":2}),
        &permissions,
    );
    assert_eq!(result["ok"], false);
    assert!(!scratch.0.join("limited").exists());
    for (name, corrupted) in [
        ("bad-crc.tgz", {
            let mut bytes = original.clone();
            let last = bytes.len() - 8;
            bytes[last] ^= 1;
            bytes
        }),
        ("truncated.tgz", original[..original.len() - 5].to_vec()),
        (
            "multiple.tgz",
            [original.as_slice(), original.as_slice()].concat(),
        ),
    ] {
        let path = scratch.path(name);
        fs::write(&path, corrupted).unwrap();
        let result = evaluate_io(
            "$archive.extract",
            &json!([path, scratch.path("invalid-output")]),
            &permissions,
        );
        assert_eq!(result["ok"], false, "{name}: {result}");
        assert!(!scratch.0.join("invalid-output").exists());
    }
    let result = evaluate_io(
        "$archive.create",
        &json!({"from":scratch.path("source"),"to":scratch.path("named.archive"),"format":"tar.gz"}),
        &permissions,
    );
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(
        evaluate_io(
            "$archive.list",
            &json!(scratch.path("named.archive")),
            &permissions
        )["ok"],
        true
    );
    assert!(!fs::read_dir(&scratch.0).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".tetelestui-tar-")
    }));
}

#[cfg(target_os = "linux")]
#[test]
fn gzip_archive_interoperates_with_system_tar() {
    use std::process::Command;
    let scratch = Scratch::new();
    let permissions = OsPermissions::parse("all");
    fs::write(scratch.0.join("input.txt"), b"Hello gzip\n").unwrap();
    let external = scratch.path("external.tar.gz");
    assert!(
        Command::new("tar")
            .args(["--format=ustar", "-czf", &external, "-C"])
            .arg(&scratch.0)
            .arg("input.txt")
            .status()
            .unwrap()
            .success()
    );
    let result = evaluate_io(
        "$archive.extract",
        &json!([external, scratch.path("output")]),
        &permissions,
    );
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(
        fs::read(scratch.0.join("output/input.txt")).unwrap(),
        b"Hello gzip\n"
    );
    let own = scratch.path("own.tgz");
    let result = evaluate_io(
        "$archive.create",
        &json!([scratch.path("input.txt"), own]),
        &permissions,
    );
    assert_eq!(result["ok"], true, "{result}");
    let output = Command::new("tar")
        .args(["-xOzf", &own, "input.txt"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, b"Hello gzip\n");
}

#[test]
fn zip_archive_round_trip_store_deflate_and_limits() {
    let scratch = Scratch::new();
    let permissions = OsPermissions::parse("all");
    fs::create_dir_all(scratch.0.join("source/empty")).unwrap();
    fs::create_dir_all(scratch.0.join("source/nested")).unwrap();
    let data: Vec<u8> = (0..400_000u32)
        .map(|n| {
            if n < 180_000 {
                42
            } else {
                (n.wrapping_mul(2654435761) >> 17) as u8
            }
        })
        .collect();
    fs::write(scratch.0.join("source/nested/data.bin"), &data).unwrap();
    fs::write(scratch.0.join("source/nested/empty.txt"), b"").unwrap();
    fs::write(
        scratch.0.join("source/nested/ελληνικά.txt"),
        b"UTF-8 filename",
    )
    .unwrap();
    for compression in ["store", "deflate"] {
        let archive = scratch.path(&format!("{compression}.zip"));
        let result = evaluate_io(
            "$archive.create",
            &json!({"from":scratch.path("source"),"to":archive,"compression":compression}),
            &permissions,
        );
        assert_eq!(result["ok"], true, "{result}");
        assert_eq!(result["data"]["entries"], 6);
        assert_eq!(result["data"]["bytes"], data.len() + 14);
        let original = fs::read(&archive).unwrap();
        assert_eq!(&original[..4], b"PK\x03\x04");
        let listing = evaluate_io("$archive.list", &json!(archive), &permissions);
        assert_eq!(listing["ok"], true, "{listing}");
        let entries = listing["data"].as_array().unwrap();
        assert_eq!(entries.len(), 6);
        assert!(
            entries
                .iter()
                .any(|entry| entry["path"] == "source/nested/data.bin"
                    && entry["size"] == data.len())
        );
        let target = scratch.path(&format!("{compression}-output"));
        let result = evaluate_io("$archive.extract", &json!([archive, target]), &permissions);
        assert_eq!(result["ok"], true, "{result}");
        assert_eq!(
            fs::read(PathBuf::from(&target).join("source/nested/data.bin")).unwrap(),
            data
        );
        assert!(PathBuf::from(&target).join("source/empty").is_dir());
        assert_eq!(
            fs::read(PathBuf::from(&target).join("source/nested/empty.txt")).unwrap(),
            b""
        );
        assert_eq!(
            fs::read(PathBuf::from(&target).join("source/nested/ελληνικά.txt")).unwrap(),
            b"UTF-8 filename"
        );
        assert_eq!(
            evaluate_io(
                "$archive.create",
                &json!([scratch.path("source"), archive]),
                &permissions
            )["ok"],
            false
        );
        assert_eq!(
            evaluate_io("$archive.extract", &json!([archive, target]), &permissions)["ok"],
            false
        );
        assert_eq!(fs::read(&archive).unwrap(), original);
        let limited = scratch.path(&format!("{compression}-limited"));
        assert_eq!(
            evaluate_io(
                "$archive.extract",
                &json!({"path":archive,"to":limited,"max_bytes":100}),
                &permissions
            )["ok"],
            false
        );
        assert!(!PathBuf::from(&limited).exists());
        assert_eq!(
            evaluate_io(
                "$archive.list",
                &json!({"path":archive,"limit":1}),
                &permissions
            )["ok"],
            false
        );
        let denied = OsPermissions::parse("read");
        assert_eq!(
            evaluate_io("$archive.extract", &json!([archive, limited]), &denied)["errors"][0]["code"],
            "permission_denied"
        );
    }
    let explicit = scratch.path("explicit.archive");
    let result = evaluate_io(
        "$archive.create",
        &json!({"from":scratch.path("source"),"to":explicit,"format":"zip"}),
        &permissions,
    );
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(
        evaluate_io("$archive.list", &json!(explicit), &permissions)["ok"],
        true
    );
    assert!(
        fs::metadata(scratch.0.join("deflate.zip")).unwrap().len()
            < fs::metadata(scratch.0.join("store.zip")).unwrap().len()
    );
}

#[test]
fn zip_archive_rejects_bad_names_checksums_and_local_headers() {
    let scratch = Scratch::new();
    let permissions = OsPermissions::parse("all");
    let source = scratch.path("safe.txt");
    fs::write(&source, b"ZIP payload").unwrap();
    let archive = scratch.path("original.zip");
    let result = evaluate_io(
        "$archive.create",
        &json!({"from":source,"to":archive,"compression":"store"}),
        &permissions,
    );
    assert_eq!(result["ok"], true, "{result}");
    let bytes = fs::read(&archive).unwrap();
    let central =
        u32::from_le_bytes(bytes[bytes.len() - 6..bytes.len() - 2].try_into().unwrap()) as usize;
    assert_eq!(&bytes[central..central + 4], b"PK\x01\x02");
    let payload = 30 + "safe.txt".len();
    let mut traversal = bytes.clone();
    traversal[30..payload].copy_from_slice(b"../x.txt");
    traversal[central + 46..central + 54].copy_from_slice(b"../x.txt");
    let mut corrupt = bytes.clone();
    corrupt[payload] ^= 1;
    let mut mismatch = bytes.clone();
    mismatch[30] = b'X';
    let mut special = bytes.clone();
    special[central + 38..central + 42].copy_from_slice(&(0o120777u32 << 16).to_le_bytes());
    let mut encrypted = bytes.clone();
    encrypted[6] |= 1;
    encrypted[central + 8] |= 1;
    let mut unsupported = bytes.clone();
    unsupported[8] = 99;
    unsupported[central + 10] = 99;
    for (name, data) in [
        ("traversal", traversal),
        ("checksum", corrupt),
        ("local-name", mismatch),
        ("symlink", special),
        ("encrypted", encrypted),
        ("unsupported", unsupported),
        ("truncated", bytes[..bytes.len() - 1].to_vec()),
    ] {
        let path = scratch.path(&format!("{name}.zip"));
        let target = scratch.path(&format!("{name}-output"));
        fs::write(&path, data).unwrap();
        let result = evaluate_io("$archive.extract", &json!([path, target]), &permissions);
        assert_eq!(result["ok"], false, "{name}: {result}");
        assert!(
            !PathBuf::from(&target).exists(),
            "partial extraction: {name}"
        );
    }
    assert!(!scratch.0.join("x.txt").exists());
}

#[cfg(target_os = "linux")]
#[test]
fn zip_interoperates_with_python_zipfile_including_data_descriptors() {
    use std::process::Command;
    let scratch = Scratch::new();
    let permissions = OsPermissions::parse("all");
    let script = r#"
import io, sys, zipfile
from pathlib import Path
root = Path(sys.argv[1])
class NonSeekable(io.BytesIO):
    def seekable(self): return False
    def seek(self, *args): raise io.UnsupportedOperation('seek')
for method, name in [(zipfile.ZIP_STORED, 'external-store'), (zipfile.ZIP_DEFLATED, 'external-deflate')]:
    out = NonSeekable()
    with zipfile.ZipFile(out, 'w', compression=method) as z:
        z.comment = b'ordinary ZIP comment'
        z.writestr('folder/', b'')
        z.writestr('folder/empty.txt', b'')
        z.writestr('folder/ελληνικά.bin', bytes(range(256))*1000)
    (root/(name+'.zip')).write_bytes(out.getvalue())
with zipfile.ZipFile(root/'empty.zip', 'w'): pass
"#;
    let output = Command::new("python3")
        .args(["-c", script])
        .arg(&scratch.0)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let data: Vec<u8> = (0..256_000).map(|i| (i % 256) as u8).collect();
    for name in ["external-store", "external-deflate"] {
        let path = scratch.path(&format!("{name}.zip"));
        let target = scratch.path(name);
        let result = evaluate_io("$archive.extract", &json!([path, target]), &permissions);
        assert_eq!(result["ok"], true, "{name}: {result}");
        assert_eq!(
            fs::read(PathBuf::from(&target).join("folder/ελληνικά.bin")).unwrap(),
            data
        );
        assert_eq!(
            fs::read(PathBuf::from(&target).join("folder/empty.txt")).unwrap(),
            b""
        );
    }
    let empty = evaluate_io(
        "$archive.list",
        &json!(scratch.path("empty.zip")),
        &permissions,
    );
    assert_eq!(empty["ok"], true, "{empty}");
    assert_eq!(empty["data"], json!([]));
    fs::write(scratch.0.join("own.bin"), &data).unwrap();
    for compression in ["store", "deflate"] {
        let own = scratch.path(&format!("own-{compression}.zip"));
        let result = evaluate_io(
            "$archive.create",
            &json!({"from":scratch.path("own.bin"),"to":own,"compression":compression}),
            &permissions,
        );
        assert_eq!(result["ok"], true, "{result}");
        let output = Command::new("python3").args(["-c", "import sys, zipfile; from pathlib import Path; z=zipfile.ZipFile(sys.argv[1]); assert z.testzip() is None; assert z.read('own.bin') == Path(sys.argv[2]).read_bytes()", &own, &scratch.path("own.bin")]).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn foreground_process_requires_permission_and_a_terminal_host() {
    let args = json!({"program":"not-a-program"});
    let denied = evaluate_io("$process.interactive", &args, &OsPermissions::default());
    assert_eq!(denied["errors"][0]["code"], "permission_denied");
    let allowed =
        OsPermissions::from_schema(&json!({"app":{"permissions":["$process.interactive"]}}))
            .unwrap();
    let headless = evaluate_io("$process.interactive", &args, &allowed);
    assert_eq!(headless["errors"][0]["code"], "terminal_required");
    assert!(resolve_value(&json!({"$process.interactive":args}), &Value::Null).is_err());
    let mut runtime = RuntimeCore::new(json!({
        "type":"rParagraph", "id":"root", "props":{"text":"Foreground"},
        "app":{"permissions":["$process.interactive"]},
        "on_global":{"app.ready":[
            {"action":"set","target":"$/data/result","value":{"$process.interactive":args}},
            {"action":"set","target":"$/data/resumed","value":true}
        ]}
    }))
    .unwrap();
    runtime.start_os_runtime();
    let tasks = runtime.take_os_tasks();
    assert_eq!(tasks.len(), 1);
    for task in tasks {
        assert!(runtime.finish_os_task(task.run()));
    }
    assert_eq!(
        runtime.state.get("$/data/result/errors/0/code"),
        Some(&json!("terminal_required"))
    );
    assert_eq!(runtime.state.get("$/data/resumed"), Some(&json!(true)));
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn access_probe_does_not_create_or_modify_paths() {
    let dir = Scratch::new();
    let file = dir.path("access.txt");
    let absent = dir.path("absent.txt");
    fs::write(&file, "unchanged").unwrap();
    let permissions = OsPermissions::default();
    for (path, mode, expected) in [
        (&file, "read", true),
        (&file, "write", true),
        (&absent, "write", false),
    ] {
        let result = evaluate_io(
            "$fs.access",
            &json!({"path":path,"mode":mode}),
            &permissions,
        );
        assert_eq!(result["ok"], true, "{result}");
        assert_eq!(result["data"], expected, "{result}");
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), "unchanged");
    assert!(!dir.0.join("absent.txt").exists());
}

#[test]
fn trash_permissions_are_checked_before_accessing_the_system_bin() {
    let scratch = Scratch::new();
    let file = scratch.path("untouched.txt");
    fs::write(&file, "keep").unwrap();
    let denied = OsPermissions::default();
    for (name, args) in [
        ("$fs.trash", json!(file)),
        ("$fs.trash.list", json!({})),
        ("$fs.restore", json!("not-an-id")),
    ] {
        let result = evaluate_io(name, &args, &denied);
        assert_eq!(result["errors"][0]["code"], "permission_denied", "{name}");
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), "keep");
}

#[cfg(windows)]
#[test]
#[ignore = "requires a Windows desktop and a local drive with recycling enabled"]
fn windows_recycle_bin_round_trip() {
    let scratch = Scratch::new();
    let file = scratch.path("recycle-test.txt");
    fs::write(&file, "original bytes").unwrap();
    let permissions = OsPermissions::from_schema(&json!({"app":{"permissions":[
        "$fs.trash", "$fs.trash.list", "$fs.restore"
    ]}}))
    .unwrap();
    let result = evaluate_io("$fs.trash", &json!(file), &permissions);
    assert_eq!(result["ok"], true, "{result}");
    assert!(!std::path::Path::new(&file).exists());
    let listing = evaluate_io("$fs.trash.list", &json!({}), &permissions);
    assert_eq!(listing["ok"], true, "{listing}");
    let id = listing["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| {
            row["original_path"]
                .as_str()
                .is_some_and(|p| p.eq_ignore_ascii_case(&file))
        })
        .expect("test file in Recycle Bin")["id"]
        .clone();
    fs::write(&file, "conflict").unwrap();
    let conflict = evaluate_io("$fs.restore", &id, &permissions);
    assert_eq!(conflict["ok"], false, "{conflict}");
    assert_eq!(fs::read_to_string(&file).unwrap(), "conflict");
    fs::remove_file(&file).unwrap();
    let result = evaluate_io("$fs.restore", &id, &permissions);
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(fs::read_to_string(&file).unwrap(), "original bytes");
}
