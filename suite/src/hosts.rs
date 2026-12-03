//! One tab's app: a WordCraft, DeckCraft or GridCraft instance, set up the way the upstream app's
//! own `main.rs` sets it up (services, preferences), but living in a tab of the suite's window;
//! or a Markd page (src/markd).
//!
//! The host-side helpers the upstream binaries use (native file dialogs, the clipboard, printing,
//! audio) are compiled straight from `upstream/*/apps/*/src` (see `main.rs`), so they follow
//! upstream updates. What's here mirrors the parts of the upstream `main.rs` files that can't be
//! shared that way; when an upstream `main.rs` changes how it builds its app, check this file.

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::json;

use crate::kind::Kind;
use crate::settings::{AutoSave, Settings, SuiteTheme, no_prefs};
use crate::{deck_audio, grid_print, word_prefs, word_region};

pub enum Doc {
    Word(Box<WordTab>),
    Deck(Box<DeckTab>),
    Grid(Box<GridTab>),
    #[cfg(feature = "markd")]
    Mark(Box<crate::markd::MarkTab>),
}

pub struct WordTab {
    app: wordcraft_ui_egui::WordApp,
    /// The native panels behind the file service the app reaches through its host.
    panels: craft::dialogs::service::FilePanels,
    /// The height of WordCraft's top row (craft's title bar token), read as it draws.
    title_h: f32,
    /// WordCraft's size overrides and the same with the suite's top-row height, made once.
    sizes: Option<(
        std::sync::Arc<craft::theme::AppSizes>,
        std::sync::Arc<craft::theme::AppSizes>,
    )>,
}

pub struct DeckTab {
    app: deckcraft_ui_egui::SlideApp,
}

pub struct GridTab {
    app: gridcraft_ui_egui::SheetApp,
    /// `SheetApp::setup_context_for_language` ran for this instance.
    context_ready: bool,
}

/// What closing a tab needs.
pub enum CloseCheck {
    /// Nothing unsaved: close it.
    Now,
    /// The suite asks Save / Don't Save / Cancel.
    Ask,
    /// The app is asking in its own dialog; close when [`Doc::close_confirmed`] says so.
    AppAsks,
    /// Not now (a print job is still being submitted); the message says why.
    Busy(String),
}

impl Doc {
    /// A new, blank document, presentation or workbook.
    pub fn new_blank(kind: Kind, ctx: &egui::Context) -> Option<Doc> {
        let doc = match kind {
            Kind::Word => Doc::Word(Box::new(WordTab::new(ctx))),
            Kind::Deck => {
                let mut tab = DeckTab::new();
                if let Err(e) = tab.app.run("file.new", json!({})) {
                    log::warn!("new presentation: {e}");
                }
                Doc::Deck(Box::new(tab))
            }
            Kind::Grid => Doc::Grid(Box::new(GridTab::new())),
            #[cfg(feature = "markd")]
            Kind::Mark => Doc::Mark(Box::new(crate::markd::MarkTab::new(ctx, None))),
            _ => return None,
        };
        Some(doc)
    }

    /// The app for `path`'s type, with `path` open in it.
    pub fn open(path: &str, ctx: &egui::Context) -> Result<Doc, String> {
        let kind =
            Kind::for_path(path).ok_or_else(|| format!("no app in the suite opens {path}"))?;
        let mut doc = match kind {
            Kind::Word => Doc::Word(Box::new(WordTab::new(ctx))),
            Kind::Deck => Doc::Deck(Box::new(DeckTab::new())),
            Kind::Grid => Doc::Grid(Box::new(GridTab::new())),
            #[cfg(feature = "markd")]
            Kind::Mark => {
                return Ok(Doc::Mark(Box::new(crate::markd::MarkTab::new(
                    ctx,
                    Some(path),
                ))));
            }
            _ => unreachable_kind()?,
        };
        doc.open_here(path)?;
        Ok(doc)
    }

    /// Opens `path` in this tab's app (replacing its blank document, as the app does).
    pub fn open_here(&mut self, path: &str) -> Result<(), String> {
        match self {
            Doc::Word(t) => t.app.run("file.open", json!({ "path": path })).map(|_| ()),
            Doc::Deck(t) => t.app.open_path(path),
            Doc::Grid(t) => {
                t.app.open_path(path);
                // GridCraft reports a failed open in its own message box, keeping Book1.
                match t.app.session.active().and_then(|d| d.path.clone()) {
                    Some(_) => Ok(()),
                    None => Err(format!("Spreadsheet could not open {path}")),
                }
            }
            #[cfg(feature = "markd")]
            Doc::Mark(t) => {
                t.open_here(path);
                Ok(())
            }
        }
    }

    /// The document's fonts that aren't installed, and a key naming the document (so a closed
    /// font bar comes back for the next one). `None` for a Markd tab, or before a document shows.
    pub fn missing_fonts(&mut self) -> Option<(String, Vec<MissingFont>)> {
        match self {
            Doc::Word(t) => {
                let key = format!(
                    "word:{}:{}",
                    t.app.session.document_id(),
                    t.app
                        .session
                        .path
                        .as_ref()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default()
                );
                // A new document is in WordCraft's own default fonts (Word's Aptos): nothing to tell.
                let new = t.app.session.path.is_none();
                // Fonts whose substitute measures the same (Carlito for Calibri) move no line: left out.
                let list = wordcraft_engine::cmd::font::session_missing_fonts(&mut t.app.session)
                    .into_iter()
                    .filter(|m| !m.metric_compatible)
                    .filter(|m| {
                        !(new
                            && ["Aptos", "Aptos Display"]
                                .iter()
                                .any(|d| m.font.eq_ignore_ascii_case(d)))
                    })
                    .map(|m| MissingFont {
                        shown_with: m.shown_as.first().cloned(),
                        name: m.font,
                    })
                    .collect();
                Some((key, list))
            }
            Doc::Deck(t) => {
                let d = t.app.session.active()?;
                let list = d
                    .missing_fonts
                    .iter()
                    .map(|n| MissingFont {
                        name: n.clone(),
                        shown_with: None,
                    })
                    .collect();
                Some((format!("deck:{}", d.uid), list))
            }
            Doc::Grid(t) => {
                let uid = t.app.session.active()?.uid;
                // A new workbook is in GridCraft's own default font (Excel's Calibri).
                let new = t.app.session.active()?.path.is_none();
                // GridCraft knows what's missing once its scan of the installed fonts is done.
                gridcraft_ui_egui::fonts::start_scan();
                let list = gridcraft_ui_egui::fonts::missing_among(&t.app.used_fonts())
                    .into_iter()
                    .filter(|n| !(new && n.eq_ignore_ascii_case("Calibri")))
                    .map(|n| MissingFont {
                        name: n,
                        shown_with: None,
                    })
                    .collect();
                Some((format!("grid:{uid}"), list))
            }
            #[cfg(feature = "markd")]
            Doc::Mark(_) => None,
        }
    }

    /// Slide and Spreadsheet say once per document that its fonts aren't installed; the suite's
    /// font bar (src/fontbar.rs) says it instead.
    pub fn quiet_own_font_notice(&mut self) {
        match self {
            Doc::Deck(t) => {
                if let Some(uid) = t.app.session.active().map(|d| d.uid) {
                    t.app.fonts_noted.insert(uid);
                }
            }
            Doc::Grid(t) => {
                if let Some(uid) = t.app.session.active().map(|d| d.uid) {
                    t.app.fonts_noted.insert(uid);
                }
            }
            _ => {}
        }
    }

    /// Whether this tab's app has the font `family` (installed, or built into the app).
    pub fn has_font(&self, family: &str) -> bool {
        match self {
            Doc::Word(_) => wordcraft_fonts::FontDb::global().has_family(family),
            Doc::Deck(_) => deckcraft_fonts::FontDb::global().has_family(family),
            Doc::Grid(_) => {
                !gridcraft_ui_egui::fonts::faces_of(family).is_empty()
                    || gridcraft_ui_egui::fonts::missing_among(&[family.to_string()]).is_empty()
                        && gridcraft_ui_egui::fonts::scan_done()
            }
            #[cfg(feature = "markd")]
            Doc::Mark(_) => true,
        }
    }

    /// Installs fonts on this computer and uses them in this tab: `{"folder": path}` (every font in
    /// it) or `{"windows": true}` (the document's missing fonts from a Windows installation on this
    /// PC). Answers the app's `{added, notFound, …}`.
    pub fn add_fonts(&mut self, params: serde_json::Value) -> Result<serde_json::Value, String> {
        match self {
            Doc::Word(t) => t.app.run("font.add", params),
            Doc::Deck(t) => t.app.run("font.add", params),
            Doc::Grid(t) => t.app.install_fonts(&params),
            #[cfg(feature = "markd")]
            Doc::Mark(_) => Err("Markd uses the system's fonts".into()),
        }
    }

    /// Uses the font `to` wherever the document uses `from` (its styles, theme fonts and text), as
    /// one step Undo takes back. Answers how many places changed.
    pub fn replace_font(&mut self, from: &str, to: &str) -> Result<usize, String> {
        match self {
            Doc::Word(t) => {
                // WordCraft keeps the whole document in its JSON form without loss (it opens and
                // saves .json documents), so the names are changed there.
                let s = &mut t.app.session;
                let mut v = serde_json::to_value(&s.doc).map_err(|e| e.to_string())?;
                let n = replace_font_names(
                    &mut v,
                    from,
                    to,
                    &["font", "fontCs", "fontEa", "majorFont", "minorFont"],
                );
                if n == 0 {
                    return Ok(0);
                }
                let doc = serde_json::from_value(v).map_err(|e| e.to_string())?;
                s.checkpoint("Replace Fonts");
                s.doc = doc;
                s.dirty = true;
                s.touch();
                Ok(n)
            }
            Doc::Deck(t) => t
                .app
                .run("font.replace", json!({ "from": from, "to": to }))
                .map(|r| {
                    r.get("replaced")
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(1) as usize
                }),
            Doc::Grid(t) => {
                let Some(d) = t.app.session.active_mut() else {
                    return Ok(0);
                };
                let before = (d.wb.clone(), d.selection.clone());
                let wb = std::sync::Arc::make_mut(&mut d.wb);
                let same = |n: &str| n.trim().eq_ignore_ascii_case(from.trim());
                let mut n = 0usize;
                // The interned styles: by way of their JSON form, then indexed again.
                let mut styles = serde_json::to_value(&wb.styles).map_err(|e| e.to_string())?;
                let in_styles = replace_cell_font_names(&mut styles, from, to);
                if in_styles > 0 {
                    wb.styles = serde_json::from_value(styles).map_err(|e| e.to_string())?;
                    wb.styles.rebuild_index();
                    n += in_styles;
                }
                for (_, st) in &mut wb.cell_styles {
                    if same(&st.font.name) {
                        st.font.name = to.to_string();
                        n += 1;
                    }
                }
                for f in [&mut wb.theme.major_font, &mut wb.theme.minor_font] {
                    if same(f) {
                        *f = to.to_string();
                        n += 1;
                    }
                }
                for sheet in &mut wb.sheets {
                    if sheet
                        .shapes
                        .iter()
                        .any(|s| s.format.font.as_deref().is_some_and(same))
                    {
                        for shape in &mut std::sync::Arc::make_mut(sheet).shapes {
                            if shape.format.font.as_deref().is_some_and(same) {
                                shape.format.font = Some(to.to_string());
                                n += 1;
                            }
                        }
                    }
                }
                if n == 0 {
                    d.wb = before.0;
                    return Ok(0);
                }
                // The engine sizes its own steps; this one is left out of the undo byte budget.
                d.undo.push(gridcraft_engine::HistoryEntry {
                    label: "Replace Fonts".into(),
                    wb: before.0,
                    selection: before.1,
                    retained_bytes: 0,
                });
                d.redo.clear();
                d.revision += 1;
                Ok(n)
            }
            #[cfg(feature = "markd")]
            Doc::Mark(_) => Ok(0),
        }
    }

    /// Makes the open document a new, untitled one called `title`: Save asks where (a template
    /// opened from the Home page).
    pub fn detach(&mut self, title: &str) {
        match self {
            Doc::Word(t) => {
                t.app.session.path = None;
                t.app.session.file_name = Some(title.to_string());
            }
            Doc::Deck(t) => {
                if let Some(d) = t.app.session.active_mut() {
                    d.path = None;
                    d.title = title.to_string();
                }
            }
            Doc::Grid(t) => {
                if let Some(d) = t.app.session.active_mut() {
                    d.path = None;
                    d.content_kind = None;
                    d.title = title.to_string();
                }
            }
            #[cfg(feature = "markd")]
            Doc::Mark(_) => {}
        }
    }

    pub fn kind(&self) -> Kind {
        match self {
            Doc::Word(_) => Kind::Word,
            Doc::Deck(_) => Kind::Deck,
            Doc::Grid(_) => Kind::Grid,
            #[cfg(feature = "markd")]
            Doc::Mark(_) => Kind::Mark,
        }
    }

    /// The document's name, for the tab and the window title.
    pub fn title(&self) -> String {
        match self {
            Doc::Word(t) => t.app.title_stem(),
            Doc::Deck(t) => t
                .app
                .session
                .active()
                .map(|d| d.title())
                .unwrap_or_else(|| "Slide".into()),
            Doc::Grid(t) => t
                .app
                .session
                .active()
                .map(|d| d.display_title())
                .unwrap_or_else(|| "Spreadsheet".into()),
            #[cfg(feature = "markd")]
            Doc::Mark(t) => t.title(),
        }
    }

    pub fn dirty(&self) -> bool {
        match self {
            Doc::Word(t) => t.app.session.dirty,
            Doc::Deck(t) => t.app.session.documents().iter().any(|d| d.is_dirty()),
            Doc::Grid(t) => t.app.session.documents().iter().any(|d| d.is_dirty()),
            #[cfg(feature = "markd")]
            Doc::Mark(t) => t.dirty(),
        }
    }

    /// The file the tab shows, if it has been saved or was opened from one.
    pub fn path(&self) -> Option<String> {
        match self {
            Doc::Word(t) => t
                .app
                .session
                .path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
            Doc::Deck(t) => t.app.session.active().and_then(|d| d.path.clone()),
            Doc::Grid(t) => t.app.session.active().and_then(|d| d.path.clone()),
            #[cfg(feature = "markd")]
            Doc::Mark(t) => t.path(),
        }
    }

    /// A blank document nobody has touched: opening a file of the same type may replace it.
    pub fn untouched(&self) -> bool {
        let single = match self {
            Doc::Word(_) => true,
            Doc::Deck(t) => t.app.session.documents().len() <= 1,
            Doc::Grid(t) => t.app.session.documents().len() <= 1,
            #[cfg(feature = "markd")]
            Doc::Mark(t) => return t.untouched(),
        };
        single && self.path().is_none() && !self.dirty()
    }

    /// Uses the suite's theme (Settings › Window › Theme) instead of the app's own choice.
    /// `system_dark`: the desktop is dark, for an app with no "follow the system" of its own.
    pub fn follow_theme(&mut self, theme: SuiteTheme, system_dark: bool) {
        let dark = match theme {
            SuiteTheme::Light => false,
            SuiteTheme::Dark => true,
            SuiteTheme::System => system_dark,
        };
        match self {
            Doc::Word(t) => {
                use wordcraft_ui_egui::theme::Appearance;
                t.app.ui.theme = match theme {
                    SuiteTheme::System => Appearance::System,
                    SuiteTheme::Light => Appearance::Light,
                    SuiteTheme::Dark => Appearance::Dark,
                };
            }
            Doc::Deck(t) => {
                if (t.app.ui.brightness == deckcraft_ui_egui::theme::Brightness::Dark) != dark {
                    let _ = t.app.run("view.dark", json!({ "on": dark }));
                }
            }
            Doc::Grid(t) => {
                t.app.ui.system_theme = theme == SuiteTheme::System;
                t.app.ui.dark = dark;
            }
            #[cfg(feature = "markd")]
            Doc::Mark(t) => t.set_theme(match theme {
                SuiteTheme::System => "system",
                SuiteTheme::Light => "word",
                SuiteTheme::Dark => "word-dark",
            }),
        }
    }

    /// Takes the suite's choices for every app (Settings › You and your files) where one is
    /// made; each app keeps its own for the rest.
    pub fn follow_settings(&mut self, s: &Settings) {
        let name = s.user_name.trim();
        let autosave = match s.autosave {
            AutoSave::EachApp => None,
            AutoSave::On => Some(true),
            AutoSave::Off => Some(false),
        };
        match self {
            Doc::Word(t) => {
                if !name.is_empty() && t.app.session.author != name {
                    t.app.session.author = name.to_string();
                }
                if !name.is_empty() && t.app.session.initials != s.user_initials.trim() {
                    t.app.session.initials = s.user_initials.trim().to_string();
                }
                if let Some(on) = autosave {
                    t.app.autosave = on;
                }
                let lang = s.spell_language.trim();
                if !lang.is_empty() && t.app.session.prefs.default_language.as_deref() != Some(lang)
                {
                    t.app.session.prefs.default_language = Some(lang.to_string());
                }
            }
            Doc::Deck(t) => {
                if !name.is_empty() && t.app.session.prefs.author != name {
                    t.app.session.prefs.author = name.to_string();
                }
                t.app.new_file_format = if s.pptx_for_new { "pptx" } else { "deckcraft" };
            }
            Doc::Grid(t) => {
                if !name.is_empty() && t.app.session.prefs.user_name != name {
                    t.app.session.prefs.user_name = name.to_string();
                }
                if let Some(on) = autosave {
                    t.app.ui.autosave = on;
                }
            }
            #[cfg(feature = "markd")]
            Doc::Mark(_) => {}
        }
    }

    /// The file the app last opened or saved (the top of its own recent list).
    pub fn latest_recent(&self) -> Option<&str> {
        match self {
            Doc::Word(t) => t.app.ui.recent.first(),
            Doc::Deck(t) => t.app.ui.recent.first(),
            Doc::Grid(t) => t.app.ui.recent.first(),
            #[cfg(feature = "markd")]
            Doc::Mark(_) => None,
        }
        .map(String::as_str)
    }

    /// Called when the tab becomes the active one, after the suite restored its look.
    pub fn activated(&mut self, ctx: &egui::Context) {
        #[cfg(feature = "markd")]
        if let Doc::Mark(t) = self {
            t.focus();
        }
        if let Doc::Grid(t) = self
            && !t.context_ready
        {
            gridcraft_ui_egui::SheetApp::setup_context_for_language(
                ctx,
                t.app.ui.dark,
                t.app.ui.language,
            );
            t.context_ready = true;
        }
    }

    /// Before the frame. `suite_zoom` is the suite's one interface size, when it sets one.
    pub fn raw_input_hook(
        &mut self,
        ctx: &egui::Context,
        raw: &mut egui::RawInput,
        suite_zoom: Option<f32>,
    ) {
        match self {
            Doc::Word(t) => {
                // The suite opens dropped files itself (`app.rs`); the runtime gets the app's input.
                let _ = raw;
                // The runtime sets egui's zoom factor from the input's scale every frame. With the
                // suite's one size it gets that size: WordCraft's own would undo the suite's each
                // frame, and the two flipping back and forth shook the window.
                craft::ui::shell::embed::before_input(ctx, |out| {
                    let mut input = t.app.frame_input(out);
                    // WordCraft's top row as tall as DeckCraft's and GridCraft's, where the
                    // suite's window buttons go.
                    input.root.sizes = t.suite_sizes(&input.root.sizes);
                    if let Some(zoom) = suite_zoom {
                        input.root.scale = craft::ui::runtime::env::Scale::new(zoom);
                    }
                    input
                });
            }
            Doc::Deck(t) => {
                t.app.raw_input_hook(ctx, raw);
                hold_escapes(raw);
            }
            Doc::Grid(t) => {
                t.app.raw_input_hook(ctx, raw);
                hold_escapes(raw);
            }
            #[cfg(feature = "markd")]
            Doc::Mark(t) => {
                // A click on the window outside the page takes the keyboard back from it.
                if t.has_focus()
                    && raw
                        .events
                        .iter()
                        .any(|e| matches!(e, egui::Event::PointerButton { pressed: true, .. }))
                {
                    t.unfocus();
                }
            }
        }
    }

    pub fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        match self {
            Doc::Word(t) => {
                t.app.logic(ctx);
                t.panels.pump_with(t.app.dialog_host_mut(), Some(frame));
                // The suite decides about closing its window itself (`check_close` per tab), so the
                // runtime's close path only gets the platform quit (macOS) from here.
                craft::ui::shell::embed::logic(ctx, || {
                    craft::ui::shell::embed::CloseDecision::Close
                });
            }
            Doc::Deck(t) => {
                t.app.logic(ctx);
            }
            Doc::Grid(t) => {
                t.app.logic(ctx);
                t.app.poll_printing(ctx);
            }
            #[cfg(feature = "markd")]
            Doc::Mark(_) => {}
        }
    }

    /// The zoom factor the app sets for its own interface size each frame (see `pinned_zoom` in
    /// `app.rs`), or `None` for an app that sets none.
    pub fn own_zoom(&self, _ctx: &egui::Context) -> Option<f32> {
        match self {
            // WordCraft sets no zoom in its frame: the runtime takes its size from the frame's
            // input (`raw_input_hook`).
            Doc::Word(_) => None,
            Doc::Deck(t) => Some(t.app.ui.ui_scale.clamp(0.5, 3.0)),
            Doc::Grid(t) => Some(t.app.ui.zoom_factor()),
            #[cfg(feature = "markd")]
            Doc::Mark(_) => None,
        }
    }

    /// The app draws its own top row (AutoSave, the file name, Share, Search), where the window
    /// buttons can go (`TitleBar::InApp`).
    pub fn has_title_bar(&self) -> bool {
        match self {
            Doc::Word(_) | Doc::Deck(_) => true,
            Doc::Grid(t) => t.app.chrome.title_bar,
            #[cfg(feature = "markd")]
            Doc::Mark(_) => false,
        }
    }

    /// Keeps `width` free at the right end of the app's top row, for the window buttons.
    /// The height of the app's own top row, where the suite's window buttons go (`TitleBar::InApp`).
    pub fn title_bar_height(&self) -> f32 {
        match self {
            // WordCraft's top row is craft's title bar, whose height comes from its size tokens.
            Doc::Word(t) if t.title_h > 0.0 => t.title_h,
            _ => crate::tabbar::APP_TITLE_H,
        }
    }

    pub fn set_title_bar_end(&mut self, width: f32) {
        match self {
            Doc::Word(t) => t.app.title_bar_end = width,
            Doc::Deck(t) => t.app.title_bar_end = width,
            Doc::Grid(t) => t.app.chrome.title_bar_end = width,
            #[cfg(feature = "markd")]
            Doc::Mark(_) => {}
        }
    }

    /// A slideshow fills the screen: the suite's title bar, tab bar and side panels step aside
    /// so the slides get the whole window (a show "browsed by an individual" stays in a window).
    pub fn presenting(&self) -> bool {
        match self {
            Doc::Deck(t) => t.app.show.as_ref().is_some_and(|s| {
                !s.reading
                    && t.app
                        .session
                        .doc()
                        .map_or(true, |d| d.doc.show.show_type != "browsed")
            }),
            _ => false,
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        match self {
            Doc::Word(t) => {
                craft::ui::shell::embed::before_ui(ui.ctx(), frame);
                t.app.ui(ui);
                t.title_h = craft::ui::runtime::env::Env::of(ui).tokens.size.bar.title;
                t.panels.pump_with(t.app.dialog_host_mut(), Some(frame));
            }
            Doc::Deck(t) => {
                give_back_escapes(ui.ctx());
                t.app.ui(ui);
            }
            Doc::Grid(t) => {
                give_back_escapes(ui.ctx());
                t.app.ui(ui);
            }
            #[cfg(feature = "markd")]
            Doc::Mark(t) => t.ui(ui, frame),
        }
    }

    /// Runs one of the app's commands on this tab, as its own automation does (Ask AI reads the
    /// document and applies the changes you accept this way).
    #[cfg(feature = "ai")]
    pub fn command(
        &mut self,
        id: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        match self {
            Doc::Word(t) => t.app.execute(id, params),
            Doc::Deck(t) => t.app.run(id, params),
            Doc::Grid(t) => t.app.run(id, params),
            #[cfg(feature = "markd")]
            Doc::Mark(t) => t.command(id, params),
        }
    }

    /// Starts closing the tab.
    pub fn check_close(&mut self) -> CloseCheck {
        match self {
            Doc::Word(t) => {
                if t.app.printing.busy() {
                    return CloseCheck::Busy(
                        "Wait for the print job to finish submitting before closing.".into(),
                    );
                }
                // WordCraft asks about unsaved changes itself (File › Close), and says when it's
                // done through `quit_requested`.
                if t.app.close_requested() {
                    CloseCheck::Now
                } else {
                    CloseCheck::AppAsks
                }
            }
            // Markd asks about unsaved changes in its page; its answer closes the tab.
            #[cfg(feature = "markd")]
            Doc::Mark(t) => {
                if t.check_close() {
                    CloseCheck::Now
                } else {
                    CloseCheck::AppAsks
                }
            }
            Doc::Grid(t) if t.app.printing.busy() => CloseCheck::Busy(
                "Wait for the print job to finish submitting before closing.".into(),
            ),
            _ if self.dirty() => CloseCheck::Ask,
            _ => CloseCheck::Now,
        }
    }

    /// The app wants its tab closed: WordCraft's Save prompt was answered, or File › Close was
    /// chosen with nothing unsaved (in WordCraft on its own, both close the window).
    pub fn close_confirmed(&mut self) -> bool {
        match self {
            Doc::Word(t) => t.app.quit_requested,
            #[cfg(feature = "markd")]
            Doc::Mark(t) => t.close_confirmed(),
            _ => false,
        }
    }

    /// Save for the suite's Save prompt; true when nothing is left unsaved.
    pub fn save_for_close(&mut self) -> Result<bool, String> {
        match self {
            Doc::Word(t) => t
                .app
                .run("file.save", json!({}))
                .map(|_| !t.app.session.dirty),
            Doc::Deck(t) => Ok(t.app.save_all()),
            Doc::Grid(t) => {
                let has_path = t.app.session.active().is_some_and(|d| d.path.is_some());
                let result = if has_path {
                    t.app.session.execute("file.save", json!({}))
                } else {
                    let name = format!(
                        "{}.xlsx",
                        t.app
                            .session
                            .active()
                            .map(|d| d.display_title())
                            .unwrap_or_else(|| "Book1".into())
                    );
                    match rfd::FileDialog::new()
                        .set_file_name(&name)
                        .add_filter("Excel Workbook (.xlsx)", &["xlsx"])
                        .save_file()
                    {
                        Some(p) => t
                            .app
                            .session
                            .execute("file.saveAs", json!({ "path": p.to_string_lossy() })),
                        None => return Ok(false),
                    }
                };
                result.map_err(|e| e.to_string())?;
                Ok(!self.dirty())
            }
            // Not asked: Markd tabs ask in their page (`check_close`).
            #[cfg(feature = "markd")]
            Doc::Mark(t) => Ok(!t.dirty()),
        }
    }

    /// Don't Save: drop what's unsaved (and DeckCraft's AutoRecover copy of it).
    pub fn discard(&mut self) {
        if let Doc::Deck(t) = self {
            let _ = t.app.session.execute("file.recovery.discard", &json!({}));
            t.app.quit_confirmed = true;
        }
    }

    /// Lets DeckCraft close without its own quit prompt when the window closes.
    pub fn allow_window_close(&mut self) {
        if let Doc::Deck(t) = self {
            t.app.quit_confirmed = true;
        }
    }

    pub fn save_prefs(&self) {
        match self {
            Doc::Word(_) => word_save_prefs(),
            Doc::Deck(t) => deck_save_prefs(&t.app),
            Doc::Grid(t) => grid_save_prefs(&t.app),
            // The page keeps its own settings.
            #[cfg(feature = "markd")]
            Doc::Mark(_) => {}
        }
    }
}

fn unreachable_kind() -> Result<Doc, String> {
    Err("not an app".into())
}

/// Things every WordCraft tab shares, done once per run (as `main.rs` does before the window).
pub fn init_once() {
    if no_prefs() || std::env::var_os("WORDCRAFT_NO_PREFS").is_some() {
        return;
    }
    // Fonts the user added in WordCraft (#582) live in `fonts` in its settings folder.
    if let Some(dir) = wordcraft_control_key::settings_dir().map(|d| d.join("fonts")) {
        let (loaded, skipped) = wordcraft_fonts::FontDb::global().load_user_fonts(&dir);
        if !loaded.is_empty() || !skipped.is_empty() {
            log::info!(
                "user fonts: {} loaded, {} skipped from {}",
                loaded.len(),
                skipped.len(),
                dir.display()
            );
        }
    }
}

pub fn finish_print_jobs() {
    // Jobs being sent finish first, so the spooler has them before the process exits.
    if let Some(shared) = WORD.get()
        && let Ok(spools) = shared.spools.lock()
    {
        for spool in spools.iter() {
            spool.shutdown();
        }
    }
    grid_print::finish_pending_jobs();
}

// ---- WordCraft (upstream/wordcraft/apps/wordcraft/src/main.rs) -------------------------------

/// What every WordCraft tab shares: one settings store (WordCraft's `config.toml`) and the print
/// spools to wait for at exit. The craft runtime is installed once, on the suite's context.
struct WordShared {
    settings: craft::settings::SharedSettings<wordcraft_ui_egui::prefs::Prefs>,
    spools: std::sync::Mutex<Vec<craft::print::spool::Spool>>,
}

static WORD: std::sync::OnceLock<WordShared> = std::sync::OnceLock::new();

fn word_shared() -> &'static WordShared {
    WORD.get_or_init(|| {
        // The suite remembers the window, not each tab: the window place stays in memory.
        let (settings, report) = word_prefs::open(
            word_prefs_enabled(),
            &mut craft::window::restore::Store::in_memory(),
        );
        if report.has_problems() {
            log::warn!("WordCraft preferences: {report:?}");
        }
        WordShared {
            settings,
            spools: std::sync::Mutex::new(Vec::new()),
        }
    })
}

/// The interface language WordCraft's settings ask for, else the system's.
fn word_lang() -> wordcraft_ui_egui::i18n::Lang {
    wordcraft_ui_egui::i18n::Lang::from_pref(&word_shared().settings.lock().get().language)
}

/// The interface fonts WordCraft draws with, for the suite's font union (`look.rs`).
pub fn word_font_definitions() -> egui::FontDefinitions {
    crate::look::merged(
        &wordcraft_ui_egui::theme::font_definitions(),
        &wordcraft_ui_egui::ui_fonts(word_lang())
            .stack()
            .flat_definitions(),
    )
}

/// Installs the craft runtime WordCraft runs on, once per context, from eframe's creation context
/// (as WordCraft's `main.rs` does): installed during a pass, its hooks miss that pass.
pub fn word_install_runtime(ctx: &egui::Context) {
    static INSTALLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if INSTALLED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let wake = {
        let ctx = ctx.clone();
        move || ctx.request_repaint()
    };
    let spec = craft::ui::InstallSpec::new(
        craft::host::target::ShellInfo::current(),
        std::sync::Arc::new(craft::window::system::SystemWindows),
    )
    .app_id("ai.storyteller.wordcraft")
    .system(craft::platform::appearance::SystemReader::start(wake))
    .clipboard(craft::platform::clipboard::Clipboard::new(
        craft::platform::clipboard::SystemClipboard::new().decoder(word_decode_png),
    ))
    .placement(std::sync::Arc::new(std::sync::Mutex::new(
        craft::window::restore::Store::in_memory(),
    )));
    if let Err(e) =
        craft::ui::shell::embed::install(ctx, spec, &wordcraft_ui_egui::ui_fonts(word_lang()))
    {
        log::warn!("WordCraft: the runtime could not be installed: {e}");
    }
}

/// A PNG as the pixels the system clipboard takes (as `main.rs`'s `decode_png`).
fn word_decode_png(bytes: &[u8]) -> Option<craft::platform::clipboard::ClipboardImage> {
    let rgba = wordcraft_geom::picture::decode_memory(bytes)
        .ok()?
        .to_rgba8();
    Some(craft::platform::clipboard::ClipboardImage {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

impl WordTab {
    fn new(ctx: &egui::Context) -> WordTab {
        let shared = word_shared();
        let settings = shared.settings.clone();
        let wake = {
            let ctx = ctx.clone();
            move || ctx.request_repaint()
        };
        let (file_service, panels) =
            craft::dialogs::service::FileService::new(craft::host::Wake::new(wake));
        let host = std::sync::Arc::new(
            craft::host::Host::builder(wordcraft_ui_egui::APP)
                .i18n(wordcraft_ui_egui::i18n::catalogs())
                .files(std::sync::Arc::new(file_service))
                .settings(std::sync::Arc::new(settings.clone()))
                .lang(word_lang().craft_lang())
                .build(),
        );
        // The system region picks the new document's paper, the units and the decimal separator.
        let region = word_region::system();
        let mut session = wordcraft_engine::Session::new(wordcraft_engine::blank_document(&region));
        session.system_region = region;
        // The custom dictionary's words (#40) count as loaded settings.
        if word_prefs_enabled()
            && let Some(path) = word_prefs::user_dict_path()
        {
            word_prefs::load_user_dictionary(&mut session, &settings, path);
        }
        let spool = craft::print::spool::Spool::new(host.jobs_shared().clone());
        if let Ok(mut spools) = shared.spools.lock() {
            spools.push(spool.clone());
        }
        let services = wordcraft_ui_egui::Services {
            print: Some(spool),
            templates_dir: wordcraft_control_key::settings_dir().map(|d| d.join("Templates")),
            ..Default::default()
        };
        let mut app = wordcraft_ui_egui::WordApp::new(session, services)
            .with_host(host)
            .with_settings(settings);
        // A region chosen in File › Options replaces the system's for the blank document too.
        if app.session.prefs.region.is_some() {
            let doc = app.session.blank_document();
            app.replace_startup_document(doc);
        }
        WordTab {
            app,
            panels,
            title_h: 0.0,
            sizes: None,
        }
    }
}

impl WordTab {
    /// `own` (WordCraft's size overrides) with the title bar at the suite's top-row height.
    fn suite_sizes(
        &mut self,
        own: &std::sync::Arc<craft::theme::AppSizes>,
    ) -> std::sync::Arc<craft::theme::AppSizes> {
        if let Some((from, made)) = &self.sizes
            && std::sync::Arc::ptr_eq(from, own)
        {
            return made.clone();
        }
        let mut sizes = (**own).clone();
        // Each size set's own map wins over `all`, so every map gets it.
        for map in [&mut sizes.all, &mut sizes.compact, &mut sizes.comfortable] {
            map.insert(
                "size.bar.title".into(),
                craft::theme::SizeValue::Number(crate::tabbar::APP_TITLE_H),
            );
        }
        let made = std::sync::Arc::new(sizes);
        self.sizes = Some((own.clone(), made.clone()));
        made
    }
}

fn word_prefs_enabled() -> bool {
    !no_prefs() && std::env::var_os("WORDCRAFT_NO_PREFS").is_none()
}

/// Writes WordCraft's settings (the tabs share one store; it saves what changed).
fn word_save_prefs() {
    if !word_prefs_enabled() {
        return;
    }
    if let Some(shared) = WORD.get()
        && let Err(e) = shared.settings.lock().flush()
    {
        log::warn!("WordCraft preferences: {e}");
    }
}

// ---- Esc in Slide and Sheet tabs ---------------------------------------------------------------

thread_local! {
    /// This pass's Esc key events, kept away from WordCraft's craft runtime (fix 14).
    static HELD_ESCAPES: RefCell<Vec<egui::Event>> = const { RefCell::new(Vec::new()) };
}

/// Takes the Esc key events out of a Slide or Sheet tab's input before the pass begins. WordCraft's
/// craft runtime is installed on the whole window and takes an Esc that no craft control has
/// focus for as its own "cancel", so DeckCraft never saw it: a slideshow didn't end on Esc.
fn hold_escapes(raw: &mut egui::RawInput) {
    let mut held = Vec::new();
    raw.events.retain(|e| {
        let esc = matches!(
            e,
            egui::Event::Key {
                key: egui::Key::Escape,
                ..
            }
        );
        if esc {
            held.push(e.clone());
        }
        !esc
    });
    HELD_ESCAPES.with(|h| h.borrow_mut().extend(held));
}

/// Hands the held Esc events back to the pass, after the runtime's begin step, for the tab's app.
/// It runs at the start of the tab's `ui`: input given back in `logic` is gone again by then.
fn give_back_escapes(ctx: &egui::Context) {
    let held = HELD_ESCAPES.with(|h| std::mem::take(&mut *h.borrow_mut()));
    if held.is_empty() {
        return;
    }
    ctx.input_mut(|i| {
        for e in held {
            if let egui::Event::Key { key, pressed, .. } = e {
                if pressed {
                    i.keys_down.insert(key);
                } else {
                    i.keys_down.remove(&key);
                }
            }
            i.events.push(e);
        }
    });
}

// ---- DeckCraft (upstream/deckcraft/apps/deckcraft/src/main.rs) -------------------------------

/// Counts the displays through the suite's window. Set once, from eframe's creation context. A
/// closure, so this file doesn't name `winit` (a Linux-only dependency of the suite).
type DisplayCounter = Box<dyn Fn() -> usize + Send + Sync>;
static SUITE_DISPLAYS: std::sync::OnceLock<DisplayCounter> = std::sync::OnceLock::new();

/// Keeps the suite window's display counter for [`deck_display_count`].
pub fn set_suite_window(count: DisplayCounter) {
    let _ = SUITE_DISPLAYS.set(count);
}

/// How many displays are connected, as standalone DeckCraft counts them. Presenter View needs a
/// second one; a host that can't tell (`None`) gets Presenter View even on one screen, where the
/// window that ends up behind stalls the show: slides don't change and Esc doesn't end it.
fn deck_display_count() -> Option<usize> {
    let n = SUITE_DISPLAYS.get()?();
    (n > 0).then_some(n)
}

impl DeckTab {
    fn new() -> DeckTab {
        let mut app =
            deckcraft_ui_egui::SlideApp::new(deckcraft_engine::Session::new(), deck_services());
        if deck_prefs_enabled() {
            if let Some(p) = deck_dir().map(|d| d.join("ui.json"))
                && let Ok(bytes) = std::fs::read(&p)
                && let Ok(ui) = serde_json::from_slice::<deckcraft_ui_egui::UiState>(&bytes)
            {
                app.ui = ui;
            }
            if let Some(p) = deck_dir().map(|d| d.join("prefs.json"))
                && let Ok(bytes) = std::fs::read(&p)
                && let Ok(prefs) = serde_json::from_slice::<deckcraft_engine::Prefs>(&bytes)
            {
                app.session.prefs = prefs;
            }
        }
        // AutoRecover stays off: DeckCraft keeps one recovery folder per user, and several
        // DeckCraft tabs reading and clearing it would recover (or discard) each other's files.
        app.session.recovery_dir = None;
        app.integrated_titlebar = false;
        // Craft Suite: Presenter View only with a second display, as in DeckCraft itself.
        app.services.displays = Some(Box::new(deck_display_count));
        DeckTab { app }
    }
}

fn deck_prefs_enabled() -> bool {
    !no_prefs() && std::env::var_os("DECKCRAFT_NO_PREFS").is_none()
}

fn deck_dir() -> Option<std::path::PathBuf> {
    crate::settings::config_dir().map(|c| c.join("deckcraft"))
}

fn deck_save_prefs(app: &deckcraft_ui_egui::SlideApp) {
    if !deck_prefs_enabled() {
        return;
    }
    let Some(dir) = deck_dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(bytes) = serde_json::to_vec_pretty(&app.ui) {
        let _ = std::fs::write(dir.join("ui.json"), bytes);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(&app.session.prefs) {
        let _ = std::fs::write(dir.join("prefs.json"), bytes);
    }
}

fn deck_services() -> deckcraft_ui_egui::Services {
    deckcraft_ui_egui::Services {
        pick_open: Some(Box::new(|purpose: &str| {
            let d = rfd::FileDialog::new();
            let d = match purpose {
                "picture" => d.add_filter(
                    "Pictures",
                    &["png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff"],
                ),
                "audio" => d.add_filter(
                    "Audio",
                    &[
                        "wav", "mp3", "m4a", "m4b", "aac", "flac", "ogg", "oga", "opus", "aif",
                        "aiff", "aifc", "caf", "wma", "weba", "mka",
                    ],
                ),
                "video" => d.add_filter("Video", &["mp4", "m4v", "mov", "webm", "mkv", "wmv"]),
                _ => d
                    .add_filter("Presentations", &["deckcraft", "pptx", "potx", "ppsx"])
                    .add_filter("DeckCraft", &["deckcraft"])
                    .add_filter("PowerPoint", &["pptx", "potx", "ppsx"])
                    .add_filter("Outline", &["txt", "md"]),
            };
            d.pick_file().map(|p| p.to_string_lossy().to_string())
        })),
        pick_save: Some(Box::new(|name: &str| {
            rfd::FileDialog::new()
                .set_file_name(name)
                .save_file()
                .map(|p| p.to_string_lossy().to_string())
        })),
        read: Some(Box::new(|p: &str| {
            std::fs::read(p).map_err(|e| e.to_string())
        })),
        write: Some(Box::new(|p: &str, b: &[u8]| {
            std::fs::write(p, b).map_err(|e| e.to_string())
        })),
        clipboard_image: Some(Box::new(|| {
            let mut cb = arboard::Clipboard::new().ok()?;
            let img = cb.get_image().ok()?;
            let rgba = image::RgbaImage::from_raw(
                img.width as u32,
                img.height as u32,
                img.bytes.into_owned(),
            )?;
            let mut out = Vec::new();
            rgba.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
                .ok()?;
            Some(out)
        })),
        // `DECKCRAFT_NO_AUDIO` plays media silently, as in DeckCraft itself.
        audio_out: std::env::var_os("DECKCRAFT_NO_AUDIO").is_none().then(|| {
            Box::new(deck_audio::CpalOut::default()) as Box<dyn deckcraft_media::AudioOut>
        }),
        ..Default::default()
    }
}

// ---- GridCraft (upstream/gridcraft/apps/gridcraft/src/main.rs) -------------------------------

impl GridTab {
    fn new() -> GridTab {
        let mut session = gridcraft_engine::Session::new();
        session.new_workbook();
        let mut app = gridcraft_ui_egui::SheetApp::new(session, grid_services());
        app.watch_desktop_theme();
        app.after_engine();
        grid_load_prefs(&mut app);
        GridTab {
            app,
            context_ready: false,
        }
    }
}

fn grid_prefs_enabled() -> bool {
    !no_prefs() && std::env::var_os("GRIDCRAFT_NO_PREFS").is_none()
}

fn grid_dir() -> Option<std::path::PathBuf> {
    crate::settings::config_dir().map(|c| c.join("gridcraft"))
}

fn grid_load_prefs(app: &mut gridcraft_ui_egui::SheetApp) {
    if !grid_prefs_enabled() {
        return;
    }
    // First run (or a ui.json without a usable language): follow the desktop's language and
    // light or dark appearance, until they're chosen and saved in ui.json.
    app.ui.language = gridcraft_ui_egui::i18n::Language::system();
    app.ui.system_theme = true;
    let Some(dir) = grid_dir() else { return };
    if let Ok(b) = std::fs::read(dir.join("ui.json"))
        && let Ok(ui) = serde_json::from_slice::<gridcraft_ui_egui::UiState>(&b)
    {
        let saved = serde_json::from_slice(&b)
            .ok()
            .and_then(|v| gridcraft_ui_egui::i18n::saved_language(&v));
        let language = saved.unwrap_or(app.ui.language);
        app.ui = ui;
        app.ui.language = language;
    }
    if let Ok(b) = std::fs::read(dir.join("prefs.json"))
        && let Ok(p) = serde_json::from_slice(&b)
    {
        app.session.prefs = p;
    }
}

fn grid_save_prefs(app: &gridcraft_ui_egui::SheetApp) {
    if !grid_prefs_enabled() {
        return;
    }
    let Some(dir) = grid_dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(b) = serde_json::to_vec_pretty(&app.ui) {
        let _ = std::fs::write(dir.join("ui.json"), b);
    }
    if let Ok(b) = serde_json::to_vec_pretty(&app.session.prefs) {
        let _ = std::fs::write(dir.join("prefs.json"), b);
    }
}

fn read_clipboard<T>(
    handle: &RefCell<Option<arboard::Clipboard>>,
    read: impl FnOnce(&mut arboard::Clipboard) -> Result<T, arboard::Error>,
) -> Option<T> {
    let mut clipboard = handle.try_borrow_mut().ok()?;
    if clipboard.is_none() {
        *clipboard = arboard::Clipboard::new().ok();
    }
    read(clipboard.as_mut()?).ok()
}

fn grid_services() -> gridcraft_ui_egui::Services {
    // Keep the owner alive: X11/Wayland serve clipboard data from this handle.
    let clipboard: Rc<RefCell<Option<arboard::Clipboard>>> = Rc::default();
    let (html_clipboard, text_clipboard) = (clipboard.clone(), clipboard.clone());
    gridcraft_ui_egui::Services {
        copy_html: Some(Box::new(move |html, text| {
            let mut clipboard = clipboard.borrow_mut();
            if clipboard.is_none() {
                *clipboard = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?);
            }
            clipboard
                .as_mut()
                .ok_or("clipboard unavailable")?
                .set_html(html, Some(text))
                .map_err(|e| e.to_string())
        })),
        paste_html: Some(Box::new(move || {
            read_clipboard(&html_clipboard, |clipboard| clipboard.get().html())
        })),
        paste_text: Some(Box::new(move || {
            read_clipboard(&text_clipboard, |clipboard| clipboard.get_text())
        })),
        pick_open: Some(Box::new(|| {
            rfd::FileDialog::new()
                .add_filter(
                    "Spreadsheets",
                    &[
                        "xlsx", "xlsm", "xls", "xlsb", "ods", "csv", "tsv", "txt", "json",
                    ],
                )
                .add_filter("Excel Workbook", &["xlsx", "xlsm"])
                .add_filter("Excel 97-2003 Workbook (import)", &["xls"])
                .add_filter("Excel Binary Workbook (data import)", &["xlsb"])
                .add_filter("OpenDocument Spreadsheet (data import)", &["ods"])
                .add_filter("CSV", &["csv"])
                .pick_file()
                .and_then(|p| p.to_str().map(str::to_string))
        })),
        pick_picture: Some(Box::new(|| {
            rfd::FileDialog::new()
                .add_filter("Pictures (PNG, JPEG)", &["png", "jpg", "jpeg"])
                .pick_file()
                .and_then(|p| p.to_str().map(str::to_string))
        })),
        pick_save: Some(Box::new(|suggested: &str| {
            let path = std::path::Path::new(suggested);
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Book1")
                .to_string();
            // The suggested name's type (an export asks for .pdf, .csv or .html) comes first.
            const TYPES: [(&str, &str); 4] = [
                ("Excel Workbook (.xlsx)", "xlsx"),
                ("CSV UTF-8 (.csv)", "csv"),
                ("Web Page (.html)", "html"),
                ("PDF (.pdf)", "pdf"),
            ];
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .filter(|e| TYPES.iter().any(|(_, x)| x == e));
            let ext = ext.unwrap_or_else(|| "xlsx".to_string());
            let mut dialog = rfd::FileDialog::new().set_file_name(format!("{stem}.{ext}"));
            for (label, x) in TYPES
                .iter()
                .filter(|(_, x)| *x == ext)
                .chain(TYPES.iter().filter(|(_, x)| *x != ext))
            {
                dialog = dialog.add_filter(*label, &[*x]);
            }
            dialog
                .save_file()
                .and_then(|p| p.to_str().map(str::to_string))
        })),
        open_url: Some(Box::new(|url: &str| grid_open_with_system(url))),
        printers: Some(grid_print::discover()),
        print_native: Some(grid_print::submit()),
        ..Default::default()
    }
}

/// Opens a link with the system's default application: http, https and mailto only.
fn grid_open_with_system(target: &str) {
    let gridcraft_engine::links::LinkKind::External(target) =
        gridcraft_engine::links::classify(target)
    else {
        log::warn!("refused to open {target:?}: only http, https and mailto links are opened");
        return;
    };
    crate::system::open(target.as_str());
}

/// A font a document uses that isn't installed, and the one shown in its place when the app says.
pub struct MissingFont {
    pub name: String,
    pub shown_with: Option<String>,
}

/// Renames the font `from` to `to` in a JSON tree: in every string value of a `keys` field.
fn replace_font_names(v: &mut serde_json::Value, from: &str, to: &str, keys: &[&str]) -> usize {
    let mut n = 0;
    match v {
        serde_json::Value::Object(map) => {
            for (k, child) in map.iter_mut() {
                match child {
                    serde_json::Value::String(name)
                        if keys.contains(&k.as_str())
                            && name.trim().eq_ignore_ascii_case(from.trim()) =>
                    {
                        *name = to.to_string();
                        n += 1;
                    }
                    _ => n += replace_font_names(child, from, to, keys),
                }
            }
        }
        serde_json::Value::Array(items) => {
            for child in items {
                n += replace_font_names(child, from, to, keys);
            }
        }
        _ => {}
    }
    n
}

/// GridCraft's styles name their font as `"font": {"name": …}`.
fn replace_cell_font_names(v: &mut serde_json::Value, from: &str, to: &str) -> usize {
    let mut n = 0;
    match v {
        serde_json::Value::Object(map) => {
            if let Some(serde_json::Value::Object(font)) = map.get_mut("font")
                && let Some(serde_json::Value::String(name)) = font.get_mut("name")
                && name.trim().eq_ignore_ascii_case(from.trim())
            {
                *name = to.to_string();
                n += 1;
            }
            for (k, child) in map.iter_mut() {
                if k != "font" {
                    n += replace_cell_font_names(child, from, to);
                }
            }
        }
        serde_json::Value::Array(items) => {
            for child in items {
                n += replace_cell_font_names(child, from, to);
            }
        }
        _ => {}
    }
    n
}

#[cfg(test)]
mod font_tests {
    use super::*;

    #[test]
    fn font_names_are_replaced_only_in_font_fields() {
        let mut v = json!({"font": "Aptos", "text": "Aptos", "styles": [{"fontCs": "aptos "}, {"minorFont": "Calibri"}]});
        assert_eq!(
            replace_font_names(&mut v, "Aptos", "Inter", &["font", "fontCs", "minorFont"]),
            2
        );
        assert_eq!(
            v,
            json!({"font": "Inter", "text": "Aptos", "styles": [{"fontCs": "Inter"}, {"minorFont": "Calibri"}]})
        );
        let mut g = json!({"styles": [{"font": {"name": "Calibri", "size": 11}}, {"font": {"name": "Arial"}}]});
        assert_eq!(replace_cell_font_names(&mut g, "calibri", "Carlito"), 1);
        assert_eq!(g["styles"][0]["font"]["name"], "Carlito");
    }
}
