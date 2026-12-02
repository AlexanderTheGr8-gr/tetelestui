use std::cmp::Ordering;

use anyhow::{Result, anyhow, bail};
use serde_json::{Map, Number, Value};

use super::os_functions::{self, OsPermissions};

pub const RESERVED_OPERATORS: &[&str] = &[
    "$state",
    "$?",
    "$if",
    "$!if",
    "$format_0",
    "$format_1",
    "$switch",
    "$bool",
    "$str",
    "$int",
    "$float",
    "$==",
    "$eq",
    "$!=",
    "$ne",
    "$!",
    "$not",
    "$!!",
    "$array_not",
    "$&&",
    "$and",
    "$||",
    "$or",
    "$>",
    "$gt",
    "$>=",
    "$gte",
    "$<",
    "$lt",
    "$<=",
    "$lte",
    "$l",
    "$loop",
    "$map",
    "$filter",
    "$sort",
    "$len",
    "$contains",
    "$max",
    "$min",
];

#[derive(Debug, Clone)]
pub struct ExpressionContext {
    pub state: Value,
}

impl Default for ExpressionContext {
    fn default() -> Self {
        Self { state: Value::Null }
    }
}

impl ExpressionContext {
    pub fn new(state: Value) -> Self {
        Self { state }
    }

    pub fn resolve(&self, value: &Value) -> Result<Value> {
        resolve_value(value, &self.state)
    }

    pub fn get(&self, path: &str) -> Value {
        get_path(&self.state, path)
    }
}

#[derive(Clone, Copy, Default)]
struct EvalLocals<'a> {
    element: Option<&'a Value>,
    index: Option<usize>,
    os_permissions: Option<&'a OsPermissions>,
}

pub fn is_reserved_operator(key: &str) -> bool {
    RESERVED_OPERATORS.contains(&key)
        || os_functions::is_function(key)
        || matches!(key, "$effect" | "$job.status")
}

pub fn is_expression(value: &Value) -> bool {
    match value {
        Value::String(s) => is_string_expression(s),
        Value::Object(obj) => expression_operator(obj).is_some(),
        _ => false,
    }
}

pub fn resolve_value(value: &Value, state: &Value) -> Result<Value> {
    resolve_value_inner(value, state, EvalLocals::default())
}

/// Explicit execution path used by the host's worker; the normal resolver
/// always refuses bare I/O calls. Pure expression semantics are unchanged.
pub(crate) fn resolve_action_value(
    value: &Value,
    state: &Value,
    permissions: &OsPermissions,
) -> Result<Value> {
    resolve_value_inner(
        value,
        state,
        EvalLocals {
            os_permissions: Some(permissions),
            ..Default::default()
        },
    )
}

pub fn resolve_schema_value(value: &Value, state: &Value) -> Result<Value> {
    resolve_schema_value_at(value, state, None, EvalLocals::default())
}

fn resolve_value_inner(value: &Value, state: &Value, locals: EvalLocals<'_>) -> Result<Value> {
    match value {
        Value::String(s) => resolve_string(s, state, locals),
        Value::Array(arr) => arr
            .iter()
            .map(|v| resolve_value_inner(v, state, locals))
            .collect::<Result<Vec<_>>>()
            .map(Value::Array),
        Value::Object(obj) => {
            if let Some((op, arg)) = expression_operator(obj) {
                eval_operator(op, arg, state, locals)
            } else {
                let mut resolved = Map::new();
                for (key, value) in obj {
                    if is_reserved_operator(key) {
                        bail!("reserved expression operator {key} must be the only object key");
                    }
                    resolved.insert(key.clone(), resolve_value_inner(value, state, locals)?);
                }
                Ok(Value::Object(resolved))
            }
        }
        _ => Ok(value.clone()),
    }
}

fn resolve_schema_value_at(
    value: &Value,
    state: &Value,
    parent_key: Option<&str>,
    locals: EvalLocals<'_>,
) -> Result<Value> {
    match value {
        Value::String(s) => resolve_string(s, state, locals),
        Value::Array(arr) => arr
            .iter()
            .map(|v| resolve_schema_value_at(v, state, parent_key, locals))
            .collect::<Result<Vec<_>>>()
            .map(Value::Array),
        Value::Object(obj) => {
            if let Some((op, arg)) = expression_operator(obj) {
                eval_operator(op, arg, state, locals)
            } else {
                let mut resolved = Map::new();
                for (key, value) in obj {
                    if is_reserved_operator(key) {
                        bail!("reserved expression operator {key} must be the only object key");
                    }
                    if preserve_schema_reference(parent_key, key) {
                        resolved.insert(key.clone(), value.clone());
                    } else {
                        resolved.insert(
                            key.clone(),
                            resolve_schema_value_at(value, state, Some(key), locals)?,
                        );
                    }
                }
                Ok(Value::Object(resolved))
            }
        }
        _ => Ok(value.clone()),
    }
}

fn preserve_schema_reference(parent_key: Option<&str>, key: &str) -> bool {
    matches!(
        key,
        "bind"
            | "bind_prop"
            | "bindProp"
            | "selection_bind"
            | "selectionBind"
            | "selected_rows_bind"
            | "selectedRowsBind"
            | "state_bind"
            | "stateBind"
    ) || matches!(
        parent_key,
        Some("actions" | "on" | "on_global" | "onGlobal")
    )
}

pub fn get_path(state: &Value, path: &str) -> Value {
    if path.is_empty() || path == "/" {
        return state.clone();
    }

    let normalized = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    };
    state.pointer(&normalized).cloned().unwrap_or(Value::Null)
}

fn resolve_string(value: &str, state: &Value, locals: EvalLocals<'_>) -> Result<Value> {
    if let Some(literal) = value.strip_prefix("$$") {
        return Ok(Value::String(format!("${literal}")));
    }
    if let Some(path) = value.strip_prefix("$/") {
        return Ok(get_path(state, &format!("/{path}")));
    }
    if let Some(path) = value.strip_prefix("$!/") {
        return Ok(Value::Bool(!truthy(&get_path(state, &format!("/{path}")))));
    }
    for prefix in ["$l_e", "$loop_e"] {
        if let Some(path) = value.strip_prefix(prefix) {
            return Ok(local_lookup("e", path.strip_prefix('/'), locals));
        }
    }
    for prefix in ["$l_i", "$loop_i"] {
        if let Some(path) = value.strip_prefix(prefix) {
            return Ok(local_lookup("i", path.strip_prefix('/'), locals));
        }
    }
    Ok(Value::String(value.to_string()))
}

fn is_string_expression(value: &str) -> bool {
    if value.starts_with("$$") {
        return false;
    }
    value.starts_with("$/")
        || value.starts_with("$!/")
        || value == "$l_e"
        || value.starts_with("$l_e/")
        || value == "$loop_e"
        || value.starts_with("$loop_e/")
        || value == "$l_i"
        || value.starts_with("$l_i/")
        || value == "$loop_i"
        || value.starts_with("$loop_i/")
}

fn expression_operator(obj: &Map<String, Value>) -> Option<(&str, &Value)> {
    if obj.len() != 1 {
        return None;
    }
    let (key, value) = obj.iter().next()?;
    is_reserved_operator(key).then_some((key.as_str(), value))
}

fn eval_operator(op: &str, arg: &Value, state: &Value, locals: EvalLocals<'_>) -> Result<Value> {
    match op {
        "$job.status" => {
            let job = resolve_value_inner(arg, state, locals)?;
            let id = job
                .as_str()
                .ok_or_else(|| anyhow!("$job.status expects a job ID"))?;
            Ok(state
                .get("runtime")
                .and_then(|r| r.get("jobs"))
                .and_then(|r| r.get(id))
                .cloned()
                .unwrap_or(Value::Null))
        }
        "$effect" => {
            let id = arg
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("$effect requires an id"))?;
            if let Some(value) = state
                .get("runtime")
                .and_then(|r| r.get("effects"))
                .and_then(|r| r.get(id))
            {
                Ok(value.clone())
            } else {
                resolve_value_inner(arg.get("initial").unwrap_or(&Value::Null), state, locals)
            }
        }
        op if os_functions::is_io(op) => {
            // An event-triggered property is only a read of its cached result.
            if arg.get("on").is_some() {
                let id = arg
                    .get("id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| anyhow!("triggered function requires an id"))?;
                return Ok(state
                    .get("runtime")
                    .and_then(|r| r.get("effects"))
                    .and_then(|r| r.get(id))
                    .cloned()
                    .unwrap_or(Value::Null));
            }
            let permissions = locals.os_permissions.ok_or_else(|| anyhow!("{op} requires an executed action or $effect trigger; I/O cannot run during rendering"))?;
            let args = resolve_value_inner(arg, state, locals)?;
            Ok(os_functions::evaluate_io(op, &args, permissions))
        }
        op if os_functions::is_function(op) => {
            let args = resolve_value_inner(arg, state, locals)?;
            os_functions::evaluate_pure(op, &args)
        }
        "$state" => eval_state(arg, state, locals),
        "$?" | "$if" => eval_if(arg, state, locals, false),
        "$!if" => eval_if(arg, state, locals, true),
        "$format_0" => eval_format_0(arg, state, locals),
        "$format_1" => eval_format_1(arg, state, locals),
        "$switch" => match select_switch_branch(arg, |condition| {
            resolve_value_inner(condition, state, locals)
        })? {
            Some(branch) => resolve_value_inner(branch, state, locals),
            None => Ok(Value::Null),
        },
        "$bool" => Ok(Value::Bool(truthy(&resolve_value_inner(
            arg, state, locals,
        )?))),
        "$str" => Ok(Value::String(stringify(&resolve_value_inner(
            arg, state, locals,
        )?))),
        "$int" => eval_int(arg, state, locals),
        "$float" => eval_float(arg, state, locals),
        "$==" | "$eq" => eval_eq(arg, state, locals, false),
        "$!=" | "$ne" => eval_eq(arg, state, locals, true),
        "$!" | "$not" => Ok(Value::Bool(!truthy(&resolve_value_inner(
            arg, state, locals,
        )?))),
        "$!!" | "$array_not" => eval_array_not(arg, state, locals),
        "$&&" | "$and" => eval_and(arg, state, locals),
        "$||" | "$or" => eval_or(arg, state, locals),
        "$>" | "$gt" => eval_compare(arg, state, locals, |a, b| a > b),
        "$>=" | "$gte" => eval_compare(arg, state, locals, |a, b| a >= b),
        "$<" | "$lt" => eval_compare(arg, state, locals, |a, b| a < b),
        "$<=" | "$lte" => eval_compare(arg, state, locals, |a, b| a <= b),
        "$l" | "$loop" => eval_loop(arg, state, locals),
        "$map" => eval_map(arg, state, locals),
        "$filter" => eval_filter(arg, state, locals),
        "$sort" => eval_sort(arg, state, locals),
        "$len" => eval_len(arg, state, locals),
        "$contains" => eval_contains(arg, state, locals),
        "$max" => eval_extreme(arg, state, locals, true),
        "$min" => eval_extreme(arg, state, locals, false),
        _ => bail!("unsupported expression operator {op}"),
    }
}

fn eval_state(arg: &Value, state: &Value, locals: EvalLocals<'_>) -> Result<Value> {
    let path = match resolve_value_inner(arg, state, locals)? {
        Value::String(path) => path,
        other => bail!("$state path must resolve to string, got {other}"),
    };
    Ok(get_path(state, &path))
}

fn eval_eq(arg: &Value, state: &Value, locals: EvalLocals<'_>, invert: bool) -> Result<Value> {
    let args = array_args(arg, "$eq/$ne", 2)?;
    let left = resolve_value_inner(&args[0], state, locals)?;
    let right = resolve_value_inner(&args[1], state, locals)?;
    Ok(Value::Bool((left == right) ^ invert))
}

fn eval_and(arg: &Value, state: &Value, locals: EvalLocals<'_>) -> Result<Value> {
    for item in array_args_any(arg, "$and")? {
        if !truthy(&resolve_value_inner(item, state, locals)?) {
            return Ok(Value::Bool(false));
        }
    }
    Ok(Value::Bool(true))
}

fn eval_or(arg: &Value, state: &Value, locals: EvalLocals<'_>) -> Result<Value> {
    for item in array_args_any(arg, "$or")? {
        if truthy(&resolve_value_inner(item, state, locals)?) {
            return Ok(Value::Bool(true));
        }
    }
    Ok(Value::Bool(false))
}

fn eval_if(arg: &Value, state: &Value, locals: EvalLocals<'_>, invert: bool) -> Result<Value> {
    let args = array_args_any(arg, "$if/$!if")?;
    if !(2..=3).contains(&args.len()) {
        bail!("$if/$!if expects two or three arguments");
    }
    let condition = truthy(&resolve_value_inner(&args[0], state, locals)?) ^ invert;
    let selected = if condition {
        &args[1]
    } else {
        args.get(2).unwrap_or(&Value::Null)
    };
    resolve_value_inner(selected, state, locals)
}

/// Ordered conditional branches, shared by expression and action evaluation.
/// Validate pair shapes before evaluating any condition; never evaluate an
/// unselected branch. A final literal true is the optional default.
pub(crate) fn select_switch_branch(
    arg: &Value,
    mut evaluate: impl FnMut(&Value) -> Result<Value>,
) -> Result<Option<&Value>> {
    let cases = array_args_any(arg, "$switch")?;
    for case in cases {
        array_args(case, "$switch case", 2)?;
    }
    for case in cases {
        let pair = case.as_array().expect("validated switch case");
        if truthy(&evaluate(&pair[0])?) {
            return Ok(Some(&pair[1]));
        }
    }
    Ok(None)
}

fn eval_format_1(arg: &Value, state: &Value, locals: EvalLocals<'_>) -> Result<Value> {
    let mut rest = arg
        .as_str()
        .ok_or_else(|| anyhow!("$format_1 expects a template string"))?;
    let mut output = String::new();
    while let Some((prefix, placeholder)) = rest.split_once("{{") {
        output.push_str(prefix);
        let (reference, tail) = placeholder
            .split_once("}}")
            .ok_or_else(|| anyhow!("$format_1 has an unclosed placeholder"))?;
        let reference = reference.trim();
        if !is_string_expression(reference) {
            bail!("$format_1 placeholder must be a state or loop reference: {reference}");
        }
        output.push_str(&stringify(&resolve_string(reference, state, locals)?));
        rest = tail;
    }
    output.push_str(rest);
    Ok(Value::String(output))
}

fn eval_format_0(arg: &Value, state: &Value, locals: EvalLocals<'_>) -> Result<Value> {
    let args = array_args(arg, "$format_0", 2)?;
    let template = match resolve_value_inner(&args[0], state, locals)? {
        Value::String(value) => value,
        other => stringify(&other),
    };
    let values = resolve_value_inner(&args[1], state, locals)?;
    let Some(values) = values.as_object() else {
        bail!("$format_0 values must resolve to an object");
    };
    let mut output = template;
    for (name, value) in values {
        output = output.replace(&format!("{{{{{name}}}}}"), &stringify(value));
    }
    Ok(Value::String(output))
}

fn reject_numeric_array_cast(value: &Value, operator: &str) -> Result<()> {
    if value.is_array() {
        let map_example = format!(r#"{{"$map": [your_array, {{"{operator}": "$l_e"}}]}}"#);
        bail!(
            "{operator} expects a single value, got array. To cast multiple values, use $map: {map_example}"
        );
    }
    Ok(())
}

fn eval_int(arg: &Value, state: &Value, locals: EvalLocals<'_>) -> Result<Value> {
    let value = resolve_value_inner(arg, state, locals)?;
    reject_numeric_array_cast(&value, "$int")?;
    let int = match value {
        Value::Number(n) => n
            .as_i64()
            .or_else(|| n.as_u64().and_then(|v| i64::try_from(v).ok()))
            .or_else(|| n.as_f64().map(|v| v as i64)),
        Value::Bool(v) => Some(if v { 1 } else { 0 }),
        Value::String(s) => s
            .parse::<i64>()
            .ok()
            .or_else(|| s.parse::<f64>().ok().map(|v| v as i64)),
        Value::Null => Some(0),
        _ => None,
    }
    .ok_or_else(|| anyhow!("cannot cast value to int"))?;
    Ok(Value::Number(Number::from(int)))
}

fn eval_float(arg: &Value, state: &Value, locals: EvalLocals<'_>) -> Result<Value> {
    let value = resolve_value_inner(arg, state, locals)?;
    reject_numeric_array_cast(&value, "$float")?;
    let float = match value {
        Value::Number(n) => n.as_f64(),
        Value::Bool(v) => Some(if v { 1.0 } else { 0.0 }),
        Value::String(s) => s.parse::<f64>().ok(),
        Value::Null => Some(0.0),
        _ => None,
    }
    .ok_or_else(|| anyhow!("cannot cast value to float"))?;
    Number::from_f64(float)
        .map(Value::Number)
        .ok_or_else(|| anyhow!("float cast produced non-finite number"))
}

fn eval_compare(
    arg: &Value,
    state: &Value,
    locals: EvalLocals<'_>,
    cmp: impl Fn(f64, f64) -> bool,
) -> Result<Value> {
    let args = array_args(arg, "comparison", 2)?;
    let left = numberish(&resolve_value_inner(&args[0], state, locals)?)?;
    let right = numberish(&resolve_value_inner(&args[1], state, locals)?)?;
    Ok(Value::Bool(cmp(left, right)))
}

fn eval_array_not(arg: &Value, state: &Value, locals: EvalLocals<'_>) -> Result<Value> {
    let values = resolve_value_inner(arg, state, locals)?;
    let Some(values) = values.as_array() else {
        bail!("$array_not expects an array");
    };
    Ok(Value::Array(
        values
            .iter()
            .map(|value| Value::Bool(!truthy(value)))
            .collect(),
    ))
}

fn eval_loop(arg: &Value, state: &Value, locals: EvalLocals<'_>) -> Result<Value> {
    let path = match resolve_value_inner(arg, state, locals)? {
        Value::String(path) => path,
        other => bail!("$loop path must resolve to string, got {other}"),
    };
    let mut parts = path.splitn(2, '/');
    let root = parts.next().unwrap_or_default();
    Ok(local_lookup(root, parts.next(), locals))
}

fn local_lookup(root: &str, path: Option<&str>, locals: EvalLocals<'_>) -> Value {
    let base = match root {
        "e" => locals.element.cloned().unwrap_or(Value::Null),
        "i" => locals
            .index
            .map(|i| Value::Number(Number::from(i)))
            .unwrap_or(Value::Null),
        _ => Value::Null,
    };
    match path.filter(|path| !path.is_empty()) {
        Some(path) => get_path(&base, path),
        None => base,
    }
}

fn eval_map(arg: &Value, state: &Value, locals: EvalLocals<'_>) -> Result<Value> {
    let args = array_args(arg, "$map", 2)?;
    let source = resolve_value_inner(&args[0], state, locals)?;
    let Some(items) = source.as_array() else {
        bail!("$map source must resolve to an array");
    };
    let mut output = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        output.push(resolve_value_inner(
            &args[1],
            state,
            EvalLocals {
                element: Some(item),
                index: Some(index),
                ..locals
            },
        )?);
    }
    Ok(Value::Array(output))
}

fn eval_filter(arg: &Value, state: &Value, locals: EvalLocals<'_>) -> Result<Value> {
    let args = array_args(arg, "$filter", 2)?;
    let source = resolve_value_inner(&args[0], state, locals)?;
    let Some(items) = source.as_array() else {
        bail!("$filter source must resolve to an array");
    };
    let mut output = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let keep = resolve_value_inner(
            &args[1],
            state,
            EvalLocals {
                element: Some(item),
                index: Some(index),
                ..locals
            },
        )?;
        if truthy(&keep) {
            output.push(item.clone());
        }
    }
    Ok(Value::Array(output))
}

fn eval_sort(arg: &Value, state: &Value, locals: EvalLocals<'_>) -> Result<Value> {
    let args = array_args_any(arg, "$sort")?;
    if args.is_empty() || args.len() > 3 {
        bail!("$sort expects source, optional key expression, and optional direction");
    }
    let source = resolve_value_inner(&args[0], state, locals)?;
    let Some(items) = source.as_array() else {
        bail!("$sort source must resolve to an array");
    };

    let (key_expr, descending) = match args.len() {
        1 => (None, false),
        2 if direction(&args[1]).is_some() => (None, direction(&args[1]) == Some(true)),
        2 => (Some(&args[1]), false),
        3 => (
            Some(&args[1]),
            direction(&args[2])
                .ok_or_else(|| anyhow!("$sort direction must be `asc` or `desc`"))?,
        ),
        _ => unreachable!(),
    };

    let mut keyed = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let key = if let Some(expr) = key_expr {
            resolve_value_inner(
                expr,
                state,
                EvalLocals {
                    element: Some(item),
                    index: Some(index),
                    ..locals
                },
            )?
        } else {
            item.clone()
        };
        keyed.push((item.clone(), key));
    }
    keyed.sort_by(|(_, left), (_, right)| {
        let ord = compare_values(left, right);
        if descending { ord.reverse() } else { ord }
    });
    Ok(Value::Array(
        keyed.into_iter().map(|(item, _)| item).collect(),
    ))
}

fn direction(value: &Value) -> Option<bool> {
    match value.as_str()? {
        "asc" | "ascending" => Some(false),
        "desc" | "descending" => Some(true),
        _ => None,
    }
}

fn compare_values(left: &Value, right: &Value) -> Ordering {
    match (numeric_value(left), numeric_value(right)) {
        (Some(left), Some(right)) => left.partial_cmp(&right).unwrap_or(Ordering::Equal),
        _ => stringify(left).cmp(&stringify(right)),
    }
}

fn eval_len(arg: &Value, state: &Value, locals: EvalLocals<'_>) -> Result<Value> {
    let value = resolve_value_inner(arg, state, locals)?;
    let len = match value {
        Value::Null => 0,
        Value::Array(values) => values.len(),
        Value::Object(values) => values.len(),
        Value::String(value) => value.chars().count(),
        _ => 0,
    };
    Ok(Value::Number(Number::from(len)))
}

fn eval_contains(arg: &Value, state: &Value, locals: EvalLocals<'_>) -> Result<Value> {
    let args = array_args(arg, "$contains", 2)?;
    let haystack = resolve_value_inner(&args[0], state, locals)?;
    let needle = resolve_value_inner(&args[1], state, locals)?;
    let result = match haystack {
        Value::String(text) => needle
            .as_str()
            .map(|needle| text.contains(needle))
            .unwrap_or(false),
        Value::Array(values) => values.contains(&needle),
        Value::Object(values) => needle
            .as_str()
            .map(|needle| values.contains_key(needle))
            .unwrap_or(false),
        _ => false,
    };
    Ok(Value::Bool(result))
}

fn eval_extreme(
    arg: &Value,
    state: &Value,
    locals: EvalLocals<'_>,
    maximum: bool,
) -> Result<Value> {
    let args = array_args_any(arg, if maximum { "$max" } else { "$min" })?;
    let mut values = Vec::new();
    for arg in args {
        collect_numeric(&resolve_value_inner(arg, state, locals)?, &mut values);
    }
    let result = values.into_iter().reduce(|left, right| {
        if (maximum && right > left) || (!maximum && right < left) {
            right
        } else {
            left
        }
    });
    match result {
        Some(value) => Number::from_f64(value)
            .map(Value::Number)
            .ok_or_else(|| anyhow!("numeric result is not finite")),
        None => Ok(Value::Null),
    }
}

fn collect_numeric(value: &Value, output: &mut Vec<f64>) {
    match value {
        Value::Array(values) => {
            for value in values {
                collect_numeric(value, output);
            }
        }
        _ => {
            if let Some(value) = numeric_value(value) {
                output.push(value);
            }
        }
    }
}

fn array_args<'a>(arg: &'a Value, op: &str, len: usize) -> Result<&'a [Value]> {
    let args = array_args_any(arg, op)?;
    if args.len() != len {
        bail!("{op} expects {len} arguments, got {}", args.len());
    }
    Ok(args)
}

fn array_args_any<'a>(arg: &'a Value, op: &str) -> Result<&'a [Value]> {
    arg.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| anyhow!("{op} expects an array"))
}

fn numeric_value(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::Bool(v) => Some(if *v { 1.0 } else { 0.0 }),
        Value::String(s) => s.parse::<f64>().ok(),
        Value::Null => None,
        _ => None,
    }
}

fn numberish(value: &Value) -> Result<f64> {
    numeric_value(value).ok_or_else(|| anyhow!("comparison operands must be number-like"))
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(v) => *v,
        Value::Number(n) => n.as_f64().map(|v| v != 0.0).unwrap_or(false),
        Value::String(s) => !s.is_empty(),
        Value::Array(v) => !v.is_empty(),
        Value::Object(v) => !v.is_empty(),
    }
}

fn stringify(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(v) => v.to_string(),
        Value::Number(v) => v.to_string(),
        Value::Array(_) | Value::Object(_) => value.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn resolves_fetchers_conditionals_format_and_escape() {
        let state = json!({"data":{"name":"Ada","count":3},"widgets":{"sidebar":{"open":true}}});
        assert_eq!(
            resolve_value(&json!("$/data/name"), &state).unwrap(),
            json!("Ada")
        );
        assert_eq!(
            resolve_value(&json!("$!/widgets/sidebar/open"), &state).unwrap(),
            json!(false)
        );
        assert_eq!(
            resolve_value(&json!({"$state":"data/name"}), &state).unwrap(),
            json!("Ada")
        );
        assert_eq!(
            resolve_value(&json!({"$?":[true,1,2]}), &state).unwrap(),
            json!(1)
        );
        assert_eq!(
            resolve_value(&json!({"$if":[true,"yes","no"]}), &state).unwrap(),
            json!("yes")
        );
        assert_eq!(
            resolve_value(&json!({"$!if":[false,"yes","no"]}), &state).unwrap(),
            json!("yes")
        );
        assert_eq!(resolve_value(&json!({"$format_0":["{{name}}={{count}}",{"name":"$/data/name","count":"$/data/count"}]}), &state).unwrap(), json!("Ada=3"));
        assert_eq!(
            resolve_value(&json!("$$/data/name"), &state).unwrap(),
            json!("$/data/name")
        );
    }

    #[test]
    fn resolves_boolean_cast_compare_and_array_not_forms() {
        let state = json!({});
        assert_eq!(
            resolve_value(&json!({"$==":[3,3]}), &state).unwrap(),
            json!(true)
        );
        assert_eq!(
            resolve_value(&json!({"$&&":[true,1,"x"]}), &state).unwrap(),
            json!(true)
        );
        assert_eq!(
            resolve_value(&json!({"$>":[4,"3"]}), &state).unwrap(),
            json!(true)
        );
        assert_eq!(
            resolve_value(&json!({"$int":"3.4888"}), &state).unwrap(),
            json!(3)
        );
        assert_eq!(
            resolve_value(&json!({"$array_not":[false,null,0,""]}), &state).unwrap(),
            json!([true, true, true, true])
        );
    }

    #[test]
    fn inverted_if_swaps_branches_without_negating_results() {
        let state = json!({});
        let inverted = json!({"$!if": [true, "YES", "NO"]});
        let swapped = json!({"$if": [true, "NO", "YES"]});
        assert_eq!(resolve_value(&inverted, &state).unwrap(), json!("NO"));
        assert_eq!(
            resolve_value(&inverted, &state).unwrap(),
            resolve_value(&swapped, &state).unwrap()
        );
    }

    #[test]
    fn array_truthiness_and_json_stringification_are_preserved() {
        let state = json!({});
        assert_eq!(
            resolve_value(&json!({"$bool": []}), &state).unwrap(),
            json!(false)
        );
        assert_eq!(
            resolve_value(&json!({"$bool": [false, false]}), &state).unwrap(),
            json!(true)
        );
        assert_eq!(
            resolve_value(&json!({"$and": [false, false]}), &state).unwrap(),
            json!(false)
        );
        assert_eq!(
            resolve_value(&json!({"$str": [1, 2, 3]}), &state).unwrap(),
            json!("[1,2,3]")
        );
    }

    #[test]
    fn numeric_casts_reject_literal_and_dynamic_arrays_with_map_hint() {
        let state = json!({"data": {"values": ["10", "20", "30"]}});
        for (operator, args) in [
            ("$int", json!(["10", "20"])),
            ("$float", json!(["1.5", "2.5"])),
            ("$int", json!("$/data/values")),
            ("$float", json!("$/data/values")),
        ] {
            let expression = Value::Object(Map::from_iter([(operator.to_string(), args)]));
            let error = resolve_value(&expression, &state).unwrap_err().to_string();
            assert!(
                error.contains("expects a single value, got array"),
                "{error}"
            );
            assert!(
                error.contains("To cast multiple values, use $map"),
                "{error}"
            );
            assert!(
                error.contains(&format!(r#"{{"{operator}": "$l_e"}}"#)),
                "{error}"
            );
        }
    }

    #[test]
    fn map_explicitly_casts_multiple_values() {
        let state = json!({"data": {"values": ["10", "20", "30"]}});
        assert_eq!(
            resolve_value(
                &json!({"$map": ["$/data/values", {"$int": "$l_e"}]}),
                &state
            )
            .unwrap(),
            json!([10, 20, 30])
        );
        assert_eq!(
            resolve_value(
                &json!({"$map": [["1.5", "2.5"], {"$float": "$l_e"}]}),
                &state
            )
            .unwrap(),
            json!([1.5, 2.5])
        );
    }

    #[test]
    fn resolves_map_filter_sort_and_loop_locals() {
        let state = json!({
            "data":{"users":[
                {"id":2,"name":"Bob","active":false},
                {"id":1,"name":"Ada","active":true},
                {"id":3,"name":"Cy","active":true}
            ]}
        });
        assert_eq!(
            resolve_value(&json!({"$map":["$/data/users",{"$loop":"e/name"}]}), &state).unwrap(),
            json!(["Bob", "Ada", "Cy"])
        );
        assert_eq!(
            resolve_value(&json!({"$map":[["A","B"],"$l_i"]}), &state).unwrap(),
            json!([0, 1])
        );
        assert_eq!(
            resolve_value(
                &json!({"$filter":["$/data/users",{"$l":"e/active"}]}),
                &state
            )
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
            2
        );
        let sorted = resolve_value(
            &json!({"$sort":["$/data/users",{"$l":"e/name"},"asc"]}),
            &state,
        )
        .unwrap();
        assert_eq!(sorted[0]["name"], json!("Ada"));
    }

    #[test]
    fn resolves_len_contains_max_and_min() {
        let state = json!({"data":{"name":"Ada","tags":["rust","tui"],"obj":{"x":1}}});
        assert_eq!(
            resolve_value(&json!({"$len":"$/data/name"}), &state).unwrap(),
            json!(3)
        );
        assert_eq!(
            resolve_value(&json!({"$contains":["$/data/tags","tui"]}), &state).unwrap(),
            json!(true)
        );
        assert_eq!(
            resolve_value(&json!({"$contains":["$/data/obj","x"]}), &state).unwrap(),
            json!(true)
        );
        assert_eq!(
            resolve_value(&json!({"$max":[1,"2.8",true,"x"]}), &state).unwrap(),
            json!(2.8)
        );
        assert_eq!(
            resolve_value(&json!({"$min":[1,"2.8",true,"x"]}), &state).unwrap(),
            json!(1.0)
        );
    }

    #[test]
    fn keeps_non_reserved_values_literal() {
        let state = json!({"data":{"user":"Ada"}});
        assert_eq!(
            resolve_value(&json!("$style.input"), &state).unwrap(),
            json!("$style.input")
        );
        assert_eq!(
            resolve_value(&json!({"text":"$/data/user"}), &state).unwrap(),
            json!({"text":"Ada"})
        );
    }
}
