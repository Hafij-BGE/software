use super::galleries::{layout_gallery, shapes_gallery};
use super::view::zoom_menu;
use super::{Icon, SlideApp, states};
use craft::keymap::CommandRef;
use craft::menu::ribbon::{RibbonGroup, RibbonRow};
use craft::pages::ui::TableSizePicker;
use craft::ui::buttons::{Arrangement, Button, SplitButton, SplitMenu};
use craft::ui::contract::{Bind, BodyCx, Entry, Props as _, Show as _, ShowContainer as _, TooltipSpec, Trigger};
use craft::ui::display::Divider;
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::popover::Popover;
use craft::ui::runtime::access::PopupKind;
use craft::ui::runtime::commands;
use deckcraft_engine::ToolKind;
use egui::Ui;
use serde_json::json;

fn photo_album_button(app: &mut SlideApp, ui: &mut Ui) {
    let entries = [
        Entry::new("insert.photoAlbum", tl!("New Photo Album…")).enabled(commands::resolve(ui.ctx(), "insert.photoAlbum").enabled),
        Entry::new("insert.photoAlbumEdit", tl!("Edit Photo Album…")).enabled(commands::resolve(ui.ctx(), "insert.photoAlbumEdit").enabled),
    ];
    let picked = SplitButton::command("insert.photoAlbum", SplitMenu::Entries(&entries))
        .label(tl!("Photo Album"))
        .icon(Icon::Picture.id())
        .arrangement(Arrangement::Stacked)
        .arrow_label(tl!("Photo Album options"))
        .show(ui);
    if let Some(id) = picked.chosen {
        let _ = app.run(id, json!({}));
    }
}

/// Opens the groups for inserting slide content.
pub(crate) fn insert(app: &mut SlideApp, row: &mut RibbonRow<'_>) {
    row.group(RibbonGroup::new("slides", tl!("Slides"), Icon::NewSlide.id().into()), |ui| {
        SplitButton::<()>::command("slide.new", SplitMenu::Body(Box::new(|ui, cx| layout_gallery(app, ui, cx, "slide.new"))))
            .icon(Icon::NewSlide.id())
            .arrangement(Arrangement::Stacked)
            .arrow_label(crate::i18n::fmt(tl!("{name} options"), &[("name", crate::i18n::t_flat("New Slide").as_str())]))
            .show(ui);
    });
    row.group(RibbonGroup::new("tables", tl!("Tables"), Icon::Table.id().into()), |ui| {
        let button = Button::new(tl!("Table"))
            .icon(Icon::Table.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "insert.table").enabled)
            .show(ui);
        Menu::new(crate::i18n::fmt(tl!("{name} options"), &[("name", tl!("Table"))])).opened_by(&button.response, Trigger::Click).show(
            ui,
            |ui, cx| {
                if let Some((rows, columns)) = TableSizePicker::new(tl!("Insert Table")).show(ui).picked {
                    let _ = app.run("insert.table", json!({"rows": rows, "cols": columns}));
                    cx.request_close();
                }
                Divider::horizontal().show(ui);
                if MenuItem::new(tl!("Insert Table…")).show(ui).ran {
                    app.open_dialog("table", json!({}));
                    cx.request_close();
                }
                MenuItem::command(states::tool_ref(&ToolKind::Shape { preset: deckcraft_engine::tools::DRAW_TABLE.into() }, false))
                    .label(tl!("Draw Table"))
                    .show(ui);
            },
        );
    });
    row.group(RibbonGroup::new("pictures", tl!("Images"), Icon::Picture.id().into()), |ui| {
        // Craft Suite: Pictures offers this device, the shared Stock Images and Online Pictures.
        let pictures = Button::new(tl!("Pictures"))
            .icon(Icon::Picture.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "insert.picture").enabled)
            .popup(PopupKind::Menu)
            .show(ui);
        Menu::new(tl!("Pictures options")).opened_by(&pictures.response, Trigger::Click).show(ui, |ui, cx| {
            for (label, command) in
                [(tl!("This Device…"), "app.insertPictureDialog"), (tl!("Stock Images…"), "app.stockImages"), (tl!("Online Pictures…"), "app.onlinePictures")]
            {
                if MenuItem::new(label).show(ui).ran {
                    let _ = app.run(command, json!({}));
                    cx.request_close();
                }
            }
        });
        photo_album_button(app, ui);
        Button::new(tl!("Screenshot"))
            .icon(Icon::Screenshot.id())
            .arrangement(Arrangement::Stacked)
            .enabled(false)
            .tooltip(TooltipSpec::new(tl!("Screenshot")).disabled_text(tl!("Screenshot (not available yet)")))
            .show(ui);
    });
    row.group(RibbonGroup::new("illustrations", "Illustrations", Icon::Shapes.id().into()), |ui| {
        let shapes = Button::new(tl!("Shapes"))
            .icon(Icon::Shapes.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "shape.insert").enabled)
            .popup(PopupKind::Menu)
            .show(ui);
        Menu::new(tl!("Shapes")).opened_by(&shapes.response, Trigger::Click).show(ui, |ui, cx| {
            if let Some(preset) = shapes_gallery(ui, cx) {
                let tool = states::tool_ref(&ToolKind::Shape { preset: preset.into() }, false);
                let _ = app.run(&tool.id, tool.params);
                cx.request_close();
            }
        });
        let icons = Button::new(tl!("Icons"))
            .icon(Icon::Icons.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "insert.icon").enabled)
            .popup(PopupKind::Dialog)
            .show(ui);
        Popover::new(tl!("Icons"), Bind::kept()).overlay(|overlay| overlay.opened_by(&icons.response, Trigger::Click)).show(ui, |ui, cx| {
            icons_popup(app, ui, cx);
        });
        Button::command(CommandRef::with_params("app.dialog", json!({"id": "smartart"})))
            .label(tl!("Diagram"))
            .icon(Icon::SmartArt.id())
            .arrangement(Arrangement::Stacked)
            .show(ui);
        let chart = Button::new(tl!("Chart"))
            .icon(Icon::Chart.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "insert.chart").enabled)
            .popup(PopupKind::Menu)
            .show(ui);
        let entries: Vec<_> = chart_menu_types()
            .into_iter()
            .map(|kind| match kind {
                Some(kind) => Entry::new(format!("{kind:?}"), kind.label()),
                None => Entry::separator(),
            })
            .collect();
        if let Some(kind) = Menu::new("Chart types").opened_by(&chart.response, Trigger::Click).pick(ui, &entries).picked {
            let _ = app.run("insert.chart", json!({"type": kind}));
        }
    });
    row.group(RibbonGroup::new("links", tl!("Links"), Icon::Link.id().into()), |ui| {
        let zoom = Button::new(tl!("Zoom"))
            .icon(Icon::Zoom.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "insert.zoom").enabled)
            .popup(PopupKind::Dialog)
            .show(ui);
        Popover::new("Zoom destinations", Bind::kept()).overlay(|overlay| overlay.opened_by(&zoom.response, Trigger::Click)).show(ui, |ui, cx| {
            zoom_menu(app, ui, cx);
        });
        Button::command(CommandRef::with_params("app.dialog", json!({"id": "hyperlink"})))
            .label(tl!("Link"))
            .icon(Icon::Link.id())
            .arrangement(Arrangement::Stacked)
            .show(ui);
        let action = Button::new(tl!("Action"))
            .icon(Icon::Action.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "insert.actionButton").enabled)
            .popup(PopupKind::Menu)
            .show(ui);
        Menu::new(crate::i18n::fmt(tl!("{name} options"), &[("name", tl!("Action"))])).opened_by(&action.response, Trigger::Click).show(
            ui,
            |ui, cx| {
                for kind in ["back", "forward", "beginning", "end", "home", "information", "return", "movie", "document", "sound", "help", "custom"] {
                    MenuItem::command(CommandRef::with_params("insert.actionButton", json!({"kind": kind})))
                        .label(crate::i18n::fmt(tl!("Action Button: {kind}"), &[("kind", kind)]))
                        .show(ui);
                }
                Divider::horizontal().show(ui);
                let has_selection = app.session.active().is_some_and(|s| !s.selection.shapes.is_empty());
                if MenuItem::new(tl!("Action Settings…")).enabled(has_selection).show(ui).ran {
                    app.open_dialog("action", json!({}));
                    cx.request_close();
                }
            },
        );
    });
    row.group(RibbonGroup::new("comments", tl!("Comments"), Icon::Comment.id().into()), |ui| {
        Button::command(CommandRef::with_params("app.dialog", json!({"id": "comment"})))
            .label(tl!("Comment"))
            .icon(Icon::Comment.id())
            .arrangement(Arrangement::Stacked)
            .show(ui);
    });
    row.group(RibbonGroup::new("text", tl!("Text"), Icon::TextBox.id().into()), |ui| {
        Button::command("insert.textBox").icon(Icon::TextBox.id()).arrangement(Arrangement::Stacked).show(ui);
        Button::command(CommandRef::with_params("app.dialog", json!({"id": "headerFooter"})))
            .label(crate::i18n::t_flat("Header & Footer"))
            .icon(Icon::HeaderFooter.id())
            .arrangement(Arrangement::Stacked)
            .show(ui);
        let decorative = Button::new(tl!("Decorative Text"))
            .icon(Icon::WordArt.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "insert.wordArt").enabled)
            .show(ui);
        Menu::new("Decorative Text styles").opened_by(&decorative.response, Trigger::Click).show(ui, |ui, _| {
            for style in 0..6 {
                MenuItem::command(CommandRef::with_params("insert.wordArt", json!({"style": style})))
                    .label(crate::i18n::fmt(tl!("Decorative Text style {n}"), &[("n", (style + 1).to_string().as_str())]))
                    .show(ui);
            }
        });
        Button::command("insert.dateTime").icon(Icon::DateTime.id()).arrangement(Arrangement::Stacked).show(ui);
        Button::command("insert.slideNumber").icon(Icon::SlideNumber.id()).arrangement(Arrangement::Stacked).show(ui);
    });
    row.group(RibbonGroup::new("symbols", tl!("Symbols"), Icon::Symbol.id().into()), |ui| {
        for (id, icon, label) in [("equation", Icon::Equation, "Equation"), ("symbol", Icon::Symbol, "Symbol")] {
            Button::command(CommandRef::with_params("app.dialog", json!({"id": id})))
                .label(tl!(label))
                .icon(icon.id())
                .arrangement(Arrangement::Stacked)
                .show(ui);
        }
    });
    row.group(RibbonGroup::new("media", tl!("Media"), Icon::Video.id().into()), |ui| {
        Button::command("app.insertVideoDialog").label(tl!("Video")).icon(Icon::Video.id()).arrangement(Arrangement::Stacked).show(ui);
        Button::command("app.insertAudioDialog").label(tl!("Audio")).icon(Icon::Audio.id()).arrangement(Arrangement::Stacked).show(ui);
    });
}

fn icons_popup(app: &mut SlideApp, ui: &mut Ui, cx: &mut BodyCx<'_>) {
    // Craft Suite: the shared 5,500-icon gallery (search, categories) instead of the Lucide set.
    // One click inserts the icon as an editable shape; the full Stock Images window is one more
    // click away.
    let mut picked = None;
    ui.allocate_ui(egui::vec2(440.0, 400.0), |ui| {
        ui.set_min_size(egui::vec2(440.0, 400.0));
        picked = app.icon_picker.show(ui);
    });
    Divider::horizontal().show(ui);
    if Button::new(tl!("More in Stock Images…")).show(ui).clicked() {
        let _ = app.run("app.stockImages", json!({"tab": "icons"}));
        cx.request_close();
    }
    if let Some(icon) = picked {
        let _ = app.run("insert.icon", json!({"name": icon.id, "source": "gallery"}));
        cx.request_close();
    }
}

/// The chart types in the Insert Chart and Change Chart Type menus: the main ones, a separator
/// (`None`), then the Office 2016 types not already listed.
pub(super) fn chart_menu_types() -> Vec<Option<deckcraft_model::chart::ChartType>> {
    use deckcraft_model::chart::ChartType;
    let mut v: Vec<Option<ChartType>> = ChartType::MAIN.iter().copied().map(Some).collect();
    v.push(None);
    v.extend(ChartType::OFFICE_2016.iter().copied().filter(|k| !ChartType::MAIN.contains(k)).map(Some));
    v
}
