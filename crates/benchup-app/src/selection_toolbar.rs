//! Controls anchored to the current selection's projected bounds.
use super::*;
use benchup_core::tr;
use glam::DMat3;
use std::collections::BTreeMap;

const WIDTH: f32 = 300.;
const HEIGHT: f32 = 128.;
const INSET: f32 = 11.;
const GAP: f32 = 6.;
const BUTTON_SIZE: f32 = 24.;
const DIMENSION_DRAFT: &str = "selection-toolbar-dimension-draft";
const MIN_EXTENT: f64 = 1e-7;
const FALLBACK_COLORS: [[u8; 3]; 3] = [[194, 132, 75], [148, 101, 65], [236, 231, 215]];

pub(super) fn layer_id() -> egui::LayerId {
    egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("viewport-selection-toolbar"),
    )
}

#[derive(Default)]
pub(super) struct SelectionToolbar {
    revision: Option<u64>,
    context: Option<u64>,
    language: Option<benchup_core::i18n::Language>,
    selected: BTreeSet<u64>,
    summary: Option<Summary>,
    colors: [[u8; 3]; 3],
}

struct Summary {
    name: String,
    details: String,
    bounds: (DVec3, DVec3),
    basis: DMat3,
    axes: [usize; 3],
    color: Option<[u8; 3]>,
    has_faces: bool,
    hidden: bool,
    protected: bool,
    locked: bool,
    input_id: egui::Id,
}

pub(super) enum Action {
    Command(ContextAction),
    Resize { axis: usize, value: String },
    Paint([u8; 3]),
}

#[derive(Clone)]
struct DimensionDraft {
    id: egui::Id,
    value: String,
}

pub(super) fn cancel_dimension_input(ctx: &egui::Context) -> bool {
    let draft_id = egui::Id::unique(DIMENSION_DRAFT);
    let draft = ctx.data(|data| data.get_temp::<DimensionDraft>(draft_id));
    let Some(draft) = draft.filter(|draft| ctx.memory(|memory| memory.has_focus(draft.id))) else {
        return false;
    };
    if !ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape)) {
        return false;
    }
    ctx.memory_mut(|memory| memory.surrender_focus(draft.id));
    ctx.data_mut(|data| data.remove::<DimensionDraft>(draft_id));
    true
}

fn popular_colors(model: &Model) -> [[u8; 3]; 3] {
    let mut counts = BTreeMap::new();
    for color in model.face_colors.values().copied() {
        *counts.entry(color).or_insert(0usize) += 1;
    }
    let mut usage: Vec<_> = counts.iter().collect();
    usage.sort_unstable_by_key(|(color, count)| (std::cmp::Reverse(**count), **color));
    let mut colors = usage.into_iter().map(|(color, _)| *color).chain(
        FALLBACK_COLORS
            .into_iter()
            .filter(|color| !counts.contains_key(color)),
    );
    std::array::from_fn(|_| colors.next().unwrap())
}

fn entity_name(model: &Model, id: u64) -> &str {
    if let Some(object) = model.objects.get(&id) {
        &object.name
    } else if let Some(image) = model.reference_images.get(&id) {
        &image.name
    } else if model.faces.contains_key(&id) {
        tr!("outliner.face")
    } else if model.edges.contains_key(&id) {
        tr!("outliner.edge")
    } else if model.dimensions.contains_key(&id) {
        tr!("outliner.dimension")
    } else if model.texts.contains_key(&id) {
        tr!("outliner.text")
    } else {
        tr!("selection_toolbar.selection")
    }
}

fn material_name(model: &Model, id: u64) -> Option<&str> {
    let object = model.objects.get(&id)?;
    object
        .stock_material_id
        .and_then(|id| model.stock_materials.get(&id))
        .or(object.stock_material.as_ref())
        .map(|material| material.name.as_str())
}

impl Summary {
    fn new(model: &Model, selected: &BTreeSet<u64>, revision: u64) -> Option<Self> {
        let first = *selected.first()?;
        let object = model.objects.get(&first);
        let frame = object
            .and_then(|object| object.transform)
            .unwrap_or_default();
        let basis = if selected.len() == 1 {
            frame.basis
        } else {
            DMat3::IDENTITY
        };
        let basis = DMat3::from_cols(
            basis.x_axis.normalize_or_zero(),
            basis.y_axis.normalize_or_zero(),
            basis.z_axis.normalize_or_zero(),
        );
        let basis = if basis.inverse().is_finite() {
            basis
        } else {
            DMat3::IDENTITY
        };
        let bounds = model
            .selection_bounds_in_basis(selected, basis)
            .or_else(|| {
                object.map(|_| {
                    let origin = basis.inverse() * frame.translation;
                    (origin, origin)
                })
            })?;
        let size = bounds.1 - bounds.0;
        let mut axes = [0, 1, 2];
        axes.sort_by(|&a, &b| size[b].total_cmp(&size[a]));
        let first_name = entity_name(model, first);
        let name = if selected
            .iter()
            .all(|&id| entity_name(model, id) == first_name)
        {
            first_name
        } else {
            tr!("selection_toolbar.selection")
        };
        let material = material_name(model, first).filter(|material| {
            selected
                .iter()
                .all(|&id| material_name(model, id) == Some(*material))
        });
        let details = match (selected.len(), material) {
            (1, material) => material.unwrap_or_default().to_owned(),
            (count, Some(material)) => format!("×{count} · {material}"),
            (count, None) => format!("×{count}"),
        };

        let entities = model.expand_entities(selected);
        let mut faces = entities.iter().filter(|id| model.faces.contains_key(id));
        let first_face = faces.next();
        let color = first_face
            .and_then(|id| model.face_colors.get(id).copied())
            .filter(|color| faces.all(|id| model.face_colors.get(id) == Some(color)));
        Some(Self {
            name: name.to_owned(),
            details,
            bounds,
            basis,
            axes,
            color,
            has_faces: first_face.is_some(),
            hidden: selected.iter().any(|id| model.hidden.contains(id)),
            protected: model.selection_protected(selected),
            locked: model.selection_locked(selected),
            input_id: egui::Id::unique((
                "selection-toolbar-input",
                revision,
                model.edit_context,
                selected,
            )),
        })
    }

    fn projected_bounds(&self, camera: &Camera, viewport: Rect) -> Rect {
        // Only the eight cached bounds corners are projected for interactive egui
        // layout. Scene geometry and the selection highlight stay on the GPU.
        let view = camera.view(dv(viewport.size()));
        let (lo, hi) = self.bounds;
        let mut bounds = Rect::NOTHING;
        for x in [lo.x, hi.x] {
            for y in [lo.y, hi.y] {
                for z in [lo.z, hi.z] {
                    let point = self.basis * DVec3::new(x, y, z);
                    if let Some(point) = view.project(point) {
                        bounds.extend_with(viewport.min + pv(point));
                    }
                }
            }
        }
        bounds
    }
}

fn card_position(selection: Rect, viewport: Rect, available: Rect, width: f32) -> Option<Pos2> {
    if !viewport.intersects(selection) || available.height() < HEIGHT {
        return None;
    }
    let selection = selection.intersect(viewport);
    let x = (selection.center().x - width * 0.5).clamp(available.left(), available.right() - width);
    let above = selection.top() - HEIGHT - 9.;
    let below = selection.bottom() + 9.;
    let bottom = available.bottom() - HEIGHT;
    let y = if above >= available.top() {
        above.min(bottom)
    } else if below <= bottom {
        below.max(available.top())
    } else {
        bottom
    };
    Some(egui::pos2(x, y))
}

impl BenchUpApp {
    pub(super) fn show_selection_toolbar(
        &mut self,
        ui: &egui::Ui,
        viewport: Rect,
        view_bar: Rect,
        rail: Option<Rect>,
    ) -> Option<Action> {
        if self.tool != Tool::Select
            || self.selected.is_empty()
            || self.gesture.is_some()
            || self.section_drag.is_some()
            || self.paste_preview.is_some()
            || self.history_preview.is_some()
            || self.project.blocked()
            || self.screenshot.open
            || self.settings_open
            || self.help
            || self.about
            || self.release_notes.open
            || self.object_creation.is_some()
            || self.object_rename.is_some()
            || self.text_editor.is_some()
            || !ui.is_enabled()
        {
            return None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.updates.open {
            return None;
        }

        let mut available = viewport.shrink(8.);
        available.min.y = available.top().max(view_bar.bottom() + GAP);
        if let Some(rail) = rail {
            available.max.y = available.bottom().min(rail.top() - GAP);
        }
        let width = available.width().min(WIDTH);
        if width < 216. {
            return None;
        }

        let ctx = ui.ctx();
        let revision = self.document_revision(ctx);
        let model = &self.doc.model;
        let language = Some(benchup_core::i18n::current_language());
        let toolbar = &mut self.selection_toolbar;
        if toolbar.revision != Some(revision) {
            toolbar.colors = popular_colors(model);
        }
        if toolbar.revision != Some(revision)
            || toolbar.context != model.edit_context
            || toolbar.language != language
            || toolbar.selected != self.selected
        {
            toolbar.summary = Summary::new(model, &self.selected, revision);
            toolbar.revision = Some(revision);
            toolbar.context = model.edit_context;
            toolbar.language = language;
            toolbar.selected.clone_from(&self.selected);
        }
        let summary = self.selection_toolbar.summary.as_ref()?;
        let projected = summary.projected_bounds(&self.doc.camera, viewport);
        let mut position = card_position(projected, viewport, available, width)?;
        if let Some(center) = self.compass_center() {
            let compass = Rect::from_center_size(center, Vec2::splat(2. * (COMPASS_RADIUS + GAP)));
            let card = Rect::from_min_size(position, egui::vec2(width, HEIGHT));
            if compass.intersects(card) {
                if compass.left() - width >= available.left() {
                    position.x = compass.left() - width;
                } else if compass.top() - HEIGHT >= available.top() {
                    position.y = compass.top() - HEIGHT;
                }
            }
        }
        let writable = self.shared_edit_allowed(ctx);
        let units = self.doc.display.units;
        let colors = Palette::for_ui(ui);
        let dark = ui.visuals().dark_mode;
        let swatches = self.selection_toolbar.colors;

        let layer = layer_id();
        egui::Area::new(layer.id)
            .order(layer.order)
            .fixed_pos(position)
            .default_size(egui::vec2(width, HEIGHT))
            .constrain(false)
            .movable(false)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.set_clip_rect(viewport.intersect(ui.clip_rect()));
                let (card, _) = ui.allocate_exact_size(egui::vec2(width, HEIGHT), Sense::hover());
                paint_card(ui, card, projected, colors, dark);
                let content = card.shrink(INSET);
                header(ui, content, summary, colors);
                let mut action = None;
                let cell_width = (content.width() - 2. * GAP) / 3.;
                for (index, (short, label)) in [
                    (
                        tr!("selection_toolbar.length_short"),
                        tr!("stock_settings.length"),
                    ),
                    (
                        tr!("selection_toolbar.width_short"),
                        tr!("stock_settings.width"),
                    ),
                    (
                        tr!("selection_toolbar.thickness_short"),
                        tr!("stock_settings.thickness"),
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    let axis = summary.axes[index];
                    let extent = (summary.bounds.1 - summary.bounds.0)[axis];
                    let cell = Rect::from_min_size(
                        content.min + egui::vec2(index as f32 * (cell_width + GAP), 24.),
                        egui::vec2(cell_width, 44.),
                    );
                    let editable =
                        writable && !summary.protected && !summary.hidden && extent > MIN_EXTENT;
                    let formatted = units.format_length(extent);
                    let display = formatted
                        .strip_suffix(units.length.symbol())
                        .unwrap_or(&formatted)
                        .trim_end();
                    if let Some(value) = dimension_input(
                        ui,
                        cell,
                        summary.input_id.with(index),
                        short,
                        &format!(
                            "{label} · {}\n{}",
                            units.length.symbol(),
                            tr!("selection_toolbar.enter_to_apply")
                        ),
                        display,
                        editable,
                    ) {
                        action = Some(Action::Resize { axis, value });
                    }
                }
                footer(ui, content, summary, swatches, writable, colors).or(action)
            })
            .inner
    }

    pub(super) fn apply_selection_toolbar_action(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::Command(command) => {
                let hidden_selection =
                    matches!(command, ContextAction::Hide).then(|| self.selected.clone());
                self.context_action(ctx, command);
                // Keep the selection addressable so the same control can show it again.
                if let Some(selection) = hidden_selection {
                    self.selected = selection;
                    self.hover = None;
                }
            }
            Action::Paint(color) => {
                let before = self.doc.model.clone();
                match self.doc.model.paint_selection(&self.selected, color) {
                    Ok(()) => {
                        self.finish_edit(tr!("selection_toolbar.paint_selection"), before, ctx)
                    }
                    Err(message) => self.say(ctx, message),
                }
            }
            Action::Resize { axis, value } => {
                let Some(summary) = self.selection_toolbar.summary.as_ref() else {
                    return;
                };
                self.resize_selection_dimension(ctx, summary.bounds, summary.basis, axis, &value);
            }
        }
        ctx.request_repaint();
    }
    pub(super) fn resize_selection_dimension(
        &mut self,
        ctx: &egui::Context,
        (lo, hi): (DVec3, DVec3),
        basis: DMat3,
        axis: usize,
        value: &str,
    ) {
        let extent = (hi - lo)[axis];
        if extent <= MIN_EXTENT || !self.shared_edit_allowed(ctx) {
            return;
        }
        let length = match precision::positive_length(value, self.doc.display.units.length) {
            Ok(length) => length,
            Err(message) => {
                self.say(ctx, message);
                return;
            }
        };
        let center = basis * ((lo + hi) * 0.5);
        let mut factors = DVec3::ONE;
        factors[axis] = length / extent;
        let before = self.doc.model.clone();
        match self
            .doc
            .model
            .scale_selection_in_basis(&self.selected, center, basis, factors)
        {
            Ok(()) => self.finish_edit(tr!("selection_toolbar.resize_selection"), before, ctx),
            Err(message) => self.say(ctx, message),
        }
    }
}

fn paint_card(ui: &egui::Ui, card: Rect, projected: Rect, colors: Palette, dark: bool) {
    let painter = ui.painter();
    painter.add(
        egui::epaint::Shadow {
            offset: [0, 5],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(if dark { 92 } else { 40 }),
        }
        .as_shape(card, 14),
    );
    painter.rect(
        card,
        14,
        colors.surface,
        Stroke::new(1., colors.border),
        egui::StrokeKind::Inside,
    );
    let x = projected
        .intersect(ui.clip_rect())
        .center()
        .x
        .clamp(card.left() + 20., card.right() - 20.);
    let arrow = if card.bottom() < projected.top() {
        Some((card.bottom(), 6.))
    } else if card.top() > projected.bottom() {
        Some((card.top(), -6.))
    } else {
        None
    };
    if let Some((y, tip)) = arrow {
        painter.add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(x - 6., y),
                egui::pos2(x, y + tip),
                egui::pos2(x + 6., y),
            ],
            colors.surface,
            Stroke::NONE,
        ));
    }
}

fn header(ui: &mut egui::Ui, content: Rect, summary: &Summary, colors: Palette) {
    let height = 18.;
    let details_width = if summary.details.is_empty() {
        0.
    } else {
        content.width() * 0.46
    };
    let name = Rect::from_min_size(
        content.min,
        egui::vec2(content.width() - details_width, height),
    );
    ui.put(
        name,
        egui::Label::new(
            RichText::new(&summary.name)
                .size(13.)
                .strong()
                .color(colors.ink),
        )
        .truncate()
        .halign(egui::Align::Min),
    )
    .on_hover_text(&summary.name);
    if details_width > 0. {
        let details =
            Rect::from_min_max(name.right_top(), egui::pos2(content.right(), name.bottom()));
        ui.put(
            details,
            egui::Label::new(
                RichText::new(&summary.details)
                    .size(12.)
                    .color(colors.muted),
            )
            .truncate()
            .halign(egui::Align::Max),
        )
        .on_hover_text(&summary.details);
    }
}

fn dimension_input(
    ui: &mut egui::Ui,
    cell: Rect,
    id: egui::Id,
    short: &str,
    label: &str,
    display: &str,
    editable: bool,
) -> Option<String> {
    let colors = crate::theme::ControlPalette::for_ui(ui);
    ui.painter().rect(
        cell,
        9,
        colors.surface,
        Stroke::new(1., colors.border),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        cell.min + egui::vec2(8., 5.),
        Align2::LEFT_TOP,
        short,
        FontId::proportional(11.),
        colors.muted,
    );
    let field = Rect::from_min_max(
        cell.min + egui::vec2(7., 15.),
        cell.max - egui::vec2(7., 4.),
    );
    dimension_field(ui, id, display, editable, None, |ui, field_edit| {
        let response = ui
            .put(
                field,
                field_edit
                    .font(FontId::proportional(15.))
                    .text_color(if editable { colors.ink } else { colors.muted })
                    .desired_width(field.width())
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO),
            )
            .on_hover_text(label);
        if response.has_focus() {
            ui.painter().rect_stroke(
                cell,
                9,
                Stroke::new(1., colors.focus),
                egui::StrokeKind::Inside,
            );
        }
        response
    })
}

type DimensionLayouter<'a> =
    &'a mut dyn FnMut(&egui::Ui, &dyn egui::TextBuffer, f32) -> std::sync::Arc<egui::Galley>;

pub(super) fn dimension_field(
    ui: &mut egui::Ui,
    id: egui::Id,
    display: &str,
    editable: bool,
    layouter: Option<DimensionLayouter<'_>>,
    layout: impl FnOnce(&mut egui::Ui, egui::TextEdit<'_>) -> egui::Response,
) -> Option<String> {
    let draft_id = egui::Id::unique(DIMENSION_DRAFT);
    let event_filter = egui::EventFilter {
        horizontal_arrows: true,
        vertical_arrows: true,
        escape: true,
        ..Default::default()
    };
    let draft = ui
        .data(|data| data.get_temp::<DimensionDraft>(draft_id))
        .filter(|draft| draft.id == id);
    let was_focused = editable && ui.memory(|memory| memory.has_focus(id));
    let mut value = draft
        .as_ref()
        .map_or_else(|| display.to_owned(), |draft| draft.value.clone());
    let field = egui::TextEdit::singleline(&mut value)
        .id(id)
        .align(Align2::LEFT_CENTER)
        .interactive(editable)
        .event_filter(event_filter)
        .char_limit(precision::MAX_INPUT_LEN);
    let field = if let Some(layouter) = layouter {
        field.layouter(layouter)
    } else {
        field
    };
    let response = layout(ui, field);
    if response.gained_focus() {
        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::select_all_str(&value)));
            state.store(ui.ctx(), id);
        }
    }
    if response.has_focus() {
        ui.memory_mut(|memory| memory.set_focus_lock_filter(id, event_filter));
        ui.data_mut(|data| {
            data.insert_temp(
                draft_id,
                DimensionDraft {
                    id,
                    value: value.clone(),
                },
            )
        });
    } else if draft.is_some() {
        ui.data_mut(|data| data.remove::<DimensionDraft>(draft_id));
    }
    (was_focused
        && value != display
        && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Enter)))
    .then_some(value)
}

fn footer(
    ui: &mut egui::Ui,
    content: Rect,
    summary: &Summary,
    swatches: [[u8; 3]; 3],
    writable: bool,
    colors: Palette,
) -> Option<Action> {
    let button_gap = 3.;
    let step = BUTTON_SIZE + button_gap;
    let button_rect = |x| {
        Rect::from_min_size(
            egui::pos2(x, content.bottom() - BUTTON_SIZE),
            Vec2::splat(BUTTON_SIZE),
        )
    };
    let mut action = None;
    let editable = writable && !summary.protected && !summary.hidden;
    for (index, rgb) in swatches.into_iter().enumerate() {
        let rect = button_rect(content.left() + index as f32 * step);
        let color = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
        let label = format!(
            "{} · #{:02X}{:02X}{:02X}",
            tr!("selection_toolbar.paint_selection"),
            rgb[0],
            rgb[1],
            rgb[2]
        );
        let response = compact_button(
            ui,
            rect,
            ("swatch", index),
            &label,
            editable && summary.has_faces,
        );
        ui.painter().rect(
            rect.shrink(2.),
            6,
            color,
            Stroke::new(1., Color32::from_white_alpha(32)),
            egui::StrokeKind::Inside,
        );
        if response.hovered() || response.has_focus() || summary.color == Some(rgb) {
            ui.painter().rect_stroke(
                rect,
                8,
                Stroke::new(1.5, colors.accent),
                egui::StrokeKind::Inside,
            );
        }
        if response.clicked() && summary.color != Some(rgb) {
            action = Some(Action::Paint(rgb));
        }
    }

    let visibility = if summary.hidden {
        (ContextAction::Unhide, "eye", tr!("outliner.show"), writable)
    } else {
        (
            ContextAction::Hide,
            "eye_closed",
            tr!("context_menu.hide"),
            editable,
        )
    };
    let lock = if summary.locked {
        (
            ContextAction::Unlock,
            "unlock",
            tr!("context_menu.unlock"),
            writable && !summary.hidden,
        )
    } else {
        (
            ContextAction::Lock,
            "lock",
            tr!("context_menu.lock"),
            writable && !summary.hidden,
        )
    };
    let right = content.right() - 4. * step + button_gap;
    for (index, (command, icon, label, enabled)) in [
        visibility,
        (ContextAction::Copy, "copy", tr!("context_menu.copy"), true),
        (
            ContextAction::Duplicate,
            "duplicate",
            tr!("context_menu.duplicate"),
            editable,
        ),
        lock,
    ]
    .into_iter()
    .enumerate()
    {
        let rect = button_rect(right + index as f32 * step);
        let response = compact_button(ui, rect, ("action", index), label, enabled);
        let color = if response.hovered() || response.has_focus() {
            colors.ink
        } else {
            colors.muted
        };
        icons::line_icon(
            ui.painter(),
            rect.center(),
            icon,
            if enabled {
                color
            } else {
                color.gamma_multiply(0.45)
            },
        );
        if response.clicked() {
            action = Some(Action::Command(command));
        }
    }
    action
}

fn compact_button(
    ui: &mut egui::Ui,
    rect: Rect,
    key: (&'static str, usize),
    label: &str,
    enabled: bool,
) -> egui::Response {
    let response = ui.interact(
        rect,
        ui.make_persistent_id(key),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if enabled && (response.hovered() || response.has_focus()) {
        ui.painter()
            .rect_filled(rect, 7, Palette::for_ui(ui).hovered);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    response.on_hover_text(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_toolbar_resizes_a_rotated_group_along_its_own_axes() {
        let mut model = Model::default();
        let corners = [
            DVec3::ZERO,
            DVec3::X * 4.,
            DVec3::new(4., 2., 0.),
            DVec3::Y * 2.,
        ];
        for index in 0..4 {
            model
                .add_edge(corners[index], corners[(index + 1) % 4])
                .unwrap();
        }
        let group = model
            .make_object(&model.selectable_entities(), false, "Apron")
            .unwrap();
        let selected = BTreeSet::from([group]);
        model
            .rotate_selection(&selected, DVec3::ZERO, DVec3::Z, 35.)
            .unwrap();

        let summary = Summary::new(&model, &selected, 0).unwrap();
        assert_eq!(summary.name, "Apron");
        assert_eq!(summary.axes, [0, 1, 2]);
        let (lo, hi) = summary.bounds;
        let center = summary.basis * ((lo + hi) * 0.5);
        model
            .scale_selection_in_basis(&selected, center, summary.basis, DVec3::new(1.5, 1., 1.))
            .unwrap();
        let (new_lo, new_hi) = model
            .selection_bounds_in_basis(&selected, summary.basis)
            .unwrap();
        assert!((new_hi - new_lo).abs_diff_eq(DVec3::new(6., 2., 0.), 1e-9));
        assert!((new_lo + new_hi).abs_diff_eq(lo + hi, 1e-9));
        model.validate().unwrap();
    }

    #[test]
    fn selection_toolbar_keeps_hidden_selection_available_for_show() {
        let ctx = egui::Context::default();
        let mut app = BenchUpApp::with_document(Document::default(), None, true);
        let edge = app.doc.model.add_edge(DVec3::ZERO, DVec3::X).unwrap();
        app.selected = BTreeSet::from([edge]);

        app.apply_selection_toolbar_action(&ctx, Action::Command(ContextAction::Hide));
        assert!(app.doc.model.is_hidden(edge));
        assert_eq!(app.selected, BTreeSet::from([edge]));
        assert!(
            Summary::new(&app.doc.model, &app.selected, 0)
                .unwrap()
                .hidden
        );

        app.apply_selection_toolbar_action(&ctx, Action::Command(ContextAction::Unhide));
        assert!(!app.doc.model.is_hidden(edge));
        assert_eq!(app.selected, BTreeSet::from([edge]));
    }

    #[test]
    fn selection_toolbar_ranks_project_paint_and_fills_unused_slots() {
        let mut model = Model::default();
        let blue = [56, 106, 170];
        let cream = FALLBACK_COLORS[2];
        assert_eq!(popular_colors(&model), FALLBACK_COLORS);
        model
            .face_colors
            .extend([(1, cream), (2, blue), (3, cream)]);
        assert_eq!(popular_colors(&model), [cream, blue, FALLBACK_COLORS[0]]);
    }

    #[test]
    fn selection_toolbar_places_the_card_above_or_below_within_the_viewport() {
        let viewport = Rect::from_min_size(Pos2::ZERO, egui::vec2(650., 500.));
        let available = Rect::from_min_max(egui::pos2(8., 45.), egui::pos2(642., 435.));
        let bottom_right = Rect::from_min_size(egui::pos2(610., 300.), egui::vec2(30., 50.));
        let position = card_position(bottom_right, viewport, available, WIDTH).unwrap();
        assert_eq!(position.x + WIDTH, available.right());
        assert!(position.y + HEIGHT < bottom_right.top());
        let top_left = Rect::from_min_size(egui::pos2(5., 60.), egui::vec2(30., 50.));
        let position = card_position(top_left, viewport, available, WIDTH).unwrap();
        assert_eq!(position.x, available.left());
        assert!(position.y > top_left.bottom());
    }
}
