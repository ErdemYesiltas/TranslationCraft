craft::ui::words! {
    pub struct Words {
        open_folder: "editor.openFolder" = "Open Folder…";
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
        preview: "preview.title" = "Preview";
        same_on_purpose: "inspector.sameOnPurpose" = "Same as the source on purpose";
        delete_key: "inspector.deleteKey" = "Delete key";
        pick_key: "inspector.pickKey" = "Pick a key to translate it";
        done: template "editor.done" = "{percent}% done";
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
