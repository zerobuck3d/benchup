//! The layout and selection helpers shared by the planning stages: two side panels
//! with the Design sidebar widths around a centre panel, and parts that are
//! highlighted when selected in the model and selected when clicked.
use super::*;
use cutting_view::Pick;

pub(super) const CENTRE_MIN_WIDTH: f32 = 360.;

/// Side panel widths shared with the Design sidebars, so every stage keeps one layout.
pub(super) fn side_widths(available: f32, left: f32, right: f32) -> [f32; 2] {
    let budget = (available - CENTRE_MIN_WIDTH).max(0.);
    let minimum = MIN_INSPECTOR_WIDTH.min(budget / 2.);
    let left = left.clamp(minimum, (budget - minimum).max(minimum));
    let right = right.clamp(minimum, (budget - left).max(minimum));
    [left, right]
}

/// A drag handle on a side panel's inner edge that resizes the shared sidebar width.
fn resize_edge(ui: &mut egui::Ui, edge: f32, rect: Rect, direction: f32, width: &mut f32, maximum: f32) {
    let grab = ui.style().interaction.resize_grab_radius_side;
    let handle = Rect::from_min_max(
        egui::pos2(edge - grab, rect.top()),
        egui::pos2(edge + grab, rect.bottom()),
    );
    let resize = ui.interact(handle, ui.scope_id().with(("stage_resize", direction as i8)), Sense::click_and_drag());
    if resize.hovered() || resize.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    if resize.dragged() {
        *width = (rect.width() + direction * ui.input(|input| input.pointer.delta().x))
            .clamp(MIN_INSPECTOR_WIDTH, maximum);
        ui.ctx().request_repaint();
    }
}

impl BenchUpApp {
    /// Shows a stage's left and right panels and its centre. Each part receives the
    /// app, so the panels can edit it.
    pub(super) fn stage_panels(
        &mut self,
        ui: &mut egui::Ui,
        id: &'static str,
        left: impl FnOnce(&mut Self, &mut egui::Ui),
        right: impl FnOnce(&mut Self, &mut egui::Ui),
        centre: impl FnOnce(&mut Self, &mut egui::Ui),
    ) {
        self.viewport = Rect::NOTHING;
        let [left_width, right_width] =
            side_widths(ui.available_width(), self.left_inspector_width, self.inspector_width);
        let fill = Palette::sidebar_fill(ui);
        let left = egui::Panel::left((id, "left"))
            .exact_size(left_width)
            .resizable(false)
            .show_separator_line(true)
            .frame(egui::Frame::new().fill(fill))
            .show(ui, |ui| left(self, ui));
        let right = egui::Panel::right((id, "right"))
            .exact_size(right_width)
            .resizable(false)
            .show_separator_line(true)
            .frame(egui::Frame::new().fill(fill))
            .show(ui, |ui| right(self, ui));
        let maximum = (ui.available_width() + left_width + right_width - CENTRE_MIN_WIDTH)
            .clamp(MIN_INSPECTOR_WIDTH, MAX_INSPECTOR_WIDTH);
        resize_edge(ui, left.response.rect.right(), left.response.rect, 1., &mut self.left_inspector_width, maximum);
        resize_edge(ui, right.response.rect.left(), right.response.rect, -1., &mut self.inspector_width, maximum);

        let colors = Palette::for_ui(ui);
        let background = if ui.visuals().dark_mode { colors.canvas } else { colors.surface };
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(background))
            .show(ui, |ui| centre(self, ui));
    }

    /// The given objects that are selected, directly, through an enclosing group, or
    /// through their own faces and edges.
    pub(super) fn selected_parts(&self, objects: impl IntoIterator<Item = u64>) -> BTreeSet<u64> {
        let model = &self.doc.model;
        objects
            .into_iter()
            .filter(|id| {
                std::iter::successors(Some(*id), |id| model.parent(*id))
                    .any(|id| self.selected.contains(&id))
                    || model
                        .objects
                        .get(id)
                        .is_some_and(|object| !object.entities.is_disjoint(&self.selected))
            })
            .collect()
    }

    /// Selects clicked parts. Parts from different groups are selected through their
    /// enclosing groups in the deepest context they share, because a selection stays
    /// inside one editing context. `keep_scope` stores what the stage covered before
    /// the first click, so the stage does not shrink to the clicked parts.
    pub(super) fn select_parts(
        &mut self,
        pick: Pick,
        ctx: &egui::Context,
        keep_scope: fn(&mut Self) -> &mut Option<BTreeSet<u64>>,
    ) {
        let model = &self.doc.model;
        let objects: Vec<u64> = pick
            .objects
            .into_iter()
            .filter(|id| model.contains_entity(id))
            .collect();
        let ancestors = |id: u64| -> Vec<Option<u64>> {
            let mut chain: Vec<_> = std::iter::successors(model.parent(id), |id| model.parent(*id))
                .map(Some)
                .collect();
            chain.push(None);
            chain
        };
        let Some(&first) = objects.first() else {
            return;
        };
        let chains: Vec<_> = objects.iter().map(|id| ancestors(*id)).collect();
        let context = chains[0]
            .iter()
            .find(|context| chains.iter().all(|chain| chain.contains(context)))
            .copied()
            .flatten();
        let targets: BTreeSet<u64> = objects
            .iter()
            .filter_map(|id| {
                std::iter::successors(Some(*id), |id| model.parent(*id))
                    .find(|id| model.parent(*id) == context)
            })
            .collect();
        let additive = pick.additive && model.edit_context == context;
        let anchor = targets.first().copied().unwrap_or(first);
        let selected = self.selected.clone();
        keep_scope(self).get_or_insert(selected);
        if !self.prepare_outliner_selection(anchor, ctx) {
            return;
        }
        if additive {
            for target in targets {
                if !self.selected.remove(&target) {
                    self.selected.insert(target);
                }
            }
        } else {
            self.selected = targets;
        }
        self.outliner_anchor = None;
        self.hover = None;
        ctx.request_repaint();
    }
}
