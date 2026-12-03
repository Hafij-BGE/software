//! A screenshot of the window for checking the layout without a desktop: with
//! `CRAFT_SUITE_SCREENSHOT=<file.png>` the suite saves its window there once it has drawn
//! for a while (`CRAFT_SUITE_SCREENSHOT_FRAMES`, 90 by default) and quits.
//!
//! `CRAFT_SUITE_TEST_KEYS=<frame>:<key>,...` (egui key names, e.g. `20:F5,30:ArrowRight,40:Escape`)
//! presses those keys at those frames first, to check keyboard paths such as a slideshow's.

use std::sync::atomic::{AtomicU32, Ordering};

static FRAMES: AtomicU32 = AtomicU32::new(0);

/// Before each frame: asks for the screenshot at the set frame; it is saved when it arrives.
pub fn take(ctx: &egui::Context, raw: &mut egui::RawInput) {
    let Some(path) = std::env::var_os("CRAFT_SUITE_SCREENSHOT") else {
        return;
    };
    let wait = std::env::var("CRAFT_SUITE_SCREENSHOT_FRAMES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(90);
    let n = FRAMES.fetch_add(1, Ordering::Relaxed);
    press_test_keys(n, raw);
    if n == wait {
        let path = std::path::PathBuf::from(path);
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
            egui::ScreenshotCallback::new(move |image| {
                let [w, h] = image.size;
                let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
                match image::RgbaImage::from_raw(w as u32, h as u32, bytes)
                    .map(|img| img.save(&path))
                {
                    Some(Ok(())) => log::warn!("screenshot saved to {}", path.display()),
                    _ => log::warn!("screenshot could not be saved"),
                }
                std::process::exit(0);
            }),
        ));
    }
    ctx.request_repaint();
}

/// Presses the `CRAFT_SUITE_TEST_KEYS` keys whose frame is `n`.
fn press_test_keys(n: u32, raw: &mut egui::RawInput) {
    let Ok(keys) = std::env::var("CRAFT_SUITE_TEST_KEYS") else {
        return;
    };
    for item in keys.split(',') {
        let Some((frame, name)) = item.trim().split_once(':') else {
            continue;
        };
        if frame.parse::<u32>().ok() != Some(n) {
            continue;
        }
        // "Ctrl+" and "Shift+" prefixes hold those keys (Shift+End selects to the line's end).
        let mut modifiers = egui::Modifiers::NONE;
        let mut name = name;
        loop {
            if let Some(rest) = name.strip_prefix("Ctrl+") {
                modifiers.ctrl = true;
                modifiers.command = true;
                name = rest;
            } else if let Some(rest) = name.strip_prefix("Shift+") {
                modifiers.shift = true;
                name = rest;
            } else {
                break;
            }
        }
        let Some(key) = egui::Key::from_name(name) else {
            log::warn!("test key {name} is not an egui key");
            continue;
        };
        log::warn!("test key {name} ({modifiers:?}) at frame {n}");
        for pressed in [true, false] {
            raw.events.push(egui::Event::Key {
                key,
                physical_key: Some(key),
                pressed,
                repeat: false,
                modifiers,
            });
        }
    }
}
