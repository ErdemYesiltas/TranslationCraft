mod commands;
mod doc;
mod history;
mod rows;
mod words;

use commands::AppCommand;
use craft::behavior::placement::Defaults;
use craft::behavior::{ColumnKey, ColumnWidth, IconId, Selection, keyed};
use craft::host::{AppInfo, Host, PickId, PickRequest, Picked, Wake};
use craft::theme::variant::Tone;
use craft::ui::bars::{Bar, BarKind};
use craft::ui::buttons::{Button, IconButton};
use craft::ui::choice::{Checkbox, Segmented};
use craft::ui::contract::{
    Bind, BodyCx, ColumnSpec, CommandSet as _, Entry, Gap, LeastWidth, Pad, Props as _, Scroll, SelectMode, Show as _, ShowCollection as _,
    ShowContainer as _, Sizing,
};
use craft::ui::display::{Divider, Text};
use craft::ui::layout_components::{Row as Line, Stack};
use craft::ui::list::{CellStatus, List, ListRow};
use craft::ui::runtime::env::{Env, RootEnv, WindowKey};
use craft::ui::runtime::frame::{FrameInput, FrameOutput};
use craft::ui::shell::app::{AppSpec, ShellApp, run};
use craft::ui::shell::embed::CloseDecision;
use craft::ui::shell::{AppShell, Slot, SlotSize};
use craft::ui::style::{TypeRole, Variant};
use craft::ui::table::Table;
use craft::ui::text::TextField;
use doc::Doc;
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle};
use rows::{Cache, Filter};
use std::path::PathBuf;
use std::sync::Arc;
use translationcraft_core::engine::Engine;
use translationcraft_core::plurals::{Category, select};
use translationcraft_core::project::{View, delete_key, engine_of, set_text, split_id, toggle_identical};
use translationcraft_core::status::{Status, is_identical, problems_of, source_text};
use words::Words;

const INFO: AppInfo = AppInfo { id: "translationcraft", name: "TranslationCraft", version: env!("CARGO_PKG_VERSION") };

const KEY: ColumnKey = ColumnKey::new("key");
const SOURCE: ColumnKey = ColumnKey::new("source");
const TEXT: ColumnKey = ColumnKey::new("text");
const STATUS: ColumnKey = ColumnKey::new("status");

/// No parent window: the macOS Open panels stand on their own.
struct NoWindow;

impl HasWindowHandle for NoWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}

impl HasDisplayHandle for NoWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}

/// The text box of the key being edited: which text it holds, so a pick of another key reloads it.
#[derive(Default)]
struct Draft {
    lng: String,
    id: String,
    text: String,
}

#[derive(Default)]
struct State {
    doc: Option<Doc>,
    language: String,
    query: String,
    filter: Filter,
    keys: Selection<String>,
    languages: Selection<String>,
    draft: Draft,
    cache: Cache,
    engine: Option<(u64, Engine)>,
    message: Option<String>,
    pick: Option<PickId>,
    open_asked: bool,
}

struct App {
    state: State,
    root: RootEnv,
    host: Arc<Host>,
    panels: craft::dialogs::service::FilePanels,
}

impl App {
    fn new(ctx: &craft::egui::Context, start: Option<PathBuf>) -> Self {
        let wake_ctx = ctx.clone();
        let (files, panels) = craft::dialogs::service::FileService::new(Wake::new(move || wake_ctx.request_repaint()));
        let host = Host::builder(INFO).files(Arc::new(files)).build();
        host.clone().install(ctx);
        let mut state = State::default();
        if let Some(folder) = start {
            open(&mut state, folder);
        }
        App { state, root: RootEnv::default(), host: Arc::new(host), panels }
    }

    fn run(&mut self, command: AppCommand) {
        let s = &mut self.state;
        match command {
            AppCommand::OpenFolder => s.open_asked = true,
            AppCommand::Save => save(s),
            AppCommand::Undo => {
                if let Some(doc) = &mut s.doc {
                    report(s.message.get_or_insert_default(), doc.undo());
                }
            }
            AppCommand::Redo => {
                if let Some(doc) = &mut s.doc {
                    report(s.message.get_or_insert_default(), doc.redo());
                }
            }
        }
    }
}

fn report<E: std::fmt::Display>(message: &mut String, result: Result<(), E>) {
    if let Err(e) = result {
        *message = e.to_string();
    }
}

fn open(s: &mut State, folder: PathBuf) {
    match Doc::open(&folder) {
        Ok(doc) => {
            s.language = doc.view().languages.iter().find(|l| **l != doc.view().source).cloned().unwrap_or_else(|| doc.view().source.clone());
            s.languages = Selection::single(s.language.clone());
            s.keys = Selection::default();
            s.draft = Draft::default();
            s.cache = Cache::default();
            s.engine = None;
            s.message = None;
            s.doc = Some(doc);
        }
        Err(e) => s.message = Some(format!("{}: {e}", folder.display())),
    }
}

fn save(s: &mut State) {
    let Some(doc) = &mut s.doc else { return };
    s.message = Some(match doc.save() {
        Ok(n) => format!("{n} saved"),
        Err(e) => e.to_string(),
    });
}

impl ShellApp for App {
    fn frame_input(&mut self) -> FrameInput {
        FrameInput::new(self.root.clone()).host(Arc::clone(&self.host))
    }

    fn output(&mut self, output: FrameOutput) {
        for fired in output.fired {
            if let Some(c) = AppCommand::from_ref(&fired.command) {
                self.run(c);
            }
        }
    }

    fn logic(&mut self, _ctx: &craft::egui::Context) {
        let s = &mut self.state;
        if std::mem::take(&mut s.open_asked) && s.pick.is_none() {
            s.pick = Some(self.host.files().pick(PickRequest::folder("project").title("Open Folder")));
        }
        if let Some(answer) = s.pick.and_then(|id| self.host.files().take_answer(id)) {
            s.pick = None;
            match answer {
                Picked::Paths(paths) => {
                    if let Some(folder) = paths.into_iter().next() {
                        open(s, folder);
                    }
                }
                Picked::Unavailable(why) | Picked::Failed(why) => s.message = Some(why),
                _ => {}
            }
        }
    }

    fn close_requested(&mut self) -> CloseDecision {
        CloseDecision::Close
    }

    fn ui(&mut self, ui: &mut craft::egui::Ui) {
        let has_doc = self.state.doc.is_some();
        AppShell::new(WindowKey::main())
            .window_title("TranslationCraft")
            .options_bar(true, |_| None, |ui, _, s: &mut State| toolbar(ui, s))
            .start(
                Slot::new("languages").size(SlotSize::Content).visible(has_doc).label("Languages"),
                |_| None,
                |ui, _, s: &mut State| languages(ui, s),
            )
            .end(
                Slot::new("inspector").size(SlotSize::Content).visible(has_doc).label("Inspector"),
                |_| None,
                |ui, _, s: &mut State| inspector(ui, s),
            )
            .status(true, |_| None, |ui, _, s: &mut State| status_bar(ui, s))
            .body_label("Keys")
            .body(|ui, cx, s: &mut State| body(ui, cx, s))
            .show(ui, &mut self.state);
        self.panels.pump(None::<&NoWindow>);
    }
}

fn toolbar(ui: &mut craft::egui::Ui, s: &mut State) {
    let w = Env::of(ui).words::<Words>();
    let filters = [
        Entry::new(Filter::All, w.all.clone()),
        Entry::new(Filter::ToFix, w.to_fix.clone()),
        Entry::new(Filter::Problems, w.problems.clone()),
        Entry::new(Filter::Missing, w.missing.clone()),
    ];
    let (can_undo, can_redo, unsaved) =
        s.doc.as_ref().map_or((false, false, false), |d| (d.history().can_undo(), d.history().can_redo(), !d.unsaved().is_empty()));
    let _ = Bar::new("Tools", BarKind::Options)
        .trailing(|ui, _| {
            if s.doc.is_some() {
                TextField::search(w.find.clone(), Bind::bound(&mut s.query)).placeholder(w.find_hint.clone()).show(ui);
            }
        })
        .show(ui, |ui, _| {
            IconButton::command(IconId::new("folder_open"), AppCommand::OpenFolder).show(ui);
            IconButton::command(IconId::new("save"), AppCommand::Save).enabled(unsaved).show(ui);
            Divider::vertical().show(ui);
            IconButton::command(IconId::new("undo"), AppCommand::Undo).enabled(can_undo).show(ui);
            IconButton::command(IconId::new("redo"), AppCommand::Redo).enabled(can_redo).show(ui);
            if s.doc.is_some() {
                Divider::vertical().show(ui);
                Segmented::new(w.show.clone(), Bind::bound(&mut s.filter), &filters).show(ui);
            }
        });
}

fn status_word(w: &Words, s: Status) -> craft::ui::runtime::env::Label {
    match s {
        Status::Ok => w.st_ok.clone(),
        Status::Fallback => w.st_fallback.clone(),
        Status::Missing => w.st_missing.clone(),
        Status::Same => w.st_same.clone(),
        Status::Problem => w.st_problem.clone(),
        Status::Extra => w.st_extra.clone(),
    }
}

fn tone_of(s: Status) -> Tone {
    match s {
        Status::Ok => Tone::Good,
        Status::Fallback => Tone::Info,
        Status::Missing | Status::Same => Tone::Warn,
        Status::Problem => Tone::Bad,
        Status::Extra => Tone::Neutral,
    }
}

fn languages(ui: &mut craft::egui::Ui, s: &mut State) {
    let Some(doc) = &s.doc else { return };
    let w = Env::of(ui).words::<Words>();
    s.cache.update(doc.revision(), doc.view(), &s.language, &s.query, s.filter);
    let langs = &s.cache.languages;
    let source = doc.view().source.clone();
    Stack::new().width(LeastWidth::SideMenu).sizing(Sizing::FillHeight).pad(Pad::Tight).show(ui, |ui, _| {
        Text::new(w.languages.clone()).role(TypeRole::SectionCaption).show(ui);
        let items = keyed(langs, |l: &rows::LangRow| l.code.clone());
        List::<String>::new(w.languages.clone()).select(SelectMode::Single).sizing(Sizing::Fill).selection(Bind::bound(&mut s.languages)).show_items(
            ui,
            &items,
            &mut |code, _| {
                let row = langs.iter().find(|l| l.code == *code);
                let trailing = match row {
                    Some(_) if *code == source => w.source.clone(),
                    Some(l) => w.done.fill(&[("percent", &l.counts.done().to_string())]).into(),
                    None => String::new().into(),
                };
                ListRow::new(code.clone()).trailing(trailing)
            },
        );
    });
    if let Some(lead) = s.languages.lead.clone().filter(|l| *l != s.language) {
        s.language = lead;
    }
}

fn body(ui: &mut craft::egui::Ui, _cx: &mut BodyCx<'_>, s: &mut State) {
    let w = Env::of(ui).words::<Words>();
    let Some(doc) = &s.doc else {
        Stack::new().fill().pad(Pad::Page).gap(Gap::Section).show(ui, |ui, _| {
            Text::new(w.welcome.clone()).role(TypeRole::Heading).show(ui);
            Text::new(w.welcome_more.clone()).show(ui);
            if Button::new(w.open_folder.clone()).variant(Variant::PRIMARY).show(ui).clicked() {
                s.open_asked = true;
            }
            if let Some(m) = &s.message {
                Text::new(m.clone()).tone(Tone::Bad).show(ui);
            }
        });
        return;
    };
    let view = doc.view();
    s.cache.update(doc.revision(), view, &s.language, &s.query, s.filter);
    let rows = &s.cache.rows;
    let lng = s.language.clone();
    let columns = vec![
        ColumnSpec::new(KEY, w.key.clone(), ColumnWidth::Content).resizable(),
        ColumnSpec::new(SOURCE, w.source.clone(), ColumnWidth::Content).resizable(),
        ColumnSpec::new(TEXT, w.translation.clone(), ColumnWidth::Content).resizable(),
        ColumnSpec::new(STATUS, w.status.clone(), ColumnWidth::Controls(4.0)),
    ];
    let items = keyed(rows, |r: &rows::Row| r.id.clone());
    Table::<String>::new(w.keys.clone(), columns).striped(true).empty(w.nothing.clone()).selection(Bind::bound(&mut s.keys)).show_items(
        ui,
        &items,
        &mut |id, icx| {
            let status = rows.iter().find(|r| r.id == *id).map_or(Status::Extra, |r| r.status);
            ListRow::new(split_id(id).1.to_string())
                .cells(icx.cells())
                .striped(icx.row.striped)
                .cell(SOURCE, source_text(view, id).to_string())
                .cell(TEXT, view.text(&lng, id).unwrap_or_default().to_string())
                .cell_status(STATUS, CellStatus::new(tone_of(status), status_word(&w, status)))
        },
    );
}

/// A count that reads as `category` in `lng`, for the preview of a plural form.
fn sample_count(lng: &str, category: Category, ordinal: bool) -> f64 {
    (0..200).map(f64::from).find(|n| select(lng, *n, ordinal) == category).unwrap_or(1.0)
}

fn preview(view: &View, engine: &Engine, lng: &str, id: &str) -> String {
    let (ns, key) = split_id(id);
    let mut values = translationcraft_core::engine::Opts::new();
    let key = match view.plurals.form(id) {
        Some(p) => {
            values.insert("count".into(), sample_count(lng, p.category, p.ordinal).into());
            if p.ordinal {
                values.insert("ordinal".into(), true.into());
            }
            split_id(&p.base).1.to_string()
        }
        None => key.to_string(),
    };
    engine.render(lng, ns, &key, &values)
}

fn inspector(ui: &mut craft::egui::Ui, s: &mut State) {
    let Some(doc) = &mut s.doc else { return };
    let w = Env::of(ui).words::<Words>();
    let lng = s.language.clone();
    let Some(id) = s.keys.lead.clone() else {
        Stack::new().width(LeastWidth::DockColumn).pad(Pad::Regular).show(ui, |ui, _| {
            Text::new(w.pick_key.clone()).shade(craft::ui::display::Shade::Muted).show(ui);
        });
        return;
    };
    if s.draft.id != id || s.draft.lng != lng {
        s.draft = Draft { lng: lng.clone(), id: id.clone(), text: doc.view().text(&lng, &id).unwrap_or_default().to_string() };
    }
    let revision = doc.revision();
    if s.engine.as_ref().is_none_or(|(r, _)| *r != revision) {
        s.engine = Some((revision, engine_of(doc.project())));
    }
    let mut edited = false;
    let mut toggle = false;
    let mut delete = false;
    let is_source = lng == doc.view().source;
    Stack::new().width(LeastWidth::DockColumn).sizing(Sizing::FillHeight).pad(Pad::Regular).gap(Gap::Stack).scroll(Scroll::vertical()).show(
        ui,
        |ui, _| {
            let view = doc.view();
            Text::new(split_id(&id).1.to_string()).role(TypeRole::Title).show(ui);
            Text::new(split_id(&id).0.to_string()).shade(craft::ui::display::Shade::Muted).show(ui);
            if !is_source {
                Text::new(w.source.clone()).role(TypeRole::SectionCaption).show(ui);
                Text::new(source_text(view, &id).to_string()).show(ui);
            }
            Text::new(w.translation.clone()).role(TypeRole::SectionCaption).show(ui);
            let response = TextField::new(w.translation.clone(), Bind::bound(&mut s.draft.text)).lines(4).wraps().sizing(Sizing::FillWidth).show(ui);
            edited = response.events.committed().is_some() || s.draft.text != view.text(&lng, &id).unwrap_or_default();
            for p in problems_of(view, &lng, &id, Some(&s.draft.text)) {
                let text = match (&p.found, &p.wanted) {
                    (Some(f), Some(wnt)) => format!("{:?}: {f} → {wnt}", p.kind),
                    (Some(f), None) => format!("{:?}: {f}", p.kind),
                    _ => format!("{:?}", p.kind),
                };
                Text::new(text).tone(Tone::Bad).show(ui);
            }
            if let Some((_, engine)) = &s.engine {
                Text::new(w.preview.clone()).role(TypeRole::SectionCaption).show(ui);
                Text::new(preview(view, engine, &lng, &id)).show(ui);
            }
            if !is_source {
                let mut on = is_identical(view, &lng, &id);
                toggle = Checkbox::new(Bind::bound(&mut on)).label(w.same_on_purpose.clone()).show(ui).events.committed().is_some();
            }
            Line::new().gap(Gap::Row).show(ui, |ui, _| {
                delete = Button::new(w.delete_key.clone()).variant(Variant::DANGER).show(ui).clicked();
            });
        },
    );
    let message = s.message.get_or_insert_default();
    if edited && s.draft.text != doc.view().text(&lng, &id).unwrap_or_default() {
        let text = (!s.draft.text.is_empty()).then(|| s.draft.text.clone());
        report(message, doc.edit(&format!("text {lng} {id}"), |p| set_text(p, &lng, &id, text.as_deref())));
    }
    if toggle {
        report(message, doc.edit("identical", |p| Ok(toggle_identical(p, &lng, &id))));
    }
    if delete {
        report(message, doc.edit("delete", |p| Ok(delete_key(p, &id))));
        s.keys = Selection::default();
    }
    if s.message.as_deref() == Some("") {
        s.message = None;
    }
}

fn status_bar(ui: &mut craft::egui::Ui, s: &mut State) {
    let env = Env::of(ui);
    let w = env.words::<Words>();
    let _ = Bar::new("Status", BarKind::Status).show(ui, |ui, _| {
        if let Some(doc) = &s.doc {
            Text::new(doc.project().name.clone()).show(ui);
            if !doc.skipped.is_empty() {
                let n = doc.skipped.len() as u64;
                Text::new(w.skipped.text(n, &env.format().integer(n))).shade(craft::ui::display::Shade::Muted).show(ui);
            }
            Divider::vertical().show(ui);
            if let Some(l) = s.cache.languages.iter().find(|l| l.code == s.language) {
                Text::new(format!("{} · {}", l.code, w.done.fill(&[("percent", &l.counts.done().to_string())]))).show(ui);
            }
            let n = doc.unsaved().len() as u64;
            if n > 0 {
                Divider::vertical().show(ui);
                Text::new(w.unsaved.text(n, &env.format().integer(n))).tone(Tone::Warn).show(ui);
            }
        }
        if let Some(m) = &s.message {
            Divider::vertical().show(ui);
            Text::new(m.clone()).show(ui);
        }
    });
}

fn main() {
    let start = std::env::args_os().nth(1).map(PathBuf::from);
    let spec = AppSpec::new("translationcraft", "TranslationCraft", Defaults::new([1360.0, 860.0], [900.0, 560.0]));
    if let Err(e) = run(spec, move |ctx| App::new(ctx, start)) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
