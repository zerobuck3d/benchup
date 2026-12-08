use eframe::egui::{self, Color32, FontFamily, FontId, Stroke, TextStyle};

pub const INK: Color32 = Color32::from_rgb(39, 53, 46);
pub const MUTED: Color32 = Color32::from_rgb(122, 132, 123);
pub const ACCENT: Color32 = Color32::from_rgb(217, 72, 54);
pub const BORDER: Color32 = Color32::from_rgb(225, 228, 220);
pub const PAPER: Color32 = Color32::from_rgb(250, 251, 247);
pub const CANVAS: Color32 = Color32::from_rgb(240, 242, 234);
pub const GREEN: Color32 = Color32::from_rgb(78, 120, 91);

const PREFERENCE_KEY: &str = "benchup.theme.v1";
const PROJECT_TITLE_FONT: &str = "benchup.project-title.extra-bold";
const SIDEBAR_TITLE_FONT: &str = "benchup.sidebar-title";
const ROBOTO_FONT: &str = "benchup.roboto";

pub fn project_title_font() -> FontFamily {
    FontFamily::Name(PROJECT_TITLE_FONT.into())
}

pub(crate) fn sidebar_title_font(style: &egui::Style) -> FontId {
    style
        .text_styles
        .get(&TextStyle::Name(SIDEBAR_TITLE_FONT.into()))
        .cloned()
        .unwrap_or_else(|| TextStyle::Button.resolve(style))
}

// UI colors are independent of the colors used for model geometry and inference.
#[derive(Clone, Copy)]
pub struct Palette {
    pub ink: Color32,
    pub accent: Color32,
    pub muted: Color32,
    pub border: Color32,
    pub paper: Color32,
    pub canvas: Color32,
    pub surface: Color32,
    pub green: Color32,
    pub hovered: Color32,
    pub selected: Color32,
}

impl Palette {
    pub fn sidebar_fill(ui: &egui::Ui) -> Color32 {
        let colors = Self::for_ui(ui);
        if ui.visuals().dark_mode {
            colors.paper
        } else {
            colors.surface
        }
    }

    pub fn for_ui(ui: &egui::Ui) -> Self {
        Self::new(ui.visuals().dark_mode)
    }

    pub fn for_painter(p: &egui::Painter) -> Self {
        Self::new(p.ctx().global_style().visuals.dark_mode)
    }

    fn new(dark: bool) -> Self {
        if dark {
            Self {
                ink: Color32::from_rgb(229, 234, 226),
                accent: Color32::from_rgb(246, 142, 125),
                muted: Color32::from_rgb(163, 175, 163),
                border: Color32::from_rgb(65, 77, 67),
                paper: Color32::from_rgb(30, 37, 32),
                canvas: Color32::from_rgb(39, 47, 41),
                surface: Color32::from_rgb(35, 43, 37),
                green: Color32::from_rgb(143, 187, 151),
                hovered: Color32::from_rgb(51, 64, 53),
                selected: Color32::from_rgb(83, 49, 41),
            }
        } else {
            Self {
                ink: INK,
                accent: ACCENT,
                muted: MUTED,
                border: BORDER,
                paper: PAPER,
                canvas: CANVAS,
                surface: Color32::WHITE,
                green: GREEN,
                hovered: Color32::from_rgb(235, 239, 229),
                selected: Color32::from_rgb(248, 229, 218),
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct PartsTextColors {
    pub muted: Color32,
    pub faint: Color32,
}

impl PartsTextColors {
    pub(crate) fn for_ui(ui: &egui::Ui) -> Self {
        let colors = Palette::for_ui(ui);
        let background = Palette::sidebar_fill(ui);
        // Match the prototype's secondary text contrast using BenchUp's palette.
        let (muted, faint) = if ui.visuals().dark_mode { (0.67, 0.56) } else { (0.63, 0.43) };
        Self {
            muted: background.lerp_to_gamma(colors.ink, muted),
            faint: background.lerp_to_gamma(colors.ink, faint),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ControlPalette {
    pub ink: Color32,
    pub muted: Color32,
    pub surface: Color32,
    pub border: Color32,
    pub subtle: Color32,
    pub hover: Color32,
    pub focus: Color32,
    pub primary_hover: Color32,
}

impl ControlPalette {
    pub(crate) fn for_ui(ui: &egui::Ui) -> Self {
        Self::new(ui.visuals().dark_mode)
    }

    fn new(dark: bool) -> Self {
        let colors = Palette::new(dark);
        Self {
            ink: colors.ink,
            muted: if dark {
                colors.muted
            } else {
                colors.muted.lerp_to_gamma(colors.ink, 0.22)
            },
            surface: colors.surface,
            border: colors.border.lerp_to_gamma(colors.muted, 0.15),
            subtle: if dark {
                colors.canvas.lerp_to_gamma(colors.hovered, 0.65)
            } else {
                colors.canvas
            },
            hover: colors.hovered,
            focus: colors.accent,
            primary_hover: if dark {
                colors.ink.lerp_to_gamma(Color32::WHITE, 0.18)
            } else {
                colors.ink.lerp_to_gamma(colors.muted, 0.22)
            },
        }
    }
}

pub(crate) fn select_box<'a>(id_salt: impl egui::AsIdSalt) -> egui::ComboBox<'a> {
    egui::ComboBox::from_id_salt(id_salt).icon(|ui, rect, _, _| {
        crate::icons::dropdown_chevron(
            ui.painter(),
            rect.center(),
            ControlPalette::for_ui(ui).muted,
        );
    })
}

/// Give related choices one border and a soft inset selection.
pub(crate) fn segment_group<R>(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let colors = ControlPalette::for_ui(ui);
    egui::Frame::new()
        .fill(colors.surface)
        .stroke(Stroke::new(1., colors.border))
        .corner_radius(8)
        .inner_margin(2)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(2., 2.);
            ui.spacing_mut().button_padding = egui::vec2(7., 3.);
            ui.spacing_mut().interact_size.y = 26.;
            let visuals = ui.visuals_mut();
            visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            visuals.widgets.inactive.fg_stroke.color = colors.muted;
            visuals.widgets.inactive.bg_stroke = Stroke::NONE;
            visuals.widgets.hovered.bg_stroke = Stroke::NONE;
            for button in [
                &mut visuals.widgets.inactive,
                &mut visuals.widgets.hovered,
                &mut visuals.widgets.active,
            ] {
                button.corner_radius = egui::CornerRadius::same(6);
            }
            visuals.selection.bg_fill = colors.subtle;
            visuals.selection.stroke.color = colors.ink;
            ui.horizontal_wrapped(contents).inner
        })
        .inner
}

/// Grid lines stay visible against each theme's environment without competing
/// with model edges.
#[derive(Clone, Copy)]
pub struct GridPalette {
    pub major: Color32,
    pub minor: Color32,
}

impl GridPalette {
    pub fn for_ui(ui: &egui::Ui) -> Self {
        if ui.visuals().dark_mode {
            Self {
                major: Color32::from_rgb(83, 96, 83),
                minor: Color32::from_rgb(61, 72, 61),
            }
        } else {
            Self {
                major: Color32::from_rgb(161, 168, 148),
                minor: Color32::from_rgb(188, 194, 175),
            }
        }
    }
}

/// Theme defaults for model faces and their style previews. User paint and tag
/// colors stay independent of the theme.
#[derive(Clone, Copy)]
pub struct FacePalette {
    pub front: Color32,
    pub side: Color32,
    pub shaded_side: Color32,
    pub back: Color32,
    pub inactive: Color32,
    pub selected: Color32,
    pub hovered: Color32,
    pub paste: Color32,
    pub section: Color32,
    pub materials: [Color32; 3],
}

impl FacePalette {
    pub fn for_ui(ui: &egui::Ui) -> Self {
        Self::new(ui.visuals().dark_mode)
    }

    fn new(dark: bool) -> Self {
        if dark {
            Self {
                front: Color32::from_rgb(112, 128, 116),
                side: Color32::from_rgb(84, 101, 88),
                shaded_side: Color32::from_rgb(70, 88, 76),
                back: Color32::from_rgb(77, 100, 119),
                inactive: Color32::from_rgb(52, 62, 54),
                selected: Color32::from_rgb(136, 78, 57),
                hovered: Color32::from_rgb(78, 110, 76),
                paste: Color32::from_rgb(86, 117, 77),
                section: Color32::from_rgb(124, 79, 61),
                materials: [
                    Color32::from_rgb(162, 124, 68),
                    Color32::from_rgb(129, 71, 54),
                    Color32::from_rgb(63, 105, 91),
                ],
            }
        } else {
            Self {
                front: Color32::from_rgb(244, 247, 239),
                side: Color32::from_rgb(210, 218, 207),
                shaded_side: Color32::from_rgb(169, 183, 168),
                back: Color32::from_rgb(150, 172, 185),
                inactive: Color32::from_rgb(231, 234, 225),
                selected: Color32::from_rgb(244, 202, 181),
                hovered: Color32::from_rgb(208, 227, 202),
                paste: Color32::from_rgb(218, 232, 207),
                section: Color32::from_rgb(183, 133, 111),
                materials: [
                    Color32::from_rgb(233, 192, 128),
                    Color32::from_rgb(191, 108, 83),
                    Color32::from_rgb(106, 153, 139),
                ],
            }
        }
    }
}

pub fn apply(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        PROJECT_TITLE_FONT.into(),
        egui::FontData::from_static(include_bytes!(
            "../../../assets/fonts/NotoSansDisplay-ExtraBold.ttf"
        ))
        .into(),
    );
    fonts.font_data.insert(
        "benchup.chinese".into(),
        egui::FontData::from_static(include_bytes!(
            "../../../assets/fonts/NotoSansSC-Regular.otf"
        ))
        .into(),
    );
    fonts.font_data.insert(
        ROBOTO_FONT.into(),
        egui::FontData::from_static(include_bytes!(
            "../../../assets/fonts/Roboto[wdth,wght].ttf"
        ))
        .into(),
    );
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .extend(["benchup.chinese".into(), ROBOTO_FONT.into()]);
    }
    let mut title_fonts = fonts.families[&FontFamily::Proportional].clone();
    title_fonts.insert(0, PROJECT_TITLE_FONT.into());
    fonts.families.insert(project_title_font(), title_fonts);
    let mut sidebar_fonts = fonts.families[&FontFamily::Proportional].clone();
    sidebar_fonts.retain(|font| font != ROBOTO_FONT);
    sidebar_fonts.insert(0, ROBOTO_FONT.into());
    fonts
        .families
        .insert(FontFamily::Name(SIDEBAR_TITLE_FONT.into()), sidebar_fonts);
    ctx.set_fonts(fonts);
    ctx.set_style_of(egui::Theme::Light, style(false));
    ctx.set_style_of(egui::Theme::Dark, style(true));
    ctx.options_mut(|options| options.fallback_theme = egui::Theme::Light);
    ctx.set_theme(egui::ThemePreference::System);
}

pub fn restore_preference(ctx: &egui::Context, storage: Option<&dyn eframe::Storage>) {
    let saved =
        storage.and_then(|storage| crate::identity::preference_string(storage, PREFERENCE_KEY));
    let preference = match saved.as_deref() {
        Some("light") => egui::ThemePreference::Light,
        Some("dark") => egui::ThemePreference::Dark,
        _ => egui::ThemePreference::System,
    };
    ctx.set_theme(preference);
}

pub fn save_preference(ctx: &egui::Context, storage: &mut dyn eframe::Storage) {
    let preference = ctx.options(|options| options.theme_preference);
    storage.set_string(PREFERENCE_KEY, preference.name().to_owned());
    storage.flush();
}

fn style(dark: bool) -> egui::Style {
    let colors = Palette::new(dark);
    let controls = ControlPalette::new(dark);
    let mut style = egui::Style::default();
    style.interaction.tooltip_delay = 1.0;
    // Each newly hovered tool should wait, even after another tooltip was shown.
    style.interaction.tooltip_grace_time = 0.0;
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.override_text_color = Some(colors.ink);
    visuals.weak_text_color = Some(controls.muted);
    visuals.panel_fill = colors.paper;
    visuals.window_fill = colors.paper;
    visuals.faint_bg_color = colors.canvas;
    visuals.extreme_bg_color = colors.surface;
    visuals.text_edit_bg_color = Some(controls.surface);
    visuals.selection.bg_fill = colors.selected;
    visuals.selection.stroke = Stroke::new(1., controls.focus);
    visuals.menu_corner_radius = egui::CornerRadius::same(10);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1., colors.border);
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(8);
    for (state, fill, border) in [
        (
            &mut visuals.widgets.inactive,
            controls.surface,
            controls.border,
        ),
        (
            &mut visuals.widgets.hovered,
            controls.hover,
            controls.border,
        ),
        (&mut visuals.widgets.active, controls.subtle, controls.focus),
        (&mut visuals.widgets.open, controls.subtle, controls.focus),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1., border);
        state.fg_stroke = Stroke::new(1., controls.ink);
        state.corner_radius = egui::CornerRadius::same(8);
        state.expansion = 0.;
    }
    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8., 8.);
    style.spacing.button_padding = egui::vec2(10., 5.);
    style.spacing.interact_size = egui::vec2(32., 32.);
    style.spacing.icon_spacing = 6.;
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(13., FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(13., FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Name(SIDEBAR_TITLE_FONT.into()),
        FontId::new(13., FontFamily::Name(SIDEBAR_TITLE_FONT.into())),
    );
    style
        .text_styles
        .insert(TextStyle::Small, FontId::new(11., FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(20., FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(12., FontFamily::Monospace),
    );
    style
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_ui::ContextExt as _;

    #[test]
    fn native_controls_share_the_outline_and_segment_selection_in_both_themes() {
        for (theme, dark) in [(egui::Theme::Light, false), (egui::Theme::Dark, true)] {
            let ctx = egui::Context::default();
            ctx.set_style_of(theme, style(dark));
            ctx.set_theme(theme);
            let colors = ControlPalette::new(dark);
            let mut text = "Board".to_owned();
            let mut centers = [egui::Pos2::ZERO; 4];
            let output = ctx.run_test_ui(egui::RawInput::default(), |ui| {
                centers[0] = ui.button("Save").rect.center();
                centers[1] = ui.text_edit_singleline(&mut text).rect.center();
                centers[2] = select_box("material")
                    .selected_text("Oak")
                    .show_ui(ui, |_| ())
                    .response
                    .rect
                    .center();
                centers[3] = segment_group(ui, |ui| {
                    let selected = ui.add(egui::Button::new("Along length").selected(true));
                    ui.button("Across");
                    selected.rect.center()
                });
            });
            for center in centers {
                assert!(
                    output.shapes.iter().any(|shape| {
                        matches!(&shape.shape, egui::Shape::Rect(rect)
                        if rect.rect.contains(center)
                            && rect.corner_radius == egui::CornerRadius::same(8)
                            && rect.stroke.color == colors.border)
                    }),
                    "Missing control outline in {theme:?}"
                );
            }
            assert!(output.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Rect(rect)
                    if rect.rect.contains(centers[3]) && rect.fill == colors.subtle)
            }));
        }
    }
}
