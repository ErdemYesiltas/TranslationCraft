//! A set of i18next resource files, opened together: one file per language and namespace. An edit makes
//! a new project (the history keeps the old one; tables are shared, so that is cheap); a file nothing
//! changed is saved byte for byte as read. A text's id is `<namespace>:<key>`, i18next's own way to name
//! one across namespaces.

use crate::checks::Checker;
use crate::engine::{Engine, chains_of};
use crate::guide::{Guide, read_guide};
use crate::layout::{language_of, namespaces_of, path_for, template_of};
use crate::options::I18nOptions;
use crate::plurals::{Category, Plurals, categories_of, contexts_of, form_key};
use crate::resources::{Format, Table, TableError, is_flat, read_table, texts_of, with_text, without_text, write_table};
use indexmap::IndexMap;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// The project's own notes, saved beside its files.
pub const SIDECAR: &str = "translationcraft.json";

#[derive(Clone, Debug)]
pub struct ResourceFile {
    pub path: String,
    pub template: String,
    pub lng: String,
    pub ns: String,
    pub table: Arc<Table>,
    pub format: Format,
    /// The file as read, and its table then: a file whose table is still that one is saved as read.
    pub original: Option<Arc<str>>,
    pub pristine: Option<Arc<Table>>,
}

#[derive(Clone, Debug)]
pub struct Project {
    pub name: String,
    pub source: String,
    pub files: Vec<ResourceFile>,
    /// Texts that stay as the source has them on purpose (a brand, a word players know), by language.
    pub identical: Vec<(String, Vec<String>)>,
    /// The i18next options its app uses: separators, interpolation, fallbacks.
    pub options: I18nOptions,
    /// The style and glossaries the translations follow.
    pub guide: Arc<Guide>,
}

pub fn id_of(ns: &str, key: &str) -> String {
    format!("{ns}:{key}")
}

pub fn split_id(id: &str) -> (&str, &str) {
    id.split_once(':').unwrap_or(("", id))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipReason {
    Json,
    Language,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub path: String,
    pub reason: SkipReason,
}

fn is_json(path: &str) -> bool {
    path.len() >= 5 && path[path.len() - 5..].eq_ignore_ascii_case(".json")
}

fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// `a.localeCompare(b)` for paths, close enough: case set aside first, then as written.
fn path_order(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b))
}

fn sort_files(files: &mut [ResourceFile]) {
    files.sort_by(|a, b| path_order(&a.path, &b.path));
}

/// A project from files, each with its path from the folder opened (`locales/tr/common.json`). Files
/// left out (not JSON, not an object, or with no language in their path) come back beside it.
pub fn open_project(input: &[(String, String)], fallback_name: &str) -> (Project, Vec<Skipped>) {
    let mut skipped = Vec::new();
    let mut sidecar: Option<Value> = None;
    for (path, text) in input {
        if is_json(path) && base_name(path) == SIDECAR {
            match serde_json::from_str::<Value>(text) {
                Ok(v) => sidecar = Some(v),
                Err(_) => skipped.push(Skipped { path: path.clone(), reason: SkipReason::Json }),
            }
        }
    }
    let field = |k: &str| sidecar.as_ref().and_then(|s| s.get(k));
    let options = I18nOptions::read(field("i18next"));
    let mut read = Vec::new();
    for (path, text) in input {
        if !is_json(path) || base_name(path) == SIDECAR {
            continue;
        }
        let Some(lng) = language_of(path) else {
            skipped.push(Skipped { path: path.clone(), reason: SkipReason::Language });
            continue;
        };
        match read_table(text, options.key_separator.as_deref()) {
            Ok((table, format)) => {
                let table = Arc::new(table);
                read.push(ResourceFile {
                    template: template_of(path, &lng),
                    path: path.clone(),
                    lng,
                    ns: String::new(),
                    pristine: Some(table.clone()),
                    table,
                    format,
                    original: Some(Arc::from(text.as_str())),
                });
            }
            Err(_) => skipped.push(Skipped { path: path.clone(), reason: SkipReason::Json }),
        }
    }
    let mut templates: Vec<String> = Vec::new();
    for f in &read {
        if !templates.contains(&f.template) {
            templates.push(f.template.clone());
        }
    }
    let ns_of = namespaces_of(&templates);
    let mut files: Vec<ResourceFile> = read
        .into_iter()
        .map(|mut f| {
            f.ns = ns_of.get(&f.template).cloned().unwrap_or_else(|| "translation".into());
            f
        })
        .collect();
    sort_files(&mut files);
    let mut languages: Vec<String> = Vec::new();
    for f in &files {
        if !languages.contains(&f.lng) {
            languages.push(f.lng.clone());
        }
    }
    let key_sep = options.key_separator.as_deref();
    let keys_in = |lng: &str| files.iter().filter(|f| f.lng == lng).map(|f| texts_of(&f.table, f.format.flat, key_sep).len()).sum::<usize>();
    let wanted = field("source").and_then(Value::as_str).filter(|w| languages.iter().any(|l| l == w));
    let source = match wanted {
        Some(w) => w.to_string(),
        None if languages.iter().any(|l| l == "en") => "en".into(),
        None => {
            let mut by_size: Vec<(&String, usize)> = languages.iter().map(|l| (l, keys_in(l))).collect();
            by_size.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
            by_size.first().map_or_else(|| "en".into(), |(l, _)| (*l).clone())
        }
    };
    let mut identical = Vec::new();
    if let Some(Value::Object(m)) = field("identical") {
        for (lng, ids) in m {
            if let Value::Array(a) = ids {
                identical.push((lng.clone(), a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()));
            }
        }
    }
    let roots: HashSet<&str> = files.iter().map(|f| f.path.split_once('/').map_or("", |(r, _)| r)).collect();
    let name = match roots.iter().next() {
        Some(r) if roots.len() == 1 && !r.is_empty() => (*r).to_string(),
        _ => fallback_name.to_string(),
    };
    (Project { name, source, files, identical, options, guide: Arc::new(read_guide(input)) }, skipped)
}

/// The project's texts loaded into an i18next engine, as an app would load them.
pub fn engine_of(project: &Project) -> Engine {
    let mut ns: Vec<String> = Vec::new();
    for f in &project.files {
        if !ns.contains(&f.ns) {
            ns.push(f.ns.clone());
        }
    }
    let mut engine = Engine::new(&project.options, &project.source, ns);
    for f in &project.files {
        engine.add(&f.lng, &f.ns, &f.table);
    }
    engine
}

// ── The view: every text by language, and each language's keys ──────────────────────────────

#[derive(Clone, Debug)]
pub struct View {
    pub source: String,
    /// The source first, then by code.
    pub languages: Vec<String>,
    pub namespaces: Vec<String>,
    pub values: HashMap<String, IndexMap<String, String>>,
    /// Each language's ids: the source's, plurals in the language's own forms, then its keys the source
    /// lacks.
    pub ids: HashMap<String, Vec<String>>,
    /// The ids a language should have: the source's, in its own plural forms.
    pub expected: HashMap<String, HashSet<String>>,
    pub plurals: Plurals,
    /// The source's contexts, by the id they are read through (`ns:friend` → `male`, `female`).
    pub contexts: Vec<(String, Vec<String>)>,
    /// Where each language falls back to, among the project's languages (`pt-BR` → `pt`, the source).
    pub chains: HashMap<String, Vec<String>>,
    pub identical: Vec<(String, Vec<String>)>,
    pub checker: Arc<Checker>,
    pub guide: Arc<Guide>,
}

impl View {
    pub fn options(&self) -> &I18nOptions {
        self.checker.options()
    }

    pub fn text(&self, lng: &str, id: &str) -> Option<&str> {
        self.values.get(lng).and_then(|v| v.get(id)).map(String::as_str)
    }
}

#[derive(Debug)]
pub enum ProjectError {
    Options(Box<fancy_regex::Error>),
    NoNamespace(String),
    Table(TableError),
}

impl std::fmt::Display for ProjectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Options(e) => write!(f, "the interpolation options make no pattern: {e}"),
            Self::NoNamespace(ns) => write!(f, "no namespace \"{ns}\""),
            Self::Table(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for ProjectError {}

impl From<TableError> for ProjectError {
    fn from(e: TableError) -> Self {
        Self::Table(e)
    }
}

/// The view of a project. `checker`: one made for these options before, kept when they are the same.
pub fn view_of(project: &Project, checker: Option<Arc<Checker>>) -> Result<View, ProjectError> {
    let checker = match checker.filter(|c| *c.options() == project.options) {
        Some(c) => c,
        None => Arc::new(Checker::new(&project.options).map_err(ProjectError::Options)?),
    };
    let key_sep = project.options.key_separator.as_deref();
    let mut values: HashMap<String, IndexMap<String, String>> = HashMap::new();
    let mut seen: Vec<String> = Vec::new();
    let mut namespaces: Vec<String> = Vec::new();
    for f in &project.files {
        if !namespaces.contains(&f.ns) {
            namespaces.push(f.ns.clone());
        }
        if !seen.contains(&f.lng) {
            seen.push(f.lng.clone());
        }
        let into = values.entry(f.lng.clone()).or_default();
        for (key, text) in texts_of(&f.table, f.format.flat, key_sep) {
            into.insert(id_of(&f.ns, &key), text);
        }
    }
    let source = project.source.clone();
    let mut others: Vec<String> = seen.into_iter().filter(|l| *l != source).collect();
    others.sort();
    let languages: Vec<String> = std::iter::once(source.clone()).chain(others).collect();
    let source_ids: Vec<String> = values.entry(source.clone()).or_default().keys().cloned().collect();
    let icu = project.options.icu;
    let plurals = Plurals::of_source(source_ids.iter().map(String::as_str).filter(|_| !icu), &source, &project.options.plural_separator);
    let mut ids = HashMap::new();
    let mut expected = HashMap::new();
    for lng in &languages {
        let own = plurals.keys_for(&source_ids, lng, *lng == source);
        let listed: HashSet<String> = own.iter().cloned().collect();
        let extra = values.get(lng).into_iter().flat_map(|v| v.keys()).filter(|id| !listed.contains(*id)).cloned();
        ids.insert(lng.clone(), own.iter().cloned().chain(extra).collect::<Vec<_>>());
        expected.insert(lng.clone(), listed);
    }
    let contexts = if icu { Vec::new() } else { contexts_of(&source_ids, &plurals, &project.options.context_separator) };
    let chains = chains_of(&languages, &source, &project.options);
    Ok(View {
        source,
        languages,
        namespaces,
        values,
        ids,
        expected,
        plurals,
        contexts,
        chains,
        identical: project.identical.clone(),
        checker,
        guide: project.guide.clone(),
    })
}

// ── Edits ─────────────────────────────────────────────────────────────────────────────────────

fn replace_table(project: &Project, at: usize, table: Table) -> Project {
    let mut next = project.clone();
    next.files[at].table = Arc::new(table);
    next
}

/// The file a language keeps a namespace in, made from the namespace's template when it has none.
fn file_for(project: &Project, lng: &str, ns: &str) -> Option<(Project, usize)> {
    if let Some(at) = project.files.iter().position(|f| f.lng == lng && f.ns == ns) {
        return Some((project.clone(), at));
    }
    let like = project.files.iter().find(|f| f.ns == ns && f.lng == project.source).or_else(|| project.files.iter().find(|f| f.ns == ns))?;
    let file = ResourceFile {
        path: path_for(&like.template, lng),
        template: like.template.clone(),
        lng: lng.into(),
        ns: ns.into(),
        table: Arc::new(Table::new()),
        format: like.format.clone(),
        original: None,
        pristine: None,
    };
    let mut next = project.clone();
    next.files.push(file);
    sort_files(&mut next.files);
    let at = next.files.iter().position(|f| f.lng == lng && f.ns == ns)?;
    Some((next, at))
}

/// A text set, or taken out (`None`).
pub fn set_text(project: &Project, lng: &str, id: &str, value: Option<&str>) -> Result<Project, ProjectError> {
    let (ns, key) = split_id(id);
    let key_sep = project.options.key_separator.as_deref();
    let Some(value) = value else {
        return Ok(match project.files.iter().position(|f| f.lng == lng && f.ns == ns) {
            Some(at) => {
                let f = &project.files[at];
                replace_table(project, at, without_text(&f.table, key, f.format.flat, key_sep))
            }
            None => project.clone(),
        });
    };
    let (next, at) = file_for(project, lng, ns).ok_or_else(|| ProjectError::NoNamespace(ns.into()))?;
    let file = &next.files[at];
    let like = next.files.iter().enumerate().find(|(i, f)| f.lng == project.source && f.ns == ns && *i != at).map(|(_, f)| f.table.as_ref());
    let table = with_text(&file.table, key, value, file.format.flat, key_sep, like)?;
    Ok(replace_table(&next, at, table))
}

/// A key taken out of every language (one of the source's plurals: all its forms).
pub fn delete_key(project: &Project, id: &str) -> Project {
    let (ns, key) = split_id(id);
    let key_sep = project.options.key_separator.as_deref();
    let source_keys: Vec<String> = project
        .files
        .iter()
        .filter(|f| f.ns == ns && f.lng == project.source)
        .flat_map(|f| texts_of(&f.table, f.format.flat, key_sep).into_iter().map(|(k, _)| k))
        .collect();
    let bases = Plurals::of_source(source_keys.iter().map(String::as_str), &project.source, &project.options.plural_separator);
    let p = bases.form(key);
    let mut next = project.clone();
    for f in next.files.iter_mut().filter(|f| f.ns == ns) {
        let mut table: Option<Table> = None;
        for (k, _) in texts_of(&f.table, f.format.flat, key_sep) {
            let q = bases.form(&k);
            let same_plural = matches!((&p, &q), (Some(p), Some(q)) if p.base == q.base && p.ordinal == q.ordinal);
            if k == key || same_plural {
                table = Some(without_text(table.as_ref().unwrap_or(&f.table), &k, f.format.flat, key_sep));
            }
        }
        if let Some(t) = table {
            f.table = Arc::new(t);
        }
    }
    for (_, ids) in &mut next.identical {
        ids.retain(|x| x != id);
    }
    next
}

/// A new language: an empty file for each namespace, laid out as the others.
pub fn add_language(project: &Project, lng: &str) -> Project {
    let mut namespaces: Vec<String> = Vec::new();
    for f in &project.files {
        if !namespaces.contains(&f.ns) {
            namespaces.push(f.ns.clone());
        }
    }
    namespaces.iter().fold(project.clone(), |p, ns| file_for(&p, lng, ns).map_or(p, |(next, _)| next))
}

pub fn set_source(project: &Project, lng: &str) -> Project {
    Project { source: lng.into(), ..project.clone() }
}

/// Other i18next options: each file read again by the key separator (whole keys or nested).
pub fn set_options(project: &Project, options: I18nOptions) -> Project {
    let mut next = project.clone();
    for f in &mut next.files {
        f.format.flat = is_flat(f.pristine.as_deref().unwrap_or(&f.table), options.key_separator.as_deref());
    }
    next.options = options;
    next
}

pub fn toggle_identical(project: &Project, lng: &str, id: &str) -> Project {
    let mut next = project.clone();
    match next.identical.iter_mut().find(|(l, _)| l == lng) {
        Some((_, ids)) if ids.iter().any(|x| x == id) => ids.retain(|x| x != id),
        Some((_, ids)) => ids.push(id.into()),
        None => next.identical.push((lng.into(), vec![id.into()])),
    }
    next
}

/// A new key; a plural gets every form the source language needs, each with the same text to start
/// from.
pub fn add_key(project: &Project, ns: &str, key: &str, text: &str, plural: bool) -> Result<Project, ProjectError> {
    if !plural {
        return set_text(project, &project.source, &id_of(ns, key), Some(text));
    }
    if project.options.icu {
        let cases: Vec<String> =
            categories_of(&project.source, false).into_iter().filter(|c| *c != Category::Zero).map(|c| format!("{} {{{text}}}", c.name())).collect();
        return set_text(project, &project.source, &id_of(ns, key), Some(&format!("{{count, plural, {}}}", cases.join(" "))));
    }
    let sep = &project.options.plural_separator;
    categories_of(&project.source, false)
        .into_iter()
        .filter(|c| *c != Category::Zero)
        .try_fold(project.clone(), |p, c| set_text(&p, &project.source, &id_of(ns, &form_key(key, false, c, sep)), Some(text)))
}

// ── Saving ────────────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub path: String,
    pub text: String,
    pub changed: bool,
}

/// Every file as it is to be written: one nothing changed exactly as read.
pub fn output_of(project: &Project) -> Vec<Output> {
    let mut out: Vec<Output> = project
        .files
        .iter()
        .map(|f| match (&f.original, &f.pristine) {
            (Some(original), Some(pristine)) if Arc::ptr_eq(pristine, &f.table) => {
                Output { path: f.path.clone(), text: original.to_string(), changed: false }
            }
            _ => {
                let text = write_table(&f.table, &f.format);
                let changed = f.original.as_deref() != Some(text.as_str());
                Output { path: f.path.clone(), text, changed }
            }
        })
        .collect();
    if let Some(notes) = sidecar_of(project) {
        let prefix = format!("{}/", project.name);
        let root = if project.files.iter().all(|f| f.path.starts_with(&prefix)) { prefix } else { String::new() };
        out.push(Output { path: format!("{root}{SIDECAR}"), text: notes, changed: true });
    }
    out
}

fn sidecar_of(project: &Project) -> Option<String> {
    let identical: Map<String, Value> = project
        .identical
        .iter()
        .filter(|(_, ids)| !ids.is_empty())
        .map(|(l, ids)| (l.clone(), Value::Array(ids.iter().map(|x| Value::String(x.clone())).collect())))
        .collect();
    let i18next = project.options.changed();
    if identical.is_empty() && project.source == "en" && i18next.is_none() {
        return None;
    }
    let mut notes = Table::new();
    notes.insert("source".into(), project.source.clone().into());
    notes.insert("identical".into(), Value::Object(identical));
    if let Some(i) = i18next {
        notes.insert("i18next".into(), i);
    }
    Some(write_table(&notes, &Format { indent: "  ".into(), newline: true, flat: false }))
}
