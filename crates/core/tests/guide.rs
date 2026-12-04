#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use translationcraft_core::ai::{items_for, prompt};
use translationcraft_core::checks::Kind;
use translationcraft_core::project::{open_project, view_of};
use translationcraft_core::status::{Status, problems_of, status_of};

fn files(tr: &str) -> Vec<(String, String)> {
    vec![
        ("game/locales/en/common.json".into(), r#"{"won": "You won {{n}} FREE SPINS", "buy": "BUY BONUS"}"#.into()),
        ("game/locales/tr/common.json".into(), tr.into()),
        ("game/translationcraft/SKILL.md".into(), "---\nname: game\n---\nAddress the player formally.".into()),
        ("game/translationcraft/glossary/tr.tsv".into(), "Free Spins\tFREESPİN|Freespin\nBuy Bonus\tBONUS SATIN AL\n".into()),
    ]
}

#[test]
fn a_translation_that_leaves_the_glossary_is_a_problem() {
    let (project, skipped) = open_project(&files(r#"{"won": "{{n}} ÜCRETSİZ DÖNÜŞ kazandınız", "buy": "BONUS SATIN AL"}"#), "x");
    assert!(skipped.is_empty(), "{skipped:?}");
    let v = view_of(&project, None).unwrap();
    let won = problems_of(&v, "tr", "common:won", None);
    assert_eq!(won.len(), 1);
    assert_eq!((won[0].kind, won[0].found.as_deref(), won[0].wanted.as_deref()), (Kind::Terms, Some("Free Spins"), Some("FREESPİN / Freespin")));
    assert_eq!(status_of(&v, "tr", "common:won", None), Status::Problem);
    assert!(problems_of(&v, "tr", "common:won", Some("{{n}} FREESPİN KAZANDINIZ")).is_empty());
    assert!(problems_of(&v, "tr", "common:buy", None).is_empty());
    assert!(problems_of(&v, "en", "common:won", None).is_empty());
}

#[test]
fn the_model_gets_the_terms_and_the_guide() {
    let (project, _) = open_project(&files("{}"), "x");
    let v = view_of(&project, None).unwrap();
    let items = items_for(&v, "tr", &["common:won".to_string()]);
    assert_eq!(items[0].terms, [("Free Spins".to_string(), "FREESPİN / Freespin".to_string())]);
    let p = prompt(&items, "en", "tr", &[], false, &v.guide.style);
    assert!(p.contains("\"Free Spins\": \"FREESPİN / Freespin\""), "{p}");
    assert!(p.contains("<guide>\nAddress the player formally.\n</guide>"), "{p}");
    assert!(!p.contains("name: game"));
}
