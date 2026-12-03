//! The introduction: a few short pages shown the first time Craft Suite opens (until
//! `Settings::intro_seen`), and again from Settings › Starting › Show the introduction.
//!
//! A card with a faintly tinted header (the page's colour), keycap chips for shortcuts, a
//! segmented progress bar and pill buttons: one hue per page, no glow, neutral text.

use egui::{Color32, CornerRadius, Frame, Margin, RichText, Sense, Stroke, Ui, vec2};

use crate::app::SuiteApp;

struct Page {
    /// A short word over the title.
    kicker: &'static str,
    title: &'static str,
    /// (keys, text): keys shown as keycaps before the text; empty for a plain line.
    items: &'static [(&'static str, &'static str)],
    /// The page's colour: one of the apps' colours, or the Home colour.
    color: fn(&crate::settings::Settings) -> Color32,
}

const PAGES: &[Page] = &[
    Page {
        kicker: "Welcome",
        title: "One window for all your documents",
        items: &[
            (
                "",
                "Word, Slide and Spreadsheet open and save .docx, .pptx and .xlsx. Markd opens .md notes.",
            ),
            (
                "",
                "Each file is a tab. Open files from the Home page or the file manager.",
            ),
        ],
        color: |s| s.home_color.color32(),
    },
    Page {
        kicker: "Tabs",
        title: "Move around quickly",
        items: &[
            ("Ctrl+N", "A new tab of the same app"),
            ("Ctrl+Alt+PgDn", "Next tab (PgUp: previous)"),
            ("Ctrl+Alt+Home", "The Home page"),
            (
                "",
                "Drag a tab to move it. Right-click to pin or colour it.",
            ),
        ],
        color: |s| s.word_color.color32(),
    },
    Page {
        kicker: "Ask AI",
        title: "An assistant beside every tab",
        items: &[
            ("F1", "Open or close Ask AI"),
            ("Shift+F1", "Put the selected text into Ask AI"),
            (
                "",
                "Chat uses your own AI keys and can change the document when you click Apply.",
            ),
            (
                "",
                "Web shows Gemini, ChatGPT, Claude and more with your own sign-in. Nothing is sent until you press Send there.",
            ),
        ],
        color: |s| s.mark_color.color32(),
    },
    Page {
        kicker: "Slideshows",
        title: "Present from any slide tab",
        items: &[
            ("F5", "Start the show"),
            ("Esc", "End it"),
            (
                "",
                "With a second screen, Presenter View shows your notes and the next slide.",
            ),
        ],
        color: |s| s.deck_color.color32(),
    },
    Page {
        kicker: "Make it yours",
        title: "Settings for the whole suite",
        items: &[
            ("", "Interface size, colours, theme, title bar and font."),
            (
                "",
                "Your name, AutoSave and spelling language go to every app.",
            ),
            ("", "See this introduction again in Settings › Starting."),
        ],
        color: |s| s.grid_color.color32(),
    },
];

const WIDTH: f32 = 500.0;
const PAD: i8 = 24;

/// Draws the introduction while it's open (`app.intro` is the page shown).
pub fn show(app: &mut SuiteApp, ctx: &egui::Context) {
    let Some(mut page) = app.intro else { return };
    page = page.min(PAGES.len() - 1);
    let p = &PAGES[page];
    let accent = (p.color)(&app.settings);
    let mut close = false;
    let style = ctx.global_style();
    let (fill, edge) = (style.visuals.window_fill, style.visuals.window_stroke);
    let frame = Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(18))
        .stroke(edge);
    let modal = egui::Modal::new(egui::Id::new("craft_suite_intro"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(WIDTH);
            ui.spacing_mut().item_spacing.y = 0.0;
            // Header: a faint wash of the page's colour, the kicker and the step.
            Frame::new()
                .fill(accent.gamma_multiply(0.10))
                .corner_radius(CornerRadius {
                    nw: 18,
                    ne: 18,
                    sw: 0,
                    se: 0,
                })
                .inner_margin(Margin {
                    left: PAD,
                    right: PAD,
                    top: 22,
                    bottom: 18,
                })
                .show(ui, |ui| {
                    ui.set_width(WIDTH - 2.0 * f32::from(PAD));
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(p.kicker.to_uppercase())
                                .size(12.0)
                                .strong()
                                .color(readable(accent, ui.visuals().dark_mode)),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{} of {}", page + 1, PAGES.len()))
                                    .size(12.0)
                                    .weak(),
                            );
                        });
                    });
                    ui.add_space(6.0);
                    ui.label(RichText::new(p.title).size(23.0).strong());
                });
            // Body.
            Frame::new()
                .inner_margin(Margin {
                    left: PAD,
                    right: PAD,
                    top: 18,
                    bottom: 0,
                })
                .show(ui, |ui| {
                    ui.set_width(WIDTH - 2.0 * f32::from(PAD));
                    for (keys, text) in p.items {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                            if keys.is_empty() {
                                dot(ui, accent);
                            } else {
                                for (i, k) in keys.split('+').enumerate() {
                                    if i > 0 {
                                        ui.label(RichText::new("+").size(12.0).weak());
                                    }
                                    keycap(ui, k);
                                }
                                ui.add_space(4.0);
                            }
                            ui.label(RichText::new(*text).size(14.5));
                        });
                        ui.add_space(10.0);
                    }
                });
            // Footer: progress segments and pill buttons.
            Frame::new()
                .inner_margin(Margin {
                    left: PAD,
                    right: PAD,
                    top: 10,
                    bottom: 20,
                })
                .show(ui, |ui| {
                    ui.set_width(WIDTH - 2.0 * f32::from(PAD));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        for i in 0..PAGES.len() {
                            let w = if i == page { 22.0 } else { 10.0 };
                            let (r, resp) = ui.allocate_exact_size(vec2(w, 6.0), Sense::click());
                            let c = if i <= page {
                                accent
                            } else {
                                ui.visuals().weak_text_color().gamma_multiply(0.35)
                            };
                            ui.painter().rect_filled(r, 3.0, c);
                            if resp.on_hover_text(PAGES[i].kicker).clicked() {
                                page = i;
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let last = page + 1 == PAGES.len();
                            let next = egui::Button::new(
                                RichText::new(if last { "Get started" } else { "Next" })
                                    .color(on(accent))
                                    .strong(),
                            )
                            .fill(accent)
                            .corner_radius(CornerRadius::same(16))
                            .min_size(vec2(96.0, 32.0));
                            if ui.add(next).clicked() {
                                if last {
                                    close = true;
                                } else {
                                    page += 1;
                                }
                            }
                            if page > 0
                                && ui
                                    .add(
                                        egui::Button::new("Back")
                                            .corner_radius(CornerRadius::same(16))
                                            .min_size(vec2(72.0, 32.0)),
                                    )
                                    .clicked()
                            {
                                page -= 1;
                            }
                            if !last
                                && ui
                                    .add(
                                        egui::Button::new(RichText::new("Skip").weak())
                                            .frame(false),
                                    )
                                    .clicked()
                            {
                                close = true;
                            }
                        });
                    });
                });
            // The arrow keys turn the pages (and don't also move the cursor in the document behind).
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight))
                && page + 1 < PAGES.len()
            {
                page += 1;
            }
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft))
                && page > 0
            {
                page -= 1;
            }
        });
    if close || modal.should_close() {
        app.intro = None;
        app.settings.intro_seen = true;
    } else {
        app.intro = Some(page);
    }
}

/// A key drawn as a keycap chip.
fn keycap(ui: &mut Ui, key: &str) {
    let v = ui.visuals();
    let fill = v.faint_bg_color;
    let stroke = Stroke::new(1.0, v.widgets.noninteractive.bg_stroke.color);
    Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(key).monospace().size(12.5).strong())
        });
}

/// A small dot in the page's colour, before a plain line.
fn dot(ui: &mut Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(10.0, 16.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 3.0, color);
}

/// Perceived lightness of `c` (0–1).
fn light(c: Color32) -> f32 {
    (0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b())) / 255.0
}

/// Text on an `accent` fill: dark on light colours (yellow), white on the rest.
fn on(accent: Color32) -> Color32 {
    if light(accent) > 0.62 {
        Color32::from_gray(25)
    } else {
        Color32::WHITE
    }
}

/// `accent` as text: a light colour is darkened on a light background so it stays readable.
fn readable(accent: Color32, dark_mode: bool) -> Color32 {
    if !dark_mode && light(accent) > 0.55 {
        accent.lerp_to_gamma(Color32::BLACK, 0.45)
    } else {
        accent
    }
}
