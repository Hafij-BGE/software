//! Read aloud: the selected text spoken with Piper, the offline voices Inkwell PDF installs
//! (`~/.local/share/inkwell-pdf/piper`: the program in `piper/`, voices in `voices/`). The text is
//! cut into sentences; each is made into a wave file while the one before plays (`pw-play`, else
//! `aplay`). Linux only, like Inkwell's Piper.

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Inkwell PDF's Piper folder.
pub fn piper_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(home).join(".local/share"));
    let dir = data.join("inkwell-pdf/piper");
    dir.join("piper/piper").is_file().then_some(dir)
}

/// The installed voices (file stems, e.g. `en_US-amy-medium`), sorted.
pub fn voices() -> Vec<String> {
    let Some(dir) = piper_dir() else {
        return Vec::new();
    };
    let mut v: Vec<String> = std::fs::read_dir(dir.join("voices"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            e.file_name()
                .to_str()
                .and_then(|n| n.strip_suffix(".onnx"))
                .map(str::to_string)
        })
        .filter(|n| dir.join("voices").join(format!("{n}.onnx.json")).is_file())
        .collect();
    v.sort();
    v
}

/// The voice to use: `wanted` when installed, else Amy (quick and clear), else the first.
fn pick_voice(wanted: &str) -> Option<String> {
    let all = voices();
    all.iter()
        .find(|v| *v == wanted)
        .or_else(|| all.iter().find(|v| v.contains("amy")))
        .or_else(|| all.first())
        .cloned()
}

#[derive(Default)]
pub struct Reader {
    stop: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    /// The Piper or player process running now, so Stop can end it.
    child: Arc<Mutex<Option<Child>>>,
}

impl Reader {
    pub fn speaking(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(mut c) = self.child.lock()
            && let Some(mut child) = c.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Starts reading `text` aloud (stopping what was being read). Err: why it can't.
    pub fn speak(
        &mut self,
        text: &str,
        voice: &str,
        repaint: impl Fn() + Send + 'static,
    ) -> Result<(), String> {
        self.stop();
        let dir = piper_dir().ok_or("Read aloud uses the Piper voices of Inkwell PDF: install one there (Settings › Read aloud).")?;
        let voice = pick_voice(voice).ok_or(
            "No Piper voice is installed. Add one in Inkwell PDF (Settings › Read aloud).",
        )?;
        let parts = sentences(text);
        if parts.is_empty() {
            return Err("There is no text to read.".into());
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = Arc::clone(&stop);
        let running = Arc::clone(&self.running);
        running.store(true, Ordering::Relaxed);
        let child = Arc::clone(&self.child);
        std::thread::spawn(move || {
            let tmp = std::env::var_os("XDG_RUNTIME_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            let wav = |i: usize| {
                tmp.join(format!(
                    "craft-suite-read-{}-{}.wav",
                    std::process::id(),
                    i % 2
                ))
            };
            let mut ready = synth(&dir, &voice, &parts[0], &wav(0), &child);
            for i in 0..parts.len() {
                if stop.load(Ordering::Relaxed) || !ready {
                    break;
                }
                let player = play(&wav(i));
                // Make the next sentence while this one plays.
                let next = (i + 1 < parts.len())
                    .then(|| synth(&dir, &voice, &parts[i + 1], &wav(i + 1), &child));
                if let Some(p) = player {
                    if let Ok(mut c) = child.lock() {
                        *c = Some(p);
                    }
                    wait(&child);
                }
                ready = next.unwrap_or(false);
            }
            for i in 0..2 {
                let _ = std::fs::remove_file(wav(i));
            }
            running.store(false, Ordering::Relaxed);
            repaint();
        });
        Ok(())
    }
}

/// Makes `out` from `text` with Piper. The text goes in on stdin, never on a command line.
fn synth(
    dir: &std::path::Path,
    voice: &str,
    text: &str,
    out: &std::path::Path,
    child: &Arc<Mutex<Option<Child>>>,
) -> bool {
    use std::io::Write;
    let bin = dir.join("piper");
    let Ok(mut p) = Command::new(bin.join("piper"))
        .arg("--model")
        .arg(dir.join("voices").join(format!("{voice}.onnx")))
        .arg("--espeak_data")
        .arg(bin.join("espeak-ng-data"))
        .arg("--output_file")
        .arg(out)
        .env("LD_LIBRARY_PATH", &bin)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = p.stdin.take() {
        let _ = stdin.write_all(text.replace('\n', " ").as_bytes());
    }
    p.wait().is_ok_and(|s| s.success()) && out.is_file() && child.lock().is_ok()
}

fn play(wav: &std::path::Path) -> Option<Child> {
    ["pw-play", "aplay"].iter().find_map(|p| {
        Command::new(p)
            .arg(wav)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()
    })
}

/// Waits for the playing process, unless Stop took it.
fn wait(child: &Arc<Mutex<Option<Child>>>) {
    loop {
        let done = match child.lock() {
            Ok(mut c) => match c.as_mut() {
                Some(p) => !matches!(p.try_wait(), Ok(None)),
                None => true,
            },
            Err(_) => true,
        };
        if done {
            if let Ok(mut c) = child.lock() {
                c.take();
            }
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
}

/// The text in sentences of a readable size (long ones cut at a comma or a space).
fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        cur.push(ch);
        let end = matches!(ch, '.' | '!' | '?' | '\n' | '।')
            || (cur.len() > 300 && matches!(ch, ',' | ';' | ' '));
        if end {
            let s = cur.trim().to_string();
            if s.chars().any(char::is_alphanumeric) {
                out.push(s);
            }
            cur.clear();
        }
    }
    let s = cur.trim().to_string();
    if s.chars().any(char::is_alphanumeric) {
        out.push(s);
    }
    out
}
