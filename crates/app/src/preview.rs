//! What the preview renders a key with: a value per interpolation (a sample where its box is
//! empty, shaped as its format wants), the count of a plural and the context.

use serde_json::{Map, Value};
use std::collections::BTreeMap;
use translationcraft_core::engine::{Engine, Opts};
use translationcraft_core::intl::{noon_of, to_number};
use translationcraft_core::plurals::{Category, PluralForm, categories_of, context_in, select};
use translationcraft_core::project::{View, split_id};
use translationcraft_core::status::source_text;

/// The boxes under the preview, for one key in one language.
#[derive(Default)]
pub struct Inputs {
    pub lng: String,
    pub id: String,
    pub values: BTreeMap<String, String>,
    pub count: String,
    pub context: String,
}

pub struct Var {
    pub name: String,
    pub format: Option<String>,
}

/// What the preview of a key reads: the key i18next is asked for, the variables it fills, its plural
/// and the contexts it can take.
pub struct Plan {
    pub ns: String,
    pub key: String,
    pub vars: Vec<Var>,
    pub plural: Option<PluralForm>,
    pub contexts: Vec<String>,
    own_context: Option<String>,
    nested: Vec<String>,
}

pub fn plan_of(view: &View, id: &str) -> Plan {
    let options = view.options();
    let plural = view.plurals.form(id);
    let own = context_in(&view.contexts, &view.plurals, id, &options.context_separator);
    let read = own.as_ref().map(|(base, _)| base.clone()).or_else(|| plural.as_ref().map(|p| p.base.clone())).unwrap_or_else(|| id.to_string());
    let contexts = view.contexts.iter().find(|(base, _)| *base == read).map(|(_, list)| list.clone()).unwrap_or_default();
    let source = source_text(view, id);
    let checker = &view.checker;
    let formats = checker.formats_of(source);
    let vars = checker
        .variables_of(source)
        .into_iter()
        .filter(|n| *n != "count" || plural.is_none())
        .map(|n| Var { name: n.to_string(), format: formats.iter().find(|(v, _)| v == n).map(|(_, f)| f.clone()) })
        .collect();
    let nesting = &options.interpolation.nesting_prefix;
    let in_nestings = checker.marks_of(source).into_iter().filter(|m| m.starts_with(nesting.as_str())).collect::<Vec<_>>().join(" ");
    let nested = checker.variables_of(&in_nestings).into_iter().map(str::to_owned).collect();
    let (ns, key) = split_id(&read);
    Plan { ns: ns.to_string(), key: key.to_string(), vars, plural, contexts, own_context: own.map(|(_, c)| c), nested }
}

/// The boxes a key starts with: empty values, a count that picks its own plural form, its own context.
pub fn inputs_for(plan: &Plan, lng: &str, id: &str) -> Inputs {
    let count = plan.plural.as_ref().map_or(1.0, |p| sample_count(lng, p.category, p.ordinal));
    Inputs {
        lng: lng.into(),
        id: id.into(),
        values: BTreeMap::new(),
        count: count.to_string(),
        context: plan.own_context.clone().unwrap_or_default(),
    }
}

/// A count that picks `category` in the language, for the preview to start on.
pub fn sample_count(lng: &str, category: Category, ordinal: bool) -> f64 {
    if category == Category::Zero {
        return 0.0;
    }
    let samples = [1.0, 2.0, 3.0, 5.0, 0.0, 11.0, 21.0, 22.0, 25.0, 100.0, 101.0, 1_000_000.0];
    samples.into_iter().find(|n| select(lng, *n, ordinal) == category).unwrap_or(if categories_of(lng, ordinal).is_empty() { 1.0 } else { 2.0 })
}

const NUMBERS: [&str; 3] = ["number", "currency", "relativetime"];

/// A box's value as the format wants it: a number, a date, a list; a sample when it is empty.
fn value_of(format: Option<&str>, raw: &str, name: &str, now: f64) -> Value {
    let empty = raw.trim().is_empty();
    match format {
        Some(f) if NUMBERS.contains(&f) => {
            if empty {
                (if f == "relativetime" { 3.0 } else { 1234.5 }).into()
            } else {
                number(to_number(&Value::String(raw.into())))
            }
        }
        Some("datetime") => {
            if empty {
                number(now)
            } else {
                noon_of(raw).map_or_else(|| Value::String(raw.into()), number)
            }
        }
        Some("list") if empty => ["A", "B", "C"].into_iter().map(Value::from).collect(),
        Some("list") => raw.split(',').map(str::trim).filter(|x| !x.is_empty()).map(Value::from).collect(),
        _ if empty => Value::String(format!("{{{name}}}")),
        _ => Value::String(raw.into()),
    }
}

fn number(n: f64) -> Value {
    serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number)
}

/// `user.name` set as `{ user: { name } }`, the way i18next reads an interpolation by the key separator.
fn set_path(into: &mut Opts, path: &str, value: Value, sep: &str) {
    let mut parts: Vec<&str> = path.split(sep).collect();
    let last = parts.pop().unwrap_or(path);
    let mut at = into;
    for part in parts {
        let next = at.entry(part).or_insert_with(|| Value::Object(Map::new()));
        if !next.is_object() {
            *next = Value::Object(Map::new());
        }
        let Value::Object(map) = next else { return };
        at = map;
    }
    at.insert(last.into(), value);
}

pub fn render(view: &View, engine: &Engine, plan: &Plan, inputs: &Inputs, now: f64) -> String {
    let sep = view.options().key_separator.clone().unwrap_or_else(|| ".".into());
    let mut options = Opts::new();
    for v in &plan.vars {
        let raw = inputs.values.get(&v.name).map_or("", String::as_str);
        let value = if plan.nested.contains(&v.name) && raw.is_empty() { 2.into() } else { value_of(v.format.as_deref(), raw, &v.name, now) };
        set_path(&mut options, &v.name, value, &sep);
    }
    if let Some(p) = &plan.plural {
        options.insert("count".into(), number(to_number(&Value::String(inputs.count.clone()))));
        if p.ordinal {
            options.insert("ordinal".into(), true.into());
        }
    }
    if !inputs.context.is_empty() {
        options.insert("context".into(), inputs.context.clone().into());
    }
    engine.render(&inputs.lng, &plan.ns, &plan.key, &options)
}

#[cfg(test)]
mod tests {
    use super::{inputs_for, plan_of, render};
    use translationcraft_core::intl::Intl;
    use translationcraft_core::project::{engine_of, open_project, view_of};

    #[test]
    fn empty_boxes_render_samples_in_the_language() {
        let files = [
            ("locales/en/common.json".to_string(), r#"{"paid":"Paid {{amount, currency(EUR)}} to {{user.name}} on {{when, datetime}}","item_one":"{{count}} item","item_other":"{{count}} items"}"#.to_string()),
            ("locales/de/common.json".to_string(), r#"{"paid":"{{amount, currency(EUR)}} an {{user.name}} am {{when, datetime}}"}"#.to_string()),
        ];
        let (project, _) = open_project(&files, "x");
        let view = view_of(&project, None).unwrap();
        let engine = engine_of(&project).with_formats(Box::new(Intl));
        let plan = plan_of(&view, "common:paid");
        assert_eq!(
            plan.vars.iter().map(|v| (v.name.as_str(), v.format.as_deref())).collect::<Vec<_>>(),
            [("amount", Some("currency")), ("user.name", None), ("when", Some("datetime"))]
        );
        let mut inputs = inputs_for(&plan, "de", "common:paid");
        assert_eq!(render(&view, &engine, &plan, &inputs, 1_767_355_200_000.0), "1.234,50\u{a0}€ an {user.name} am 02.01.2026");
        inputs.values.insert("amount".into(), "9.5".into());
        inputs.values.insert("user.name".into(), "Ada".into());
        inputs.values.insert("when".into(), "2026-03-04".into());
        assert_eq!(render(&view, &engine, &plan, &inputs, 0.0), "9,50\u{a0}€ an Ada am 04.03.2026");

        let plan = plan_of(&view, "common:item_one");
        let inputs = inputs_for(&plan, "en", "common:item_one");
        assert_eq!(inputs.count, "1");
        assert_eq!(render(&view, &engine, &plan, &inputs, 0.0), "1 item");
    }
}
