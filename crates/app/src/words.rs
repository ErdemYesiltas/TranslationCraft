craft::ui::words! {
    pub struct Words {
        open_folder: "editor.openFolder" = "Open Folder…";
        open_title: "editor.openTitle" = "Open a Folder of Translations";
        save: "editor.save" = "Save";
        undo: "editor.undo" = "Undo";
        redo: "editor.redo" = "Redo";
        find: "editor.find" = "Find";
        find_hint: "editor.findHint" = "Words, \"a phrase\", -not, key: source: text:";
        show: "editor.show" = "Show";
        all: "editor.all" = "All";
        to_fix: "editor.toFix" = "To fix";
        problems: "editor.problems" = "Problems";
        missing: "editor.missing" = "Missing";
        languages: "editor.languages" = "Languages";
        keys: "editor.keys" = "Keys";
        key: "editor.key" = "Key";
        source: "editor.source" = "Source";
        translation: "editor.translation" = "Translation";
        status: "editor.status" = "Status";
        nothing: "editor.nothing" = "No keys here";
        welcome: "welcome.title" = "Open a folder of i18next translation files";
        welcome_more: "welcome.more" = "TranslationCraft reads every JSON file under it, by language and namespace, and saves only what you change.";
        preview: "preview.title" = "i18next output";
        same_on_purpose: "inspector.sameOnPurpose" = "Same as the source on purpose";
        delete_key: "inspector.deleteKey" = "Delete key";
        pick_key: "inspector.pickKey" = "Pick a key to translate it";
        add_key: "add.title" = "Add key";
        namespace: "add.namespace" = "Namespace";
        key_hint: "add.keyHint" = "key.path";
        source_text: "add.sourceText" = "Text in the source language";
        plural: "add.plural" = "Plural";
        add: "add.add" = "Add";
        cancel: "add.cancel" = "Cancel";
        taken: "add.taken" = "This key already exists.";
        add_language: "language.add" = "Add language";
        language_hint: "language.hint" = "Language code, like de or pt-BR";
        language_bad: "language.bad" = "Not a language code.";
        language_taken: "language.taken" = "This language is already here.";
        make_source: "language.makeSource" = "Make source language";
        no_context: "preview.noContext" = "No context";
        list_hint: "preview.listHint" = "a, b, c";
        date_hint: "preview.dateHint" = "YYYY-MM-DD";
        system: "settings.system" = "System language";
        interface: "settings.interface" = "Interface language";
        done: template "editor.done" = "{percent}% done";
        problem_marks: template "problem.marks" = "Variables {found}; the source has {wanted}.";
        problem_tags: template "problem.tags" = "Tags {found}; the source has {wanted}.";
        problem_double: "problem.double" = "A double space the source doesn't have.";
        problem_edges: "problem.edges" = "A space at the start or end that the source doesn't have, or the other way round.";
        problem_glued: "problem.glued" = "A suffix glued to a variable breaks when the value changes; rebuild the sentence.";
        problem_nesting: template "problem.nesting" = "Nests {found}, which isn't a key: i18next shows the key itself.";
        none: "problem.none" = "none";
        unsaved: count "editor.unsaved" = "{n} file unsaved" | "{n} files unsaved";
        skipped: count "editor.skipped" = "{n} file left out" | "{n} files left out";
        saved: count "editor.saved" = "{n} file saved" | "{n} files saved";
        st_ok: "status.ok" = "Done";
        st_fallback: "status.fallback" = "Falls back";
        st_missing: "status.missing" = "Missing";
        st_same: "status.same" = "Same as source";
        st_problem: "status.problem" = "Problem";
        st_extra: "status.extra" = "Extra";
    }
}

#[cfg(test)]
mod tests {
    use super::Words;
    use craft::i18n::{I18n, WordSet};

    #[test]
    fn turkish_has_every_word() {
        let (i18n, problems) = I18n::new(crate::CRAFT_I18N, crate::CRAFT_I18N_OFFERED);
        assert!(problems.is_empty(), "{problems:?}");
        let bad: Vec<String> = i18n.check_all().into_iter().filter(|p| !p.contains("/common")).collect();
        assert!(bad.is_empty(), "{bad:?}");
        let tr = i18n.from_code("tr").unwrap();
        for w in Words::WORDS.iter().filter(|w| !Words::COUNTS.iter().any(|c| c.word == **w)) {
            assert!(i18n.get(tr, "", w.english).is_some(), "no Turkish for {:?}", w.english);
        }
        for c in Words::COUNTS {
            let source = format!("{}|{}", c.one, c.word.english);
            assert!(i18n.get(tr, "@plural", &source).is_some(), "no Turkish for {source:?}");
        }
    }
}
