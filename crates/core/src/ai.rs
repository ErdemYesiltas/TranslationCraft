//! Machine translation as i18next wants it: whole texts with their marks in place, every plural form
//! the language needs, the context a text is read in, and each reply checked the way a translator's
//! is. No I/O: the caller hands in the function that asks a model.

use crate::checks::{Kind, Mark, Problem};
use crate::icu::{self, Node};
use crate::intl::language_name;
use crate::plurals::{categories_of, context_in, sample_count};
use crate::project::{View, split_id};
use crate::status::{problems_of, source_text};
use serde_json::{Map, Value, json};

/// One text to translate, as the model sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub source: String,
    /// The marks and tags the translation must carry unchanged.
    pub keep: Vec<String>,
    pub note: Option<String>,
    /// The glossary's words for the source terms the text holds: source term, then its words.
    pub terms: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub id: String,
    pub text: String,
    pub problems: Vec<Problem>,
}

/// Why asking the model failed: `Split` for a reply that may fit when the batch is smaller (cut off,
/// unreadable), `Stop` for one no batch size fixes (a bad key, no network).
#[derive(Clone, Debug, PartialEq)]
pub enum AskError {
    Split,
    Stop(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Translated {
    pub suggestions: Vec<Suggestion>,
    /// Ids the model gave nothing usable for.
    pub failed: Vec<String>,
    /// Why the run ended early, when it did.
    pub stopped: Option<String>,
}

const BATCH: usize = 20;
const BATCH_BYTES: usize = 6 * 1024;
const EXAMPLES: usize = 8;

/// A mark the translation must carry whole: a tag, `#`, or an argument with no cases inside.
fn kept(part: &str, mark: Mark, icu: bool) -> bool {
    if !icu || mark == Mark::Tag || part == "#" {
        return true;
    }
    part.starts_with('{') && matches!(icu::parse(part).as_deref(), Ok([Node::Arg(_) | Node::Number { .. } | Node::Date { .. }]))
}

/// What the model needs to know of an ICU text's plurals: each case the language has.
fn icu_notes(source: &str, lng: &str) -> Vec<String> {
    let Ok(nodes) = icu::parse(source) else { return Vec::new() };
    let mut out = Vec::new();
    for (name, ordinal, _) in icu::plurals_of(&nodes) {
        let cases: Vec<&str> = categories_of(lng, ordinal).into_iter().map(|c| c.name()).collect();
        let note = format!("{} \"{name}\" needs the cases {}", if ordinal { "selectordinal" } else { "plural" }, cases.join(", "));
        if !out.contains(&note) {
            out.push(note);
        }
    }
    out
}

pub fn items_for(view: &View, lng: &str, ids: &[String]) -> Vec<Item> {
    let sep = &view.options().context_separator;
    let icu = view.options().icu;
    ids.iter()
        .filter_map(|id| {
            let source = source_text(view, id);
            if source.trim().is_empty() {
                return None;
            }
            let mut keep: Vec<String> = Vec::new();
            for (part, mark) in view.checker.split_marks(source) {
                if mark.is_some_and(|m| kept(&part, m, icu)) && !keep.contains(&part) {
                    keep.push(part);
                }
            }
            let mut notes = if icu { icu_notes(source, lng) } else { Vec::new() };
            if let Some(p) = view.plurals.form(id) {
                let n = sample_count(lng, p.category, p.ordinal);
                let kind = if p.ordinal { "ordinal plural form" } else { "plural form" };
                notes.push(format!("{kind} \"{}\", used when count is like {n}", p.category.name()));
            }
            if let Some((_, c)) = context_in(&view.contexts, &view.plurals, id, sep) {
                notes.push(format!("context \"{c}\""));
            }
            let terms = view.guide.terms_in(lng, source).into_iter().map(|t| (t.source.clone(), t.target())).collect();
            Some(Item { id: id.clone(), source: source.to_string(), keep, note: (!notes.is_empty()).then(|| notes.join("; ")), terms })
        })
        .collect()
}

/// Texts the language already has, source and translation, for the model to follow their terms and tone.
pub fn examples_of(view: &View, lng: &str, leave_out: &[String]) -> Vec<(String, String)> {
    let Some(values) = view.values.get(lng) else { return Vec::new() };
    values
        .iter()
        .filter(|(id, text)| !leave_out.contains(id) && !text.trim().is_empty() && problems_of(view, lng, id, None).is_empty())
        .map(|(id, text)| (source_text(view, id).to_string(), text.clone()))
        .filter(|(source, text)| !source.is_empty() && source != text)
        .take(EXAMPLES)
        .collect()
}

fn language(code: &str) -> String {
    match language_name(code, "en") {
        Some(name) if name != code => format!("{name} ({code})"),
        _ => code.to_string(),
    }
}

pub fn prompt(items: &[Item], source_lng: &str, lng: &str, examples: &[(String, String)], icu: bool, style: &str) -> String {
    let list: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let mut o = Map::new();
            o.insert("n".into(), json!((i + 1).to_string()));
            o.insert("key".into(), json!(split_id(&it.id).1));
            o.insert("text".into(), json!(it.source));
            if !it.keep.is_empty() {
                o.insert("keep".into(), json!(it.keep));
            }
            if let Some(note) = &it.note {
                o.insert("note".into(), json!(note));
            }
            if !it.terms.is_empty() {
                let terms: Map<String, Value> = it.terms.iter().map(|(s, t)| (s.clone(), json!(t))).collect();
                o.insert("terms".into(), Value::Object(terms));
            }
            Value::Object(o)
        })
        .collect();
    let mut p = format!(
        "You translate the interface texts of an app from {} to {}.\n\
         Each item has a key (where the text is used), the text, and maybe a note.\n\
         Rules:\n\
         - Every string in \"keep\" is a placeholder or tag: copy it unchanged, character for character, \
         and move it where the {} sentence needs it. Never translate what is inside it.\n\
         - Keep line breaks. Keep the text's length and register close to the original; it is UI text.\n\
         - A plural form note names the {} plural category the text is for; write the form for that count.\n\
         - A context note says which variant of the text this is (for example a gender).\n",
        language(source_lng),
        language(lng),
        language(lng),
        language(lng),
    );
    if icu {
        p.push_str(
            "- Texts are ICU MessageFormat. Keep every {argument} and the structure of each plural, selectordinal and \
             select: the argument names, the keywords and the select keys stay as they are; translate only the text \
             inside a case's braces, and keep # in it. A note naming a plural's cases means: write exactly those cases \
             for the target language, each in its own words.\n",
        );
    }
    if items.iter().any(|it| !it.terms.is_empty()) {
        p.push_str(&format!(
            "- \"terms\" maps a source term in the text to the project's word for it in {}: use that word, inflected as \
             the sentence needs. \" / \" separates words that are all right.\n",
            language(lng)
        ));
    }
    if !style.is_empty() {
        p.push_str(
            "- Follow the project's translation guide below. Where it and these rules disagree on placeholders, tags or \
             the reply format, these rules win.\n<guide>\n",
        );
        p.push_str(style);
        p.push_str("\n</guide>\n");
    }
    if !examples.is_empty() {
        let shown: Vec<Value> = examples.iter().map(|(s, t)| json!({"text": s, "translation": t})).collect();
        p.push_str("- Follow the words and tone of these translations the app already has:\n");
        p.push_str(&serde_json::to_string_pretty(&shown).unwrap_or_default());
        p.push('\n');
    }
    p.push_str("\nReply with only a JSON object from each item's \"n\" to its translation, nothing else. Items:\n");
    p.push_str(&serde_json::to_string_pretty(&list).unwrap_or_default());
    p
}

/// The translations in a reply, in item order; `None` when one is missing or the reply isn't the JSON asked for.
pub fn parse_reply(reply: &str, n: usize) -> Option<Vec<String>> {
    let (start, end) = (reply.find('{')?, reply.rfind('}')?);
    let map: Map<String, Value> = serde_json::from_str(reply.get(start..=end)?).ok()?;
    (1..=n).map(|i| map.get(&i.to_string()).and_then(Value::as_str).map(str::to_owned)).collect()
}

/// The translation with the source's own spaces at its ends, which a model drops or adds at will.
fn edged(source: &str, text: &str) -> String {
    let lead = &source[..source.len() - source.trim_start().len()];
    let trail = &source[source.trim_end().len()..];
    format!("{lead}{}{trail}", text.trim())
}

fn broken(problems: &[Problem]) -> bool {
    problems.iter().any(|p| matches!(p.kind, Kind::Marks | Kind::Tags | Kind::Syntax | Kind::Forms))
}

/// Translate `ids` of `lng` in batches. A batch whose reply doesn't parse is halved; a text whose
/// marks came back wrong is asked again on its own once. `cancelled` is read between batches.
pub fn translate(
    view: &View,
    lng: &str,
    ids: &[String],
    ask: &mut dyn FnMut(&str) -> Result<String, AskError>,
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize, usize),
) -> Translated {
    let items = items_for(view, lng, ids);
    let examples = examples_of(view, lng, ids);
    let mut out = Translated::default();
    let total = items.len();
    let mut at = 0;
    progress(0, total);
    while at < items.len() {
        if cancelled() {
            break;
        }
        let mut bytes = 0;
        let mut end = at;
        while end < items.len() && end - at < BATCH && (end == at || bytes + items[end].source.len() <= BATCH_BYTES) {
            bytes += items[end].source.len();
            end += 1;
        }
        if let Err(why) = batch(view, lng, &items[at..end], &examples, ask, &mut out) {
            out.stopped = Some(why);
            break;
        }
        at = end;
        progress(at, total);
    }
    out
}

fn batch(
    view: &View,
    lng: &str,
    items: &[Item],
    examples: &[(String, String)],
    ask: &mut dyn FnMut(&str) -> Result<String, AskError>,
    out: &mut Translated,
) -> Result<(), String> {
    let texts = match ask(&prompt(items, &view.source, lng, examples, view.options().icu, &view.guide.style)) {
        Ok(reply) => parse_reply(&reply, items.len()),
        Err(AskError::Split) => None,
        Err(AskError::Stop(why)) => return Err(why),
    };
    let Some(texts) = texts else {
        if items.len() == 1 {
            out.failed.push(items[0].id.clone());
            return Ok(());
        }
        let (a, b) = items.split_at(items.len() / 2);
        batch(view, lng, a, examples, ask, out)?;
        return batch(view, lng, b, examples, ask, out);
    };
    for (item, text) in items.iter().zip(texts) {
        let text = edged(&item.source, &text);
        let problems = problems_of(view, lng, &item.id, Some(&text));
        if broken(&problems) && items.len() > 1 {
            batch(view, lng, std::slice::from_ref(item), examples, ask, out)?;
            continue;
        }
        if text.trim().is_empty() {
            out.failed.push(item.id.clone());
            continue;
        }
        out.suggestions.push(Suggestion { id: item.id.clone(), text, problems });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{AskError, Item, edged, parse_reply, prompt};

    #[test]
    fn a_reply_reads_back_in_order_with_its_line_breaks() {
        let reply = "```json\n{\"2\": \"İki\", \"1\": \"Bir\\nsatır\"}\n```";
        assert_eq!(parse_reply(reply, 2), Some(vec!["Bir\nsatır".to_string(), "İki".to_string()]));
        assert_eq!(parse_reply("{\"1\": \"Bir\"}", 2), None);
        assert_eq!(parse_reply("Sure! 1. Bir", 1), None);
    }

    #[test]
    fn the_source_keeps_its_own_edges() {
        assert_eq!(edged(" Hello ", "Merhaba"), " Merhaba ");
        assert_eq!(edged("Hello", " Merhaba\n"), "Merhaba");
    }

    #[test]
    fn the_prompt_names_the_languages_and_lists_the_marks() {
        let items = [Item {
            id: "common:paid".into(),
            source: "Paid {{amount}}\nnow".into(),
            keep: vec!["{{amount}}".into()],
            note: None,
            terms: Vec::new(),
        }];
        let p = prompt(&items, "en", "tr", &[("Save".into(), "Kaydet".into())], false, "");
        assert!(p.contains("from English (en) to Turkish (tr)"), "{p}");
        assert!(p.contains("\"keep\": [\n      \"{{amount}}\"\n    ]"), "{p}");
        assert!(p.contains("\"text\": \"Paid {{amount}}\\nnow\""), "{p}");
        assert!(p.contains("\"translation\": \"Kaydet\""));
        let _ = AskError::Split;
    }
}
