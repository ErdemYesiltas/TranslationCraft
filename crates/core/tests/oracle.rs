#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde_json::Value;
use translationcraft_core::engine::Engine;
use translationcraft_core::intl::Intl;
use translationcraft_core::lang::resolve_hierarchy;
use translationcraft_core::options::{FallbackLng, I18nOptions};

fn load(name: &str) -> Vec<Value> {
    let path = format!("{}/tests/oracle/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap()
}

#[test]
fn renders_as_i18next_does() {
    let (cases, expected) = (load("cases.json"), load("expected.json"));
    assert_eq!(cases.len(), expected.len(), "expected.json is stale: run `npm run oracle` in oracle/");
    let mut wrong = Vec::new();
    let mut total = 0;
    for (c, e) in cases.iter().zip(&expected) {
        let name = s(&c["name"]);
        let options = I18nOptions::read(c.get("options"));
        let source = s(&c["source"]);
        let files = c["files"].as_array().unwrap();
        let mut ns: Vec<String> = Vec::new();
        for f in files {
            let n = s(&f["ns"]).to_string();
            if !ns.contains(&n) {
                ns.push(n);
            }
        }
        let mut engine = Engine::new(&options, source, ns);
        for f in files {
            engine.add(s(&f["lng"]), s(&f["ns"]), f["table"].as_object().unwrap());
        }
        let calls = c.get("calls").and_then(Value::as_array).cloned().unwrap_or_default();
        assert_eq!(calls.len(), e["calls"].as_array().unwrap().len(), "{name}: expected.json is stale");
        for (call, want) in calls.iter().zip(e["calls"].as_array().unwrap()) {
            total += 1;
            let values = call.get("values").and_then(Value::as_object).cloned().unwrap_or_default();
            let got = engine.render(s(&call["lng"]), s(&call["ns"]), s(&call["key"]), &values);
            if got != s(want) {
                wrong.push(format!("{name}: {} {} {:?} → {got:?}, i18next {want}", s(&call["lng"]), s(&call["key"]), values));
            }
        }
        let fallback = options.fallback_lng.clone().unwrap_or_else(|| FallbackLng::List(vec![source.into()]));
        let langs = c.get("hierarchy").and_then(Value::as_array).cloned().unwrap_or_default();
        assert_eq!(langs.len(), e["hierarchy"].as_array().unwrap().len(), "{name}: expected.json is stale");
        for (l, want) in langs.iter().zip(e["hierarchy"].as_array().unwrap()) {
            total += 1;
            let got = resolve_hierarchy(s(l), Some(&fallback));
            let want: Vec<&str> = want.as_array().unwrap().iter().map(s).collect();
            if got != want {
                wrong.push(format!("{name}: hierarchy {} → {got:?}, i18next {want:?}", s(l)));
            }
        }
    }
    assert!(wrong.is_empty(), "{} of {total} differ from i18next:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn formats_as_intl_does() {
    let (cases, expected) = (load("formats.json"), load("formats.expected.json"));
    let known = std::fs::read_to_string(format!("{}/tests/oracle/formats.known.txt", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let known: Vec<&str> = known.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    assert_eq!(cases.len(), expected.len(), "formats.expected.json is stale: run `npm run oracle` in oracle/");
    let mut wrong = Vec::new();
    let mut fixed = Vec::new();
    let mut total = 0;
    for (c, e) in cases.iter().zip(&expected) {
        let files = c["files"].as_array().unwrap();
        let mut engine = Engine::new(&I18nOptions::read(c.get("options")), s(&c["source"]), vec!["translation".into()]).with_formats(Box::new(Intl));
        for f in files {
            engine.add(s(&f["lng"]), s(&f["ns"]), f["table"].as_object().unwrap());
        }
        let calls = c["calls"].as_array().unwrap();
        assert_eq!(calls.len(), e["calls"].as_array().unwrap().len(), "formats.expected.json is stale");
        for (call, want) in calls.iter().zip(e["calls"].as_array().unwrap()) {
            total += 1;
            let values = call["values"].as_object().cloned().unwrap_or_default();
            let got = engine.render(s(&call["lng"]), s(&call["ns"]), s(&call["key"]), &values);
            let id = format!("{} {} {}", s(&call["lng"]), s(&call["key"]), Value::Object(values));
            let is_known = known.contains(&id.as_str());
            if got != s(want) && !is_known {
                wrong.push(format!("{id} → {got:?}, Intl {want:?}"));
            } else if got == s(want) && is_known {
                fixed.push(id);
            }
        }
    }
    assert!(fixed.is_empty(), "now formatted as Intl does; take these out of formats.known.txt:\n{}", fixed.join("\n"));
    assert!(wrong.is_empty(), "{} of {total} differ from Intl:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn writes_files_as_json_stringify_does() {
    let (texts, expected) = (load("roundtrip.json"), load("roundtrip.expected.json"));
    assert_eq!(texts.len(), expected.len(), "roundtrip.expected.json is stale: run `npm run oracle` in oracle/");
    let mut wrong = Vec::new();
    for (text, want) in texts.iter().zip(&expected) {
        let (table, format) = translationcraft_core::resources::read_table(s(text), Some(".")).unwrap();
        let got = translationcraft_core::resources::write_table(&table, &format);
        if got != s(want) {
            wrong.push(format!("{:?}\n  got  {got:?}\n  want {:?}", s(text), s(want)));
        }
    }
    assert!(wrong.is_empty(), "{} of {} differ from JSON.stringify:\n{}", wrong.len(), texts.len(), wrong.join("\n"));
}
