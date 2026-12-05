//! The Ask AI panel at the window's right edge, and its button in the tab bar.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Color32, CornerRadius, RichText, Sense, Stroke, Ui, vec2};

use super::context::{self, Gathered};
use super::stats::{self, Summary};
use super::{GENERAL, Msg, Role, active_chat, markdown, router};
use crate::app::{Content, SuiteApp};
use crate::kind::Kind;
use crate::tabbar::palette;

/// Conversation turns sent with a question (the newest ones).
const HISTORY: usize = 12;
const MAX_FILE: u64 = 50 * 1024 * 1024;

fn suite_visuals(app: &SuiteApp, ctx: &egui::Context) -> egui::Visuals {
    if crate::tabbar::is_dark(app, ctx) { egui::Visuals::dark() } else { egui::Visuals::light() }
}

/// The Ask AI button in the tab bar (`size`: its slot). Shown while Ask AI is on.
pub fn bar_button(app: &mut SuiteApp, ui: &mut Ui, size: egui::Vec2) {
    if !app.ai.config.enabled {
        return;
    }
    let (_, mut slot) = ui.allocate_space(size);
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        // Read aloud: the selection, with the Piper voice (Ctrl+Shift+U); Stop while it reads.
        let (read, rest) = slot.split_left_right_at_x(slot.left() + 32.0);
        slot = rest;
        let r = egui::Rect::from_center_size(read.center(), vec2(28.0, 28.0_f32.min(read.height() - 4.0)));
        let resp = ui.interact(r, ui.id().with("craft_suite_read_aloud"), Sense::click());
        let v = ui.visuals();
        let speaking = app.ai.reader.speaking();
        let fill = if speaking {
            v.selection.bg_fill.gamma_multiply(0.35)
        } else if resp.hovered() {
            v.widgets.hovered.weak_bg_fill
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(r, CornerRadius::same(8), fill);
        if speaking {
            ui.painter().rect_filled(egui::Rect::from_center_size(r.center(), vec2(9.0, 9.0)), CornerRadius::same(2), v.text_color());
        } else {
            speaker(ui.painter(), r.center(), v.text_color());
        }
        let tip = if speaking { "Stop reading (Ctrl+Shift+U)" } else { "Read the selection aloud (Ctrl+Shift+U)" };
        if resp.on_hover_text(tip).clicked() {
            toggle_read(app, ui.ctx());
        }
    }
    let rect = egui::Rect::from_center_size(slot.center(), vec2(slot.width() - 6.0, 28.0_f32.min(slot.height() - 4.0)));
    let resp = ui.interact(rect, ui.id().with("craft_suite_ask_ai"), Sense::click());
    let v = ui.visuals();
    let open = app.ai.open;
    let accent = v.selection.bg_fill;
    let fill = if open { accent.gamma_multiply(0.35) } else if resp.hovered() { v.widgets.hovered.weak_bg_fill } else { Color32::TRANSPARENT };
    ui.painter().rect(rect, CornerRadius::same(8), fill, Stroke::new(1.0, if open { accent } else { v.widgets.noninteractive.bg_stroke.color }), egui::StrokeKind::Inside);
    sparkle(ui.painter(), egui::pos2(rect.left() + 14.0, rect.center().y), accent);
    ui.painter().text(egui::pos2(rect.left() + 25.0, rect.center().y), egui::Align2::LEFT_CENTER, "Ask AI", egui::FontId::proportional(13.0), v.text_color());
    if resp.on_hover_text("Ask AI about this tab (F1)").clicked() {
        app.ai.open = !app.ai.open;
    }
}

/// A four-pointed sparkle, drawn (fonts may lack the glyph).
fn sparkle(p: &egui::Painter, c: egui::Pos2, color: Color32) {
    let (r, w) = (6.0, 1.8);
    let pts = vec![
        egui::pos2(c.x, c.y - r),
        egui::pos2(c.x + w, c.y - w),
        egui::pos2(c.x + r, c.y),
        egui::pos2(c.x + w, c.y + w),
        egui::pos2(c.x, c.y + r),
        egui::pos2(c.x - w, c.y + w),
        egui::pos2(c.x - r, c.y),
        egui::pos2(c.x - w, c.y - w),
    ];
    p.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// A speaker with two sound waves, drawn (fonts may lack the glyph).
fn speaker(p: &egui::Painter, c: egui::Pos2, color: Color32) {
    let x = c.x - 4.0;
    let body = vec![
        egui::pos2(x - 4.0, c.y - 2.5),
        egui::pos2(x - 1.0, c.y - 2.5),
        egui::pos2(x + 3.0, c.y - 6.0),
        egui::pos2(x + 3.0, c.y + 6.0),
        egui::pos2(x - 1.0, c.y + 2.5),
        egui::pos2(x - 4.0, c.y + 2.5),
    ];
    p.add(egui::Shape::convex_polygon(body, color, Stroke::NONE));
    for (r, a) in [(4.5_f32, 0.9_f32), (8.0, 0.8)] {
        let pts: Vec<egui::Pos2> = (0..=10).map(|i| egui::pos2(x + 3.0 + r * (-a + 2.0 * a * i as f32 / 10.0).cos(), c.y + r * (-a + 2.0 * a * i as f32 / 10.0).sin())).collect();
        p.add(egui::Shape::line(pts, Stroke::new(1.4, color)));
    }
}

/// A frameless button with a drawn icon before its label.
fn icon_button(ui: &mut egui::Ui, label: &str, strong: bool, icon: fn(&egui::Painter, egui::Pos2, Color32), color: Color32) -> egui::Response {
    // Room for the icon: spaces before the label, the icon painted over them.
    let text = RichText::new(format!("     {label}"));
    let resp = ui.add(egui::Button::new(if strong { text.strong() } else { text }).frame(false).min_size(egui::vec2(0.0, 26.0)));
    icon(ui.painter(), egui::pos2(resp.rect.left() + 13.0, resp.rect.center().y), color);
    resp
}

/// The width the bar button takes.
/// Ask AI (84) and, on Linux, the Read aloud button beside it (32).
pub const BUTTON_W: f32 = if cfg!(all(unix, not(target_os = "macos"))) { 116.0 } else { 84.0 };

fn suggestions(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Word => &["Summarise this document", "Suggest a clearer title", "Improve the selected text", "Make an outline with headings"],
        Kind::Deck => &["Summarise this presentation", "Suggest a slide outline for this topic", "Write speaker notes for the current slide", "Add a closing slide with key takeaways"],
        Kind::Grid => &["Analyse this sheet", "Explain what this sheet shows", "Suggest a chart for this data", "Add a total row"],
        Kind::Mark => &["Summarise this document", "Improve the selected text", "Make an outline with headings", "Add a table of contents at the end"],
        _ => &["What can you help me with?", "Attach a CSV file to analyse"],
    }
}

pub fn panel(app: &mut SuiteApp, ui: &mut Ui, frame: &eframe::Frame) {
    #[cfg(not(feature = "markd"))]
    let _ = frame;
    if !app.ai.config.enabled || !app.ai.open {
        return;
    }
    let ctx = ui.ctx().clone();
    let visuals = suite_visuals(app, &ctx);
    let pal = palette(visuals.dark_mode);
    let (chat_id, kind) = active_chat(app);
    let title = app.tab(app.active).map(|t| t.title()).unwrap_or_default();
    let width = app.ai.config.panel_width;
    let resp = egui::Panel::right("craft_suite_ai")
        .resizable(true)
        .default_size(width)
        .size_range(300.0..=900.0)
        .frame(egui::Frame::NONE.fill(pal.page).stroke(Stroke::new(1.0, pal.border)).inner_margin(egui::Margin { left: 14, right: 12, top: 10, bottom: 10 }))
        .show(ui, |ui| {
            *ui.visuals_mut() = visuals.clone();
            ui.style_mut().override_font_id = None;
            #[cfg(feature = "markd")]
            if app.ai.config.web {
                web_body(app, ui, frame, chat_id, &title);
                return;
            }
            body(app, ui, chat_id, kind, &title, &pal);
        });
    let w = resp.response.rect.width();
    if (w - app.ai.config.panel_width).abs() > 4.0 && !ctx.input(|i| i.pointer.any_down()) {
        app.ai.config.panel_width = w.clamp(300.0, 900.0);
    }
}

/// Shift+F1: the selected text goes to Ask AI, quoted with the tab's name: into the chat box on
/// Chat, or into the site's prompt box on Web. Nothing is sent; the panel opens to show it.
pub fn send_selection(app: &mut SuiteApp, ctx: &egui::Context) {
    send_selection_with(app, ctx, None);
}

/// The selection, quoted, to Ask AI: with `task` ("Explain this.") it is asked at once in Chat,
/// or put with the task into the Web site's prompt box; without, it waits for your question.
fn send_selection_with(app: &mut SuiteApp, ctx: &egui::Context, task: Option<&str>) {
    let (chat_id, kind) = active_chat(app);
    let title = app.tab(app.active).map(|t| t.title()).unwrap_or_default();
    let text = match app.tabs.iter_mut().find(|t| t.id == chat_id).map(|t| &mut t.content) {
        Some(Content::Doc(doc)) => context::selected_text(doc),
        _ => String::new(),
    };
    if text.trim().is_empty() {
        app.message(ctx, "Select some text first, then press Shift+F1.");
        return;
    }
    app.ai.open = true;
    let quoted = format!("From \"{title}\":\n\n\"{}\"\n\n", text.trim());
    let prompt = match task {
        Some(t) => format!("{t}\n\n{quoted}"),
        None => quoted,
    };
    #[cfg(feature = "markd")]
    if app.ai.config.web {
        app.ai.web.insert(ctx, &prompt);
        let then = if task.is_some() { "Press Send there." } else { "Add your question, then press Send there." };
        app.message(ctx, format!("Added to the site's prompt box (and copied). {then}"));
        return;
    }
    if task.is_some() {
        ask(app, ctx, chat_id, kind, prompt);
        return;
    }
    let chat = app.ai.chat(chat_id, kind);
    if !chat.input.trim().is_empty() {
        chat.input.push_str("\n\n");
    }
    chat.input.push_str(&prompt);
    app.message(ctx, "Added to the Ask AI box. Add your question, then press Send.");
}

/// The Ask AI items under the right-click menu: (label, task; `None` asks your own question).
const FLOAT_TASKS: &[(&str, Option<&str>)] = &[
    ("Ask AI", None),
    ("Explain", Some("Explain this in simple words.")),
    ("Summarize", Some("Summarize this in a few sentences.")),
    ("Improve", Some("Improve the writing of this, keeping its meaning. Give only the improved text.")),
    ("Translate", Some("Translate this into English (or, if it is English, into Turkish). Give only the translation.")),
];

/// The Ask AI items under a tab's right-click menu: when you right-click a selection, they show
/// joined to the bottom of the app's own context menu (Settings › Ask AI › Right-click menu), and
/// go away with it.
pub fn float_bar(app: &mut SuiteApp, ctx: &egui::Context) {
    // The suite's own Word menu has these rows built in: it leaves its pick here.
    let rows = app.ai.config.enabled && app.ai.config.float_bar;
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(crate::ctxmenu::AI_ROWS), rows));
    if let Some(i) = ctx.data_mut(|d| d.remove_temp::<usize>(egui::Id::new(crate::ctxmenu::AI_ASK))) {
        if i == crate::ctxmenu::READ_TOGGLE {
            #[cfg(all(unix, not(target_os = "macos")))]
            toggle_read(app, ctx);
        } else if i == crate::ctxmenu::READ {
            #[cfg(all(unix, not(target_os = "macos")))]
            read_selection(app, ctx);
        } else if let Some((_, task)) = FLOAT_TASKS.get(i) {
            send_selection_with(app, ctx, *task);
        }
    }
    let word = matches!(app.tabs.iter().find(|t| t.id == app.active).map(|t| &t.content), Some(Content::Doc(crate::hosts::Doc::Word(_))));
    if word || !app.ai.config.enabled || !app.ai.config.float_bar || app.presenting() {
        app.ai.float = None;
        return;
    }
    let (right, at) = ctx.input(|i| (i.pointer.secondary_released(), i.pointer.interact_pos()));
    if app.ai.float.as_ref().is_some_and(|f| f.tab != app.active) {
        app.ai.float = None;
    }
    // A right-click on a selection: the app opens its menu in this pass; look for it on the next.
    if right && let Some(p) = at {
        let has = match app.tabs.iter_mut().find(|t| t.id == app.active).map(|t| &mut t.content) {
            Some(Content::Doc(doc)) => !context::selected_text(doc).trim().is_empty(),
            _ => false,
        };
        app.ai.float = has.then(|| super::Float { at: p, tab: app.active, rect: None, menu: None, wait: 8 });
        ctx.request_repaint();
    }
    let Some(f) = &mut app.ai.float else { return };
    let ours = egui::Id::new("craft_suite_ai_float");
    // The menu: the window just opened under the pointer.
    if f.menu.is_none() {
        // The window whose corner is nearest the click (a menu opens there; the app's mini
        // toolbar, also new, sits above it).
        let at = f.at;
        let layer = ctx.memory(|m| {
            m.areas()
                .visible_layer_ids()
                .into_iter()
                .filter(|l| l.id != ours && l.order == egui::Order::Foreground)
                .filter_map(|l| m.area_rect(l.id).map(|r| (l, r)))
                .filter(|(_, r)| r.min.y >= at.y - 40.0 && r.expand(4.0).contains(at + egui::vec2(4.0, 4.0)) || r.min.distance(at) < 24.0)
                .min_by(|a, b| a.1.min.distance(at).total_cmp(&b.1.min.distance(at)))
                .map(|(l, _)| l)
        });
        match layer {
            Some(l) => f.menu = Some(l),
            None if f.wait > 0 => {
                f.wait -= 1;
                ctx.request_repaint();
                return;
            }
            None => {
                app.ai.float = None;
                return;
            }
        }
    }
    let Some(layer) = f.menu else { return };
    let menu = ctx.memory(|m| m.areas().is_visible(&layer).then(|| m.area_rect(layer.id)).flatten());
    // A press on our items may close the app's menu before the click ends: stay until it does.
    let held = ctx.input(|i| (i.pointer.any_down() || i.pointer.any_released()) && i.pointer.interact_pos().zip(f.rect).is_some_and(|(p, r)| r.contains(p)));
    let (pos, pivot, width, joined) = match (menu, f.rect) {
        (Some(menu), _) => {
            // Under the menu, as wide as it; above it when the screen ends below.
            // Under the menu; beside it, level with its foot, when the screen ends below (above,
            // the app's mini toolbar may sit).
            let h = f.rect.map_or(210.0, |r| r.height());
            let below = menu.bottom() + h + 4.0 < ctx.content_rect().bottom();
            // Joined: over the menu's bottom padding and rounded corners, so the two read as one menu.
            let (pos, pivot) = if below { (menu.left_bottom() - egui::vec2(0.0, JOIN), egui::Align2::LEFT_TOP) } else { (menu.right_bottom() + egui::vec2(2.0, 0.0), egui::Align2::LEFT_BOTTOM) };
            (pos, pivot, menu.width(), below)
        }
        (None, Some(r)) if held => (r.min, egui::Align2::LEFT_TOP, r.width(), false),
        _ => {
            app.ai.float = None;
            return;
        }
    };
    let mut picked = None;
    let mut read = false;
    // Above the app's menu (both are Foreground windows), so the join hides its bottom edge.
    let area = egui::Area::new(ours).order(egui::Order::Tooltip).fixed_pos(pos).pivot(pivot).constrain(true).show(ctx, |ui| {
        let style = ui.style().clone();
        let mut frame = egui::Frame::menu(&style);
        let r = frame.corner_radius;
        if joined {
            // Square top corners and no shadow above: it continues the menu.
            frame.corner_radius = CornerRadius { nw: 0, ne: 0, sw: r.sw, se: r.se };
            frame.shadow.offset[1] = frame.shadow.offset[1].max(frame.shadow.blur as i8 / 2);
        }
        let inner = width - f32::from(frame.inner_margin.leftf() as i8) - frame.inner_margin.rightf() - 2.0 * frame.stroke.width;
        frame.show(ui, |ui| {
            ui.set_width(inner);
            ui.spacing_mut().item_spacing.y = 0.0;
            if joined {
                // Cover the menu's bottom border, then the divider the picture has.
                let top = ui.max_rect().top() - frame.inner_margin.topf();
                let x = ui.max_rect().x_range().expand(frame.inner_margin.leftf() - frame.stroke.width);
                ui.painter().rect_filled(egui::Rect::from_x_y_ranges(x, top - JOIN..=top + 1.0), 0.0, frame.fill);
            }
            ui.add_space(2.0);
            let line = ui.visuals().widgets.noninteractive.bg_stroke;
            let (sep, _) = ui.allocate_exact_size(egui::vec2(inner, 7.0), Sense::hover());
            ui.painter().hline(sep.x_range().shrink(6.0), sep.center().y, line);
            for (i, (label, task)) in FLOAT_TASKS.iter().enumerate() {
                let resp = menu_item(ui, label, ICONS[i], i == 0);
                if resp.clicked() {
                    picked = Some(*task);
                }
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            if menu_item(ui, "Read aloud    Ctrl+Shift+U", speaker_color, false).on_hover_text("Read the selection with your Piper voice (as in Inkwell PDF)").clicked() {
                read = true;
            }
            ui.add_space(2.0);
        });
    });
    // Keep the menu's popup open while the pointer works in ours.
    ctx.move_to_top(area.response.layer_id);
    if let Some(f) = &mut app.ai.float {
        f.rect = Some(area.response.rect);
    }
    if picked.is_some() || read {
        app.ai.float = None;
        // The app's menu closes by itself: the click was outside it.
    }
    if let Some(task) = picked {
        send_selection_with(app, ctx, task);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    if read {
        read_selection(app, ctx);
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    let _ = read;
}

/// How far the items overlap the app's menu when joined under it (its bottom padding and corners).
const JOIN: f32 = 5.0;

/// The items' coloured icons, in FLOAT_TASKS order.
const ICONS: [fn(&egui::Painter, egui::Pos2); 5] = [sparkle_color, explain_icon, summary_icon, pencil_icon, translate_icon];

const PURPLE: Color32 = Color32::from_rgb(124, 77, 255);
const BLUE: Color32 = Color32::from_rgb(25, 118, 230);

fn sparkle_color(p: &egui::Painter, c: egui::Pos2) {
    sparkle(p, c, PURPLE);
    sparkle(p, c + egui::vec2(6.5, -6.0), BLUE.gamma_multiply(0.9));
}

fn speaker_color(p: &egui::Painter, c: egui::Pos2) {
    speaker(p, c, PURPLE);
}

/// A speech bubble with two dots.
fn explain_icon(p: &egui::Painter, c: egui::Pos2) {
    let s = Stroke::new(1.5, PURPLE);
    p.circle_stroke(c, 7.0, s);
    p.line_segment([c + egui::vec2(-4.0, 5.5), c + egui::vec2(-7.0, 8.5)], s);
    for dx in [-3.0, 0.0, 3.0] {
        p.circle_filled(c + egui::vec2(dx, 0.0), 1.1, Color32::from_rgb(0, 150, 160));
    }
}

/// Two pages with lines.
fn summary_icon(p: &egui::Painter, c: egui::Pos2) {
    let plum = Color32::from_rgb(142, 36, 120);
    let s = Stroke::new(1.4, plum);
    p.rect_stroke(egui::Rect::from_center_size(c + egui::vec2(-2.5, -2.0), egui::vec2(10.0, 12.0)), 1.5, s, egui::StrokeKind::Middle);
    let front = egui::Rect::from_center_size(c + egui::vec2(2.5, 2.5), egui::vec2(10.0, 12.0));
    p.rect(front, 1.5, p.ctx().global_style().visuals.window_fill, s, egui::StrokeKind::Middle);
    for dy in [-2.5, 0.5, 3.5] {
        p.hline(front.x_range().shrink(2.5), front.center().y + dy, Stroke::new(1.2, plum));
    }
}

/// An orange pencil.
fn pencil_icon(p: &egui::Painter, c: egui::Pos2) {
    let d = egui::vec2(0.707, -0.707);
    let n = egui::vec2(0.707, 0.707);
    let a = c - d * 7.0;
    let b = c + d * 6.0;
    let body = vec![a + d * 3.0 + n * 2.6, b + n * 2.6, b - n * 2.6, a + d * 3.0 - n * 2.6];
    p.add(egui::Shape::convex_polygon(body, Color32::from_rgb(245, 150, 30), Stroke::NONE));
    p.add(egui::Shape::convex_polygon(vec![a, a + d * 3.0 + n * 2.6, a + d * 3.0 - n * 2.6], Color32::from_rgb(90, 60, 40), Stroke::NONE));
    p.line_segment([b + n * 2.6, b - n * 2.6], Stroke::new(2.0, Color32::from_rgb(230, 90, 90)));
}

/// A big blue A and a small dark a: one language into another.
fn translate_icon(p: &egui::Painter, c: egui::Pos2) {
    p.text(c + egui::vec2(-3.0, -2.0), egui::Align2::CENTER_CENTER, "A", egui::FontId::proportional(14.0), BLUE);
    p.text(c + egui::vec2(4.5, 4.0), egui::Align2::CENTER_CENTER, "a", egui::FontId::proportional(11.0), p.ctx().global_style().visuals.text_color());
}

/// A row like the context menu's own: full width, the icon in the icon column, a hover fill.
/// `lead`: the first row, tinted and with a › (it opens Ask AI with the selection).
fn menu_item(ui: &mut egui::Ui, label: &str, icon: fn(&egui::Painter, egui::Pos2), lead: bool) -> egui::Response {
    let (text, keys) = label.split_once("    ").map_or((label, ""), |(t, k)| (t, k.trim()));
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), Sense::click());
    let v = ui.visuals();
    let tint = PURPLE.gamma_multiply(if resp.hovered() { 0.22 } else { 0.12 });
    if lead {
        ui.painter().rect_filled(rect.shrink2(egui::vec2(2.0, 1.0)), CornerRadius::same(6), tint);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect.shrink2(egui::vec2(2.0, 1.0)), CornerRadius::same(6), v.widgets.hovered.weak_bg_fill);
    }
    icon(ui.painter(), egui::pos2(rect.left() + 16.0, rect.center().y));
    let font = egui::TextStyle::Button.resolve(ui.style());
    let label = if lead { egui::RichText::new(text).strong().text().to_string() } else { text.to_string() };
    ui.painter().text(egui::pos2(rect.left() + 36.0, rect.center().y), egui::Align2::LEFT_CENTER, label, font.clone(), v.text_color());
    if lead {
        let x = rect.right() - 14.0;
        let s = Stroke::new(1.5, v.text_color());
        ui.painter().line_segment([egui::pos2(x - 2.5, rect.center().y - 4.5), egui::pos2(x + 2.0, rect.center().y)], s);
        ui.painter().line_segment([egui::pos2(x + 2.0, rect.center().y), egui::pos2(x - 2.5, rect.center().y + 4.5)], s);
    } else if !keys.is_empty() {
        ui.painter().text(egui::pos2(rect.right() - 10.0, rect.center().y), egui::Align2::RIGHT_CENTER, keys, font, v.weak_text_color());
    }
    resp
}

/// Read aloud on or off: reads the selection, or stops reading (the button, Ctrl+Shift+U).
#[cfg(all(unix, not(target_os = "macos")))]
pub fn toggle_read(app: &mut SuiteApp, ctx: &egui::Context) {
    if app.ai.reader.speaking() {
        app.ai.reader.stop();
    } else {
        read_selection(app, ctx);
    }
}

/// Reads the active tab's selection aloud.
#[cfg(all(unix, not(target_os = "macos")))]
fn read_selection(app: &mut SuiteApp, ctx: &egui::Context) {
    let (chat_id, _) = active_chat(app);
    let text = match app.tabs.iter_mut().find(|t| t.id == chat_id).map(|t| &mut t.content) {
        Some(Content::Doc(doc)) => context::selected_text(doc),
        _ => String::new(),
    };
    if text.trim().is_empty() {
        app.message(ctx, "Select some text first, then Read aloud (Ctrl+Shift+U).");
        return;
    }
    let c = ctx.clone();
    let voice = app.ai.config.read_voice.clone();
    if let Err(e) = app.ai.reader.speak(&text, &voice, move || c.request_repaint()) {
        app.message(ctx, e);
    }
}

/// While reading aloud: a small pill at the bottom with Stop (Esc stops too).
#[cfg(all(unix, not(target_os = "macos")))]
pub fn reading_pill(app: &mut SuiteApp, ctx: &egui::Context) {
    if !app.ai.reader.speaking() {
        return;
    }
    let mut stop = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::new("craft_suite_read_pill"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -48.0))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).corner_radius(egui::CornerRadius::same(16)).inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                    speaker(ui.painter(), r.center(), ui.visuals().text_color());
                    ui.label("Reading aloud…");
                    if ui.button("Stop").clicked() {
                        stop = true;
                    }
                });
            });
        });
    let _ = screen;
    if stop {
        app.ai.reader.stop();
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(250));
}

/// Chat (your keys) or Web (an AI website with your own sign-in).
fn mode_switch(app: &mut SuiteApp, ui: &mut Ui) {
    #[cfg(feature = "markd")]
    {
        ui.add_space(6.0);
        ui.selectable_value(&mut app.ai.config.web, false, "Chat").on_hover_text("Answers through your AI keys (Settings › Ask AI), and can change the document");
        ui.selectable_value(&mut app.ai.config.web, true, "Web").on_hover_text("Gemini, ChatGPT, Claude… with your own sign-in; no key needed");
    }
    #[cfg(not(feature = "markd"))]
    let _ = (app, ui);
}

/// The Web tab: the AI website, with buttons that put this tab's text into its prompt box.
#[cfg(feature = "markd")]
fn web_body(app: &mut SuiteApp, ui: &mut Ui, frame: &eframe::Frame, chat_id: u64, title: &str) {
    use super::web;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Ask AI").size(17.0).strong());
        mode_switch(app, ui);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(egui::Button::new(RichText::new("×").size(16.0)).frame(false)).on_hover_text("Close the panel").clicked() {
                app.ai.open = false;
            }
            if ui.button("New chat").on_hover_text("Back to the site's start page").clicked() {
                let site = app.ai.config.web_site.clone();
                app.ai.web.home(&site);
            }
        });
    });
    let mut send: Option<bool> = None; // Some(true): the selection
    let mut site = app.ai.config.web_site.clone();
    if !web::SITES.iter().any(|(n, _)| *n == site) {
        site = web::SITES[0].0.to_string();
    }
    let has_doc = chat_id != GENERAL;
    ui.horizontal_wrapped(|ui| {
        egui::ComboBox::from_id_salt("craft_suite_ai_site").selected_text(site.as_str()).show_ui(ui, |ui| {
            for (name, _) in web::SITES {
                ui.selectable_value(&mut site, name.to_string(), *name);
            }
        });
        let hint = "Puts it into the site's prompt box (and on the clipboard). Nothing is sent until you press Send on the site.";
        if ui.add_enabled(has_doc, egui::Button::new("Send document")).on_hover_text(format!("This tab's text, headings and data. {hint}")).clicked() {
            send = Some(false);
        }
        if ui.add_enabled(has_doc, egui::Button::new("Send selection")).on_hover_text(format!("The selected text or cells. {hint}")).clicked() {
            send = Some(true);
        }
        if ui.button("Open in browser").on_hover_text("Open the site in your web browser, e.g. to sign in").clicked() {
            crate::system::open(web::site_url(&site));
        }
    });
    app.ai.config.web_site = site.clone();
    if let Some(selection) = send {
        let text = match app.tabs.iter_mut().find(|t| t.id == chat_id).map(|t| &mut t.content) {
            Some(Content::Doc(doc)) if selection => context::selected_text(doc),
            Some(Content::Doc(doc)) => context::gather(doc, title, false).prompt,
            _ => String::new(),
        };
        let ctx = ui.ctx().clone();
        if text.trim().is_empty() {
            app.message(&ctx, if selection { "Select some text first." } else { "This tab has no text to send." });
        } else {
            let text = if selection { format!("From \"{title}\":\n\n\"{}\"\n\n", text.trim()) } else { format!("{}\n\n", text.trim()) };
            app.ai.web.insert(&ctx, &text);
            app.message(&ctx, "Added to the site's prompt box (and copied). Edit it, then press Send there.");
        }
    }
    ui.add_space(6.0);
    if let Some(e) = &app.ai.web.error {
        ui.label(RichText::new(format!("The Web tab can't open here: {e}")).weak());
        return;
    }
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    app.ai.web.place(ui, frame, rect, &site);
}

fn body(app: &mut SuiteApp, ui: &mut Ui, chat_id: u64, kind: Kind, title: &str, pal: &crate::tabbar::Palette) {
    // ---- header
    ui.horizontal(|ui| {
        ui.label(RichText::new("Ask AI").size(17.0).strong());
        mode_switch(app, ui);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(egui::Button::new(RichText::new("×").size(16.0)).frame(false)).on_hover_text("Close the panel").clicked() {
                app.ai.open = false;
            }
            let chat = app.ai.chat(chat_id, kind);
            if ui.add_enabled(!chat.msgs.is_empty() || chat.data.is_some(), egui::Button::new("New chat")).clicked() {
                if let Some(p) = chat.pending.take() {
                    p.store(true, Ordering::Relaxed);
                }
                chat.msgs.clear();
                chat.data = None;
            }
        });
    });
    let about = if chat_id == GENERAL { "General: no document".to_string() } else { format!("{}: {title}", kind.noun()) };
    let chat = app.ai.chat(chat_id, kind);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(about).size(12.5).weak());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.checkbox(&mut chat.private, RichText::new("Private").size(12.5)).on_hover_text(
                "On: the AI sees your question, headings or slide titles, the selected text and statistics the app computes. \
                 Full text, speaker notes and data rows stay out.\nOff: they're sent too (up to a size limit).",
            );
        });
    });
    ui.add_space(4.0);
    ui.separator();

    let ready = !app.ai.usable().is_empty();
    let loading = matches!(app.ai.keys.state, super::keys::State::Loading);

    // ---- the input, at the bottom
    let mut send: Option<String> = None;
    let mut analyse = false;
    let mut attach = false;
    egui::Panel::bottom("craft_suite_ai_input").frame(egui::Frame::NONE.inner_margin(egui::Margin { left: 0, right: 0, top: 8, bottom: 0 })).show(ui, |ui| {
        let chat = app.ai.chat(chat_id, kind);
        if let Some((name, _)) = &chat.data {
            let mut remove = false;
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Data: {name} (statistics only)")).size(12.5));
                if ui.small_button("Remove").clicked() {
                    remove = true;
                }
            });
            if remove {
                chat.data = None;
            }
        }
        let id = egui::Id::new(("craft_suite_ai_input", chat_id));
        let busy = chat.pending.is_some();
        // Enter sends; Shift+Enter starts a new line.
        if ui.memory(|m| m.has_focus(id)) && !busy && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) && !chat.input.trim().is_empty() {
            send = Some(std::mem::take(&mut chat.input));
        }
        ui.add(
            egui::TextEdit::multiline(&mut chat.input)
                .id(id)
                .desired_rows(3)
                .desired_width(f32::INFINITY)
                .hint_text(if ready { "Ask about this tab… (Enter sends, Shift+Enter: new line)" } else { "Add an AI channel in Settings › Ask AI first" }),
        );
        ui.horizontal(|ui| {
            if ui.button("Attach CSV…").on_hover_text("Statistics of a CSV or TSV file, computed here; only the numbers go to the AI").clicked() {
                attach = true;
            }
            if kind == Kind::Grid && ui.button("Analyse sheet").on_hover_text("Statistics of the active sheet, computed here").clicked() {
                analyse = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if busy {
                    if ui.button("Stop").clicked()
                        && let Some(p) = chat.pending.take()
                    {
                        p.store(true, Ordering::Relaxed);
                        chat.msgs.push(Msg::new(Role::Note, "Stopped."));
                    }
                    ui.spinner();
                } else if ui.add_enabled(!chat.input.trim().is_empty(), egui::Button::new(RichText::new("Send").strong())).clicked() {
                    send = Some(std::mem::take(&mut chat.input));
                }
            });
        });
    });

    // ---- the conversation
    let mut suggestion: Option<&'static str> = None;
    let mut open_settings = false;
    let mut apply: Option<usize> = None;
    let mut dismiss: Option<usize> = None;
    egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
        let chat = app.ai.chats.get_mut(&chat_id).expect("chat");
        let scroll_to_end = std::mem::take(&mut chat.scroll);
        egui::ScrollArea::vertical().id_salt(("craft_suite_ai_msgs", chat_id)).auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
            ui.add_space(6.0);
            if !ready {
                egui::Frame::NONE.fill(pal.card).stroke(Stroke::new(1.0, pal.border)).corner_radius(10).inner_margin(12).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if loading {
                        ui.label("Reading your keys…");
                    } else {
                        ui.label(RichText::new("No AI channel yet").strong());
                        ui.label("Add a channel with your own free key from OpenRouter, Google Gemini, Groq or Mistral. Keys stay on this computer.");
                        if ui.button("Open Settings › Ask AI").clicked() {
                            open_settings = true;
                        }
                    }
                });
                ui.add_space(8.0);
            }
            if chat.msgs.is_empty() {
                ui.label(RichText::new("Try:").weak());
                for s in suggestions(kind) {
                    if ui.add(egui::Button::new(RichText::new(*s).size(13.0)).corner_radius(14)).clicked() {
                        suggestion = Some(s);
                    }
                }
            }
            for (i, m) in chat.msgs.iter().enumerate() {
                message(ui, pal, m, i, &mut apply, &mut dismiss);
                ui.add_space(8.0);
            }
            if chat.pending.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Thinking…").weak());
                });
            }
            if scroll_to_end {
                ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
            }
        });
    });

    if open_settings {
        app.actions.push(crate::app::Action::Settings);
    }
    if let Some(s) = suggestion {
        match s {
            "Analyse this sheet" => analyse = true,
            "Attach a CSV file to analyse" => attach = true,
            _ => send = Some(s.to_string()),
        }
    }
    if attach {
        attach_file(app.ai.chat(chat_id, kind));
    }
    if analyse {
        analyse_sheet(app, chat_id, kind);
    }
    if let Some(i) = dismiss
        && let Some(m) = app.ai.chats.get_mut(&chat_id).and_then(|c| c.msgs.get_mut(i))
    {
        m.applied = Some(Err("Dismissed.".into()));
    }
    if let Some(i) = apply {
        apply_steps(app, chat_id, i);
    }
    if let Some(q) = send {
        ask(app, ui.ctx(), chat_id, kind, q);
    }
}

fn message(ui: &mut Ui, pal: &crate::tabbar::Palette, m: &Msg, i: usize, apply: &mut Option<usize>, dismiss: &mut Option<usize>) {
    let v = ui.visuals().clone();
    match m.role {
        Role::User => {
            ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                egui::Frame::NONE.fill(v.selection.bg_fill.gamma_multiply(0.25)).corner_radius(10).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
                    ui.set_max_width(ui.available_width() * 0.85);
                    ui.add(egui::Label::new(RichText::new(&m.text).size(13.5)).wrap());
                });
                for n in &m.notes {
                    ui.label(RichText::new(n).size(11.0).weak());
                }
            });
        }
        Role::Note | Role::Error => {
            let color = if m.role == Role::Error { Color32::from_rgb(0xd0, 0x3b, 0x2f) } else { v.weak_text_color() };
            egui::Frame::NONE.fill(pal.card).stroke(Stroke::new(1.0, pal.border)).corner_radius(10).inner_margin(10).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if !m.text.is_empty() {
                    ui.label(RichText::new(&m.text).size(13.0).color(color));
                }
                if let Some((name, s)) = &m.stats {
                    stats_table(ui, name, s);
                }
                notes(ui, m, i);
            });
        }
        Role::Assistant => {
            egui::Frame::NONE.fill(pal.card).stroke(Stroke::new(1.0, pal.border)).corner_radius(10).inner_margin(10).show(ui, |ui| {
                ui.set_width(ui.available_width());
                markdown::show(ui, &m.text, 13.5);
                if !m.steps.is_empty() {
                    ui.add_space(6.0);
                    egui::Frame::NONE.fill(v.faint_bg_color).corner_radius(8).inner_margin(8).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(format!("Suggested changes ({})", m.steps.len())).strong().size(13.0));
                        for s in &m.steps {
                            ui.label(RichText::new(format!("• {}", s.describe())).size(12.5).monospace());
                        }
                        match &m.applied {
                            None => {
                                ui.horizontal(|ui| {
                                    if ui.button(RichText::new("Apply").strong()).on_hover_text("Make these changes in this tab (undo with Ctrl+Z)").clicked() {
                                        *apply = Some(i);
                                    }
                                    if ui.button("Dismiss").clicked() {
                                        *dismiss = Some(i);
                                    }
                                });
                            }
                            Some(Ok(t)) => {
                                ui.label(RichText::new(t).size(12.5).color(Color32::from_rgb(0x1f, 0x9d, 0x55)));
                            }
                            Some(Err(t)) => {
                                ui.label(RichText::new(t).size(12.5).weak());
                            }
                        }
                    });
                }
                if !m.refused.is_empty() {
                    ui.label(RichText::new(format!("Left out (not allowed): {}", m.refused.join(", "))).size(12.0).weak());
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if let Some(meta) = &m.meta {
                        ui.label(RichText::new(format!("Answered by {meta}")).size(11.5).weak());
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Copy").on_hover_text("Copy the answer").clicked() {
                            ui.ctx().copy_text(m.text.clone());
                        }
                    });
                });
                notes(ui, m, i);
            });
        }
    }
}

fn notes(ui: &mut Ui, m: &Msg, i: usize) {
    if m.notes.is_empty() {
        return;
    }
    let label = if m.role == Role::Assistant { format!("Switched channels ({})", m.notes.len()) } else { format!("What happened ({})", m.notes.len()) };
    egui::CollapsingHeader::new(RichText::new(label).size(11.5).weak()).id_salt(("ai_notes", i)).default_open(m.role == Role::Error).show(ui, |ui| {
        for n in &m.notes {
            ui.label(RichText::new(format!("• {n}")).size(11.5).weak());
        }
    });
}

fn stats_table(ui: &mut Ui, name: &str, s: &Summary) {
    ui.label(RichText::new(format!("{name}: {} rows, {} columns", s.rows, s.columns.len())).strong().size(13.0));
    egui::ScrollArea::horizontal().id_salt(("ai_stats", name)).show(ui, |ui| {
        egui::Grid::new(("ai_stats_grid", name)).striped(true).spacing([10.0, 3.0]).show(ui, |ui| {
            for h in ["Column", "n", "Missing", "Mean ± SD", "Median (IQR)", "Min – Max"] {
                ui.label(RichText::new(h).strong().size(12.0));
            }
            ui.end_row();
            for c in &s.columns {
                ui.label(RichText::new(&c.name).size(12.0));
                ui.label(RichText::new(c.n.to_string()).size(12.0));
                ui.label(RichText::new(c.missing.to_string()).size(12.0));
                match &c.numeric {
                    Some(x) => {
                        ui.label(RichText::new(format!("{} ± {}", stats::fmt(x.mean), x.sd.map(stats::fmt).unwrap_or("–".into()))).size(12.0));
                        ui.label(RichText::new(format!("{} ({} – {})", stats::fmt(x.median), stats::fmt(x.q1), stats::fmt(x.q3))).size(12.0));
                        ui.label(RichText::new(format!("{} – {}", stats::fmt(x.min), stats::fmt(x.max))).size(12.0));
                    }
                    None => {
                        let top: Vec<String> = c.top.iter().take(3).map(|(v, n)| format!("{v} ({n})")).collect();
                        ui.label(RichText::new(format!("text, {} values", c.distinct)).size(12.0).weak());
                        ui.label(RichText::new(top.join(", ")).size(12.0).weak());
                        ui.label("");
                    }
                }
                ui.end_row();
            }
        });
    });
    for cmp in &s.comparisons {
        let g: Vec<String> = cmp.groups.iter().map(|g| format!("{}: {} ± {} (n={})", g.level, stats::fmt(g.mean), g.sd.map(stats::fmt).unwrap_or("–".into()), g.n)).collect();
        ui.label(RichText::new(format!("{} by {}: {}", cmp.value, cmp.by, g.join("; "))).size(12.0));
    }
    for c in &s.correlations {
        ui.label(RichText::new(format!("{} vs {}: r = {} (n={})", c.a, c.b, stats::fmt(c.r), c.n)).size(12.0));
    }
}

/// Attach CSV…: the file's statistics, computed here.
fn attach_file(chat: &mut super::Chat) {
    let Some(path) = rfd::FileDialog::new().add_filter("CSV or TSV", &["csv", "tsv", "tab", "txt"]).pick_file() else {
        return;
    };
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let result = (|| {
        let size = std::fs::metadata(&path).map_err(|e| e.to_string())?.len();
        if size > MAX_FILE {
            return Err(format!("{name} is larger than 50 MB"));
        }
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&bytes);
        let table = stats::Table::from_rows(stats::parse_delimited(&text, stats::guess_delimiter(&name, &text)));
        if table.headers.is_empty() {
            return Err(format!("{name} has no rows"));
        }
        Ok(stats::summarize(&table))
    })();
    add_data(chat, name, result);
}

/// Analyse sheet: the active sheet's statistics (its used range, the first row as headers).
fn analyse_sheet(app: &mut SuiteApp, chat_id: u64, kind: Kind) {
    let result = match app.tabs.iter_mut().find(|t| t.id == chat_id).map(|t| &mut t.content) {
        Some(Content::Doc(doc)) => match context::sheet_table(doc, None) {
            Some((range, table)) if !table.headers.is_empty() => Ok((range, stats::summarize(&table))),
            _ => Err("The sheet is empty.".to_string()),
        },
        _ => Err("No sheet here.".to_string()),
    };
    let chat = app.ai.chat(chat_id, kind);
    match result {
        Ok((range, s)) => {
            add_data(chat, range, Ok(s));
            // Every question on this tab sends the sheet's statistics already.
            chat.data = None;
        }
        Err(e) => add_data(chat, String::new(), Err(e)),
    }
}

fn add_data(chat: &mut super::Chat, name: String, result: Result<Summary, String>) {
    match result {
        Ok(s) => {
            let mut m = Msg::new(Role::Note, "Computed here. Only these numbers are sent to the AI, never the rows.");
            m.stats = Some((name.clone(), s.clone()));
            chat.msgs.push(m);
            chat.data = Some((name, s));
            if chat.input.trim().is_empty() {
                chat.input = "Explain the main findings in these statistics.".into();
            }
        }
        Err(e) => chat.msgs.push(Msg::new(Role::Error, e)),
    }
    chat.scroll = true;
}

fn apply_steps(app: &mut SuiteApp, chat_id: u64, i: usize) {
    let steps = match app.ai.chats.get(&chat_id).and_then(|c| c.msgs.get(i)) {
        Some(m) if m.applied.is_none() => m.steps.clone(),
        _ => return,
    };
    let result = match app.tabs.iter_mut().find(|t| t.id == chat_id).map(|t| &mut t.content) {
        Some(Content::Doc(doc)) => match context::apply(doc, &steps) {
            Ok(n) => Ok(format!("Applied {n} change{} — undo with Ctrl+Z.", if n == 1 { "" } else { "s" })),
            Err((done, e)) => Err(format!("Applied {done} of {}; stopped: {e}", steps.len())),
        },
        _ => Err("This tab has no document to change.".into()),
    };
    if let Some(m) = app.ai.chats.get_mut(&chat_id).and_then(|c| c.msgs.get_mut(i)) {
        m.applied = Some(result);
    }
}

/// Sends a question: gathers the tab's context now, then asks on a background thread.
fn ask(app: &mut SuiteApp, ctx: &egui::Context, chat_id: u64, kind: Kind, question: String) {
    let question = question.trim().to_string();
    if question.is_empty() {
        return;
    }
    let private = app.ai.chat(chat_id, kind).private;
    let title = app.tab(chat_id).map(|t| t.title()).unwrap_or_default();
    let gathered = match app.tabs.iter_mut().find(|t| t.id == chat_id).map(|t| &mut t.content) {
        Some(Content::Doc(doc)) => context::gather(doc, &title, private),
        _ => Gathered { prompt: String::new(), shared: String::new() },
    };
    let channels = app.ai.usable();
    let rests = app.ai.config.rests.clone();
    let chat = app.ai.chat(chat_id, kind);
    let data = chat.data.as_ref().map(|(name, s)| format!("{name}\n{}", s.to_prompt())).unwrap_or_default();
    let mut messages = vec![super::client::Message { role: "system", content: context::system_prompt(kind, &gathered.prompt, &data) }];
    let history: Vec<&Msg> = chat.msgs.iter().filter(|m| matches!(m.role, Role::User | Role::Assistant)).collect();
    for m in history.iter().skip(history.len().saturating_sub(HISTORY)) {
        let content: String = m.text.chars().take(4000).collect();
        messages.push(super::client::Message { role: if m.role == Role::User { "user" } else { "assistant" }, content });
    }
    messages.push(super::client::Message { role: "user", content: question.clone() });
    let mut m = Msg::new(Role::User, question);
    if !gathered.shared.is_empty() || chat.data.is_some() {
        let mut shared = gathered.shared.clone();
        if chat.data.is_some() {
            shared = if shared.is_empty() { "statistics of the attached data".into() } else { format!("{shared}, statistics of the attached data") };
        }
        m.notes = vec![format!("Shared with the AI: {shared}")];
    }
    chat.msgs.push(m);
    chat.scroll = true;
    let cancel = Arc::new(AtomicBool::new(false));
    chat.pending = Some(cancel.clone());
    let job = router::Job { chat: chat_id, channels, rests, messages, cancel };
    let (tx, ctx) = (app.ai.tx.clone(), ctx.clone());
    std::thread::spawn(move || router::ask(job, tx, move || ctx.request_repaint()));
}
