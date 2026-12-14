//! Form schema v1 (`widget.fields_json`, docs/STEP5_UI_CONTRACT.md "Form schema" and
//! "Clarifications"): parsing and validation of submitted args.
//!
//! Mirrors the client's `client/src/components/formSchema.ts` (`parseFormSchema`,
//! `visibleFields`, `buildArgs`) so that a form the client accepts is accepted here:
//! - missing defaults: select → first option, checkbox → false, text → "", color → #000000,
//!   number → 0 clamped to min/max; a missing label falls back to the id;
//! - `show_if` compares the other field's value as a string ("true"/"false" for a checkbox);
//!   a field whose `show_if` names a missing or hidden field is hidden; cycles are hidden;
//! - `max_len` counts chars (Unicode code points), default 200;
//! - colors are accepted in either case and returned lowercase.

use std::collections::HashMap;

use serde_json::{Map, Value};

pub const DEFAULT_TEXT_MAX_LEN: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub enum FieldType {
    Number { min: Option<f64>, max: Option<f64>, integer: bool, default: f64 },
    Text { max_len: usize, default: String },
    Color { default: String },
    Checkbox { default: bool },
    Select { options: Vec<String>, default: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub id: String,
    pub label: String,
    /// (other field id, accepted values)
    pub show_if: Option<(String, Vec<String>)>,
    pub ty: FieldType,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FormSchema {
    /// `""` when the schema has none (the widget label is used).
    pub submit: String,
    pub fields: Vec<Field>,
}

fn is_field_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 32
        && bytes[0].is_ascii_lowercase()
        && bytes[1..].iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
}

pub fn is_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// `null` counts as missing, like `undefined` on the client.
fn get<'a>(raw: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    raw.get(key).filter(|v| !v.is_null())
}

fn optional_number(raw: &Map<String, Value>, key: &str, at: &str) -> Result<Option<f64>, String> {
    match get(raw, key) {
        None => Ok(None),
        Some(v) => v.as_f64().filter(|n| n.is_finite()).map(Some).ok_or_else(|| format!("{}: \"{}\" must be a number", at, key)),
    }
}

fn optional_string(raw: &Map<String, Value>, key: &str, at: &str) -> Result<Option<String>, String> {
    match get(raw, key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("{}: \"{}\" must be a string", at, key)),
    }
}

fn number_problem(min: Option<f64>, max: Option<f64>, integer: bool, value: f64) -> Option<String> {
    if integer && value.fract() != 0.0 {
        return Some("must be a whole number".to_string());
    }
    if let Some(min) = min.filter(|m| value < *m) {
        return Some(format!("must be at least {}", js_number(min)));
    }
    if let Some(max) = max.filter(|m| value > *m) {
        return Some(format!("must be at most {}", js_number(max)));
    }
    None
}

/// A number formatted like JavaScript's `String(n)` for the values forms use.
fn js_number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{}", n)
    }
}

fn parse_field(raw: &Value, index: usize) -> Result<Field, String> {
    let raw = raw.as_object().ok_or_else(|| format!("fields[{}] must be an object", index))?;
    let id = match raw.get("id") {
        Some(Value::String(id)) if is_field_id(id) => id.clone(),
        _ => return Err(format!("fields[{}]: \"id\" must match [a-z][a-z0-9_]{{0,31}}", index)),
    };
    let at = format!("field \"{}\"", id);
    let ty_name = match raw.get("type") {
        Some(Value::String(t)) if ["number", "text", "color", "checkbox", "select"].contains(&t.as_str()) => t.clone(),
        _ => return Err(format!("{}: \"type\" must be one of number, text, color, checkbox, select", at)),
    };
    let label = optional_string(raw, "label", &at)?.unwrap_or_else(|| id.clone());
    let show_if = match get(raw, "show_if") {
        None => None,
        Some(Value::Object(s)) => {
            let field = match s.get("field") {
                Some(Value::String(f)) if !f.is_empty() => f.clone(),
                _ => return Err(format!("{}: \"show_if.field\" must be a field id", at)),
            };
            let values = match s.get("in") {
                Some(Value::Array(a)) if a.iter().all(Value::is_string) => {
                    a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect::<Vec<_>>()
                }
                _ => return Err(format!("{}: \"show_if.in\" must be a list of strings", at)),
            };
            if field == id {
                return Err(format!("{}: \"show_if\" refers to the field itself", at));
            }
            Some((field, values))
        }
        Some(_) => return Err(format!("{}: \"show_if\" must be an object", at)),
    };
    let raw_default = get(raw, "default");
    let ty = match ty_name.as_str() {
        "number" => {
            let min = optional_number(raw, "min", &at)?;
            let max = optional_number(raw, "max", &at)?;
            let step = optional_number(raw, "step", &at)?;
            let integer = match get(raw, "integer") {
                None => false,
                Some(Value::Bool(b)) => *b,
                Some(_) => return Err(format!("{}: \"integer\" must be a boolean", at)),
            };
            if let (Some(lo), Some(hi)) = (min, max) {
                if lo > hi {
                    return Err(format!("{}: \"min\" is greater than \"max\"", at));
                }
            }
            if step.is_some_and(|s| s <= 0.0) {
                return Err(format!("{}: \"step\" must be positive", at));
            }
            let default = match raw_default {
                None => 0f64.max(min.unwrap_or(0.0)).min(max.unwrap_or(f64::INFINITY)),
                Some(v) => v.as_f64().filter(|n| n.is_finite()).ok_or_else(|| format!("{}: \"default\" must be a number", at))?,
            };
            if let Some(problem) = number_problem(min, max, integer, default) {
                return Err(format!("{}: default {}", at, problem));
            }
            FieldType::Number { min, max, integer, default }
        }
        "text" => {
            let max_len = match optional_number(raw, "max_len", &at)? {
                None => DEFAULT_TEXT_MAX_LEN,
                Some(n) if n >= 0.0 && n.fract() == 0.0 => n as usize,
                Some(_) => return Err(format!("{}: \"max_len\" must be a non-negative integer", at)),
            };
            let default = match raw_default {
                None => String::new(),
                Some(Value::String(s)) => s.clone(),
                Some(_) => return Err(format!("{}: \"default\" must be a string", at)),
            };
            if default.chars().count() > max_len {
                return Err(format!("{}: default is longer than {}", at, max_len));
            }
            FieldType::Text { max_len, default }
        }
        "color" => {
            let default = match raw_default {
                None => "#000000".to_string(),
                Some(Value::String(s)) if is_color(s) => s.to_ascii_lowercase(),
                Some(_) => return Err(format!("{}: \"default\" must be #rrggbb", at)),
            };
            FieldType::Color { default }
        }
        "checkbox" => {
            let default = match raw_default {
                None => false,
                Some(Value::Bool(b)) => *b,
                Some(_) => return Err(format!("{}: \"default\" must be a boolean", at)),
            };
            FieldType::Checkbox { default }
        }
        _ => {
            let raw_options = match get(raw, "options") {
                Some(Value::Array(a)) if !a.is_empty() => a,
                _ => return Err(format!("{}: \"options\" must be a non-empty list", at)),
            };
            let mut options: Vec<String> = Vec::with_capacity(raw_options.len());
            for (i, option) in raw_options.iter().enumerate() {
                let value = match option.as_object().and_then(|o| o.get("value")) {
                    Some(Value::String(v)) => v.clone(),
                    _ => return Err(format!("{}: options[{}] needs a string \"value\"", at, i)),
                };
                if let Some(o) = option.as_object() {
                    optional_string(o, "label", &format!("{} options[{}]", at, i))?;
                }
                if options.contains(&value) {
                    return Err(format!("{}: duplicate option \"{}\"", at, value));
                }
                options.push(value);
            }
            let default = match raw_default {
                None => options[0].clone(),
                Some(Value::String(s)) if options.contains(s) => s.clone(),
                Some(_) => return Err(format!("{}: \"default\" must be one of the options", at)),
            };
            FieldType::Select { options, default }
        }
    };
    Ok(Field { id, label, show_if, ty })
}

/// Parses `fields_json`. Errors name the offending field.
pub fn parse_schema(json: &str) -> Result<FormSchema, String> {
    let raw: Value = serde_json::from_str(json).map_err(|_| "fields_json is not valid JSON".to_string())?;
    let raw = raw.as_object().ok_or_else(|| "the schema must be a JSON object".to_string())?;
    if raw.get("v") != Some(&Value::from(1)) {
        return Err("unsupported schema version (expected \"v\": 1)".to_string());
    }
    let submit = optional_string(raw, "submit", "schema")?.unwrap_or_default();
    let raw_fields = match raw.get("fields") {
        Some(Value::Array(a)) => a,
        _ => return Err("\"fields\" must be a list".to_string()),
    };
    let mut fields: Vec<Field> = Vec::with_capacity(raw_fields.len());
    for (i, f) in raw_fields.iter().enumerate() {
        let field = parse_field(f, i)?;
        if fields.iter().any(|other| other.id == field.id) {
            return Err(format!("duplicate field id \"{}\"", field.id));
        }
        fields.push(field);
    }
    Ok(FormSchema { submit, fields })
}

/// The value a `show_if` compares against: the submitted value as a string, or "true"/"false"
/// for a checkbox. A missing value compares as the field's default (it is an error anyway when
/// the field is visible).
fn comparable(field: &Field, args: &Map<String, Value>) -> String {
    let value = args.get(&field.id);
    match &field.ty {
        FieldType::Checkbox { .. } => (if value == Some(&Value::Bool(true)) { "true" } else { "false" }).to_string(),
        ty => match value {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.as_f64().map(js_number).unwrap_or_default(),
            _ => match ty {
                FieldType::Number { default, .. } => js_number(*default),
                FieldType::Text { default, .. } | FieldType::Color { default } | FieldType::Select { default, .. } => default.clone(),
                FieldType::Checkbox { .. } => unreachable!(),
            },
        },
    }
}

/// Which fields are visible for these values (same rules as the client's `visibleFields`).
pub fn visible_fields<'a>(schema: &'a FormSchema, args: &Map<String, Value>) -> Vec<&'a Field> {
    fn is_visible(
        i: usize,
        schema: &FormSchema,
        by_id: &HashMap<&str, usize>,
        args: &Map<String, Value>,
        memo: &mut Vec<Option<bool>>,
        visiting: &mut Vec<bool>,
    ) -> bool {
        if let Some(known) = memo[i] {
            return known;
        }
        if visiting[i] {
            return false;
        }
        let field = &schema.fields[i];
        let mut result = true;
        if let Some((other, values)) = &field.show_if {
            visiting[i] = true;
            result = match by_id.get(other.as_str()) {
                Some(&j) => is_visible(j, schema, by_id, args, memo, visiting) && values.contains(&comparable(&schema.fields[j], args)),
                None => false,
            };
            visiting[i] = false;
        }
        memo[i] = Some(result);
        result
    }
    let by_id: HashMap<&str, usize> = schema.fields.iter().enumerate().map(|(i, f)| (f.id.as_str(), i)).collect();
    let mut memo = vec![None; schema.fields.len()];
    let mut visiting = vec![false; schema.fields.len()];
    (0..schema.fields.len())
        .filter(|&i| is_visible(i, schema, &by_id, args, &mut memo, &mut visiting))
        .map(|i| &schema.fields[i])
        .collect()
}

/// Validates submitted args against the schema: only visible fields, every visible field
/// present, types, numeric bounds, `max_len`, select options, `#rrggbb` colors. Returns the
/// args with colors lowercased.
pub fn validate_args(schema: &FormSchema, args: &Map<String, Value>) -> Result<Map<String, Value>, String> {
    let visible = visible_fields(schema, args);
    if let Some(key) = args.keys().find(|k| !visible.iter().any(|f| &f.id == *k)) {
        return Err(format!("Unknown or hidden field {:?}", key));
    }
    let mut out = Map::new();
    for field in visible {
        let err = |message: &str| format!("{}: {}", field.label, message);
        let value = args.get(&field.id).ok_or_else(|| err("missing value"))?;
        let normalized = match &field.ty {
            FieldType::Checkbox { .. } => match value {
                Value::Bool(_) => value.clone(),
                _ => return Err(err("must be true or false")),
            },
            FieldType::Number { min, max, integer, .. } => {
                let n = value.as_f64().filter(|n| n.is_finite()).ok_or_else(|| err("enter a number"))?;
                if let Some(problem) = number_problem(*min, *max, *integer, n) {
                    return Err(err(&problem));
                }
                value.clone()
            }
            FieldType::Text { max_len, .. } => match value {
                Value::String(s) if s.chars().count() <= *max_len => value.clone(),
                Value::String(_) => return Err(err(&format!("at most {} characters", max_len))),
                _ => return Err(err("must be text")),
            },
            FieldType::Color { .. } => match value {
                Value::String(s) if is_color(s) => Value::String(s.to_ascii_lowercase()),
                _ => return Err(err("must be a color like #rrggbb")),
            },
            FieldType::Select { options, .. } => match value {
                Value::String(s) if options.contains(s) => value.clone(),
                _ => return Err(err("choose one of the options")),
            },
        };
        out.insert(field.id.clone(), normalized);
    }
    Ok(out)
}
