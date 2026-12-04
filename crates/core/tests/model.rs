#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde_json::{Value, json};
use translationcraft_core::checks::{Checker, Kind, Mark, NestedKey, Problem};
use translationcraft_core::engine::{Engine, Opts, chains_of};
use translationcraft_core::intl::Intl;
use translationcraft_core::lang::is_language;
use translationcraft_core::layout::{language_of, namespaces_of, template_of};
use translationcraft_core::markup::{Node, Tag, has_markup, parse_markup};
use translationcraft_core::options::I18nOptions;
use translationcraft_core::plurals::{Category, Plurals, categories_of, context_in};
use translationcraft_core::project::{
    Project, SkipReason, Skipped, View, add_key, add_language, delete_key, engine_of, open_project, output_of, set_options, set_source, set_text,
    toggle_identical, view_of,
};
use translationcraft_core::resources::{Format, with_text, without_text, write_table};
use translationcraft_core::search::{Field, Term, matches_query, parse_query};
use translationcraft_core::status::{
    Counts, LengthState, Status, count_of, group_ids, groups_for, length_ratio, length_state, part_name, problems_of, short_key, shown_from,
    status_of,
};

fn js(v: Value, indent: &str) -> String {
    let Value::Object(t) = v else { panic!("not an object") };
    write_table(&t, &Format { indent: indent.into(), newline: true, flat: false })
}

fn j(v: Value) -> String {
    js(v, "  ")
}

fn files() -> Vec<(String, String)> {
    vec![
        (
            "locales/en/common.json".into(),
            j(
                json!({ "loading": "Loading", "checkout": { "title": "OK", "confirm": "Pay {{amount}}?" }, "brand": "Acme", "beta": "BETA", "items_one": "{{count}} item", "items_other": "{{count}} items" }),
            ),
        ),
        (
            "locales/tr/common.json".into(),
            js(
                json!({ "loading": "Yükleniyor", "checkout": { "title": "OK", "confirm": "Öde?" }, "brand": "Acme", "items_one": "{{count}} öğe", "items_other": "{{count}} öğe" }),
                "    ",
            ),
        ),
        (
            "locales/ru/common.json".into(),
            j(
                json!({ "loading": "Загрузка", "items_one": "{{count}} предмет", "items_few": "{{count}} предмета", "items_other": "{{count}} предметов" }),
            ),
        ),
        ("locales/package.json".into(), "{}".into()),
    ]
}

fn open(input: &[(String, String)]) -> Project {
    open_project(input, "translations").0
}

fn files_of(list: &[(&str, Value)]) -> Vec<(String, String)> {
    list.iter().map(|(p, v)| ((*p).to_string(), j(v.clone()))).collect()
}

fn view(p: &Project) -> View {
    view_of(p, None).unwrap()
}

fn opts(v: Value) -> Opts {
    v.as_object().cloned().unwrap_or_default()
}

fn render(e: &Engine, lng: &str, ns: &str, key: &str, values: Value) -> String {
    e.render(lng, ns, key, &opts(values))
}

fn kinds(p: Vec<Problem>) -> Vec<Kind> {
    p.into_iter().map(|x| x.kind).collect()
}

fn checker() -> Checker {
    Checker::new(&I18nOptions::default()).unwrap()
}

fn output_text<'a>(out: &'a [translationcraft_core::project::Output], path: &str) -> &'a str {
    &out.iter().find(|o| o.path == path).unwrap().text
}

fn parsed(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn layout_reads_the_language_off_the_path() {
    assert_eq!(language_of("locales/tr/common.json").as_deref(), Some("tr"));
    assert_eq!(language_of("locales/pt-BR.json").as_deref(), Some("pt-BR"));
    assert_eq!(language_of("i18n/messages_pt-BR.json").as_deref(), Some("pt-BR"));
    assert_eq!(language_of("lang/pt-pt/pt-pt.json").as_deref(), Some("pt-pt"));
    assert_eq!(language_of("package.json"), None);
    assert_eq!(language_of("locales/en/sign-in.json").as_deref(), Some("en"));
    assert_eq!(language_of("locales/de/my-account.json").as_deref(), Some("de"));
    assert_eq!(language_of("locales/tr/to-do.json").as_deref(), Some("tr"));
    assert!(!is_language("app"));
    assert!(!is_language("ui"));
    assert_eq!(template_of("i18n/messages_pt-BR.json", "pt-BR"), "i18n/messages_{{lng}}.json");
    assert_eq!(template_of("app-tr/tr.json", "tr"), "app-{{lng}}/{{lng}}.json");
    assert_eq!(template_of("assets/text[pt-pt]{v2}/pt-pt.json", "pt-pt"), "assets/text[{{lng}}]{v2}/{{lng}}.json");
    assert_eq!(template_of("lang=tr;draft/tr.json", "tr"), "lang={{lng}};draft/{{lng}}.json");
    assert_eq!(template_of("tracking/str.json", "tr"), "tracking/str.json");
    assert_eq!(language_of("assets/text[tr]{v2}/strings.json").as_deref(), Some("tr"));
    assert_eq!(template_of("locales/tr/tr-extra.json", "tr"), "locales/{{lng}}/{{lng}}-extra.json");
}

#[test]
fn layout_names_the_namespaces() {
    let names = |t: &[&str]| {
        let list: Vec<String> = t.iter().map(|s| (*s).to_string()).collect();
        let n = namespaces_of(&list);
        list.iter().map(|t| n[t].clone()).collect::<Vec<_>>()
    };
    assert_eq!(names(&["locales/{{lng}}/common.json", "locales/{{lng}}/home.json"]), ["common", "home"]);
    assert_eq!(names(&["locales/{{lng}}.json"]), ["translation"]);
    assert_eq!(names(&["web/{{lng}}.json", "mobile/app-{{lng}}/{{lng}}.json"]), ["web", "app"]);
    assert_eq!(names(&["assets/text[{{lng}}]{v2}/{{lng}}.json", "ui/{{lng}}.json"]), ["text", "ui"]);
}

#[test]
fn plurals_give_each_language_its_own_forms() {
    use Category::*;
    assert_eq!(categories_of("en", false), [One, Other]);
    assert_eq!(categories_of("ru", false), [One, Few, Many, Other]);
    assert_eq!(categories_of("ja", false), [Other]);
    let source: Vec<String> = ["t:items_one", "t:items_other", "t:title", "t:x_one", "t:reason_other"].map(String::from).to_vec();
    let bases = Plurals::of_source(source.iter().map(String::as_str), "en", "_");
    assert_eq!(bases.bases.iter().cloned().collect::<Vec<_>>(), [("t:items".to_string(), false)]);
    assert_eq!(
        bases.keys_for(&source, "ru", false),
        ["t:items_one", "t:items_few", "t:items_many", "t:items_other", "t:title", "t:x_one", "t:reason_other"]
    );
    assert_eq!(bases.keys_for(&source, "ja", false), ["t:items_other", "t:title", "t:x_one", "t:reason_other"]);
    let ja = Plurals::of_source(["t:items_other"], "ja", "_");
    assert_eq!(ja.bases.iter().cloned().collect::<Vec<_>>(), [("t:items".to_string(), false)]);
}

#[test]
fn checks_hold_a_translation_to_its_source() {
    let c = checker();
    assert_eq!(c.check("{{count}} new messages", "{{count}} yeni mesaj", false), []);
    assert_eq!(kinds(c.check("{{count}} new messages", "yeni mesajlar", false)), [Kind::Marks]);
    assert_eq!(c.check("{{count}} item", "un élément", true), []);
    assert_eq!(c.check("Up to {{size, number}}MB", "{{size, number}}MB’a kadar", false), []);
    assert_eq!(kinds(c.check("First line<br>second line", "İlk satır", false)), [Kind::Tags]);
    assert_eq!(c.check("Hi <1>{{name}}</1>", "Merhaba <1>{{name}}</1>", false), []);
    assert_eq!(
        c.check("See $t(common:ok)", "Bak", false),
        [Problem { kind: Kind::Marks, found: Some(String::new()), wanted: Some("$t(common:ok)".into()) }]
    );
    assert_eq!(kinds(c.check("Saved on {{date}}", "{{date}}'de kaydedildi", false)), [Kind::Glued]);
    assert_eq!(kinds(c.check("Sign in", "Giriş  yap", false)), [Kind::Double]);
}

#[test]
fn checks_cut_a_text_at_its_marks() {
    let s = |t: &str, m: Option<Mark>| (t.to_string(), m);
    assert_eq!(
        checker().split_marks("Pay {{amount}}<br>now"),
        [s("Pay ", None), s("{{amount}}", Some(Mark::Variable)), s("<br>", Some(Mark::Tag)), s("now", None)]
    );
}

#[test]
fn project_opens_a_set_and_tells_the_states_apart() {
    let (project, skipped) = open_project(&files(), "translations");
    assert_eq!(project.name, "locales");
    assert_eq!(project.source, "en");
    assert_eq!(skipped, [Skipped { path: "locales/package.json".into(), reason: SkipReason::Language }]);
    let p = toggle_identical(&project, "tr", "common:brand");
    let v = view(&p);
    assert_eq!(v.languages, ["en", "ru", "tr"]);
    assert_eq!(status_of(&v, "tr", "common:loading", None), Status::Ok);
    assert_eq!(status_of(&v, "tr", "common:checkout.title", None), Status::Same);
    assert_eq!(status_of(&v, "tr", "common:brand", None), Status::Ok);
    assert_eq!(status_of(&v, "tr", "common:checkout.confirm", None), Status::Problem);
    assert_eq!(status_of(&v, "tr", "common:beta", None), Status::Missing);
    assert_eq!(status_of(&v, "ru", "common:items_many", None), Status::Missing);
    assert_eq!(count_of(&v, "tr"), Counts { ok: 4, fallback: 0, missing: 1, same: 1, problem: 1, extra: 0, total: 7 });
    assert_eq!(count_of(&v, "ru"), Counts { ok: 4, fallback: 0, missing: 5, same: 0, problem: 0, extra: 0, total: 9 });
}

#[test]
fn project_saves_untouched_files_byte_for_byte_and_one_edit_as_one_line() {
    let f = files();
    let project = open(&f);
    let out = output_of(&project);
    assert_eq!(
        out.iter().map(|o| (o.path.as_str(), o.changed)).collect::<Vec<_>>(),
        [("locales/en/common.json", false), ("locales/ru/common.json", false), ("locales/tr/common.json", false)]
    );
    assert_eq!(out.iter().map(|o| o.text.as_str()).collect::<Vec<_>>(), [f[0].1.as_str(), f[2].1.as_str(), f[1].1.as_str()]);
    let edited = set_text(&project, "tr", "common:checkout.title", Some("TAMAM")).unwrap();
    let out = output_of(&edited);
    let tr = out.iter().find(|o| o.path == "locales/tr/common.json").unwrap();
    assert!(tr.changed);
    let before: Vec<&str> = f[1].1.split('\n').collect();
    let after: Vec<&str> = tr.text.split('\n').collect();
    assert_eq!(after.len(), before.len());
    assert_eq!(after.iter().zip(&before).filter(|(a, b)| a != b).map(|(a, _)| *a).collect::<Vec<_>>(), [r#"        "title": "TAMAM","#]);
    let back = set_text(&edited, "tr", "common:checkout.title", Some("OK")).unwrap();
    assert!(!output_of(&back).iter().find(|o| o.path == "locales/tr/common.json").unwrap().changed);
}

#[test]
fn project_adds_a_language_takes_a_key_out_keeps_its_notes() {
    let f = files();
    let project = open(&f);
    let de = add_language(&project, "de");
    assert!(output_of(&de).iter().any(|o| o.path == "locales/de/common.json" && o.text == "{}\n"));
    let gone = delete_key(&de, "common:items_one");
    assert!(!view(&gone).values["ru"].contains_key("common:items_few"));
    let out = output_of(&toggle_identical(&project, "tr", "common:brand"));
    let notes = out.iter().find(|o| o.path == "locales/translationcraft.json").unwrap();
    assert_eq!(parsed(&notes.text), json!({ "source": "en", "identical": { "tr": ["common:brand"] } }));
    let mut with_notes = f.clone();
    with_notes.push((notes.path.clone(), notes.text.clone()));
    assert_eq!(open(&with_notes).identical, [("tr".to_string(), vec!["common:brand".to_string()])]);
}

#[test]
fn project_adds_a_plural_in_the_forms_of_the_source_language() {
    let project = open(&files_of(&[("ru.json", json!({ "title": "Магазин" })), ("en.json", json!({ "title": "Shop" }))]));
    let ru = add_key(&set_source(&project, "ru"), "translation", "items", "{{count}} товаров", true).unwrap();
    let v = view(&ru);
    assert_eq!(
        v.values["ru"].keys().collect::<Vec<_>>(),
        ["translation:title", "translation:items_one", "translation:items_few", "translation:items_many", "translation:items_other"]
    );
    assert_eq!(v.ids["en"], ["translation:title", "translation:items_one", "translation:items_other"]);
}

#[test]
fn project_renders_through_i18next() {
    let e = engine_of(&open(&files()));
    assert_eq!(render(&e, "ru", "common", "items", json!({ "count": 3 })), "3 предмета");
    assert_eq!(render(&e, "ru", "common", "items", json!({ "count": 5 })), "5 предметов");
    assert_eq!(render(&e, "tr", "common", "beta", json!({})), "BETA");
    assert_eq!(render(&e, "en", "common", "checkout.confirm", json!({ "amount": "€2" })), "Pay €2?");
}

#[test]
fn status_groups_keys_a_group_of_one_with_the_loose_keys() {
    let ids: Vec<String> = ["t:loading", "t:checkout.title", "t:checkout.confirm", "t:brand", "t:about.version"].map(String::from).to_vec();
    assert_eq!(group_ids(&ids, Some(".")).iter().map(|g| (g.part.as_str(), g.ids.len())).collect::<Vec<_>>(), [("", 3), ("checkout", 2)]);
    assert_eq!(part_name("welcomeIntro"), "Welcome intro");
    assert_eq!(part_name("info-page"), "Info page");
    assert_eq!(short_key("t:checkout.confirm", Some(".")), "confirm");
    assert_eq!(short_key("t:loading", Some(".")), "loading");
}

#[test]
fn status_keeps_a_plural_group_the_same_in_every_language() {
    let project = open(&files_of(&[
        ("en.json", json!({ "cart": { "items_one": "{{count}} item", "items_other": "{{count}} items" }, "title": "Shop" })),
        ("ja.json", json!({ "cart": { "items_other": "{{count}} 個" } })),
    ]));
    let v = view(&project);
    let ids = |l: &str| groups_for(&v, l).into_iter().map(|g| g.id).collect::<Vec<_>>();
    assert_eq!(ids("en"), ids("ja"));
}

#[test]
fn status_measures_length() {
    assert_eq!(length_ratio("OK", "TAMAM"), None);
    assert_eq!(length_state(length_ratio("Loading", "Yükleniyor şimdi lütfen")), LengthState::Over);
    assert_eq!(length_state(length_ratio("Loading", "Yükleniyor")), LengthState::Ok);
}

#[test]
fn options_keep_only_what_differs_beside_the_files() {
    assert_eq!(I18nOptions::default().changed(), None);
    let raw = json!({ "keySeparator": false, "pluralSeparator": "__", "interpolation": { "prefix": "{", "suffix": "}" }, "fallbackLng": { "de-CH": ["fr"] } });
    let options = I18nOptions::read(Some(&raw));
    assert_eq!(options.changed(), Some(raw));
    let f = files();
    let project = open(&f);
    assert!(!output_of(&project).iter().any(|o| o.path.ends_with("translationcraft.json")));
    let out = output_of(&set_options(&project, options.clone()));
    let notes = out.iter().find(|o| o.path == "locales/translationcraft.json").unwrap();
    let mut with_notes = f.clone();
    with_notes.push((notes.path.clone(), notes.text.clone()));
    assert_eq!(open(&with_notes).options, options);
}

#[test]
fn options_read_plurals_interpolations_and_nestings_by_the_projects_separators() {
    let sidecar = j(
        json!({ "source": "en", "identical": {}, "i18next": { "keySeparator": "/", "pluralSeparator": "__", "interpolation": { "prefix": "{", "suffix": "}", "nestingPrefix": "@t(" } } }),
    );
    let mut input = vec![("translationcraft.json".to_string(), sidecar)];
    input.extend(files_of(&[
        ("en.json", json!({ "cart": { "items__one": "{count} item", "items__other": "{count} items", "total": "Total: {sum} @t(cart/label)", "label": "EUR" } })),
        ("tr.json", json!({ "cart": { "items__other": "{count} öğe", "total": "Toplam: {toplam} @t(cart/label)" } })),
    ]));
    let project = open(&input);
    let v = view(&project);
    assert_eq!(v.ids["tr"][..2], ["translation:cart/items__one", "translation:cart/items__other"]);
    assert_eq!(status_of(&v, "tr", "translation:cart/items__other", None), Status::Ok);
    assert_eq!(kinds(problems_of(&v, "tr", "translation:cart/total", None)), [Kind::Marks]);
    let e = engine_of(&project);
    assert_eq!(render(&e, "en", "translation", "cart/items", json!({ "count": 2 })), "2 items");
    assert_eq!(render(&e, "en", "translation", "cart/total", json!({ "sum": 5 })), "Total: 5 EUR");
    let nested = set_text(&project, "tr", "translation:cart/label", Some("TL")).unwrap();
    assert_eq!(parsed(output_text(&output_of(&nested), "tr.json"))["cart"]["label"], "TL");
}

fn ctx() -> Project {
    open(&files_of(&[
        (
            "en.json",
            json!({ "friend": "A friend", "friend_male": "A boyfriend", "friend_female": "A girlfriend", "friend_male_one": "{{count}} boyfriend", "friend_male_other": "{{count}} boyfriends", "sign_in": "Sign in" }),
        ),
        ("tr.json", json!({ "friend": "Bir arkadaş", "friend_male": "Bir erkek arkadaş" })),
    ]))
}

#[test]
fn context_finds_a_keys_contexts_and_leaves_a_key_with_no_base_alone() {
    let v = view(&ctx());
    let contexts = v.contexts.iter().find(|(b, _)| b == "translation:friend").map(|(_, l)| l.clone());
    assert_eq!(contexts, Some(vec!["male".to_string(), "female".to_string()]));
    assert_eq!(context_in(&v.contexts, &v.plurals, "translation:friend_male_one", "_"), Some(("translation:friend".into(), "male".into())));
    assert_eq!(context_in(&v.contexts, &v.plurals, "translation:sign_in", "_"), None);
    assert_eq!(status_of(&v, "tr", "translation:friend_female", None), Status::Fallback);
    assert_eq!(shown_from(&v, "tr", "translation:friend_female"), Some(("tr".into(), "translation:friend".into())));
    assert_eq!(shown_from(&v, "tr", "translation:friend_male_one"), Some(("tr".into(), "translation:friend_male".into())));
}

#[test]
fn context_renders_with_a_context_and_a_count() {
    let e = engine_of(&ctx());
    assert_eq!(render(&e, "en", "translation", "friend", json!({ "context": "male", "count": 2 })), "2 boyfriends");
    assert_eq!(render(&e, "tr", "translation", "friend", json!({ "context": "male" })), "Bir erkek arkadaş");
    assert_eq!(render(&e, "tr", "translation", "friend", json!({ "context": "female" })), "Bir arkadaş");
}

#[test]
fn arrays_are_read_set_and_taken_out() {
    let project = open(&files_of(&[("en.json", json!({ "steps": ["Open", "Edit", "Save"] })), ("tr.json", json!({}))]));
    assert_eq!(view(&project).values["en"].keys().collect::<Vec<_>>(), ["translation:steps.0", "translation:steps.1", "translation:steps.2"]);
    let tr = set_text(&set_text(&project, "tr", "translation:steps.1", Some("Düzenle")).unwrap(), "tr", "translation:steps.0", Some("Aç")).unwrap();
    assert_eq!(parsed(output_text(&output_of(&tr), "tr.json")), json!({ "steps": ["Aç", "Düzenle"] }));
    let e = engine_of(&tr);
    assert_eq!(render(&e, "tr", "translation", "steps.1", json!({})), "Düzenle");
    assert_eq!(render(&e, "tr", "translation", "steps.2", json!({})), "Save");
    let t = |v: Value| v.as_object().cloned().unwrap();
    assert_eq!(without_text(&t(json!({ "a": ["x", "y", "z"] })), "a.1", false, Some(".")), t(json!({ "a": ["x", null, "z"] })));
    assert_eq!(without_text(&t(json!({ "a": ["x", "y"] })), "a.1", false, Some(".")), t(json!({ "a": ["x"] })));
    assert_eq!(without_text(&t(json!({ "a": ["x"], "b": "k" })), "a.0", false, Some(".")), t(json!({ "b": "k" })));
    assert_eq!(
        with_text(&t(json!({})), "a.2", "z", false, Some("."), Some(&t(json!({ "a": ["x", "y", "z"] })))).unwrap(),
        t(json!({ "a": [null, null, "z"] }))
    );
    assert_eq!(
        with_text(&t(json!({})), "errors.404", "Yok", false, Some("."), Some(&t(json!({ "errors": { "404": "Not found" } })))).unwrap(),
        t(json!({ "errors": { "404": "Yok" } }))
    );
    assert_eq!(with_text(&t(json!({})), "errors.404", "Yok", false, Some("."), None).unwrap(), t(json!({ "errors": { "404": "Yok" } })));
}

fn fallback_set() -> Vec<(String, String)> {
    files_of(&[
        ("locales/en.json", json!({ "color": "Color", "save": "Save", "bus": "Bus" })),
        ("locales/pt.json", json!({ "color": "Cor", "save": "Salvar" })),
        ("locales/pt-BR.json", json!({ "save": "Salvar" })),
        ("locales/pt-pt.json", json!({ "save": "Guardar" })),
        ("locales/fr.json", json!({ "bus": "Autobus" })),
        ("locales/de-CH.json", json!({})),
    ])
}

#[test]
fn fallbacks_show_a_missing_text_from_the_language_it_falls_back_to_first() {
    let project = open(&fallback_set());
    let v = view(&project);
    assert_eq!(v.chains["pt-BR"], ["pt", "en"]);
    assert_eq!(status_of(&v, "pt-BR", "translation:color", None), Status::Fallback);
    assert_eq!(shown_from(&v, "pt-BR", "translation:color"), Some(("pt".into(), "translation:color".into())));
    assert_eq!(status_of(&v, "pt-BR", "translation:bus", None), Status::Missing);
    assert_eq!(count_of(&v, "pt-BR").done(), 66);
    let e = engine_of(&project);
    assert_eq!(render(&e, "pt-BR", "translation", "color", json!({})), "Cor");
    assert_eq!(render(&e, "pt-pt", "translation", "save", json!({})), "Guardar");
}

#[test]
fn fallbacks_follow_the_apps_fallback_lng() {
    let project = open(&fallback_set());
    let options = I18nOptions::read(Some(&json!({ "fallbackLng": { "de-CH": ["fr"], "default": ["en"] } })));
    let langs: Vec<String> = ["en", "fr", "de-CH"].map(String::from).to_vec();
    assert_eq!(chains_of(&langs, "en", &options)["de-CH"], ["fr"]);
    let with = set_options(&project, options);
    assert_eq!(status_of(&view(&with), "de-CH", "translation:bus", None), Status::Fallback);
    assert_eq!(render(&engine_of(&with), "de-CH", "translation", "bus", json!({})), "Autobus");
}

#[test]
fn lookup_order_agrees_with_i18next_on_where_a_missing_text_is_shown_from() {
    let project = open(&files_of(&[
        (
            "en.json",
            json!({ "friend": "A friend", "friend_male": "A boyfriend", "friend_male_one": "{{count}} boyfriend", "friend_male_other": "{{count}} boyfriends", "color": "Color" }),
        ),
        ("pt.json", json!({ "friend_male": "Um namorado", "color": "Cor" })),
        ("pt-BR.json", json!({ "friend": "Um amigo" })),
    ]));
    let v = view(&project);
    let e = engine_of(&project);
    for (key, values) in
        [("friend_male", json!({ "context": "male" })), ("friend_male_one", json!({ "context": "male", "count": 1 })), ("color", json!({}))]
    {
        let base = if key == "color" { "color" } else { "friend" };
        let mut o = opts(values);
        o.insert("lng".into(), "pt-BR".into());
        o.insert("ns".into(), "translation".into());
        let (lng, used) = e.t(base, &o).used.unwrap();
        assert_eq!(shown_from(&v, "pt-BR", &format!("translation:{key}")), Some((lng, format!("translation:{used}"))), "{key}");
    }
}

#[test]
fn nesting_flags_a_nesting_whose_key_is_not_there() {
    let project = open(&files_of(&[
        (
            "en.json",
            json!({ "items_one": "{{count}} item", "items_other": "{{count}} items", "cart": "Cart: $t(items, {\"count\": {{n}} })", "bad": "See $t(nope)", "group": { "a": "A" }, "all": "$t(group)" }),
        ),
        ("tr.json", json!({ "cart": "Sepet: $t(items, {\"count\": {{n}} })", "bad": "Bak $t(nope)" })),
    ]));
    let v = view(&project);
    assert_eq!(
        checker().nested_keys_of(r#"a $t(common:ok) b $t(items, {"count": 2})"#),
        [NestedKey { ns: Some("common".into()), key: "ok".into() }, NestedKey { ns: None, key: "items".into() }]
    );
    assert_eq!(status_of(&v, "en", "translation:cart", None), Status::Ok);
    assert_eq!(status_of(&v, "en", "translation:all", None), Status::Ok);
    assert_eq!(status_of(&v, "en", "translation:bad", None), Status::Problem);
    assert_eq!(problems_of(&v, "en", "translation:bad", None), [Problem { kind: Kind::Nesting, found: Some("nope".into()), wanted: None }]);
    assert_eq!(problems_of(&v, "tr", "translation:bad", None), []);
    assert_eq!(problems_of(&v, "en", "translation:bad", Some("See $t(other:x)")), []);
    assert_eq!(status_of(&v, "tr", "translation:cart", None), Status::Ok);
    assert_eq!(render(&engine_of(&project), "en", "translation", "cart", json!({ "n": 3 })), "Cart: 3 items");
}

#[test]
fn formats_are_read_off_each_interpolation() {
    let text = "Paid {{amount, currency(EUR)}} on {{when, datetime}} for {{- who}} ({{n, number(minimumFractionDigits: 2)}})";
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(checker().formats_of(text), [pair("amount", "currency"), pair("when", "datetime"), pair("n", "number")]);
}

#[test]
fn formats_are_formatted_as_i18next_does() {
    let text = "Paid {{amount, currency(EUR)}} on {{when, datetime}} for {{- who}} ({{n, number(minimumFractionDigits: 2)}})";
    let e = engine_of(&open(&files_of(&[("en.json", json!({ "paid": text, "names": "{{list, list}}" }))]))).with_formats(Box::new(Intl));
    let paid = |when: Value| render(&e, "en", "translation", "paid", json!({ "amount": 9.5, "when": when, "who": "<b>Ada</b>", "n": 3 }));
    assert_eq!(paid(json!(1_767_355_200_000_i64)), "Paid €9.50 on 1/2/2026 for <b>Ada</b> (3.00)");
    assert_eq!(paid(json!("2026-01-02T12:00:00Z")), "Paid €9.50 on 2026-01-02T12:00:00Z for <b>Ada</b> (3.00)", "Intl throws on a string date");
    assert_eq!(render(&e, "en", "translation", "names", json!({ "list": ["A", "B", "C"] })), "A, B, and C");
}

#[test]
fn nesting_reads_a_key_that_holds_the_namespace_separator() {
    let e = engine_of(&open(&files_of(&[("en.json", json!({ "time:short": "Short" }))])));
    assert_eq!(render(&e, "en", "translation", "time:short", json!({})), "Short");
}

#[test]
fn find_reads_keywords_phrases_exclusions_and_fields() {
    let term = |field, value: &str, not| Term { field, value: value.into(), not };
    assert_eq!(
        parse_query(r#"Bonus  "free spins" -buy key:rtp"#),
        [term(None, "bonus", false), term(None, "free spins", false), term(None, "buy", true), term(Some(Field::Key), "rtp", false)]
    );
    let row = ("translation:info.bonus_rtp", "Bonus RTP is {{bonusRtp}}%", "Bonus RTP %{{bonusRtp}}");
    let m = |q: &str| matches_query(&parse_query(q), row.0, row.1, row.2);
    assert!(m("rtp bonus"));
    assert!(!m("rtp -bonus"));
    assert!(m("key:info source:{{bonusRtp}}"));
    assert!(!m(r#"text:"rtp is""#));
    assert!(m(r#""rtp is""#));
    assert!(matches_query(&[], row.0, row.1, row.2));
}

fn text(s: &str) -> Node {
    Node::Text(s.into())
}

fn tag(name: &str, value: Option<&str>, t: &str, end: &str, children: Vec<Node>) -> Node {
    Node::Tag(Tag { name: name.into(), value: value.map(String::from), tag: t.into(), end: end.into(), children })
}

#[test]
fn markup_reads_tags_in_three_styles_each_with_its_own_closing() {
    assert_eq!(
        parse_markup("De {b}RTP{/b} is {b}90%{/b}"),
        [text("De "), tag("b", None, "{b}", "{/b}", vec![text("RTP")]), text(" is "), tag("b", None, "{b}", "{/b}", vec![text("90%")])]
    );
    assert_eq!(
        parse_markup("[color=red]Hot[/color] <1>now</1><br/>!"),
        [
            tag("color", Some("red"), "[color=red]", "[/color]", vec![text("Hot")]),
            text(" "),
            tag("1", None, "<1>", "</1>", vec![text("now")]),
            tag("br", None, "<br/>", "", vec![]),
            text("!"),
        ]
    );
    assert_eq!(parse_markup("<b>x {i}y</b> z{/i}"), [tag("b", None, "<b>", "</b>", vec![text("x {i}y")]), text(" z{/i}")]);
    assert_eq!(parse_markup("Pay {amount} [x] <b>"), [text("Pay {amount} [x] <b>")]);
    assert!(has_markup("{b}a{/b}"));
    assert!(!has_markup("{b} alone"));
}

#[test]
fn markup_holds_bbcode_and_brace_tags_to_the_source() {
    let c = checker();
    assert_eq!(kinds(c.check("The {b}RTP{/b} is {{rtp}}%", "De {b}RTP is {{rtp}}%", false)), [Kind::Tags]);
    assert_eq!(c.check("The {b}RTP{/b}", "De {b}RTP{/b}", false), []);
    assert_eq!(kinds(c.check("The {b}RTP{/b}", "De {B}RTP{/B}", false)), [Kind::Tags]);
    assert_eq!(kinds(c.check("[color=red]Hot[/color] deal", "Sıcak fırsat", false)), [Kind::Tags]);
    assert_eq!(c.check("Pay {amount} [beta]", "Öde {tutar} [beta]", false), []);
    let single = Checker::new(&I18nOptions::read(Some(&json!({ "interpolation": { "prefix": "{", "suffix": "}" } })))).unwrap();
    assert_eq!(single.check("Hi {name}{b}x{/b}", "Selam {name}{b}x{/b}", false), []);
    assert_eq!(
        c.split_marks("The {b}RTP{/b} {{rtp}}").into_iter().map(|(_, m)| m).collect::<Vec<_>>(),
        [None, Some(Mark::Tag), None, Some(Mark::Tag), None, Some(Mark::Variable)]
    );
}
