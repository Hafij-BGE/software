//! Ask AI › Web: an AI website (Gemini, ChatGPT, Claude…) with the user's own sign-in, in a web
//! view inside the Ask AI panel; no API key needed. Send document / Send selection put the tab's
//! text into the site's prompt box (and on the clipboard); nothing goes out until the user
//! presses Send on the site. The view is a native child window, placed like a Markd tab's view
//! (see `crate::markd`): hidden while the panel is closed, on Chat, or covered by egui.

use std::sync::atomic::Ordering;

use crate::markd::{self, Cmd, PxRect};

/// The sites, as (name, start page).
pub const SITES: &[(&str, &str)] = &[
    ("Gemini", "https://gemini.google.com/app"),
    ("ChatGPT", "https://chatgpt.com/"),
    ("Claude", "https://claude.ai/new"),
    ("Microsoft Copilot", "https://copilot.microsoft.com/"),
    ("Perplexity", "https://www.perplexity.ai/"),
    ("DeepSeek", "https://chat.deepseek.com/"),
    ("Grok", "https://grok.com/"),
    ("Mistral Le Chat", "https://chat.mistral.ai/chat"),
];

/// The view's id among the Markd views (tab ids are small numbers).
const VIEW: u64 = u64::MAX - 7;
/// Longest text Send document puts in the prompt box.
const MAX_SEND: usize = 60_000;

pub fn site_url(name: &str) -> &'static str {
    SITES
        .iter()
        .find(|(n, _)| *n == name)
        .unwrap_or(&SITES[0])
        .1
}

#[derive(Default)]
pub struct WebAi {
    created: bool,
    /// The site the view has open.
    site: String,
    /// Where the view goes this frame (set while the Web tab is drawn).
    area: Option<egui::Rect>,
    rect_sent: Option<PxRect>,
    /// Text for the prompt box sent before the view existed: it goes in once the site loads.
    pending: Option<String>,
    visible_sent: bool,
    pub error: Option<String>,
}

impl WebAi {
    /// The Web tab is drawn: the view goes in `rect`, showing `site`.
    pub fn place(&mut self, ui: &egui::Ui, frame: &eframe::Frame, rect: egui::Rect, site: &str) {
        self.area = Some(rect);
        let url = site_url(site);
        if !self.created {
            if self.error.is_some() {
                return;
            }
            match markd::parent_of(frame) {
                Ok(parent) => {
                    let px = markd::to_px(rect, ui.ctx().pixels_per_point());
                    let mut init = include_str!("web_bridge.js").to_string();
                    if let Some(text) = self.pending.take() {
                        // Inserted once, on the site's own page (not a sign-in page), when its box shows.
                        let pending = serde_json::json!({ "text": text, "origin": origin_of(url), "id": format!("{:x}", now_id()) });
                        init = format!("window.__craftAiPending = {pending};\n{init}");
                    }
                    markd::send(Cmd::CreateWeb {
                        id: VIEW,
                        parent,
                        rect: px,
                        url: url.to_string(),
                        init,
                    });
                    self.created = true;
                    self.rect_sent = Some(px);
                    self.visible_sent = true;
                    self.site = site.to_string();
                }
                Err(e) => self.error = Some(e),
            }
        } else if self.site != site {
            markd::send(Cmd::Load(VIEW, url.to_string()));
            self.site = site.to_string();
        }
    }

    /// Back to the site's start page (a new chat).
    pub fn home(&mut self, site: &str) {
        if self.created {
            markd::send(Cmd::Load(VIEW, site_url(site).to_string()));
        }
    }

    /// Puts `text` into the site's prompt box, and on the clipboard in case the site has none.
    pub fn insert(&mut self, ctx: &egui::Context, text: &str) {
        let text: String = text.chars().take(MAX_SEND).collect();
        ctx.copy_text(text.clone());
        if self.created {
            let js = serde_json::Value::from(text.as_str());
            markd::send(Cmd::Eval(
                VIEW,
                format!("window.__craftAi && window.__craftAi.insertSoon({js})"),
            ));
        } else {
            self.pending = Some(text);
        }
    }

    /// After the frame: places the view, or hides it when the Web tab wasn't drawn (`skip`: a
    /// frame that is drawn again at once).
    pub fn sync(&mut self, ctx: &egui::Context, skip: bool) {
        if !self.created {
            self.area = None;
            return;
        }
        let area = self.area.take();
        let visible = !skip && area.is_some_and(|a| !markd::covered(ctx, a));
        if let Some(a) = area {
            let px = markd::to_px(a, ctx.pixels_per_point());
            if self.rect_sent != Some(px) {
                markd::send(Cmd::Bounds(VIEW, px));
                self.rect_sent = Some(px);
            }
        }
        if visible != self.visible_sent {
            markd::send(Cmd::Visible(VIEW, visible));
            self.visible_sent = visible;
            if !visible && markd::WEB_FOCUSED.swap(false, Ordering::Relaxed) {
                markd::send(Cmd::Unfocus(VIEW));
            }
        }
        // A click on the window (egui gets no clicks inside the view) takes the keyboard back.
        if visible
            && ctx.input(|i| i.pointer.any_pressed())
            && (markd::WEB_FOCUSED.swap(false, Ordering::Relaxed) || cfg!(windows))
        {
            markd::send(Cmd::Unfocus(VIEW));
        }
    }
}

/// "https://gemini.google.com" of a site's start page.
fn origin_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split('/').next().unwrap_or(rest);
    format!("https://{host}")
}

fn now_id() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos())
}
