//! An i18next resource file: JSON, nested by the key separator (`a.b.c`) or flat (`"a.b.c": "…"`).
//! Only string leaves are texts; numbers, booleans and nulls are kept as they are and never shown.
//! An array's items are keys too (`steps.0`), as i18next reads them.

use serde_json::{Map, Value};
use std::fmt::Write as _;

pub type Table = Map<String, Value>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Format {
    /// The file's indent: two spaces, four, a tab.
    pub indent: String,
    pub newline: bool,
    /// Keys kept whole: never split (`keySeparator: false`), or a text's key holds the separator.
    pub flat: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableError {
    Json(String),
    NotAnObject,
    /// A part of the key's path is a text, not a group.
    TextInPath {
        key: String,
        part: String,
    },
    /// The key names a group of texts, not one.
    Group(String),
}

impl std::fmt::Display for TableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json(e) => write!(f, "not JSON: {e}"),
            Self::NotAnObject => f.write_str("not a JSON object"),
            Self::TextInPath { key, part } => write!(f, "{key}: \"{part}\" is a text, not a group"),
            Self::Group(key) => write!(f, "{key} is a group of texts, not one"),
        }
    }
}

impl std::error::Error for TableError {}

pub fn is_flat(table: &Table, key_separator: Option<&str>) -> bool {
    match key_separator {
        None => true,
        Some(sep) => table.iter().any(|(k, v)| k.contains(sep) && v.is_string()),
    }
}

pub fn read_table(text: &str, key_separator: Option<&str>) -> Result<(Table, Format), TableError> {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Value::Object(table) = serde_json::from_str::<Value>(body).map_err(|e| TableError::Json(e.to_string()))? else {
        return Err(TableError::NotAnObject);
    };
    let indent = indent_of(text).unwrap_or("  ").to_string();
    let flat = is_flat(&table, key_separator);
    Ok((table, Format { indent, newline: text.ends_with('\n'), flat }))
}

/// The first run of spaces or tabs that starts a line and is followed by something else.
fn indent_of(text: &str) -> Option<&str> {
    text.split('\n').skip(1).find_map(|line| {
        let ws = line.len() - line.trim_start_matches([' ', '\t']).len();
        let next = line[ws..].chars().next()?;
        (ws > 0 && !next.is_whitespace()).then(|| &line[..ws])
    })
}

/// JavaScript's `String(number)`, as `JSON.stringify` writes one (`1.0` → `1`, `1e21` → `1e+21`).
pub fn js_number(n: f64) -> String {
    if n.is_nan() {
        return "NaN".into();
    }
    if n.is_infinite() {
        return if n > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if n == 0.0 {
        return "0".into();
    }
    let abs = n.abs();
    if !(1e-6..1e21).contains(&abs) {
        let s = format!("{n:e}");
        return match s.split_once('e') {
            Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
            _ => s,
        };
    }
    format!("{n}")
}

/// `JSON.stringify(table, null, indent)`, and a final newline when the file had one.
pub fn write_table(table: &Table, format: &Format) -> String {
    let mut out = String::new();
    write_value(&mut out, &Value::Object(table.clone()), &format.indent, "");
    if format.newline {
        out.push('\n');
    }
    out
}

fn write_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn write_value(out: &mut String, v: &Value, indent: &str, at: &str) {
    let inner = format!("{at}{indent}");
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&n.as_f64().map_or_else(|| n.to_string(), js_number)),
        Value::String(s) => write_string(out, s),
        Value::Array(a) if a.is_empty() => out.push_str("[]"),
        Value::Object(m) if m.is_empty() => out.push_str("{}"),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                out.push_str(if i == 0 { "\n" } else { ",\n" });
                out.push_str(&inner);
                write_value(out, x, indent, &inner);
            }
            out.push('\n');
            out.push_str(at);
            out.push(']');
        }
        Value::Object(m) => {
            out.push('{');
            for (i, (k, x)) in m.iter().enumerate() {
                out.push_str(if i == 0 { "\n" } else { ",\n" });
                out.push_str(&inner);
                write_string(out, k);
                out.push_str(": ");
                write_value(out, x, indent, &inner);
            }
            out.push('\n');
            out.push_str(at);
            out.push('}');
        }
    }
}

fn is_index(s: &str) -> bool {
    s == "0" || (!s.is_empty() && !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit()))
}

fn child<'a>(v: &'a Value, part: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m.get(part),
        Value::Array(a) if is_index(part) => part.parse::<usize>().ok().and_then(|i| a.get(i)),
        _ => None,
    }
}

fn is_group(v: Option<&Value>) -> bool {
    matches!(v, Some(Value::Object(_) | Value::Array(_)))
}

/// The texts by key, in the file's order.
pub fn texts_of(table: &Table, flat: bool, key_separator: Option<&str>) -> Vec<(String, String)> {
    fn walk(at: &Value, prefix: &str, sep: &str, flat: bool, out: &mut Vec<(String, String)>) {
        let entries: Vec<(String, &Value)> = match at {
            Value::Object(m) => m.iter().map(|(k, v)| (k.clone(), v)).collect(),
            Value::Array(a) => a.iter().enumerate().map(|(i, v)| (i.to_string(), v)).collect(),
            _ => return,
        };
        for (k, v) in entries {
            let key = if prefix.is_empty() { k } else { format!("{prefix}{sep}{k}") };
            match v {
                Value::String(s) => out.push((key, s.clone())),
                Value::Object(_) | Value::Array(_) if !(flat && prefix.is_empty()) => walk(v, &key, sep, flat, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&Value::Object(table.clone()), "", key_separator.unwrap_or("."), flat, &mut out);
    out
}

fn path_of(key: &str, flat: bool, key_separator: Option<&str>) -> Vec<String> {
    match key_separator {
        Some(sep) if !flat => key.split(sep).map(str::to_string).collect(),
        _ => vec![key.to_string()],
    }
}

fn slot<'a>(at: &'a mut Value, part: &str) -> Option<&'a mut Value> {
    match at {
        Value::Object(m) => Some(m.entry(part.to_string()).or_insert(Value::Null)),
        Value::Array(a) if is_index(part) => {
            let i = part.parse::<usize>().ok()?;
            if a.len() <= i {
                a.resize(i + 1, Value::Null);
            }
            a.get_mut(i)
        }
        _ => None,
    }
}

/// A copy of the table with `key` set; a new key goes at the end of its group. A group it has to make
/// is an array where `like` (the source's table) has one there, else an object (`errors.404` stays a
/// key).
pub fn with_text(table: &Table, key: &str, value: &str, flat: bool, key_separator: Option<&str>, like: Option<&Table>) -> Result<Table, TableError> {
    let parts = path_of(key, flat, key_separator);
    let Some((last, parents)) = parts.split_last() else { return Ok(table.clone()) };
    let mut root = Value::Object(table.clone());
    let like_root = like.map(|l| Value::Object(l.clone()));
    let mut model = like_root.as_ref();
    let mut at = &mut root;
    for part in parents {
        model = model.and_then(|m| child(m, part));
        let existing = child(at, part);
        if matches!(existing, Some(Value::String(_))) {
            return Err(TableError::TextInPath { key: key.into(), part: part.clone() });
        }
        let make = !is_group(existing);
        let Some(next) = slot(at, part) else { return Err(TableError::TextInPath { key: key.into(), part: part.clone() }) };
        if make {
            *next = if matches!(model, Some(Value::Array(_))) { Value::Array(Vec::new()) } else { Value::Object(Map::new()) };
        }
        at = next;
    }
    if is_group(child(at, last)) {
        return Err(TableError::Group(key.into()));
    }
    let Some(target) = slot(at, last) else { return Err(TableError::TextInPath { key: key.into(), part: last.clone() }) };
    *target = Value::String(value.into());
    match root {
        Value::Object(m) => Ok(m),
        _ => Err(TableError::NotAnObject),
    }
}

/// A copy of the table without `key`; a group left empty goes with it. An array keeps its numbering:
/// its last item is taken off, any other becomes `null` (i18next reads it as missing).
pub fn without_text(table: &Table, key: &str, flat: bool, key_separator: Option<&str>) -> Table {
    fn empty(g: &Value) -> bool {
        match g {
            Value::Array(a) => a.iter().all(Value::is_null),
            Value::Object(m) => m.is_empty(),
            _ => false,
        }
    }
    fn walk(at: &mut Value, parts: &[String]) {
        let Some((part, rest)) = parts.split_first() else { return };
        if rest.is_empty() {
            match at {
                Value::Object(m) => {
                    m.shift_remove(part);
                }
                Value::Array(a) if is_index(part) => {
                    if let Some(x) = part.parse::<usize>().ok().and_then(|i| a.get_mut(i)) {
                        *x = Value::Null;
                        while a.last().is_some_and(Value::is_null) {
                            a.pop();
                        }
                    }
                }
                _ => {}
            }
            return;
        }
        let next = match at {
            Value::Object(m) => m.get_mut(part.as_str()),
            Value::Array(a) if is_index(part) => part.parse::<usize>().ok().and_then(|i| a.get_mut(i)),
            _ => None,
        };
        let Some(next) = next.filter(|n| is_group(Some(n))) else { return };
        walk(next, rest);
        if !empty(next) {
            return;
        }
        match at {
            Value::Array(a) => {
                if let Some(x) = part.parse::<usize>().ok().and_then(|i| a.get_mut(i)) {
                    *x = Value::Null;
                }
            }
            Value::Object(m) => {
                m.shift_remove(part.as_str());
            }
            _ => {}
        }
    }
    let mut root = Value::Object(table.clone());
    walk(&mut root, &path_of(key, flat, key_separator));
    match root {
        Value::Object(m) => m,
        _ => table.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn table(v: Value) -> Table {
        match v {
            Value::Object(m) => m,
            _ => Map::new(),
        }
    }

    #[test]
    fn reads_and_writes_the_file_as_it_was() {
        let text = "{\n    \"b\": \"B\",\n    \"a\": {\n        \"x\": \"X \\\"q\\\" \\n\",\n        \"n\": 3,\n        \"e\": {},\n        \"l\": []\n    }\n}\n";
        let (t, f) = read_table(text, Some(".")).unwrap();
        assert_eq!(f, Format { indent: "    ".into(), newline: true, flat: false });
        assert_eq!(write_table(&t, &f), text);
        let tabbed = "{\n\t\"a\": \"é\\u0001\"\n}";
        let (t, f) = read_table(tabbed, Some(".")).unwrap();
        assert_eq!(write_table(&t, &f), tabbed);
    }

    #[test]
    fn flat_files_keep_keys_whole() {
        let t = table(json!({"a.b": "x", "c": {"d": "y"}}));
        assert!(is_flat(&t, Some(".")));
        assert_eq!(texts_of(&t, true, Some(".")), [("a.b".into(), "x".into())]);
        assert!(!is_flat(&table(json!({"a": {"b": "x"}})), Some(".")));
    }

    #[test]
    fn arrays_are_keys_and_keep_their_numbering() {
        let t = table(json!({"steps": ["one", "two", "three"]}));
        assert_eq!(texts_of(&t, false, Some(".")).len(), 3);
        let t2 = without_text(&t, "steps.1", false, Some("."));
        assert_eq!(Value::Object(t2.clone()), json!({"steps": ["one", null, "three"]}));
        let t3 = without_text(&t2, "steps.2", false, Some("."));
        assert_eq!(Value::Object(t3), json!({"steps": ["one"]}));
        let like = table(json!({"list": ["a", "b"]}));
        let made = with_text(&Map::new(), "list.1", "B", false, Some("."), Some(&like)).unwrap();
        assert_eq!(Value::Object(made), json!({"list": [null, "B"]}));
    }

    #[test]
    fn setting_and_removing_keeps_order_and_drops_empty_groups() {
        let t = table(json!({"a": {"x": "1", "y": "2"}, "b": "3"}));
        let t = with_text(&t, "a.z", "4", false, Some("."), None).unwrap();
        assert_eq!(serde_json::to_string(&t).unwrap(), r#"{"a":{"x":"1","y":"2","z":"4"},"b":"3"}"#);
        let t = without_text(&t, "a.x", false, Some("."));
        let t = without_text(&t, "a.y", false, Some("."));
        let t = without_text(&t, "a.z", false, Some("."));
        assert_eq!(serde_json::to_string(&t).unwrap(), r#"{"b":"3"}"#);
        assert_eq!(with_text(&t, "b.c", "x", false, Some("."), None), Err(TableError::TextInPath { key: "b.c".into(), part: "b".into() }));
    }
}
