use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use super::{SlideApp, Ui, json, run};
use crate::theme::Tokens;
use craft::behavior::keyed;
use craft::i18n::Word;
use craft::ui::contract::{ActivateOn, CollectionEvent, Props as _, SelectMode, Show as _, ShowCollection as _};
use craft::ui::display::{Shade, Text};
use craft::ui::list::ThumbAspect;
use craft::ui::primitives::{
    ContentPainterCx, LoadedPicture, Priority, Revision, StateLook, ThumbPaint, ThumbRender, ThumbRequest, ThumbSource, ThumbnailOptions, Thumbnails,
};
use craft::ui::runtime::env::Label;
use craft::ui::tile_grid::{CaptionPlace, ColumnRule, Tile, TileGrid, TilePartEvent};
use deckcraft_color::ColorScheme;
use deckcraft_engine::Selection;
use deckcraft_engine::cmd::ideas;
use deckcraft_model::{Presentation, ShapeKind};
use egui::{Color32, CornerRadius, Rect, Sense, Stroke, vec2};

struct IdeaThumbs {
    doc: Arc<Presentation>,
    selection: Selection,
    slide: usize,
    uid: u64,
    revision: u64,
    /// Craft Suite: the slide's own master, which Design › Variants and Themes change (not always
    /// the first).
    master: usize,
    /// Craft Suite: the current theme in its other colours, as Design › Variants offers them.
    variants: Vec<ColorScheme>,
    /// Craft Suite: whole-presentation previews that look exactly like the slide as it is (a slide
    /// with its own fixed colours and fonts ignores theme colours and fonts); filled in by the
    /// background renders and left out of the pane.
    same: Arc<Mutex<HashSet<String>>>,
}

/// The slide as it would look under `key`: `layout:{id}:{variant}` (Craft Suite: a layout idea in
/// one of its accent colours), `variant:{i}` (Craft Suite: a colour variant of the theme) or
/// `theme:{name}`, applied as `design.theme` applies it.
fn preview_doc(doc: &Presentation, selection: &Selection, slide: usize, master: usize, variants: &[ColorScheme], key: &str) -> Option<Presentation> {
    let mut doc = doc.clone();
    if let Some(rest) = key.strip_prefix("layout:") {
        let (id, variant) = rest.rsplit_once(':').and_then(|(id, v)| Some((id, v.parse().ok()?))).unwrap_or((rest, 0));
        ideas::apply_idea_variant(&mut doc, selection, slide, id, variant).ok()?;
    } else if let Some(i) = key.strip_prefix("variant:") {
        let colors = variants.get(i.parse::<usize>().ok()?)?;
        Arc::make_mut(doc.masters.get_mut(master)?).theme.colors = colors.clone();
    } else if let Some(name) = key.strip_prefix("theme:") {
        let theme = deckcraft_model::theme::builtin_themes().into_iter().find(|theme| theme.name == name)?;
        // Craft Suite: the slide's own master, as `design.theme` changes it.
        let m = Arc::make_mut(doc.masters.get_mut(master)?);
        m.name = theme.name.clone();
        m.theme = theme;
        m.color_map = vec![];
    } else {
        return None;
    }
    Some(doc)
}

/// Craft Suite: whether the whole-presentation preview `key` draws the slide exactly as it is.
fn looks_unchanged(source: &IdeaThumbs, key: &str, opts: &deckcraft_render::RenderOpts) -> bool {
    if key.starts_with("layout:") {
        return false;
    }
    let Some(doc) = preview_doc(&source.doc, &source.selection, source.slide, source.master, &source.variants, key) else { return false };
    deckcraft_render::render_slide(&doc, source.slide, opts).pixels == deckcraft_render::render_slide(&source.doc, source.slide, opts).pixels
}

fn render_opts(doc: &Presentation, side: u32) -> deckcraft_render::RenderOpts {
    let (width, height) = (doc.slide_size.width.max(1.0), doc.slide_size.height.max(1.0));
    let scale = f64::from(side) / width.max(height);
    let size = ((width * scale).round().max(1.0) as u32, (height * scale).round().max(1.0) as u32);
    deckcraft_render::RenderOpts { scale, size: Some(size), ..Default::default() }
}

impl ThumbSource<String> for IdeaThumbs {
    fn revision(&self, _key: &String, _request: &ThumbRequest) -> Revision {
        Revision::of(&(self.uid, self.revision, self.slide))
    }

    fn render(&self, key: &String, request: &ThumbRequest) -> ThumbRender {
        let (doc, selection, slide, key, side) = (self.doc.clone(), self.selection.clone(), self.slide, key.clone(), request.side);
        let (master, variants, same) = (self.master, self.variants.clone(), self.same.clone());
        ThumbRender::Later(Box::new(move |cancel| {
            if cancel.is_cancelled() {
                return Ok(LoadedPicture::Blank);
            }
            let Some(preview) = preview_doc(&doc, &selection, slide, master, &variants, &key) else {
                return Ok(LoadedPicture::Blank);
            };
            if cancel.is_cancelled() {
                return Ok(LoadedPicture::Blank);
            }
            let opts = render_opts(&preview, side);
            let image = deckcraft_render::render_slide(&preview, slide, &opts);
            // Craft Suite: remember whole-presentation previews that change nothing on this slide.
            if !key.starts_with("layout:") && deckcraft_render::render_slide(&doc, slide, &opts).pixels == image.pixels {
                same.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(key.clone());
            }
            Ok(LoadedPicture::Image(crate::textures::to_color_image(&image, false)))
        }))
    }
}

fn paint(cx: &ContentPainterCx<'_>, rect: Rect, key: &String, thumbs: &Thumbnails<String>, source: &IdeaThumbs) {
    let request = ThumbRequest::for_cell(rect.width().max(rect.height()), cx.painter.ctx().pixels_per_point());
    let state = thumbs.state(cx.painter.ctx(), source, key, &request, Priority::VISIBLE);
    thumbs.paint(cx, rect, &state, &ThumbPaint::default().checker(false).states(StateLook::Captioned));
}

fn grid(
    ui: &mut Ui,
    label: Word,
    salt: &str,
    entries: &[(String, Label)],
    source: &IdeaThumbs,
    thumbs: &Thumbnails<String>,
) -> Vec<CollectionEvent<String, TilePartEvent>> {
    let aspect = (source.doc.slide_size.width.max(1.0) / source.doc.slide_size.height.max(1.0)) as f32;
    let order = keyed(entries, |entry| entry.0.clone());
    TileGrid::<String>::new(label)
        .id_salt(salt)
        .column_rule(ColumnRule::Exactly(1))
        .caption(CaptionPlace::None)
        .aspect(aspect)
        .select(SelectMode::None)
        .activate(ActivateOn::Click)
        .natural_height(true)
        .show_items(ui, &order, &mut |key, item| {
            let tip = entries[item.at].1.clone();
            let key = key.clone();
            Tile::new(tip.clone()).tooltip(tip).thumb(ThumbAspect::from_ratio(aspect), move |cx, rect| paint(cx, rect, &key, thumbs, source))
        })
        .response
        .events
}

/// Craft Suite: what the pane remembers between frames: the colour chip under the pointer (its
/// idea is previewed in that colour) and why the pane opened itself, if it did.
#[derive(Clone, Default)]
struct PaneState {
    hover: Option<(String, usize)>,
    opened_for: Option<&'static str>,
}

fn state_id() -> egui::Id {
    egui::Id::new("craft-suite.design-ideas-pane")
}

/// Craft Suite: the previews found to change nothing, for one deck revision and slide.
fn same_set(ctx: &egui::Context, key: (u64, u64, usize)) -> Arc<Mutex<HashSet<String>>> {
    let id = egui::Id::new("craft-suite.design-ideas-same");
    ctx.data_mut(|d| {
        let slot: &mut ((u64, u64, usize), Arc<Mutex<HashSet<String>>>) = d.get_temp_mut_or_default(id);
        if slot.0 != key {
            *slot = (key, Arc::default());
        }
        slot.1.clone()
    })
}

/// The master whose layout slide `idx` uses, as `design.variant` and `design.theme` pick it.
fn master_of(doc: &Presentation, idx: usize) -> usize {
    doc.slides.get(idx).and_then(|s| doc.masters.iter().position(|m| m.layout(s.layout).is_some())).unwrap_or(0)
}

/// Shows layout ideas (Craft Suite: with colour variants), the theme's colour variants and
/// presentation themes using background-rendered document copies.
pub(super) fn designer(app: &mut SlideApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let mut pane: PaneState = ui.ctx().data_mut(|d| d.get_temp(state_id())).unwrap_or_default();
    // Craft Suite: say why the pane opened by itself.
    if let Some(why) = pane.opened_for {
        let mut close = false;
        egui::Frame::NONE.fill(t.hover).corner_radius(CornerRadius::same(4)).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Designer opened because {why}."));
                close = ui.small_button(tl!("Dismiss")).clicked();
            });
        });
        if close {
            pane.opened_for = None;
        }
        ui.add_space(6.0);
    }
    Text::new(Word::plain(tl!("Pick a design for this slide. Ideas are generated on your device."))).shade(Shade::Muted).show(ui);
    // Craft Suite: Show me design ideas automatically.
    ui.checkbox(&mut app.ui.design_ideas_auto, tl!("Show me design ideas automatically"));
    let Some(st) = app.session.active() else { return };
    let doc = st.doc.clone();
    let slide = st.selection.slide;
    let master = master_of(&doc, slide);
    let current_colors = doc.masters.get(master).map(|m| m.theme.colors.clone());
    let all_variants = doc.masters.get(master).map(|m| deckcraft_model::theme::theme_variants(&m.theme)).unwrap_or_default();
    let variants: Vec<ColorScheme> =
        all_variants.iter().filter(|v| Some(&v.colors) != current_colors.as_ref().map(|c| &c.colors)).cloned().collect();
    let same = same_set(ui.ctx(), (st.uid, st.revision, slide));
    let source = IdeaThumbs { doc, selection: st.selection.clone(), slide, uid: st.uid, revision: st.revision, master, variants, same };
    let scheme = source.doc.masters.get(master).map(|m| m.scheme()).unwrap_or_else(|| deckcraft_model::Theme::default().colors);
    let thumbs = Thumbnails::in_context(ui.ctx(), "deckcraft.ideas", ThumbnailOptions::new());
    let found = ideas::ideas_for(&source.doc, source.slide);
    if found.is_empty() {
        Text::new(Word::plain(tl!("Add a title with a picture or some text to get layout ideas."))).shade(Shade::Muted).show(ui);
    }
    let mut events = Vec::new();
    let mut hover = None;
    let mut apply: Option<(String, usize)> = None;
    for (id, tip) in &found {
        let slots = ideas::variants_of(id);
        // Craft Suite: a hovered colour chip previews its variant in the thumbnail above it.
        let shown = pane.hover.as_ref().filter(|(h, _)| h == id).map_or(0, |h| h.1);
        let entry = [(format!("layout:{id}:{shown}"), Label::from(Word::plain(tip.clone())))];
        events.extend(grid(ui, Word::plain("Layout ideas"), &format!("layout:{id}"), &entry, &source, &thumbs));
        if slots.len() > 1 {
            ui.add_space(3.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (v, slot) in slots.iter().enumerate() {
                    let c = scheme.get(*slot);
                    let (r, resp) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::click());
                    ui.painter().circle_filled(r.center(), 7.0, Color32::from_rgb(c.r, c.g, c.b));
                    let (width, color) = if resp.hovered() || shown == v { (1.5, t.accent) } else { (1.0, t.border) };
                    ui.painter().circle_stroke(r.center(), 7.5, Stroke::new(width, color));
                    if resp.hovered() {
                        hover = Some((id.to_string(), v));
                    }
                    if resp.on_hover_text(format!("{tip}, accent colour {}", v + 1)).clicked() {
                        apply = Some((id.to_string(), v));
                    }
                }
            });
        }
        ui.add_space(8.0);
    }
    // Craft Suite: whole-presentation previews that would look like the slide as it is are left out.
    let unchanged = source.same.lock().map(|s| s.clone()).unwrap_or_default();
    let colours: Vec<_> = source
        .variants
        .iter()
        .enumerate()
        .map(|(i, v)| (format!("variant:{i}"), Label::from(v.name.clone())))
        .filter(|(key, _)| !unchanged.contains(key))
        .collect();
    let themes: Vec<_> = deckcraft_model::theme::builtin_themes()
        .into_iter()
        .map(|theme| (format!("theme:{}", theme.name), Label::from(theme.name)))
        .filter(|(key, _)| !unchanged.contains(key))
        .collect();
    if colours.is_empty() && themes.is_empty() {
        Text::new(Word::plain(
            "This slide uses its own fixed colours and fonts, so the presentation's colour variants and themes don't change how it looks.",
        ))
        .shade(Shade::Muted)
        .show(ui);
    }
    if !colours.is_empty() {
        Text::new(Word::plain("Colours (whole presentation)")).shade(Shade::Muted).show(ui);
        events.extend(grid(ui, Word::plain("Presentation colours"), "variants", &colours, &source, &thumbs));
    }
    if !themes.is_empty() {
        Text::new(Word::plain(tl!("Themes (whole presentation)"))).shade(Shade::Muted).show(ui);
        events.extend(grid(ui, Word::plain("Presentation themes"), "themes", &themes, &source, &thumbs));
    }
    for event in events {
        if let CollectionEvent::Activate(key) = event {
            if let Some(rest) = key.strip_prefix("layout:") {
                let (id, variant) = rest.rsplit_once(':').and_then(|(id, v)| Some((id, v.parse().ok()?))).unwrap_or((rest, 0));
                apply = Some((id.to_string(), variant));
            } else if let Some(i) = key.strip_prefix("variant:").and_then(|i| i.parse::<usize>().ok()) {
                // Craft Suite: Design › Variants' index of this colour variant.
                if let Some(index) = source.variants.get(i).and_then(|v| all_variants.iter().position(|a| a.colors == v.colors)) {
                    run(app, "design.variant", json!({"index": index}));
                }
            } else if let Some(name) = key.strip_prefix("theme:") {
                run(app, "design.theme", json!({"name": name}));
            }
        }
    }
    if let Some((id, variant)) = apply {
        run(app, "design.applyIdea", json!({"id": id, "variant": variant}));
        pane.opened_for = None;
    }
    if hover != pane.hover {
        ui.ctx().request_repaint();
    }
    pane.hover = hover;
    ui.ctx().data_mut(|d| d.insert_temp(state_id(), pane));
}

/// Craft Suite: what auto-suggest has seen of a slide: its picture count, whether it was seen
/// without both a title and content (so filling it in is news), and whether that was suggested
/// already.
#[derive(Clone, Copy)]
struct Seen {
    pictures: usize,
    was_empty: bool,
    suggested: bool,
}

#[derive(Clone, Default)]
struct AutoState {
    last: (u64, u64, usize),
    slides: HashMap<(u64, u32), Seen>,
}

/// Craft Suite: open the Designer by itself, as PowerPoint does, when a picture lands on the
/// current slide or a new slide gets both a title and content: if "Show me design ideas
/// automatically" is on, no other pane is open, and there are ideas for the slide. Checked once per
/// deck revision.
pub(crate) fn auto_suggest(app: &mut SlideApp, ctx: &egui::Context) {
    let Some(st) = app.session.active() else { return };
    let idx = st.selection.slide;
    let key = (st.uid, st.revision, idx);
    let id = egui::Id::new("craft-suite.design-ideas-auto");
    let mut auto: AutoState = ctx.data_mut(|d| d.get_temp(id)).unwrap_or_default();
    if auto.last == key {
        return;
    }
    let Some(slide) = st.doc.slides.get(idx) else { return };
    let visible = || slide.shapes.iter().filter(|s| !s.hidden && !s.decorative);
    let pictures = visible().filter(|s| matches!(s.kind, ShapeKind::Picture { .. })).count();
    let filled = |title: bool| {
        visible().any(|s| s.ph.as_ref().is_some_and(|p| p.kind.is_title()) == title && s.text.as_ref().is_some_and(|t| !t.text().trim().is_empty()))
    };
    let full = filled(true) && filled(false);
    let editing = st.selection.text.is_some();
    let slot = (st.uid, slide.id.0);
    let mut why = None;
    match auto.slides.get_mut(&slot) {
        // The first look at a slide is the baseline: opening a deck suggests nothing.
        None => {
            auto.slides.insert(slot, Seen { pictures, was_empty: !full, suggested: false });
        }
        Some(seen) => {
            if pictures > seen.pictures {
                why = Some("a picture was added");
            } else if full && seen.was_empty && !seen.suggested && !editing {
                why = Some("the slide has a title and content");
                seen.suggested = true;
            }
            seen.pictures = pictures;
            seen.was_empty |= !full;
        }
    }
    // While text is being typed, look again at every revision until it is done.
    if !editing {
        auto.last = key;
    }
    if let Some(why) = why
        && app.ui.design_ideas_auto
        && app.ui.pane.is_none()
        && !ideas::ideas_for(&st.doc, idx).is_empty()
    {
        app.ui.pane = Some("designer".into());
        let mut pane: PaneState = ctx.data_mut(|d| d.get_temp(state_id())).unwrap_or_default();
        pane.opened_for = Some(why);
        ctx.data_mut(|d| d.insert_temp(state_id(), pane));
    }
    ctx.data_mut(|d| d.insert_temp(id, auto));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::Arc;

    use deckcraft_engine::Session;
    use serde_json::json;

    use super::{IdeaThumbs, auto_suggest, looks_unchanged, master_of, render_opts};
    use crate::{Services, SlideApp};

    /// Run auto-suggest with no pane open; the pane it opened, if any.
    fn opened(app: &mut SlideApp, ctx: &egui::Context) -> Option<String> {
        app.ui.pane = None;
        auto_suggest(app, ctx);
        app.ui.pane.clone()
    }

    fn picture(app: &mut SlideApp) {
        let png = deckcraft_render::Image { width: 4, height: 2, pixels: [255, 0, 0, 255].repeat(8) }.to_png();
        let data = deckcraft_engine::cmd::base64_encode(&png);
        app.session.execute("insert.picture", &json!({"data": data, "name": "red.png", "rect": [500, 150, 300, 150]})).unwrap();
    }

    #[test]
    fn a_new_picture_opens_the_designer_once_and_only_when_wanted() {
        let mut s = Session::with_new();
        {
            let doc = Arc::make_mut(&mut s.doc_mut().unwrap().doc);
            let slide = Arc::make_mut(&mut doc.slides[0]);
            slide.shapes.retain(|x| x.ph.as_ref().is_some_and(|p| p.kind.is_title()));
            slide.shapes[0].text = Some(deckcraft_model::text::TextBody::from_text("Harbour"));
        }
        let mut h = crate::test_harness::harness(s, Services::default());
        let ctx = h.ctx.clone();
        let app = h.state_mut();
        app.ui.design_ideas_auto = true;
        assert_eq!(opened(app, &ctx), None, "the first look at a slide is a baseline");
        picture(app);
        assert_eq!(opened(app, &ctx).as_deref(), Some("designer"));
        assert_eq!(opened(app, &ctx), None, "same revision, no second open");
        // Another pane open: left alone.
        app.ui.pane = Some("format".into());
        picture(app);
        auto_suggest(app, &ctx);
        assert_eq!(app.ui.pane.as_deref(), Some("format"));
        // Turned off: nothing opens.
        app.ui.design_ideas_auto = false;
        picture(app);
        assert_eq!(opened(app, &ctx), None);
    }

    /// The whole-presentation previews of the current slide that look exactly like it.
    fn unchanged_previews(s: &mut Session) -> Vec<String> {
        let st = s.doc_mut().unwrap();
        let doc = st.doc.clone();
        let slide = st.selection.slide;
        let master = master_of(&doc, slide);
        let current = doc.masters[master].theme.colors.clone();
        let variants: Vec<_> =
            deckcraft_model::theme::theme_variants(&doc.masters[master].theme).into_iter().filter(|v| v.colors != current.colors).collect();
        let source = IdeaThumbs {
            doc: doc.clone(),
            selection: st.selection.clone(),
            slide,
            uid: st.uid,
            revision: st.revision,
            master,
            variants: variants.clone(),
            same: Arc::default(),
        };
        let opts = render_opts(&doc, 96);
        let keys = (0..variants.len())
            .map(|i| format!("variant:{i}"))
            .chain(deckcraft_model::theme::builtin_themes().into_iter().map(|th| format!("theme:{}", th.name)));
        keys.filter(|key| looks_unchanged(&source, key, &opts)).collect()
    }

    #[test]
    fn previews_that_change_nothing_are_left_out() {
        // A shape in the theme's accent colour: every variant recolours it.
        let mut s = Session::with_new();
        s.execute("shape.insert", &json!({"preset": "rect", "rect": [100, 100, 300, 100]})).unwrap();
        let same = unchanged_previews(&mut s);
        assert!(!same.iter().any(|n| n.starts_with("variant:")), "{same:?}");
        // A slide in its own fixed colours, with nothing from the master: every variant and
        // theme looks the same, so none is offered.
        {
            let doc = Arc::make_mut(&mut s.doc_mut().unwrap().doc);
            Arc::make_mut(&mut doc.slides[0]).shapes.clear();
        }
        s.execute("design.background", &json!({"color": "#FFFFFF"})).unwrap();
        s.execute("design.hideBackgroundGraphics", &json!({"hide": true})).unwrap();
        let same = unchanged_previews(&mut s);
        let themes = deckcraft_model::theme::builtin_themes().len();
        assert_eq!(same.iter().filter(|n| n.starts_with("theme:")).count(), themes, "{same:?}");
        assert_eq!(same.iter().filter(|n| n.starts_with("variant:")).count(), 3, "{same:?}");
    }

    #[test]
    fn the_preference_defaults_on_and_round_trips() {
        let ui = crate::state::UiState::default();
        assert!(ui.design_ideas_auto);
        let mut v = serde_json::to_value(&ui).unwrap();
        v["designIdeasAuto"] = json!(false);
        let back: crate::state::UiState = serde_json::from_value(v.clone()).unwrap();
        assert!(!back.design_ideas_auto);
        v.as_object_mut().unwrap().remove("designIdeasAuto");
        let old: crate::state::UiState = serde_json::from_value(v).unwrap();
        assert!(old.design_ideas_auto, "older settings files turn it on");
    }
}
