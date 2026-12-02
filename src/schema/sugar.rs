//! Source-level shorthand. Expand aliases before evaluating expressions,
//! loading bindings or validating write permissions. Initial data is literal.
use anyhow::{Result, anyhow, bail};
use serde_json::{Map, Value};

fn expand_reference(reference: &str, aliases: &Map<String, Value>) -> Result<String> {
    let (negated, rest) = if let Some(rest) = reference.strip_prefix("$!@") {
        (true, rest)
    } else if let Some(rest) = reference.strip_prefix("$@") {
        (false, rest)
    } else {
        return Ok(reference.to_owned());
    };
    let (name, suffix) = rest
        .split_once('/')
        .map_or((rest, None), |(name, suffix)| (name, Some(suffix)));
    let base = aliases
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("unknown state path alias `{name}`"))?;
    let mut path = if negated {
        format!("$!{}", &base[1..])
    } else {
        base.to_owned()
    };
    if let Some(suffix) = suffix {
        path.push('/');
        path.push_str(suffix);
    }
    Ok(path)
}

fn expand_template(template: &str, aliases: &Map<String, Value>) -> Result<String> {
    let mut output = String::new();
    let mut rest = template;
    while let Some((prefix, placeholder)) = rest.split_once("{{") {
        output.push_str(prefix);
        output.push_str("{{");
        let (reference, tail) = placeholder
            .split_once("}}")
            .ok_or_else(|| anyhow!("$format_1 has an unclosed placeholder"))?;
        output.push_str(&expand_reference(reference.trim(), aliases)?);
        output.push_str("}}");
        rest = tail;
    }
    output.push_str(rest);
    Ok(output)
}

fn expand_keys(
    fields: &mut Map<String, Value>,
    aliases: &Map<String, Value>,
    expand_values: bool,
) -> Result<()> {
    let mut expanded = Map::new();
    for (key, mut value) in std::mem::take(fields) {
        let key = expand_reference(&key, aliases)?;
        if expand_values {
            expand_value(&mut value, aliases)?;
        }
        if expanded.insert(key.clone(), value).is_some() {
            bail!("duplicate state path after alias expansion: `{key}`");
        }
    }
    *fields = expanded;
    Ok(())
}

fn expand_value(value: &mut Value, aliases: &Map<String, Value>) -> Result<()> {
    match value {
        Value::String(reference) if reference.starts_with("$@") || reference.starts_with("$!@") => {
            *reference = expand_reference(reference, aliases)?;
        }
        Value::Array(items) => {
            for item in items {
                expand_value(item, aliases)?;
            }
        }
        Value::Object(fields) => {
            for (key, value) in fields {
                match (key.as_str(), value) {
                    ("$format_1", Value::String(template)) => {
                        *template = expand_template(template, aliases)?;
                    }
                    ("$set", Value::Object(assignments)) => {
                        expand_keys(assignments, aliases, true)?;
                    }
                    (_, value) => expand_value(value, aliases)?,
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// Expand document-local aliases exactly once on source input. Alias targets
/// must be absolute paths in the three state namespaces, not other aliases.
/// No additional state keys or mutable alias mappings are created.
pub(crate) fn expand_path_aliases(schema: &mut Value) -> Result<()> {
    let Some(root) = schema.as_object_mut() else {
        return Ok(());
    };
    let raw = root
        .remove("path_aliases")
        .unwrap_or_else(|| Value::Object(Map::new()));
    let aliases = raw
        .as_object()
        .ok_or_else(|| anyhow!("path_aliases must be an object"))?;
    for (name, value) in aliases {
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            bail!("invalid state path alias name `{name}`");
        }
        let path = value
            .as_str()
            .ok_or_else(|| anyhow!("state path alias `{name}` must be a string"))?;
        if !["$/data", "$/widgets", "$/runtime"].iter().any(|base| {
            path == *base || path.strip_prefix(*base).is_some_and(|s| s.starts_with('/'))
        }) || path.ends_with('/')
            || path.contains("//")
        {
            bail!("state path alias `{name}` must be a canonical state path");
        }
    }
    for (key, value) in root {
        match (key.as_str(), value) {
            ("state", _) => {} // Initial application data is not source syntax.
            ("data_files", Value::Object(files)) => expand_keys(files, aliases, false)?,
            (_, value) => expand_value(value, aliases)?,
        }
    }
    Ok(())
}

/// The runtime emits literal characters for punctuation and Space. Named
/// spellings avoid ambiguities when those characters are used in groups.
fn normalize_event_name(name: &str) -> String {
    if name.starts_with("key:") {
        if let Some(offset) = name.rfind([':', '+']) {
            let literal = match &name[offset + 1..] {
                "space" => " ",
                "comma" => ",",
                "pipe" => "|",
                "left_bracket" => "[",
                "right_bracket" => "]",
                _ => return name.to_owned(),
            };
            return format!("{}{literal}", &name[..offset + 1]);
        }
    }
    name.to_owned()
}

/// Is this prefix immediately before the key character? Do not confuse
/// the literal `+` or `:` key with a modifier or phase separator.
fn is_key_position(prefix: &str) -> bool {
    let Some(key) = prefix.strip_prefix("key:") else {
        return false;
    };
    let mut key = key
        .strip_prefix("repeat:")
        .or_else(|| key.strip_prefix("release:"))
        .unwrap_or(key);
    while let Some((modifier, tail)) = key.split_once('+') {
        if !matches!(
            modifier,
            "ctrl" | "alt" | "shift" | "super" | "hyper" | "meta"
        ) {
            break;
        }
        key = tail;
    }
    key.is_empty()
}

/// Expand whitespace-separated event names and explicit
/// `prefix:[suffix suffix]` groups. Punctuation is never a separator.
fn expand_event_names(names: &str) -> Result<Vec<String>> {
    // Normalized event maps contain literal Space keys. Accept the exact
    // single-event spelling for idempotence and existing schemas, but never
    // consume separator whitespace as a Space key in a compound binding.
    if names.strip_suffix(' ').is_some_and(is_key_position) {
        return Ok(vec![names.to_owned()]);
    }
    let mut expanded = Vec::new();
    let mut rest = names.trim_start();
    while !rest.is_empty() {
        let end = rest
            .find(|ch: char| ch.is_whitespace() || matches!(ch, '[' | ']'))
            .unwrap_or(rest.len());
        let (prefix, tail) = rest.split_at(end);
        if prefix.is_empty() {
            bail!("empty event name in `{names}`");
        }
        // A literal comma or pipe may be a key, but not a delimiter.
        if prefix.contains([',', '|'])
            && !prefix.strip_suffix([',', '|']).is_some_and(is_key_position)
        {
            bail!("event names must be separated by whitespace in `{names}`");
        }
        let literal_key = is_key_position(prefix);
        if let Some(group) = tail
            .strip_prefix('[')
            .filter(|group| prefix.ends_with(':') && !(literal_key && group.is_empty()))
        {
            let (body, next) = group
                .split_once(']')
                .ok_or_else(|| anyhow!("unclosed event group in `{names}`"))?;
            if body.trim().is_empty() {
                bail!("empty event group in `{names}`");
            }
            for suffix in body.split_whitespace() {
                if suffix.contains([',', '|', '[', ']']) {
                    bail!("invalid event group member in `{names}`");
                }
                expanded.push(normalize_event_name(&format!("{prefix}{suffix}")));
            }
            rest = next;
        } else if literal_key && tail.starts_with(['[', ']']) {
            // Preserve single literal bracket keys in normalized maps.
            expanded.push(format!("{prefix}{}", &tail[..1]));
            rest = &tail[1..];
        } else {
            if literal_key {
                bail!("missing key name in `{names}`; use `space` for Space");
            }
            expanded.push(normalize_event_name(prefix));
            rest = tail;
        }
        if rest.is_empty() {
            break;
        }
        if !rest.starts_with(char::is_whitespace) {
            bail!("missing event separator in `{names}`");
        }
        rest = rest.trim_start();
    }
    if expanded.is_empty() {
        bail!("empty event name in `{names}`");
    }
    Ok(expanded)
}

/// Normalize a binding table or ordered guarded binding groups into the
/// existing event -> action sequence representation, preserving dispatch-time
/// guards and event context. Single, already-normalized event maps are left
/// unchanged, including maps revisited during runtime rebuilds.
pub(crate) fn normalize_event_tables(fields: &mut Map<String, Value>) -> Result<()> {
    for name in ["on", "on_global", "onGlobal"] {
        let Some(value) = fields.get_mut(name) else {
            continue;
        };
        if let Some(events) = value.as_object() {
            let mut changed = false;
            for key in events.keys() {
                let names = expand_event_names(key)?;
                changed |= names.len() != 1 || names[0] != *key;
            }
            if !changed {
                continue;
            }
        } else if !value.is_array() {
            continue; // Preserve legacy treatment of other forms.
        }
        let mut normalized = Map::new();
        match value {
            Value::Object(events) => append_events(&mut normalized, events, None)?,
            Value::Array(groups) => {
                for group in groups {
                    let group = group
                        .as_object()
                        .ok_or_else(|| anyhow!("{name} group must be an object"))?;
                    if group
                        .keys()
                        .any(|key| !matches!(key.as_str(), "when" | "events"))
                    {
                        bail!("{name} group accepts only when and events");
                    }
                    let events = group
                        .get("events")
                        .and_then(Value::as_object)
                        .ok_or_else(|| anyhow!("{name} group requires an events object"))?;
                    append_events(&mut normalized, events, group.get("when"))?;
                }
            }
            _ => unreachable!(),
        }
        *value = Value::Object(normalized);
    }
    Ok(())
}

fn append_events(
    output: &mut Map<String, Value>,
    events: &Map<String, Value>,
    guard: Option<&Value>,
) -> Result<()> {
    for (names, body) in events {
        for name in expand_event_names(names)? {
            let entry = output
                .entry(name)
                .or_insert_with(|| Value::Array(Vec::new()));
            let actions = entry.as_array_mut().expect("normalized event sequence");
            if let Some(condition) = guard {
                actions.push(serde_json::json!({"$?":[condition, body]}));
            } else if let Some(items) = body.as_array() {
                actions.extend(items.iter().cloned());
            } else {
                actions.push(body.clone());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_names_expand_with_whitespace_and_explicit_prefixes() {
        for (source, expected) in [
            ("key:a key:b", vec!["key:a", "key:b"]),
            ("key:a  key:b", vec!["key:a", "key:b"]),
            ("key:[a b c]", vec!["key:a", "key:b", "key:c"]),
            ("key:[ a  b c ]", vec!["key:a", "key:b", "key:c"]),
            (
                "key:[ctrl+a shift+a] mouse:[down up] submit",
                vec![
                    "key:ctrl+a",
                    "key:shift+a",
                    "mouse:down",
                    "mouse:up",
                    "submit",
                ],
            ),
            ("key:repeat:[a b]", vec!["key:repeat:a", "key:repeat:b"]),
            ("key:a b", vec!["key:a", "b"]),
            ("key:+ key::", vec!["key:+", "key::"]),
        ] {
            assert_eq!(expand_event_names(source).unwrap(), expected, "{source}");
        }
    }

    #[test]
    fn literal_keys_remain_valid_and_normalization_is_idempotent() {
        let source =
            "key:[space comma pipe left_bracket right_bracket ctrl+space ctrl+pipe ctrl++]";
        let expected = [
            "key: ",
            "key:,",
            "key:|",
            "key:[",
            "key:]",
            "key:ctrl+ ",
            "key:ctrl+|",
            "key:ctrl++",
        ];
        assert_eq!(expand_event_names(source).unwrap(), expected.to_vec());
        for name in expected {
            assert_eq!(expand_event_names(name).unwrap(), vec![name]);
        }
        assert_eq!(
            expand_event_names("key:ctrl+@ key:ctrl+space").unwrap(),
            vec!["key:ctrl+@", "key:ctrl+ "]
        );
        assert_eq!(
            expand_event_names("key:pipe key:space key:a").unwrap(),
            vec!["key:|", "key: ", "key:a"]
        );
        let mut fields = serde_json::json!({"on_global":{(source):"quit"}})
            .as_object()
            .unwrap()
            .clone();
        normalize_event_tables(&mut fields).unwrap();
        let once = fields.clone();
        normalize_event_tables(&mut fields).unwrap();
        assert_eq!(fields, once);
    }

    #[test]
    fn malformed_event_groups_and_separators_are_rejected() {
        for source in [
            "",
            "| key:a",
            "key:a |",
            "key:a || key:b",
            "key:[]",
            "key:[a,]",
            "key:[a,,b]",
            "key:a|key:b",
            "key:a | key:b",
            "key:a,key:b",
            "key:a , key:b",
            "key:[a,b]",
            "key:[a | b]",
            "key:[a , b]",
            "key:[a|b]",
            "key:[a [b]]",
            "key:[a b",
            "key:[ ]",
            "key: key:a",
            "key:a key: ",
            "key:[a]key:b",
            "key:[a]]",
            "[a,b]",
        ] {
            assert!(expand_event_names(source).is_err(), "{source}");
        }
    }
}
