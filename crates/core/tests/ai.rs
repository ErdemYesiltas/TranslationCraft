#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde_json::{Map, Value};
use std::cell::RefCell;
use translationcraft_core::ai::{AskError, Item, items_for, translate};
use translationcraft_core::checks::Kind;
use translationcraft_core::project::{View, open_project, view_of};

fn view() -> View {
    let files = [
        (
            "locales/en/common.json".to_string(),
            r#"{"hello":"Hello {{name}}","item_one":"{{count}} item","item_other":"{{count}} items","friend":"A friend","friend_male":"A boyfriend","friend_female":"A girlfriend","bold":"<b>Save</b> now","nest":"See $t(hello)"}"#.to_string(),
        ),
        ("locales/ru/common.json".to_string(), r#"{"hello":"Привет {{name}}"}"#.to_string()),
    ];
    let (project, _) = open_project(&files, "x");
    view_of(&project, None).unwrap()
}

/// The items of a prompt, read back from its JSON list.
fn items_in(prompt: &str) -> Vec<Map<String, Value>> {
    let list = &prompt[prompt.rfind("Items:\n").unwrap() + 7..];
    serde_json::from_str::<Vec<Map<String, Value>>>(list).unwrap()
}

fn ids(v: &View, lng: &str) -> Vec<String> {
    v.ids[lng].iter().filter(|id| v.text(lng, id).is_none()).cloned().collect()
}

#[test]
fn every_plural_form_the_language_needs_is_asked_for_with_a_count() {
    let v = view();
    let items = items_for(&v, "ru", &ids(&v, "ru"));
    let of = |id: &str| items.iter().find(|i| i.id == id).unwrap_or_else(|| panic!("no {id} in {items:?}"));
    for (form, n) in [("one", 1), ("few", 2), ("many", 5), ("other", 0)] {
        let item = of(&format!("common:item_{form}"));
        assert_eq!(item.source, if form == "one" { "{{count}} item" } else { "{{count}} items" });
        assert!(item.note.as_deref().unwrap().contains(&format!("\"{form}\"")), "{item:?}");
        if form != "other" {
            assert!(item.note.as_deref().unwrap().ends_with(&format!("like {n}")), "{item:?}");
        }
    }
    assert_eq!(of("common:friend_male").note.as_deref(), Some("context \"male\""));
    assert_eq!(of("common:bold").keep, ["<b>", "</b>"]);
    assert_eq!(of("common:nest").keep, ["$t(hello)"]);
    assert!(!items.iter().any(|i| i.id == "common:hello"));
}

#[test]
fn a_batch_is_answered_and_a_wrong_mark_is_asked_again_alone() {
    let v = view();
    let asked = RefCell::new(Vec::<usize>::new());
    let mut ask = |prompt: &str| -> Result<String, AskError> {
        let items = items_in(prompt);
        asked.borrow_mut().push(items.len());
        let mut reply = Map::new();
        for it in &items {
            let text = it["text"].as_str().unwrap();
            let lone = items.len() == 1;
            let t = match text {
                "A boyfriend" => "Парень".to_string(),
                "<b>Save</b> now" if !lone => "Сохранить сейчас".to_string(),
                "<b>Save</b> now" => "<b>Сохранить</b> сейчас".to_string(),
                other => format!(" {other} (ru)\n"),
            };
            reply.insert(it["n"].as_str().unwrap().to_string(), Value::String(t));
        }
        Ok(Value::Object(reply).to_string())
    };
    let want = vec!["common:friend_male".to_string(), "common:bold".to_string(), "common:item_few".to_string()];
    let mut seen = Vec::new();
    let out = translate(&v, "ru", &want, &mut ask, &|| false, &mut |done, total| seen.push((done, total)));
    assert_eq!(*asked.borrow(), [3, 1]);
    assert_eq!(seen, [(0, 3), (3, 3)]);
    let text = |id: &str| out.suggestions.iter().find(|s| s.id == id).map(|s| (s.text.as_str(), s.problems.is_empty()));
    assert_eq!(text("common:friend_male"), Some(("Парень", true)));
    assert_eq!(text("common:bold"), Some(("<b>Сохранить</b> сейчас", true)));
    assert_eq!(text("common:item_few"), Some(("{{count}} items (ru)", true)));
    assert!(out.failed.is_empty() && out.stopped.is_none());
}

#[test]
fn an_unreadable_reply_is_halved_and_a_lost_mark_is_flagged() {
    let v = view();
    let mut calls = 0;
    let mut ask = |prompt: &str| -> Result<String, AskError> {
        calls += 1;
        let items = items_in(prompt);
        if items.len() > 1 {
            return Err(AskError::Split);
        }
        let text = items[0]["text"].as_str().unwrap();
        Ok(if text.starts_with("See") { r#"{"1": "Смотри"}"#.into() } else { "no JSON here".into() })
    };
    let want = vec!["common:nest".to_string(), "common:friend_female".to_string()];
    let out = translate(&v, "ru", &want, &mut ask, &|| false, &mut |_, _| {});
    assert_eq!(calls, 3);
    assert_eq!(out.failed, ["common:friend_female"]);
    assert_eq!(out.suggestions.len(), 1);
    assert_eq!(out.suggestions[0].problems.iter().map(|p| p.kind).collect::<Vec<_>>(), [Kind::Marks]);
}

#[test]
fn a_refusal_stops_the_run_and_cancel_is_heard_between_batches() {
    let v = view();
    let all = ids(&v, "ru");
    let out = translate(&v, "ru", &all, &mut |_| Err(AskError::Stop("authentication failed".into())), &|| false, &mut |_, _| {});
    assert_eq!(out.stopped.as_deref(), Some("authentication failed"));
    assert!(out.suggestions.is_empty());
    let out = translate(&v, "ru", &all, &mut |_| panic!("asked after cancel"), &|| true, &mut |_, _| {});
    assert!(out.suggestions.is_empty() && out.stopped.is_none());
    let _: Option<Item> = None;
}
