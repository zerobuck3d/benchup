//! The Cut list stage: the parts on the left, the cut table and stock sheets in the
//! centre, and the stock to buy, summary, layout options and exports on the right.
//! Clicking a part, row or piece selects it in the model, and the model selection is
//! highlighted here.
use super::*;
use benchup_core::tr;
use crate::cutting_plan::{CutReport, CutView};
use cutting_view::{ListView, Pick};

const CENTRE_MIN_WIDTH: f32 = 360.;
const PARTS_SCROLL: &str = "cut_list/parts";
const SUMMARY_SCROLL: &str = "cut_list/summary";
const TABLE_SCROLL: &str = "cut_list/table";

/// Where a click in the stage came from. The panel that was clicked stays where it
/// is; the others scroll to the new selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Panel {
    Parts,
    Table,
}

/// Runtime state of the open stage, reset when it closes.
#[derive(Default)]
pub(crate) struct State {
    /// The highlighted parts last frame; `None` before the stage first shows them.
    highlighted: Option<BTreeSet<u64>>,
    origin: Option<Panel>,
    parts: ListView,
    /// Panels that still have to scroll to the selection. Each stays pending until
    /// the panel has laid out the selected part and asked to show it.
    reveal_parts: bool,
    reveal_table: bool,
}

/// Side panel widths shared with the Design sidebars, so both stages keep one layout.
fn side_widths(available: f32, left: f32, right: f32) -> [f32; 2] {
    let budget = (available - CENTRE_MIN_WIDTH).max(0.);
    let minimum = MIN_INSPECTOR_WIDTH.min(budget / 2.);
    let left = left.clamp(minimum, (budget - minimum).max(minimum));
    let right = right.clamp(minimum, (budget - left).max(minimum));
    [left, right]
}

impl BenchUpApp {
    pub(super) fn cut_list_stage(&mut self, ui: &mut egui::Ui) {
        self.viewport = Rect::NOTHING;
        let ctx = ui.ctx().clone();
        let selection_before = self.cut_report_selection();
        let mut selection = selection_before;
        let revision = self.document_revision(&ctx);
        let model = self.document_model.shared();
        let scope = if selection { self.cut_scope().clone() } else { BTreeSet::new() };
        let layout = self.project.cutting_plan_layout;
        // The cache lends its layout for the whole frame while the panels edit the app.
        let mut cache = std::mem::take(&mut self.project.cut_view);
        let result = cache.view(&ctx, revision, &model, &scope, layout);
        let view = cutting_view::finished(result);
        let highlighted = view.as_ref().map(|view| self.selected_cut_parts(view)).unwrap_or_default();
        // A new selection scrolls into view, except in the panel where it was clicked.
        let origin = self.project.cut_list.origin.take();
        let changed = self.project.cut_list.highlighted.as_ref() != Some(&highlighted);
        if changed {
            let reveal = |panel| !highlighted.is_empty() && origin != Some(panel);
            self.project.cut_list.reveal_parts = reveal(Panel::Parts);
            self.project.cut_list.reveal_table = reveal(Panel::Table);
            self.project.cut_list.highlighted = Some(highlighted.clone());
        }
        let (reveal_parts, reveal_table) =
            (self.project.cut_list.reveal_parts, self.project.cut_list.reveal_table);

        let [left_width, right_width] =
            side_widths(ui.available_width(), self.left_inspector_width, self.inspector_width);
        let mut picks = Vec::new();
        let fill = Palette::sidebar_fill(ui);
        let left = egui::Panel::left("cut_list_left")
            .exact_size(left_width)
            .resizable(false)
            .show_separator_line(true)
            .frame(egui::Frame::new().fill(fill))
            .show(ui, |ui| {
                let pick = self.cut_list_parts(ui, view.as_ref().ok().copied(), &highlighted, reveal_parts);
                picks.push(pick.map(|pick| (Panel::Parts, pick)));
            });
        let right = egui::Panel::right("cut_list_right")
            .exact_size(right_width)
            .resizable(false)
            .show_separator_line(true)
            .frame(egui::Frame::new().fill(fill))
            .show(ui, |ui| self.cut_list_summary(ui, view.as_ref().ok().copied(), &mut selection));
        let maximum = (ui.available_width() + left_width + right_width - CENTRE_MIN_WIDTH)
            .clamp(MIN_INSPECTOR_WIDTH, MAX_INSPECTOR_WIDTH);
        resize_edge(ui, left.response.rect.right(), left.response.rect, 1., &mut self.left_inspector_width, maximum);
        resize_edge(ui, right.response.rect.left(), right.response.rect, -1., &mut self.inspector_width, maximum);

        let colors = Palette::for_ui(ui);
        let background = if ui.visuals().dark_mode { colors.canvas } else { colors.surface };
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(background))
            .show(ui, |ui| {
                let area = sidebar::restored_scroll_area(
                    ui,
                    TABLE_SCROLL,
                    egui::ScrollArea::vertical()
                        .id_salt(TABLE_SCROLL)
                        .auto_shrink([false, false]),
                );
                let output = area.show(ui, |ui| {
                    egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 20)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing = egui::vec2(8., 8.);
                        ui.text_heading(tr!("app.main_section.cut_list"));
                        ui.text_weak(tr!("cutting_view.lead"));
                        match &view {
                            Ok(view) => {
                                let (pick, revealed) =
                                    cutting_view::show(ui, view, &highlighted, layout.kerf_mm, reveal_table);
                                picks.push(pick.map(|pick| (Panel::Table, pick)));
                                self.project.cut_list.reveal_table &= !revealed;
                            }
                            Err(message) => {
                                ui.text_label(message.as_str());
                            }
                        }
                    });
                });
                sidebar::remember_scroll(ui.ctx(), TABLE_SCROLL, output.state.clamped_offset());
            });
        self.project.cut_view = cache;

        if selection != selection_before {
            self.project.cutting_plan_selection_preference = Some(selection);
            // A new scope choice starts from the current selection.
            self.project.cut_scope = None;
        }
        if let Some((panel, pick)) = picks.into_iter().flatten().last() {
            self.select_cut_parts(pick, &ctx);
            self.project.cut_list.origin = Some(panel);
        }
    }

    fn cut_list_parts(
        &mut self,
        ui: &mut egui::Ui,
        view: Option<&CutView>,
        highlighted: &BTreeSet<u64>,
        reveal: bool,
    ) -> Option<Pick> {
        let pieces: usize = view.map_or(0, |view| {
            view.sections.iter().flat_map(|section| &section.rows).map(|row| row.quantity).sum()
        });
        egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.text_strong(tr!("cutting_view.parts"));
                ui.text_weak(pieces.to_string());
            });
        });
        let view = view?;
        let area = sidebar::restored_scroll_area(
            ui,
            PARTS_SCROLL,
            egui::ScrollArea::vertical()
                .id_salt(PARTS_SCROLL)
                .auto_shrink([false, false]),
        );
        let last = self.project.cut_list.parts;
        let (pick, shown, in_view) = egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(4, 0))
            .show(ui, |ui| {
                cutting_view::parts_list(ui, area, view, highlighted, reveal.then_some(last))
            })
            .inner;
        self.project.cut_list.parts = shown;
        self.project.cut_list.reveal_parts &= !in_view;
        sidebar::remember_scroll(ui.ctx(), PARTS_SCROLL, egui::vec2(0., shown.offset));
        pick
    }

    fn cut_list_summary(&mut self, ui: &mut egui::Ui, view: Option<&CutView>, selection: &mut bool) {
        let ctx = ui.ctx().clone();
        let actions = egui::Panel::bottom("cut_list_actions")
            .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 10)))
            .show_separator_line(true)
            .show(ui, |ui| {
                let enabled = !self.project.blocked();
                let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.;
                ui.horizontal(|ui| {
                    let labels = ui
                        .add_enabled(
                            enabled,
                            egui::Button::new(tr!("projects.workshop_labels"))
                                .min_size(egui::vec2(width, 0.)),
                        )
                        .clicked();
                    let pdf = ui
                        .scope(|ui| {
                            ui.set_width(width);
                            ui.spacing_mut().button_padding.x = 0.;
                            ui.with_layout(egui::Layout::top_down_justified(egui::Align::Center), |ui| {
                                primary_button(ui, tr!("projects.generate_pdf"), enabled && view.is_some())
                            })
                            .inner
                        })
                        .inner
                        .clicked();
                    (labels, pdf)
                })
                .inner
            })
            .inner;
        let area = sidebar::restored_scroll_area(
            ui,
            SUMMARY_SCROLL,
            egui::ScrollArea::vertical()
                .id_salt(SUMMARY_SCROLL)
                .auto_shrink([false, false]),
        );
        let output = area.show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if let Some(view) = view {
                    let currency = self.general_settings.stock.currency.clone();
                    let totals = cutting_view::totals(view, &self.general_settings.stock);
                    sidebar::inspector_section(ui, tr!("cutting_view.stock_to_buy"), "cut_list_stock", true, |ui| {
                        cutting_view::stock_to_buy(ui, view, &totals, &currency);
                    });
                    let used_cost = self.project.cutting_plan_used_area_cost;
                    sidebar::inspector_section(ui, tr!("cutting_view.summary"), "cut_list_summary", true, |ui| {
                        cutting_view::summary(ui, &totals, &currency, used_cost);
                    });
                }
                sidebar::inspector_section(ui, tr!("cutting_view.layout_options"), "cut_list_layout", true, |ui| {
                    self.cut_report_controls(ui, CutReport::CuttingPlan, selection);
                });
            });
        });
        sidebar::remember_scroll(&ctx, SUMMARY_SCROLL, output.state.clamped_offset());
        let (labels, pdf) = actions;
        if labels {
            self.prepare_cut_report(CutReport::WorkshopLabels);
        }
        if pdf {
            self.export_cut_report(&ctx, CutReport::CuttingPlan, *selection);
        }
    }

    /// Cut list objects that are selected, directly, through an enclosing group, or
    /// through their own faces and edges.
    pub(super) fn selected_cut_parts(&self, view: &CutView) -> BTreeSet<u64> {
        let model = &self.doc.model;
        view.sections
            .iter()
            .flat_map(|section| &section.rows)
            .flat_map(|row| row.objects.iter().flatten())
            .copied()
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

    /// Selects clicked cut list parts. Parts from different groups are selected through
    /// their enclosing groups in the deepest context they share, because a selection
    /// stays inside one editing context.
    pub(super) fn select_cut_parts(&mut self, pick: Pick, ctx: &egui::Context) {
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
        self.project.cut_scope.get_or_insert_with(|| self.selected.clone());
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

/// A drag handle on a side panel's inner edge that resizes the shared sidebar width.
fn resize_edge(ui: &mut egui::Ui, edge: f32, rect: Rect, direction: f32, width: &mut f32, maximum: f32) {
    let grab = ui.style().interaction.resize_grab_radius_side;
    let handle = Rect::from_min_max(
        egui::pos2(edge - grab, rect.top()),
        egui::pos2(edge + grab, rect.bottom()),
    );
    let resize = ui.interact(handle, ui.scope_id().with(("cut_list_resize", direction as i8)), Sense::click_and_drag());
    if resize.hovered() || resize.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    if resize.dragged() {
        *width = (rect.width() + direction * ui.input(|input| input.pointer.delta().x))
            .clamp(MIN_INSPECTOR_WIDTH, maximum);
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
#[path = "cut_list_stage_tests.rs"]
mod tests;
