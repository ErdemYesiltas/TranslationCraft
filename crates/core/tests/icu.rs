#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use translationcraft_core::ai::items_for;
use translationcraft_core::checks::Kind;
use translationcraft_core::project::{View, add_key, open_project, view_of};
use translationcraft_core::status::{Status, problems_of, status_of};

const EN: &str = r#"{
  "item_one": "{{count}} item", "item_other": "{{count}} items",
  "cats": "{count, plural, one {# cat} other {# cats}}",
  "hi": "Hi <b>{name}</b>, you have {n, number, percent} left",
  "who": "{g, select, male {He} female {She} other {They}} left",
  "broken": "{name"
}"#;

fn view(icu: bool, ru: &str) -> View {
    let mut files = vec![("locales/en/common.json".to_string(), EN.to_string()), ("locales/ru/common.json".to_string(), ru.to_string())];
    if icu {
        files.push(("translationcraft.json".to_string(), r#"{"source": "en", "i18next": {"icu": true}}"#.to_string()));
    }
    let (project, _) = open_project(&files, "x");
    assert_eq!(project.options.icu, icu);
    view_of(&project, None).unwrap()
}

fn kinds(v: &View, lng: &str, id: &str) -> Vec<Kind> {
    problems_of(v, lng, id, None).iter().map(|p| p.kind).collect()
}

#[test]
fn icu_keys_are_only_keys() {
    let plain = view(false, "{}");
    assert!(plain.ids["ru"].contains(&"common:item_few".to_string()));
    let icu = view(true, "{}");
    assert!(!icu.ids["ru"].iter().any(|id| id.ends_with("_few") || id.ends_with("_many")), "{:?}", icu.ids["ru"]);
    assert!(icu.ids["ru"].contains(&"common:item_one".to_string()));
    assert!(icu.plurals.form("common:item_one").is_none());
}

#[test]
fn a_translation_keeps_the_arguments_parses_and_has_the_language_s_cases() {
    let v = view(
        true,
        r#"{
          "cats": "{count, plural, one {# кот} other {# кота}}",
          "hi": "Привет <b>{nom}</b>, осталось {n, number, percent}",
          "who": "{g, select, male {Он} other {Они}} ушёл",
          "item_one": "{count} предмет {"
        }"#,
    );
    let cats = problems_of(&v, "ru", "common:cats", None);
    assert_eq!(cats.iter().map(|p| p.kind).collect::<Vec<_>>(), [Kind::Forms]);
    assert_eq!(cats[0].found.as_deref(), Some("count: few, many"));
    let hi = problems_of(&v, "ru", "common:hi", None);
    assert_eq!(hi[0].kind, Kind::Marks);
    assert_eq!(hi[0].found.as_deref(), Some("{n, number, percent} {nom}"));
    assert_eq!(kinds(&v, "ru", "common:who"), [Kind::Marks]);
    let item = problems_of(&v, "ru", "common:item_one", None);
    assert_eq!((item[0].kind, item[0].found.as_deref()), (Kind::Syntax, Some("EXPECT_ARGUMENT_CLOSING_BRACE")));
    assert_eq!(kinds(&v, "en", "common:broken"), [Kind::Syntax]);
    assert!(kinds(&v, "en", "common:cats").is_empty());

    let good = "{count, plural, one {# кот} few {# кота} many {# котов} other {# кота}}";
    assert!(problems_of(&v, "ru", "common:cats", Some(good)).is_empty());
    assert_eq!(status_of(&v, "ru", "common:cats", Some(good)), Status::Ok);
}

#[test]
fn the_model_keeps_whole_arguments_and_is_told_the_cases() {
    let v = view(true, "{}");
    let ids: Vec<String> = ["common:cats", "common:hi", "common:who"].map(String::from).to_vec();
    let items = items_for(&v, "ru", &ids);
    let of = |id: &str| items.iter().find(|i| i.id == id).unwrap();
    assert_eq!(of("common:cats").keep, ["#"]);
    assert_eq!(of("common:cats").note.as_deref(), Some(r#"plural "count" needs the cases one, few, many, other"#));
    assert_eq!(of("common:hi").keep, ["<b>", "{name}", "</b>", "{n, number, percent}"]);
    assert!(of("common:who").keep.is_empty());
    assert_eq!(of("common:who").note, None);
}

#[test]
fn a_new_plural_key_is_one_icu_plural() {
    let files = [
        ("locales/en/common.json".to_string(), "{}".to_string()),
        ("translationcraft.json".to_string(), r#"{"i18next": {"icu": true}}"#.to_string()),
    ];
    let (project, _) = open_project(&files, "x");
    let project = add_key(&project, "common", "apples", "# apples", true).unwrap();
    let v = view_of(&project, None).unwrap();
    assert_eq!(v.ids["en"], ["common:apples"]);
    assert_eq!(v.text("en", "common:apples"), Some("{count, plural, one {# apples} other {# apples}}"));
}
