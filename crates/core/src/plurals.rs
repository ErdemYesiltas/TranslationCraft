//! i18next's plurals (JSON v4): a key's forms are `<key>_<category>` (`_` being `pluralSeparator`), the
//! categories a language has being CLDR's, as `Intl.PluralRules` gives them: English `one other`,
//! Russian `one few many other`, Japanese `other`. Ordinals are `<key>_ordinal_<category>`. `_zero` is
//! i18next's own extra: used for 0 when present, in any language.
//!
//! And its context: `t('friend', { context: 'male' })` reads `friend_male`, with `count`
//! `friend_male_one`.

use fixed_decimal::Decimal;
use icu_locale_core::{Locale, locale};
use icu_plurals::{PluralCategory, PluralOperands, PluralRuleType, PluralRules};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    Zero,
    One,
    Two,
    Few,
    Many,
    Other,
}

pub const CATEGORIES: [Category; 6] = [Category::Zero, Category::One, Category::Two, Category::Few, Category::Many, Category::Other];

impl Category {
    pub fn name(self) -> &'static str {
        match self {
            Self::Zero => "zero",
            Self::One => "one",
            Self::Two => "two",
            Self::Few => "few",
            Self::Many => "many",
            Self::Other => "other",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        CATEGORIES.into_iter().find(|c| c.name() == s)
    }

    fn of(c: PluralCategory) -> Self {
        match c {
            PluralCategory::Zero => Self::Zero,
            PluralCategory::One => Self::One,
            PluralCategory::Two => Self::Two,
            PluralCategory::Few => Self::Few,
            PluralCategory::Many => Self::Many,
            PluralCategory::Other => Self::Other,
        }
    }
}

/// CLDR's languages whose cardinals are `other` alone. Any other language that ICU answers with
/// `other` alone is one it has no rules for, and `Intl.PluralRules` gives those the default locale's.
const OTHER_ONLY: &[&str] = &[
    "bm", "bo", "dz", "hnj", "id", "ig", "ii", "in", "ja", "jbo", "jv", "jw", "kde", "kea", "km", "ko", "lkt", "lo", "ms", "my", "nqo", "osa", "sah",
    "ses", "sg", "su", "th", "to", "tpi", "vi", "wo", "yo", "yue", "zh",
];

struct Rules {
    cardinal: PluralRules,
    ordinal: PluralRules,
}

fn rules_for(locale: &Locale) -> Option<Rules> {
    let cardinal = PluralRules::try_new(locale.into(), PluralRuleType::Cardinal.into()).ok()?;
    let ordinal = PluralRules::try_new(locale.into(), PluralRuleType::Ordinal.into()).ok()?;
    let only_other = cardinal.categories().all(|c| c == PluralCategory::Other);
    let lang = locale.id.language.as_str();
    (!only_other || OTHER_ONLY.contains(&lang)).then_some(Rules { cardinal, ordinal })
}

/// The rules `Intl.PluralRules(code)` would use, as i18next's `getRule` asks for them: `dev` is
/// English, `_` reads as `-`, an unknown language gets English's, and a code `Intl` refuses falls back
/// to its language part (or to `one`/`other` when it has none).
fn with_rules<T>(code: &str, f: impl FnOnce(Option<&Rules>) -> T) -> T {
    let cleaned = if code == "dev" { "en".to_string() } else { code.replace('_', "-") };
    let locale = match Locale::from_str(&cleaned) {
        Ok(l) => Some(l),
        Err(_) if code.contains(['-', '_']) => Locale::from_str(&crate::lang::language_part(code)).ok(),
        Err(_) => None,
    };
    let Some(locale) = locale else { return f(None) };
    thread_local! {
        static CACHE: RefCell<HashMap<String, Option<Rules>>> = RefCell::new(HashMap::new());
    }
    let key = locale.to_string();
    CACHE.with_borrow_mut(|c| f(c.entry(key).or_insert_with(|| rules_for(&locale).or_else(|| rules_for(&locale!("en")))).as_ref()))
}

/// The categories a language uses, in i18next's order (`zero one two few many other`).
pub fn categories_of(lng: &str, ordinal: bool) -> Vec<Category> {
    with_rules(lng, |r| match r {
        None => vec![Category::One, Category::Other],
        Some(r) => {
            let rule = if ordinal { &r.ordinal } else { &r.cardinal };
            let used: HashSet<Category> = rule.categories().map(Category::of).collect();
            CATEGORIES.into_iter().filter(|c| used.contains(c)).collect()
        }
    })
}

/// `Intl.PluralRules.select(count)`: a fraction counts with up to three digits, as `Intl` formats it.
fn operands(count: f64) -> Option<PluralOperands> {
    if !count.is_finite() {
        return None;
    }
    let abs = count.abs();
    let text = if abs.fract() == 0.0 && abs < 1e15 {
        format!("{abs:.0}")
    } else {
        let s = format!("{abs:.3}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    Decimal::try_from_str(&text).ok().map(|d| PluralOperands::from(&d))
}

/// The category `count` selects in a language.
pub fn select(lng: &str, count: f64, ordinal: bool) -> Category {
    with_rules(lng, |r| match (r, operands(count)) {
        (Some(r), Some(n)) => Category::of(if ordinal { r.ordinal.category_for(n) } else { r.cardinal.category_for(n) }),
        _ if count == 1.0 => Category::One,
        _ => Category::Other,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluralForm {
    pub base: String,
    pub ordinal: bool,
    pub category: Category,
}

/// The form a key is, read off its suffix (`items_one`, `place_ordinal_two`), or `None`.
pub fn plural_of(key: &str, sep: &str) -> Option<PluralForm> {
    let (head, cat) = key.rsplit_once(sep)?;
    let category = Category::parse(cat)?;
    let ordinal_suffix = format!("{sep}ordinal");
    let (base, ordinal) = match head.strip_suffix(&ordinal_suffix) {
        Some(b) if !b.is_empty() => (b, true),
        _ => (head, false),
    };
    (!base.is_empty()).then(|| PluralForm { base: base.to_string(), ordinal, category })
}

pub fn form_key(base: &str, ordinal: bool, category: Category, sep: &str) -> String {
    let ord = if ordinal { format!("{sep}ordinal") } else { String::new() };
    format!("{base}{ord}{sep}{}", category.name())
}

/// The source's plurals: each base (with whether it is ordinal), and the separator of their forms.
/// A count that picks `category` in the language, for the preview to start on.
pub fn sample_count(lng: &str, category: Category, ordinal: bool) -> f64 {
    if category == Category::Zero {
        return 0.0;
    }
    let samples = [1.0, 2.0, 3.0, 5.0, 0.0, 11.0, 21.0, 22.0, 25.0, 100.0, 101.0, 1_000_000.0];
    samples.into_iter().find(|n| select(lng, *n, ordinal) == category).unwrap_or(if categories_of(lng, ordinal).is_empty() { 1.0 } else { 2.0 })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plurals {
    pub sep: String,
    pub bases: HashSet<(String, bool)>,
}

impl Plurals {
    /// The source's plurals: a base whose every form the source language needs is there (`en`:
    /// `_one` and `_other`). A lone `reason_other` in an English source is a key like any other.
    pub fn of_source<'a>(source_keys: impl IntoIterator<Item = &'a str> + Clone, source_lng: &str, sep: &str) -> Self {
        let all: HashSet<&str> = source_keys.clone().into_iter().collect();
        let mut bases = HashSet::new();
        for key in source_keys {
            let Some(p) = plural_of(key, sep) else { continue };
            if p.category != Category::Other {
                continue;
            }
            let needs = categories_of(source_lng, p.ordinal);
            if needs.iter().filter(|c| **c != Category::Zero).all(|c| all.contains(form_key(&p.base, p.ordinal, *c, sep).as_str())) {
                bases.insert((p.base, p.ordinal));
            }
        }
        Self { sep: sep.to_string(), bases }
    }

    /// A key's plural form, when its base is one of the source's plurals.
    pub fn form(&self, key: &str) -> Option<PluralForm> {
        plural_of(key, &self.sep).filter(|p| self.bases.contains(&(p.base.clone(), p.ordinal)))
    }

    /// A language's keys, from the source's: a plural gets the forms the language needs (and `_zero`
    /// when the source has one); every other key as it is.
    pub fn keys_for(&self, source_keys: &[String], lng: &str, is_source: bool) -> Vec<String> {
        if is_source {
            return source_keys.to_vec();
        }
        let all: HashSet<&str> = source_keys.iter().map(String::as_str).collect();
        let mut out = Vec::new();
        let mut done = HashSet::new();
        for key in source_keys {
            let Some(p) = self.form(key) else {
                out.push(key.clone());
                continue;
            };
            if !done.insert((p.base.clone(), p.ordinal)) {
                continue;
            }
            let mut forms: Vec<Category> = categories_of(lng, p.ordinal).into_iter().filter(|c| *c != Category::Zero).collect();
            if all.contains(form_key(&p.base, p.ordinal, Category::Zero, &self.sep).as_str()) {
                forms.insert(0, Category::Zero);
            }
            out.extend(forms.into_iter().map(|c| form_key(&p.base, p.ordinal, c, &self.sep)));
        }
        out
    }

    /// The source key a language's key is translated from: itself, else the source's `_other`.
    pub fn source_key_for(&self, key: &str, source_has: impl Fn(&str) -> bool) -> String {
        if source_has(key) {
            return key.to_string();
        }
        match self.form(key) {
            Some(p) => form_key(&p.base, p.ordinal, Category::Other, &self.sep),
            None => key.to_string(),
        }
    }
}

/// The source's contexts: a source id is a context of another when that one is an id or a plural of
/// the source too, so `sign_in` beside no `sign` stays a key of its own. Each base id's contexts, in
/// the order met.
pub fn contexts_of(source_ids: &[String], plurals: &Plurals, sep: &str) -> Vec<(String, Vec<String>)> {
    let ids: HashSet<&str> = source_ids.iter().map(String::as_str).collect();
    let is_base = |id: &str| ids.contains(id) || plurals.bases.contains(&(id.to_string(), false));
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for id in source_ids {
        let own = plurals.form(id).map_or_else(|| id.clone(), |p| p.base);
        let mut search = own.len();
        while let Some(at) = own.get(..search).and_then(|s| s.rfind(sep)) {
            if at == 0 {
                break;
            }
            search = at;
            let base = &own[..at];
            if !base.contains(':') || base.ends_with(':') || !is_base(base) {
                continue;
            }
            let context = own[at + sep.len()..].to_string();
            match out.iter_mut().find(|(b, _)| b == base) {
                Some((_, list)) if !list.contains(&context) => list.push(context),
                Some(_) => {}
                None => out.push((base.to_string(), vec![context])),
            }
            break;
        }
    }
    out
}

/// The base and context an id is read through (`ns:friend_male_one` → `ns:friend`, `male`).
pub fn context_in(contexts: &[(String, Vec<String>)], plurals: &Plurals, id: &str, sep: &str) -> Option<(String, String)> {
    let own = plurals.form(id).map_or_else(|| id.to_string(), |p| p.base);
    contexts.iter().find_map(|(base, list)| {
        let context = own.strip_prefix(base.as_str())?.strip_prefix(sep)?;
        list.iter().any(|c| c == context).then(|| (base.clone(), context.to_string()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use Category::*;

    #[test]
    fn languages_have_their_own_categories() {
        assert_eq!(categories_of("en", false), [One, Other]);
        assert_eq!(categories_of("ru", false), [One, Few, Many, Other]);
        assert_eq!(categories_of("ar", false), [Zero, One, Two, Few, Many, Other]);
        assert_eq!(categories_of("ja", false), [Other]);
        assert_eq!(categories_of("en", true), [One, Two, Few, Other]);
        assert_eq!(categories_of("pt-BR", false), categories_of("pt", false));
        assert_eq!(categories_of("xx", false), [One, Other]);
        assert_eq!(categories_of("dev", true), [One, Two, Few, Other]);
    }

    #[test]
    fn counts_select_as_intl_does() {
        assert_eq!(select("en", 1.0, false), One);
        assert_eq!(select("en", 1.5, false), Other);
        assert_eq!(select("ru", 3.0, false), Few);
        assert_eq!(select("ru", 5.0, false), Many);
        assert_eq!(select("en", 2.0, true), Two);
        assert_eq!(select("en", 23.0, true), Few);
        assert_eq!(select("fr", 0.0, false), One);
    }

    #[test]
    fn keys_read_as_plural_forms() {
        assert_eq!(plural_of("items_one", "_"), Some(PluralForm { base: "items".into(), ordinal: false, category: One }));
        assert_eq!(plural_of("place_ordinal_two", "_"), Some(PluralForm { base: "place".into(), ordinal: true, category: Two }));
        assert_eq!(plural_of("_other", "_"), None);
        assert_eq!(plural_of("ordinal_one", "_"), Some(PluralForm { base: "ordinal".into(), ordinal: false, category: One }));
    }

    #[test]
    fn a_language_gets_its_own_forms_of_the_source_plurals() {
        let src: Vec<String> = ["ns:items_zero", "ns:items_one", "ns:items_other", "ns:reason_other", "ns:title"].map(String::from).to_vec();
        let p = Plurals::of_source(src.iter().map(String::as_str), "en", "_");
        assert!(p.form("ns:items_few").is_some());
        assert!(p.form("ns:reason_other").is_none());
        let ru = p.keys_for(&src, "ru", false);
        assert_eq!(ru, ["ns:items_zero", "ns:items_one", "ns:items_few", "ns:items_many", "ns:items_other", "ns:reason_other", "ns:title"]);
        assert_eq!(p.source_key_for("ns:items_few", |k| src.iter().any(|s| s == k)), "ns:items_other");
    }

    #[test]
    fn contexts_need_their_base() {
        let src: Vec<String> =
            ["ns:friend", "ns:friend_male", "ns:friend_female_one", "ns:friend_female_other", "ns:sign_in"].map(String::from).to_vec();
        let p = Plurals::of_source(src.iter().map(String::as_str), "en", "_");
        let c = contexts_of(&src, &p, "_");
        assert_eq!(c, [("ns:friend".to_string(), vec!["male".to_string(), "female".to_string()])]);
        assert_eq!(context_in(&c, &p, "ns:friend_female_one", "_"), Some(("ns:friend".into(), "female".into())));
        assert_eq!(context_in(&c, &p, "ns:sign_in", "_"), None);
    }
}
