//! The Cut list stage: the parts on the left, the cut table and stock sheets in the
//! centre, and the stock to buy, the summary with the exports, and the layout options
//! on the right.
//! Clicking a part, row or piece selects it in the model, and the model selection is
//! highlighted here.
//!
//! The side panels use the same docking as Design's sidebars, with their own sections
//! and saved layout, so sections can be reordered, collapsed, moved between sides and
//! split into areas.
use super::*;
use benchup_core::tr;
use crate::cutting_plan::{CutReport, CutView};
use cutting_view::{ListView, Pick, Totals};
use sidebar::{DockSection, InspectorSide, SectionContents};

const CENTRE_MIN_WIDTH: f32 = 360.;
const PARTS_SCROLL: &str = "cut_list/parts";
const TABLE_SCROLL: &str = "cut_list/table";

/// The sections of the Cut list stage's sidebars.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum CutListSection {
    Parts,
    Stock,
    Summary,
    Layout,
}

impl DockSection for CutListSection {
    // Keep new sections at the end so older saved layouts only gain them.
    const SECTIONS: &'static [Self] = &[Self::Parts, Self::Stock, Self::Summary, Self::Layout];
    const ID_SALT: &'static str = "cut_list";

    fn index(self) -> usize {
        self as usize
    }

    fn key(self) -> &'static str {
        match self {
            Self::Parts => "cut_list_parts",
            Self::Stock => "cut_list_stock",
            Self::Summary => "cut_list_summary",
            Self::Layout => "cut_list_layout",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Parts => tr!("cutting_view.parts"),
            Self::Stock => tr!("cutting_view.stock_to_buy"),
            Self::Summary => tr!("cutting_view.summary"),
            Self::Layout => tr!("cutting_view.layout_options"),
        }
    }

    fn default_open(self) -> bool {
        true
    }

    fn default_side(self) -> InspectorSide {
        match self {
            Self::Parts => InspectorSide::Left,
            Self::Stock | Self::Summary | Self::Layout => InspectorSide::Right,
        }
    }

    fn scroll_key(side: InspectorSide) -> &'static str {
        match side {
            InspectorSide::Left => "cut_list/left",
            InspectorSide::Right => "cut_list/right",
        }
    }

    fn flush_body(self) -> bool {
        self == Self::Parts
    }
}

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
/// `None` stands for a side without sections, which shrinks to a strip that still
/// accepts dropped sections.
fn side_widths(available: f32, left: Option<f32>, right: Option<f32>) -> [f32; 2] {
    let budget = (available - CENTRE_MIN_WIDTH).max(0.);
    match (left, right) {
        (Some(left), Some(right)) => {
            let minimum = MIN_INSPECTOR_WIDTH.min(budget / 2.);
            let left = left.clamp(minimum, (budget - minimum).max(minimum));
            let right = right.clamp(minimum, (budget - left).max(minimum));
            [left, right]
        }
        (Some(width), None) | (None, Some(width)) => {
            let budget = (budget - EMPTY_INSPECTOR_WIDTH).max(0.);
            let width = width.clamp(MIN_INSPECTOR_WIDTH.min(budget), budget);
            if left.is_some() {
                [width, EMPTY_INSPECTOR_WIDTH]
            } else {
                [EMPTY_INSPECTOR_WIDTH, width]
            }
        }
        (None, None) => [EMPTY_INSPECTOR_WIDTH; 2],
    }
}

/// Draws the Cut list sections for one frame and collects what they ask for.
struct Sections<'a> {
    app: &'a mut BenchUpApp,
    view: Option<&'a CutView>,
    totals: Option<&'a Totals>,
    highlighted: &'a BTreeSet<u64>,
    reveal_parts: bool,
    selection: &'a mut bool,
    pick: Option<Pick>,
    labels: bool,
    pdf: bool,
}

impl SectionContents<CutListSection> for Sections<'_> {
    fn section_contents(&mut self, ui: &mut egui::Ui, section: CutListSection, fill_pane: bool) {
        let currency = self.app.general_settings.stock.currency.clone();
        match section {
            CutListSection::Parts => {
                let pick =
                    self.app.cut_list_parts(ui, self.view, self.highlighted, self.reveal_parts, fill_pane);
                self.pick = self.pick.take().or(pick);
            }
            CutListSection::Stock => {
                if let (Some(view), Some(totals)) = (self.view, self.totals) {
                    cutting_view::stock_to_buy(ui, view, totals, &currency);
                }
            }
            CutListSection::Summary => {
                if let Some(totals) = self.totals {
                    let used_cost = self.app.project.cutting_plan_used_area_cost;
                    cutting_view::summary(ui, totals, &currency, used_cost);
                    ui.add_space(8.);
                }
                // The exports follow the totals they report, wherever the section is docked.
                let (labels, pdf) = self.export_buttons(ui);
                self.labels |= labels;
                self.pdf |= pdf;
            }
            CutListSection::Layout => {
                self.app.cut_report_controls(ui, CutReport::CuttingPlan, self.selection);
            }
        }
    }
}

impl Sections<'_> {
    fn export_buttons(&self, ui: &mut egui::Ui) -> (bool, bool) {
        let enabled = !self.app.project.blocked();
        let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.;
        ui.horizontal(|ui| {
            let labels = ui
                .add_enabled(
                    enabled,
                    egui::Button::new(tr!("projects.workshop_labels")).min_size(egui::vec2(width, 0.)),
                )
                .clicked();
            let pdf = ui
                .scope(|ui| {
                    ui.set_width(width);
                    ui.spacing_mut().button_padding.x = 0.;
                    ui.with_layout(egui::Layout::top_down_justified(egui::Align::Center), |ui| {
                        primary_button(ui, tr!("projects.generate_pdf"), enabled && self.view.is_some())
                    })
                    .inner
                })
                .inner
                .clicked();
            (labels, pdf)
        })
        .inner
    }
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
        let totals = view
            .as_ref()
            .ok()
            .map(|view| cutting_view::totals(view, &self.general_settings.stock));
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

        // The sidebars borrow the app while they draw the sections.
        let mut sidebar = std::mem::take(&mut self.cut_list_sidebar);
        sidebar.ensure_restored();
        sidebar.begin(ui);
        let shown = |side, width| (!sidebar.is_empty(side)).then_some(width);
        let [left_width, right_width] = side_widths(
            ui.available_width(),
            shown(InspectorSide::Left, self.left_inspector_width),
            shown(InspectorSide::Right, self.inspector_width),
        );
        let fill = Palette::sidebar_fill(ui);
        let mut sections = Sections {
            app: self,
            view: view.as_ref().ok().copied(),
            totals: totals.as_ref(),
            highlighted: &highlighted,
            reveal_parts,
            selection: &mut selection,
            pick: None,
            labels: false,
            pdf: false,
        };
        let mut panels = Vec::new();
        for (side, panel, width) in [
            (InspectorSide::Left, egui::Panel::left("cut_list_left"), left_width),
            (InspectorSide::Right, egui::Panel::right("cut_list_right"), right_width),
        ] {
            let panel = panel
                .exact_size(width)
                .resizable(false)
                .show_separator_line(true)
                .frame(egui::Frame::new().fill(fill))
                .show(ui, |ui| {
                    ui.spacing_mut().scroll.bar_outer_margin = 0.;
                    sidebar.show_side(ui, side, &mut sections);
                });
            panels.push((side, panel.response.rect));
        }
        sidebar.finish(ui, &mut sections);
        let Sections { pick, labels, pdf, .. } = sections;
        let maximum = (ui.available_width() + left_width + right_width - CENTRE_MIN_WIDTH)
            .clamp(MIN_INSPECTOR_WIDTH, MAX_INSPECTOR_WIDTH);
        for (side, rect) in panels {
            if sidebar.is_empty(side) {
                continue;
            }
            match side {
                InspectorSide::Left => {
                    resize_edge(ui, rect.right(), rect, 1., &mut self.left_inspector_width, maximum);
                }
                InspectorSide::Right => {
                    resize_edge(ui, rect.left(), rect, -1., &mut self.inspector_width, maximum);
                }
            }
        }
        self.cut_list_sidebar = sidebar;
        let mut picks = vec![pick.map(|pick| (Panel::Parts, pick))];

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

        if labels {
            self.prepare_cut_report(CutReport::WorkshopLabels);
        }
        if pdf {
            self.export_cut_report(&ctx, CutReport::CuttingPlan, selection);
        }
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

    /// The parts list. Alone in its area it fills the area; beside other sections it
    /// keeps a bounded height and scrolls on its own, like the Outliner.
    fn cut_list_parts(
        &mut self,
        ui: &mut egui::Ui,
        view: Option<&CutView>,
        highlighted: &BTreeSet<u64>,
        reveal: bool,
        fill_pane: bool,
    ) -> Option<Pick> {
        let view = view?;
        let height = if fill_pane {
            ui.available_height()
        } else {
            (ui.clip_rect().bottom() - ui.cursor().min.y).clamp(60., 480.)
        };
        let area = sidebar::restored_scroll_area(
            ui,
            PARTS_SCROLL,
            egui::ScrollArea::vertical()
                .id_salt(PARTS_SCROLL)
                .max_height(height)
                .auto_shrink([false, !fill_pane]),
        );
        let last = self.project.cut_list.parts;
        let (pick, shown, in_view) =
            cutting_view::parts_list(ui, area, view, highlighted, reveal.then_some(last));
        self.project.cut_list.parts = shown;
        self.project.cut_list.reveal_parts &= !in_view;
        sidebar::remember_scroll(ui.ctx(), PARTS_SCROLL, egui::vec2(0., shown.offset));
        pick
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
