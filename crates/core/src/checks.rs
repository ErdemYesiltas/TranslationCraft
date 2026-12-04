//! A translation held to its source text, the way i18next reads both: the same interpolations
//! (`{{name}}`, `{{name, number}}`, `{{- html}}`), the same nestings (`$t(key)`), the same tags (HTML,
//! `<Trans>`'s `<1>…</1>`, and BBCode's `[b]…[/b]` or braces' `{b}…{/b}` where they close), no double
//! space the source lacks, the same space at either end, and no suffix glued to an interpolation
//! (`{{city}}'de` breaks when the value changes). The prefixes and suffixes are the project's.
//!
//! An ICU project's texts are held to their source's arguments instead (name, type, style and select
//! keys), must parse, and must give each plural every category its language has.

use crate::icu;
use crate::markup::paired_tags_of;
use crate::options::I18nOptions;
use crate::plurals::categories_of;
use fancy_regex::{Regex, escape};
use std::collections::HashSet;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Marks,
    Tags,
    Double,
    Edges,
    Glued,
    Nesting,
    /// Not ICU MessageFormat; `found` is formatjs's name for why.
    Syntax,
    /// Plural categories the language has and a plural lacks: `count: few, many`.
    Forms,
    /// Source terms the text doesn't say the glossary's way: `found` the terms, `wanted` their words.
    Terms,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub kind: Kind,
    pub found: Option<String>,
    pub wanted: Option<String>,
}

impl Problem {
    fn bare(kind: Kind) -> Self {
        Self { kind, found: None, wanted: None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Variable,
    Tag,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NestedKey {
    pub ns: Option<String>,
    pub key: String,
}

const DOT: &str = r"[^\n\r\u{2028}\u{2029}]";

static TAG: LazyLock<Option<regex::Regex>> = LazyLock::new(|| regex::Regex::new(r"</?[a-zA-Z0-9][^<>]*>").ok());

/// The patterns a project's interpolation options make, compiled once per set of options.
#[derive(Clone, Debug)]
pub struct Checker {
    options: I18nOptions,
    variable: Regex,
    nesting: Regex,
    glued: Regex,
    name: Regex,
    count: Regex,
}

fn all<'t>(re: &Regex, text: &'t str) -> Vec<&'t str> {
    re.find_iter(text).filter_map(Result::ok).map(|m| m.as_str()).collect()
}

fn norm(m: &str) -> String {
    m.chars().filter(|c| !c.is_whitespace()).collect()
}

/// An argument as ICU writes it: `n:number:percent` → `{n, number, percent}`.
fn shown_arg(sig: &str) -> String {
    let mut parts = sig.splitn(3, ':');
    let name = parts.next().unwrap_or_default();
    let rest: Vec<&str> = parts.collect();
    if rest.is_empty() { format!("{{{name}}}") } else { format!("{{{name}, {}}}", rest.join(", ")) }
}

fn unique<'a>(items: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    let mut seen = HashSet::new();
    items.into_iter().filter(|x| seen.insert(*x)).collect()
}

impl Checker {
    pub fn new(options: &I18nOptions) -> Result<Self, Box<fancy_regex::Error>> {
        let i = &options.interpolation;
        let (p, s, u) = (escape(&i.prefix), escape(&i.suffix), escape(&i.unescape_prefix));
        let (np, ns) = (escape(&i.nesting_prefix), escape(&i.nesting_suffix));
        let inside = format!(r"(?:(?!{s})[\s\S])+?");
        let nest_body = if i.nesting_suffix == ")" { r"[^()]*(?:\([^()]*\)[^()]*)*".to_string() } else { format!(r"(?:(?!{ns})[\s\S])*") };
        let nesting = format!("{np}{nest_body}{ns}");
        let w = "[A-Za-z0-9_.]";
        let compile = |re: String| Regex::new(&re).map_err(Box::new);
        Ok(Self {
            options: options.clone(),
            variable: compile(format!("{nesting}|{p}{inside}{s}"))?,
            nesting: compile(nesting.clone())?,
            glued: compile(format!(r"{p}(?:{u})?\s*({w}+)(?:(?!{s})[\s\S])*{s}(['’]?\p{{L}})"))?,
            name: compile(format!(r"{p}(?:{u})?\s*({w}+)"))?,
            count: compile(format!("^{p}(?:{u})?count(?:{}{DOT}*)?{s}$", escape(&i.format_separator)))?,
        })
    }

    pub fn options(&self) -> &I18nOptions {
        &self.options
    }

    fn tags_of(&self, t: &str) -> Vec<String> {
        let mut out: Vec<String> = TAG.as_ref().map(|re| re.find_iter(t).map(|m| m.as_str().to_string()).collect()).unwrap_or_default();
        out.extend(paired_tags_of(t, &self.options.interpolation.prefix));
        out
    }

    fn glued_names<'t>(&self, text: &'t str) -> Vec<&'t str> {
        self.glued.captures_iter(text).filter_map(Result::ok).filter_map(|c| c.get(1).map(|g| g.as_str())).collect()
    }

    /// `relax_count`: a plural form may leave `{{count}}` out ("one item" → "un élément"), and i18next
    /// passes it anyway; only the other marks must match.
    pub fn check(&self, source: &str, text: &str, relax_count: bool) -> Vec<Problem> {
        if text.is_empty() || source.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        let marks = |t: &str| {
            let mut v: Vec<String> =
                all(&self.variable, t).into_iter().map(norm).filter(|m| !relax_count || !self.count.is_match(m).unwrap_or(false)).collect();
            v.sort();
            v
        };
        if marks(source) != marks(text) {
            let shown = |t: &str| unique(all(&self.variable, t)).join(" ");
            out.push(Problem { kind: Kind::Marks, found: Some(shown(text)), wanted: Some(shown(source)) });
        }
        self.layout(source, text, &mut out);
        let in_source: HashSet<&str> = self.glued_names(source).into_iter().collect();
        if self.glued_names(text).iter().any(|n| !in_source.contains(n)) {
            out.push(Problem::bare(Kind::Glued));
        }
        out
    }

    /// Tags, double spaces and the spaces at either end.
    fn layout(&self, source: &str, text: &str, out: &mut Vec<Problem>) {
        let (st, tt) = (self.tags_of(source), self.tags_of(text));
        let sorted = |tags: &[String]| {
            let mut v: Vec<String> = tags.iter().map(|x| norm(x)).collect();
            v.sort();
            v
        };
        if sorted(&st) != sorted(&tt) {
            let counted = |tags: &[String]| {
                unique(tags.iter().map(String::as_str))
                    .into_iter()
                    .map(|x| match tags.iter().filter(|y| *y == x).count() {
                        1 => x.to_string(),
                        n => format!("{x}×{n}"),
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            out.push(Problem { kind: Kind::Tags, found: Some(counted(&tt)), wanted: Some(counted(&st)) });
        }
        if text.contains("  ") && !source.contains("  ") {
            out.push(Problem::bare(Kind::Double));
        }
        let starts = |t: &str| t.starts_with(char::is_whitespace);
        let ends = |t: &str| t.ends_with(char::is_whitespace);
        if starts(text) != starts(source) || ends(text) != ends(source) {
            out.push(Problem::bare(Kind::Edges));
        }
    }

    /// An ICU text of `lng` held to its source; with no source (the source language's own), whether it parses.
    pub fn check_icu(&self, source: &str, text: &str, lng: &str) -> Vec<Problem> {
        if text.is_empty() {
            return Vec::new();
        }
        let nodes = match icu::parse(text) {
            Ok(nodes) => nodes,
            Err(e) => return vec![Problem { kind: Kind::Syntax, found: Some(e.kind.to_string()), wanted: None }],
        };
        let Some(wanted) = (!source.is_empty()).then(|| icu::parse(source).ok()).flatten() else { return Vec::new() };
        let mut out = Vec::new();
        let (theirs, mine) = (icu::args_of(&wanted), icu::args_of(&nodes));
        if theirs != mine {
            let shown = |args: &std::collections::BTreeSet<String>| args.iter().map(|a| shown_arg(a)).collect::<Vec<_>>().join(" ");
            out.push(Problem { kind: Kind::Marks, found: Some(shown(&mine)), wanted: Some(shown(&theirs)) });
        }
        self.layout(source, text, &mut out);
        let source_plurals = icu::plurals_of(&wanted);
        let mut lacking = Vec::new();
        for (name, ordinal, arms) in icu::plurals_of(&nodes) {
            let only_other = |arms: &[String]| arms.iter().all(|a| a == "other" || a.starts_with('='));
            if source_plurals.iter().any(|(n, o, a)| *n == name && *o == ordinal && only_other(a)) {
                continue;
            }
            let missing: Vec<&str> = categories_of(lng, ordinal).into_iter().map(|c| c.name()).filter(|c| !arms.iter().any(|a| a == c)).collect();
            if !missing.is_empty() {
                lacking.push(format!("{name}: {}", missing.join(", ")));
            }
        }
        if !lacking.is_empty() {
            out.push(Problem { kind: Kind::Forms, found: Some(lacking.join("; ")), wanted: None });
        }
        out
    }

    /// The interpolations and nestings a text holds, each once, in order.
    pub fn marks_of<'t>(&self, text: &'t str) -> Vec<&'t str> {
        unique(all(&self.variable, text))
    }

    /// The names a text interpolates (`{{count}}`, `{{price, currency}}` → `count`, `price`).
    pub fn variables_of<'t>(&self, text: &'t str) -> Vec<&'t str> {
        unique(self.name.captures_iter(text).filter_map(Result::ok).filter_map(|c| c.get(1).map(|g| g.as_str())).filter(|s| !s.is_empty()))
    }

    /// Each interpolation's first format (`{{price, currency(EUR)}}` → `price: currency`), lowercased.
    pub fn formats_of(&self, text: &str) -> Vec<(String, String)> {
        let i = &self.options.interpolation;
        let mut out: Vec<(String, String)> = Vec::new();
        for mark in all(&self.variable, text) {
            let Some(body) = mark.strip_prefix(i.prefix.as_str()).and_then(|b| b.strip_suffix(i.suffix.as_str())) else { continue };
            let body = body.trim();
            let body = body.strip_prefix(i.unescape_prefix.as_str()).unwrap_or(body).trim();
            let Some(at) = body.find(i.format_separator.as_str()) else { continue };
            let rest = body[at + i.format_separator.len()..].trim();
            let format = rest.split(|c: char| c == '(' || c.is_whitespace()).next().unwrap_or_default().to_lowercase();
            if format.is_empty() {
                continue;
            }
            let name = body[..at].trim().to_string();
            match out.iter_mut().find(|(n, _)| *n == name) {
                Some(slot) => slot.1 = format,
                None => out.push((name, format)),
            }
        }
        out
    }

    /// The keys a text nests (`$t(common:ok)`, `$t(items, {"count": 2})`), each with its namespace when
    /// the key names one, without the options.
    pub fn nested_keys_of(&self, text: &str) -> Vec<NestedKey> {
        let i = &self.options.interpolation;
        all(&self.nesting, text)
            .into_iter()
            .map(|m| {
                let body = &m[i.nesting_prefix.len()..m.len() - i.nesting_suffix.len()];
                let name = body.find(i.nesting_options_separator.as_str()).map_or(body, |at| &body[..at]).trim();
                let name = match name.as_bytes() {
                    [q @ (b'\'' | b'"'), .., last] if last == q && name.len() >= 2 && !name[1..name.len() - 1].contains(['\n', '\r']) => {
                        &name[1..name.len() - 1]
                    }
                    _ => name,
                };
                match self.options.ns_separator.as_deref().and_then(|sep| name.find(sep).filter(|at| *at > 0).map(|at| (sep, at))) {
                    Some((sep, at)) => NestedKey { ns: Some(name[..at].to_string()), key: name[at + sep.len()..].to_string() },
                    None => NestedKey { ns: None, key: name.to_string() },
                }
            })
            .collect()
    }

    /// A text cut into plain runs, its marks and its tags. An ICU text's marks are its syntax.
    pub fn split_marks(&self, text: &str) -> Vec<(String, Option<Mark>)> {
        if self.options.icu {
            let Some(parts) = icu::split(text) else { return vec![(text.to_string(), None)] };
            let mut out = Vec::new();
            for (part, syntax) in parts {
                if syntax {
                    out.push((part, Some(Mark::Variable)));
                    continue;
                }
                let mut at = 0;
                for m in TAG.iter().flat_map(|re| re.find_iter(&part)) {
                    if m.start() > at {
                        out.push((part[at..m.start()].to_string(), None));
                    }
                    out.push((m.as_str().to_string(), Some(Mark::Tag)));
                    at = m.end();
                }
                if at < part.len() {
                    out.push((part[at..].to_string(), None));
                }
            }
            return out;
        }
        let paired = paired_tags_of(text, &self.options.interpolation.prefix);
        let tags: HashSet<&str> = paired.iter().map(String::as_str).collect();
        let mut parts = vec![self.variable.as_str().to_string(), r"</?[a-zA-Z0-9][^<>]*>".to_string()];
        parts.extend(unique(paired.iter().map(String::as_str)).into_iter().map(escape).map(|e| e.into_owned()));
        let Ok(re) = Regex::new(&parts.join("|")) else { return vec![(text.to_string(), None)] };
        let mut out = Vec::new();
        let mut at = 0;
        for m in re.find_iter(text).filter_map(Result::ok) {
            if m.start() > at {
                out.push((text[at..m.start()].to_string(), None));
            }
            let s = m.as_str();
            out.push((s.to_string(), Some(if s.starts_with('<') || tags.contains(s) { Mark::Tag } else { Mark::Variable })));
            at = m.end();
        }
        if at < text.len() {
            out.push((text[at..].to_string(), None));
        }
        out
    }
}
