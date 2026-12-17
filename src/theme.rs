use eframe::egui::{self, Color32, FontFamily, FontId, RichText, Stroke};

// Graphite ramp, editor-style: surfaces step up in lightness, depth comes from hairlines.
pub const BG_CHROME: u32 = 0x161719; // title bar, sidebar, status bar, side panels
pub const BG_CONTENT: u32 = 0x1B1C1F; // main working area
pub const SURFACE: u32 = 0x25272B; // controls at rest
pub const SURFACE_HOVER: u32 = 0x2D2F34;
pub const SURFACE_ACTIVE: u32 = 0x35383E;
pub const BORDER: u32 = 0x2A2C31; // hairlines
pub const BORDER_STRONG: u32 = 0x3A3D44; // control outlines
pub const TEXT: u32 = 0xE3E4E7;
pub const TEXT_2: u32 = 0xA2A5AC;
pub const TEXT_3: u32 = 0x6F737B;
pub const ACCENT: u32 = 0x2F6BD6; // primary button fill, white text 5:1
pub const ACCENT_INK: u32 = 0x6FA4F7; // accent used as text, selection, progress
pub const OK: u32 = 0x76B98A;
pub const ERROR: u32 = 0xE0727A;
pub const WARN: u32 = 0xD3A35A;

pub const ROW: f32 = 28.0;
pub const TOOLBAR: f32 = 40.0;

pub fn color(hex: u32, monochrome: bool) -> Color32 {
    let [_, r, g, b] = hex.to_be_bytes();
    if monochrome {
        let gray = (r as f32 * 0.2126 + g as f32 * 0.7152 + b as f32 * 0.0722).round() as u8;
        Color32::from_gray(gray)
    } else {
        Color32::from_rgb(r, g, b)
    }
}

pub fn translucent(hex: u32, alpha: u8, monochrome: bool) -> Color32 {
    let c = color(hex, monochrome);
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

pub fn hairline(monochrome: bool) -> Stroke {
    Stroke::new(1.0_f32, color(BORDER, monochrome))
}

pub fn setup(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let root = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "C:/Windows".into())
        .join("Fonts");
    for (name, file, family) in [
        ("Segoe UI", "segoeui.ttf", FontFamily::Proportional),
        (
            "Segoe Semibold",
            "seguisb.ttf",
            FontFamily::Name("semibold".into()),
        ),
        (
            "Segoe Fluent Icons",
            "SegoeIcons.ttf",
            FontFamily::Name("icons".into()),
        ),
        ("Consolas", "consola.ttf", FontFamily::Monospace),
    ] {
        if let Ok(bytes) = std::fs::read(root.join(file)) {
            fonts
                .font_data
                .insert(name.into(), egui::FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(family)
                .or_default()
                .insert(0, name.into());
        }
    }
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    fonts
        .families
        .entry(FontFamily::Name("semibold".into()))
        .or_insert_with(|| fallback.clone());
    fonts
        .families
        .entry(FontFamily::Name("icons".into()))
        .or_insert(fallback);
    ctx.set_fonts(fonts);
    ctx.style_mut(|style| {
        use egui::TextStyle::*;
        style.text_styles.insert(Body, FontId::proportional(13.0));
        style.text_styles.insert(Button, FontId::proportional(13.0));
        style.text_styles.insert(Small, FontId::proportional(12.0));
        style.text_styles.insert(Monospace, FontId::monospace(12.0));
        style.spacing.button_padding = egui::vec2(10.0, 4.0);
        style.spacing.item_spacing = egui::vec2(8.0, 4.0);
        style.spacing.interact_size = egui::vec2(24.0, 26.0);
        style.spacing.combo_width = 220.0;
        style.spacing.icon_width = 14.0;
        style.spacing.icon_width_inner = 8.0;
        style.spacing.menu_margin = egui::Margin::same(4);
        style.spacing.window_margin = egui::Margin::same(16);
        style.spacing.scroll = egui::style::ScrollStyle::thin();
        style.interaction.selectable_labels = false;
        style.animation_time = 0.08;
    });
}

pub fn apply(ctx: &egui::Context, monochrome: bool) {
    let c = |hex| color(hex, monochrome);
    let mut v = egui::Visuals::dark();
    v.override_text_color = Some(c(TEXT));
    v.panel_fill = c(BG_CONTENT);
    v.window_fill = c(BG_CHROME);
    v.window_stroke = Stroke::new(1.0_f32, c(BORDER_STRONG));
    v.window_corner_radius = egui::CornerRadius::same(6);
    v.window_shadow = egui::Shadow {
        offset: [0, 6],
        blur: 20,
        spread: 0,
        color: Color32::from_black_alpha(110),
    };
    v.popup_shadow = egui::Shadow {
        offset: [0, 4],
        blur: 12,
        spread: 0,
        color: Color32::from_black_alpha(90),
    };
    v.menu_corner_radius = egui::CornerRadius::same(6);
    v.selection.bg_fill = translucent(ACCENT, 150, monochrome);
    v.selection.stroke = Stroke::new(1.0_f32, c(TEXT));
    v.hyperlink_color = c(ACCENT_INK);
    v.faint_bg_color = c(SURFACE);
    v.extreme_bg_color = c(0x131416); // text field wells
    v.text_cursor.stroke = Stroke::new(1.5_f32, c(ACCENT_INK));
    for (w, fill, stroke) in [
        (&mut v.widgets.inactive, SURFACE, BORDER_STRONG),
        (&mut v.widgets.hovered, SURFACE_HOVER, 0x484B53),
        (&mut v.widgets.active, SURFACE_ACTIVE, 0x52565E),
        (&mut v.widgets.open, SURFACE_HOVER, 0x484B53),
    ] {
        w.bg_fill = c(fill);
        w.weak_bg_fill = c(fill);
        w.bg_stroke = Stroke::new(1.0_f32, c(stroke));
        w.fg_stroke = Stroke::new(1.0_f32, c(TEXT));
        w.corner_radius = egui::CornerRadius::same(4);
        w.expansion = 0.0;
    }
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, c(TEXT));
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, c(TEXT_2));
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, c(BORDER));
    v.widgets.noninteractive.bg_fill = c(BG_CONTENT);
    v.widgets.noninteractive.corner_radius = egui::CornerRadius::same(4);
    v.striped = false;
    v.collapsing_header_frame = false;
    ctx.set_visuals(v);
}

pub fn icon(glyph: char, size: f32, monochrome: bool) -> RichText {
    RichText::new(glyph.to_string())
        .font(FontId::new(size, FontFamily::Name("icons".into())))
        .color(color(TEXT_2, monochrome))
}
pub fn semibold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Name("semibold".into())))
}
pub fn muted(ui: &mut egui::Ui, text: impl Into<String>, monochrome: bool) {
    ui.label(RichText::new(text.into()).color(color(TEXT_2, monochrome)));
}
pub fn faint(text: impl Into<String>, monochrome: bool) -> RichText {
    RichText::new(text).size(12.0).color(color(TEXT_3, monochrome))
}
pub fn mono(text: impl Into<String>, monochrome: bool) -> RichText {
    RichText::new(text).monospace().color(color(TEXT_2, monochrome))
}
pub fn accent(text: &str, monochrome: bool) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).color(Color32::WHITE))
        .fill(color(ACCENT, monochrome))
        .stroke(Stroke::new(1.0_f32, color(0x3F7BE6, monochrome)))
}
/// Borderless button for row actions, like editor toolbar buttons: no frame until hovered.
pub fn ghost(ui: &mut egui::Ui, button: egui::Button<'_>) -> egui::Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets.inactive;
        w.weak_bg_fill = Color32::TRANSPARENT;
        w.bg_stroke = Stroke::NONE;
        ui.add(button)
    })
    .inner
}
pub fn icon_button(ui: &mut egui::Ui, glyph: char, hint: &str, monochrome: bool) -> egui::Response {
    let button = egui::Button::new(
        RichText::new(glyph.to_string())
            .font(FontId::new(12.0, FontFamily::Name("icons".into())))
            .color(color(TEXT_2, monochrome)),
    )
    .min_size(egui::vec2(24.0, 24.0));
    ghost(ui, button).on_hover_text(hint)
}

/// A bordered group, like a settings section or form panel.
pub fn panel(monochrome: bool) -> egui::Frame {
    egui::Frame::NONE
        .fill(color(BG_CHROME, monochrome))
        .stroke(hairline(monochrome))
        .corner_radius(6)
        .inner_margin(16)
}

pub fn section(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    id: &str,
    margin: egui::Margin,
    contents: impl FnOnce(&mut egui::Ui),
) {
    ui.scope_builder(egui::UiBuilder::new().id_salt(id).max_rect(rect), |ui| {
        ui.set_clip_rect(rect);
        egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
            contents(ui);
        });
    });
}

/// Page toolbar: title and quiet meta on the left, actions on the right, hairline below.
pub fn toolbar(
    ui: &mut egui::Ui,
    title: &str,
    meta: &str,
    monochrome: bool,
    actions: impl FnOnce(&mut egui::Ui),
) {
    let rect = egui::Rect::from_min_size(
        ui.max_rect().min,
        egui::vec2(ui.max_rect().width(), TOOLBAR),
    );
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, hairline(monochrome));
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(egui::vec2(16.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.label(semibold(title, 13.0));
            ui.add_space(4.0);
            ui.label(faint(meta, monochrome));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), actions);
        },
    );
    ui.advance_cursor_after_rect(rect);
}

pub fn empty(ui: &mut egui::Ui, glyph: char, title: &str, hint: &str, monochrome: bool) {
    let rect = ui.available_rect_before_wrap();
    ui.scope_builder(
        egui::UiBuilder::new().max_rect(egui::Rect::from_center_size(
            rect.center(),
            egui::vec2(rect.width(), 96.0),
        )),
        |ui| {
            ui.vertical_centered(|ui| {
                ui.label(icon(glyph, 24.0, monochrome).color(color(TEXT_3, monochrome)));
                ui.add_space(8.0);
                ui.label(RichText::new(title).color(color(TEXT, monochrome)));
                ui.label(faint(hint, monochrome));
            });
        },
    );
}

pub fn field_label(ui: &mut egui::Ui, label: &str, monochrome: bool) {
    ui.label(RichText::new(label).size(12.0).color(color(TEXT_2, monochrome)));
}

pub fn choice<T: PartialEq + Clone>(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    value: &mut T,
    items: &[(T, &str)],
    monochrome: bool,
) {
    field_label(ui, label, monochrome);
    let selected = items
        .iter()
        .find(|(v, _)| v == value)
        .map(|(_, label)| *label)
        .unwrap_or("Custom");
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = ROW;
        egui::ComboBox::from_id_salt(id)
            .width(ui.available_width())
            .icon(move |ui, rect, _, _, _| chevron(ui.painter(), rect.center(), 1.0, color(TEXT_2, monochrome)))
            .selected_text(selected)
            .show_ui(ui, |ui| {
                for (v, label) in items {
                    ui.selectable_value(value, v.clone(), *label);
                }
            });
    });
    ui.add_space(12.0);
}

/// Segmented control: one row of joined options, the selected one raised.
pub fn segmented<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    value: &mut T,
    items: &[(T, &str)],
    monochrome: bool,
) -> bool {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, ROW), egui::Sense::hover());
    let p = ui.painter();
    p.rect(
        rect,
        4,
        color(0x131416, monochrome),
        Stroke::new(1.0_f32, color(BORDER_STRONG, monochrome)),
        egui::StrokeKind::Inside,
    );
    let each = (width - 4.0) / items.len() as f32;
    let mut changed = false;
    for (i, (v, label)) in items.iter().enumerate() {
        let cell = egui::Rect::from_min_size(
            rect.min + egui::vec2(2.0 + each * i as f32, 2.0),
            egui::vec2(each, ROW - 4.0),
        );
        let response = ui.interact(cell, ui.id().with(("segment", i)), egui::Sense::click());
        let selected = *value == *v;
        if selected {
            ui.painter().rect(
                cell,
                3,
                color(SURFACE_ACTIVE, monochrome),
                Stroke::new(1.0_f32, color(0x4A4D55, monochrome)),
                egui::StrokeKind::Inside,
            );
        } else if response.hovered() {
            ui.painter().rect_filled(cell, 3, color(SURFACE, monochrome));
        }
        ui.painter().text(
            cell.center(),
            egui::Align2::CENTER_CENTER,
            *label,
            FontId::proportional(13.0),
            color(if selected { TEXT } else { TEXT_2 }, monochrome),
        );
        if response.clicked() && !selected {
            *value = *v;
            changed = true;
        }
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, *label)
        });
    }
    changed
}

/// Status dot, the app's one signature mark: queue and job state.
pub fn dot(ui: &egui::Ui, center: egui::Pos2, hex: u32, monochrome: bool) {
    ui.painter().circle_filled(center, 3.5, color(hex, monochrome));
}

/// Recolor a single-color mark (alpha kept) so the brand asset follows the palette.
pub fn tint_mark(rgba: &mut [u8], hex: u32) {
    let [_, r, g, b] = hex.to_be_bytes();
    for px in rgba.chunks_exact_mut(4) {
        px[..3].copy_from_slice(&[r, g, b]);
    }
}

/// Icon glyph followed by text, for buttons that name a place, like a folder.
pub fn with_icon(glyph: char, text: &str, monochrome: bool) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let format = |font, hex| egui::TextFormat {
        font_id: font,
        color: color(hex, monochrome),
        valign: egui::Align::Center,
        ..Default::default()
    };
    job.append(&glyph.to_string(), 0.0, format(FontId::new(12.0, FontFamily::Name("icons".into())), TEXT_2));
    job.append(text, 8.0, format(FontId::proportional(13.0), TEXT));
    job
}

/// Thin chevron in place of egui's filled triangles; `turn` 0 points right, 1 points down.
pub fn chevron(painter: &egui::Painter, center: egui::Pos2, turn: f32, ink: Color32) {
    let (s, c) = (turn * std::f32::consts::FRAC_PI_2).sin_cos();
    let rot = |x: f32, y: f32| center + egui::vec2(x * c - y * s, x * s + y * c);
    painter.line(vec![rot(-1.5, -3.5), rot(2.0, 0.0), rot(-1.5, 3.5)], Stroke::new(1.5_f32, ink));
}
