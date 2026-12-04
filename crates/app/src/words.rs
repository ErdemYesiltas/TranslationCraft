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
        project: "editor.project" = "Project";
        recent: "welcome.recent" = "Recent";
        key_count: count "editor.keyCount" = "{n} key" | "{n} keys";
        language_count: count "editor.languageCount" = "{n} language" | "{n} languages";
        keys: "editor.keys" = "Keys";
        key: "editor.key" = "Key";
        source: "editor.source" = "Source";
        translation: "editor.translation" = "Translation";
        status: "editor.status" = "Status";
        nothing: "editor.nothing" = "No keys here";
        welcome: "welcome.title" = "Open a folder of i18next translation files";
        welcome_more: "welcome.more" = "TranslationCraft reads every JSON file under it, by language and namespace, and saves only what you change.";
        preview: "preview.title" = "Preview";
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
        ai_title: "ai.title" = "AI translation";
        provider: "ai.provider" = "Provider";
        endpoint: "ai.endpoint" = "Endpoint";
        model: "ai.model" = "Model";
        models: "ai.models" = "Models the provider lists";
        api_key: "ai.key" = "API key";
        key_saved: "ai.keySaved" = "Saved in the keychain; type to replace it";
        key_local: "ai.keyLocal" = "Not needed for a server on this machine";
        test: "ai.test" = "Test";
        close: "ai.close" = "Close";
        works: "ai.works" = "The connection works.";
        stays: "ai.stays" = "Texts stay on this machine.";
        goes_to: template "ai.goesTo" = "Texts are sent to {host}.";
        translate_key: "ai.translateKey" = "Translate with AI";
        translate_missing: "ai.translateMissing" = "Translate missing";
        set_up: "ai.setUp" = "Set up AI translation first.";
        translating: template "ai.translating" = "Translating {done}/{total}";
        stop: "ai.stop" = "Stop";
        suggestions: template "ai.suggestions" = "AI suggestions for {language}";
        review_hint: "ai.reviewHint" = "Edit what needs it, untick what you don't want, then apply.";
        take: "ai.take" = "Use";
        discard: "ai.discard" = "Discard";
        changed: "ai.changed" = "Changed since; applying replaces it.";
        apply: count "ai.apply" = "Apply {n} text" | "Apply {n} texts";
        failed: count "ai.failed" = "{n} text got no usable translation" | "{n} texts got no usable translation";
        done: template "editor.done" = "{percent}% done";
        problem_marks: template "problem.marks" = "Variables {found}; the source has {wanted}.";
        problem_tags: template "problem.tags" = "Tags {found}; the source has {wanted}.";
        problem_double: "problem.double" = "A double space the source doesn't have.";
        problem_edges: "problem.edges" = "A space at the start or end that the source doesn't have, or the other way round.";
        problem_glued: "problem.glued" = "A suffix glued to a variable breaks when the value changes; rebuild the sentence.";
        problem_nesting: template "problem.nesting" = "Nests {found}, which isn't a key: i18next shows the key itself.";
        problem_syntax: template "problem.syntax" = "Not ICU MessageFormat: {found}.";
        problem_forms: template "problem.forms" = "Plural cases this language has are missing: {found}.";
        problem_terms: template "problem.terms" = "Not in the glossary's words: {found} → {wanted}.";
        none: "problem.none" = "none";
        glossary: "guide.glossary" = "Glossary";
        guide: "guide.title" = "Translation Guide";
        guide_terms: count "guide.terms" = "{n} glossary term for this language" | "{n} glossary terms for this language";
        guide_style: "guide.style" = "Style only: no glossary for this language";
        no_guide: "guide.none" = "Choose a SKILL.md: the AI follows it, and glossary/<language>.tsv beside it is checked.";
        guide_choose: "guide.choose" = "Choose…";
        guide_title: "guide.pickTitle" = "Choose a Translation Guide";
        guide_filter: "guide.filter" = "Markdown";
        guide_remove: "guide.remove" = "Remove";
        guide_chosen: "guide.chosen" = "Picked";
        guide_found: "guide.found" = "Found";
        unsaved: count "editor.unsaved" = "{n} file unsaved" | "{n} files unsaved";
        skipped: count "editor.skipped" = "{n} file left out" | "{n} files left out";
        saved: count "editor.saved" = "{n} file saved" | "{n} files saved";
        icu: "format.icu" = "ICU MessageFormat";
        looks_icu: "format.looksIcu" = "These texts look like ICU MessageFormat.";
        read_as_icu: "format.readAsIcu" = "Read as ICU";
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
