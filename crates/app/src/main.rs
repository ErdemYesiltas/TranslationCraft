mod ai;
mod commands;
mod doc;
mod history;
mod prefs;
mod preview;
mod rows;
mod words;

use commands::AppCommand;
use craft::behavior::placement::Defaults;
use craft::behavior::{ColumnKey, ColumnWidth, IconId, Selection, keyed};
use craft::host::{AppInfo, Host, PickId, PickRequest, Picked, Wake};
use craft::i18n::{I18n, Lang};
use craft::settings::{Location, SettingsStore};
use craft::theme::variant::{Emphasis, Tone};
use craft::ui::bars::{Bar, BarKind};
use craft::ui::buttons::{Button, IconButton};
use craft::ui::choice::{Checkbox, Segmented};
use craft::ui::contract::{
    Bind, BodyCx, ColumnSpec, CommandSet as _, Entry, Gap, LeastWidth, Pad, Props as _, Scroll, SelectMode, Show as _, ShowCollection as _,
    ShowContainer as _, Sizing, WrapWidth,
};
use craft::ui::display::{Badge, Divider, Elide, Progress, Shade, Text};
use craft::ui::layout_components::{Row as Line, Stack};
use craft::ui::list::{CellStatus, List, ListRow};
use craft::ui::notices::Notice;
use craft::ui::pickers::Select;
use craft::ui::runtime::env::{Env, RootEnv, WindowKey};
use craft::ui::runtime::frame::{FrameInput, FrameOutput};
use craft::ui::sections::Section;
use craft::ui::shell::app::{AppSpec, ShellApp, run};
use craft::ui::shell::embed::CloseDecision;
use craft::ui::shell::{AppShell, Slot, SlotSize};
use craft::ui::style::{Span, SurfaceKind, TypeRole, Variant};
use craft::ui::table::Table;
use craft::ui::text::TextField;
use doc::{Doc, GuideFrom};
use prefs::Prefs;
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle};
use rows::{Cache, Filter};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use translationcraft_core::checks::{Kind, Problem};
use translationcraft_core::engine::Engine;
use translationcraft_core::intl::{Intl, language_name};
use translationcraft_core::lang::{format_code, is_language};
use translationcraft_core::markup::runs_of;
use translationcraft_core::plurals::select;
use translationcraft_core::project::{View, add_key, add_language, delete_key, engine_of, id_of, set_source, set_text, split_id, toggle_identical};
use translationcraft_core::status::{Status, is_identical, problems_of, source_text, status_of};
use words::Words;

include!(concat!(env!("OUT_DIR"), "/craft_i18n.rs"));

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

/// The add-key form, open in the inspector's place.
#[derive(Default)]
struct NewKey {
    ns: String,
    key: String,
    text: String,
    plural: bool,
    taken: bool,
}

/// The last thing the status bar reports.
enum Message {
    Saved(u64),
    Failed(String),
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
    new_key: Option<NewKey>,
    new_language: String,
    language_error: Option<craft::ui::runtime::env::Label>,
    cache: Cache,
    engine: Option<(u64, Engine)>,
    inputs: preview::Inputs,
    message: Option<Message>,
    pick: Option<PickId>,
    open_asked: bool,
    guide_pick: Option<PickId>,
    guide_asked: bool,
    /// The translation guide picked for each project folder (`Prefs::guides`).
    guides: std::collections::BTreeMap<String, PathBuf>,
    /// The folder just opened, for the recent list.
    opened: Option<PathBuf>,
    /// The folders opened before, the last first.
    recent: Vec<PathBuf>,
    /// The interface language's code, empty for the system's, and the ones to pick from.
    ui_language: String,
    ui_languages: Vec<(String, String)>,
    ai: ai::Ai,
}

struct App {
    state: State,
    root: RootEnv,
    host: Arc<Host>,
    i18n: Arc<I18n>,
    prefs: SettingsStore<Prefs>,
    panels: craft::dialogs::service::FilePanels,
}

fn lang_of(i18n: &I18n, code: &str) -> Lang {
    if code.is_empty() { i18n.system_lang() } else { i18n.from_code(code).unwrap_or(Lang::EN) }
}

impl App {
    fn new(ctx: &craft::egui::Context, start: Option<PathBuf>) -> Self {
        craft::ui::fonts::OnDemandFonts::new(Arc::new(craft::ui::fonts::SystemCandidates), None).install(ctx);
        let wake_ctx = ctx.clone();
        let (files, panels) = craft::dialogs::service::FileService::new(Wake::new(move || wake_ctx.request_repaint()));
        let (i18n, problems) = craft::i18n::I18n::new(CRAFT_I18N, CRAFT_I18N_OFFERED);
        for p in problems {
            eprintln!("translations: {p}");
        }
        let i18n = Arc::new(i18n);
        let (prefs, _) = SettingsStore::<Prefs>::open(Location::Auto);
        let host = Host::builder(INFO).i18n(Arc::clone(&i18n)).lang(lang_of(&i18n, &prefs.get().language)).files(Arc::new(files)).build();
        host.clone().install(ctx);
        let mut state = State {
            ui_language: prefs.get().language.clone(),
            recent: prefs.get().recent.clone(),
            guides: prefs.get().guides.clone(),
            ui_languages: i18n.languages().into_iter().map(|l| (i18n.code(l).to_owned(), i18n.name(l).to_owned())).collect(),
            ..State::default()
        };
        state.ai.setup = prefs.get().ai.clone();
        let repaint = ctx.clone();
        state.ai.wake = Arc::new(move || repaint.request_repaint());
        if let Some(folder) = start.or_else(|| prefs.get().recent.first().filter(|f| f.is_dir()).cloned()) {
            open(&mut state, folder);
        }
        App { state, root: RootEnv::default(), host: Arc::new(host), i18n, prefs, panels }
    }
}

fn fire(s: &mut State, command: AppCommand) {
    match command {
        AppCommand::OpenFolder => s.open_asked = true,
        AppCommand::Save => save(s),
        AppCommand::AddKey => {
            if let Some(doc) = &s.doc {
                let ns = doc.view().namespaces.first().cloned().unwrap_or_default();
                s.new_key = Some(NewKey { ns, ..NewKey::default() });
            }
        }
        AppCommand::Undo => {
            if let Some(doc) = &mut s.doc {
                report(&mut s.message, doc.undo());
            }
        }
        AppCommand::Redo => {
            if let Some(doc) = &mut s.doc {
                report(&mut s.message, doc.redo());
            }
        }
        AppCommand::AiSettings => {
            s.new_key = None;
            s.ai.open_form();
        }
        AppCommand::TranslateMissing => {
            let Some(doc) = &s.doc else { return };
            let view = doc.view();
            if s.language == view.source {
                return;
            }
            let ids = view.ids.get(&s.language).map_or_else(Vec::new, |ids| {
                ids.iter().filter(|id| matches!(status_of(view, &s.language, id, None), Status::Missing | Status::Fallback)).cloned().collect()
            });
            s.ai.start(view, &s.language, ids);
        }
        AppCommand::IcuFormat => {
            if let Some(doc) = &mut s.doc {
                let edited = doc.edit("icu", |p| {
                    let mut p = p.clone();
                    p.options.icu = !p.options.icu;
                    Ok(p)
                });
                report(&mut s.message, edited);
            }
        }
    }
}

fn report<E: std::fmt::Display>(message: &mut Option<Message>, result: Result<(), E>) {
    if let Err(e) = result {
        *message = Some(Message::Failed(e.to_string()));
    }
}

fn open(s: &mut State, folder: PathBuf) {
    match Doc::open(&folder, s.guides.get(&folder.to_string_lossy().into_owned()).map(PathBuf::as_path)) {
        Ok(doc) => {
            s.language = doc.view().languages.iter().find(|l| **l != doc.view().source).cloned().unwrap_or_else(|| doc.view().source.clone());
            s.languages = Selection::single(s.language.clone());
            s.keys = Selection::default();
            if let Some(job) = s.ai.job.take() {
                job.cancel();
            }
            s.ai.review = None;
            s.draft = Draft::default();
            s.new_key = None;
            s.cache = Cache::default();
            s.engine = None;
            s.message = None;
            s.doc = Some(doc);
            s.opened = Some(folder);
        }
        Err(e) => s.message = Some(Message::Failed(format!("{}: {e}", folder.display()))),
    }
}

/// Takes `chosen` as the open project's guide, or goes back to the one found beside it.
fn use_guide(s: &mut State, chosen: Option<PathBuf>) {
    let Some(doc) = &mut s.doc else { return };
    let key = doc.folder.to_string_lossy().into_owned();
    match &chosen {
        Some(path) => s.guides.insert(key, path.clone()),
        None => s.guides.remove(&key),
    };
    let result = doc.set_guide(chosen.as_deref());
    s.cache = Cache::default();
    report(&mut s.message, result);
}

fn save(s: &mut State) {
    let Some(doc) = &mut s.doc else { return };
    s.message = Some(match doc.save() {
        Ok(n) => Message::Saved(n as u64),
        Err(e) => Message::Failed(e.to_string()),
    });
}

impl ShellApp for App {
    fn frame_input(&mut self) -> FrameInput {
        FrameInput::new(self.root.clone()).host(Arc::clone(&self.host))
    }

    fn output(&mut self, output: FrameOutput) {
        for fired in output.fired {
            if let Some(c) = AppCommand::from_ref(&fired.command) {
                fire(&mut self.state, c);
            }
        }
    }

    fn logic(&mut self, ctx: &craft::egui::Context) {
        let s = &mut self.state;
        if let Some(folder) = s.opened.take() {
            self.prefs.update(|p| p.opened(&folder));
            s.recent.clone_from(&self.prefs.get().recent);
        }
        if s.guides != self.prefs.get().guides {
            let guides = s.guides.clone();
            self.prefs.update(|p| p.guides = guides);
        }
        if s.ui_language != self.prefs.get().language {
            let code = s.ui_language.clone();
            self.prefs.update(|p| p.language.clone_from(&code));
            let host = self.host.with_lang(lang_of(&self.i18n, &code));
            host.clone().install(ctx);
            self.host = Arc::new(host);
        }
        if s.ai.setup != self.prefs.get().ai {
            let setup = s.ai.setup.clone();
            self.prefs.update(|p| p.ai = setup);
        }
        let _ = self.prefs.tick(std::time::Instant::now());
        if std::mem::take(&mut s.open_asked) && s.pick.is_none() {
            s.pick =
                Some(self.host.files().pick(PickRequest::folder("project").title(self.host.words().set::<Words>().open_title.as_str().to_owned())));
        }
        if std::mem::take(&mut s.guide_asked)
            && s.guide_pick.is_none()
            && let Some(doc) = &s.doc
        {
            let w = self.host.words().set::<Words>();
            let dir = doc.guide.path().and_then(Path::parent).unwrap_or(&doc.folder).to_path_buf();
            let request = PickRequest::open("guide").title(w.guide_title.as_str().to_owned()).filter(w.guide_filter.as_str().to_owned(), &["md"]);
            s.guide_pick = Some(self.host.files().pick(request.directory(dir)));
        }
        if let Some(answer) = s.guide_pick.and_then(|id| self.host.files().take_answer(id)) {
            s.guide_pick = None;
            match answer {
                Picked::Paths(paths) => {
                    if let Some(file) = paths.into_iter().next() {
                        use_guide(s, Some(file));
                    }
                }
                Picked::Unavailable(why) | Picked::Failed(why) => s.message = Some(Message::Failed(why)),
                _ => {}
            }
        }
        if let Some(answer) = s.pick.and_then(|id| self.host.files().take_answer(id)) {
            s.pick = None;
            match answer {
                Picked::Paths(paths) => {
                    if let Some(folder) = paths.into_iter().next() {
                        open(s, folder);
                    }
                }
                Picked::Unavailable(why) | Picked::Failed(why) => s.message = Some(Message::Failed(why)),
                _ => {}
            }
        }
    }

    fn close_requested(&mut self) -> CloseDecision {
        if let Err(e) = self.prefs.flush() {
            eprintln!("settings: {e}");
        }
        CloseDecision::Close
    }

    fn ui(&mut self, ui: &mut craft::egui::Ui) {
        shell(ui, &mut self.state);
        self.panels.pump(None::<&NoWindow>);
    }
}

fn shell(ui: &mut craft::egui::Ui, state: &mut State) {
    state.ai.poll(state.doc.as_ref().map(Doc::view));
    let has_doc = state.doc.is_some();
    AppShell::new(WindowKey::main())
        .window_title("TranslationCraft")
        .options_bar(true, |_| None, |ui, _, s: &mut State| toolbar(ui, s))
        .start(Slot::new("languages").size(SlotSize::Content).visible(has_doc).label("Languages"), |_| None, |ui, _, s: &mut State| languages(ui, s))
        .end(Slot::new("inspector").size(SlotSize::Content).visible(has_doc).label("Inspector"), |_| None, |ui, _, s: &mut State| inspector(ui, s))
        .status(true, |_| None, |ui, _, s: &mut State| status_bar(ui, s))
        .body_label("Keys")
        .body(|ui, cx, s: &mut State| body(ui, cx, s))
        .show(ui, state);
}

fn toolbar(ui: &mut craft::egui::Ui, s: &mut State) {
    let w = Env::of(ui).words::<Words>();
    let (can_undo, can_redo, unsaved) =
        s.doc.as_ref().map_or((false, false, false), |d| (d.history().can_undo(), d.history().can_redo(), !d.unsaved().is_empty()));
    let is_source = s.doc.as_ref().is_none_or(|d| d.view().source == s.language);
    let mut missing = false;
    let _ = Bar::new("Tools", BarKind::Options)
        .trailing(|ui, _| {
            if s.doc.is_some() {
                TextField::search(w.find.clone(), Bind::bound(&mut s.query)).placeholder(w.find_hint.clone()).show(ui);
                Divider::vertical().show(ui);
                IconButton::command(IconId::new("settings"), AppCommand::AiSettings).show(ui);
                if !is_source {
                    let ready = s.ai.setup.ready() && s.ai.job.is_none();
                    missing = Button::new(w.translate_missing.clone()).variant(Variant::PRIMARY).enabled(ready).show(ui).clicked();
                }
            }
        })
        .show(ui, |ui, _| {
            IconButton::command(IconId::new("folder_open"), AppCommand::OpenFolder).show(ui);
            IconButton::command(IconId::new("save"), AppCommand::Save).enabled(unsaved).show(ui);
            Divider::vertical().show(ui);
            IconButton::command(IconId::new("undo"), AppCommand::Undo).enabled(can_undo).show(ui);
            IconButton::command(IconId::new("redo"), AppCommand::Redo).enabled(can_redo).show(ui);
            Divider::vertical().show(ui);
            IconButton::command(IconId::new("plus"), AppCommand::AddKey).enabled(s.doc.is_some()).show(ui);
        });
    if missing {
        fire(s, AppCommand::TranslateMissing);
    }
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
    let Some(doc) = &mut s.doc else { return };
    let env = Env::of(ui);
    let w = env.words::<Words>();
    s.cache.update(doc.revision(), doc.view(), &s.language, &s.query, s.filter);
    let langs = &s.cache.languages;
    let source = doc.view().source.clone();
    let keys = langs.iter().find(|l| l.code == source).map_or(0, |l| l.counts.total) as u64;
    let (mut add, mut make_source, mut icu) = (false, false, false);
    let (mut choose_guide, mut drop_guide) = (false, false);
    Stack::new()
        .width(LeastWidth::SideMenu)
        .wrap_width(WrapWidth::Column)
        .sizing(Sizing::FillHeight)
        .pad(Pad::Regular)
        .gap(Gap::Stack)
        .header(|ui, _| {
            Text::new(doc.project().name.clone()).role(TypeRole::Title).elide(Elide::End).show(ui);
            let n = langs.len() as u64;
            let counts = format!("{} · {}", w.key_count.text(keys, &env.format().integer(keys)), w.language_count.text(n, &env.format().integer(n)));
            Text::new(counts).shade(Shade::Muted).show(ui);
        })
        .footer(|ui, _| {
            Section::fixed(w.add_language.clone()).show(ui, |ui, _| {
                Stack::new().fill_width().gap(Gap::Row).show(ui, |ui, _| {
                    Line::new().gap(Gap::Row).show(ui, |ui, _| {
                        let field = TextField::new(w.add_language.clone(), Bind::bound(&mut s.new_language))
                            .placeholder(w.language_hint.clone())
                            .sizing(Sizing::FillWidth)
                            .show(ui);
                        let entered = field.events.committed().is_some() && !s.new_language.trim().is_empty();
                        add = Button::new(w.add.clone()).enabled(!s.new_language.trim().is_empty()).show(ui).clicked() || entered;
                    });
                    if let Some(e) = &s.language_error {
                        Text::new(e.clone()).tone(Tone::Bad).show(ui);
                    }
                });
            });
            Section::fixed(w.project.clone()).show(ui, |ui, _| {
                Stack::new().fill_width().gap(Gap::Row).show(ui, |ui, _| {
                    let mut on = doc.project().options.icu;
                    icu = Checkbox::new(Bind::bound(&mut on)).label(w.icu.clone()).show(ui).events.committed().is_some();
                    Text::new(w.guide.clone()).role(TypeRole::SectionCaption).show(ui);
                    if let Some(path) = doc.guide.path() {
                        Line::new().gap(Gap::Row).show(ui, |ui, _| {
                            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            Text::new(name).role(TypeRole::BodyStrong).elide(Elide::Middle).show(ui);
                            let (tag, tone) = match doc.guide {
                                GuideFrom::Chosen(_) => (w.guide_chosen.clone(), Tone::Info),
                                _ => (w.guide_found.clone(), Tone::Neutral),
                            };
                            Badge::new(tag).variant(Variant::look(Emphasis::Soft, tone)).show(ui);
                        });
                        let folder = path.parent().map(|p| p.display().to_string()).unwrap_or_default();
                        Text::new(folder).shade(Shade::Muted).elide(Elide::Path).show(ui);
                        let terms = doc.project().guide.glossary(&s.language).len() as u64;
                        let said =
                            if terms > 0 { w.guide_terms.text(terms, &env.format().integer(terms)) } else { w.guide_style.as_str().to_owned() };
                        Text::new(said).shade(Shade::Muted).show(ui);
                    } else {
                        Text::new(w.no_guide.clone()).shade(Shade::Muted).show(ui);
                    }
                    Line::new().gap(Gap::Row).show(ui, |ui, _| {
                        choose_guide = Button::new(w.guide_choose.clone()).show(ui).clicked();
                        if matches!(doc.guide, GuideFrom::Chosen(_)) {
                            drop_guide =
                                Button::new(w.guide_remove.clone()).variant(Variant::look(Emphasis::Ghost, Tone::Neutral)).show(ui).clicked();
                        }
                    });
                    if s.language != source {
                        make_source = Button::new(w.make_source.clone()).show(ui).clicked();
                    }
                });
            });
        })
        .show(ui, |ui, _| {
            Section::fixed(w.languages.clone()).show(ui, |ui, _| {
                let items = keyed(langs, |l: &rows::LangRow| l.code.clone());
                let widest = langs.iter().map(|l| l.code.clone()).max_by_key(|c| c.chars().count()).unwrap_or_default();
                List::<String>::new(w.languages.clone())
                    .select(SelectMode::Single)
                    .sizing(Sizing::Fill)
                    .selection(Bind::bound(&mut s.languages))
                    .show_items(ui, &items, &mut |code, _| {
                        let name = language_name(code, code).unwrap_or_else(|| code.clone());
                        let row = ListRow::new(name).lead_text(code.clone(), widest.clone());
                        match langs.iter().find(|l| l.code == *code) {
                            Some(_) if *code == source => row.trailing(w.source.clone()),
                            Some(l) => {
                                let done = l.counts.done();
                                row.trailing(format!("{done}%")).below(Progress::new(done as f32 / 100.0), |_| {})
                            }
                            None => row,
                        }
                    });
            });
        });
    if add {
        let code = format_code(s.new_language.trim());
        if !is_language(&code) {
            s.language_error = Some(w.language_bad.clone());
        } else if doc.view().languages.iter().any(|l| l.eq_ignore_ascii_case(&code)) {
            s.language_error = Some(w.language_taken.clone());
        } else {
            report(&mut s.message, doc.edit("add language", |p| Ok(add_language(p, &code))));
            s.languages = Selection::single(code);
            s.new_language.clear();
            s.language_error = None;
        }
    }
    s.guide_asked |= choose_guide;
    if make_source {
        let lng = s.language.clone();
        report(&mut s.message, doc.edit("source", |p| Ok(set_source(p, &lng))));
    }
    if let Some(lead) = s.languages.lead.clone().filter(|l| *l != s.language) {
        s.language = lead;
    }
    if icu {
        fire(s, AppCommand::IcuFormat);
    }
    if drop_guide {
        use_guide(s, None);
    }
}

fn review(ui: &mut craft::egui::Ui, s: &mut State) {
    let env = Env::of(ui);
    let w = env.words::<Words>();
    let (Some(doc), Some(r)) = (&mut s.doc, &mut s.ai.review) else { return };
    let (mut apply, mut discard) = (false, false);
    let taken = r.picks.iter().filter(|p| p.take).count() as u64;
    Stack::new().fill().pad(Pad::Page).gap(Gap::Section).scroll(Scroll::vertical()).show(ui, |ui, _| {
        let view = doc.view();
        let name = language_name(&r.lng, &r.lng).unwrap_or_else(|| r.lng.clone());
        Text::new(w.suggestions.fill(&[("language", &name)])).role(TypeRole::Heading).show(ui);
        Text::new(w.review_hint.clone()).shade(Shade::Muted).show(ui);
        if let Some(why) = &r.stopped {
            Text::new(why.clone()).tone(Tone::Bad).show(ui);
        }
        if r.failed > 0 {
            let n = r.failed as u64;
            Text::new(w.failed.text(n, &env.format().integer(n))).tone(Tone::Warn).show(ui);
        }
        for pick in &mut r.picks {
            ui.push_id(&pick.id, |ui| {
                Stack::new().gap(Gap::Row).sizing(Sizing::FillWidth).show(ui, |ui, _| {
                    Text::new(split_id(&pick.id).1.to_string()).role(TypeRole::SectionCaption).show(ui);
                    Text::new(source_text(view, &pick.id).to_string()).shade(Shade::Muted).show(ui);
                    TextField::new(w.translation.clone(), Bind::bound(&mut pick.text)).lines(2).wraps().sizing(Sizing::FillWidth).show(ui);
                    for p in problems_of(view, &r.lng, &pick.id, Some(&pick.text)) {
                        Text::new(problem_text(&w, &p)).tone(Tone::Bad).show(ui);
                    }
                    if view.text(&r.lng, &pick.id).map(str::to_owned) != pick.before {
                        Text::new(w.changed.clone()).tone(Tone::Warn).show(ui);
                    }
                    Checkbox::new(Bind::bound(&mut pick.take)).label(w.take.clone()).show(ui);
                });
            });
        }
        Line::new().gap(Gap::Row).show(ui, |ui, _| {
            apply = Button::new(w.apply.text(taken, &env.format().integer(taken))).variant(Variant::PRIMARY).enabled(taken > 0).show(ui).clicked();
            discard = Button::new(w.discard.clone()).show(ui).clicked();
        });
    });
    if apply {
        let lng = r.lng.clone();
        let known = doc.view().ids.get(&lng).cloned().unwrap_or_default();
        let picks: Vec<(String, String)> =
            r.picks.iter().filter(|p| p.take && known.contains(&p.id)).map(|p| (p.id.clone(), p.text.clone())).collect();
        report(&mut s.message, doc.edit(&format!("ai {lng}"), |p| picks.iter().try_fold(p.clone(), |p, (id, t)| set_text(&p, &lng, id, Some(t)))));
        s.draft = Draft::default();
    }
    if apply || discard {
        s.ai.review = None;
    }
}

fn welcome(ui: &mut craft::egui::Ui, s: &mut State) {
    let w = Env::of(ui).words::<Words>();
    let mut chosen = None;
    Stack::new().fill().pad(Pad::Page).gap(Gap::Section).show(ui, |ui, _| {
        Stack::new().gap(Gap::Row).show(ui, |ui, _| {
            Text::new("TranslationCraft").role(TypeRole::Display).show(ui);
            Text::new(w.welcome.clone()).role(TypeRole::BodyLarge).show(ui);
            Text::new(w.welcome_more.clone()).shade(Shade::Muted).show(ui);
        });
        if Button::new(w.open_folder.clone()).variant(Variant::PRIMARY).show(ui).clicked() {
            s.open_asked = true;
        }
        if let Some(Message::Failed(m)) = &s.message {
            Notice::new(Tone::Bad, m.clone()).show(ui);
        }
        let recent: Vec<&PathBuf> = s.recent.iter().filter(|f| f.is_dir()).collect();
        if !recent.is_empty() {
            Section::fixed(w.recent.clone()).show(ui, |ui, _| {
                let items = keyed(&recent, |f: &&PathBuf| f.display().to_string());
                let mut picked = Selection::<String>::default();
                let _ = List::<String>::new(w.recent.clone()).select(SelectMode::Single).selection(Bind::bound(&mut picked)).show_items(
                    ui,
                    &items,
                    &mut |path, _| {
                        let folder = std::path::Path::new(path);
                        let name = folder.file_name().map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
                        ListRow::new(name).detail(folder.parent().map(|p| p.display().to_string()).unwrap_or_default())
                    },
                );
                chosen = picked.lead;
            });
        }
    });
    if let Some(path) = chosen {
        open(s, PathBuf::from(path));
    }
}

fn body(ui: &mut craft::egui::Ui, _cx: &mut BodyCx<'_>, s: &mut State) {
    if s.doc.is_some() && s.ai.review.is_some() {
        return review(ui, s);
    }
    let Some(doc) = &s.doc else { return welcome(ui, s) };
    let env = Env::of(ui);
    let w = env.words::<Words>();
    let view = doc.view();
    s.cache.update(doc.revision(), view, &s.language, &s.query, s.filter);
    let rows = &s.cache.rows;
    let lng = s.language.clone();
    let counts = s.cache.languages.iter().find(|l| l.code == lng).map(|l| l.counts).unwrap_or_default();
    let count = |label: &craft::ui::runtime::env::Label, n: usize| format!("{} {}", label.as_str(), env.format().integer(n as u64));
    let filters = [
        Entry::new(Filter::All, count(&w.all, counts.total)),
        Entry::new(Filter::ToFix, count(&w.to_fix, counts.to_fix())),
        Entry::new(Filter::Problems, count(&w.problems, counts.problem)),
        Entry::new(Filter::Missing, count(&w.missing, counts.missing + counts.fallback)),
    ];
    let columns = vec![
        ColumnSpec::new(KEY, w.key.clone(), ColumnWidth::Content).resizable(),
        ColumnSpec::new(SOURCE, w.source.clone(), ColumnWidth::fill(1.0)).resizable(),
        ColumnSpec::new(TEXT, w.translation.clone(), ColumnWidth::fill(1.0)).resizable(),
        ColumnSpec::new(STATUS, w.status.clone(), ColumnWidth::Content),
    ];
    let items = keyed(rows, |r: &rows::Row| r.id.clone());
    let name = language_name(&lng, &lng).unwrap_or_else(|| lng.clone());
    Stack::new()
        .fill()
        .gap(Gap::Row)
        .header(|ui, _| {
            Line::new().pad(Pad::Regular).gap(Gap::Row).show(ui, |ui, _| {
                Text::new(name.clone()).role(TypeRole::Heading).show(ui);
                Segmented::new(w.show.clone(), Bind::bound(&mut s.filter), &filters).show(ui);
            });
        })
        .show(ui, |ui, _| {
            Table::<String>::new(w.keys.clone(), columns.clone())
                .striped(true)
                .empty(w.nothing.clone())
                .selection(Bind::bound(&mut s.keys))
                .show_items(ui, &items, &mut |id, icx| {
                    let status = rows.iter().find(|r| r.id == *id).map_or(Status::Extra, |r| r.status);
                    ListRow::new(split_id(id).1.to_string())
                        .cells(icx.cells())
                        .striped(icx.row.striped)
                        .cell(SOURCE, source_text(view, id).to_string())
                        .cell_muted(SOURCE)
                        .cell(TEXT, view.text(&lng, id).unwrap_or_default().to_string())
                        .cell_status(STATUS, CellStatus::new(tone_of(status), status_word(&w, status)))
                });
        });
}

fn spans_of(text: &str) -> Vec<Span<'static>> {
    runs_of(text)
        .into_iter()
        .map(|r| {
            let mut span = Span::new(r.text);
            span.strong = r.strong;
            span.italic = r.italic;
            span.underline = r.underline;
            span.strikethrough = r.strike;
            span.mono = r.code;
            span
        })
        .collect()
}

fn problem_text(w: &Words, p: &Problem) -> String {
    let none = w.none.as_str().to_owned();
    let found = p.found.as_deref().filter(|f| !f.is_empty()).unwrap_or(&none);
    let wanted = p.wanted.as_deref().filter(|f| !f.is_empty()).unwrap_or(&none);
    let args = [("found", found), ("wanted", wanted)];
    match p.kind {
        Kind::Marks => w.problem_marks.fill(&args),
        Kind::Tags => w.problem_tags.fill(&args),
        Kind::Double => w.problem_double.as_str().to_owned(),
        Kind::Edges => w.problem_edges.as_str().to_owned(),
        Kind::Glued => w.problem_glued.as_str().to_owned(),
        Kind::Nesting => w.problem_nesting.fill(&args),
        Kind::Syntax => w.problem_syntax.fill(&[("found", &found.to_lowercase().replace('_', " "))]),
        Kind::Forms => w.problem_forms.fill(&args),
        Kind::Terms => w.problem_terms.fill(&args),
    }
}

fn preview_inputs(ui: &mut craft::egui::Ui, w: &Words, plan: &preview::Plan, inputs: &mut preview::Inputs) {
    if !plan.contexts.is_empty() {
        let mut entries = vec![Entry::new(String::new(), w.no_context.clone())];
        entries.extend(plan.contexts.iter().map(|c| Entry::new(c.clone(), c.clone())));
        Line::new().gap(Gap::Row).show(ui, |ui, _| {
            Text::new("context").role(TypeRole::Mono).show(ui);
            Select::new("context", Bind::bound(&mut inputs.context), &entries).show(ui);
        });
    }
    if let Some(p) = &plan.plural {
        let category = select(&inputs.lng, inputs.count.trim().parse().unwrap_or(f64::NAN), p.ordinal);
        Line::new().gap(Gap::Row).show(ui, |ui, _| {
            Text::new("count").role(TypeRole::Mono).show(ui);
            TextField::new("count", Bind::bound(&mut inputs.count)).show(ui);
            Text::new(format!("{category:?}").to_lowercase()).shade(Shade::Muted).show(ui);
        });
    }
    for v in &plan.vars {
        let hint = match v.format.as_deref() {
            Some("list") => w.list_hint.clone(),
            Some("datetime") => w.date_hint.clone(),
            Some("number" | "currency" | "relativetime") => "1234.5".into(),
            Some("plural" | "selectordinal") => "5".into(),
            _ => format!("{{{}}}", v.name).into(),
        };
        let value = inputs.values.entry(v.name.clone()).or_default();
        Line::new().gap(Gap::Row).show(ui, |ui, _| {
            Text::new(v.name.clone()).role(TypeRole::Mono).show(ui);
            if v.choices.is_empty() {
                TextField::new(v.name.clone(), Bind::bound(&mut *value)).placeholder(hint.clone()).show(ui);
            } else {
                if value.is_empty() {
                    "other".clone_into(value);
                }
                let entries: Vec<Entry<String>> = v.choices.iter().map(|c| Entry::new(c.clone(), c.clone())).collect();
                Select::new(v.name.clone(), Bind::bound(&mut *value), &entries).show(ui);
            }
            let shown = match v.format.as_deref() {
                Some(kind @ ("plural" | "selectordinal")) => {
                    let n = if value.trim().is_empty() { 5.0 } else { value.trim().parse().unwrap_or(f64::NAN) };
                    Some(format!("{kind} · {}", select(&inputs.lng, n, kind == "selectordinal").name()))
                }
                Some("select") | None => None,
                Some(f) => Some(f.to_string()),
            };
            if let Some(f) = shown {
                Text::new(f).shade(Shade::Muted).show(ui);
            }
        });
    }
}

fn new_key_form(ui: &mut craft::egui::Ui, s: &mut State) {
    let (Some(doc), Some(nk)) = (&mut s.doc, &mut s.new_key) else { return };
    let w = Env::of(ui).words::<Words>();
    let namespaces: Vec<Entry<String>> = doc.view().namespaces.iter().map(|n| Entry::new(n.clone(), n.clone())).collect();
    let mut add = false;
    let mut cancel = false;
    Stack::new().width(LeastWidth::DockColumn).wrap_width(WrapWidth::Column).sizing(Sizing::FillHeight).pad(Pad::Regular).gap(Gap::Stack).show(
        ui,
        |ui, _| {
            Text::new(w.add_key.clone()).role(TypeRole::Title).show(ui);
            if namespaces.len() > 1 {
                Text::new(w.namespace.clone()).role(TypeRole::SectionCaption).show(ui);
                Segmented::new(w.namespace.clone(), Bind::bound(&mut nk.ns), &namespaces).show(ui);
            }
            Text::new(w.key.clone()).role(TypeRole::SectionCaption).show(ui);
            TextField::new(w.key.clone(), Bind::bound(&mut nk.key)).placeholder(w.key_hint.clone()).sizing(Sizing::FillWidth).show(ui);
            Text::new(w.source_text.clone()).role(TypeRole::SectionCaption).show(ui);
            TextField::new(w.source_text.clone(), Bind::bound(&mut nk.text)).lines(3).wraps().sizing(Sizing::FillWidth).show(ui);
            Checkbox::new(Bind::bound(&mut nk.plural)).label(w.plural.clone()).show(ui);
            if nk.taken {
                Text::new(w.taken.clone()).tone(Tone::Bad).show(ui);
            }
            Line::new().gap(Gap::Row).show(ui, |ui, _| {
                add = Button::new(w.add.clone()).variant(Variant::PRIMARY).enabled(!nk.key.trim().is_empty()).show(ui).clicked();
                cancel = Button::new(w.cancel.clone()).show(ui).clicked();
            });
        },
    );
    if cancel {
        s.new_key = None;
        return;
    }
    if !add {
        return;
    }
    let key = nk.key.trim().to_string();
    let id = id_of(&nk.ns, &key);
    let of_id = |view: &View| {
        view.ids.get(&view.source).and_then(|ids| ids.iter().find(|i| **i == id || view.plurals.form(i).is_some_and(|p| p.base == id)).cloned())
    };
    if of_id(doc.view()).is_some() {
        nk.taken = true;
        return;
    }
    let (ns, text, plural) = (nk.ns.clone(), nk.text.clone(), nk.plural);
    match doc.edit("add key", |p| add_key(p, &ns, &key, &text, plural)) {
        Ok(()) => {
            if let Some(first) = of_id(doc.view()) {
                s.keys = Selection::single(first);
            }
            s.new_key = None;
        }
        Err(e) => s.message = Some(Message::Failed(e.to_string())),
    }
}

fn ai_form(ui: &mut craft::egui::Ui, s: &mut State) {
    let w = Env::of(ui).words::<Words>();
    let Some(f) = &mut s.ai.form else { return };
    let presets: Vec<Entry<String>> = ai::PRESETS.iter().map(|(name, _, _)| Entry::new(name.to_string(), name.to_string())).collect();
    let models: Vec<Entry<String>> = f.models.iter().map(|m| Entry::new(m.clone(), m.clone())).collect();
    let (mut test, mut save, mut close) = (false, false, false);
    let was = f.setup.provider.clone();
    Stack::new().width(LeastWidth::DockColumn).wrap_width(WrapWidth::Column).pad(Pad::Regular).gap(Gap::Stack).scroll(Scroll::vertical()).show(
        ui,
        |ui, _| {
            Text::new(w.ai_title.clone()).role(TypeRole::Title).show(ui);
            Select::new(w.provider.clone(), Bind::bound(&mut f.setup.provider), &presets).show(ui);
            Text::new(w.endpoint.clone()).role(TypeRole::SectionCaption).show(ui);
            if f.setup.provider == ai::CLAUDE {
                Text::new(f.setup.place().to_string()).role(TypeRole::Mono).show(ui);
            } else {
                TextField::new(w.endpoint.clone(), Bind::bound(&mut f.setup.endpoint)).mono().sizing(Sizing::FillWidth).show(ui);
            }
            Text::new(w.model.clone()).role(TypeRole::SectionCaption).show(ui);
            TextField::new(w.model.clone(), Bind::bound(&mut f.setup.model)).mono().sizing(Sizing::FillWidth).show(ui);
            if !models.is_empty() {
                Select::new(w.models.clone(), Bind::bound(&mut f.setup.model), &models).show(ui);
            }
            Text::new(w.api_key.clone()).role(TypeRole::SectionCaption).show(ui);
            let hint = if f.has_key {
                w.key_saved.clone()
            } else if f.setup.is_local() {
                w.key_local.clone()
            } else {
                w.api_key.clone()
            };
            TextField::new(w.api_key.clone(), Bind::bound(&mut f.key)).masked().placeholder(hint).sizing(Sizing::FillWidth).show(ui);
            let to = if f.setup.is_local() { w.stays.as_str().to_owned() } else { w.goes_to.fill(&[("host", &f.setup.host())]) };
            Text::new(to).shade(Shade::Muted).show(ui);
            match &f.tested {
                Some(Ok(_)) => {
                    Text::new(w.works.clone()).tone(Tone::Good).show(ui);
                }
                Some(Err(why)) => {
                    Text::new(why.clone()).tone(Tone::Bad).show(ui);
                }
                None => {}
            }
            if let Some(e) = &f.error {
                Text::new(e.clone()).tone(Tone::Bad).show(ui);
            }
            Line::new().gap(Gap::Row).show(ui, |ui, _| {
                save = Button::new(w.save.clone()).variant(Variant::PRIMARY).enabled(f.setup.ready()).show(ui).clicked();
                test = Button::new(w.test.clone()).enabled(s.ai.testing.is_none() && !f.setup.endpoint.trim().is_empty()).show(ui).clicked();
                close = Button::new(w.close.clone()).show(ui).clicked();
            });
        },
    );
    if f.setup.provider != was
        && let Some((_, endpoint, model)) = ai::PRESETS.iter().find(|(name, _, _)| *name == f.setup.provider)
    {
        f.setup.endpoint = endpoint.to_string();
        f.setup.model = model.to_string();
        f.models.clear();
        f.tested = None;
        f.key.clear();
        f.has_key = s.ai.keys.get(f.setup.place()).ok().flatten().is_some();
    }
    if test {
        s.ai.test();
    }
    if save {
        s.ai.save();
    }
    if close {
        s.ai.form = None;
    }
}

fn inspector(ui: &mut craft::egui::Ui, s: &mut State) {
    if s.ai.form.is_some() {
        return ai_form(ui, s);
    }
    if s.new_key.is_some() {
        return new_key_form(ui, s);
    }
    let Some(doc) = &mut s.doc else { return };
    let w = Env::of(ui).words::<Words>();
    let lng = s.language.clone();
    let Some(id) = s.keys.lead.clone() else {
        Stack::new().width(LeastWidth::DockColumn).wrap_width(WrapWidth::Column).sizing(Sizing::FillHeight).pad(Pad::Regular).show(ui, |ui, _| {
            Text::new(w.pick_key.clone()).shade(Shade::Muted).show(ui);
        });
        return;
    };
    if s.draft.id != id || s.draft.lng != lng {
        s.draft = Draft { lng: lng.clone(), id: id.clone(), text: doc.view().text(&lng, &id).unwrap_or_default().to_string() };
    }
    let revision = doc.revision();
    if s.engine.as_ref().is_none_or(|(r, _)| *r != revision) {
        s.engine = Some((revision, engine_of(doc.project()).with_formats(Box::new(Intl))));
    }
    let plan = preview::plan_of(doc.view(), &id);
    if s.inputs.id != id || s.inputs.lng != lng {
        s.inputs = preview::inputs_for(&plan, &lng, &id);
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64);
    let mut edited = false;
    let mut toggle = false;
    let mut delete = false;
    let mut translate = false;
    let is_source = lng == doc.view().source;
    let ai_ready = s.ai.setup.ready() && s.ai.job.is_none();
    let source = doc.view().source.clone();
    let name_of = |code: &str| language_name(code, code).unwrap_or_else(|| code.to_owned());
    let status = status_of(doc.view(), &lng, &id, None);
    // At least a dock column, and wider by the preview box's padding: its text wraps at the column like every other,
    // so the box takes the column plus its padding.
    Stack::new()
        .least_width(LeastWidth::DockColumn)
        .wrap_width(WrapWidth::Column)
        .sizing(Sizing::FillHeight)
        .pad(Pad::Regular)
        .gap(Gap::Section)
        .scroll(Scroll::vertical())
        .header(|ui, _| {
            Stack::new().gap(Gap::Row).show(ui, |ui, _| {
                Text::new(split_id(&id).1.to_string()).role(TypeRole::Title).show(ui);
                Line::new().gap(Gap::Row).show(ui, |ui, _| {
                    Badge::new(split_id(&id).0.to_string()).show(ui);
                    Badge::new(status_word(&w, status)).variant(Variant::look(Emphasis::Soft, tone_of(status))).show(ui);
                });
            });
        })
        .footer(|ui, _| {
            Stack::new().gap(Gap::Row).show(ui, |ui, _| {
                Line::new().gap(Gap::Row).show(ui, |ui, _| {
                    if !is_source {
                        translate = Button::new(w.translate_key.clone()).variant(Variant::PRIMARY).enabled(ai_ready).show(ui).clicked();
                    }
                    delete = Button::new(w.delete_key.clone()).variant(Variant::look(Emphasis::Ghost, Tone::Bad)).show(ui).clicked();
                });
                if !is_source && !s.ai.setup.ready() {
                    Text::new(w.set_up.clone()).shade(Shade::Muted).show(ui);
                }
            });
        })
        .show(ui, |ui, _| {
            let view = doc.view();
            if !is_source {
                Section::fixed(name_of(&source)).show(ui, |ui, _| {
                    Text::new(source_text(view, &id).to_string()).show(ui);
                });
            }
            Section::fixed(name_of(&lng)).show(ui, |ui, _| {
                Stack::new().fill_width().gap(Gap::Row).show(ui, |ui, _| {
                    let response =
                        TextField::new(w.translation.clone(), Bind::bound(&mut s.draft.text)).lines(4).wraps().sizing(Sizing::FillWidth).show(ui);
                    edited = response.events.committed().is_some() || s.draft.text != view.text(&lng, &id).unwrap_or_default();
                    for p in problems_of(view, &lng, &id, Some(&s.draft.text)) {
                        Notice::new(Tone::Bad, problem_text(&w, &p)).show(ui);
                    }
                    if !is_source {
                        let mut on = is_identical(view, &lng, &id);
                        toggle = Checkbox::new(Bind::bound(&mut on)).label(w.same_on_purpose.clone()).show(ui).events.committed().is_some();
                    }
                });
            });
            let terms = view.guide.terms_in(&lng, source_text(view, &id));
            if !is_source && !terms.is_empty() {
                Section::fixed(w.glossary.clone()).show(ui, |ui, _| {
                    Stack::new().fill_width().gap(Gap::Row).show(ui, |ui, _| {
                        for t in &terms {
                            Line::new().gap(Gap::Row).show(ui, |ui, _| {
                                Text::new(t.source.clone()).shade(Shade::Muted).show(ui);
                                Text::new("→").shade(Shade::Faint).show(ui);
                                Text::new(t.target()).role(TypeRole::BodyStrong).show(ui);
                            });
                            if let Some(note) = &t.note {
                                Text::new(note.clone()).shade(Shade::Muted).show(ui);
                            }
                        }
                    });
                });
            }
            if let Some((_, engine)) = &s.engine {
                Section::fixed(w.preview.clone()).show(ui, |ui, _| {
                    Stack::new().fill_width().gap(Gap::Row).show(ui, |ui, _| {
                        let shown = preview::render(view, engine, &plan, &s.inputs, now);
                        Stack::new().fill_width().surface(SurfaceKind::Sunken).pad(Pad::Regular).show(ui, |ui, _| {
                            Text::styled(spans_of(&shown)).role(TypeRole::BodyLarge).show(ui);
                        });
                        preview_inputs(ui, &w, &plan, &mut s.inputs);
                    });
                });
            }
        });
    let message = &mut s.message;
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
    if translate {
        s.ai.start(doc.view(), &lng, vec![id]);
    }
}

fn status_bar(ui: &mut craft::egui::Ui, s: &mut State) {
    let env = Env::of(ui);
    let w = env.words::<Words>();
    let mut interface = vec![Entry::new(String::new(), w.system.clone())];
    interface.extend(s.ui_languages.iter().map(|(code, name)| Entry::new(code.clone(), name.clone())));
    let mut read_as_icu = false;
    let _ = Bar::new("Status", BarKind::Status)
        .trailing(|ui, _| {
            Select::new(w.interface.clone(), Bind::bound(&mut s.ui_language), &interface).show(ui);
        })
        .show(ui, |ui, _| {
            if let Some(doc) = &s.doc {
                Text::new(doc.project().name.clone()).show(ui);
                if !doc.skipped.is_empty() {
                    let n = doc.skipped.len() as u64;
                    Text::new(w.skipped.text(n, &env.format().integer(n))).shade(Shade::Muted).show(ui);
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
                if s.cache.looks_icu {
                    Divider::vertical().show(ui);
                    Text::new(w.looks_icu.clone()).show(ui);
                    read_as_icu = Button::new(w.read_as_icu.clone()).show(ui).clicked();
                }
            }
            match &s.message {
                Some(Message::Saved(n)) => {
                    Divider::vertical().show(ui);
                    Text::new(w.saved.text(*n, &env.format().integer(*n))).show(ui);
                }
                Some(Message::Failed(m)) => {
                    Divider::vertical().show(ui);
                    Text::new(m.clone()).tone(Tone::Bad).show(ui);
                }
                None => {}
            }
            if let Some(job) = &s.ai.job {
                Divider::vertical().show(ui);
                Text::new(w.translating.fill(&[("done", &job.done.to_string()), ("total", &job.total.to_string())])).show(ui);
                if Button::new(w.stop.clone()).show(ui).clicked() {
                    job.cancel();
                }
            }
        });
    if read_as_icu {
        fire(s, AppCommand::IcuFormat);
    }
}

fn main() {
    let start = std::env::args_os().nth(1).map(PathBuf::from);
    let spec = AppSpec::new("translationcraft", "TranslationCraft", Defaults::new([1360.0, 860.0], [900.0, 560.0]));
    if let Err(e) = run(spec, move |ctx| App::new(ctx, start)) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod screen;
