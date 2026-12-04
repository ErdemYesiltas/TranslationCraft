use super::ai::testing::{Memory, echo};
use super::{AppCommand, State, fire, open, shell};
use craft::egui::{Event, Vec2};
use craft::ui::testing::Fixture;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn folder(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("translationcraft-screen-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (lng, text) in files {
        let folder = dir.join("locales").join(lng);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("common.json"), text).unwrap();
    }
    dir
}

fn project(name: &str) -> PathBuf {
    folder(
        name,
        &[
            ("en", r#"{"hello":"Hello {{name}}","bye":"Bye","paid":"Paid {{amount, currency(EUR)}}"}"#),
            ("tr", r#"{"hello":"Merhaba","paid":"Ödenen {{amount, currency(EUR)}}"}"#),
        ],
    )
}

fn app(name: &str) -> (Fixture, Rc<RefCell<State>>) {
    app_at(project(name))
}

fn app_at(dir: PathBuf) -> (Fixture, Rc<RefCell<State>>) {
    let state = Rc::new(RefCell::new(State::default()));
    state.borrow_mut().ai.keys = Arc::new(Memory::default());
    state.borrow_mut().ai.connect = echo();
    open(&mut state.borrow_mut(), dir);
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

#[test]
fn the_preview_reads_tags_as_styles() {
    let dir = folder("tags", &[("en", r#"{"rtp":"{b}RTP{/b} is <i>{{v}}</i>"}"#), ("tr", r#"{"rtp":"{b}RTP{/b} değeri <i>{{v}}</i>"}"#)]);
    let (mut f, _) = app_at(dir);
    let row = f.by_label("rtp").expect("the rtp row");
    f.click(&row).settle();
    assert!(shows(&f, "RTP değeri {v}"), "{:?}", f.texts().iter().map(|t| &t.text).collect::<Vec<_>>());
}

#[test]
fn a_text_off_the_glossary_says_which_word_to_use() {
    let dir = folder("glossary", &[("en", r#"{"won":"You won FREE SPINS"}"#), ("tr", r#"{"won":"ÜCRETSİZ DÖNÜŞ kazandınız"}"#)]);
    std::fs::create_dir_all(dir.join("translationcraft/glossary")).unwrap();
    std::fs::write(dir.join("translationcraft/glossary/tr.tsv"), "Free Spins\tFREESPİN\n").unwrap();
    let (mut f, state) = app_at(dir);
    assert_eq!(state.borrow().doc.as_ref().map(|d| d.project().guide.glossary("tr").len()), Some(1));
    assert!(shows(&f, "1 glossary term for this language"), "{:?}", f.texts().iter().map(|t| &t.text).collect::<Vec<_>>());
    let row = f.by_label("won").expect("the won row");
    f.click(&row).settle();
    assert!(shows(&f, "Not in the glossary's words: Free Spins → FREESPİN."), "{:?}", f.texts().iter().map(|t| &t.text).collect::<Vec<_>>());
}

#[test]
fn a_picked_guide_stands_until_it_is_removed() {
    let dir = folder("picked", &[("en", r#"{"won":"You won FREE SPINS"}"#), ("tr", r#"{"won":"FREESPİN kazandınız"}"#)]);
    std::fs::create_dir_all(dir.join("translationcraft/glossary")).unwrap();
    std::fs::write(dir.join("translationcraft/glossary/tr.tsv"), "Free Spins\tFREESPİN\n").unwrap();
    let house = dir.join("house");
    std::fs::create_dir_all(house.join("glossary")).unwrap();
    std::fs::write(house.join("style.md"), "Be brief.").unwrap();
    std::fs::write(house.join("glossary/tr.tsv"), "Free Spins\tBEDAVA DÖNÜŞ\nWon\tKAZANDINIZ\n").unwrap();
    let (mut f, state) = app_at(dir.clone());
    assert!(shows(&f, "Found") && shows(&f, "SKILL.md"), "{:?}", f.texts().iter().map(|t| &t.text).collect::<Vec<_>>());
    assert!(f.by_label("Remove").is_none());

    super::use_guide(&mut state.borrow_mut(), Some(house.join("style.md")));
    f.settle();
    assert!(shows(&f, "Picked") && shows(&f, "style.md") && shows(&f, "2 glossary terms for this language"));
    assert_eq!(state.borrow().guides.get(&dir.to_string_lossy().into_owned()), Some(&house.join("style.md")));
    let row = f.by_label("won").expect("the won row");
    f.click(&row).settle();
    assert!(shows(&f, "Not in the glossary's words: Free Spins → BEDAVA DÖNÜŞ."), "{:?}", f.texts().iter().map(|t| &t.text).collect::<Vec<_>>());

    let remove = f.by_label("Remove").expect("a Remove button");
    f.click(&remove).settle();
    assert!(shows(&f, "Found") && state.borrow().guides.is_empty());
    assert_eq!(state.borrow().doc.as_ref().map(|d| d.project().guide.style.clone()), Some(String::new()));
}

/// Settles until the AI job is done: it runs on a thread of its own.
fn until_done(fixture: &mut Fixture, state: &Rc<RefCell<State>>) {
    let start = Instant::now();
    while state.borrow().ai.job.is_some() || state.borrow().ai.testing.is_some() {
        assert!(start.elapsed() < Duration::from_secs(10), "the AI job never finished");
        std::thread::sleep(Duration::from_millis(5));
        fixture.settle();
    }
    fixture.settle();
}

fn set_up_ai(f: &mut Fixture, state: &Rc<RefCell<State>>) {
    fire(&mut state.borrow_mut(), AppCommand::AiSettings);
    f.settle();
    let model = f.by_label("Model").expect("the model field");
    f.click(&model).frame(vec![Event::Text("echo-1".into())]).settle();
    let key = f.by_label("API key").expect("the key field");
    f.click(&key).frame(vec![Event::Text("sk-test".into())]).settle();
    assert!(shows(f, "Texts are sent to api.anthropic.com."));
    let test = f.by_label("Test").expect("the test button");
    f.click(&test).settle();
    until_done(f, state);
    assert!(shows(f, "The connection works."), "{:?}", f.texts().iter().map(|t| &t.text).collect::<Vec<_>>());
    let save = f.by_label("Save").expect("the save button");
    f.click(&save).settle();
    let s = state.borrow();
    assert!(s.ai.form.is_none());
    assert_eq!(s.ai.setup.model, "claude-opus-5-5echo-1");
    assert_eq!(s.ai.keys.get("https://api.anthropic.com/v1").unwrap().as_deref(), Some("sk-test"));
}

#[test]
fn missing_texts_are_translated_reviewed_and_applied_in_one_step() {
    let (mut f, state) = app("ai");
    set_up_ai(&mut f, &state);
    let missing = f.by_label("Translate missing").expect("the translate button");
    f.click(&missing).settle();
    until_done(&mut f, &state);
    assert!(shows(&f, "AI suggestions for Türkçe"), "{:?}", f.texts().iter().map(|t| &t.text).collect::<Vec<_>>());
    assert_eq!(state.borrow().ai.review.as_ref().map(|r| r.picks.len()), Some(1));
    let apply = f.by_label("Apply 1 text").expect("the apply button");
    f.click(&apply).settle();
    assert_eq!(text_of(&state, "tr", "common:bye").as_deref(), Some("Bye [tr]"));
    assert!(state.borrow().ai.review.is_none());
    fire(&mut state.borrow_mut(), AppCommand::Undo);
    assert_eq!(text_of(&state, "tr", "common:bye"), None);
}

#[test]
fn a_wrong_key_stops_the_run_and_says_why() {
    let (mut f, state) = app("ai-key");
    state.borrow_mut().ai.setup.model = "echo-1".into();
    let row = f.by_label("bye").expect("the bye row");
    f.click(&row).settle();
    let translate = f.by_label("Translate with AI").expect("the translate button");
    f.click(&translate).settle();
    until_done(&mut f, &state);
    assert!(shows(&f, "provider rejected the request: authentication failed"), "{:?}", f.texts().iter().map(|t| &t.text).collect::<Vec<_>>());
    assert!(f.by_label("Apply 0 texts").is_some());
}

#[test]
fn opening_another_folder_drops_the_running_job() {
    let (mut f, state) = app("ai-open");
    state.borrow_mut().ai.setup.model = "echo-1".into();
    state.borrow_mut().ai.keys.put("https://api.anthropic.com/v1", "sk-test").unwrap();
    fire(&mut state.borrow_mut(), AppCommand::TranslateMissing);
    assert!(state.borrow().ai.job.is_some());
    open(&mut state.borrow_mut(), project("ai-open-other"));
    until_done(&mut f, &state);
    assert!(state.borrow().ai.review.is_none());
    assert_eq!(text_of(&state, "tr", "common:bye"), None);
}

#[test]
fn a_text_typed_while_the_job_ran_comes_unticked() {
    let (mut f, state) = app("ai-typed");
    state.borrow_mut().ai.setup.model = "echo-1".into();
    state.borrow_mut().ai.keys.put("https://api.anthropic.com/v1", "sk-test").unwrap();
    fire(&mut state.borrow_mut(), AppCommand::TranslateMissing);
    if let Some(doc) = &mut state.borrow_mut().doc {
        doc.edit("typed", |p| translationcraft_core::project::set_text(p, "tr", "common:bye", Some("Güle güle"))).unwrap();
    }
    until_done(&mut f, &state);
    let s = state.borrow();
    let review = s.ai.review.as_ref().expect("a review");
    assert_eq!(review.picks.iter().map(|p| p.take).collect::<Vec<_>>(), [false]);
    drop(s);
    assert!(shows(&f, "Changed since; applying replaces it."));
}

#[test]
fn texts_that_look_like_icu_are_offered_and_read_as_icu() {
    let dir = folder(
        "icu",
        &[("en", r#"{"cats":"{count, plural, one {# cat} other {# cats}}"}"#), ("ru", r#"{"cats":"{count, plural, one {# кот} other {# кота}}"}"#)],
    );
    let (mut f, state) = app_at(dir.clone());
    let offer = "These texts look like ICU MessageFormat.";
    assert!(shows(&f, offer));
    let read = f.by_label("Read as ICU").expect("the read-as-ICU button");
    f.click(&read).settle();
    assert!(state.borrow().doc.as_ref().is_some_and(|d| d.project().options.icu));
    assert!(!shows(&f, offer));

    state.borrow_mut().language = "ru".into();
    f.settle();
    let row = f.by_label("cats").expect("the cats row");
    f.click(&row).settle();
    assert!(
        shows(&f, "Plural cases this language has are missing: count: few, many."),
        "{:?}",
        f.texts().iter().map(|t| &t.text).collect::<Vec<_>>()
    );

    fire(&mut state.borrow_mut(), AppCommand::Save);
    let sidecar = std::fs::read_to_string(dir.join("translationcraft.json")).unwrap();
    assert!(sidecar.contains(r#""icu": true"#), "{sidecar}");
    fire(&mut state.borrow_mut(), AppCommand::Undo);
    f.settle();
    assert!(state.borrow().doc.as_ref().is_some_and(|d| !d.project().options.icu));
    assert!(shows(&f, offer));
}

#[test]
#[ignore]
fn snapshot_png() {
    let case = std::env::var("SNAP_CASE").unwrap_or_default();
    let dir = folder(
        "snapshot",
        &[
            (
                "en",
                r#"{"game":{"info":{"rtp3":"When \"{b}Super Freespin Buy{/b}\" is active the {b}RTP{/b} is {b}%{{superBonusBuyRtp}}{/b}","title":"Hello {{name}}","bye":"Bye","item_one":"{{count}} item","item_other":"{{count}} items","intro":"Toggles the introductory screen {b}ON{/b} and {b}OFF{/b}.","rich":"Tap <b>Spin</b> to <i>start</i><br/>Good luck [u]friend[/u], {s}old{/s} <code>x = 1</code>"}}}"#,
            ),
            (
                "tr",
                r#"{"game":{"info":{"rtp3":"\"{b}Süper Freespin Satın Al{/b}\" aktifken {b}RTP{/b} değeri: {b}%{{superBonusBuyRtp}}{/b}","title":"Merhaba","item_one":"{{count}} öğe","intro":"Tanıtım ekranını {b}AÇAR{/b} ve {b}KAPATIR{/b}.\nGiriş ekranını {b}AÇIK{/b} ve {b}KAPALI{/b} olarak değiştirir."}}}"#,
            ),
        ],
    );
    std::fs::create_dir_all(dir.join("translationcraft/glossary")).unwrap();
    std::fs::write(dir.join("translationcraft/SKILL.md"), "Address the player formally.").unwrap();
    std::fs::write(
        dir.join("translationcraft/glossary/tr.tsv"),
        "Super Freespin Buy\tSÜPER FREESPİN SATIN AL\tThe button's name\nRTP\tRTP\nitems\töğe\n",
    )
    .unwrap();
    if std::env::var("SNAP_MANY").is_ok() {
        for lng in
            ["de", "fr", "es", "it", "pt-BR", "ru", "ja", "ko", "zh-CN", "ar", "pl", "nl", "sv", "fi", "da", "cs", "el", "hu", "ro", "uk", "id", "th"]
        {
            let folder = dir.join("locales").join(lng);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("common.json"), r#"{"game":{"info":{"title":"x"}}}"#).unwrap();
        }
    }
    let state = Rc::new(RefCell::new(State::default()));
    state.borrow_mut().ai.keys = Arc::new(Memory::default());
    if case == "welcome" {
        state.borrow_mut().recent = vec![dir.clone(), dir.join("locales")];
    } else {
        open(&mut state.borrow_mut(), dir);
    }
    if let Ok(lng) = std::env::var("SNAP_LNG") {
        state.borrow_mut().languages = craft::behavior::Selection::single(lng.clone());
        state.borrow_mut().language = lng;
    }
    let shown = Rc::clone(&state);
    let mut f = Fixture::new(move |ui| shell(ui, &mut shown.borrow_mut()));
    craft::ui::fonts::UiFonts::new(&craft::ui::fonts::I18nScripts).install(f.ctx());
    f.record_paint();
    let (width, height) = match case.as_str() {
        "small" => (1100.0, 700.0),
        "short" => (1100.0, 420.0),
        _ => (1440.0, 900.0),
    };
    f.window(Vec2::new(width, height)).settle();
    if let Ok(key) = std::env::var("SNAP_KEY") {
        let row = f.by_label(&key).unwrap_or_else(|| panic!("no {key:?} row"));
        f.click(&row).settle();
    }
    if case == "new-key" {
        fire(&mut state.borrow_mut(), AppCommand::AddKey);
    }
    if case == "ai" {
        fire(&mut state.borrow_mut(), AppCommand::AiSettings);
    }
    f.settle();
    for _ in 0..30 {
        f.frame(Vec::new());
    }
    let paint = f.take_paint().unwrap();
    let mut renderer = craft::ui::testing::snapshot::Renderer::new();
    let mut image = renderer.render(f.ctx(), paint).unwrap();
    for pixel in image.pixels_mut() {
        let a = f32::from(pixel.0[3]) / 255.0;
        for c in pixel.0.iter_mut().take(3) {
            *c = (f32::from(*c) * a + 128.0 * (1.0 - a)) as u8;
        }
        pixel.0[3] = 255;
    }
    image.save(std::env::var("SNAP_OUT").unwrap()).unwrap();
}

#[test]
fn the_inspector_s_buttons_are_never_cut_off() {
    let dir = folder(
        "cut",
        &[
            ("en", r#"{"intro":"Toggles the introductory screen {b}ON{/b} and {b}OFF{/b}."}"#),
            ("tr", r#"{"intro":"Tanıtım ekranını {b}AÇAR{/b} ve {b}KAPATIR{/b}.\nGiriş ekranını {b}AÇIK{/b} ve {b}KAPALI{/b} olarak değiştirir."}"#),
        ],
    );
    let (mut f, _) = app_at(dir);
    craft::ui::fonts::UiFonts::new(&craft::ui::fonts::I18nScripts).install(f.ctx());
    f.window(Vec2::new(1100.0, 700.0)).settle();
    let row = f.by_label("intro").expect("the intro row");
    f.click(&row).settle();
    let button = f.by_label("Delete key").expect("a Delete key button").rect;
    let shapes = f.frame_clipped_shapes();
    let clips: Vec<_> = shapes.iter().filter(|(_, s)| s.visual_bounding_rect().intersects(button)).map(|(c, _)| *c).collect();
    assert!(!clips.is_empty() && clips.iter().all(|c| c.contains_rect(button.shrink(1.0))), "{button:?} under {clips:?}");
}
