//! The editor's find box, read as keywords: every word must be there (in any order), `"a phrase"` as it
//! is written, `-word` must not be there, and `key:`, `source:` or `text:` looks in that field alone.
//! Case does not matter.

use regex::Regex;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Key,
    Source,
    Text,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Term {
    pub field: Option<Field>,
    pub value: String,
    pub not: bool,
}

static TERM: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r#"(-?)(?:((?i:key|source|text)):)?(?:"([^"]*)"?|(\S+))"#).ok());

pub fn parse_query(query: &str) -> Vec<Term> {
    let Some(re) = TERM.as_ref() else { return Vec::new() };
    re.captures_iter(query)
        .filter_map(|m| {
            let value = m.get(3).or(m.get(4)).map_or("", |g| g.as_str()).to_lowercase();
            let field = m.get(2).map(|f| match f.as_str().to_lowercase().as_str() {
                "key" => Field::Key,
                "source" => Field::Source,
                _ => Field::Text,
            });
            (!value.is_empty()).then(|| Term { field, value, not: m.get(1).is_some_and(|g| g.as_str() == "-") })
        })
        .collect()
}

pub fn matches_query(terms: &[Term], key: &str, source: &str, text: &str) -> bool {
    let (key, source, text) = (key.to_lowercase(), source.to_lowercase(), text.to_lowercase());
    terms.iter().all(|t| {
        let found = match t.field {
            Some(Field::Key) => key.contains(&t.value),
            Some(Field::Source) => source.contains(&t.value),
            Some(Field::Text) => text.contains(&t.value),
            None => key.contains(&t.value) || source.contains(&t.value) || text.contains(&t.value),
        };
        found != t.not
    })
}
