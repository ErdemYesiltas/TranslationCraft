use super::{AppCommand, State, fire, open, shell};
use craft::egui::{Event, Vec2};
use craft::ui::testing::Fixture;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

fn project(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("translationcraft-screen-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (lng, text) in [
        ("en", r#"{"hello":"Hello {{name}}","bye":"Bye","paid":"Paid {{amount, currency(EUR)}}"}"#),
        ("tr", r#"{"hello":"Merhaba","paid":"Ödenen {{amount, currency(EUR)}}"}"#),
    ] {
        let folder = dir.join("locales").join(lng);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("common.json"), text).unwrap();
    }
    dir
}

fn app(name: &str) -> (Fixture, Rc<RefCell<State>>) {
    let state = Rc::new(RefCell::new(State::default()));
    open(&mut state.borrow_mut(), project(name));
    assert!(state.borrow().doc.is_some());
    let shown = Rc::clone(&state);
    let mut fixture = Fixture::new(move |ui| shell(ui, &mut shown.borrow_mut()));
    fixture.window(Vec2::new(1360.0, 860.0)).settle();
    (fixture, state)
}

fn shows(fixture: &Fixture, text: &str) -> bool {
    fixture.texts().iter().any(|t| t.text == text)
}

fn text_of(state: &Rc<RefCell<State>>, lng: &str, id: &str) -> Option<String> {
    state.borrow().doc.as_ref().and_then(|d| d.view().text(lng, id).map(str::to_owned))
}

#[test]
fn a_picked_key_shows_its_problems_in_words() {
    let (mut f, state) = app("problems");
    let row = f.by_label("hello").expect("the hello row");
    f.click(&row).settle();
    assert_eq!(state.borrow().keys.lead.as_deref(), Some("common:hello"));
    assert!(shows(&f, "Variables none; the source has {{name}}."), "{:?}", f.texts().iter().map(|t| &t.text).collect::<Vec<_>>());
}

#[test]
fn typing_a_translation_edits_the_project() {
    let (mut f, state) = app("typing");
    let row = f.by_label("bye").expect("the bye row");
    f.click(&row).settle();
    let field = f.by_label("Translation").expect("the translation field");
    f.click(&field).frame(vec![Event::Text("Hoşça kal".into())]).settle();
    assert_eq!(text_of(&state, "tr", "common:bye").as_deref(), Some("Hoşça kal"));
    assert!(state.borrow().doc.as_ref().is_some_and(|d| !d.unsaved().is_empty()));
}

#[test]
fn a_new_key_lands_in_the_source_and_is_picked() {
    let (mut f, state) = app("new-key");
    fire(&mut state.borrow_mut(), AppCommand::AddKey);
    f.settle();
    let key = f.by_label("Key").expect("the key field");
    f.click(&key).frame(vec![Event::Text("greeting".into())]).settle();
    let text = f.by_label("Text in the source language").expect("the text field");
    f.click(&text).frame(vec![Event::Text("Hi".into())]).settle();
    let add = f.by_label("Add").expect("the add button");
    f.click(&add).settle();
    assert_eq!(text_of(&state, "en", "common:greeting").as_deref(), Some("Hi"));
    assert_eq!(state.borrow().keys.lead.as_deref(), Some("common:greeting"));
    assert!(state.borrow().new_key.is_none());
}

#[test]
fn a_taken_key_is_refused() {
    let (mut f, state) = app("taken");
    fire(&mut state.borrow_mut(), AppCommand::AddKey);
    f.settle();
    let key = f.by_label("Key").expect("the key field");
    f.click(&key).frame(vec![Event::Text("hello".into())]).settle();
    let add = f.by_label("Add").expect("the add button");
    f.click(&add).settle();
    assert!(shows(&f, "This key already exists."));
    assert_eq!(text_of(&state, "en", "common:hello").as_deref(), Some("Hello {{name}}"));
}

#[test]
fn a_language_is_added_and_a_bad_code_refused() {
    let (mut f, state) = app("language");
    let field = f.by_label("Add language").expect("the language field");
    f.click(&field).frame(vec![Event::Text("zz-??".into())]).settle();
    let add = f.by_label("Add").expect("the add button");
    f.click(&add).settle();
    assert!(shows(&f, "Not a language code."));

    state.borrow_mut().new_language = "de".into();
    f.settle();
    let add = f.by_label("Add").expect("the add button");
    f.click(&add).settle();
    let s = state.borrow();
    assert!(s.doc.as_ref().is_some_and(|d| d.view().languages.iter().any(|l| l == "de")));
    assert_eq!(s.language, "de");
}

#[test]
fn the_picked_language_can_become_the_source() {
    let (mut f, state) = app("source");
    assert_eq!(state.borrow().language, "tr");
    let button = f.by_label("Make source language").expect("the source button");
    f.click(&button).settle();
    assert_eq!(state.borrow().doc.as_ref().map(|d| d.view().source.clone()).as_deref(), Some("tr"));
}

#[test]
fn the_preview_formats_a_sample_and_then_the_typed_value() {
    let (mut f, _) = app("preview");
    let row = f.by_label("paid").expect("the paid row");
    f.click(&row).settle();
    assert!(shows(&f, "Ödenen €1.234,50"), "{:?}", f.texts().iter().map(|t| &t.text).collect::<Vec<_>>());
    let amount = f.by_label("amount").expect("the amount box");
    f.click(&amount).frame(vec![Event::Text("9.5".into())]).settle();
    assert!(shows(&f, "Ödenen €9,50"));
}
