//! The suite's own right-click menu and selection toolbar for Word tabs.
//!
//! WordCraft's menu and mini toolbar stay in upstream untouched: the suite hides them and draws
//! these in its own look (coloured icons, rounded rows, a soft shadow, the Ask AI section). Every
//! row upstream's menu has is here too, built from the same state and running the same commands:
//! spelling suggestions, synonyms, fields, the table of contents, alt text, pictures, Wrap Text,
//! Format Shape and the table rows. The equation strip's menu stays upstream's.

use egui::{Color32, CornerRadius, Key, Pos2, Rect, Sense, Shadow, Stroke, StrokeKind, Ui, pos2, vec2};
use serde_json::{Value, json};
use wordcraft_ui_egui::WordApp;

/// The Ask AI pick the menu leaves for the suite (an index into the AI rows; `READ` reads aloud).
pub const AI_ASK: &str = "craft_suite_ai_menu_ask";
/// Whether the menu shows the Ask AI rows (Settings › Ask AI), set by the suite each pass.
pub const AI_ROWS: &str = "craft_suite_ai_menu_rows";
/// The Read aloud pick in `AI_ASK`.
pub const READ: usize = 99;

/// The Ask AI rows: label and icon (the suite's AI panel maps the index to its task).
const AI_LABELS: [&str; 5] = ["Ask AI", "Explain", "Summarize", "Improve", "Translate"];

const MENU_W: f32 = 272.0;
const ROW_H: f32 = 30.0;
const RADIUS: u8 = 12;

const RED: Color32 = Color32::from_rgb(229, 57, 53);
const ORANGE: Color32 = Color32::from_rgb(245, 124, 0);
const AMBER: Color32 = Color32::from_rgb(255, 170, 0);
const GREEN: Color32 = Color32::from_rgb(67, 160, 71);
const TEAL: Color32 = Color32::from_rgb(0, 137, 123);
const BLUE: Color32 = Color32::from_rgb(30, 136, 229);
const INDIGO: Color32 = Color32::from_rgb(63, 81, 181);
const PURPLE: Color32 = Color32::from_rgb(124, 77, 255);
const PINK: Color32 = Color32::from_rgb(216, 27, 96);
const GREY: Color32 = Color32::from_rgb(120, 124, 132);

/// The menu and toolbar state a Word tab keeps.
#[derive(Default)]
pub struct WordMenus {
    menu: Option<Menu>,
    /// The toolbar's open list (font, size, colours, lists) and the button it hangs from.
    pop: Option<(Pop, Rect)>,
    /// The toolbar's last rectangle, so a press on it doesn't count as outside.
    bar: Option<Rect>,
    font_query: String,
    size_text: String,
    /// `mini_dismissed` as it was before the pass hid WordCraft's own toolbar.
    saved: Option<Option<wordcraft_engine::Selection>>,
    /// Keys taken from the page for the open menu, this pass.
    keys: Vec<Key>,
}

struct Menu {
    at: Pos2,
    /// The pass it opened in: the press that opened it is not a press outside.
    born: u64,
    rect: Option<Rect>,
    /// The open submenu: its row, and that row's rectangle.
    sub: Option<(usize, Rect)>,
    sub_rect: Option<Rect>,
    /// The row the keyboard is on.
    hot: Option<usize>,
    /// Each row's rectangle in the last pass (a submenu opened from the keyboard goes beside it).
    rects: Vec<Rect>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pop {
    Font,
    Size,
    Highlight,
    Color,
    Bullets,
    Numbering,
}

#[derive(Clone)]
enum Act {
    None,
    Cmd(&'static str, Value),
    Suggest(String),
    Synonym(String),
    Ai(usize),
    /// A Slide dialog (`SlideApp::open_dialog`).
    Dialog(&'static str, Value),
    /// Slide's Ignore All on a misspelt word.
    Ignore(String),
    /// A Sheet cell-menu row (`suite_cell_pick`).
    Grid(&'static str),
    /// Slide's Add Vertical/Horizontal Guide (then guides shown).
    Guide(bool),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Item,
    Heading,
    Rule,
    /// The tinted Ask AI row.
    Lead,
}

#[derive(Clone)]
struct Row {
    label: String,
    keys: String,
    icon: Ic,
    act: Act,
    enabled: bool,
    checked: bool,
    sub: Vec<Row>,
    kind: Kind,
}

impl Row {
    fn rule() -> Row {
        Row { label: String::new(), keys: String::new(), icon: Ic::None, act: Act::None, enabled: false, checked: false, sub: Vec::new(), kind: Kind::Rule }
    }
    fn heading(label: impl Into<String>) -> Row {
        Row { label: label.into(), kind: Kind::Heading, ..Row::rule() }
    }
    fn plain(label: impl Into<String>, icon: Ic, act: Act) -> Row {
        Row { label: label.into(), icon, act, enabled: true, kind: Kind::Item, ..Row::rule() }
    }
    fn submenu(label: &str, icon: Ic, sub: Vec<Row>) -> Row {
        Row { enabled: !sub.is_empty(), sub, ..Row::plain(label, icon, Act::None) }
    }
    fn is_item(&self) -> bool {
        matches!(self.kind, Kind::Item | Kind::Lead) && self.enabled
    }
}

/// A command row: enabled, checked and its shortcut as the app's command board has them.
fn cmd(ctx: &egui::Context, label: &str, id: &'static str, params: Value, icon: Ic) -> Row {
    let r = craft::ui::runtime::commands::resolve(ctx, craft::keymap::CommandRef::with_params(id, params.clone()));
    // The app's own `ui.*` commands (dialogs, tabs) aren't on the board: always there.
    let enabled = id.starts_with("ui.") || r.enabled;
    Row {
        keys: r.chord_text.as_deref().unwrap_or("").to_string(),
        checked: r.checked.unwrap_or(false),
        enabled,
        ..Row::plain(label, icon, Act::Cmd(id, params))
    }
}

/// Before the Word tab's pass: hides WordCraft's own selection toolbar for this pass (as if put
/// away for this selection) and takes the menu's keys from the page.
/// Read aloud on or off, from Word's title bar button.
pub const READ_TOGGLE: usize = 98;

pub fn before(m: &mut WordMenus, app: &mut WordApp, ctx: &egui::Context) {
    m.saved = Some(app.canvas.mini_dismissed.replace(app.session.sel.clone()));
    // Read aloud after AutoSave in the title bar (Linux, where the suite reads with Piper).
    app.read_aloud_button = cfg!(all(unix, not(target_os = "macos")));
    let _ = ctx;
}

/// Before the frame's input reaches WordCraft: while the menu is open, its keys (arrows, Enter,
/// Escape) are the menu's, so the page never moves the caret or breaks the line with them.
pub fn take_keys(m: &mut WordMenus, raw: &mut egui::RawInput) {
    if m.menu.is_none() {
        return;
    }
    raw.events.retain(|e| match e {
        egui::Event::Key { key, pressed, modifiers, .. }
            if modifiers.is_none() && matches!(key, Key::ArrowDown | Key::ArrowUp | Key::Enter | Key::Escape | Key::ArrowRight | Key::ArrowLeft) =>
        {
            if *pressed {
                m.keys.push(*key);
            }
            false
        }
        _ => true,
    });
}

/// After the Word tab's pass: gives back what `before` hid, takes over a menu WordCraft opened,
/// and draws the suite's menu and toolbar.
pub fn after(m: &mut WordMenus, app: &mut WordApp, ctx: &egui::Context) {
    if std::mem::take(&mut app.read_aloud_asked) {
        ctx.data_mut(|d| d.insert_temp(egui::Id::new(AI_ASK), READ_TOGGLE));
    }
    let sel = app.session.sel.clone();
    if let Some(prev) = m.saved.take() {
        let now = app.canvas.mini_dismissed.take();
        // Still the value `before` put there: the pass left it alone, so the old one comes back.
        app.canvas.mini_dismissed = if now.as_ref() == Some(&sel) { prev.filter(|p| *p == sel) } else { now };
    }
    // WordCraft opened its context menu in this pass: the suite's opens instead (its first pass is
    // a sizing pass, never shown). The equation strip keeps its own.
    if app.canvas.context_menu_open && app.session.math.is_none() {
        app.canvas.context_menu_open = false;
        let at = ctx
            .input(|i| (i.pointer.secondary_released() || i.pointer.secondary_pressed()).then(|| i.pointer.interact_pos()).flatten())
            .or_else(|| app.canvas.mini_anchor.map(|a| a.left_bottom() + vec2(0.0, 4.0)))
            .or_else(|| ctx.input(|i| i.pointer.latest_pos()))
            .unwrap_or_else(|| ctx.content_rect().center());
        m.menu = Some(Menu { at, born: ctx.cumulative_frame_nr(), rect: None, sub: None, sub_rect: None, hot: None, rects: Vec::new() });
        m.pop = None;
    }
    if m.menu.is_some() {
        show_menu(m, app, ctx);
    } else {
        show_toolbar(m, app, ctx);
    }
}

// ───────────────────────────── the menu ─────────────────────────────

fn rows(app: &WordApp, ctx: &egui::Context) -> Vec<Row> {
    let mut out = Vec::new();
    let s = &app.session;
    if let Some(issue) = app.canvas.context_issue.clone() {
        let spelling = issue.get("kind").and_then(|k| k.as_str()) == Some("spelling");
        let head = if spelling { "Possible spelling mistake".to_string() } else { issue.get("message").and_then(|m| m.as_str()).unwrap_or("").to_string() };
        out.push(Row::heading(head));
        let sugg: Vec<String> = issue.get("suggestions").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
        if sugg.is_empty() {
            out.push(Row::heading("(no suggestions)"));
        }
        for t in sugg {
            out.push(Row::plain(t.clone(), Ic::Spell, Act::Suggest(t)));
        }
        if spelling {
            out.push(cmd(ctx, "Ignore All", "review.ignoreAll", json!({}), Ic::Ignore));
            out.push(cmd(ctx, "Add to Dictionary", "review.addToDictionary", json!({}), Ic::Dict));
        }
        out.push(Row::rule());
    }
    out.push(cmd(ctx, "Cut", "edit.cut", json!({}), Ic::Cut));
    out.push(cmd(ctx, "Copy", "edit.copy", json!({}), Ic::Copy));
    out.push(cmd(ctx, "Paste", "edit.paste", json!({}), Ic::Paste));
    out.push(cmd(ctx, "Keep Text Only", "edit.pasteText", json!({}), Ic::PasteText));
    out.push(cmd(ctx, "Merge Formatting", "edit.pasteMerge", json!({}), Ic::Merge));
    out.push(cmd(ctx, "Paste Special…", "edit.pasteSpecial", json!({}), Ic::PasteSpecial));
    out.push(Row::rule());
    if let Some(syn) = app.canvas.context_synonyms.clone().and_then(|v| v.as_array().cloned()).filter(|a| !a.is_empty()) {
        let sub = syn.iter().filter_map(|x| x.as_str()).map(|w| Row::plain(w, Ic::None, Act::Synonym(w.to_string()))).collect();
        out.push(Row::submenu("Synonyms", Ic::Synonyms, sub));
    }
    out.push(cmd(ctx, "Font…", "ui.dialog", json!({"name": "font"}), Ic::Font));
    out.push(cmd(ctx, "Paragraph…", "ui.dialog", json!({"name": "paragraph"}), Ic::Para));
    out.push(cmd(ctx, "Link…", "ui.dialog", json!({"name": "link"}), Ic::Link));
    out.push(cmd(ctx, "New Comment", "review.newComment", json!({}), Ic::Comment));
    if !wordcraft_engine::cmd::fields::selected(s).is_empty() {
        out.push(Row::rule());
        out.push(cmd(ctx, "Update Field", "references.updateFields", json!({}), Ic::Field));
        out.push(cmd(ctx, "Edit Field…", "fields.setCode", json!({}), Ic::Field));
        out.push(cmd(ctx, "Toggle Field Codes", "fields.toggleCode", json!({}), Ic::Field));
    } else if wordcraft_engine::cmd::references::caret_in_toc(s) {
        out.push(Row::rule());
        out.push(cmd(ctx, "Update Field", "references.updateToc", json!({}), Ic::Toc));
        out.push(cmd(ctx, "Remove Table of Contents", "references.removeToc", json!({}), Ic::Toc));
    }
    let selected_object = wordcraft_engine::cmd::objects::selected(s).is_some();
    let in_cell = s.sel.focus.path.cell().is_some();
    if selected_object || in_cell {
        out.push(cmd(ctx, "View Alt Text…", "view.altTextPane", json!({"value": true}), Ic::Alt));
    }
    let picture = wordcraft_ui_egui::ribbon::has_picture_selected(s);
    let object = wordcraft_engine::cmd::objects::object_selection(s).is_some();
    if picture || object {
        out.push(Row::rule());
    }
    if picture {
        out.push(cmd(ctx, "Change Picture…", "ui.changePicture", json!({}), Ic::Picture));
        out.push(cmd(ctx, "Reset Picture", "picture.reset", json!({}), Ic::Picture));
        out.push(cmd(ctx, "Size and Crop…", "ui.tab", json!({"tab": "Picture Format"}), Ic::Crop));
        out.push(cmd(ctx, "Crop", "ui.crop", json!({}), Ic::Crop));
    }
    if picture || object {
        out.push(cmd(ctx, "Insert Caption…", "references.caption", json!({}), Ic::Caption));
    }
    if object {
        out.push(Row::submenu("Wrap Text", Ic::Wrap, wrap_rows(app, ctx)));
    }
    if craft::ui::runtime::commands::resolve(ctx, craft::keymap::CommandRef::new("shape.fill")).enabled {
        out.push(cmd(ctx, "Format Shape…", "view.formatShapePane", json!({"value": true}), Ic::Shape));
    }
    if in_cell {
        let pick = table_pick(s);
        out.push(Row::rule());
        out.push(Row::submenu(
            "Insert",
            Ic::TInsert,
            vec![
                cmd(ctx, "Insert Columns to the Left", "table.insertColumnLeft", json!({}), Ic::TInsert),
                cmd(ctx, "Insert Columns to the Right", "table.insertColumnRight", json!({}), Ic::TInsert),
                cmd(ctx, "Insert Rows Above", "table.insertRowAbove", json!({}), Ic::TInsert),
                cmd(ctx, "Insert Rows Below", "table.insertRowBelow", json!({}), Ic::TInsert),
            ],
        ));
        out.push(Row::submenu(
            "Delete",
            Ic::TDelete,
            vec![
                cmd(ctx, "Delete Cells", "table.deleteCells", json!({}), Ic::TDelete),
                cmd(ctx, "Delete Columns", "table.deleteColumn", json!({}), Ic::TDelete),
                cmd(ctx, "Delete Rows", "table.deleteRow", json!({}), Ic::TDelete),
                cmd(ctx, "Delete Table", "table.deleteTable", json!({}), Ic::TDelete),
            ],
        ));
        if pick == TablePick::Cell {
            out.push(cmd(ctx, "Split Cells", "table.split", json!({}), Ic::Split));
        }
        if matches!(pick, TablePick::Cells | TablePick::Rows | TablePick::Columns) {
            out.push(cmd(ctx, "Merge Cells", "table.merge", json!({}), Ic::MergeCells));
        }
        if matches!(pick, TablePick::Rows | TablePick::Columns | TablePick::Table) {
            out.push(cmd(ctx, "Distribute Rows", "table.distributeRows", json!({}), Ic::Distribute));
            out.push(cmd(ctx, "Distribute Columns", "table.distributeColumns", json!({}), Ic::Distribute));
        }
        if pick == TablePick::Table {
            out.push(Row::submenu(
                "AutoFit",
                Ic::AutoFit,
                vec![
                    cmd(ctx, "AutoFit Contents", "table.autofit", json!({"mode": "contents"}), Ic::AutoFit),
                    cmd(ctx, "AutoFit Window", "table.autofit", json!({"mode": "window"}), Ic::AutoFit),
                    cmd(ctx, "Fixed Column Width", "table.autofit", json!({"mode": "fixed"}), Ic::AutoFit),
                ],
            ));
        }
        out.push(cmd(ctx, "Text Direction", "table.textDirection", json!({}), Ic::Direction));
        if pick == TablePick::Table {
            out.push(cmd(ctx, "Insert Caption…", "references.caption", json!({}), Ic::Caption));
        }
        out.push(cmd(ctx, "Table Properties…", "table.properties", json!({}), Ic::Props));
    }
    // Ask AI on a selection (Settings › Ask AI › right-click menu).
    if !s.sel.is_collapsed() {
        ai_rows(ctx, &mut out);
    }
    out
}

/// The Ask AI rows (Settings › Ask AI › right-click menu), after a rule.
fn ai_rows(ctx: &egui::Context, out: &mut Vec<Row>) {
    if !ctx.data(|d| d.get_temp::<bool>(egui::Id::new(AI_ROWS))).unwrap_or(false) {
        return;
    }
    out.push(Row::rule());
    for (i, l) in AI_LABELS.iter().enumerate() {
        let mut r = Row::plain(*l, AI_ICONS[i], Act::Ai(i));
        if i == 0 {
            r.kind = Kind::Lead;
        }
        out.push(r);
    }
    if cfg!(all(unix, not(target_os = "macos"))) {
        out.push(Row { keys: "Ctrl+Shift+U".into(), ..Row::plain("Read aloud", Ic::Speaker, Act::Ai(READ)) });
    }
}

const AI_ICONS: [Ic; 5] = [Ic::Sparkle, Ic::Explain, Ic::Summary, Ic::Improve, Ic::Translate];

/// Wrap Text's styles, and Move with Text / Fix Position on Page, with the object's own marked.
fn wrap_rows(app: &WordApp, ctx: &egui::Context) -> Vec<Row> {
    use wordcraft_engine::cmd::objects::{moves_with_text, selected};
    use wordcraft_engine::doc::para::Wrap;
    let state = selected(&app.session).and_then(|(_, o)| o.frame().map(|(_, _, f)| (f.wrap, moves_with_text(f))));
    let styles = [
        ("In Line with Text", Wrap::Inline, "inline"),
        ("Square", Wrap::Square, "square"),
        ("Tight", Wrap::Tight, "tight"),
        ("Through", Wrap::Through, "through"),
        ("Top and Bottom", Wrap::TopAndBottom, "topAndBottom"),
        ("Behind Text", Wrap::BehindText, "behindText"),
        ("In Front of Text", Wrap::InFrontOfText, "inFrontOfText"),
    ];
    let mut out: Vec<Row> = styles
        .into_iter()
        .map(|(l, w, v)| Row { checked: state.is_some_and(|(sw, _)| sw == w), ..cmd(ctx, l, "arrange.wrap", json!({"wrap": v}), Ic::Wrap) })
        .collect();
    out.push(Row::rule());
    let with_text = state.filter(|(w, _)| *w != Wrap::Inline).map(|(_, m)| m);
    out.push(Row { checked: with_text == Some(true), ..cmd(ctx, "Move with Text", "arrange.moveWithText", json!({"value": true}), Ic::None) });
    out.push(Row { checked: with_text == Some(false), ..cmd(ctx, "Fix Position on Page", "arrange.moveWithText", json!({"value": false}), Ic::None) });
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TablePick {
    Cell,
    Cells,
    Rows,
    Columns,
    Table,
}

fn table_pick(s: &wordcraft_engine::Session) -> TablePick {
    if let Some(r) = s.cell_range()
        && let Some(t) = s.doc.table(r.story, &r.table)
    {
        let all_rows = r.rows == (0, t.rows.len().saturating_sub(1));
        let all_cols = r.cols == (0, t.cols().saturating_sub(1));
        return match (all_rows, all_cols) {
            (true, true) => TablePick::Table,
            (true, false) => TablePick::Columns,
            (false, true) => TablePick::Rows,
            _ if r.cells(t).len() > 1 => TablePick::Cells,
            _ => TablePick::Cell,
        };
    }
    match (s.sel.anchor.path.cell(), s.sel.focus.path.cell()) {
        (Some((ta, ra, ca)), Some((tb, rb, cb))) if ta == tb && (ra, ca) != (rb, cb) => TablePick::Cells,
        _ => TablePick::Cell,
    }
}

/// The menu's look: its fill, edge, hover fill and text colours, light or dark.
struct Look {
    fill: Color32,
    edge: Color32,
    hover: Color32,
    text: Color32,
    weak: Color32,
    dark: bool,
}

fn look(ctx: &egui::Context) -> Look {
    let dark = ctx.global_style().visuals.dark_mode;
    if dark {
        Look { fill: Color32::from_rgb(40, 40, 46), edge: Color32::from_white_alpha(22), hover: Color32::from_rgb(58, 54, 72), text: Color32::from_rgb(236, 236, 240), weak: Color32::from_rgb(150, 150, 160), dark }
    } else {
        Look { fill: Color32::WHITE, edge: Color32::from_black_alpha(20), hover: Color32::from_rgb(243, 240, 252), text: Color32::from_rgb(32, 33, 36), weak: Color32::from_rgb(118, 120, 128), dark }
    }
}

fn frame(l: &Look) -> egui::Frame {
    egui::Frame::new()
        .fill(l.fill)
        .stroke(Stroke::new(1.0, l.edge))
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(egui::Margin::same(6))
        .shadow(Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(if l.dark { 110 } else { 46 }) })
}

/// Draws the open menu from `list`: `Some(Some(act))` for a pick, `Some(None)` when it closed.
fn show_list(m: &mut WordMenus, list: &[Row], ctx: &egui::Context) -> Option<Option<Act>> {
    let l = look(ctx);
    let Some(menu) = m.menu.as_mut() else { return Some(None) };
    let mut picked: Option<Act> = None;
    let mut close = false;
    // Keys: Up/Down walk the rows, Enter runs one, Right opens its submenu, Escape closes.
    let items: Vec<usize> = list.iter().enumerate().filter(|(_, r)| r.is_item()).map(|(i, _)| i).collect();
    for k in std::mem::take(&mut m.keys) {
        let at = menu.hot.and_then(|h| items.iter().position(|&i| i == h));
        match k {
            Key::Escape | Key::ArrowLeft if menu.sub.is_some() => menu.sub = None,
            Key::Escape => close = true,
            Key::ArrowRight => {
                if let Some(h) = menu.hot
                    && !list[h].sub.is_empty()
                    && let Some(r) = menu.rects.get(h)
                {
                    menu.sub = Some((h, *r));
                }
            }
            Key::ArrowDown => menu.hot = items.get(at.map_or(0, |a| (a + 1) % items.len().max(1))).copied(),
            Key::ArrowUp => menu.hot = items.get(at.map_or(items.len().saturating_sub(1), |a| (a + items.len() - 1) % items.len().max(1))).copied(),
            Key::Enter => {
                if let Some(h) = menu.hot {
                    if list[h].sub.is_empty() {
                        picked = Some(list[h].act.clone());
                    } else if let Some(r) = menu.rects.get(h) {
                        menu.sub = Some((h, *r));
                    }
                }
            }
            _ => {}
        }
    }
    let area = egui::Area::new(egui::Id::new("craft_suite_ctx_menu")).order(egui::Order::Foreground).fixed_pos(menu.at).constrain(true).show(ctx, |ui| {
        frame(&l).show(ui, |ui| {
            ui.set_width(MENU_W);
            ui.spacing_mut().item_spacing.y = 0.0;
            menu.rects.clear();
            for (i, row) in list.iter().enumerate() {
                let r = draw_row(ui, row, &l, menu.hot == Some(i) || menu.sub.is_some_and(|(s, _)| s == i));
                menu.rects.push(r.as_ref().map_or(Rect::NOTHING, |r| r.rect));
                if let Some(r) = r {
                    if r.hovered() {
                        menu.hot = Some(i);
                        if row.sub.is_empty() {
                            menu.sub = None;
                        } else {
                            menu.sub = Some((i, r.rect));
                        }
                    }
                    if r.clicked() && row.enabled {
                        if row.sub.is_empty() {
                            picked = Some(row.act.clone());
                        } else {
                            menu.sub = Some((i, r.rect));
                        }
                    }
                }
            }
        });
    });
    menu.rect = Some(area.response.rect);
    // The open submenu, beside its row.
    menu.sub_rect = None;
    if let Some((i, row_rect)) = menu.sub
        && let Some(row) = list.get(i)
    {
        let right = row_rect.right() + 10.0;
        let fits = right + MENU_W < ctx.content_rect().right();
        let (pos, pivot) = if fits { (pos2(right, row_rect.top() - 6.0), egui::Align2::LEFT_TOP) } else { (pos2(row_rect.left() - 10.0, row_rect.top() - 6.0), egui::Align2::RIGHT_TOP) };
        let sub = egui::Area::new(egui::Id::new("craft_suite_ctx_sub")).order(egui::Order::Foreground).fixed_pos(pos).pivot(pivot).constrain(true).show(ctx, |ui| {
            frame(&l).show(ui, |ui| {
                ui.set_width(MENU_W - 40.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                for r in &row.sub {
                    if let Some(resp) = draw_row(ui, r, &l, false)
                        && resp.clicked()
                        && r.enabled
                    {
                        picked = Some(r.act.clone());
                    }
                }
            });
        });
        menu.sub_rect = Some(sub.response.rect);
        ctx.move_to_top(sub.response.layer_id);
    }
    // A press anywhere else closes it (not the press that opened it).
    let pressed_outside = ctx.input(|i| {
        (i.pointer.any_pressed()) && i.pointer.interact_pos().is_some_and(|p| !menu.rect.is_some_and(|r| r.contains(p)) && !menu.sub_rect.is_some_and(|r| r.contains(p)))
    });
    if pressed_outside && ctx.cumulative_frame_nr() > menu.born {
        close = true;
    }
    if let Some(act) = picked {
        m.menu = None;
        return Some(Some(act));
    }
    if close {
        m.menu = None;
        return Some(None);
    }
    None
}

fn show_menu(m: &mut WordMenus, app: &mut WordApp, ctx: &egui::Context) {
    let list = rows(app, ctx);
    match show_list(m, &list, ctx) {
        Some(Some(act)) => run(app, ctx, act),
        Some(None) => {
            app.canvas.focus_page(ctx);
        }
        None => {}
    }
}

fn run(app: &mut WordApp, ctx: &egui::Context, act: Act) {
    match act {
        Act::None => {}
        Act::Cmd(id, params) => {
            let _ = app.run(id, params);
        }
        Act::Suggest(t) => {
            let _ = app.run("review.applySuggestion", json!({"text": t}));
        }
        Act::Synonym(w) => {
            let _ = app.run("select.word", json!({}));
            let (a, b) = app.session.sel.ordered();
            let trimmed = app.session.doc.para_at(&a).and_then(|p| p.text.get(a.off..b.off)).map(|t| t.trim_end().len()).unwrap_or(0);
            let end = wordcraft_engine::doc::Pos { off: a.off + trimmed, ..b };
            app.session.set_selection(wordcraft_engine::Selection { anchor: a, focus: end });
            let _ = app.run("text.insert", json!({"text": w, "raw": true}));
        }
        Act::Dialog(..) | Act::Ignore(_) | Act::Grid(_) | Act::Guide(_) => {}
        Act::Ai(i) => {
            ctx.data_mut(|d| d.insert_temp(egui::Id::new(AI_ASK), i));
        }
    }
    app.canvas.focus_page(ctx);
    ctx.request_repaint();
}

/// One row; `None` for a rule or heading.
fn draw_row(ui: &mut Ui, row: &Row, l: &Look, hot: bool) -> Option<egui::Response> {
    let w = ui.available_width();
    match row.kind {
        Kind::Rule => {
            let (r, _) = ui.allocate_exact_size(vec2(w, 9.0), Sense::hover());
            ui.painter().hline(r.x_range().shrink(8.0), r.center().y, Stroke::new(1.0, l.edge));
            return None;
        }
        Kind::Heading => {
            let (r, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
            ui.painter().text(pos2(r.left() + 12.0, r.center().y), egui::Align2::LEFT_CENTER, &row.label, egui::FontId::proportional(12.5), l.weak);
            return None;
        }
        _ => {}
    }
    let (rect, resp) = ui.allocate_exact_size(vec2(w, ROW_H), if row.enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let fill_rect = rect.shrink2(vec2(0.0, 1.0));
    if row.kind == Kind::Lead {
        let t = if resp.hovered() || hot { 0.24 } else { 0.13 };
        p.rect_filled(fill_rect, CornerRadius::same(8), PURPLE.gamma_multiply(t));
    } else if (resp.hovered() || hot) && row.enabled {
        p.rect_filled(fill_rect, CornerRadius::same(8), l.hover);
    }
    let fade = if row.enabled { 1.0 } else { 0.38 };
    let c = pos2(rect.left() + 18.0, rect.center().y);
    if row.checked {
        // A checked row (a radio mark): a soft dot behind the icon, or a check without one.
        p.circle_filled(c, 10.0, PURPLE.gamma_multiply(0.16));
        if row.icon == Ic::None {
            check(p, c, PURPLE);
        }
    }
    row.icon.draw(p, c, l, fade);
    let font = egui::FontId::proportional(14.0);
    let text = if row.enabled { l.text } else { l.weak.gamma_multiply(0.8) };
    let tc = if row.kind == Kind::Lead { if l.dark { Color32::from_rgb(190, 170, 255) } else { Color32::from_rgb(98, 52, 220) } } else { text };
    p.text(pos2(rect.left() + 40.0, rect.center().y), egui::Align2::LEFT_CENTER, &row.label, font, tc);
    if !row.sub.is_empty() || row.kind == Kind::Lead {
        let x = rect.right() - 14.0;
        let s = Stroke::new(1.6, if row.kind == Kind::Lead { tc } else { l.weak });
        p.line_segment([pos2(x - 2.5, rect.center().y - 4.5), pos2(x + 2.0, rect.center().y)], s);
        p.line_segment([pos2(x + 2.0, rect.center().y), pos2(x - 2.5, rect.center().y + 4.5)], s);
    } else if !row.keys.is_empty() {
        p.text(pos2(rect.right() - 10.0, rect.center().y), egui::Align2::RIGHT_CENTER, &row.keys, egui::FontId::proportional(12.5), l.weak.gamma_multiply(fade.max(0.6)));
    }
    Some(resp)
}

// ───────────────────────────── the icons ─────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ic {
    None,
    Cut,
    Copy,
    Paste,
    PasteText,
    Merge,
    PasteSpecial,
    Font,
    Para,
    Link,
    Comment,
    Synonyms,
    Spell,
    Ignore,
    Dict,
    Field,
    Toc,
    Alt,
    Picture,
    Crop,
    Caption,
    Wrap,
    Shape,
    TInsert,
    TDelete,
    Split,
    MergeCells,
    Distribute,
    AutoFit,
    Direction,
    Props,
    Sparkle,
    Explain,
    Summary,
    Improve,
    Translate,
    Speaker,
}

fn st(c: Color32, fade: f32) -> Stroke {
    Stroke::new(1.6, c.gamma_multiply(fade))
}

fn check(p: &egui::Painter, c: Pos2, col: Color32) {
    let s = Stroke::new(1.8, col);
    p.line_segment([c + vec2(-4.5, 0.5), c + vec2(-1.5, 3.5)], s);
    p.line_segment([c + vec2(-1.5, 3.5), c + vec2(4.5, -3.5)], s);
}

fn clipboard(p: &egui::Painter, c: Pos2, col: Color32, fade: f32) -> Rect {
    let body = Rect::from_center_size(c + vec2(0.0, 1.0), vec2(12.0, 14.0));
    p.rect_stroke(body, 2.0, st(col, fade), StrokeKind::Middle);
    p.rect_filled(Rect::from_center_size(body.center_top(), vec2(6.0, 3.5)), 1.5, col.gamma_multiply(fade));
    body
}

fn grid(p: &egui::Painter, c: Pos2, col: Color32, fade: f32) -> Rect {
    let r = Rect::from_center_size(c, vec2(14.0, 12.0));
    let s = Stroke::new(1.3, col.gamma_multiply(fade));
    p.rect_stroke(r, 2.0, s, StrokeKind::Middle);
    p.hline(r.x_range(), r.center().y, s);
    p.vline(r.center().x, r.y_range(), s);
    r
}

fn sparkle(p: &egui::Painter, c: Pos2, r: f32, col: Color32) {
    let k = r * 0.28;
    let pts = vec![c + vec2(0.0, -r), c + vec2(k, -k), c + vec2(r, 0.0), c + vec2(k, k), c + vec2(0.0, r), c + vec2(-k, k), c + vec2(-r, 0.0), c + vec2(-k, -k)];
    p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
}

impl Ic {
    fn draw(self, p: &egui::Painter, c: Pos2, l: &Look, fade: f32) {
        let txt = |s: &str, size: f32, col: Color32, at: Pos2| {
            p.text(at, egui::Align2::CENTER_CENTER, s, egui::FontId::proportional(size), col.gamma_multiply(fade));
        };
        match self {
            Ic::None => {}
            Ic::Cut => {
                let s = st(RED, fade);
                p.circle_stroke(c + vec2(-3.5, 4.5), 2.4, s);
                p.circle_stroke(c + vec2(3.5, 4.5), 2.4, s);
                p.line_segment([c + vec2(-2.2, 2.6), c + vec2(4.0, -7.0)], s);
                p.line_segment([c + vec2(2.2, 2.6), c + vec2(-4.0, -7.0)], s);
            }
            Ic::Copy => {
                let s = st(BLUE, fade);
                p.rect_stroke(Rect::from_center_size(c + vec2(-2.0, -2.0), vec2(10.0, 11.0)), 2.0, s, StrokeKind::Middle);
                let front = Rect::from_center_size(c + vec2(2.5, 2.5), vec2(10.0, 11.0));
                p.rect(front, 2.0, l.fill, s, StrokeKind::Middle);
            }
            Ic::Paste => {
                let b = clipboard(p, c, ORANGE, fade);
                p.rect_filled(b.shrink(3.0).translate(vec2(0.0, 1.0)), 1.0, ORANGE.gamma_multiply(0.25 * fade));
            }
            Ic::PasteText => {
                clipboard(p, c, TEAL, fade);
                txt("A", 9.5, TEAL, c + vec2(0.0, 2.0));
            }
            Ic::Merge => {
                clipboard(p, c, GREEN, fade);
                p.circle_filled(c + vec2(0.0, 2.5), 2.6, PINK.gamma_multiply(fade));
            }
            Ic::PasteSpecial => {
                clipboard(p, c, AMBER, fade);
                sparkle(p, c + vec2(0.0, 2.0), 4.0, PURPLE.gamma_multiply(fade));
            }
            Ic::Font => {
                txt("A", 15.0, RED, c + vec2(0.0, -1.0));
                p.hline((c.x - 6.0)..=(c.x + 6.0), c.y + 7.0, Stroke::new(2.0, RED.gamma_multiply(fade)));
            }
            Ic::Para => {
                let s = st(INDIGO, fade);
                for (i, dx) in [(0, 0.0), (1, 3.0), (2, 3.0), (3, 0.0)] {
                    let y = c.y - 5.0 + i as f32 * 3.4;
                    p.hline((c.x - 6.0 + dx)..=(c.x + 6.0), y, s);
                }
            }
            Ic::Link => {
                let s = st(BLUE, fade);
                p.rect_stroke(Rect::from_center_size(c + vec2(-3.0, 0.0), vec2(9.0, 6.0)), 3.0, s, StrokeKind::Middle);
                p.rect_stroke(Rect::from_center_size(c + vec2(3.0, 0.0), vec2(9.0, 6.0)), 3.0, s, StrokeKind::Middle);
            }
            Ic::Comment => {
                let r = Rect::from_center_size(c + vec2(0.0, -1.0), vec2(14.0, 10.0));
                p.rect(r, 3.0, AMBER.gamma_multiply(0.25 * fade), st(AMBER, fade), StrokeKind::Middle);
                p.line_segment([r.left_bottom() + vec2(3.0, 0.0), r.left_bottom() + vec2(2.0, 4.0)], st(AMBER, fade));
                p.line_segment([r.left_bottom() + vec2(2.0, 4.0), r.left_bottom() + vec2(7.0, 0.0)], st(AMBER, fade));
            }
            Ic::Synonyms => {
                txt("A", 12.0, TEAL, c + vec2(-3.0, -1.0));
                txt("a", 10.0, PINK, c + vec2(4.0, 1.5));
            }
            Ic::Spell => check(p, c, GREEN.gamma_multiply(fade)),
            Ic::Ignore => {
                p.circle_stroke(c, 6.0, st(GREY, fade));
                p.line_segment([c + vec2(-4.2, 4.2), c + vec2(4.2, -4.2)], st(GREY, fade));
            }
            Ic::Dict => {
                let r = Rect::from_center_size(c, vec2(11.0, 14.0));
                p.rect(r, 1.5, INDIGO.gamma_multiply(0.2 * fade), st(INDIGO, fade), StrokeKind::Middle);
                p.hline((c.x - 2.5)..=(c.x + 2.5), c.y, st(GREEN, fade));
                p.vline(c.x, (c.y - 2.5)..=(c.y + 2.5), st(GREEN, fade));
            }
            Ic::Field => txt("{ }", 12.0, BLUE, c),
            Ic::Toc => {
                for i in 0..3 {
                    let y = c.y - 4.0 + i as f32 * 4.0;
                    p.hline((c.x - 6.0 + i as f32 * 1.5)..=(c.x + 2.0), y, st(INDIGO, fade));
                    p.circle_filled(pos2(c.x + 5.0, y), 1.0, INDIGO.gamma_multiply(fade));
                }
            }
            Ic::Alt | Ic::Picture => {
                let col = if self == Ic::Alt { TEAL } else { GREEN };
                let r = Rect::from_center_size(c, vec2(14.0, 11.0));
                p.rect_stroke(r, 2.0, st(col, fade), StrokeKind::Middle);
                p.add(egui::Shape::convex_polygon(vec![r.left_bottom() + vec2(1.5, -1.5), r.center() + vec2(-1.0, 0.0), r.right_bottom() + vec2(-1.5, -1.5)], col.gamma_multiply(0.7 * fade), Stroke::NONE));
                p.circle_filled(r.right_top() + vec2(-3.5, 3.5), 1.6, AMBER.gamma_multiply(fade));
            }
            Ic::Crop => {
                let s = st(ORANGE, fade);
                p.line_segment([c + vec2(-4.0, -7.0), c + vec2(-4.0, 4.0)], s);
                p.line_segment([c + vec2(-4.0, 4.0), c + vec2(7.0, 4.0)], s);
                p.line_segment([c + vec2(-7.0, -4.0), c + vec2(4.0, -4.0)], s);
                p.line_segment([c + vec2(4.0, -4.0), c + vec2(4.0, 7.0)], s);
            }
            Ic::Caption => {
                let r = Rect::from_center_size(c + vec2(0.0, -2.0), vec2(13.0, 8.0));
                p.rect_stroke(r, 1.5, st(BLUE, fade), StrokeKind::Middle);
                p.hline((c.x - 6.0)..=(c.x + 3.0), c.y + 5.5, st(BLUE, fade));
            }
            Ic::Wrap => {
                p.rect_filled(Rect::from_center_size(c, vec2(6.0, 6.0)), 1.0, TEAL.gamma_multiply(fade));
                for y in [-6.0, 6.0] {
                    p.hline((c.x - 7.0)..=(c.x + 7.0), c.y + y, st(GREY, fade));
                }
                p.vline(c.x - 6.5, (c.y - 2.0)..=(c.y + 2.0), st(GREY, fade));
                p.vline(c.x + 6.5, (c.y - 2.0)..=(c.y + 2.0), st(GREY, fade));
            }
            Ic::Shape => {
                p.rect_filled(Rect::from_center_size(c + vec2(-2.0, 2.0), vec2(9.0, 9.0)), 1.5, BLUE.gamma_multiply(0.8 * fade));
                p.circle_filled(c + vec2(3.0, -2.5), 4.5, PINK.gamma_multiply(0.85 * fade));
            }
            Ic::TInsert => {
                grid(p, c + vec2(-1.5, 0.0), GREY, fade);
                p.circle_filled(c + vec2(5.0, 5.0), 4.0, GREEN.gamma_multiply(fade));
                p.hline((c.x + 3.0)..=(c.x + 7.0), c.y + 5.0, Stroke::new(1.4, Color32::WHITE));
                p.vline(c.x + 5.0, (c.y + 3.0)..=(c.y + 7.0), Stroke::new(1.4, Color32::WHITE));
            }
            Ic::TDelete => {
                grid(p, c + vec2(-1.5, 0.0), GREY, fade);
                p.circle_filled(c + vec2(5.0, 5.0), 4.0, RED.gamma_multiply(fade));
                p.hline((c.x + 3.0)..=(c.x + 7.0), c.y + 5.0, Stroke::new(1.4, Color32::WHITE));
            }
            Ic::Split => {
                let r = grid(p, c, BLUE, fade);
                p.vline(r.center().x, r.y_range(), Stroke::new(2.0, ORANGE.gamma_multiply(fade)));
            }
            Ic::MergeCells => {
                let r = Rect::from_center_size(c, vec2(14.0, 12.0));
                p.rect_stroke(r, 2.0, st(BLUE, fade), StrokeKind::Middle);
                p.line_segment([c + vec2(-4.0, 0.0), c + vec2(-1.0, 0.0)], st(ORANGE, fade));
                p.line_segment([c + vec2(4.0, 0.0), c + vec2(1.0, 0.0)], st(ORANGE, fade));
            }
            Ic::Distribute => {
                let s = st(TEAL, fade);
                for y in [-5.0, 0.0, 5.0] {
                    p.hline((c.x - 6.0)..=(c.x + 6.0), c.y + y, s);
                }
            }
            Ic::AutoFit => {
                grid(p, c, INDIGO, fade);
            }
            Ic::Direction => {
                let s = st(PURPLE, fade);
                p.vline(c.x, (c.y - 6.0)..=(c.y + 6.0), s);
                p.line_segment([c + vec2(-3.0, 3.0), c + vec2(0.0, 6.0)], s);
                p.line_segment([c + vec2(3.0, 3.0), c + vec2(0.0, 6.0)], s);
                txt("A", 9.0, PURPLE, c + vec2(-5.0, -3.0));
            }
            Ic::Props => {
                p.circle_stroke(c, 5.0, st(GREY, fade));
                p.circle_filled(c, 2.0, GREY.gamma_multiply(fade));
                for i in 0..6 {
                    let a = i as f32 * std::f32::consts::TAU / 6.0;
                    let d = vec2(a.cos(), a.sin());
                    p.line_segment([c + d * 5.0, c + d * 7.5], Stroke::new(2.0, GREY.gamma_multiply(fade)));
                }
            }
            Ic::Sparkle => {
                sparkle(p, c + vec2(-1.5, 1.5), 6.0, PURPLE.gamma_multiply(fade));
                sparkle(p, c + vec2(5.5, -5.0), 3.2, BLUE.gamma_multiply(fade));
            }
            Ic::Explain => {
                let s = st(PURPLE, fade);
                p.circle_stroke(c, 7.0, s);
                p.line_segment([c + vec2(-4.0, 5.5), c + vec2(-7.0, 8.5)], s);
                for dx in [-3.0, 0.0, 3.0] {
                    p.circle_filled(c + vec2(dx, 0.0), 1.1, TEAL.gamma_multiply(fade));
                }
            }
            Ic::Summary => {
                let plum = Color32::from_rgb(142, 36, 120);
                let s = st(plum, fade);
                p.rect_stroke(Rect::from_center_size(c + vec2(-2.5, -2.0), vec2(10.0, 12.0)), 1.5, s, StrokeKind::Middle);
                let front = Rect::from_center_size(c + vec2(2.5, 2.5), vec2(10.0, 12.0));
                p.rect(front, 1.5, l.fill, s, StrokeKind::Middle);
                for dy in [-2.5, 0.5, 3.5] {
                    p.hline(front.x_range().shrink(2.5), front.center().y + dy, Stroke::new(1.2, plum.gamma_multiply(fade)));
                }
            }
            Ic::Improve => {
                let d = vec2(0.707, -0.707);
                let n = vec2(0.707, 0.707);
                let a = c - d * 7.0;
                let b = c + d * 6.0;
                p.add(egui::Shape::convex_polygon(vec![a + d * 3.0 + n * 2.6, b + n * 2.6, b - n * 2.6, a + d * 3.0 - n * 2.6], ORANGE.gamma_multiply(fade), Stroke::NONE));
                p.add(egui::Shape::convex_polygon(vec![a, a + d * 3.0 + n * 2.6, a + d * 3.0 - n * 2.6], Color32::from_rgb(90, 60, 40).gamma_multiply(fade), Stroke::NONE));
                p.line_segment([b + n * 2.6, b - n * 2.6], Stroke::new(2.0, Color32::from_rgb(230, 90, 90).gamma_multiply(fade)));
            }
            Ic::Translate => {
                txt("A", 14.0, BLUE, c + vec2(-3.0, -2.0));
                txt("a", 11.0, l.text, c + vec2(4.5, 4.0));
            }
            Ic::Speaker => {
                let col = PURPLE.gamma_multiply(fade);
                p.add(egui::Shape::convex_polygon(vec![c + vec2(-7.0, -2.5), c + vec2(-4.0, -2.5), c + vec2(0.0, -6.0), c + vec2(0.0, 6.0), c + vec2(-4.0, 2.5), c + vec2(-7.0, 2.5)], col, Stroke::NONE));
                let s = Stroke::new(1.5, col);
                for r in [3.5, 6.5] {
                    let pts: Vec<Pos2> = (0..=8).map(|i| {
                        let a = -0.9 + 1.8 * i as f32 / 8.0;
                        c + vec2(1.0 + r * a.cos(), r * a.sin())
                    }).collect();
                    p.add(egui::Shape::line(pts, s));
                }
            }
        }
    }
}

// ───────────────────────────── the toolbar ─────────────────────────────

const BTN: f32 = 28.0;

fn show_toolbar(m: &mut WordMenus, app: &mut WordApp, ctx: &egui::Context) {
    let shown = app.ui.mini_toolbar && wordcraft_ui_egui::mini_toolbar::visible(app);
    let Some(anchor) = app.canvas.mini_anchor.filter(|_| shown) else {
        m.pop = None;
        m.bar = None;
        return;
    };
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        app.canvas.mini_dismissed = Some(app.session.sel.clone());
        m.pop = None;
        return;
    }
    let l = look(ctx);
    let st = wordcraft_engine::cmd::format::state(&app.session);
    let h = m.bar.map_or(84.0, |r| r.height());
    let above = anchor.top() - h - 10.0 > ctx.content_rect().top() + 40.0;
    let (pos, pivot) = if above { (anchor.left_top() - vec2(0.0, 10.0), egui::Align2::LEFT_BOTTOM) } else { (anchor.left_bottom() + vec2(0.0, 10.0), egui::Align2::LEFT_TOP) };
    let mut todo: Vec<(&'static str, Value)> = Vec::new();
    let mut open: Option<(Pop, Rect)> = None;
    let area = egui::Area::new(egui::Id::new("craft_suite_mini_bar")).order(egui::Order::Foreground).fixed_pos(pos).pivot(pivot).constrain(true).show(ctx, |ui| {
        let mut fr = frame(&l);
        fr.inner_margin = egui::Margin::same(5);
        fr.show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 3.0);
            ui.horizontal(|ui| {
                let font = st.get("font").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let r = drop_box(ui, &l, if font.is_empty() { "Font" } else { &font }, 150.0, m.pop.is_some_and(|(p, _)| p == Pop::Font));
                if r.clicked() {
                    open = Some((Pop::Font, r.rect));
                }
                let size = st.get("size").and_then(|v| v.as_f64()).map(num).unwrap_or_default();
                let r = drop_box(ui, &l, &size, 58.0, m.pop.is_some_and(|(p, _)| p == Pop::Size));
                if r.clicked() {
                    open = Some((Pop::Size, r.rect));
                    m.size_text = size.clone();
                }
                gap(ui, &l);
                for (id, g) in [("format.growFont", Glyph::Grow), ("format.shrinkFont", Glyph::Shrink)] {
                    if tool(ui, ctx, &l, id, g, false).clicked() {
                        todo.push((id, json!({})));
                    }
                }
            });
            ui.horizontal(|ui| {
                let flag = |k: &str| st.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
                for (id, key, g) in [
                    ("format.bold", "bold", Glyph::Bold),
                    ("format.italic", "italic", Glyph::Italic),
                    ("format.underline", "underline", Glyph::Underline),
                    ("format.strikethrough", "strike", Glyph::Strike),
                    ("format.subscript", "subscript", Glyph::Sub),
                    ("format.superscript", "superscript", Glyph::Sup),
                ] {
                    if tool(ui, ctx, &l, id, g, flag(key)).clicked() {
                        todo.push((id, json!({})));
                    }
                }
                gap(ui, &l);
                let hl = wordcraft_engine::doc::props::Highlight::from_ooxml(&app.canvas.last_highlight);
                let hl_col = hl.rgb().map_or(Color32::from_rgb(255, 235, 59), |c| Color32::from_rgb(c.0, c.1, c.2));
                let (main, arrow) = split(ui, ctx, &l, "format.highlight", Glyph::Highlight(hl_col));
                if main.clicked() {
                    let c = if app.canvas.last_highlight.is_empty() { "yellow".to_string() } else { app.canvas.last_highlight.clone() };
                    todo.push(("format.highlight", json!({"color": c})));
                }
                if arrow.clicked() {
                    open = Some((Pop::Highlight, arrow.rect.union(main.rect)));
                }
                let fc = hex_color(&app.canvas.last_font_color).unwrap_or(RED);
                let (main, arrow) = split(ui, ctx, &l, "format.color", Glyph::FontColor(fc));
                if main.clicked() {
                    let c = if app.canvas.last_font_color.is_empty() { "C00000".to_string() } else { app.canvas.last_font_color.clone() };
                    todo.push(("format.color", json!({"color": c})));
                }
                if arrow.clicked() {
                    open = Some((Pop::Color, arrow.rect.union(main.rect)));
                }
                gap(ui, &l);
                for (id, g) in [("para.alignLeft", Glyph::Align(0)), ("para.alignCenter", Glyph::Align(1)), ("para.alignRight", Glyph::Align(2)), ("para.justify", Glyph::Align(3))] {
                    let on = craft::ui::runtime::commands::resolve(ctx, craft::keymap::CommandRef::new(id)).checked.unwrap_or(false);
                    if tool(ui, ctx, &l, id, g, on).clicked() {
                        todo.push((id, json!({})));
                    }
                }
                gap(ui, &l);
                let (main, arrow) = split(ui, ctx, &l, "para.bullets", Glyph::Bullets);
                if main.clicked() {
                    todo.push(("para.bullets", json!({})));
                }
                if arrow.clicked() {
                    open = Some((Pop::Bullets, arrow.rect.union(main.rect)));
                }
                let (main, arrow) = split(ui, ctx, &l, "para.numbering", Glyph::Numbering);
                if main.clicked() {
                    todo.push(("para.numbering", json!({})));
                }
                if arrow.clicked() {
                    open = Some((Pop::Numbering, arrow.rect.union(main.rect)));
                }
            });
        });
    });
    let bar = area.response.rect;
    m.bar = Some(bar);
    if let Some(o) = open {
        m.pop = if m.pop.is_some_and(|(p, _)| p == o.0) { None } else { Some(o) };
        if m.pop.is_some_and(|(p, _)| p == Pop::Font) {
            m.font_query.clear();
        }
    }
    let mut pop_rect = None;
    if let Some((pop, at)) = m.pop {
        let (rect, picked) = show_pop(m, app, ctx, &l, pop, at);
        pop_rect = Some(rect);
        if let Some(p) = picked {
            todo.push(p);
            m.pop = None;
        }
    }
    // A press outside the list closes it.
    if m.pop.is_some()
        && open.is_none()
        && ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !pop_rect.is_some_and(|r| r.contains(p)) && !bar.contains(p)))
    {
        m.pop = None;
    }
    for (id, params) in todo {
        if let Some(c) = params.get("color").and_then(|c| c.as_str()) {
            if id == "format.highlight" && c != "none" {
                app.canvas.last_highlight = c.to_string();
            } else if id == "format.color" && c != "auto" {
                app.canvas.last_font_color = c.to_string();
            }
        }
        let _ = app.run(id, params);
        ctx.request_repaint();
    }
}

fn num(v: f64) -> String {
    if (v - v.round()).abs() < 0.01 { format!("{}", v.round() as i64) } else { format!("{v:.1}") }
}

fn hex_color(s: &str) -> Option<Color32> {
    let s = s.trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

fn gap(ui: &mut Ui, l: &Look) {
    let (r, _) = ui.allocate_exact_size(vec2(7.0, BTN), Sense::hover());
    ui.painter().vline(r.center().x, r.y_range().shrink(5.0), Stroke::new(1.0, l.edge));
}

fn drop_box(ui: &mut Ui, l: &Look, text: &str, w: f32, open: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(w, BTN), Sense::click());
    let p = ui.painter();
    let fill = if open || resp.hovered() { l.hover } else if l.dark { Color32::from_white_alpha(8) } else { Color32::from_black_alpha(6) };
    p.rect(r, CornerRadius::same(7), fill, Stroke::new(1.0, if open { PURPLE.gamma_multiply(0.6) } else { l.edge }), StrokeKind::Inside);
    let clip = p.with_clip_rect(r.shrink2(vec2(8.0, 0.0)).with_max_x(r.right() - 18.0));
    clip.text(pos2(r.left() + 9.0, r.center().y), egui::Align2::LEFT_CENTER, text, egui::FontId::proportional(13.5), l.text);
    caret(p, pos2(r.right() - 10.0, r.center().y), l.weak);
    resp
}

fn caret(p: &egui::Painter, c: Pos2, col: Color32) {
    let s = Stroke::new(1.4, col);
    p.line_segment([c + vec2(-3.0, -1.5), c + vec2(0.0, 1.5)], s);
    p.line_segment([c + vec2(0.0, 1.5), c + vec2(3.0, -1.5)], s);
}

#[derive(Clone, Copy)]
enum Glyph {
    Grow,
    Shrink,
    Bold,
    Italic,
    Underline,
    Strike,
    Sub,
    Sup,
    Highlight(Color32),
    FontColor(Color32),
    Align(u8),
    Bullets,
    Numbering,
}

fn tool(ui: &mut Ui, ctx: &egui::Context, l: &Look, id: &str, g: Glyph, on: bool) -> egui::Response {
    let rc = craft::ui::runtime::commands::resolve(ctx, craft::keymap::CommandRef::new(id));
    let (r, resp) = ui.allocate_exact_size(vec2(BTN, BTN), if rc.enabled { Sense::click() } else { Sense::hover() });
    button_bg(ui, l, r, &resp, on);
    glyph(ui.painter(), r.center(), g, l, on, if rc.enabled { 1.0 } else { 0.4 });
    let tip = match rc.chord_text.as_deref() {
        Some(k) => format!("{} ({k})", rc.label),
        None => rc.label.to_string(),
    };
    resp.on_hover_text(tip)
}

/// A button with a ▾ beside it: (the button, the arrow).
fn split(ui: &mut Ui, ctx: &egui::Context, l: &Look, id: &str, g: Glyph) -> (egui::Response, egui::Response) {
    let main = tool(ui, ctx, l, id, g, false);
    let prev = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = 0.0;
    let (r, arrow) = ui.allocate_exact_size(vec2(14.0, BTN), Sense::click());
    ui.spacing_mut().item_spacing.x = prev;
    button_bg(ui, l, r, &arrow, false);
    caret(ui.painter(), r.center(), l.weak);
    (main, arrow)
}

fn button_bg(ui: &Ui, l: &Look, r: Rect, resp: &egui::Response, on: bool) {
    if on {
        ui.painter().rect_filled(r, CornerRadius::same(7), PURPLE.gamma_multiply(if resp.hovered() { 0.26 } else { 0.17 }));
    } else if resp.hovered() {
        ui.painter().rect_filled(r, CornerRadius::same(7), l.hover);
    }
}

fn glyph(p: &egui::Painter, c: Pos2, g: Glyph, l: &Look, on: bool, fade: f32) {
    let ink = if on { if l.dark { Color32::from_rgb(196, 176, 255) } else { Color32::from_rgb(98, 52, 220) } } else { l.text }.gamma_multiply(fade);
    let job = |text: &str, size: f32, f: &dyn Fn(&mut egui::TextFormat)| {
        let mut fmt = egui::TextFormat { font_id: egui::FontId::proportional(size), color: ink, ..Default::default() };
        f(&mut fmt);
        let mut j = egui::text::LayoutJob::default();
        j.append(text, 0.0, fmt);
        let galley = p.layout_job(j);
        let at = c - galley.size() / 2.0;
        p.galley(at, galley, ink);
    };
    match g {
        Glyph::Bold => {
            // A heavier B: drawn twice, a hair apart.
            job("B", 16.0, &|_| {});
            p.text(c + vec2(0.6, 0.0), egui::Align2::CENTER_CENTER, "B", egui::FontId::proportional(16.0), ink);
        }
        Glyph::Italic => job("I", 16.0, &|f| f.italics = true),
        Glyph::Underline => job("U", 15.0, &|f| f.underline = Stroke::new(1.3, ink)),
        Glyph::Strike => job("S", 15.0, &|f| f.strikethrough = Stroke::new(1.3, ink)),
        Glyph::Sub | Glyph::Sup => {
            p.text(c + vec2(-2.5, 0.0), egui::Align2::CENTER_CENTER, "x", egui::FontId::proportional(15.0), ink);
            let dy = if matches!(g, Glyph::Sub) { 5.0 } else { -5.0 };
            p.text(c + vec2(4.5, dy), egui::Align2::CENTER_CENTER, if matches!(g, Glyph::Sub) { "2" } else { "2" }, egui::FontId::proportional(9.5), BLUE.gamma_multiply(fade));
        }
        Glyph::Grow | Glyph::Shrink => {
            p.text(c + vec2(-2.0, 1.0), egui::Align2::CENTER_CENTER, "A", egui::FontId::proportional(if matches!(g, Glyph::Grow) { 16.0 } else { 12.0 }), ink);
            let t = c + vec2(6.0, -4.0);
            let s = Stroke::new(1.4, if matches!(g, Glyph::Grow) { GREEN } else { ORANGE }.gamma_multiply(fade));
            let d = if matches!(g, Glyph::Grow) { -2.0 } else { 2.0 };
            p.line_segment([t + vec2(-2.5, -d / 2.0), t + vec2(0.0, d / 2.0 - d)], s);
            p.line_segment([t + vec2(0.0, d / 2.0 - d), t + vec2(2.5, -d / 2.0)], s);
        }
        Glyph::Highlight(col) => {
            let d = vec2(0.707, -0.707);
            let n = vec2(0.707, 0.707);
            let a = c + vec2(-4.0, 2.0);
            let b = a + d * 9.0;
            p.add(egui::Shape::convex_polygon(vec![a + n * 2.6, b + n * 2.6, b - n * 2.6, a - n * 2.6], GREY.gamma_multiply(0.85 * fade), Stroke::NONE));
            p.add(egui::Shape::convex_polygon(vec![a + n * 2.6, a - n * 2.6, a - d * 3.0], col.gamma_multiply(fade), Stroke::NONE));
            p.rect_filled(Rect::from_center_size(c + vec2(0.0, 9.0), vec2(16.0, 3.5)), 1.0, col.gamma_multiply(fade));
        }
        Glyph::FontColor(col) => {
            p.text(c + vec2(0.0, -2.0), egui::Align2::CENTER_CENTER, "A", egui::FontId::proportional(15.0), ink);
            p.rect_filled(Rect::from_center_size(c + vec2(0.0, 8.5), vec2(16.0, 3.5)), 1.0, col.gamma_multiply(fade));
        }
        Glyph::Align(k) => {
            let s = Stroke::new(1.5, ink);
            for (i, w) in [14.0, 9.0, 14.0, 9.0].into_iter().enumerate() {
                let y = c.y - 5.5 + i as f32 * 3.7;
                let w = if k == 3 { 14.0 } else { w };
                let (x0, x1) = match k {
                    0 | 3 => (c.x - 7.0, c.x - 7.0 + w),
                    1 => (c.x - w / 2.0, c.x + w / 2.0),
                    _ => (c.x + 7.0 - w, c.x + 7.0),
                };
                p.hline(x0..=x1, y, s);
            }
        }
        Glyph::Bullets => {
            for i in 0..3 {
                let y = c.y - 5.0 + i as f32 * 5.0;
                p.circle_filled(pos2(c.x - 5.5, y), 1.6, BLUE.gamma_multiply(fade));
                p.hline((c.x - 2.0)..=(c.x + 7.0), y, Stroke::new(1.4, ink));
            }
        }
        Glyph::Numbering => {
            for i in 0..3 {
                let y = c.y - 5.0 + i as f32 * 5.0;
                p.text(pos2(c.x - 5.0, y), egui::Align2::CENTER_CENTER, ["1", "2", "3"][i], egui::FontId::proportional(7.5), BLUE.gamma_multiply(fade));
                p.hline((c.x - 1.5)..=(c.x + 7.0), y, Stroke::new(1.4, ink));
            }
        }
    }
}

/// The toolbar's open list: its rectangle, and the command a pick makes.
fn show_pop(m: &mut WordMenus, app: &WordApp, ctx: &egui::Context, l: &Look, pop: Pop, at: Rect) -> (Rect, Option<(&'static str, Value)>) {
    let mut picked = None;
    let area = egui::Area::new(egui::Id::new("craft_suite_mini_pop")).order(egui::Order::Foreground).fixed_pos(at.left_bottom() + vec2(0.0, 4.0)).constrain(true).show(ctx, |ui| {
        frame(l).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            match pop {
                Pop::Font => {
                    ui.set_width(240.0);
                    let edit = ui.add(egui::TextEdit::singleline(&mut m.font_query).hint_text("Search fonts").desired_width(228.0));
                    if !edit.has_focus() && m.font_query.is_empty() {
                        edit.request_focus();
                    }
                    if edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !m.font_query.trim().is_empty() {
                        picked = Some(("format.font", json!({"name": m.font_query.trim()})));
                    }
                    ui.add_space(4.0);
                    let all = craft::font_manager::Catalog::global().families();
                    let q = m.font_query.to_lowercase();
                    let current = wordcraft_engine::cmd::format::state(&app.session).get("font").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                        for f in all.iter().filter(|f| q.is_empty() || f.to_lowercase().contains(&q)).take(400) {
                            if list_row(ui, l, f, *f == current).clicked() {
                                picked = Some(("format.font", json!({"name": f})));
                            }
                        }
                    });
                    draw_rule(ui, l);
                    if list_row(ui, l, "More font options…", false).clicked() {
                        picked = Some(("ui.dialog", json!({"name": "font"})));
                    }
                }
                Pop::Size => {
                    ui.set_width(90.0);
                    let edit = ui.add(egui::TextEdit::singleline(&mut m.size_text).desired_width(78.0));
                    if edit.lost_focus()
                        && ui.input(|i| i.key_pressed(Key::Enter))
                        && let Ok(v) = m.size_text.trim().parse::<f64>()
                    {
                        picked = Some(("format.size", json!({"size": v})));
                    }
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                        for s in wordcraft_engine::cmd::format::SIZES {
                            let t = num(f64::from(s));
                            if list_row(ui, l, &t, t == m.size_text).clicked() {
                                picked = Some(("format.size", json!({"size": s})));
                            }
                        }
                    });
                }
                Pop::Highlight => {
                    use wordcraft_engine::doc::props::Highlight;
                    let colors: Vec<(Color32, String, &str)> =
                        Highlight::ALL.iter().filter_map(|h| h.rgb().map(|c| (Color32::from_rgb(c.0, c.1, c.2), h.ooxml().to_string(), h.name()))).collect();
                    if let Some((_, v)) = swatches(ui, l, &colors, 5) {
                        picked = Some(("format.highlight", json!({"color": v})));
                    }
                    draw_rule(ui, l);
                    if list_row(ui, l, "No Color", false).clicked() {
                        picked = Some(("format.highlight", json!({"color": "none"})));
                    }
                }
                Pop::Color => {
                    if list_row(ui, l, "Automatic", false).clicked() {
                        picked = Some(("format.color", json!({"color": "auto"})));
                    }
                    draw_rule(ui, l);
                    const STD: [(u8, u8, u8, &str); 20] = [
                        (192, 0, 0, "Dark Red"),
                        (255, 0, 0, "Red"),
                        (255, 192, 0, "Orange"),
                        (255, 255, 0, "Yellow"),
                        (146, 208, 80, "Light Green"),
                        (0, 176, 80, "Green"),
                        (0, 176, 240, "Light Blue"),
                        (0, 112, 192, "Blue"),
                        (0, 32, 96, "Dark Blue"),
                        (112, 48, 160, "Purple"),
                        (0, 0, 0, "Black"),
                        (89, 89, 89, "Dark Gray"),
                        (166, 166, 166, "Gray"),
                        (255, 255, 255, "White"),
                        (216, 27, 96, "Pink"),
                        (124, 77, 255, "Violet"),
                        (0, 137, 123, "Teal"),
                        (245, 124, 0, "Deep Orange"),
                        (121, 85, 72, "Brown"),
                        (63, 81, 181, "Indigo"),
                    ];
                    let colors: Vec<(Color32, String, &str)> = STD.iter().map(|&(r, g, b, n)| (Color32::from_rgb(r, g, b), format!("{r:02X}{g:02X}{b:02X}"), n)).collect();
                    if let Some((_, v)) = swatches(ui, l, &colors, 10) {
                        picked = Some(("format.color", json!({"color": v})));
                    }
                    draw_rule(ui, l);
                    if list_row(ui, l, "More Colors…", false).clicked() {
                        picked = Some(("ui.dialog", json!({"name": "font"})));
                    }
                }
                Pop::Bullets => {
                    ui.set_width(170.0);
                    for (k, name) in [("•", "Filled circle"), ("○", "Hollow circle"), ("■", "Square"), ("◆", "Diamond"), ("✓", "Check"), ("➢", "Arrow"), ("–", "Dash")] {
                        let r = list_row(ui, l, &format!("      {name}"), false);
                        bullet_mark(ui.painter(), pos2(r.rect.left() + 18.0, r.rect.center().y), k, l);
                        if r.clicked() {
                            picked = Some(("para.bullets", json!({"kind": k})));
                        }
                    }
                    draw_rule(ui, l);
                    if list_row(ui, l, "None", false).clicked() {
                        picked = Some(("para.bullets", json!({"off": true})));
                    }
                }
                Pop::Numbering => {
                    ui.set_width(170.0);
                    for (k, name) in [("numbered", "1.  2.  3."), ("numberedParen", "1)  2)  3)"), ("upperLetter", "A.  B.  C."), ("lowerLetter", "a.  b.  c."), ("lowerRoman", "i.  ii.  iii."), ("outline", "1.  1.1.  1.1.1.")] {
                        if list_row(ui, l, name, false).clicked() {
                            picked = Some(("para.numbering", json!({"kind": k})));
                        }
                    }
                    draw_rule(ui, l);
                    if list_row(ui, l, "None", false).clicked() {
                        picked = Some(("para.numbering", json!({"off": true})));
                    }
                }
            }
        });
    });
    (area.response.rect, picked)
}

fn bullet_mark(p: &egui::Painter, c: Pos2, k: &str, l: &Look) {
    let col = BLUE;
    let _ = match k {
        "•" => p.circle_filled(c, 3.0, col),
        "○" => p.circle_stroke(c, 3.0, Stroke::new(1.4, col)),
        "■" => p.rect_filled(Rect::from_center_size(c, vec2(6.0, 6.0)), 0.0, col),
        "◆" => p.add(egui::Shape::convex_polygon(vec![c + vec2(0.0, -4.0), c + vec2(4.0, 0.0), c + vec2(0.0, 4.0), c + vec2(-4.0, 0.0)], col, Stroke::NONE)),
        "✓" => {
            check(p, c, GREEN);
            return;
        }
        "➢" => p.add(egui::Shape::convex_polygon(vec![c + vec2(-4.0, -4.0), c + vec2(4.0, 0.0), c + vec2(-4.0, 4.0), c + vec2(-1.5, 0.0)], PURPLE, Stroke::NONE)),
        _ => {
            p.hline((c.x - 4.0)..=(c.x + 4.0), c.y, Stroke::new(1.6, l.text));
            return;
        }
    };
}

fn draw_rule(ui: &mut Ui, l: &Look) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().hline(r.x_range().shrink(6.0), r.center().y, Stroke::new(1.0, l.edge));
}

fn list_row(ui: &mut Ui, l: &Look, text: &str, on: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 27.0), Sense::click());
    if on {
        ui.painter().rect_filled(r, CornerRadius::same(7), PURPLE.gamma_multiply(0.15));
    } else if resp.hovered() {
        ui.painter().rect_filled(r, CornerRadius::same(7), l.hover);
    }
    ui.painter().text(pos2(r.left() + 10.0, r.center().y), egui::Align2::LEFT_CENTER, text, egui::FontId::proportional(13.5), l.text);
    resp
}

/// A grid of colour swatches, `per` to a row: the one clicked (colour, value).
fn swatches(ui: &mut Ui, l: &Look, colors: &[(Color32, String, &str)], per: usize) -> Option<(Color32, String)> {
    let mut out = None;
    let size = 22.0;
    ui.set_width(per as f32 * (size + 4.0) + 4.0);
    for chunk in colors.chunks(per) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (c, v, name) in chunk {
                let (r, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
                let edge = if resp.hovered() { PURPLE } else { l.edge };
                ui.painter().rect(r.shrink(1.0), CornerRadius::same(5), *c, Stroke::new(if resp.hovered() { 2.0 } else { 1.0 }, edge), StrokeKind::Inside);
                if resp.on_hover_text(*name).clicked() {
                    out = Some((*c, v.clone()));
                }
            }
        });
        ui.add_space(4.0);
    }
    out
}

/// Whether a press at `p` lands on the suite's menu or toolbar (so the page leaves it alone).
#[allow(dead_code)]
pub fn covers(m: &WordMenus, p: Pos2) -> bool {
    m.menu.as_ref().is_some_and(|menu| menu.rect.is_some_and(|r| r.contains(p)) || menu.sub_rect.is_some_and(|r| r.contains(p))) || m.bar.is_some_and(|r| r.contains(p))
}

// ───────────────────────────── Slide ─────────────────────────────

/// Before a Slide tab's pass: DeckCraft leaves its canvas menu to the suite.
pub fn deck_before(app: &mut deckcraft_ui_egui::SlideApp) {
    app.own_canvas_menu = true;
}

/// After a Slide tab's pass: opens the suite's menu where DeckCraft was asked for its own, and
/// draws it.
pub fn deck_after(m: &mut WordMenus, app: &mut deckcraft_ui_egui::SlideApp, ctx: &egui::Context) {
    if let Some(at) = app.own_menu_at.take() {
        m.menu = Some(Menu { at, born: ctx.cumulative_frame_nr(), rect: None, sub: None, sub_rect: None, hot: None, rects: Vec::new() });
    }
    if m.menu.is_none() {
        return;
    }
    let list = deck_rows(app, ctx);
    let Some(out) = show_list(m, &list, ctx) else { return };
    app.squiggles.menu_word = None;
    let Some(act) = out else { return };
    match act {
        Act::Cmd(id, params) => {
            let _ = app.run(id, params);
        }
        Act::Dialog(id, params) => app.open_dialog(id, params),
        Act::Ignore(w) => app.squiggles.ignore(&w),
        Act::Guide(vertical) => {
            let _ = app.run("guide.add", json!({"vertical": vertical}));
            let _ = app.run("view.guides", json!({"on": true}));
        }
        Act::Ai(i) => {
            ctx.data_mut(|d| d.insert_temp(egui::Id::new(AI_ASK), i));
        }
        _ => {}
    }
    ctx.request_repaint();
}

fn deck_rows(app: &deckcraft_ui_egui::SlideApp, ctx: &egui::Context) -> Vec<Row> {
    use deckcraft_engine::cmd::points;
    use deckcraft_engine::model::ShapeKind;
    use deckcraft_ui_egui::squiggles::Tag;
    let mut out = Vec::new();
    let st = app.session.active();
    let tool = &app.session.tool;
    // Edit Points: the point or segment under the pointer, then Exit Edit Points.
    if let Some(shape) = st.and_then(|st| tool.editing_points(st).and_then(|id| st.shape(id).cloned())) {
        if let Some((path, index)) = tool.edit_segment {
            let current = points::segment_kind_of(&shape, path, index);
            for (label, kind) in [("Straight Segment", "straight"), ("Curved Segment", "curved")] {
                out.push(Row { checked: current == Some(kind), ..cmd(ctx, label, "shape.segmentType", json!({"path": path, "segment": index, "type": kind}), Ic::None) });
            }
            let t = tool.edit_segment_t.unwrap_or(0.5);
            out.push(cmd(ctx, "Add Point", "shape.addPoint", json!({"path": path, "segment": index, "t": t}), Ic::TInsert));
            let closed = points::closed_at(&shape, path, index);
            out.push(Row { enabled: closed == Some(true), ..cmd(ctx, "Delete Segment", "shape.deleteSegment", json!({"path": path, "segment": index}), Ic::TDelete) });
            let (label, id, at) = match closed {
                Some(false) => ("Close Path", "shape.closePath", index),
                _ => ("Open Path", "shape.openPath", points::segment_start_of(&shape, path, index).unwrap_or(index)),
            };
            out.push(cmd(ctx, label, id, json!({"path": path, "index": at}), Ic::Shape));
            out.push(Row::rule());
        } else if let Some((path, index)) = tool.edit_vertex {
            let current = points::kind_of(&shape, path, index);
            for (label, kind) in [("Smooth Point", "smooth"), ("Straight Point", "straight"), ("Corner Point", "corner")] {
                out.push(Row { checked: current == Some(kind), ..cmd(ctx, label, "shape.pointType", json!({"path": path, "index": index, "type": kind}), Ic::None) });
            }
            out.push(cmd(ctx, "Delete Point", "shape.deletePoint", json!({"path": path, "index": index}), Ic::TDelete));
            let (label, id) = match points::closed_at(&shape, path, index) {
                Some(false) => ("Close Path", "shape.closePath"),
                _ => ("Open Path", "shape.openPath"),
            };
            out.push(cmd(ctx, label, id, json!({"path": path, "index": index}), Ic::Shape));
            out.push(Row::rule());
        }
        out.push(cmd(ctx, "Exit Edit Points", "shape.editPoints", json!({"on": false}), Ic::Ignore));
        return out;
    }
    // A misspelt word: its corrections, Ignore All, Add to Dictionary.
    if let Some(word) = app.squiggles.menu_word.clone() {
        let params = |start: usize, cut: &str, to: &str| match word.tag {
            Tag::Shape { id, para } => json!({"shape": id, "para": para, "start": start, "word": cut, "to": to}),
            Tag::Cell { id, row, col, para } => json!({"shape": id, "row": row, "col": col, "para": para, "start": start, "word": cut, "to": to}),
            Tag::Notes { .. } => json!({}),
        };
        out.push(Row::heading("Possible spelling mistake"));
        if let Some(from) = word.delete_from {
            let gap = st
                .and_then(|st| match word.tag {
                    Tag::Shape { id, para } => st.shape(id)?.text.as_ref()?.paragraphs.get(para).map(|p| p.text()),
                    Tag::Cell { id, row, col, para } => match &st.shape(id)?.kind {
                        ShapeKind::Table(table) => table.cell(row, col)?.text.paragraphs.get(para).map(|p| p.text()),
                        _ => None,
                    },
                    Tag::Notes { .. } => None,
                })
                .map(|text| text.chars().skip(from).take(word.start - from).collect::<String>())
                .unwrap_or_else(|| " ".repeat(word.start - from));
            let cut = format!("{gap}{}", word.word);
            out.push(cmd(ctx, "Delete Repeated Word", "review.spellingChange", params(from, &cut, ""), Ic::TDelete));
        } else if word.suggestions.is_empty() {
            out.push(Row::heading("(no spelling suggestions)"));
        }
        for sgt in &word.suggestions {
            out.push(cmd(ctx, sgt, "review.spellingChange", params(word.start, &word.word, sgt), Ic::Spell));
        }
        out.push(Row::plain("Ignore All", Ic::Ignore, Act::Ignore(word.word.clone())));
        out.push(cmd(ctx, "Add to Dictionary", "review.addToDictionary", json!({"word": word.word}), Ic::Dict));
        out.push(Row::rule());
    }
    out.push(cmd(ctx, "Cut", "edit.cut", json!({}), Ic::Cut));
    out.push(cmd(ctx, "Copy", "edit.copy", json!({}), Ic::Copy));
    out.push(cmd(ctx, "Paste", "edit.paste", json!({}), Ic::Paste));
    out.push(Row::rule());
    let editing = st.is_some_and(|st| st.selection.text.as_ref().is_some_and(|text| !text.notes));
    let shapes = st.is_some_and(|st| !st.selection.shapes.is_empty());
    if editing {
        out.push(cmd(ctx, "Paragraph…", "format.paragraphDialog", json!({}), Ic::Para));
        out.push(cmd(ctx, "Bullets", "format.bullets", json!({}), Ic::Distribute));
        out.push(cmd(ctx, "Numbering", "format.numbering", json!({}), Ic::Toc));
        out.push(Row::plain("Link…", Ic::Link, Act::Dialog("hyperlink", json!({}))));
        out.push(Row::rule());
        out.push(cmd(ctx, "Format Shape…", "view.pane", json!({"pane": "format"}), Ic::Shape));
    } else if shapes {
        out.push(cmd(ctx, "Edit Text", "text.edit", json!({}), Ic::Improve));
        if st.is_some_and(|st| st.selection.shapes.len() == 1 && st.selected_shapes().iter().all(|shape| !shape.is_line())) {
            out.push(cmd(ctx, "Edit Points", "shape.editPoints", json!({"on": true}), Ic::Shape));
        }
        out.push(cmd(ctx, "Font…", "format.fontDialog", json!({}), Ic::Font));
        out.push(cmd(ctx, "Paragraph…", "format.paragraphDialog", json!({}), Ic::Para));
        for (label, rows) in [
            ("Bring to Front", [("Bring to Front", "arrange.bringToFront"), ("Bring Forward", "arrange.bringForward")]),
            ("Send to Back", [("Send to Back", "arrange.sendToBack"), ("Send Backward", "arrange.sendBackward")]),
            ("Group", [("Group", "arrange.group"), ("Ungroup", "arrange.ungroup")]),
        ] {
            let sub = rows.iter().map(|(l, id)| cmd(ctx, l, id, json!({}), Ic::Wrap)).collect();
            out.push(Row::submenu(label, Ic::Wrap, sub));
        }
        let locked = st.is_some_and(|st| st.selected_shapes().iter().all(|shape| shape.locked));
        out.push(cmd(ctx, if locked { "Unlock" } else { "Lock" }, "shape.lock", json!({"locked": !locked}), Ic::Props));
        if st.is_some_and(|st| st.selected_shapes().iter().any(|shape| matches!(shape.kind, ShapeKind::Picture { .. }))) {
            out.push(cmd(ctx, "Change Picture…", "app.changePictureDialog", json!({}), Ic::Picture));
        }
        out.push(Row::plain("Link…", Ic::Link, Act::Dialog("hyperlink", json!({}))));
        out.push(Row::plain("Edit Alt Text…", Ic::Alt, Act::Dialog("altText", json!({}))));
        out.push(cmd(ctx, "Set as Default Shape", "shape.setDefault", json!({}), Ic::Shape));
        out.push(cmd(ctx, "Size and Position…", "shape.sizePosition", json!({}), Ic::Crop));
        out.push(cmd(ctx, "Format Shape…", "view.pane", json!({"pane": "format"}), Ic::Shape));
    } else {
        let layouts: Vec<Row> = st
            .and_then(|st| st.doc.masters.first().map(|master| master.layouts.iter().map(|layout| cmd(ctx, &layout.name, "slide.layout", json!({"layout": layout.id.0}), Ic::Toc)).collect()))
            .unwrap_or_default();
        out.push(Row::submenu("Layout", Ic::Toc, layouts));
        out.push(Row::submenu(
            "Grid and Guides",
            Ic::Distribute,
            vec![
                Row { checked: app.ui.guides, ..cmd(ctx, "Guides", "view.guides", json!({"on": !app.ui.guides}), Ic::None) },
                Row::plain("Add Vertical Guide", Ic::TInsert, Act::Guide(true)),
                Row::plain("Add Horizontal Guide", Ic::TInsert, Act::Guide(false)),
            ],
        ));
        out.push(cmd(ctx, "Reset Slide", "slide.reset", json!({}), Ic::Ignore));
        out.push(cmd(ctx, "Format Background…", "view.pane", json!({"pane": "background"}), Ic::Picture));
        out.push(Row::plain("New Comment", Ic::Comment, Act::Dialog("comment", json!({}))));
    }
    if editing || shapes {
        ai_rows(ctx, &mut out);
    }
    out
}

// ───────────────────────────── Sheet ─────────────────────────────

/// Before a Sheet tab's pass: GridCraft leaves its cell menu to the suite.
pub fn grid_before(app: &mut gridcraft_ui_egui::SheetApp) {
    app.chrome.own_cell_menu = true;
}

/// After a Sheet tab's pass: the suite's cell menu where GridCraft was asked for its own.
pub fn grid_after(m: &mut WordMenus, app: &mut gridcraft_ui_egui::SheetApp, ctx: &egui::Context) {
    if let Some(at) = app.grid.context_menu.take() {
        m.menu = Some(Menu { at, born: ctx.cumulative_frame_nr(), rect: None, sub: None, sub_rect: None, hot: None, rects: Vec::new() });
    }
    if m.menu.is_none() {
        return;
    }
    let mut list: Vec<Row> = gridcraft_ui_egui::grid::suite_cell_items(app)
        .into_iter()
        .map(|(label, id)| if label == "-" { Row::rule() } else { grid_row(ctx, label, id) })
        .collect();
    ai_rows(ctx, &mut list);
    let Some(Some(act)) = show_list(m, &list, ctx) else { return };
    match act {
        Act::Grid(id) => gridcraft_ui_egui::grid::suite_cell_pick(app, ctx, id),
        Act::Ai(i) => {
            ctx.data_mut(|d| d.insert_temp(egui::Id::new(AI_ASK), i));
        }
        _ => {}
    }
    ctx.request_repaint();
}

fn grid_row(ctx: &egui::Context, label: &str, id: &'static str) -> Row {
    let icon = match id {
        "edit.cut" => Ic::Cut,
        "edit.copy" => Ic::Copy,
        "edit.paste" => Ic::Paste,
        "ui:pasteSpecial" => Ic::PasteSpecial,
        "ui:pasteData" => Ic::PasteText,
        "ui:insertCells" | "ui:insertPaste" => Ic::TInsert,
        "ui:deleteCells" => Ic::TDelete,
        "edit.clearContents" | "edit.clearHyperlinks" => Ic::Ignore,
        "ui:filterValue" => Ic::Distribute,
        "data.sortAscending" | "data.sortDescending" => Ic::Direction,
        "pivot.showDetails" => Ic::Summary,
        "ui:newComment" | "ui:newNote" => Ic::Comment,
        "ui:formatCells" => Ic::Props,
        "ui:pickList" => Ic::Toc,
        "ui:defineName" => Ic::Field,
        "ui:insertLink" | "ui:openLink" => Ic::Link,
        _ => Ic::None,
    };
    let mut row = Row::plain(label, icon, Act::Grid(id));
    // Commands show their shortcut and state; the dialogs (`ui:`) are always there.
    if !id.starts_with("ui:") {
        let r = craft::ui::runtime::commands::resolve(ctx, craft::keymap::CommandRef::new(id));
        row.keys = r.chord_text.as_deref().unwrap_or("").to_string();
    }
    row
}
