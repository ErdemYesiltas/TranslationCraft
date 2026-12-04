//! The i18next options that decide what a resource file means: how keys are split, how plural and
//! context suffixes are joined, how interpolations and nestings are written, and where a language
//! falls back to. A project keeps the ones that differ from i18next's defaults in its sidecar.

use serde_json::{Map, Value};

/// A separator i18next can switch off (`keySeparator: false`: keys are never split).
pub type Separator = Option<String>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interpolation {
    pub prefix: String,
    pub suffix: String,
    pub unescape_prefix: String,
    pub format_separator: String,
    pub nesting_prefix: String,
    pub nesting_suffix: String,
    pub nesting_options_separator: String,
}

/// i18next's `fallbackLng`: one code, a list, or a list per code (with `default`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FallbackLng {
    List(Vec<String>),
    ByCode(Vec<(String, Vec<String>)>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct I18nOptions {
    pub key_separator: Separator,
    pub ns_separator: Separator,
    pub plural_separator: String,
    pub context_separator: String,
    pub interpolation: Interpolation,
    /// `None`: the source language.
    pub fallback_lng: Option<FallbackLng>,
    /// Texts are ICU MessageFormat, read by i18next-icu: no suffix keys, no `{{}}` or `$t()`.
    pub icu: bool,
}

impl Default for Interpolation {
    fn default() -> Self {
        Self {
            prefix: "{{".into(),
            suffix: "}}".into(),
            unescape_prefix: "-".into(),
            format_separator: ",".into(),
            nesting_prefix: "$t(".into(),
            nesting_suffix: ")".into(),
            nesting_options_separator: ",".into(),
        }
    }
}

impl Default for I18nOptions {
    fn default() -> Self {
        Self {
            key_separator: Some(".".into()),
            ns_separator: Some(":".into()),
            plural_separator: "_".into(),
            context_separator: "_".into(),
            interpolation: Interpolation::default(),
            fallback_lng: None,
            icu: false,
        }
    }
}

fn text(v: Option<&Value>, fallback: &str) -> String {
    match v {
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        _ => fallback.to_string(),
    }
}

fn separator(v: Option<&Value>, fallback: &Separator) -> Separator {
    match v {
        Some(Value::Bool(false)) => None,
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        _ => fallback.clone(),
    }
}

fn strings(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) if !s.is_empty() => vec![s.clone()],
        Value::Array(a) => a.iter().filter_map(|x| x.as_str().filter(|s| !s.is_empty()).map(str::to_string)).collect(),
        _ => Vec::new(),
    }
}

fn fallback_of(v: Option<&Value>) -> Option<FallbackLng> {
    match v? {
        v @ (Value::String(_) | Value::Array(_)) => {
            Some(FallbackLng::List(strings(v))).filter(|f| !matches!(f, FallbackLng::List(l) if l.is_empty()))
        }
        Value::Object(m) => {
            let by: Vec<_> = m.iter().map(|(k, v)| (k.clone(), strings(v))).filter(|(_, l)| !l.is_empty()).collect();
            (!by.is_empty()).then_some(FallbackLng::ByCode(by))
        }
        _ => None,
    }
}

impl I18nOptions {
    /// The options a sidecar's `i18next` block gives, i18next's defaults for the rest.
    pub fn read(raw: Option<&Value>) -> Self {
        let d = Self::default();
        let Some(Value::Object(raw)) = raw else { return d };
        let i = raw.get("interpolation").and_then(Value::as_object);
        let at = |k: &str| i.and_then(|i| i.get(k));
        let di = &d.interpolation;
        Self {
            key_separator: separator(raw.get("keySeparator"), &d.key_separator),
            ns_separator: separator(raw.get("nsSeparator"), &d.ns_separator),
            plural_separator: text(raw.get("pluralSeparator"), &d.plural_separator),
            context_separator: text(raw.get("contextSeparator"), &d.context_separator),
            interpolation: Interpolation {
                prefix: text(at("prefix"), &di.prefix),
                suffix: text(at("suffix"), &di.suffix),
                unescape_prefix: text(at("unescapePrefix"), &di.unescape_prefix),
                format_separator: text(at("formatSeparator"), &di.format_separator),
                nesting_prefix: text(at("nestingPrefix"), &di.nesting_prefix),
                nesting_suffix: text(at("nestingSuffix"), &di.nesting_suffix),
                nesting_options_separator: text(at("nestingOptionsSeparator"), &di.nesting_options_separator),
            },
            fallback_lng: fallback_of(raw.get("fallbackLng")),
            icu: raw.get("icu") == Some(&Value::Bool(true)),
        }
    }

    /// Only what differs from i18next's defaults, as the sidecar keeps it; `None` when nothing does.
    pub fn changed(&self) -> Option<Value> {
        let d = Self::default();
        let mut out = Map::new();
        let sep = |s: &Separator| s.as_ref().map_or(Value::Bool(false), |s| Value::String(s.clone()));
        if self.key_separator != d.key_separator {
            out.insert("keySeparator".into(), sep(&self.key_separator));
        }
        if self.ns_separator != d.ns_separator {
            out.insert("nsSeparator".into(), sep(&self.ns_separator));
        }
        if self.plural_separator != d.plural_separator {
            out.insert("pluralSeparator".into(), self.plural_separator.clone().into());
        }
        if self.context_separator != d.context_separator {
            out.insert("contextSeparator".into(), self.context_separator.clone().into());
        }
        let (i, di) = (&self.interpolation, &d.interpolation);
        let mut interp = Map::new();
        for (name, mine, default) in [
            ("prefix", &i.prefix, &di.prefix),
            ("suffix", &i.suffix, &di.suffix),
            ("unescapePrefix", &i.unescape_prefix, &di.unescape_prefix),
            ("formatSeparator", &i.format_separator, &di.format_separator),
            ("nestingPrefix", &i.nesting_prefix, &di.nesting_prefix),
            ("nestingSuffix", &i.nesting_suffix, &di.nesting_suffix),
            ("nestingOptionsSeparator", &i.nesting_options_separator, &di.nesting_options_separator),
        ] {
            if mine != default {
                interp.insert(name.into(), mine.clone().into());
            }
        }
        if !interp.is_empty() {
            out.insert("interpolation".into(), Value::Object(interp));
        }
        if let Some(f) = &self.fallback_lng {
            out.insert("fallbackLng".into(), f.to_value());
        }
        if self.icu {
            out.insert("icu".into(), true.into());
        }
        (!out.is_empty()).then_some(Value::Object(out))
    }
}

impl FallbackLng {
    pub fn to_value(&self) -> Value {
        let list = |l: &[String]| Value::Array(l.iter().cloned().map(Value::String).collect());
        match self {
            Self::List(l) if l.len() == 1 => Value::String(l[0].clone()),
            Self::List(l) => list(l),
            Self::ByCode(by) => Value::Object(by.iter().map(|(k, l)| (k.clone(), list(l))).collect()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn icu_is_kept_only_when_on() {
        let o = I18nOptions::read(Some(&json!({"icu": true})));
        assert!(o.icu);
        assert_eq!(o.changed(), Some(json!({"icu": true})));
        assert!(!I18nOptions::read(Some(&json!({"icu": "yes"}))).icu);
    }

    #[test]
    fn defaults_round_trip_to_nothing() {
        assert_eq!(I18nOptions::read(None), I18nOptions::default());
        assert_eq!(I18nOptions::default().changed(), None);
    }

    #[test]
    fn reads_what_differs_and_writes_only_that() {
        let raw = json!({"keySeparator": false, "interpolation": {"prefix": "{", "suffix": "}"}, "fallbackLng": {"pt-BR": ["pt"], "default": "en"}});
        let o = I18nOptions::read(Some(&raw));
        assert_eq!(o.key_separator, None);
        assert_eq!(o.interpolation.prefix, "{");
        assert_eq!(o.ns_separator.as_deref(), Some(":"));
        let want =
            json!({"keySeparator": false, "interpolation": {"prefix": "{", "suffix": "}"}, "fallbackLng": {"pt-BR": ["pt"], "default": ["en"]}});
        assert_eq!(o.changed(), Some(want));
    }

    #[test]
    fn empty_strings_and_wrong_types_fall_back_to_defaults() {
        let o = I18nOptions::read(Some(&json!({"pluralSeparator": "", "nsSeparator": 3, "fallbackLng": []})));
        assert_eq!(o, I18nOptions::default());
    }
}
