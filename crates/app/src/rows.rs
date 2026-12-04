//! What the editor lists: a language's keys in their groups, by the find box and the status filter, and
//! each language's counts. Kept per revision of the document, so a pass that changed nothing reads them.

use translationcraft_core::project::View;
use translationcraft_core::search::{matches_query, parse_query};
use translationcraft_core::status::{Counts, Status, count_of, groups_for, part_name, source_text, status_of};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Filter {
    #[default]
    All,
    ToFix,
    Problems,
    Missing,
}

impl Filter {
    pub fn keeps(self, s: Status) -> bool {
        match self {
            Filter::All => true,
            Filter::ToFix => matches!(s, Status::Missing | Status::Same | Status::Problem),
            Filter::Problems => s == Status::Problem,
            Filter::Missing => matches!(s, Status::Missing | Status::Fallback),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    pub group: String,
    pub status: Status,
}

pub fn rows_of(view: &View, lng: &str, query: &str, filter: Filter) -> Vec<Row> {
    let terms = parse_query(query);
    let mut out = Vec::new();
    for g in groups_for(view, lng) {
        let group = if g.part.is_empty() { g.ns.clone() } else { format!("{} · {}", g.ns, part_name(&g.part)) };
        for id in g.ids {
            let status = status_of(view, lng, &id, None);
            if !filter.keeps(status) {
                continue;
            }
            let text = view.text(lng, &id).unwrap_or_default();
            if !terms.is_empty() && !matches_query(&terms, &id, source_text(view, &id), text) {
                continue;
            }
            out.push(Row { id, group: group.clone(), status });
        }
    }
    out
}

#[derive(Clone, Debug)]
pub struct LangRow {
    pub code: String,
    pub counts: Counts,
}

pub fn languages_of(view: &View) -> Vec<LangRow> {
    view.languages.iter().map(|l| LangRow { code: l.clone(), counts: count_of(view, l) }).collect()
}

/// The rows and the language list as of one revision, language, query and filter.
#[derive(Default)]
pub struct Cache {
    key: Option<(u64, String, String, Filter)>,
    pub rows: Vec<Row>,
    langs_at: Option<u64>,
    pub languages: Vec<LangRow>,
    /// Texts that look like ICU MessageFormat in a project not read as ICU.
    pub looks_icu: bool,
}

impl Cache {
    pub fn update(&mut self, revision: u64, view: &View, lng: &str, query: &str, filter: Filter) {
        let key = (revision, lng.to_string(), query.to_string(), filter);
        if self.key.as_ref() != Some(&key) {
            self.rows = rows_of(view, lng, query, filter);
            self.key = Some(key);
        }
        if self.langs_at != Some(revision) {
            self.languages = languages_of(view);
            self.looks_icu = !view.options().icu && view.values.get(&view.source).is_some_and(|v| translationcraft_core::icu::looks_like(v.values()));
            self.langs_at = Some(revision);
        }
    }
}
