//! Which language and namespace a file holds, read off its path the way i18next's backends lay them
//! out: `locales/{{lng}}/{{ns}}.json`, `locales/{{lng}}.json`, `i18n/messages_{{lng}}.json`. The path
//! with every whole occurrence of its language replaced (one with no letter or digit beside it:
//! `-tr/`, `[tr]`, `=tr}`) is the file's template, the same for every language of one namespace.

use crate::lang::is_language;
use std::collections::HashMap;

pub const LNG: &str = "{{lng}}";

fn word_char(c: char) -> bool {
    c.is_alphanumeric()
}

fn strip_json(name: &str) -> &str {
    if name.len() >= 5 && name[name.len() - 5..].eq_ignore_ascii_case(".json") { &name[..name.len() - 5] } else { name }
}

/// The language in a path, or `None`. A folder that is a language code wins (`locales/en/sign-in.json`
/// is English, not `in`); then the file's name (`locales/tr.json`); then a code after any other
/// character, file name first (`app-tr`, `messages_pt-BR`, `text[tr]`).
pub fn language_of(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = path.split('/').collect();
    let base = strip_json(parts.pop().unwrap_or_default());
    let folders: Vec<&str> = parts.into_iter().rev().collect();
    if let Some(f) = folders.iter().find(|f| is_language(f)) {
        return Some((*f).to_string());
    }
    if is_language(base) {
        return Some(base.to_string());
    }
    for part in std::iter::once(base).chain(folders.iter().copied()) {
        let mut chars = part.char_indices().peekable();
        while let Some((_, c)) = chars.next() {
            if word_char(c) {
                continue;
            }
            while chars.peek().is_some_and(|(_, c)| !word_char(*c)) {
                chars.next();
            }
            let Some(&(start, _)) = chars.peek() else { break };
            let tail: String = part[start..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
            if is_language(&tail) {
                return Some(tail);
            }
        }
    }
    None
}

/// The path with every whole occurrence of `lng` replaced by `{{lng}}`.
pub fn template_of(path: &str, lng: &str) -> String {
    let mut out = String::new();
    let mut rest = path;
    let mut prev: Option<char> = None;
    while let Some(at) = rest.find(lng) {
        let before = rest[..at].chars().next_back().or(prev);
        let after = rest[at + lng.len()..].chars().next();
        let whole = !before.is_some_and(word_char) && !after.is_some_and(word_char);
        out.push_str(&rest[..at]);
        if whole {
            out.push_str(LNG);
        } else {
            out.push_str(lng);
        }
        prev = lng.chars().next_back();
        rest = &rest[at + lng.len()..];
    }
    out.push_str(rest);
    out
}

pub fn path_for(template: &str, lng: &str) -> String {
    template.replace(LNG, lng)
}

fn trim_edges(s: &str) -> &str {
    s.trim_matches(|c: char| !word_char(c))
}

/// Each template's namespace name: the file's name where the language is a folder (`common`), else
/// `translation` for a single set, else the folder the templates differ by.
pub fn namespaces_of(templates: &[String]) -> HashMap<String, String> {
    let mut out: Vec<(String, String)> = Vec::new();
    let by_base = templates.iter().filter(|t| t.to_lowercase().ends_with(&format!("{LNG}.json"))).count();
    for t in templates {
        let parts: Vec<&str> = t.split('/').collect();
        let base = strip_json(parts.last().copied().unwrap_or_default());
        let name = if !base.contains(LNG) {
            base.to_string()
        } else if by_base < 2 {
            "translation".to_string()
        } else {
            parts[..parts.len() - 1]
                .iter()
                .rev()
                .find_map(|p| p.split(LNG).map(trim_edges).find(|s| !s.is_empty()))
                .map_or_else(|| t.clone(), str::to_string)
        };
        out.push((t.clone(), name));
    }
    let mut seen: HashMap<String, usize> = HashMap::new();
    for (_, n) in &out {
        *seen.entry(n.clone()).or_default() += 1;
    }
    out.into_iter()
        .map(|(t, n)| {
            let name = if seen.get(&n).copied().unwrap_or(0) > 1 { strip_json(&t).to_string() } else { n };
            (t, name)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_come_from_folders_then_names() {
        assert_eq!(language_of("locales/en/sign-in.json").as_deref(), Some("en"));
        assert_eq!(language_of("locales/tr.json").as_deref(), Some("tr"));
        assert_eq!(language_of("i18n/messages_pt-BR.json").as_deref(), Some("pt-BR"));
        assert_eq!(language_of("text[tr].json").as_deref(), Some("tr"));
        assert_eq!(language_of("app-tr.json").as_deref(), Some("tr"));
        assert_eq!(language_of("package.json"), None);
        assert_eq!(language_of("src/common.json"), None);
    }

    #[test]
    fn templates_replace_whole_codes_only() {
        assert_eq!(template_of("locales/en/en-common.json", "en"), "locales/{{lng}}/{{lng}}-common.json");
        assert_eq!(template_of("locales/tr/strings.json", "tr"), "locales/{{lng}}/strings.json");
        assert_eq!(path_for("locales/{{lng}}/a.json", "de"), "locales/de/a.json");
    }

    #[test]
    fn namespaces_are_named_by_their_layout() {
        let n = namespaces_of(&["locales/{{lng}}/common.json".into(), "locales/{{lng}}/auth.json".into()]);
        assert_eq!(n["locales/{{lng}}/common.json"], "common");
        let n = namespaces_of(&["locales/{{lng}}.json".into()]);
        assert_eq!(n["locales/{{lng}}.json"], "translation");
        let n = namespaces_of(&["game/{{lng}}.json".into(), "ui/{{lng}}.json".into()]);
        assert_eq!(n["game/{{lng}}.json"], "game");
        assert_eq!(n["ui/{{lng}}.json"], "ui");
    }
}
