//! What a key renders to, the way i18next 27 renders it: a port of its `Translator`, `Interpolator`,
//! `PluralResolver`, `LanguageUtil` and `ResourceStore` lookups, with the project's options and the
//! init the editor uses (`escapeValue: false`, `returnEmptyString: false`, `returnNull: false`,
//! `skipOnVariables: true`). Options and values travel as one JSON object, as they do in `t(key, opts)`.
//!
//! Built-in formats (`number`, `currency`, `datetime`, `relativetime`, `list`) need `Intl`; they go
//! through [`Formats`]: [`crate::intl::Intl`] formats them on ICU4X, and with [`NoFormats`] a value is
//! left as it is (as i18next leaves a value whose format throws).

use crate::lang::{format_code, resolve_hierarchy};
use crate::options::{FallbackLng, I18nOptions};
use crate::plurals::select;
use crate::resources::js_number;
use regex::Regex;
use serde_json::{Map, Value};
use std::collections::HashMap;

pub type Opts = Map<String, Value>;

/// The formatters i18next's `Formatter` holds, by lowercase name. `None`: leave the value as it is.
pub trait Formats {
    fn format(&self, name: &str, value: &Value, lng: &str, options: &Opts) -> Option<Value>;
}

pub struct NoFormats;

impl Formats for NoFormats {
    fn format(&self, _: &str, _: &Value, _: &str, _: &Opts) -> Option<Value> {
        None
    }
}

/// How deep `$t()` may nest before a lookup gives up (i18next would overflow its stack).
const MAX_DEPTH: usize = 32;

struct Patterns {
    regexp: Regex,
    unescape: Regex,
    nesting: Regex,
    options_split: Regex,
}

pub struct Engine {
    options: I18nOptions,
    language: String,
    namespaces: Vec<String>,
    default_ns: String,
    fallback: FallbackLng,
    data: HashMap<String, HashMap<String, Value>>,
    patterns: Patterns,
    formats: Box<dyn Formats>,
}

/// A lookup's result: the text (or a number or boolean as found), and whether a key was found at all.
#[derive(Clone, Debug, PartialEq)]
pub struct Rendered {
    pub value: Value,
    pub found: bool,
    /// Where it was found: the language code and the key (`friend_male_one`), as `returnDetails` gives
    /// `usedLng` and `usedKey`.
    pub used: Option<(String, String)>,
}

impl Rendered {
    /// As the editor shows it: a text as it is, anything else as JSON.
    pub fn text(&self) -> String {
        match &self.value {
            Value::String(s) => s.clone(),
            v => serde_json::to_string(v).unwrap_or_default(),
        }
    }
}

/// JavaScript's `String(value)` after i18next's `makeString` (`null` is empty).
pub fn js_string(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.as_f64().map_or_else(|| n.to_string(), js_number),
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(|x| if x.is_null() { String::new() } else { js_string(x) }).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// JavaScript's `Number(value)`, as `Intl.PluralRules.select` reads `count`.
fn js_to_number(v: &Value) -> f64 {
    match v {
        Value::Null => 0.0,
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => s.trim().parse().unwrap_or(f64::NAN),
        _ => f64::NAN,
    }
}

fn own<'a>(obj: &'a Value, k: &str) -> Option<&'a Value> {
    match obj {
        Value::Object(m) => m.get(k),
        Value::Array(a) => k.parse::<usize>().ok().filter(|_| k == "0" || !k.starts_with('0')).and_then(|i| a.get(i)),
        _ => None,
    }
}

/// i18next's `getPath`: walk `path`, the last step an own property.
fn get_path<'a>(object: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let (last, parents) = path.split_last()?;
    let mut at = object;
    for k in parents {
        match at {
            Value::String(_) | Value::Null => return None,
            Value::Bool(false) => return None,
            _ => {}
        }
        at = own(at, k)?;
    }
    match at {
        Value::String(_) | Value::Null | Value::Bool(false) => None,
        _ => own(at, last),
    }
}

/// i18next's `deepFind`: a key whose parts may hold the separator themselves (`a.b` beside `a`).
fn deep_find<'a>(obj: &'a Value, path: &str, key_separator: Option<&str>) -> Option<&'a Value> {
    if !matches!(obj, Value::Object(_) | Value::Array(_)) {
        return None;
    }
    if let Some(v) = own(obj, path).filter(|v| truthy(Some(v))) {
        return Some(v);
    }
    let Some(sep) = key_separator.filter(|s| !s.is_empty()) else { return own(obj, path) };
    let tokens: Vec<&str> = path.split(sep).collect();
    let mut current = Some(obj);
    let mut i = 0;
    while i < tokens.len() {
        let cur = current?;
        if !matches!(cur, Value::Object(_) | Value::Array(_)) {
            return None;
        }
        let mut next = None;
        let mut next_path = String::new();
        for j in i..tokens.len() {
            if j != i {
                next_path.push_str(sep);
            }
            next_path.push_str(tokens[j]);
            next = own(cur, &next_path);
            if let Some(n) = next {
                if matches!(n, Value::String(_) | Value::Number(_) | Value::Bool(_)) && j < tokens.len() - 1 {
                    continue;
                }
                i = j + 1;
                break;
            }
        }
        current = Some(next?);
    }
    current
}

/// i18next's `deepFindWithDefaults` over the values of a call (no `defaultVariables`).
fn find_value<'a>(data: &'a Value, key: &str, key_separator: Option<&str>) -> Option<&'a Value> {
    let parts: Vec<&str> = key.split('.').collect();
    match get_path(data, &parts) {
        Some(v) if !v.is_null() => Some(v),
        _ => deep_find(data, key, key_separator),
    }
}

/// A format's `locale`, else its `lng`, where it is a non-empty string.
fn locale_in(o: Option<&Opts>) -> Option<&str> {
    o.and_then(|o| o.get("locale").or_else(|| o.get("lng"))).and_then(Value::as_str).filter(|l| !l.is_empty())
}

/// i18next's `parseFormatStr` options for the built-in formats.
pub fn parse_format(f: &str) -> (String, Opts) {
    let mut options = Opts::new();
    let Some((name, rest)) = f.split_once('(') else { return (f.trim().to_lowercase(), options) };
    let name = name.trim().to_lowercase();
    let opt = rest.strip_suffix(')').unwrap_or(rest);
    if name == "currency" && !opt.contains(':') {
        options.insert("currency".into(), opt.trim().into());
    } else if name == "relativetime" && !opt.contains(':') {
        options.insert("range".into(), opt.trim().into());
    } else {
        for o in opt.split(';').filter(|o| !o.is_empty()) {
            let (k, v) = o.split_once(':').unwrap_or((o, ""));
            let k = k.trim().to_string();
            let v = v.trim().trim_matches('\'');
            let value = match v {
                "false" => Value::Bool(false),
                "true" => Value::Bool(true),
                _ => match v.parse::<i64>() {
                    Ok(n) if v.trim().parse::<f64>().is_ok() => n.into(),
                    _ => v.into(),
                },
            };
            options.entry(k).or_insert(value);
        }
    }
    (name, options)
}

impl Engine {
    /// An engine for a project's options, with `source` as the language and the fallback when
    /// `fallbackLng` is not set.
    pub fn new(options: &I18nOptions, source: &str, namespaces: Vec<String>) -> Self {
        let i = &options.interpolation;
        let e = |s: &str| regex::escape(s);
        let dot = r"[^\n\r\u{2028}\u{2029}]";
        let (p, s, u) = (e(&i.prefix), e(&i.suffix), e(&i.unescape_prefix));
        let (np, ns) = (e(&i.nesting_prefix), e(&i.nesting_suffix));
        let body = r#"(?:[^()"']|"[^"]*"|'[^']*'|\((?:[^()"']|"[^"]*"|'[^']*')*\))*?"#;
        let compile = |re: String| Regex::new(&re).unwrap_or_else(|_| unreachable_regex());
        let patterns = Patterns {
            regexp: compile(format!("{p}({dot}+?){s}")),
            unescape: compile(format!("{p}{u}({dot}+?){s}")),
            nesting: compile(format!("{np}({body}){ns}")),
            options_split: compile(format!("{}[ ]*\\{{", e(&i.nesting_options_separator))),
        };
        let default_ns = namespaces.first().cloned().unwrap_or_else(|| "translation".into());
        Self {
            fallback: options.fallback_lng.clone().unwrap_or_else(|| FallbackLng::List(vec![source.to_string()])),
            options: options.clone(),
            language: format_code(source),
            namespaces,
            default_ns,
            data: HashMap::new(),
            patterns,
            formats: Box::new(NoFormats),
        }
    }

    pub fn with_formats(mut self, formats: Box<dyn Formats>) -> Self {
        self.formats = formats;
        self
    }

    /// A file's texts, under the code i18next looks it up by (`pt-pt` → `pt-PT`). A second bundle for
    /// the same language and namespace is merged in, as `addResourceBundle(…, true, true)` does.
    pub fn add(&mut self, lng: &str, ns: &str, table: &Map<String, Value>) {
        let slot = self.data.entry(format_code(lng)).or_default().entry(ns.to_string()).or_insert_with(|| Value::Object(Map::new()));
        deep_extend(slot, &Value::Object(table.clone()));
        if !self.namespaces.iter().any(|n| n == ns) {
            self.namespaces.push(ns.to_string());
        }
    }

    fn key_separator(&self, opt: &Opts) -> Option<String> {
        match opt.get("keySeparator") {
            Some(Value::String(s)) => Some(s.clone()),
            Some(Value::Bool(false)) => None,
            _ => self.options.key_separator.clone(),
        }
    }

    fn ns_separator(&self, opt: &Opts) -> Option<String> {
        match opt.get("nsSeparator") {
            Some(Value::String(s)) => Some(s.clone()),
            Some(Value::Bool(false)) => None,
            _ => self.options.ns_separator.clone(),
        }
    }

    fn extract_from_key(&self, key: &str, opt: &Opts) -> (String, Vec<String>) {
        let ns_sep = self.ns_separator(opt);
        let key_sep = self.key_separator(opt);
        let mut namespaces: Vec<String> = match opt.get("ns") {
            Some(Value::String(s)) if !s.is_empty() => vec![s.clone()],
            Some(Value::Array(a)) if !a.is_empty() => a.iter().map(js_string).collect(),
            _ => vec![self.default_ns.clone()],
        };
        let Some(sep) = ns_sep.filter(|s| key.contains(s.as_str())) else { return (key.to_string(), namespaces) };
        if self.patterns.nesting.is_match(key) {
            return (key.to_string(), namespaces);
        }
        let mut parts: Vec<&str> = key.split(sep.as_str()).collect();
        if key_sep.as_deref() != Some(sep.as_str()) || self.namespaces.iter().any(|n| n == parts[0]) {
            namespaces = vec![parts.remove(0).to_string()];
        }
        (parts.join(key_sep.as_deref().unwrap_or("false")), namespaces)
    }

    fn get_resource(&self, code: &str, ns: &str, key: &str, opt: &Opts) -> Option<&Value> {
        let bundle = self.data.get(code)?.get(ns)?;
        let key_sep = self.key_separator(opt);
        let parts: Vec<&str> = match &key_sep {
            Some(sep) => key.split(sep.as_str()).collect(),
            None => vec![key],
        };
        match get_path(bundle, &parts) {
            Some(v) if !v.is_null() => Some(v),
            _ => deep_find(bundle, key, key_sep.as_deref()),
        }
    }

    fn is_valid(res: Option<&Value>) -> bool {
        !matches!(res, None | Some(Value::Null)) && !matches!(res, Some(Value::String(s)) if s.is_empty())
    }

    fn plural_suffix(&self, code: &str, count: &Value, ordinal: bool) -> String {
        let sep = &self.options.plural_separator;
        let cat = select(code, js_to_number(count), ordinal);
        let ord = if ordinal { format!("ordinal{sep}") } else { String::new() };
        format!("{sep}{ord}{}", cat.name())
    }

    /// The value a key resolves to, with the language code and the key it was found under.
    fn resolve(&self, key: &str, opt: &Opts) -> (Option<Value>, Option<(String, String)>) {
        let (key, namespaces) = self.extract_from_key(key, opt);
        let icu = self.options.icu;
        let count = opt.get("count").filter(|c| !c.is_string() && !icu);
        let ordinal = truthy(opt.get("ordinal"));
        let zero_lookup = count.is_some() && !ordinal && count.and_then(Value::as_f64) == Some(0.0);
        let context = match opt.get("context") {
            _ if icu => None,
            Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
            Some(Value::Number(n)) => Some(js_string(&Value::Number(n.clone()))),
            _ => None,
        };
        let lng = opt.get("lng").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(&self.language);
        let codes: Vec<String> = match opt.get("lngs") {
            Some(Value::Array(a)) => a.iter().map(js_string).collect(),
            _ => resolve_hierarchy(lng, Some(&self.fallback)),
        };
        let psep = &self.options.plural_separator;
        let csep = if self.options.context_separator.is_empty() { "_" } else { &self.options.context_separator };
        for ns in &namespaces {
            for code in &codes {
                let mut finals = vec![key.clone()];
                let suffix = count.map(|c| self.plural_suffix(code, c, ordinal));
                let zero = format!("{psep}zero");
                let ordinal_prefix = format!("{psep}ordinal{psep}");
                if let Some(suffix) = &suffix {
                    if ordinal && suffix.starts_with(&ordinal_prefix) {
                        finals.push(format!("{key}{}", suffix.replacen(&ordinal_prefix, psep, 1)));
                    }
                    finals.push(format!("{key}{suffix}"));
                    if zero_lookup {
                        finals.push(format!("{key}{zero}"));
                    }
                }
                if let Some(ctx) = &context {
                    let context_key = format!("{key}{csep}{ctx}");
                    finals.push(context_key.clone());
                    if let Some(suffix) = &suffix {
                        if ordinal && suffix.starts_with(&ordinal_prefix) {
                            finals.push(format!("{context_key}{}", suffix.replacen(&ordinal_prefix, psep, 1)));
                        }
                        finals.push(format!("{context_key}{suffix}"));
                        if zero_lookup {
                            finals.push(format!("{context_key}{zero}"));
                        }
                    }
                }
                if let Some(suffix) = &suffix {
                    let other = format!("{}other", if ordinal { ordinal_prefix.as_str() } else { psep.as_str() });
                    if *suffix != other {
                        if let Some(ctx) = &context {
                            finals.insert(0, format!("{key}{csep}{ctx}{other}"));
                        }
                        finals.insert(0, format!("{key}{other}"));
                    }
                }
                while let Some(k) = finals.pop() {
                    let found = self.get_resource(code, ns, &k, opt);
                    if Self::is_valid(found) {
                        return (found.cloned(), Some((code.clone(), k)));
                    }
                }
            }
        }
        (None, None)
    }

    /// What the editor shows for a key in a language: `t()` with the values, in that namespace; a key
    /// holding the namespace separator is read whole.
    pub fn render(&self, lng: &str, ns: &str, key: &str, values: &Opts) -> String {
        let mut opts = values.clone();
        if self.options.ns_separator.as_deref().is_some_and(|s| key.contains(s)) {
            opts.insert("nsSeparator".into(), Value::Bool(false));
        }
        opts.insert("lng".into(), lng.into());
        opts.insert("ns".into(), ns.into());
        self.t(key, &opts).text()
    }

    /// `t(key, opts)`.
    pub fn t(&self, key: &str, opts: &Opts) -> Rendered {
        self.translate(key, opts.clone(), None, 0)
    }

    fn translate(&self, key_in: &str, mut opt: Opts, last_key: Option<&str>, depth: usize) -> Rendered {
        let (key, _) = self.extract_from_key(key_in, &opt);
        let (res, used) = self.resolve(key_in, &opt);
        let is_object = matches!(res, Some(Value::Object(_) | Value::Array(_)));
        let mut found = Self::is_valid(res.as_ref()) && !is_object;
        let mut value = if found { res.unwrap_or(Value::Null) } else { Value::Null };
        if !found {
            if let Some(Value::String(d)) = opt.get("defaultValue") {
                value = Value::String(d.clone());
            }
            if !Self::is_valid(Some(&value)) && !matches!((&value, opt.get("defaultValue")), (Value::String(s), Some(_)) if s.is_empty()) {
                value = Value::String(key.clone());
            }
            found = false;
        }
        if !opt.contains_key("lng") && found {
            opt.insert("lng".into(), Value::String(used.as_ref().map_or_else(|| self.language.clone(), |(l, _)| l.clone())));
        }
        let value = self.extend(value, key_in, &mut opt, last_key, depth);
        Rendered { value, found, used: if found { used } else { None } }
    }

    fn extend(&self, res: Value, key: &str, opt: &mut Opts, last_key: Option<&str>, depth: usize) -> Value {
        if self.options.icu {
            let lng = opt.get("lng").and_then(Value::as_str).unwrap_or(&self.language);
            return match res {
                Value::String(s) => Value::String(crate::icu::format(&s, lng, opt)),
                other => other,
            };
        }
        if truthy(opt.get("skipInterpolation")) {
            return res;
        }
        let data = match opt.get("replace") {
            Some(r @ Value::Object(_)) => r.clone(),
            _ => Value::Object(opt.clone()),
        };
        let lng = opt.get("lng").and_then(Value::as_str).unwrap_or(&self.language).to_string();
        let nest_before = match &res {
            Value::String(s) if s.contains(&self.options.interpolation.nesting_prefix) => self.patterns.nesting.find_iter(s).count(),
            _ => 0,
        };
        let res = match res {
            Value::String(s) => Value::String(self.interpolate(&s, &data, &lng, opt)),
            other => other,
        };
        if let Value::String(s) = &res {
            let after = if s.contains(&self.options.interpolation.nesting_prefix) { self.patterns.nesting.find_iter(s).count() } else { 0 };
            if nest_before < after {
                opt.insert("nest".into(), Value::Bool(false));
            }
        }
        if matches!(opt.get("nest"), Some(Value::Bool(false))) {
            return res;
        }
        match res {
            Value::String(s) => self.nest(&s, opt, key, last_key, depth),
            other => other,
        }
    }

    fn format(&self, value: Value, format: &str, lng: &str, options: &Opts) -> Value {
        if format.is_empty() || value.is_null() {
            return value;
        }
        let fsep = &self.options.interpolation.format_separator;
        let raw: Vec<&str> = format.split(fsep.as_str()).collect();
        let mut formats = Vec::new();
        let mut i = 0;
        while i < raw.len() {
            let mut f = raw[i].to_string();
            while f.contains('(') && !f.contains(')') && i + 1 < raw.len() {
                i += 1;
                f = format!("{f}{fsep}{}", raw[i]);
            }
            formats.push(f);
            i += 1;
        }
        let key = options.get("interpolationkey").and_then(Value::as_str).unwrap_or_default();
        let params = options.get("formatParams").and_then(|p| p.get(key)).and_then(Value::as_object);
        let l = locale_in(params).or_else(|| locale_in(Some(options))).unwrap_or(lng).to_string();
        formats.into_iter().fold(value, |mem, f| {
            let (name, mut fopts) = parse_format(&f);
            for (k, v) in options.iter().chain(params.into_iter().flatten()) {
                fopts.insert(k.clone(), v.clone());
            }
            self.formats.format(&name, &mem, &l, &fopts).unwrap_or(mem)
        })
    }

    fn interpolate(&self, s: &str, data: &Value, lng: &str, options: &Opts) -> String {
        let i = &self.options.interpolation;
        if !s.contains(&i.prefix) {
            return s.to_string();
        }
        let key_sep = self.options.key_separator.as_deref();
        let handle = |key: &str| -> Option<Value> {
            if !key.contains(i.format_separator.as_str()) {
                return find_value(data, key, key_sep).cloned();
            }
            let (k, f) = key.split_once(i.format_separator.as_str()).unwrap_or((key, ""));
            let k = k.trim();
            let mut o = options.clone();
            if let Value::Object(d) = data {
                o.extend(d.clone());
            }
            o.insert("interpolationkey".into(), k.into());
            let v = find_value(data, k, key_sep).cloned()?;
            Some(self.format(v, f.trim(), lng, &o))
        };
        let mut out = s.to_string();
        let mut unescaped: Vec<(usize, usize)> = Vec::new();
        let mut shift: isize = 0;
        for (regex, is_unescape) in [(&self.patterns.unescape, true), (&self.patterns.regexp, false)] {
            let mut replaces = 0;
            let mut last = 0usize;
            while let Some(m) = regex.captures_at(&out, last) {
                let (Some(whole), Some(var)) = (m.get(0), m.get(1)) else { break };
                let at = whole.start() as isize - shift;
                if let Some(&(_, end)) = unescaped.iter().find(|(s, e)| at >= *s as isize && at < *e as isize) {
                    last = (end as isize + shift).max(whole.start() as isize + 1) as usize;
                    continue;
                }
                let name = var.as_str().trim().to_string();
                let (start, end) = (whole.start(), whole.end());
                let value = match handle(&name) {
                    Some(v) => js_string(&v),
                    None if options.contains_key(&name) => String::new(),
                    None => {
                        last = end;
                        continue;
                    }
                };
                out.replace_range(start..end, &value);
                if is_unescape {
                    unescaped.push((start, start + value.len()));
                } else {
                    shift += value.len() as isize - (end - start) as isize;
                }
                last = start + value.len();
                replaces += 1;
                if replaces >= 1000 || last > out.len() {
                    break;
                }
            }
        }
        out
    }

    fn handle_has_options(&self, key: &str, cloned: &mut Opts, inherited: &Opts) -> String {
        let sep = &self.options.interpolation.nesting_options_separator;
        if !key.contains(sep.as_str()) {
            return key.to_string();
        }
        let pieces: Vec<&str> = self.patterns.options_split.split(key).collect();
        let k = pieces.first().copied().unwrap_or(key).to_string();
        let mut options_string = format!("{{{}", pieces.get(1).copied().unwrap_or_default());
        options_string = self.interpolate(&options_string, &Value::Object(cloned.clone()), &self.language, &Opts::new());
        let singles = options_string.matches('\'').count();
        let doubles = options_string.matches('"').count();
        if (singles % 2 == 0 && doubles == 0) || doubles % 2 != 0 {
            options_string = options_string.replace('\'', "\"");
        }
        match serde_json::from_str::<Value>(&options_string) {
            Ok(Value::Object(parsed)) => {
                let mut merged = inherited.clone();
                merged.extend(parsed);
                if merged.get("defaultValue").and_then(Value::as_str).is_some_and(|d| d.contains(&self.options.interpolation.prefix)) {
                    merged.remove("defaultValue");
                }
                *cloned = merged;
                k
            }
            Ok(_) | Err(_) => format!("{k}{sep}{options_string}"),
        }
    }

    fn nest(&self, s: &str, options: &Opts, key: &str, last_key: Option<&str>, depth: usize) -> Value {
        let i = &self.options.interpolation;
        if !s.contains(&i.nesting_prefix) {
            return Value::String(s.to_string());
        }
        let mut out = String::new();
        let mut last_end = 0;
        let mut search = 0;
        while let Some(m) = self.patterns.nesting.captures_at(s, search) {
            let (Some(whole), Some(inner)) = (m.get(0), m.get(1)) else { break };
            search = whole.end().max(whole.start() + 1);
            let mut cloned: Opts = match options.get("replace") {
                Some(Value::Object(r)) => r.clone(),
                _ => options.clone(),
            };
            cloned.insert("applyPostProcessor".into(), Value::Bool(false));
            cloned.remove("defaultValue");
            let mut body = inner.as_str().to_string();
            let mut formatters: Vec<String> = Vec::new();
            let key_end = if body.contains('{') && body[body.find('{').unwrap_or(0)..].contains('}') {
                body.rfind('}').map(|p| p as isize + 1).unwrap_or(-1)
            } else {
                body.find(i.format_separator.as_str()).map_or(-1, |p| p as isize)
            };
            if key_end >= 0 {
                let ke = key_end as usize;
                formatters = body[ke..].split(i.format_separator.as_str()).map(|f| f.trim().to_string()).filter(|f| !f.is_empty()).collect();
                body.truncate(ke);
            }
            let inherited = cloned.clone();
            let nested_key = self.handle_has_options(body.trim(), &mut cloned, &inherited);
            let value = if depth >= MAX_DEPTH || (last_key == Some(nested_key.as_str()) && !truthy(options.get("context"))) {
                Value::Null
            } else {
                self.translate(&nested_key, cloned.clone(), Some(key), depth + 1).value
            };
            if whole.as_str() == s && matches!(value, Value::Object(_) | Value::Array(_)) && truthy(Some(&value)) {
                return value;
            }
            let mut value = js_string(&value);
            if !formatters.is_empty() {
                let mut o = options.clone();
                o.insert("interpolationkey".into(), body.trim().into());
                let lng = options.get("lng").and_then(Value::as_str).unwrap_or(&self.language).to_string();
                value = js_string(&formatters.iter().fold(Value::String(value.trim().to_string()), |v, f| self.format(v, f, &lng, &o)));
            }
            out.push_str(&s[last_end..whole.start()]);
            out.push_str(&value);
            last_end = whole.end();
        }
        if last_end == 0 { Value::String(s.to_string()) } else { Value::String(format!("{out}{}", &s[last_end..])) }
    }
}

fn unreachable_regex() -> Regex {
    #[allow(clippy::expect_used)]
    Regex::new("a^").expect("a constant pattern")
}

/// i18next's `deepExtend` with `overwrite`.
fn deep_extend(target: &mut Value, source: &Value) {
    let (Value::Object(t), Value::Object(s)) = (target, source) else { return };
    for (k, v) in s {
        if k == "__proto__" || k == "constructor" {
            continue;
        }
        match t.get_mut(k) {
            Some(existing) if existing.is_string() || v.is_string() => *existing = v.clone(),
            Some(existing) => deep_extend(existing, v),
            None => {
                t.insert(k.clone(), v.clone());
            }
        }
    }
}

/// The languages each one falls back to, in i18next's order (`pt-BR` → `pt` → the fallbacks), among
/// the given ones: what a missing text shows instead.
pub fn chains_of(languages: &[String], source: &str, options: &I18nOptions) -> HashMap<String, Vec<String>> {
    let fallback = options.fallback_lng.clone().unwrap_or_else(|| FallbackLng::List(vec![source.to_string()]));
    let by_code: HashMap<String, &String> = languages.iter().map(|l| (format_code(l), l)).collect();
    languages
        .iter()
        .map(|l| {
            let chain = resolve_hierarchy(l, Some(&fallback))
                .into_iter()
                .filter_map(|c| by_code.get(&c).map(|x| (*x).clone()).or_else(|| languages.contains(&c).then_some(c)))
                .filter(|c| c != l)
                .collect();
            (l.clone(), chain)
        })
        .collect()
}
