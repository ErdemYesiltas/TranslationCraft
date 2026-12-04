//! A project's translation guide, kept beside its files in a `translationcraft` folder: `SKILL.md`,
//! the style the model is told to follow, and `glossary/<lng>.tsv`, the words a language says a
//! source term with. A glossary line is `source<TAB>target[<TAB>note]`; `|` separates targets that
//! are all right (`FREESPİN|Freespin`), and a line starting with `#` is a comment.

use std::collections::BTreeMap;

pub const FOLDER: &str = "translationcraft";
pub const SKILL: &str = "SKILL.md";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Term {
    pub source: String,
    pub targets: Vec<String>,
    pub note: Option<String>,
}

impl Term {
    pub fn target(&self) -> String {
        self.targets.join(" / ")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Guide {
    /// `SKILL.md` without its front matter; empty when the project has none.
    pub style: String,
    /// By lowercase language code, the longest source term first.
    pub glossaries: BTreeMap<String, Vec<Term>>,
}

fn strip_front_matter(text: &str) -> &str {
    let Some(rest) = text.strip_prefix("---\n").or_else(|| text.strip_prefix("---\r\n")) else { return text };
    rest.find("\n---").map_or(text, |end| rest[end + 4..].trim_start_matches(['\r', '\n']))
}

fn read_glossary(text: &str) -> Vec<Term> {
    let mut terms: Vec<Term> = text
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
        .filter_map(|line| {
            let mut cols = line.split('\t').map(str::trim);
            let source = cols.next().filter(|s| !s.is_empty())?.to_string();
            let targets: Vec<String> = cols.next()?.split('|').map(str::trim).filter(|t| !t.is_empty()).map(String::from).collect();
            let note = cols.next().filter(|n| !n.is_empty()).map(String::from);
            (!targets.is_empty()).then_some(Term { source, targets, note })
        })
        .collect();
    terms.sort_by_key(|t| std::cmp::Reverse(t.source.chars().count()));
    terms
}

/// The guide in a project's files: paths as `open_project` gets them (`app/translationcraft/SKILL.md`).
pub fn read_guide(files: &[(String, String)]) -> Guide {
    let mut guide = Guide::default();
    for (path, text) in files {
        let parts: Vec<&str> = path.split('/').collect();
        let Some(at) = parts.iter().rposition(|p| *p == FOLDER) else { continue };
        match &parts[at + 1..] {
            [name] if name.eq_ignore_ascii_case(SKILL) => strip_front_matter(text).trim().clone_into(&mut guide.style),
            ["glossary", file] => {
                if let Some(lng) = file.strip_suffix(".tsv") {
                    guide.glossaries.insert(lng.to_lowercase(), read_glossary(text));
                }
            }
            _ => {}
        }
    }
    guide
}

/// Lowercase for matching, with the Turkish i's read as one letter, so `FREESPİN` matches `Freespin`.
fn fold(text: &str) -> String {
    text.chars()
        .flat_map(|c| match c {
            'İ' | 'I' | 'ı' => vec!['i'],
            c => c.to_lowercase().collect(),
        })
        .collect()
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Where `term` stands as whole words in `text`, both folded: byte ranges.
fn spans_of(text: &str, term: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find(term).map(|i| i + from) {
        let end = at + term.len();
        let before = text[..at].chars().next_back().is_none_or(|c| !is_word(c));
        let after = text[end..].chars().next().is_none_or(|c| !is_word(c));
        if before && after {
            out.push((at, end));
        }
        from = at + text[at..].chars().next().map_or(1, char::len_utf8);
    }
    out
}

impl Guide {
    pub fn is_empty(&self) -> bool {
        self.style.is_empty() && self.glossaries.values().all(Vec::is_empty)
    }

    /// The language's glossary: its own (`pt-br`), else its base language's (`pt`).
    pub fn glossary(&self, lng: &str) -> &[Term] {
        let lng = lng.to_lowercase();
        let base = lng.split(['-', '_']).next().unwrap_or_default();
        self.glossaries.get(&lng).or_else(|| self.glossaries.get(base)).map_or(&[], Vec::as_slice)
    }

    /// The terms `source` holds, longest first; a term inside a longer one found already doesn't count.
    pub fn terms_in(&self, lng: &str, source: &str) -> Vec<&Term> {
        let text = fold(source);
        let mut taken: Vec<(usize, usize)> = Vec::new();
        let mut out = Vec::new();
        for term in self.glossary(lng) {
            let free: Vec<(usize, usize)> =
                spans_of(&text, &fold(&term.source)).into_iter().filter(|(a, b)| !taken.iter().any(|(x, y)| a < y && x < b)).collect();
            if !free.is_empty() {
                taken.extend(free);
                out.push(term);
            }
        }
        out
    }

    /// The terms of `source` that `text` doesn't say the glossary's way.
    pub fn missed(&self, lng: &str, source: &str, text: &str) -> Vec<&Term> {
        let text = fold(text);
        self.terms_in(lng, source).into_iter().filter(|t| !t.targets.iter().any(|target| text.contains(&fold(target)))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guide() -> Guide {
        let files = [
            ("app/translationcraft/SKILL.md".to_string(), "---\nname: x\n---\n\nAddress the player formally.\n".to_string()),
            (
                "app/translationcraft/glossary/tr.tsv".to_string(),
                "# EN\tTR\nFree Spins\tFREESPİN|Freespin\tPP's word\nSpin\tSPİN\nBuy Bonus\tBONUS SATIN AL\n".to_string(),
            ),
            ("app/locales/tr/common.json".to_string(), "{}".to_string()),
        ];
        read_guide(&files)
    }

    #[test]
    fn the_style_and_glossary_are_read_from_the_folder() {
        let g = guide();
        assert_eq!(g.style, "Address the player formally.");
        assert_eq!(g.glossary("tr").iter().map(|t| t.source.as_str()).collect::<Vec<_>>(), ["Free Spins", "Buy Bonus", "Spin"]);
        assert_eq!(g.glossary("tr")[0].note.as_deref(), Some("PP's word"));
        assert_eq!(g.glossary("TR-tr").len(), 3);
        assert!(g.glossary("de").is_empty());
    }

    #[test]
    fn terms_are_whole_words_and_a_longer_one_hides_its_parts() {
        let g = guide();
        let names = |s: &str| g.terms_in("tr", s).iter().map(|t| t.source.clone()).collect::<Vec<_>>();
        assert_eq!(names("10 FREE SPINS won"), ["Free Spins"]);
        assert_eq!(names("Turbo Spin, then Free Spins"), ["Free Spins", "Spin"]);
        assert!(names("Spinner").is_empty());
    }

    #[test]
    fn a_translation_misses_what_it_doesnt_say_the_glossary_s_way() {
        let g = guide();
        assert!(g.missed("tr", "10 FREE SPINS", "10 Freespin kazandınız").is_empty());
        assert!(g.missed("tr", "10 FREE SPINS", "10 FREESPİN").is_empty());
        let missed = g.missed("tr", "Buy Bonus for Free Spins", "Ücretsiz dönüşler için BONUS SATIN AL");
        assert_eq!(missed.iter().map(|t| t.target()).collect::<Vec<_>>(), ["FREESPİN / Freespin"]);
    }
}
