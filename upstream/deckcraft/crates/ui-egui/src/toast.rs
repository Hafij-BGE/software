//! Missing-font notices posted once per opened presentation.
//!
//! Craft Suite: when a Windows installation on this PC has fonts to offer, the notice is the
//! suite's own toast over the window's bottom edge instead, with an "Install from Windows on this
//! PC" button that copies the missing fonts into the user font folder and loads them.

use egui::{Align2, CornerRadius, Margin, Stroke, vec2};

use crate::SlideApp;
use crate::theme::{self, Tokens};

/// Craft Suite: how long the install toast stays, in milliseconds.
const SHOW_MS: f64 = 8000.0;

/// Craft Suite: the missing-fonts toast that offers to install them.
pub struct Toast {
    pub text: String,
    /// When it was shown, on the app clock in milliseconds.
    pub at: f64,
    /// Offer to install the missing fonts from a Windows installation on this PC.
    pub install: bool,
}

/// The notice for fonts a presentation uses that aren't installed, or `None` when all are.
pub fn missing_fonts_message(fonts: &[String]) -> Option<String> {
    let names = match fonts {
        [] => return None,
        [a] => a.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, c] => format!("{a}, {b} and {c}"),
        [a, b, c, rest @ ..] => format!("{a}, {b}, {c} and {} more", rest.len()),
    };
    let (it, them) = if fonts.len() == 1 { ("isn't", "it") } else { ("aren't", "them") };
    Some(format!("{names} {it} installed on this computer. Text that uses {them} is shown in a similar font."))
}

/// Notify about the active presentation's missing fonts, once per opened document.
pub fn note_missing_fonts(app: &mut SlideApp) {
    let Some(d) = app.session.active() else { return };
    if !app.fonts_noted.insert(d.uid) {
        return;
    }
    if let Some(text) = missing_fonts_message(&d.missing_fonts) {
        // Craft Suite: offer to install them when Windows fonts are on this PC.
        #[cfg(not(target_arch = "wasm32"))]
        let install = !deckcraft_fonts::install::windows_font_dirs().is_empty();
        #[cfg(target_arch = "wasm32")]
        let install = false;
        if install {
            app.toast = Some(Toast { text, at: app.clock.now() * 1000.0, install });
        } else {
            app.notify(text);
        }
    }
}

/// Craft Suite: render and dismiss the install toast without disturbing the document.
pub fn show(app: &mut SlideApp, ctx: &egui::Context) {
    let Some(toast) = &app.toast else { return };
    if app.clock.now() * 1000.0 - toast.at > SHOW_MS {
        app.toast = None;
        return;
    }
    let t = Tokens::get(ctx);
    let text = toast.text.clone();
    let offer_install = toast.install;
    let mut close = false;
    let mut install = false;
    egui::Area::new(egui::Id::new("craft-suite-font-toast")).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -44.0)).order(egui::Order::Foreground).show(
        ctx,
        |ui| {
            egui::Frame::NONE
                .fill(t.card)
                .stroke(Stroke::new(1.0, t.card_border))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(14, 10))
                .shadow(egui::epaint::Shadow { offset: [0, 2], blur: 8, spread: 0, color: t.shadow })
                .show(ui, |ui| {
                    ui.set_max_width(520.0);
                    ui.horizontal(|ui| {
                        ui.add(egui::Label::new(egui::RichText::new(&text).font(theme::font(13.0)).color(t.text)).wrap());
                        if offer_install && ui.button(egui::RichText::new("Install from Windows on this PC").font(theme::font(13.0))).clicked() {
                            install = true;
                        }
                        let close_button = egui::Button::new(egui::RichText::new("✕").font(theme::font(13.0)).color(t.text_dim)).frame(false);
                        if ui.add(close_button).on_hover_text("Close").clicked() {
                            close = true;
                        }
                    });
                });
        },
    );
    if install {
        // Copies the presentation's missing fonts into the user font folder and loads them.
        let text = match app.run("font.add", serde_json::json!({"windows": true})) {
            Ok(r) => {
                let names = |k: &str| r[k].as_array().map(|a| a.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
                match (names("added"), names("notFound")) {
                    (a, n) if !a.is_empty() && n.is_empty() => format!("Installed {a} on this computer."),
                    (a, n) if !a.is_empty() => format!("Installed {a}. Still not installed: {n}."),
                    (_, n) if !n.is_empty() => format!("{n} wasn't found in the Windows installation on this PC."),
                    _ => "Every font this presentation uses is installed.".to_string(),
                }
            }
            Err(e) => e,
        };
        app.toast = None;
        app.notify(text);
    } else if close {
        app.toast = None;
    } else {
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    }
}
