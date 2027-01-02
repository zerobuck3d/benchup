//! Personal router bits live in inspector preferences. A project receives a
//! snapshot when a joint or a validated group of edge cuts is committed.
use super::*;
use crate::modal::primary_button_with_icon;
use benchup_core::{
    LengthUnit,
    router::{Bit, Node, Pattern},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
#[path = "profile_art.rs"]
mod art;
#[path = "profile_detail.rs"]
mod detail;
#[path = "profile_matched.rs"]
mod matched;
use matched::{SetShape, SetView};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Choice {
    Set(usize),
    Personal(usize),
    Standard(Profile),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::app) struct Library {
    pub(in crate::app) saved: Vec<Settings>,
    sets: Vec<Settings>,
    set_view: SetView,
    new_joint: bool,
    new_shape: SetShape,
    current: Choice,
    view: usize,
    gap: f32,
    angles: Option<[f64; 2]>,
    tool: usize,
    snap: bool,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            saved: vec![],
            set_view: SetView::Draw,
            new_joint: false,
            new_shape: SetShape::Shaker,
            sets: vec![
                Settings::matched_bit(Pattern::Shaker),
                Settings::matched_bit(Pattern::Ogee),
                matched::new_joint(),
            ],
            current: Choice::Set(0),
            view: 0,
            gap: 0.8,
            angles: None,
            tool: 0,
            snap: true,
        }
    }
}

impl Library {
    pub(super) fn sanitize(&mut self) {
        self.saved.retain(|s| s.bit.is_some() && s.valid());
        // Append new factory sets without dropping the user's existing dimensions.
        let defaults = Self::default().sets;
        self.sets.truncate(defaults.len());
        self.sets.extend_from_slice(&defaults[self.sets.len()..]);
        for (set, original) in self.sets.iter_mut().zip(defaults) {
            if !set.valid()
                || set.bit.as_ref().map(|b| &b.pattern) != original.bit.as_ref().map(|b| &b.pattern)
            {
                *set = original;
            }
        }
        if !match self.current {
            Choice::Set(i) => i < self.sets.len(),
            Choice::Personal(i) => i < self.saved.len(),
            Choice::Standard(p) => SHAPING_PROFILES.contains(&p),
        } {
            self.current = Choice::Set(0);
        }
        // Retired Door (2) and unknown views fall back to 3D detail.
        if self.view > 1 {
            self.view = 0;
        }
        self.tool = self.tool.min(2);
        self.angles = self
            .angles
            .filter(|[yaw, pitch]| yaw.is_finite() && pitch.is_finite());
        self.gap = self.gap.clamp(0., 1.);
    }

    pub(in crate::app) fn joints(&self) -> impl Iterator<Item = &Settings> {
        self.saved.iter().filter(|profile| paired(profile))
    }

    pub(in crate::app) fn factory_joints(&self) -> &[Settings] {
        &self.sets
    }

    pub(in crate::app) fn matching(&self, s: &Settings) -> Option<usize> {
        let bit = s.bit.as_ref()?;
        self.saved.iter().position(|item| {
            item.bit.as_ref().is_some_and(|b| {
                b.name == bit.name
                    && b.pattern == bit.pattern
                    && b.stock == bit.stock
                    && b.clearance == bit.clearance
                    && item.width == s.width
                    && item.depth == s.depth
                    && item.offset == s.offset
            })
        })
    }

    fn save(&mut self, index: Option<usize>, settings: Settings) {
        let i = if let Some(i) = index {
            self.saved[i] = settings;
            i
        } else {
            self.saved.insert(0, settings);
            0
        };
        self.current = Choice::Personal(i);
    }
}

#[derive(Default)]
pub(in crate::app) struct Dialog {
    // Search and category last only until the library closes.
    search: String,
    filter: usize,
    edit: Option<Sketch>,
    delete: bool,
    working: Settings,
    detail: detail::Detail,
}

struct Sketch {
    original: Settings,
    draft: Settings,
    index: Option<usize>,
    point: usize,
    dragging: bool,
    recorded_drag: bool,
    copy_of: Option<String>,
    handle: Option<matched::Handle>,
    undo: Vec<(Settings, usize)>,
    redo: Vec<(Settings, usize)>,
    confirm_discard: bool,
}

fn bit_mut(settings: &mut Settings) -> &mut Bit {
    Arc::make_mut(settings.bit.as_mut().expect("library profile"))
}

fn stock(settings: &Settings) -> f64 {
    settings.bit.as_ref().map_or(0.01905, |b| b.stock)
}

fn paired(s: &Settings) -> bool {
    s.bit.as_ref().is_some_and(|b| b.paired())
}
fn joint(s: &Settings) -> bool {
    s.bit.as_ref().is_some_and(|b| b.joint())
}

pub(in crate::app) fn pair_label(s: &Settings) -> &'static str {
    if joint(s) {
        tr!("bits.joint_set")
    } else {
        tr!("bits.pair")
    }
}

fn cope(s: &Settings) -> bool {
    s.bit.as_ref().is_some_and(|b| b.cope)
}
pub(in crate::app) fn name(s: &Settings) -> &str {
    s.bit
        .as_ref()
        .map_or_else(|| s.profile.label(), |b| b.title())
}

fn contour(s: &Settings, right: bool) -> Result<Vec<DVec2>, &'static str> {
    if s.bit.is_some() {
        if cope(s) == right {
            return s.bit_contour(stock(s));
        }
        let mut pass = s.clone();
        bit_mut(&mut pass).cope = right;
        return pass.bit_contour(stock(s));
    }
    let mut path = s.square_corner_boundary()?;
    if s.profile == Profile::Groove {
        path.splice(0..0, [DVec2::ZERO, DVec2::new(s.offset, 0.)]);
    }
    if path.last().is_none_or(|p| p.x >= stock(s)) {
        return Err(tr!("router.profile_does_not_fit"));
    }
    path.push(DVec2::new(stock(s), 0.));
    Ok(path.into_iter().map(|p| DVec2::new(p.y, p.x)).collect())
}

impl Sketch {
    fn new(source: Option<&Settings>, index: Option<usize>) -> Self {
        let mut draft = source
            .cloned()
            .unwrap_or_else(|| Settings::matched_bit(Pattern::Shaker));
        let title = match source {
            None => tr!("bits.custom").to_owned(),
            Some(s) if index.is_some() => name(s).to_owned(),
            Some(s) => format!("{}{}", tr!("app.copy"), name(s)),
        };
        if draft.bit.is_none() || source.is_none() {
            let nodes = if source.is_some() {
                contour(&draft, false)
                    .unwrap()
                    .into_iter()
                    .map(|p| Node::new(p.x, p.y))
                    .collect()
            } else {
                vec![
                    Node::new(0.008, 0.),
                    Node {
                        depth: 0.003,
                        height: 0.005,
                        bend: -0.0012,
                    },
                    Node::new(0.003, 0.008),
                    Node::new(0., 0.008),
                    Node::new(0., 0.01905),
                ]
            };
            draft.profile = Profile::Library;
            draft.bit = Some(Arc::new(Bit {
                name: String::new(),
                pattern: Pattern::Drawn(nodes),
                stock: 0.01905,
                clearance: 0.,
                cope: false,
            }));
        }
        if paired(&draft) {
            matched::make_editable(&mut draft);
        }
        bit_mut(&mut draft).name = title.chars().take(55).collect();
        Self::from_draft(
            draft,
            index,
            source
                .filter(|_| index.is_none())
                .map(|s| name(s).to_owned()),
        )
    }

    fn from_draft(draft: Settings, index: Option<usize>, copy_of: Option<String>) -> Self {
        Self {
            original: draft.clone(),
            draft,
            index,
            point: 1,
            dragging: false,
            recorded_drag: false,
            copy_of,
            handle: None,
            undo: Vec::new(),
            redo: Vec::new(),
            confirm_discard: false,
        }
    }
}

// Share the viewport and workshop icon set. Use the button’s actual ink so
// selected, disabled and dark-theme states keep their contrast.
fn glyph(kind: &'static str) -> egui::Atom<'static> {
    egui::Atom::paint(Vec2::splat(17.), move |ui, args| {
        icons::sized_line_icon(
            ui.painter(),
            args.rect.center(),
            kind,
            args.fallback_text_color,
            26.,
        );
    })
}

pub(in crate::app) fn action<'a>(kind: &'static str, label: &'a str) -> egui::Button<'a> {
    egui::Button::new((glyph(kind), label)).gap(4.)
}

fn symbol(ui: &mut egui::Ui, kind: &'static str, ink: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.), Sense::hover());
    icons::sized_line_icon(ui.painter(), rect.center(), kind, ink, 26.);
}

fn text_width(ui: &egui::Ui, label: &str) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    ui.painter()
        .layout_no_wrap(label.into(), font, Color32::WHITE)
        .size()
        .x
}

// Leave room for translations before distributing the remaining width.
// Drop decorative icons as a group before shortening a label.
fn choose<const N: usize>(
    ui: &mut egui::Ui,
    selected: &mut usize,
    options: [(&str, &'static str); N],
) {
    crate::theme::segment_group_sized(ui, 3, 28., egui::vec2(4., 2.), |ui| {
        // The shared frame normally wraps contents. These buttons already
        // share one measured row, even at fractional zoom levels.
        ui.horizontal(|ui| {
            let labels = options.map(|(label, _)| label);
            let widths = button_widths(ui, labels);
            let icons = labels
                .iter()
                .zip(widths)
                .all(|(l, w)| text_width(ui, l) + 30. <= w);
            let colors = crate::theme::ControlPalette::for_ui(ui);
            for (i, (label, kind)) in options.into_iter().enumerate() {
                let active = *selected == i;
                let ink = if active { colors.surface } else { colors.muted };
                let text = egui::RichText::new(label).color(ink);
                let mut button = if icons {
                    let icon = egui::Atom::paint(Vec2::splat(17.), move |ui, a| {
                        icons::sized_line_icon(ui.painter(), a.rect.center(), kind, ink, 26.);
                    });
                    egui::Button::selectable(active, (icon, text)).gap(4.)
                } else {
                    egui::Button::selectable(active, text)
                };
                if active {
                    button = button.fill(colors.ink);
                }
                let r = ui
                    .add_sized([widths[i], 28.], button.truncate())
                    .accessible_name(label);
                if r.clicked() {
                    *selected = i;
                }
                if text_width(ui, label) + 8. > widths[i] {
                    r.on_hover_text(label);
                }
            }
        });
    });
}

const GROOVE: &str = "profile_groove";
const TONGUE: &str = "profile_tongue";

pub(super) fn pass(ui: &mut egui::Ui, s: &mut Settings) {
    if !paired(s) {
        return;
    }
    let mut side = usize::from(cope(s));
    let bit = s.bit.as_deref().unwrap();
    choose(
        ui,
        &mut side,
        [
            (bit.pass_label(false), GROOVE),
            (bit.pass_label(true), TONGUE),
        ],
    );
    if cope(s) != (side == 1) {
        bit_mut(s).cope = side == 1;
    }
    ui.text_weak(if joint(s) {
        if side == 0 {
            tr!("bits.groove_hint")
        } else {
            tr!("bits.tongue_hint")
        }
    } else if side == 0 {
        tr!("bits.stick_hint")
    } else {
        tr!("bits.cope_hint")
    });
}

fn field(ui: &mut egui::Ui, key: &str, label: &str, value: &mut f64, unit: UnitSettings) {
    let range = if key == "bend" {
        -100. ..=100.
    } else {
        0. ..=100.
    };
    crate::inspector_table::inspector_field(ui, key, label, |ui| {
        ui.add(precision::length_drag(value, unit).range(range))
    });
}

pub(in crate::app) fn joint_dimensions(ui: &mut egui::Ui, s: &mut Settings, unit: UnitSettings) {
    dimension_fields(ui, s, unit, true, false);
    ui.control_checkbox(&mut s.reverse, tr!("router.reverse"));
}

fn dimensions(ui: &mut egui::Ui, s: &mut Settings, unit: UnitSettings, editable: bool) {
    dimension_fields(ui, s, unit, editable, true);
}

fn dimension_fields(
    ui: &mut egui::Ui,
    s: &mut Settings,
    unit: UnitSettings,
    editable: bool,
    show_stock: bool,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = 18.;
        symbol(ui, "dimension", workshop_controls::muted(ui));
        ui.text_strong(tr!("bits.shared"));
    });
    let depth = s.depth;
    let bit = Arc::make_mut(s.bit.as_mut().expect("matched set"));
    for (key, label, value) in [
        ("stock", tr!("bits.stock"), &mut bit.stock),
        ("width", tr!("bits.width"), &mut s.width),
        ("depth", tr!("bits.depth"), &mut s.depth),
        ("offset", tr!("bits.offset"), &mut s.offset),
        ("clearance", tr!("bits.clearance"), &mut bit.clearance),
    ] {
        if key == "stock" && !show_stock {
            continue;
        }
        if editable {
            field(ui, key, label, value, unit);
        } else {
            crate::inspector_table::inspector_field(ui, key, label, |ui| {
                ui.label(length(*value, unit))
            });
        }
    }
    if s.depth != depth {
        matched::rescale(s, depth);
    }
}

fn length(value: f64, unit: UnitSettings) -> String {
    unit.format_workshop_length(value)
}

fn status(ui: &mut egui::Ui, s: &Settings, unit: UnitSettings) -> bool {
    let result = contour(s, false);
    let err = result
        .err()
        .or_else(|| (!s.valid()).then_some(tr!("router.invalid_settings")));
    let colors = Palette::for_ui(ui);
    let color = if err.is_some() {
        ui.visuals().error_fg_color
    } else {
        colors.green
    };
    egui::Frame::new()
        .fill(color.gamma_multiply(0.09))
        .inner_margin(9)
        .corner_radius(8)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let message = if let Some(e) = err {
                e.to_owned()
            } else if paired(s) {
                format!(
                    "{} · {}",
                    tr!("bits.tongue"),
                    length(s.width - s.bit.as_ref().unwrap().clearance, unit)
                )
            } else {
                tr!("bits.valid").to_string()
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().interact_size.y = 16.;
                symbol(ui, if err.is_some() { "info" } else { "cnc_check" }, color);
                ui.add(egui::Label::new(egui::RichText::new(message).color(color)).wrap());
            });
        });
    err.is_none()
}

fn preview(
    ui: &mut egui::Ui,
    s: &Settings,
    lib: &mut Library,
    unit: UnitSettings,
    height: f32,
    detail: &mut detail::Detail,
    speed: f64,
) {
    let size = egui::vec2(ui.available_width(), height);
    let (mut rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .rect_filled(rect, 10, Palette::for_ui(ui).canvas);

    // Keep the view strip inside the canvas, outside the orbit hit area.
    let mut bar = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink(8.))
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    choose(
        &mut bar,
        &mut lib.view,
        [
            (tr!("bits.detail"), "settings_cube"),
            (tr!("bits.section"), "sections"),
        ],
    );
    rect.min.y = bar.min_rect().bottom();
    if contour(s, false).is_err() || !s.valid() {
        return;
    }
    if lib.view == 0 {
        let response = ui.interact(
            rect,
            ui.scope_id().with("profile_orbit"),
            Sense::click_and_drag(),
        );
        detail.show(ui, response, s, lib, speed);
    } else {
        art::joint(ui, rect, s, lib.gap, Some(unit));
    }
    if paired(s) {
        gap_controls(ui, lib, rect.width());
    }
}

fn gap_controls(ui: &mut egui::Ui, lib: &mut Library, width: f32) {
    ui.horizontal(|ui| {
        let ends = [tr!("bits.assembled"), tr!("bits.exploded")];
        let space = width - 2. * ui.spacing().item_spacing.x;
        let button = ends
            .map(|l| text_width(ui, l))
            .into_iter()
            .fold(0., f32::max)
            + 40.;
        let show_labels = 2. * button + 72. <= space;
        let w = if show_labels { button } else { 34. };
        for (i, kind) in ["profile_close", "profile_open"].into_iter().enumerate() {
            if i == 1 {
                ui.spacing_mut().slider_width = (space - 2. * w).max(32.);
                ui.add(egui::Slider::new(&mut lib.gap, 0. ..=1.).show_value(false))
                    .accessible_name(tr!("bits.spacing"));
            }
            let button = if show_labels {
                action(kind, ends[i])
            } else {
                egui::Button::new(glyph(kind))
            };
            let r = ui
                .add_sized([w, ACTION_HEIGHT], button.selected(lib.gap == i as f32))
                .accessible_name(ends[i]);
            if r.clicked() {
                lib.gap = i as f32;
            }
            if !show_labels {
                r.on_hover_text(ends[i]);
            }
        }
    });
}

pub(in crate::app) fn section(ui: &egui::Ui, rect: Rect, s: &Settings) {
    art::joint(ui, rect, s, 0.45, None);
}

const ACTION_HEIGHT: f32 = 32.;
const DIVIDER: f32 = 7.;

// Reserve the same bottom row on both sides, independent of content length.
fn sidebar_scroll(ui: &egui::Ui, id: &str, divider: bool) -> egui::ScrollArea {
    let gap = ui.spacing().item_spacing.y;
    let reserved = ACTION_HEIGHT + gap + if divider { 1. + gap } else { 0. };
    egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height((ui.available_height() - reserved).max(1.))
        .auto_shrink([false, false])
}

// Give each label its natural width and share the remaining space evenly.
fn button_widths<const N: usize>(ui: &egui::Ui, labels: [&str; N]) -> [f32; N] {
    let widths = labels.map(|label| text_width(ui, label));
    let available = ui.available_width() - ui.spacing().item_spacing.x * (N - 1) as f32;
    let even = available / N as f32;
    let mut widths = if widths.iter().all(|w| *w + 36. <= even) {
        [even.round(); N]
    } else {
        let extra = (available - widths.iter().sum::<f32>()) / N as f32;
        widths.map(|w| (w + extra).round())
    };
    // Absorb rounding in the last segment so the row meets both edges.
    widths[N - 1] += available - widths.iter().sum::<f32>();
    widths
}

fn point_arrow(ui: &mut egui::Ui, width: f32, next: bool) -> bool {
    let label = if next {
        tr!("bits.next")
    } else {
        tr!("bits.previous")
    };
    let icon = egui::Atom::paint(Vec2::splat(16.), move |ui, args| {
        let path = if next {
            "M9 5l7 7-7 7"
        } else {
            "M15 5l-7 7 7 7"
        };
        crate::stroke_icons::paint(ui.painter(), args.rect, path, args.fallback_text_color);
    });
    ui.add_sized([width, ACTION_HEIGHT], egui::Button::new(icon))
        .accessible_name(label)
        .on_hover_text(label)
        .clicked()
}

impl Dialog {
    fn actions(&mut self, ui: &mut egui::Ui, choice: Choice, valid: bool) {
        let labels = [
            tr!("context_menu.duplicate"),
            tr!("router.edit"),
            tr!("common.delete"),
        ];
        let personal = matches!(choice, Choice::Personal(_));
        let gap = ui.spacing().item_spacing.x;
        let width = ui.available_width();
        let widths = if personal {
            let available = width - 2. * gap - ACTION_HEIGHT;
            let delta = text_width(ui, labels[0]) - text_width(ui, labels[1]);
            [
                (available + delta) * 0.5,
                (available - delta) * 0.5,
                ACTION_HEIGHT,
            ]
        } else {
            [width, 0., 0.]
        };
        let button = |ui: &mut egui::Ui, i: usize| {
            let control = match i {
                0 => action("duplicate", labels[i]),
                1 => action("rename", labels[i]),
                _ => egui::Button::new(icons::button_icon("delete", ui.visuals().error_fg_color)),
            };
            let tip = if i == 0 {
                tr!("bits.copy_hint")
            } else {
                labels[i]
            };
            ui.add_sized([widths[i], ACTION_HEIGHT], control.truncate())
                .accessible_name(labels[i])
                .on_hover_text(tip)
        };
        if ui.add_enabled_ui(valid, |ui| button(ui, 0)).inner.clicked() {
            self.edit = Some(Sketch::new(Some(&self.working), None));
        }
        if let Choice::Personal(i) = choice {
            if button(ui, 1).clicked() {
                self.edit = Some(Sketch::new(Some(&self.working), Some(i)));
            }
            if button(ui, 2).clicked() {
                self.delete = true;
            }
        }
    }
}

impl Preferences {
    fn library_body(
        &mut self,
        ui: &mut egui::Ui,
        dialog: &mut Dialog,
        unit: UnitSettings,
        speed: f64,
        joinery: bool,
    ) -> bool {
        workshop_controls::controls(ui);
        let available = ui.available_width().max(840.);
        let height = ui.available_height().max(350.);
        let side = (available * 0.23).round().clamp(252., 300.);
        let middle = available - 2. * side - 4. * ui.spacing().item_spacing.x - 2. * DIVIDER;
        ui.horizontal_top(|ui| {
            ui.set_height(height);
            ui.vertical(|ui| {
                ui.set_width(side);
                self.catalog(ui, dialog);
            });
            ui.add(egui::Separator::default().vertical().spacing(DIVIDER));
            let s = &dialog.working;
            let lib = &mut self.library;
            ui.vertical(|ui| {
                ui.set_width(middle);
                let reserve = if paired(s) { 84. } else { 50. };
                preview(
                    ui,
                    s,
                    lib,
                    unit,
                    height - reserve,
                    &mut dialog.detail,
                    speed,
                );
                ui.text_weak(tr!("bits.note"));
            });
            ui.add(egui::Separator::default().vertical().spacing(DIVIDER));

            ui.vertical(|ui| {
                ui.set_width(side);
                let valid = sidebar_scroll(ui, "bit_settings", true)
                    .show(ui, |ui| {
                        self.profile_details(ui, &mut dialog.working, unit, joinery)
                    })
                    .inner;
                ui.add(egui::Separator::default().horizontal().spacing(1.));
                ui.horizontal(|ui| dialog.actions(ui, self.library.current, valid));
                valid
            })
            .inner
        })
        .inner
    }

    fn profile_details(
        &mut self,
        ui: &mut egui::Ui,
        s: &mut Settings,
        unit: UnitSettings,
        joinery: bool,
    ) -> bool {
        let lib = &mut self.library;
        ui.colored_label(
            Palette::for_ui(ui).accent,
            if paired(s) {
                pair_label(s)
            } else {
                tr!("router.profile")
            },
        );
        ui.text_heading(name(s));
        if joinery && paired(s) {
            ui.label(if joint(s) {
                tr!("bits.joint_roles")
            } else {
                tr!("bits.door_roles")
            });
        } else {
            pass(ui, s);
        }
        let (rect, r) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 85.), Sense::click());
        ui.painter()
            .rect_filled(rect, 8, Palette::for_ui(ui).canvas);
        section(ui, rect, s);
        if r.on_hover_text(tr!("bits.section"))
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            lib.view = 1;
        }
        if paired(s) {
            dimensions(ui, s, unit, matches!(lib.current, Choice::Set(_)));
        } else if s.bit.is_none() {
            profile_dimensions(ui, unit, s, false);
        } else {
            ui.label(format!("{} · {}", tr!("bits.cut"), length(s.depth, unit)));
        }
        if s.bit.is_some() {
            ui.control_checkbox(&mut s.reverse, tr!("router.reverse"));
        }

        let valid = status(ui, s, unit);
        if valid {
            match lib.current {
                Choice::Set(i) => lib.sets[i] = s.clone(),
                Choice::Personal(i) => lib.saved[i] = s.clone(),
                Choice::Standard(_) => self.remember_preset(s.clone()),
            }
        }
        valid
    }

    fn lookup(&self, key: Choice) -> Settings {
        match key {
            Choice::Set(i) => self.library.sets[i].clone(),
            Choice::Personal(i) => self.library.saved[i].clone(),
            Choice::Standard(profile) => self
                .brush_presets
                .iter()
                .find(|p| p.profile == profile)
                .cloned()
                .unwrap_or_else(|| Settings {
                    profile,
                    ..Default::default()
                }),
        }
    }

    fn catalog(&mut self, ui: &mut egui::Ui, dialog: &mut Dialog) {
        sidebar::search_field(
            ui,
            tr!("bits.search"),
            egui::TextEdit::singleline(&mut dialog.search),
        );
        let lib = &mut self.library;
        choose(
            ui,
            &mut dialog.filter,
            [
                (tr!("shaping.both"), "grid"),
                (tr!("bits.sets"), "connections/wood_joinery"),
                (tr!("bits.mine"), "group"),
            ],
        );
        let q = dialog.search.trim().to_lowercase();
        let mut picked = None;
        sidebar_scroll(ui, "bit_catalog", false).show(ui, |ui| {
            let mut found = false;
            for (heading, items, custom) in [
                (tr!("bits.matched"), lib.sets.as_slice(), false),
                (tr!("bits.mine"), lib.saved.as_slice(), true),
            ] {
                if !custom && dialog.filter == 2 {
                    continue;
                }
                let mut first = true;
                for (i, item) in items.iter().enumerate() {
                    let key = if custom {
                        Choice::Personal(i)
                    } else {
                        Choice::Set(i)
                    };
                    let subtitle = if paired(item) {
                        pair_label(item)
                    } else {
                        tr!("bits.custom")
                    };
                    if (dialog.filter == 1 && !paired(item))
                        || !format!("{} {subtitle}", name(item))
                            .to_lowercase()
                            .contains(&q)
                    {
                        continue;
                    }
                    if first {
                        workshop_controls::group_heading(ui, heading, None);
                        first = false;
                    }
                    found = true;
                    let r = workshop_controls::list_row(
                        ui,
                        "",
                        name(item),
                        subtitle,
                        lib.current == key,
                    );
                    let icon = Rect::from_center_size(
                        r.rect.left_center() + egui::vec2(19., 0.),
                        egui::vec2(34., 30.),
                    );
                    section(ui, icon, item);
                    if r.clicked() {
                        picked = Some(key);
                    }
                }
            }
            let choices: Vec<_> = SHAPING_PROFILES
                .into_iter()
                .filter(|p| p.label().to_lowercase().contains(&q))
                .collect();
            if dialog.filter == 0 && !choices.is_empty() {
                found = true;
                workshop_controls::group_heading(ui, tr!("finish_settings.standard_formula"), None);
                let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.;
                for row in choices.chunks(2) {
                    ui.horizontal(|ui| {
                        for &profile in row {
                            let key = Choice::Standard(profile);
                            let item = Settings {
                                profile,
                                ..Default::default()
                            };
                            if workshop_controls::tile(
                                ui,
                                profile.label(),
                                lib.current == key,
                                egui::vec2(width, 58.),
                                |ui, rect, _| section(ui, rect.expand(4.), &item),
                            )
                            .clicked()
                            {
                                picked = Some(key);
                            }
                        }
                    });
                }
            }
            if !found {
                ui.text_weak(if dialog.filter == 2 && q.is_empty() {
                    tr!("bits.empty_mine")
                } else {
                    tr!("bits.empty")
                });
            }
        });
        ui.horizontal(|ui| {
            let labels = [tr!("bits.new"), tr!("bits.new_set")];
            let widths = button_widths(ui, labels);
            for (i, label) in labels.into_iter().enumerate() {
                if ui
                    .add_sized(
                        [widths[i], ACTION_HEIGHT],
                        action("cnc_plus", label).truncate(),
                    )
                    .on_hover_text(if i == 0 {
                        tr!("bits.draw")
                    } else {
                        tr!("bits.linked")
                    })
                    .clicked()
                {
                    dialog.edit = Some(if i == 0 {
                        Sketch::new(None, None)
                    } else {
                        Sketch::new_set(lib)
                    });
                }
            }
        });
        if let Some(key) = picked {
            lib.current = key;
            dialog.working = self.lookup(key);
        }
    }
}

impl BenchUpApp {
    pub(in crate::app) fn open_profile_library(&mut self) {
        if self.main_section == MainSection::Joinery
            && !paired(&self.router.lookup(self.router.library.current))
        {
            self.router.library.current = Choice::Set(2);
        }
        self.profile_dialog = Some(Dialog {
            working: self.router.lookup(self.router.library.current),
            ..Default::default()
        });
    }

    pub(super) fn copy_cut_to_library(&mut self, s: &Settings) {
        self.open_profile_library();
        self.profile_dialog.as_mut().unwrap().edit = Some(Sketch::new(Some(s), None));
    }

    pub(in crate::app) fn library_button(&mut self, ui: &mut egui::Ui) {
        if self.main_section == MainSection::Joinery {
            // Keep the visible tile gap even in Joinery's compact inspector.
            ui.add_space((workshop_controls::ITEM_SPACING_Y - ui.spacing().item_spacing.y).max(0.));
        }
        let icon = egui::Atom::paint(Vec2::splat(17.), |ui, a| {
            crate::stroke_icons::paint(
                ui.painter(),
                a.rect,
                crate::stroke_icons::LAYERS,
                a.fallback_text_color,
            )
        });
        if ui
            .add_sized(
                [ui.available_width(), 32.],
                egui::Button::new((icon, tr!("bits.library"))),
            )
            .clicked()
        {
            self.open_profile_library();
        }
    }

    pub(in crate::app) fn profile_library_window(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.profile_dialog.take() else {
            return;
        };
        let unit = self.doc.display.units;
        let speed = self.general_settings.mouse_orbit_speed();
        let mut close = false;
        if let Some(mut sketch) = dialog.edit.take() {
            let mut cancel = false;
            let mut save = false;
            let pair = paired(&sketch.draft);
            if sketch.confirm_discard {
                let response = Modal::new("discard_set", 540.).show(ctx, |modal| {
                    modal.header(|ui| {
                        ui.text_heading(tr!("bits.save_changes"));
                    });
                    modal.body(|ui| {
                        ui.label(name_input(&sketch.draft));
                    });
                    modal.footer(|ui| {
                        if ui.button(tr!("common.cancel")).clicked() {
                            sketch.confirm_discard = false;
                        }
                        save = primary_button_with_icon(
                            ui,
                            tr!("common.save"),
                            sketch.can_save(),
                            Some("save"),
                        )
                        .clicked();
                        cancel = ui.button(tr!("projects.discard_changes")).clicked();
                    });
                });
                if response.should_close() {
                    sketch.confirm_discard = false;
                }
            } else {
                let response = Modal::new(
                    if pair { "matched_sketch" } else { "bit_sketch" },
                    if pair { 1100. } else { 940. },
                )
                .resizable(pair)
                .show(ctx, |modal| {
                    modal.header(|ui| {
                        ui.text_heading(if pair {
                            if sketch.index.is_some() {
                                tr!("bits.edit_set")
                            } else if sketch.copy_of.is_some() {
                                tr!("bits.customize")
                            } else {
                                tr!("bits.new_set")
                            }
                        } else if sketch.index.is_some() {
                            tr!("bits.edit")
                        } else {
                            tr!("bits.new")
                        });
                        if pair {
                            if let Some(source) = &sketch.copy_of {
                                ui.text_weak(tr!("bits.original", name = source));
                            } else {
                                ui.text_weak(tr!("bits.linked"));
                            }
                        } else {
                            ui.text_weak(tr!("bits.draw"));
                        }
                    });
                    modal.body_with_scroll(egui::ScrollArea::both().id_salt("sketch_body"), |ui| {
                        sketch.show(
                            ui,
                            &mut self.router.library,
                            unit,
                            &mut dialog.detail,
                            speed,
                        );
                    });
                    modal.footer(|ui| {
                        cancel = ui.button(tr!("common.cancel")).clicked();
                        save = primary_button_with_icon(
                            ui,
                            if sketch.index.is_some() {
                                tr!("common.save")
                            } else {
                                tr!("bits.save")
                            },
                            sketch.can_save(),
                            Some("save"),
                        )
                        .clicked();
                        if ui
                            .add_enabled(
                                sketch.draft != sketch.original,
                                action("cnc_rotate", tr!("bits.reset")),
                            )
                            .clicked()
                        {
                            sketch.remember((sketch.draft.clone(), sketch.point));
                            sketch.draft = sketch.original.clone();
                            sketch.point = 1;
                        }
                    });
                });
                cancel |= response.should_close();
                if cancel && sketch.draft != sketch.original {
                    sketch.confirm_discard = true;
                    cancel = false;
                }
            }
            if save {
                let bit = bit_mut(&mut sketch.draft);
                bit.name = bit.name.trim().into();
                dialog.search.clear();
                dialog.filter = 0;
                dialog.working = sketch.draft.clone();
                self.router.library.save(sketch.index, sketch.draft);
                // The joint is now a normal type in the inspector. Leave the
                // current draft alone until the user chooses its tile.
                close = pair && self.main_section == MainSection::Joinery;
            } else if !cancel {
                dialog.edit = Some(sketch);
            }
        } else if dialog.delete {
            let mut remove = false;
            let response = Modal::new("delete_bit", 400.).show(ctx, |modal| {
                modal.header(|ui| {
                    ui.text_heading(name(&dialog.working));
                });
                modal.body(|ui| {
                    ui.label(tr!("bits.delete"));
                });
                modal.footer(|ui| {
                    if ui.button(tr!("common.cancel")).clicked() {
                        dialog.delete = false;
                    }
                    remove =
                        primary_button_with_icon(ui, tr!("common.delete"), true, Some("delete"))
                            .clicked();
                });
            });
            if remove && let Choice::Personal(i) = self.router.library.current {
                let lib = &mut self.router.library;
                lib.saved.remove(i);
                lib.current = Choice::Set(0);
                dialog.filter = 0;
                dialog.search.clear();
                dialog.working = lib.sets[0].clone();
            }
            dialog.delete &= !remove && !response.should_close();
        } else {
            let from_joinery = self.main_section == MainSection::Joinery;
            let mut select = false;
            let mut use_joint = false;
            let mut valid = false;
            let response =
                Modal::new("profile_library", 1160.)
                    .resizable(true)
                    .show(ctx, |modal| {
                        modal.header(|ui| {
                            ui.text_heading(tr!("bits.library"));
                            ui.text_weak(tr!("bits.library_hint"));
                        });
                        modal.body_with_scroll(
                            egui::ScrollArea::both().id_salt("profile_columns"),
                            |ui| {
                                valid = self.router.library_body(
                                    ui,
                                    &mut dialog,
                                    unit,
                                    speed,
                                    from_joinery,
                                );
                            },
                        );
                        modal.footer(|ui| {
                            close = ui.button(tr!("common.close")).clicked();
                            let pair = paired(&dialog.working);
                            if pair && !from_joinery {
                                use_joint = primary_button_with_icon(
                                    ui,
                                    tr!("bits.use_joint"),
                                    valid,
                                    Some("connections/wood_joinery"),
                                )
                                .clicked();
                            }
                            if !pair || !from_joinery {
                                let blocked = from_joinery && self.joint_draft_dirty();
                                let button = if pair {
                                    ui.add_enabled(valid, action("router", tr!("bits.single_pass")))
                                } else {
                                    primary_button_with_icon(
                                        ui,
                                        if from_joinery {
                                            tr!("bits.use_shaping")
                                        } else {
                                            tr!("tools.select")
                                        },
                                        valid && !blocked,
                                        Some(if from_joinery { "router" } else { "apply" }),
                                    )
                                };
                                select = button.clicked();
                                if blocked {
                                    button.on_disabled_hover_text(tr!("bits.finish_joint"));
                                }
                            }
                        });
                    });
            close |= response.should_close();
            if use_joint {
                self.switch_main_section(MainSection::Joinery, ctx);
                self.choose_library_joint(dialog.working.clone());
                close = true;
            } else if select {
                if self.main_section == MainSection::Joinery {
                    self.switch_main_section(MainSection::Shaping, ctx);
                }
                self.arm_shaping_settings(dialog.working.clone());
                close = true;
            }
        }
        if !close {
            self.profile_dialog = Some(dialog);
        }
    }

    pub(in crate::app) fn arm_saved_profile(&mut self, i: usize) {
        self.router.library.current = Choice::Personal(i);
        self.arm_shaping_settings(self.router.library.saved[i].clone());
    }
}

// Bisect the outgoing segment (incoming at the bottom anchor). Halving
// the parameter interval quarters the midpoint displacement of a quadratic.
fn split_segment(nodes: &mut Vec<Node>, point: usize) -> usize {
    let end = (point + 1).min(nodes.len() - 1);
    let (a, b) = (nodes[end - 1], nodes[end]);
    nodes[end].bend *= 0.25;
    nodes.insert(
        end,
        Node {
            depth: (a.depth + b.depth) * 0.5 + b.bend,
            height: (a.height + b.height) * 0.5,
            bend: b.bend * 0.25,
        },
    );
    end
}

fn remove_point(nodes: &mut Vec<Node>, index: &mut usize) {
    if nodes.len() <= 2 {
        return;
    }
    let removed = nodes.remove(*index);
    // Keep the endpoints on the stock faces. Only the first point loses
    // its incoming arc when promoted; the last still owns its segment.
    if *index == 0 {
        nodes[0] = Node::new(nodes[0].depth, 0.);
    } else {
        *index -= 1;
        if *index + 1 == nodes.len() {
            nodes[*index].height = removed.height;
        }
    }
}

fn name_input(s: &Settings) -> &str {
    &s.bit.as_ref().unwrap().name
}

impl Sketch {
    fn remember(&mut self, before: (Settings, usize)) {
        if self.undo.len() >= 64 {
            self.undo.remove(0);
        }
        self.undo.push(before);
        self.redo.clear();
    }

    fn history(&mut self, redo: bool) {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(prev) = from.pop() {
            to.push((self.draft.clone(), self.point));
            (self.draft, self.point) = prev;
            self.handle = None;
            self.dragging = false;
            self.recorded_drag = false;
        }
    }

    fn history_controls(&self, ui: &mut egui::Ui) -> Option<bool> {
        let mut history = None;
        for (redo, kind, label, enabled) in [
            (false, "undo", tr!("common.undo"), !self.undo.is_empty()),
            (true, "redo", tr!("common.redo"), !self.redo.is_empty()),
        ] {
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(glyph(kind)).min_size(Vec2::splat(36.)),
                )
                .accessible_name(label)
                .on_hover_text(label)
                .on_disabled_hover_text(label)
                .clicked()
            {
                history = Some(redo);
            }
        }
        if !ui.ctx().egui_wants_keyboard_input() && !ui.input(|i| i.pointer.primary_down()) {
            let cmd = egui::Modifiers::COMMAND;
            for (modifiers, key, redo) in [
                (cmd | egui::Modifiers::SHIFT, Key::Z, true),
                (cmd, Key::Y, true),
                (cmd, Key::Z, false),
            ] {
                if ui.input_mut(|i| i.consume_key(modifiers, key)) {
                    return Some(redo);
                }
            }
        }
        history
    }

    fn show(
        &mut self,
        ui: &mut egui::Ui,
        lib: &mut Library,
        unit: UnitSettings,
        detail: &mut detail::Detail,
        speed: f64,
    ) {
        let before = (self.draft.clone(), self.point);
        let pair = paired(&self.draft);
        let history = if pair {
            self.show_set(ui, lib, unit, detail, speed)
        } else {
            self.show_single(ui, lib, unit)
        };
        let down = ui.input(|i| i.pointer.primary_down());
        let changed = if pair {
            self.draft != before.0
        } else {
            // Width and depth are derived from the drawn contour on every frame.
            self.draft.bit != before.0.bit || self.draft.reverse != before.0.reverse
        };
        if let Some(redo) = history {
            self.history(redo);
        } else if changed && !self.recorded_drag {
            self.remember(before);
            self.recorded_drag = down;
        }
        if !down {
            self.recorded_drag = false;
        }
    }

    fn show_single(
        &mut self,
        ui: &mut egui::Ui,
        lib: &mut Library,
        unit: UnitSettings,
    ) -> Option<bool> {
        let mut history = None;
        workshop_controls::controls(ui);
        let width = ui.available_width().max(800.);
        ui.horizontal_top(|ui| {
            ui.set_max_height(462.);
            ui.vertical(|ui| {
                ui.set_width((width - 300.).max(160.));
                self.draw_tools(ui, lib);
                let bit = bit_mut(&mut self.draft);
                if let Pattern::Drawn(nodes) = &mut bit.pattern {
                    art::draw(
                        ui,
                        nodes,
                        bit.stock,
                        &mut self.point,
                        &mut self.dragging,
                        lib,
                        unit,
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(art::WOOD, "■");
                    ui.label(tr!("bits.wood"));
                    ui.colored_label(art::RED, "■");
                    ui.label(tr!("bits.waste"));
                    ui.control_checkbox(&mut lib.snap, tr!("app.snap_to_grid"));
                    history = self.history_controls(ui);
                });
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.set_width(268.);
                self.name_field(ui, tr!("bits.name"));
                ui.separator();
                self.properties(ui, unit);
                if let Ok(path) = contour(&self.draft, false) {
                    self.draft.depth = path.iter().map(|p| p.x).fold(0., f64::max);
                    self.draft.width = stock(&self.draft);
                }
                ui.control_checkbox(&mut self.draft.reverse, tr!("router.reverse"));
                status(ui, &self.draft, unit);
            });
        });
        history
    }

    fn name_field(&mut self, ui: &mut egui::Ui, label: &str) {
        ui.text_strong(label);
        let name = &mut bit_mut(&mut self.draft).name;
        ui.add(
            egui::TextEdit::singleline(name)
                .char_limit(55)
                .desired_width(f32::INFINITY),
        )
        .accessible_name(label);
        if name.trim().is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, tr!("bits.name_required"));
        }
    }

    fn can_save(&self) -> bool {
        self.draft.valid() && !name_input(&self.draft).trim().is_empty()
    }

    fn draw_tools(&mut self, ui: &mut egui::Ui, lib: &mut Library) {
        ui.horizontal(|ui| {
            let gap = ui.spacing().item_spacing.x;
            let width = ui.available_width();
            let labels = [tr!("bits.add"), tr!("bits.remove")];
            let full = labels.map(|label| text_width(ui, label) + 40.);
            let words = full.iter().sum::<f32>() + 2. * gap + 236. <= width;
            let action_widths = if words {
                full.map(|w| w.max((width - 2. * gap) * 0.21).ceil())
            } else {
                [36.; 2]
            };
            let tools = width - action_widths.iter().sum::<f32>() - 2. * gap;
            ui.allocate_ui_with_layout(
                egui::vec2(tools, 36.),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    choose(
                        ui,
                        &mut lib.tool,
                        [
                            (tr!("tools.move"), "profile_move"),
                            (tr!("tools.line"), "edge"),
                            (tr!("tools.arc"), "profile_arc"),
                        ],
                    );
                },
            );
            let button = |i: usize| {
                let kind = if i == 0 { "cnc_plus" } else { "cnc_minus" };
                let btn = if words {
                    action(kind, labels[i])
                } else {
                    egui::Button::new(glyph(kind))
                };
                btn.min_size(egui::vec2(action_widths[i], 36.))
            };
            let bit = bit_mut(&mut self.draft);
            let single = matches!(bit.pattern, Pattern::Drawn(_));
            if let Pattern::Drawn(nodes) | Pattern::Matched { nodes, .. } = &mut bit.pattern {
                if ui
                    .add_enabled(nodes.len() < 64, button(0))
                    .accessible_name(labels[0])
                    .on_hover_text(labels[0])
                    .clicked()
                {
                    self.point = split_segment(nodes, self.point);
                }
                let removable = if single {
                    nodes.len() > 2
                } else {
                    self.point > 0 && self.point + 1 < nodes.len()
                };
                let remove = ui
                    .add_enabled(removable, button(1))
                    .accessible_name(labels[1])
                    .on_hover_text(labels[1])
                    .on_disabled_hover_text(if single {
                        tr!("bits.minimum_points")
                    } else {
                        tr!("bits.anchors")
                    });
                let delete = removable
                    && !ui.ctx().egui_wants_keyboard_input()
                    && ui.input_mut(|i| {
                        i.consume_key(egui::Modifiers::NONE, Key::Delete)
                            || i.consume_key(egui::Modifiers::NONE, Key::Backspace)
                    });
                if remove.clicked() || delete {
                    remove_point(nodes, &mut self.point);
                    self.dragging = false;
                }
            }
        });
    }

    fn properties(&mut self, ui: &mut egui::Ui, unit: UnitSettings) {
        let pair = paired(&self.draft);
        let depth = self.draft.depth;
        let bit = bit_mut(&mut self.draft);
        let (Pattern::Drawn(nodes) | Pattern::Matched { nodes, .. }) = &mut bit.pattern else {
            return;
        };
        let n = nodes.len();
        ui.horizontal(|ui| {
            let width = (ui.available_width() * 0.24).round();
            let center = ui.available_width() - 2. * (width + ui.spacing().item_spacing.x);
            if point_arrow(ui, width, false) {
                self.point = (self.point + n - 1) % n;
            }
            ui.allocate_ui_with_layout(
                egui::vec2(center, ACTION_HEIGHT),
                egui::Layout::centered_and_justified(egui::Direction::TopDown),
                |ui| {
                    ui.text_strong(format!("{} {} / {n}", tr!("pv.point"), self.point + 1));
                },
            );
            if point_arrow(ui, width, true) {
                self.point = (self.point + 1) % n;
            }
        });
        let previous = nodes[self.point.saturating_sub(1)];
        let node = &mut nodes[self.point];
        ui.add_enabled_ui(!pair || self.point + 1 < n, |ui| {
            field(ui, "x", tr!("bits.cut"), &mut node.depth, unit);
        });
        let movable = self.point > 0 && (pair || self.point + 1 < n);
        ui.add_enabled_ui(movable, |ui| {
            field(ui, "y", tr!("bits.top"), &mut node.height, unit);
        });
        if self.point > 0 {
            let mut arc = usize::from(node.bend != 0.);
            choose(
                ui,
                &mut arc,
                [
                    (tr!("tools.line"), "edge"),
                    (tr!("tools.arc"), "profile_arc"),
                ],
            );
            if arc == 0 {
                node.bend = 0.;
            } else {
                if node.bend == 0. {
                    node.bend = if pair {
                        matched::initial_bend(previous, *node, depth)
                    } else {
                        0.001
                    };
                }
                field(ui, "bend", tr!("bits.bend"), &mut node.bend, unit);
            }
        }
        if pair {
            return;
        }
        ui.separator();
        field(ui, "stock", tr!("bits.stock"), &mut bit.stock, unit);
        nodes.last_mut().unwrap().height = bit.stock;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shaping_library_choices_fill_their_row_at_different_widths() {
        use crate::test_ui::ContextExt as _;
        let ctx = egui::Context::default();
        let mut selected = 0;
        let _ = ctx.run_test_ui(egui::RawInput::default(), |ui| {
            workshop_controls::controls(ui);
            for width in [218., 252., 310., 425.14, 601.] {
                ui.vertical(|ui| {
                    ui.set_width(width);
                    let row = ui.scope(|ui| {
                        choose(
                            ui,
                            &mut selected,
                            [
                                (tr!("bits.trace"), "rename"),
                                (tr!("bits.detail"), "settings_cube"),
                                (tr!("bits.section"), "sections"),
                            ],
                        );
                    });
                    let rect = row.response.rect;
                    assert!((rect.width() - width).abs() <= 1., "{width} {rect:?}");
                    assert!(rect.height() <= 37., "{width} {rect:?}");
                });
            }
        });
    }

    #[test]
    fn shaping_library_joint_pass_names_match_the_project_list() {
        let mut set = matched::new_joint();
        for (cope, label) in [(false, tr!("router.groove")), (true, tr!("bits.tongue"))] {
            bit_mut(&mut set).cope = cope;
            assert!(set.title().ends_with(label));
        }
    }

    #[test]
    fn shaping_library_reopens_unfiltered_and_retires_door_view() {
        let mut app = BenchUpApp::with_document(Document::default(), None, true);
        let mut library: Library = serde_json::from_str(r#"{"filter":2,"view":2}"#).unwrap();
        library.sanitize();
        assert_eq!(library.view, 0);
        library.view = 1;
        library.save(None, Sketch::new(None, None).draft);
        app.router.library = library;
        for filter in [1, 2] {
            app.open_profile_library();
            let dialog = app.profile_dialog.as_mut().unwrap();
            dialog.filter = filter;
            dialog.search = "trim".into();
            app.open_profile_library();
            let dialog = app.profile_dialog.take().unwrap();
            assert_eq!(dialog.filter, 0);
            assert!(dialog.search.is_empty());
            assert_eq!(dialog.working, app.router.library.saved[0]);
            assert_eq!(app.router.library.view, 1);
        }
    }

    #[test]
    fn shaping_library_select_arms_tool_without_applying_or_replacing_inspector() {
        let ctx = egui::Context::default();
        let doc =
            crate::project_files::decode(include_bytes!("../../../assets/start/side-table.bup"))
                .unwrap();
        let mut app = BenchUpApp::with_document(doc, None, true);
        app.main_section = MainSection::Shaping;
        app.inspect_router_edge(549, &ctx);
        let selection = app.selected.clone();
        let draft = app.router_editor.draft.clone();
        let mut settings = Settings::matched_bit(Pattern::Ogee);
        bit_mut(&mut settings).cope = true;
        app.arm_shaping_settings(settings.clone());
        assert_eq!(app.shaping_brush_profile(), Some(Profile::Library));
        assert_eq!(app.router.settings, settings);
        assert_eq!(app.selected, selection);
        assert_eq!(app.router_editor.draft, draft);
        assert!(app.doc.model.routes.is_empty());
        assert!(app.doc.history.is_empty());
    }

    #[test]
    fn shaping_sketch_shortcuts_restore_points_and_invalidate_redo_after_an_edit() {
        use crate::test_ui::ContextExt as _;
        let ctx = egui::Context::default();
        let mut lib = Library::default();
        let mut detail = detail::Detail::default();
        let mut frame = |sketch: &mut Sketch, key, modifiers| {
            let input = egui::RawInput {
                events: [true, false]
                    .map(|pressed| egui::Event::Key {
                        key,
                        modifiers,
                        pressed,
                        physical_key: None,
                        repeat: false,
                    })
                    .into(),
                ..Default::default()
            };
            let _ = ctx.run_test_ui(input, |ui| {
                sketch.show(ui, &mut lib, UnitSettings::default(), &mut detail, 1.);
            });
        };
        let cmd = egui::Modifiers::COMMAND;
        let mut sketch = Sketch::new(None, None);
        frame(&mut sketch, Key::F1, egui::Modifiers::NONE);
        assert!(sketch.undo.is_empty());
        let original = sketch.draft.clone();
        frame(&mut sketch, Key::Delete, egui::Modifiers::NONE);
        let edited = sketch.draft.clone();
        assert_ne!(edited, original);
        assert_eq!(sketch.point, 0);
        for (key, modifiers) in [(Key::Y, cmd), (Key::Z, cmd | egui::Modifiers::SHIFT)] {
            frame(&mut sketch, Key::Z, cmd);
            assert_eq!(sketch.draft, original);
            assert_eq!(sketch.point, 1);
            frame(&mut sketch, key, modifiers);
            assert_eq!(sketch.draft, edited);
            assert_eq!(sketch.point, 0);
        }
        frame(&mut sketch, Key::Z, cmd);
        sketch.point = 4;
        frame(&mut sketch, Key::Backspace, egui::Modifiers::NONE);
        assert!(sketch.redo.is_empty());
        assert_eq!(sketch.point, 3);
        assert!(lib.saved.is_empty());
    }

    #[test]
    fn shaping_add_point_preserves_curves_and_endpoints() {
        let mut s = Sketch::new(None, None).draft;
        let Pattern::Drawn(nodes) = &mut bit_mut(&mut s).pattern else {
            unreachable!()
        };
        let samples: Vec<_> = nodes[0].segment_to(nodes[1]).collect();
        assert_eq!(split_segment(nodes, 0), 1);
        let split = nodes[0]
            .segment_to(nodes[1])
            .chain(nodes[1].segment_to(nodes[2]));
        for (a, b) in samples.iter().zip(split.skip(1).step_by(2)) {
            assert!(a.distance(b) < 1e-12);
        }
        let last = nodes.len() - 1;
        let anchor = nodes[last];
        assert_eq!(split_segment(nodes, last), last);
        assert_eq!(nodes[last + 1], anchor);
        assert!(s.valid());
    }

    #[test]
    fn shaping_remove_bottom_point_keeps_the_cut_after_reopening() {
        let mut sketch = Sketch::new(None, None);
        let h = stock(&sketch.draft);
        let d = 0.0047625;
        let mut nodes = vec![
            Node::new(0., 0.),
            Node::new(d, h / 3.),
            Node::new(0., h / 3.),
            Node::new(0., 2. * h / 3.),
            Node::new(d, 2. * h / 3.),
            Node::new(d, h),
            Node::new(0., h),
        ];
        let expected = nodes[..6].to_vec();
        sketch.point = 6;
        remove_point(&mut nodes, &mut sketch.point);
        assert_eq!(sketch.point, 5);
        bit_mut(&mut sketch.draft).pattern = Pattern::Drawn(nodes);
        assert!(sketch.draft.valid());
        let mut library = Library::default();
        library.save(None, sketch.draft);
        let mut restored: Library =
            serde_json::from_str(&serde_json::to_string(&library).unwrap()).unwrap();
        restored.sanitize();
        let reopened = Sketch::new(Some(&restored.saved[0]), Some(0));
        assert_eq!(
            reopened.draft.bit.as_ref().unwrap().pattern,
            Pattern::Drawn(expected)
        );
        let path = contour(&reopened.draft, false).unwrap();
        assert_eq!(path.len(), 6);
        assert_eq!(path.last(), Some(&DVec2::new(d, h)));
    }

    #[test]
    fn shaping_remove_point_keeps_surviving_arcs_and_at_least_two_points() {
        let start = Node::new(0.008, 0.);
        let a = Node {
            bend: 0.001,
            ..Node::new(0.004, 0.005)
        };
        let b = Node {
            bend: -0.001,
            ..Node::new(0.003, 0.01)
        };
        let end = Node::new(0., 0.01905);
        let mut nodes = vec![start, a, b, end];
        let mut index = 0;
        remove_point(&mut nodes, &mut index);
        assert_eq!(index, 0);
        assert_eq!(nodes, [Node::new(a.depth, 0.), b, end]);
        index = 2;
        remove_point(&mut nodes, &mut index);
        assert_eq!(index, 1);
        assert_eq!(
            nodes,
            [
                Node::new(a.depth, 0.),
                Node {
                    height: end.height,
                    ..b
                }
            ]
        );
        let minimum = nodes.clone();
        remove_point(&mut nodes, &mut index);
        assert_eq!(nodes, minimum);
        assert!(Settings::matched_bit(Pattern::Drawn(nodes)).valid());

        let mut nodes = vec![start, a, b, end];
        remove_point(&mut nodes, &mut index);
        assert_eq!(index, 0);
        assert_eq!(nodes, [start, b, end]);
    }

    #[test]
    fn shaping_detail_has_closed_solids_for_both_passes_and_drawings() {
        for s in [
            Settings::matched_bit(Pattern::Shaker),
            Settings::matched_bit(Pattern::Ogee),
            Sketch::new(None, None).draft,
        ] {
            let triangles = detail::mesh(&s, 0.8).unwrap();
            for part in 0..=u32::from(paired(&s)) {
                let mut edges = BTreeMap::new();
                let mut highlighted = false;
                for t in triangles.iter().filter(|t| t.part == part) {
                    highlighted |= t.outline >> 3 != 0;
                    for i in 0..3 {
                        let a = t.vertices[i].to_array().map(f64::to_bits);
                        let b = t.vertices[(i + 1) % 3].to_array().map(f64::to_bits);
                        *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
                    }
                }
                assert!(highlighted);
                assert!(edges.values().all(|&n| n == 2));
            }
        }
    }

    #[test]
    fn shaping_saved_profile_leaves_inspected_edge_intact_until_applied() {
        let ctx = egui::Context::default();
        let doc =
            crate::project_files::decode(include_bytes!("../../../assets/start/side-table.bup"))
                .unwrap();
        let mut app = BenchUpApp::with_document(doc, None, true);
        app.main_section = MainSection::Shaping;
        let settings = Sketch::new(None, None).draft;
        app.router.library.save(None, settings.clone());
        let edge = 549;
        app.set_tool(Tool::Clean);
        app.inspect_router_edge(edge, &ctx);
        let selection = app.selected.clone();
        let draft = app.router_editor.draft.clone();
        app.arm_saved_profile(0);
        assert_eq!(app.shaping_brush_profile(), Some(Profile::Library));
        assert_eq!(app.router.settings, settings);
        assert!(!app.router.shaping_clean);
        assert_eq!(app.selected, selection);
        assert_eq!(app.router_editor.draft, draft);
        assert!(app.doc.model.routes.is_empty());
        assert!(app.doc.history.is_empty());

        app.router_editor.draft.insert(edge, settings.clone());
        assert!(app.apply_router_profile(&ctx));
        let saved = &app.doc.model.routes[&edge];
        assert_eq!(saved, &settings);
        assert_eq!(app.router.library.matching(saved), Some(0));
        assert_eq!(
            shaping_feature_title(saved, app.doc.display.units),
            name(&settings)
        );
        assert!(app.doc.history.undo(&mut app.doc.model));
        assert!(!app.doc.model.routes.contains_key(&edge));
        assert_eq!(app.router.library.saved, [settings]);
    }

    #[test]
    fn shaping_standard_copies_are_valid_drawings() {
        for profile in SHAPING_PROFILES {
            let s = Settings {
                profile,
                ..Default::default()
            };
            let sketch = Sketch::new(Some(&s), None);
            assert!(sketch.draft.valid(), "{profile:?}");
            assert_eq!(contour(&s, false), contour(&sketch.draft, false));
        }
    }
}
