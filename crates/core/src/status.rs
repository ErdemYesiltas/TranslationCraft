//! Where each text stands in a language: what the editor colours, counts and groups.
//! - ok: translated and sound, or the source's on purpose
//! - fallback: no text, and a language it falls back to before the source has one (`pt-BR` → `pt`)
//! - missing: no text (i18next falls back to the source)
//! - same: the source's text, not marked as on purpose
//! - problem: an interpolation, nesting, tag or space differs from the source, or a nesting names a key
//!   no language has (the source's texts too)
//! - extra: a key the source does not have, or a plural form the language does not use

use crate::checks::{Kind, Problem};
use crate::plurals::context_in;
use crate::project::{View, id_of, split_id};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    Ok,
    Fallback,
    Missing,
    Same,
    Problem,
    Extra,
}

pub const STATUSES: [Status; 6] = [Status::Ok, Status::Fallback, Status::Missing, Status::Same, Status::Problem, Status::Extra];

/// The source's text for a language's id (a plural form the source lacks reads its `_other`).
pub fn source_text<'v>(view: &'v View, id: &str) -> &'v str {
    let src = view.values.get(&view.source);
    let key = view.plurals.source_key_for(id, |k| src.is_some_and(|s| s.contains_key(k)));
    src.and_then(|s| s.get(&key)).map_or("", String::as_str)
}

pub fn is_identical(view: &View, lng: &str, id: &str) -> bool {
    view.identical.iter().any(|(l, ids)| l == lng && ids.iter().any(|x| x == id))
}

/// Whether a nested key resolves: a text of the source, a plural or context read through it (`items`
/// for `items_one`), or a group (`returnObjects`).
fn nests(view: &View, id: &str) -> bool {
    let Some(src) = view.values.get(&view.source) else { return true };
    if src.contains_key(id) {
        return true;
    }
    let o = view.options();
    let mut heads = vec![format!("{id}{}", o.plural_separator), format!("{id}{}", o.context_separator)];
    if let Some(k) = &o.key_separator {
        heads.push(format!("{id}{k}"));
    }
    src.keys().any(|k| heads.iter().any(|h| k.starts_with(h.as_str())))
}

/// The nestings in a source text whose key does not resolve, as one `nesting` problem. Only the
/// source's: a translation that differs from it is a `marks` problem already. A namespace not opened is
/// not judged.
fn nesting_problems(view: &View, id: &str, text: &str) -> Vec<Problem> {
    let (own, _) = split_id(id);
    let sep = view.options().ns_separator.clone().unwrap_or_else(|| ":".into());
    let mut broken: Vec<String> = Vec::new();
    for n in view.checker.nested_keys_of(text) {
        let ns = n.ns.as_deref().unwrap_or(own);
        if !view.namespaces.iter().any(|x| x == ns) || nests(view, &id_of(ns, &n.key)) {
            continue;
        }
        let name = match &n.ns {
            Some(ns) => format!("{ns}{sep}{}", n.key),
            None => n.key.clone(),
        };
        if !broken.contains(&name) {
            broken.push(name);
        }
    }
    if broken.is_empty() { Vec::new() } else { vec![Problem { kind: Kind::Nesting, found: Some(broken.join(", ")), wanted: None }] }
}

/// A text's problems; `text`: the one to judge in place of the language's own.
pub fn problems_of(view: &View, lng: &str, id: &str, text: Option<&str>) -> Vec<Problem> {
    let text = text.or_else(|| view.text(lng, id)).unwrap_or_default();
    if text.is_empty() {
        return Vec::new();
    }
    if lng == view.source {
        return if view.options().icu { view.checker.check_icu("", text, lng) } else { nesting_problems(view, id, text) };
    }
    let source = source_text(view, id);
    let mut out = if view.options().icu {
        view.checker.check_icu(source, text, lng)
    } else {
        view.checker.check(source, text, view.plurals.form(id).is_some())
    };
    let missed = view.guide.missed(lng, source, text);
    if !missed.is_empty() {
        let found = missed.iter().map(|t| t.source.as_str()).collect::<Vec<_>>().join(", ");
        let wanted = missed.iter().map(|t| t.target()).collect::<Vec<_>>().join(", ");
        out.push(Problem { kind: Kind::Terms, found: Some(found), wanted: Some(wanted) });
    }
    out
}

/// What i18next shows for a text a language lacks, as i18next looks for it: in the language and then
/// each one it falls back to, the most specific key first (`friend_male_one`, `friend_male`,
/// `friend_one`, `friend`). `None` when nothing is found.
pub fn shown_from(view: &View, lng: &str, id: &str) -> Option<(String, String)> {
    let plural = view.plurals.form(id);
    let ctx = context_in(&view.contexts, &view.plurals, id, &view.options().context_separator);
    let suffix = plural.as_ref().map_or("", |p| &id[p.base.len()..]);
    let mut keys = vec![id.to_string()];
    match (&ctx, &plural) {
        (Some((base, _)), Some(p)) => {
            keys.push(p.base.clone());
            keys.push(format!("{base}{suffix}"));
            keys.push(base.clone());
        }
        (Some((base, _)), None) => keys.push(base.clone()),
        (None, Some(p)) => keys.push(p.base.clone()),
        (None, None) => {}
    }
    let chain = view.chains.get(lng).map_or(&[][..], Vec::as_slice);
    std::iter::once(lng).chain(chain.iter().map(String::as_str)).find_map(|l| {
        let values = view.values.get(l)?;
        keys.iter().find(|k| values.get(*k).is_some_and(|t| !t.is_empty())).map(|k| (l.to_string(), k.clone()))
    })
}

/// A text's status; `text`: the one to judge in place of the language's own.
pub fn status_of(view: &View, lng: &str, id: &str, text: Option<&str>) -> Status {
    let text = text.or_else(|| view.text(lng, id)).unwrap_or_default();
    let expected = view.expected.get(lng).is_some_and(|e| e.contains(id));
    if text.is_empty() {
        if !expected {
            return Status::Extra;
        }
        return match shown_from(view, lng, id) {
            Some((l, _)) if l != view.source => Status::Fallback,
            _ => Status::Missing,
        };
    }
    if lng == view.source {
        return if problems_of(view, lng, id, Some(text)).is_empty() { Status::Ok } else { Status::Problem };
    }
    if !expected {
        return Status::Extra;
    }
    if text == source_text(view, id) && !is_identical(view, lng, id) {
        return Status::Same;
    }
    if !problems_of(view, lng, id, Some(text)).is_empty() {
        return Status::Problem;
    }
    Status::Ok
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub ok: usize,
    pub fallback: usize,
    pub missing: usize,
    pub same: usize,
    pub problem: usize,
    pub extra: usize,
    pub total: usize,
}

impl Counts {
    pub fn get(&self, s: Status) -> usize {
        match s {
            Status::Ok => self.ok,
            Status::Fallback => self.fallback,
            Status::Missing => self.missing,
            Status::Same => self.same,
            Status::Problem => self.problem,
            Status::Extra => self.extra,
        }
    }

    /// Done: translated, or shown from a language it falls back to before the source.
    pub fn done(&self) -> usize {
        ((self.ok + self.fallback) * 100).checked_div(self.total).unwrap_or(100)
    }

    pub fn to_fix(&self) -> usize {
        self.missing + self.same + self.problem
    }

    pub fn worst(&self) -> Status {
        if self.problem > 0 {
            Status::Problem
        } else if self.missing > 0 {
            Status::Missing
        } else if self.same > 0 {
            Status::Same
        } else {
            Status::Ok
        }
    }
}

/// A language's counts over its ids (extras counted apart, not in the total).
pub fn count_of(view: &View, lng: &str) -> Counts {
    let ids = view.ids.get(lng).map_or(&[][..], Vec::as_slice);
    count_ids(view, lng, ids)
}

pub fn count_ids(view: &View, lng: &str, ids: &[String]) -> Counts {
    let mut c = Counts::default();
    for id in ids {
        let s = status_of(view, lng, id, None);
        match s {
            Status::Ok => c.ok += 1,
            Status::Fallback => c.fallback += 1,
            Status::Missing => c.missing += 1,
            Status::Same => c.same += 1,
            Status::Problem => c.problem += 1,
            Status::Extra => c.extra += 1,
        }
        if s != Status::Extra {
            c.total += 1;
        }
    }
    c
}

// ── Groups: a namespace, and the first part of a key under it ─────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub id: String,
    pub ns: String,
    /// The key's first part, or '' for the namespace's keys on their own.
    pub part: String,
    pub ids: Vec<String>,
    /// Keys the source does not have.
    pub extra: bool,
}

fn split_key<'a>(key: &'a str, sep: Option<&str>) -> Vec<&'a str> {
    match sep {
        Some(s) => key.split(s).collect(),
        None => vec![key],
    }
}

pub fn group_of(id: &str, sep: Option<&str>) -> (String, String) {
    let (ns, key) = split_id(id);
    let parts = split_key(key, sep);
    (ns.to_string(), if parts.len() > 1 { parts[0].to_string() } else { String::new() })
}

/// The ids in their groups, in order; a group of one joins its namespace's loose keys, which come
/// first.
pub fn group_ids(ids: &[String], sep: Option<&str>) -> Vec<Group> {
    let mut by: Vec<Group> = Vec::new();
    let mut index: HashMap<(String, String), usize> = HashMap::new();
    for id in ids {
        let (ns, part) = group_of(id, sep);
        let at = *index.entry((ns.clone(), part.clone())).or_insert_with(|| {
            by.push(Group { id: format!("{ns}\u{0}{part}"), ns, part, ids: Vec::new(), extra: false });
            by.len() - 1
        });
        by[at].ids.push(id.clone());
    }
    let mut loose: Vec<Group> = Vec::new();
    for g in &by {
        if !g.part.is_empty() && g.ids.len() > 1 {
            continue;
        }
        match loose.iter_mut().find(|l| l.ns == g.ns) {
            Some(l) => l.ids.extend(g.ids.iter().cloned()),
            None => loose.push(Group { id: format!("{}\u{0}", g.ns), ns: g.ns.clone(), part: String::new(), ids: g.ids.clone(), extra: false }),
        }
    }
    let order: HashMap<&str, usize> = ids.iter().enumerate().map(|(i, id)| (id.as_str(), i)).collect();
    let mut namespaces: Vec<&str> = Vec::new();
    for id in ids {
        let (ns, _) = split_id(id);
        if !namespaces.contains(&ns) {
            namespaces.push(ns);
        }
    }
    let mut out = Vec::new();
    for ns in namespaces {
        if let Some(l) = loose.iter().find(|l| l.ns == ns) {
            let mut l = l.clone();
            l.ids.sort_by_key(|id| order.get(id.as_str()).copied().unwrap_or(0));
            out.push(l);
        }
        out.extend(by.iter().filter(|g| g.ns == ns && !g.part.is_empty() && g.ids.len() > 1).cloned());
    }
    out
}

/// A language's ids in the source's groups (a plural form the source lacks with its `_other`), so a
/// group is the same group in every language; keys the source lacks in groups of their own, last.
pub fn groups_for(view: &View, lng: &str) -> Vec<Group> {
    let sep = view.options().key_separator.as_deref();
    let groups = group_ids(view.ids.get(&view.source).map_or(&[][..], Vec::as_slice), sep);
    let mut of: HashMap<&str, usize> = HashMap::new();
    for (i, g) in groups.iter().enumerate() {
        for id in &g.ids {
            of.insert(id, i);
        }
    }
    let mut out: Vec<Group> = groups.iter().map(|g| Group { ids: Vec::new(), ..g.clone() }).collect();
    let src = view.values.get(&view.source);
    let mut extras = Vec::new();
    for id in view.ids.get(lng).map_or(&[][..], Vec::as_slice) {
        let at = of.get(id.as_str()).copied().or_else(|| {
            let k = view.plurals.source_key_for(id, |k| src.is_some_and(|s| s.contains_key(k)));
            of.get(k.as_str()).copied()
        });
        match at {
            Some(i) => out[i].ids.push(id.clone()),
            None => extras.push(id.clone()),
        }
    }
    out.retain(|g| !g.ids.is_empty());
    out.extend(group_ids(&extras, sep).into_iter().map(|g| Group { id: format!("+{}", g.id), extra: true, ..g }));
    out
}

/// `info-page` → "Info page", `welcomeIntro` → "Welcome intro".
pub fn part_name(part: &str) -> String {
    let mut spaced = String::new();
    let mut prev: Option<char> = None;
    for c in part.chars() {
        if c.is_ascii_uppercase() && prev.is_some_and(|p| p.is_ascii_lowercase()) {
            spaced.push(' ');
        }
        let dash = c == '-' || c == '_';
        if !(dash && prev.is_some_and(|p| p == '-' || p == '_')) {
            spaced.push(if dash { ' ' } else { c });
        }
        prev = Some(c);
    }
    let words = spaced.trim().to_lowercase();
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |f| f.to_uppercase().chain(chars).collect())
}

/// A key without its group: what its row shows.
pub fn short_key(id: &str, sep: Option<&str>) -> String {
    let (_, key) = split_id(id);
    let parts = split_key(key, sep);
    match sep {
        Some(s) if parts.len() > 1 => parts[1..].join(s),
        _ => key.to_string(),
    }
}

fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}

pub fn length_ratio(source: &str, text: &str) -> Option<f64> {
    if text.is_empty() || js_len(source.trim()) < 4 {
        return None;
    }
    Some(js_len(text) as f64 / js_len(source) as f64)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LengthState {
    Ok,
    Long,
    Over,
}

pub fn length_state(ratio: Option<f64>) -> LengthState {
    match ratio {
        Some(r) if r > 2.0 => LengthState::Over,
        Some(r) if r > 1.5 => LengthState::Long,
        _ => LengthState::Ok,
    }
}
