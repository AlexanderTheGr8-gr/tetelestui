use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

/// Supported on-disk Tetelestui schema formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaFormat {
    Json,
    Yaml,
    Hjson,
}

impl SchemaFormat {
    /// Detect a schema format from its filename extension.
    pub fn from_path(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase);

        match extension.as_deref() {
            Some("json") => Ok(Self::Json),
            Some("yaml" | "yml") => Ok(Self::Yaml),
            Some("hjson") => Ok(Self::Hjson),
            Some(ext) => bail!(
                "unsupported schema format '.{ext}' for {}; expected .json, .yaml/.yml, or .hjson",
                path.display()
            ),
            None => bail!(
                "cannot detect schema format for {}; expected a .json, .yaml/.yml, or .hjson extension",
                path.display()
            ),
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Json => "JSON",
            Self::Yaml => "YAML",
            Self::Hjson => "HJSON",
        }
    }
}

/// Parse Tetelestui schema source into the one runtime representation used by
/// every supported input format.
pub fn load_schema_value_from_source(source: &str, format: SchemaFormat) -> Result<Value> {
    match format {
        SchemaFormat::Json => serde_json::from_str(source).context("failed to parse schema JSON"),
        SchemaFormat::Yaml => serde_saphyr::from_str(source).context("failed to parse schema YAML"),
        SchemaFormat::Hjson => nu_json::from_str(source).context("failed to parse schema HJSON"),
    }
}

/// Load inline CLI schema text. Scalar parse results are not schema documents;
/// try the next format rather than accepting a scalar from an earlier parser.
/// Inline schemas may import absolute data-file paths only.
pub fn load_schema_value_from_inline_source(source: &str) -> Result<Value> {
    let mut errors = Vec::new();
    for format in [SchemaFormat::Json, SchemaFormat::Hjson, SchemaFormat::Yaml] {
        match load_schema_value_from_source(source, format) {
            Ok(mut schema) if schema.is_object() => {
                super::sugar::expand_path_aliases(&mut schema)?;
                load_data_files(&mut schema, None)?;
                return Ok(schema);
            }
            Ok(_) => errors.push(format!("{}: schema must be an object", format.name())),
            Err(error) => errors.push(format!("{}: {error:#}", format.name())),
        }
    }
    bail!("invalid inline schema: {}", errors.join("; "))
}

pub fn load_schema_value_from_path(path: impl AsRef<Path>) -> Result<Value> {
    let path = path.as_ref();
    let format = SchemaFormat::from_path(path)?;
    let source = fs::read_to_string(path).with_context(|| {
        format!(
            "failed to read schema {} from {}",
            format.name(),
            path.display()
        )
    })?;

    let mut schema = load_schema_value_from_source(&source, format)
        .with_context(|| format!("schema source: {}", path.display()))?;
    super::sugar::expand_path_aliases(&mut schema)?;
    load_data_files(&mut schema, Some(path))?;
    Ok(schema)
}

/// File-backed initial state. `data_files` maps a path under `$/data/`,
/// `$/widgets/`, or `$/runtime/` to a path relative to the schema file
/// (or an absolute path).
/// Imports are loaded once at schema load, not during rendering.
fn load_data_files(schema: &mut Value, schema_path: Option<&Path>) -> Result<()> {
    let Some(files) = schema.get("data_files") else {
        return Ok(());
    };
    let files = files
        .as_object()
        .context("data_files must be an object")?
        .clone();
    for (destination, file) in files {
        let raw_path = file
            .as_str()
            .with_context(|| format!("data_files[{destination}] must be a path string"))?;
        if raw_path.is_empty() {
            bail!("data_files[{destination}] path must not be empty");
        }
        let external = Path::new(raw_path);
        let external = if external.is_absolute() {
            external.to_path_buf()
        } else {
            let schema_path = schema_path.with_context(|| {
                format!("data_files[{destination}] in an inline schema requires an absolute path")
            })?;
            schema_path
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join(external)
        };
        let format = SchemaFormat::from_path(&external)?;
        let source = fs::read_to_string(&external).with_context(|| {
            format!(
                "cannot load data_files[{destination}] from {}",
                external.display()
            )
        })?;
        let data = load_schema_value_from_source(&source, format).with_context(|| {
            format!(
                "invalid data_files[{destination}] in {}",
                external.display()
            )
        })?;
        let path = destination.strip_prefix("$/").context(
            "data_files destinations must start with $/data/, $/widgets/, or $/runtime/",
        )?;
        let mut parts = path.split('/');
        let Some(root) = parts.next() else {
            bail!("empty data_files destination");
        };
        if root != "data" && root != "widgets" && root != "runtime" {
            bail!(
                "data_files destination `{destination}` must use $/data/, $/widgets/, or $/runtime/"
            );
        }
        let segments: Vec<&str> = parts.collect();
        if segments.is_empty() || segments.iter().any(|part| part.is_empty()) {
            bail!("data_files destination `{destination}` requires a nonempty subpath");
        }
        crate::runtime::RuntimeState::check_schema_write(&destination, Some(&data))
            .map_err(anyhow::Error::msg)?;
        let state = schema
            .as_object_mut()
            .context("schema must be an object")?
            .entry("state")
            .or_insert_with(|| serde_json::json!({}));
        let mut target = state
            .as_object_mut()
            .context("schema.state must be an object")?
            .entry(root)
            .or_insert_with(|| serde_json::json!({}));
        for segment in &segments[..segments.len() - 1] {
            target = target
                .as_object_mut()
                .with_context(|| format!("data_files parent of `{destination}` must be an object"))?
                .entry(*segment)
                .or_insert_with(|| serde_json::json!({}));
        }
        target
            .as_object_mut()
            .with_context(|| format!("data_files parent of `{destination}` must be an object"))?
            .insert(segments[segments.len() - 1].to_owned(), data);
    }
    Ok(())
}

pub fn default_example_schema_path(example_name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join("json")
        .join(format!("{example_name}.json"))
}

pub fn load_example_schema(example_name: &str) -> Result<Value> {
    let path = env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| default_example_schema_path(example_name));

    load_schema_value_from_path(path)
}

pub fn load_example_schema_or(example_name: &str, fallback: impl FnOnce() -> Value) -> Value {
    if let Some(path) = env::args_os().nth(1).map(PathBuf::from) {
        return load_schema_value_from_path(&path).unwrap_or_else(|err| panic!("{err:#}"));
    }

    let path = default_example_schema_path(example_name);
    if path.exists() {
        load_schema_value_from_path(&path).unwrap_or_else(|err| panic!("{err:#}"))
    } else {
        fallback()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detects_supported_extensions_case_insensitively() {
        assert_eq!(
            SchemaFormat::from_path("app.JSON").unwrap(),
            SchemaFormat::Json
        );
        assert_eq!(
            SchemaFormat::from_path("app.yaml").unwrap(),
            SchemaFormat::Yaml
        );
        assert_eq!(
            SchemaFormat::from_path("app.YML").unwrap(),
            SchemaFormat::Yaml
        );
        assert_eq!(
            SchemaFormat::from_path("app.hjson").unwrap(),
            SchemaFormat::Hjson
        );
    }

    #[test]
    fn rejects_unknown_or_missing_extension() {
        assert!(SchemaFormat::from_path("app.toml").is_err());
        assert!(SchemaFormat::from_path("app").is_err());
    }

    #[test]
    fn path_loader_dispatches_json_yaml_and_hjson() {
        let root = std::env::temp_dir().join(format!(
            "tetelestui-schema-formats-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();

        let json_path = root.join("app.json");
        let yaml_path = root.join("app.yaml");
        let hjson_path = root.join("app.hjson");

        std::fs::write(&json_path, r#"{"name":"Tetelestui","enabled":true}"#).unwrap();
        std::fs::write(&yaml_path, "name: Tetelestui\nenabled: true\n").unwrap();
        std::fs::write(&hjson_path, "{\n  name: Tetelestui\n  enabled: true\n}\n").unwrap();

        let expected = json!({"name":"Tetelestui","enabled":true});
        assert_eq!(load_schema_value_from_path(&json_path).unwrap(), expected);
        assert_eq!(load_schema_value_from_path(&yaml_path).unwrap(), expected);
        assert_eq!(load_schema_value_from_path(&hjson_path).unwrap(), expected);

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn imports_local_files_relative_to_schema_and_preserves_authored_data() {
        let dir = std::env::temp_dir().join(format!("tetelestui-import-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let schema = dir.join("app.json");
        std::fs::write(dir.join("users.json"), r#"["alice","bob"]"#).unwrap();
        std::fs::write(
            &schema,
            r#"{
            "state":{"data":{"selected_user":"alice"}},
            "data_files":{"$/widgets/users":"users.json"}
        }"#,
        )
        .unwrap();
        let loaded = load_schema_value_from_path(&schema).unwrap();
        assert_eq!(
            loaded["state"]["widgets"]["users"],
            serde_json::json!(["alice", "bob"])
        );
        assert_eq!(loaded["state"]["data"]["selected_user"], "alice");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn imports_global_configuration_into_runtime_and_resolves_references() {
        let dir = std::env::temp_dir().join(format!(
            "tetelestui-runtime-config-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let schema_path = dir.join("app.json");
        std::fs::write(
            dir.join("settings.json"),
            r#"{"label":"Loaded from disk","columns":[{"key":"path","width":"fill:1"}]}"#,
        )
        .unwrap();
        std::fs::write(
            &schema_path,
            r#"{
                "state":{"runtime":{"config":{"existing":true}}},
                "data_files":{"$/runtime/config/picker":"settings.json"},
                "type":"rFill",
                "id":"root"
            }"#,
        )
        .unwrap();

        let schema = load_schema_value_from_path(&schema_path).unwrap();
        assert_eq!(schema["state"]["runtime"]["config"]["existing"], true);
        assert_eq!(
            schema["state"]["runtime"]["config"]["picker"]["label"],
            "Loaded from disk"
        );
        let runtime = crate::runtime::RuntimeCore::new(schema).unwrap();
        assert_eq!(
            runtime.state.get("$/runtime/config/picker/label"),
            Some(&json!("Loaded from disk"))
        );
        assert_eq!(
            runtime
                .state
                .get("$/runtime/config/picker/columns")
                .unwrap()[0]["key"],
            json!("path")
        );
        assert_eq!(
            runtime.state.get("$/runtime/config/existing"),
            Some(&json!(true))
        );
        assert_eq!(runtime.state.get("$/runtime/focused"), Some(&Value::Null));
        assert_eq!(
            crate::schema::resolve_schema_value(
                &json!("$/runtime/config/picker/columns"),
                &runtime.state.snapshot()
            )
            .unwrap(),
            json!([{"key":"path","width":"fill:1"}])
        );

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_invalid_import_destinations_and_missing_files() {
        let dir =
            std::env::temp_dir().join(format!("tetelestui-import-error-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let schema = dir.join("app.json");
        std::fs::write(dir.join("users.json"), "[]").unwrap();
        std::fs::write(&schema, r#"{"data_files":{"$/nodes/hijack":"users.json"}}"#).unwrap();
        assert!(load_schema_value_from_path(&schema).is_err());
        std::fs::write(&schema, r#"{"data_files":{"$/runtime":"users.json"}}"#).unwrap();
        assert!(load_schema_value_from_path(&schema).is_err());
        std::fs::write(
            &schema,
            r#"{"data_files":{"$/widgets/users":"missing.json"}}"#,
        )
        .unwrap();
        assert!(load_schema_value_from_path(&schema).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn json_yaml_and_hjson_normalize_to_the_same_value() {
        let expected = json!({
            "type": "rwTextInput",
            "props": {"placeholder": "Name"},
            "enabled": true,
            "order": 3
        });

        let json_source = r#"{
            "type":"rwTextInput",
            "props":{"placeholder":"Name"},
            "enabled":true,
            "order":3
        }"#;

        let yaml_source = r#"
type: rwTextInput
props:
  placeholder: Name
enabled: true
order: 3
"#;

        let hjson_source = r#"
{
  # HJSON comments and omitted commas are accepted.
  type: rwTextInput
  props: {
    placeholder: Name
  }
  enabled: true
  order: 3
}
"#;

        assert_eq!(
            load_schema_value_from_source(json_source, SchemaFormat::Json).unwrap(),
            expected
        );
        assert_eq!(
            load_schema_value_from_source(yaml_source, SchemaFormat::Yaml).unwrap(),
            expected
        );
        assert_eq!(
            load_schema_value_from_source(hjson_source, SchemaFormat::Hjson).unwrap(),
            expected
        );
    }
}
