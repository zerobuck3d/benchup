//! Native controls using the workshop prototype's monochrome icon strip.
use super::*;
pub(super) use workshop_controls::{border, group_heading, muted};

pub(super) fn icon(ui: &egui::Ui, index: usize, rect: Rect, color: Color32) {
    let key = egui::Id::unique("joinery_workshop_icons");
    let atlas = ui
        .ctx()
        .data_mut(|d| d.get_temp::<egui::TextureHandle>(key))
        .unwrap_or_else(|| {
            let image =
                image::load_from_memory(include_bytes!("../../../assets/joinery-tools.png"))
                    .expect("bundled workshop icons")
                    .to_rgba8();
            let texture = ui.ctx().load_texture(
                "joinery tools",
                egui::ColorImage::from_rgba_unmultiplied(
                    [image.width() as usize, image.height() as usize],
                    image.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            );
            ui.ctx().data_mut(|d| d.insert_temp(key, texture.clone()));
            texture
        });
    let uv = Rect::from_min_max(
        egui::pos2(index as f32 / 15., 0.),
        egui::pos2((index + 1) as f32 / 15., 1.),
    );
    ui.painter().image(atlas.id(), rect, uv, color);
}

pub(super) fn eye(color: Color32) -> egui::Atom<'static> {
    egui::Atom::paint(Vec2::splat(16.), move |ui, args| {
        icon(ui, 11, args.rect, color)
    })
}

pub(in crate::app) fn move_arrows(color: Color32) -> egui::Atom<'static> {
    egui::Atom::paint(Vec2::splat(16.), move |ui, args| {
        icon(ui, 12, args.rect, color)
    })
}

pub(super) fn glyph(kind: JointKind) -> usize {
    match kind {
        JointKind::MortiseTenon => 1,
        JointKind::Dowel => 2,
        JointKind::PocketScrew | JointKind::Screw => 4,
        JointKind::Domino | JointKind::Groove | JointKind::TongueGroove => 3,
        JointKind::Dovetail => 5,
        JointKind::HalfLap | JointKind::Rabbet => 6,
        JointKind::Finger => 7,
        JointKind::Biscuit => 9,
        JointKind::LooseTongue => 8,
    }
}

/// The icon strip has a single screw, used by pocket screws. Draw the straight
/// one as a countersunk screw crossing from one board into the next.
fn paint_kind(ui: &egui::Ui, kind: JointKind, rect: Rect, color: Color32) {
    if kind != JointKind::Screw {
        return icon(ui, glyph(kind), rect, color);
    }
    let at = |x: f32, y: f32| rect.min + rect.size() * egui::vec2(x, y);
    let stroke = egui::Stroke::new(rect.width() / 16., color);
    let painter = ui.painter();
    for board in [
        [at(0.1, 0.12), at(0.4, 0.12), at(0.4, 0.88), at(0.1, 0.88)],
        [at(0.4, 0.26), at(0.94, 0.26), at(0.94, 0.74), at(0.4, 0.74)],
    ] {
        painter.add(egui::Shape::closed_line(board.to_vec(), stroke));
    }
    painter.add(egui::Shape::convex_polygon(
        vec![at(0.1, 0.32), at(0.26, 0.46), at(0.72, 0.46), at(0.8, 0.5), at(0.72, 0.54), at(0.26, 0.54), at(0.1, 0.68)],
        color,
        egui::Stroke::NONE,
    ));
}

pub(super) fn quiet_fill(ui: &egui::Ui) -> Color32 {
    ControlPalette::for_ui(ui).subtle
}

pub(super) fn short_label(kind: JointKind, rail: bool) -> &'static str {
    match kind {
        JointKind::MortiseTenon if rail => tr!("joinery.tool_mortise"),
        JointKind::MortiseTenon => tr!("joinery.tile_mortise"),
        JointKind::Domino => tr!("joinery.tile_loose_tenon"),
        JointKind::PocketScrew if rail => tr!("joinery.tool_screws"),
        JointKind::Finger if rail => tr!("joinery.tool_finger"),
        _ => kind.label(),
    }
}

pub(super) fn group_separator(ui: &mut egui::Ui) {
    ui.add(egui::Separator::default().spacing(8.));
}

use benchup_core::router::Settings as ProfileSettings;
use router::library::{self, Library};

#[derive(Clone, Copy)]
enum JointTile<'a> {
    Standard(JointKind),
    Profile(&'a ProfileSettings),
}

impl<'a> JointTile<'a> {
    fn label(self) -> &'a str {
        match self {
            Self::Standard(kind) => short_label(kind, false),
            // Distinguish the fixed straight cutter from the existing
            // ratio-based tongue-and-groove joint.
            Self::Profile(p) if p.bit.as_ref().is_some_and(|b| b.name.is_empty() && b.joint()) => tr!("bits.straight"),
            Self::Profile(p) => library::name(p),
        }
    }
}

pub(super) fn select_profile(settings: &mut JointSettings, mut profile: ProfileSettings) {
    let Some(bit) = profile.bit.as_mut().filter(|bit| bit.paired()) else { return; };
    // The edge brush's pass selection has no meaning for a two-board joint.
    std::sync::Arc::make_mut(bit).cope = false;
    settings.kind = JointKind::TongueGroove;
    settings.matched = Some(profile);
    settings.clearance = 0.;
    settings.trim = TrimBoard::None;
}

pub(super) fn selector(ui: &mut egui::Ui, settings: &mut JointSettings, library: &Library) {
    use JointKind::*;
    let standard = [
        MortiseTenon,
        Dowel,
        Domino,
        PocketScrew,
        Screw,
        Dovetail,
        HalfLap,
        Finger,
        Groove,
        Biscuit,
        Rabbet,
        TongueGroove,
        LooseTongue,
    ];
    group_heading(ui, tr!("joinery.type_heading"), None);
    let mut choices: Vec<_> = standard.into_iter().map(JointTile::Standard)
        .chain(library.factory_joints().iter().map(JointTile::Profile))
        .chain(library.joints().map(JointTile::Profile))
        .collect();

    // A fitted or edited instance can have different dimensions. Prefer the
    // exact library entry, then its name. Keep a project-only snapshot usable
    // when opening a file on a computer without its original library.
    let selected = if let Some(active) = settings.matched.as_ref() {
        choices.iter().position(|tile| matches!(tile, JointTile::Profile(p) if *p == active))
            .or_else(|| choices.iter().position(|tile| matches!(tile,
                JointTile::Profile(p) if library::name(p) == library::name(active))))
            .unwrap_or_else(|| {
                choices.push(JointTile::Profile(active));
                choices.len() - 1
            })
    } else {
        choices.iter().position(|tile| matches!(tile, JointTile::Standard(kind) if *kind == settings.kind)).unwrap()
    };
    let mut picked = None;
    let tiles: Vec<_> = choices.into_iter().enumerate().collect();
    workshop_controls::tile_grid(ui, &tiles, |(_, tile)| tile.label(), |ui, (i, tile), label, size| {
        let response = workshop_controls::tile(ui, label, i == selected, size, |ui, rect, color| {
            match tile {
                JointTile::Standard(kind) => paint_kind(ui, kind, rect, color),
                JointTile::Profile(p) => {
                    let width = (size.x - 10.).min(62.);
                    library::section(ui, Rect::from_center_size(rect.center(), egui::vec2(width, rect.height())), p);
                }
            }
        });
        let title = match tile {
            JointTile::Standard(kind) => kind.label(),
            JointTile::Profile(p) => library::name(p),
        };
        if response.on_hover_text(title).clicked() && i != selected {
            picked = Some(tile);
        }
    });
    match picked {
        Some(JointTile::Standard(kind)) => {
            if settings.matched.take().is_some() {
                settings.clearance = JointSettings::default().clearance;
            }
            settings.kind = kind;
        }
        Some(JointTile::Profile(p)) => select_profile(settings, p.clone()),
        None => {}
    }
}

fn dimension(
    ui: &mut egui::Ui,
    units: UnitSettings,
    label: &str,
    value: &mut f64,
    range: Option<std::ops::RangeInclusive<f64>>,
) -> bool {
    ControlPalette::for_ui(ui)
        .dimension_frame(ui, egui::Margin::symmetric(9, 6), range.is_some(), |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 1.;
            ui.spacing_mut().interact_size.y = 20.;
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.label(RichText::new(label).size(text_size::SMALL).color(muted(ui)));
                if let Some(range) = range {
                    ui.style_mut().drag_value_text_style = egui::TextStyle::Body;
                    ui.style_mut().text_styles.insert(egui::TextStyle::Body, semibold(text_size::VALUE));
                    ui.spacing_mut().button_padding = Vec2::ZERO;
                    ui.spacing_mut().interact_size.x = 0.;
                    ui.add_sized(
                        [ui.available_width(), 21.],
                        precision::length_drag(value, units).range(range).clip_text(true),
                    ).accessible_name(label)
                } else {
                    ui.label(RichText::new(units.format_workshop_length(*value))
                        .font(semibold(text_size::VALUE)).color(muted(ui)))
                }
            })
            .inner
        })
        .changed()
}

fn segment_row<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    key: &str,
    label: &str,
    value: &mut T,
    options: &[(T, &str)],
) {
    use crate::inspector_table::{Column, InspectorTable};
    let width = ui.available_width();
    InspectorTable::new(
        width,
        [Column::fixed(104_f32.min(width * 0.32)), Column::flex(1.)],
    )
    .row(ui, key, |col, ui| {
        if col == 0 {
            ui.label(RichText::new(label).size(text_size::BODY).color(muted(ui)));
            return;
        }
        crate::theme::segment_group(ui, |ui| {
            let count = options.len() as f32;
            let option_width =
                ((ui.available_width() - ui.spacing().item_spacing.x * (count - 1.)) / count)
                    .floor();
            for &(choice, text) in options {
                let button = egui::Button::new(RichText::new(text).size(text_size::SECONDARY))
                    .selected(*value == choice)
                    .wrap();
                if ui.add_sized([option_width, 26.], button).clicked() {
                    *value = choice;
                }
            }
        });
    });
}

pub(super) fn tenon_fields(
    ui: &mut egui::Ui,
    units: UnitSettings,
    s: &mut JointSettings,
    size: DVec3,
    receiver_depth: f64,
) {
    use crate::inspector_table::{Column, InspectorTable};
    let d = s.depth_axis;
    let u = s.width_axis;
    let v = 3 - d - u;
    let mut table = InspectorTable::new(ui.available_width(), [Column::flex(1.); 3]);
    table.row(ui, "tenon_profile", |col, ui| {
        if col == 2 {
            let mut length = s.tenon_length.unwrap_or(size[d]);
            if dimension(ui, units, tr!("app.length"), &mut length, Some(0.00001..=size[d])) {
                s.tenon_length = Some(length);
            }
        } else {
            let (span, ratio, label) = if col == 0 {
                (size[u], &mut s.width_ratio, tr!("stock_settings.thickness"))
            } else {
                (size[v], &mut s.height_ratio, tr!("app.width"))
            };
            let mut value = span * *ratio;
            if dimension(ui, units, label, &mut value, Some(span * 0.1..=span * 0.9)) {
                *ratio = (value / span).clamp(0.1, 0.9);
            }
        }
    });
    table.row(ui, "tenon_shoulders", |col, ui| {
        if col == 2 {
            dimension(
                ui, units,
                tr!("joinery.cheeks"),
                &mut (size[u] * (1. - s.width_ratio) * 0.5),
                None,
            );
        } else {
            let total = size[v] * (1. - s.height_ratio);
            let lower = total * s.shoulder_balance;
            let (label, mut value, other) = if col == 0 {
                (tr!("joinery.top_shoulder"), total - lower, lower)
            } else {
                (tr!("joinery.bottom_shoulder"), lower, total - lower)
            };
            if dimension(
                ui, units,
                label,
                &mut value,
                Some((size[v] * 0.1 - other).max(0.)..=(size[v] * 0.9 - other).max(0.)),
            ) {
                s.height_ratio = (1. - (value + other) / size[v]).clamp(0.1, 0.9);
                s.shoulder_balance = if col == 0 { other } else { value } / (value + other);
            }
        }
    });
    let normal = units.format_workshop_length(0.0002);
    segment_row(
        ui,
        "tenon_fit",
        tr!("joinery.fit_label"),
        &mut s.clearance,
        &[
            (0., tr!("joinery.tight")),
            (0.0002, normal.as_str()),
            (0.0005, tr!("joinery.loose")),
        ],
    );
    let pegged = tr!("joinery.pegged", diameter = units.format_workshop_length(benchup_core::joinery::PEG_DIAMETER));
    for (key, label, field, off, on) in [
        (
            "ends",
            tr!("joinery.ends"),
            &mut s.mitred,
            tr!("joinery.square"),
            tr!("joinery.mitred"),
        ),
        (
            "haunch",
            tr!("joinery.haunch"),
            &mut s.haunched,
            tr!("common.none"),
            tr!("joinery.haunched"),
        ),
        (
            "peg",
            tr!("joinery.peg"),
            &mut s.pegged,
            tr!("common.none"),
            pegged.as_str(),
        ),
    ] {
        segment_row(ui, key, label, field, &[(false, off), (true, on)]);
    }
    let length = s.tenon_length.unwrap_or(size[d]);
    let mut depth = InspectorTable::new(ui.available_width(), [Column::flex(1.); 2]);
    depth.row(ui, "tenon_mortise_depth", |col, ui| {
        let mut extra = s.mortise_extra_depth;
        if col == 0 {
            if dimension(
                ui, units,
                tr!("joinery.extra_depth"),
                &mut extra,
                Some(0. ..=(receiver_depth - length).max(0.)),
            ) {
                s.mortise_extra_depth = extra;
            }
        } else {
            dimension(ui, units, tr!("joinery.depth"), &mut (length + extra), None);
        }
    });
}
