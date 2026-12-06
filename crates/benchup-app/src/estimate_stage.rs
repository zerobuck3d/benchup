//! The Estimate stage: the breakdown by category on the left, the times, quantities
//! and costs of each category in the centre, and the pricing, the workshop rates, the
//! totals with the exports, the summary, and the sanding and finishing of the
//! selected parts on the right. Clicking a row selects its parts in the model, and
//! the rows of selected parts are highlighted.
//!
//! The side panels use the same docking as Design's sidebars, with their own sections
//! and saved layout, so sections can be reordered, collapsed, moved between sides and
//! split into areas.
use super::*;
use benchup_core::surface_treatment::Task;
use benchup_core::tr;
use crate::estimate_pdf::ClientQuote;
use crate::inspector_table::{Column, InspectorTable};
use cutting_view::Pick;
use estimate_pricing::{Pricing, Quote, Rounding};
use sidebar::{DockSection, InspectorSide, SectionContents};
use time_estimates::{Breakdown, format_minutes};

pub(super) const CENTRE_MIN_WIDTH: f32 = 360.;
const CENTRE_SCROLL: &str = "estimate/centre";
const COUNT_WIDTH: f32 = 72.;
const VALUE_WIDTH: f32 = 96.;
const CATEGORY_ROW_HEIGHT: f32 = 44.;

/// The groups of work and materials an estimate is broken into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Category {
    Materials,
    Cutting,
    Joinery,
    Router,
    Sanding,
    Finishing,
}

impl Category {
    pub(super) const ALL: [Self; 6] =
        [Self::Materials, Self::Cutting, Self::Joinery, Self::Router, Self::Sanding, Self::Finishing];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Materials => tr!("sidebar.materials"),
            Self::Cutting => tr!("estimate_stage.cutting"),
            Self::Joinery => tr!("app.main_section.joinery"),
            Self::Router => tr!("router.router"),
            Self::Sanding => tr!("time_estimates.sanding"),
            Self::Finishing => tr!("time_estimates.finishing"),
        }
    }

    fn color(self) -> Color32 {
        match self {
            Self::Materials => Color32::from_rgb(0xcf, 0xa7, 0x71),
            Self::Cutting => Color32::from_rgb(0x5b, 0x8d, 0xb8),
            Self::Joinery => Color32::from_rgb(0xc4, 0x6a, 0x4a),
            Self::Router => Color32::from_rgb(0x9a, 0x86, 0xc2),
            Self::Sanding => Color32::from_rgb(0xd6, 0xb3, 0x5c),
            Self::Finishing => Color32::from_rgb(0x6f, 0x9c, 0x78),
        }
    }
}

/// Hands-on minutes and bought materials of one category.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Share {
    pub minutes: f64,
    pub supplies: f64,
}

/// Sanding passes, including those between varnish coats.
/// The sections of the Estimate stage's sidebars.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum EstimateSection {
    Categories,
    Pricing,
    WorkshopRates,
    Totals,
    Summary,
    SandingFinishing,
}

impl DockSection for EstimateSection {
    // Keep new sections at the end so older saved layouts only gain them.
    const SECTIONS: &'static [Self] = &[
        Self::Categories,
        Self::Pricing,
        Self::WorkshopRates,
        Self::Totals,
        Self::Summary,
        Self::SandingFinishing,
    ];
    const ID_SALT: &'static str = "estimate";

    fn index(self) -> usize {
        self as usize
    }

    fn key(self) -> &'static str {
        // The right-hand keys are the ones the sections had before they could be
        // docked, so their remembered disclosure carries over.
        match self {
            Self::Categories => "estimate_categories",
            Self::Pricing => "estimate_pricing",
            Self::WorkshopRates => "estimate_workshop_rates",
            Self::Totals => "estimate_totals",
            Self::Summary => "estimate_summary",
            Self::SandingFinishing => "estimate_treatment",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Categories => tr!("estimate_stage.breakdown"),
            Self::Pricing => tr!("estimate_pricing.pricing"),
            Self::WorkshopRates => tr!("estimate_stage.workshop_rates"),
            Self::Totals => tr!("estimate_pricing.totals"),
            Self::Summary => tr!("cutting_view.summary"),
            Self::SandingFinishing => tr!("estimate_stage.sanding_and_finishing"),
        }
    }

    fn default_open(self) -> bool {
        true
    }

    fn default_side(self) -> InspectorSide {
        match self {
            Self::Categories => InspectorSide::Left,
            _ => InspectorSide::Right,
        }
    }

    fn scroll_key(side: InspectorSide) -> &'static str {
        match side {
            InspectorSide::Left => "estimate/left",
            InspectorSide::Right => "estimate/right",
        }
    }

    fn flush_body(self) -> bool {
        self == Self::Categories
    }
}

/// Draws the Estimate sections for one frame and collects the exports they ask for.
struct Sections<'a> {
    app: &'a mut BenchUpApp,
    breakdown: &'a Breakdown,
    quote: &'a Quote,
    estimates_pdf: bool,
    client_quote: bool,
}

impl SectionContents<EstimateSection> for Sections<'_> {
    fn section_contents(&mut self, ui: &mut egui::Ui, section: EstimateSection, _fill_pane: bool) {
        let breakdown = self.breakdown;
        match section {
            EstimateSection::Categories => self.app.estimate_categories(ui, breakdown),
            EstimateSection::Pricing => self.app.estimate_pricing_controls(ui),
            EstimateSection::WorkshopRates => self.app.estimate_workshop_rates(ui),
            EstimateSection::Totals => {
                let duration = &breakdown.time.duration;
                cutting_view::value_table(ui, "estimate_totals", &self.app.quote_lines(breakdown, self.quote));
                if self.app.estimate.pricing.hourly_rate <= 0. && duration.work > 0. {
                    ui.text_weak(tr!("estimate_pricing.no_rate"));
                }
                // The exports follow the totals they report, wherever the section is docked.
                ui.add_space(8.);
                let (estimates_pdf, client_quote) = self.export_buttons(ui);
                self.estimates_pdf |= estimates_pdf;
                self.client_quote |= client_quote;
            }
            EstimateSection::Summary => self.app.estimate_time_summary(ui, breakdown),
            EstimateSection::SandingFinishing => {
                // The sanding and finishing of the selected parts; without a selection, a hint.
                if !self.app.surface_treatment_info(ui, time_estimates::TreatmentKeys::Estimate) {
                    ui.text_weak(tr!("estimate_stage.treatment_hint"));
                }
            }
        }
    }
}

impl Sections<'_> {
    /// The PDF exports, the primary client quote last, as in modal footers.
    fn export_buttons(&self, ui: &mut egui::Ui) -> (bool, bool) {
        let enabled = !self.app.project.blocked();
        ui.with_layout(egui::Layout::top_down_justified(egui::Align::Center), |ui| {
            let estimates_pdf = ui
                .add_enabled(enabled, egui::Button::new(tr!("app.generate_time_cost_estimates")))
                .on_hover_text(tr!("app.export_time_and_cost_estimates_as_pdf"))
                .clicked();
            let client_quote = primary_button(ui, tr!("client_quote.generate"), enabled)
                .on_hover_text(tr!("client_quote.generate_hint"))
                .clicked();
            (estimates_pdf, client_quote)
        })
        .inner
    }
}

fn is_sanding(task: Task) -> bool {
    matches!(task, Task::Sanding(_) | Task::Varnish { sanding_grit: Some(_), .. })
}

/// The share of each category, in the order of `Category::ALL`.
pub(super) fn shares(breakdown: &Breakdown) -> [Share; 6] {
    let (mut sanding, mut finishing) = (0., 0.);
    for (task, duration, _) in &breakdown.time.finishing {
        if is_sanding(*task) {
            sanding += duration.work;
        } else {
            finishing += duration.work;
        }
    }
    [
        Share { minutes: 0., supplies: breakdown.wood_total() },
        Share { minutes: breakdown.time.cutting_work, supplies: 0. },
        Share { minutes: breakdown.time.joinery_work, supplies: 0. },
        Share { minutes: breakdown.time.router_work, supplies: 0. },
        Share { minutes: sanding, supplies: 0. },
        Share { minutes: finishing, supplies: breakdown.finish_total() },
    ]
}

/// Every part a row of the breakdown can select.
fn breakdown_objects(breakdown: &Breakdown) -> impl Iterator<Item = u64> + '_ {
    breakdown
        .wood
        .iter()
        .flat_map(|wood| &wood.objects)
        .chain(breakdown.time.cutting.iter().flat_map(|row| &row.objects))
        .chain(breakdown.time.joinery.iter().flat_map(|row| &row.objects))
        .chain(breakdown.task_objects.values().flatten())
        .copied()
}

/// Runtime state of the open stage, reset when it closes.
#[derive(Default)]
pub(crate) struct State {
    /// The selection the estimate covered before a click in the stage changed it.
    scope: Option<BTreeSet<u64>>,
    /// The category last clicked in the breakdown.
    active: Option<Category>,
    /// A category the centre still has to scroll to.
    scroll_to: Option<Category>,
}

/// Choices of the Estimate stage that are remembered across projects.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Preferences {
    /// Estimate the parts selected when the stage opened, when there are any,
    /// instead of every visible part.
    pub selection: bool,
    /// The hourly rate, markup, tax and rounding that turn the estimate into a price.
    pub pricing: Pricing,
}

impl Default for Preferences {
    fn default() -> Self {
        Self { selection: true, pricing: Pricing::default() }
    }
}

/// Rows that select their parts when clicked. Rows of selected parts are highlighted,
/// and the row under the pointer is filled, as in the cut table.
struct RowPicker<'a> {
    highlighted: &'a BTreeSet<u64>,
    hover_id: egui::Id,
    hovered_before: Option<egui::Id>,
    hovered_now: Option<egui::Id>,
    pick: Option<Pick>,
}

impl<'a> RowPicker<'a> {
    fn new(ui: &egui::Ui, highlighted: &'a BTreeSet<u64>) -> Self {
        let hover_id = ui.make_persistent_id("estimate_row_hover");
        let hovered_before = ui.data(|data| data.get_temp(hover_id));
        Self { highlighted, hover_id, hovered_before, hovered_now: None, pick: None }
    }

    /// A table row for `objects`. Clicks on the cells before `editable` select them;
    /// that column and the ones after it keep their own controls.
    fn row<const N: usize, K: std::hash::Hash + std::fmt::Debug + Copy>(
        &mut self,
        ui: &mut egui::Ui,
        table: &mut InspectorTable<N>,
        key: K,
        objects: &BTreeSet<u64>,
        editable: Option<usize>,
        mut contents: impl FnMut(usize, &mut egui::Ui),
    ) {
        let colors = Palette::for_ui(ui);
        let id = ui.make_persistent_id(("estimate_row", key));
        let fill = if !objects.is_disjoint(self.highlighted) {
            Some(colors.selected)
        } else {
            (!objects.is_empty() && self.hovered_before == Some(id)).then_some(colors.hovered)
        };
        let mut edit_left = None;
        let rect = table.row_filled(ui, key, fill, |column, cell| {
            if Some(column) == editable {
                edit_left = Some(cell.max_rect().left());
            }
            contents(column, cell);
        });
        if objects.is_empty() {
            return;
        }
        let target = edit_left.map_or(rect, |left| {
            Rect::from_min_max(rect.min, egui::pos2(left - 4., rect.max.y))
        });
        // Registered after the cells so the row takes the click.
        let response = ui.interact(target, id.with("pick"), Sense::click());
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            self.hovered_now = Some(id);
        }
        if response.clicked() {
            self.pick = Some(Pick {
                objects: objects.iter().copied().collect(),
                additive: ui.input(|input| input.modifiers.shift || input.modifiers.command),
            });
        }
    }

    fn finish(self, ui: &egui::Ui) -> Option<Pick> {
        if self.hovered_now != self.hovered_before {
            ui.data_mut(|data| match self.hovered_now {
                Some(id) => {
                    data.insert_temp(self.hover_id, id);
                }
                None => data.remove::<egui::Id>(self.hover_id),
            });
            ui.ctx().request_repaint();
        }
        self.pick
    }
}

/// A right-aligned number in a table cell.
fn number(cell: &mut egui::Ui, value: impl Into<egui::WidgetText>) {
    cell.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
        ui.add(crate::natural_text::Label::new(value).truncate());
    });
}

/// Minutes, or a dash when there are none.
fn minutes_text(minutes: f64) -> String {
    if minutes > 0. { format_minutes(minutes) } else { "—".into() }
}

fn swatch(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(10., 10.), Sense::hover());
    ui.painter().rect_filled(rect, 3., color);
}

const RIGHT: [egui::Align; 2] = [egui::Align::Min, egui::Align::Max];

fn aligned<const N: usize>(numbers_from: usize) -> [egui::Align; N] {
    std::array::from_fn(|column| RIGHT[usize::from(column >= numbers_from)])
}

impl BenchUpApp {
    /// The parts the estimate covers; empty means every visible part. In the Estimate
    /// stage that is the selection it opened with, unless it covers the whole project.
    pub(super) fn estimate_parts(&self) -> BTreeSet<u64> {
        if self.main_section != MainSection::Estimate {
            return self.selected.clone();
        }
        if !self.estimate.selection {
            return BTreeSet::new();
        }
        self.project.estimate.scope.clone().unwrap_or_else(|| self.selected.clone())
    }

    pub(super) fn estimate_stage(&mut self, ui: &mut egui::Ui) {
        self.viewport = Rect::NOTHING;
        let ctx = ui.ctx().clone();
        let scope = self.estimate_parts();
        let breakdown = self.estimate_breakdown(&scope);
        let quote = self.estimate_quote(&breakdown);
        let highlighted = self.selected_parts(breakdown_objects(&breakdown));
        let mut selection = self.estimate.selection;

        // The sidebars borrow the app while they draw the sections.
        let mut sidebar = std::mem::take(&mut self.estimate_sidebar);
        let mut widths = [self.left_inspector_width, self.inspector_width];
        let mut sections = Sections {
            app: self,
            breakdown: &breakdown,
            quote: &quote,
            estimates_pdf: false,
            client_quote: false,
        };
        sidebar.show_stage_sidebars(ui, &mut widths, CENTRE_MIN_WIDTH, &mut sections);
        let Sections { estimates_pdf, client_quote, .. } = sections;
        self.estimate_sidebar = sidebar;
        [self.left_inspector_width, self.inspector_width] = widths;

        let colors = Palette::for_ui(ui);
        let background = if ui.visuals().dark_mode { colors.canvas } else { colors.surface };
        let pick = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(background))
            .show(ui, |ui| self.estimate_centre(ui, &breakdown, &quote, &scope, &highlighted, &mut selection))
            .inner;
        if estimates_pdf {
            self.export_time_estimates(&ctx);
        }
        if client_quote {
            self.export_client_quote(&ctx);
        }
        if selection != self.estimate.selection {
            self.estimate.selection = selection;
            // A new scope choice starts from the current selection.
            self.project.estimate.scope = None;
        }
        if let Some(pick) = pick {
            self.select_parts(pick, &ctx, |app| &mut app.project.estimate.scope);
        }
    }

    /// The price of the estimate with the remembered pricing.
    pub(super) fn estimate_quote(&self, breakdown: &Breakdown) -> Quote {
        self.estimate.pricing.quote(breakdown.time.duration.work, breakdown.materials_total())
    }

    /// Labour at the hourly rate, without tax.
    fn labour_cost(&self, minutes: f64) -> f64 {
        minutes / 60. * self.estimate.pricing.hourly_rate
    }

    /// A materials amount: a dash when nothing in it has a price, otherwise the amount,
    /// marked as partial when `marker` is set and some prices are missing.
    fn materials_text(&self, breakdown: &Breakdown, amount: f64, marker: bool) -> String {
        if breakdown.partial() && amount <= 0. {
            return "—".to_owned();
        }
        let mut text = self.price(amount);
        if marker && breakdown.partial() {
            text.push_str(tr!("time_estimates.partial"));
        }
        text
    }

    /// What a category costs, or a dash when it has no work and no amount.
    fn category_amount(&self, breakdown: &Breakdown, category: Category, share: Share) -> String {
        if share.minutes <= 0. && share.supplies <= 0. && !(category == Category::Materials && breakdown.sheets() > 0) {
            return "—".to_owned();
        }
        if category == Category::Materials {
            return self.materials_text(breakdown, share.supplies, false);
        }
        self.price(self.labour_cost(share.minutes) + share.supplies)
    }

    /// The stock to buy, such as "3 sheets · no price".
    fn stock_detail(&self, breakdown: &Breakdown) -> String {
        let sheets = tr!("cutting_view.sheet_count", count = breakdown.sheets());
        let unpriced = breakdown.wood.iter().filter(|wood| wood.price.is_none()).count();
        if unpriced == 0 || breakdown.wood.is_empty() {
            sheets
        } else if unpriced == breakdown.wood.len() {
            tr!("estimate_stage.stock_no_price", sheets = sheets.as_str())
        } else {
            tr!("estimate_stage.stock_partly_priced", sheets = sheets.as_str())
        }
    }

    /// The header of a cost column, naming the currency like the material tables.
    fn cost_header(&self) -> String {
        tr!("estimate_pricing.cost_in", currency = currency::code(&self.general_settings.stock.currency))
    }

    /// An amount in a table, whose header names the currency.
    fn money(&self, amount: f64) -> String {
        currency::format_value(&self.general_settings.stock.currency, amount)
    }

    /// An amount with its currency, such as "EUR 75.00", as in the price inputs.
    fn price(&self, amount: f64) -> String {
        let currency = &self.general_settings.stock.currency;
        format!("{} {}", currency::code(currency), currency::format_value(currency, amount))
    }

    /// Hands-on time and what it costs, such as "2 h 30 min · EUR 75.00".
    fn time_and_cost(&self, minutes: f64, amount: f64) -> String {
        tr!("estimate_pricing.time_and_amount", time = format_minutes(minutes), amount = self.price(amount))
    }

    /// The categories with their time and cost; a click scrolls the centre to one.
    fn estimate_categories(&mut self, ui: &mut egui::Ui, breakdown: &Breakdown) {
        let colors = Palette::for_ui(ui);
        let shares = shares(breakdown);
        ui.spacing_mut().item_spacing.y = 2.;
        for (category, share) in Category::ALL.into_iter().zip(shares) {
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), CATEGORY_ROW_HEIGHT),
                Sense::hover(),
            );
            let active = self.project.estimate.active == Some(category);
            let hovered = ui.rect_contains_pointer(rect);
            if active || hovered {
                let fill = if active { colors.selected } else { colors.hovered };
                ui.painter().rect_filled(rect, 6., fill);
            }
            let amount = self.category_amount(breakdown, category, share);
            let detail = match (share.minutes > 0., share.supplies > 0.) {
                _ if category == Category::Materials => self.stock_detail(breakdown),
                (true, true) => tr!(
                    "estimate_stage.time_and_materials",
                    time = format_minutes(share.minutes),
                    amount = self.price(share.supplies)
                ),
                (true, false) => format_minutes(share.minutes),
                (false, _) => tr!("estimate_stage.no_hands_on_work").to_owned(),
            };
            let inner = rect.shrink2(egui::vec2(10., 0.));
            // The dot is centred on the two-line block of title and time.
            let dot = Rect::from_center_size(egui::pos2(inner.left() + 5., inner.center().y), egui::vec2(10., 10.));
            ui.painter().rect_filled(dot, 3., category.color());
            let mut row = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(Rect::from_min_max(egui::pos2(dot.right() + 8., inner.top()), inner.max))
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            row.text_strong(amount);
            row.with_layout(egui::Layout::top_down(egui::Align::Min).with_main_align(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                ui.add(crate::natural_text::Label::new(category.label()).truncate());
                ui.add(
                    crate::natural_text::Label::new(RichText::new(detail).small().color(colors.muted))
                        .truncate(),
                );
            });
            // Registered after the texts so the whole row takes the click.
            let response = ui.interact(rect, ui.make_persistent_id(("estimate_category", category as u8)), Sense::click());
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if response.clicked() {
                self.project.estimate.active = Some(category);
                self.project.estimate.scroll_to = Some(category);
            }
        }
    }

    /// The hands-on and waiting times, the materials, the glue, and what the estimate
    /// leaves out.
    fn estimate_time_summary(&self, ui: &mut egui::Ui, breakdown: &Breakdown) {
        let duration = &breakdown.time.duration;
        let materials = self.materials_text(breakdown, breakdown.materials_total(), true);
        cutting_view::value_table(
            ui,
            "estimate_summary",
            &[
                (tr!("time_estimates.hands_on_work").to_owned(), format_minutes(duration.work)),
                (tr!("time_estimates.drying_waiting").to_owned(), format_minutes(duration.wait)),
                (
                    tr!("time_estimates.sequential_total").to_owned(),
                    format_minutes(duration.work + duration.wait),
                ),
                (tr!("estimate_stage.materials_and_supplies").to_owned(), materials),
                (
                    tr!("wood_glue.estimate_label").to_owned(),
                    time_estimates::glue_area_value(breakdown.glue_area),
                ),
            ],
        );
        self.estimate_issues(ui, breakdown);
    }

    pub(super) fn export_client_quote(&mut self, ctx: &egui::Context) {
        self.queue_pdf_export(ctx, pdf_export::Kind::Quote);
    }

    /// The client quote of the estimate: priced materials, labour by kind of work, and
    /// each step to the total. Hands-on times and the hourly rate stay out of it.
    pub(super) fn client_quote(&mut self) -> ClientQuote {
        let scope = self.estimate_parts();
        let breakdown = self.estimate_breakdown(&scope);
        let quote = self.estimate_quote(&breakdown);
        let pricing = &self.estimate.pricing;
        let amount = |value: Option<f64>| {
            value.map_or_else(|| tr!("time_estimates.unavailable").to_owned(), |value| self.money(value))
        };
        let materials = breakdown
            .wood
            .iter()
            .map(|wood| [wood.name.clone(), tr!("cutting_view.sheet_count", count = wood.quantity), amount(wood.amount())])
            .chain(breakdown.finishes.iter().map(|finish| {
                [
                    finish.name.clone(),
                    finish
                        .containers
                        .map(|count| tr!("time_estimates.containers", count = count))
                        .unwrap_or_else(|| tr!("time_estimates.unknown").into()),
                    amount(finish.amount),
                ]
            }))
            .collect();
        let labour = if quote.labour > 0. {
            Category::ALL
                .into_iter()
                .zip(shares(&breakdown))
                .filter(|(_, share)| share.minutes > 0.)
                .map(|(category, share)| [category.label().to_owned(), self.money(self.labour_cost(share.minutes))])
                .collect()
        } else {
            Vec::new()
        };
        let mut totals = vec![
            [tr!("estimate_stage.materials_and_supplies").to_owned(), self.money(quote.materials)],
            [tr!("estimate_pricing.labour").to_owned(), self.money(quote.labour)],
            [tr!("estimate_pricing.cost").to_owned(), self.money(quote.cost)],
        ];
        if pricing.markup_percent > 0. {
            totals.push([
                tr!("estimate_pricing.markup_line", percent = estimate_pricing::percent(pricing.markup_percent)),
                self.money(quote.markup),
            ]);
        }
        totals.push([tr!("estimate_pricing.price_before_tax").to_owned(), self.money(quote.price)]);
        for tax in &quote.taxes {
            totals.push([
                tr!("estimate_pricing.tax_line", name = tax.label.as_str(), percent = estimate_pricing::percent(tax.rate_percent)),
                self.money(tax.amount),
            ]);
        }
        if quote.rounding != 0. {
            totals.push([tr!("estimate_pricing.rounding").to_owned(), self.money(quote.rounding)]);
        }
        totals.push([tr!("estimate_pdf.total").to_owned(), self.money(quote.total)]);
        let code = currency::code(&self.general_settings.stock.currency);
        let mut notes = vec![tr!("client_quote.amounts_in", currency = code)];
        if breakdown.partial() {
            notes.push(tr!("client_quote.partial").to_owned());
        }
        ClientQuote { name: self.doc.name.clone(), currency: code.into(), materials, labour, totals, notes }
    }

    /// Each step from cost to total, one line each. Tax and rounding lines appear only
    /// when they apply.
    fn quote_lines(&self, breakdown: &Breakdown, quote: &Quote) -> Vec<(String, String)> {
        let pricing = &self.estimate.pricing;
        let mut lines = vec![
            // The time is in the labour card and the summary; the amount alone fits one line.
            (tr!("estimate_pricing.labour").to_owned(), self.price(quote.labour)),
            (
                tr!("estimate_stage.materials_and_supplies").to_owned(),
                self.materials_text(breakdown, quote.materials, true),
            ),
            (tr!("estimate_pricing.cost").to_owned(), self.price(quote.cost)),
            (
                tr!("estimate_pricing.markup_line", percent = estimate_pricing::percent(pricing.markup_percent)),
                self.price(quote.markup),
            ),
            (tr!("estimate_pricing.price_before_tax").to_owned(), self.price(quote.price)),
        ];
        for tax in &quote.taxes {
            lines.push((
                tr!("estimate_pricing.tax_line", name = tax.label.as_str(), percent = estimate_pricing::percent(tax.rate_percent)),
                self.price(tax.amount),
            ));
        }
        if pricing.rounding != Rounding::None {
            lines.push((tr!("estimate_pricing.rounding").to_owned(), self.price(quote.rounding)));
        }
        lines.push((tr!("cutting_view.total").to_owned(), self.price(quote.total)));
        lines
    }

    /// The cutting and router allowances, in minutes.
    fn estimate_workshop_rates(&mut self, ui: &mut egui::Ui) {
        let fields = [
            ("estimate_cutting_setup", tr!("estimate_stage.cutting_setup"), &mut self.cutting_rates.setup_minutes),
            ("estimate_cutting_rate", tr!("estimate_stage.minutes_per_cut"), &mut self.cutting_rates.minutes_per_cut),
            ("estimate_router_setup", tr!("time_estimates.router_setup"), &mut self.router_rates.setup_minutes),
            ("estimate_router_rate", tr!("time_estimates.router_rate"), &mut self.router_rates.minutes_per_meter),
        ];
        for (id, label, minutes) in fields {
            crate::inspector_table::inspector_field(ui, id, label, |ui| {
                ui.add_sized(
                    [ui.available_width(), ui.spacing().interact_size.y],
                    egui::DragValue::new(minutes).range(0. ..=f64::MAX).speed(0.1),
                )
            });
        }
    }

    /// The hourly rate, markup, tax, rounding and currency.
    fn estimate_pricing_controls(&mut self, ui: &mut egui::Ui) {
        use crate::inspector_table::inspector_field;
        let currency = self.general_settings.stock.currency.clone();
        let fill = |ui: &egui::Ui| [ui.available_width(), ui.spacing().interact_size.y];
        let pricing = &mut self.estimate.pricing;
        inspector_field(ui, "estimate_hourly_rate", tr!("estimate_pricing.hourly_rate"), |ui| {
            ui.add_sized(
                fill(ui),
                currency::price_input(&currency, &mut pricing.hourly_rate).suffix(tr!("estimate_pricing.per_hour")),
            )
        });
        inspector_field(ui, "estimate_markup", tr!("estimate_pricing.markup"), |ui| {
            ui.add_sized(
                fill(ui),
                percent_input(&mut pricing.markup_percent, 1e4),
            )
            .on_hover_text(tr!("estimate_pricing.markup_hint"))
        });
        let tax = pricing.taxes.first().cloned().unwrap_or_default();
        let (mut name, mut rate) = (tax.name, tax.rate_percent);
        let named = inspector_field(ui, "estimate_tax_name", tr!("estimate_pricing.tax_name"), |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut name)
                    .desired_width(ui.available_width())
                    .hint_text(tr!("estimate_pricing.tax")),
            )
            .on_hover_text(tr!("estimate_pricing.tax_name_hint"))
        })
        .changed();
        let rated = inspector_field(ui, "estimate_tax_rate", tr!("estimate_pricing.tax_rate"), |ui| {
            ui.add_sized(fill(ui), percent_input(&mut rate, 100.))
                .on_hover_text(tr!("estimate_pricing.tax_rate_hint"))
        })
        .changed();
        if named || rated {
            let tax = pricing.tax_mut();
            tax.name = name;
            tax.rate_percent = rate;
        }
        inspector_field(ui, "estimate_rounding", tr!("estimate_pricing.round_total"), |ui| {
            egui::ComboBox::from_id_salt("estimate_rounding")
                .width(ui.available_width())
                .selected_text(pricing.rounding.label())
                .show_ui(ui, |ui| {
                    for rounding in std::iter::once(Rounding::None).chain(Rounding::STEPS.map(Rounding::To)) {
                        ui.selectable_value(&mut pricing.rounding, rounding, rounding.label());
                    }
                })
                .response
                .on_hover_text(tr!("estimate_pricing.round_hint"))
        });
        let stock = &mut self.general_settings.stock;
        inspector_field(ui, "estimate_currency", tr!("stock_settings.currency"), |ui| {
            // Fill the cell like the other inputs.
            let width = ui.available_width();
            currency::selector(ui, "estimate_currency", width, &mut stock.currency, &mut stock.currency_filter)
                .on_hover_text(tr!("stock_settings.used_for_all_prices_and_cost_estimates_in"))
        });
        ui.text_weak(tr!("estimate_pricing.entered_without_tax"));
    }

    /// Why the material total leaves something out.
    fn estimate_issues(&self, ui: &mut egui::Ui, breakdown: &Breakdown) {
        if !breakdown.partial() || breakdown.is_empty() {
            return;
        }
        let colors = Palette::for_ui(ui);
        ui.text_label(RichText::new(tr!("time_estimates.estimate_incomplete")).strong().color(colors.accent));
        let unpriced: usize = breakdown
            .wood
            .iter()
            .filter(|wood| wood.price.is_none())
            .map(|wood| wood.quantity)
            .sum();
        if unpriced > 0 {
            ui.text_weak(tr!("time_estimates.stock_pieces_without_price", count = unpriced));
        }
        if breakdown.wood.iter().any(|wood| wood.excluded > 0) {
            ui.text_weak(tr!("time_estimates.some_cuts_need_larger_stock_their_cost_is"));
        }
        if breakdown.skipped > 0 {
            ui.text_weak(tr!("time_estimates.assigned_items_omitted", count = breakdown.skipped));
        }
        if let Some(issue) = breakdown.finishes.iter().find_map(|cost| cost.issue) {
            ui.text_weak(issue);
        }
        if breakdown.stock_issue.is_some() {
            ui.text_weak(tr!("time_estimates.no_stock_estimate_yet"));
        }
    }

    /// The breakdown: summary figures, time by category and a table per category.
    fn estimate_centre(
        &mut self,
        ui: &mut egui::Ui,
        breakdown: &Breakdown,
        quote: &Quote,
        scope: &BTreeSet<u64>,
        highlighted: &BTreeSet<u64>,
        selection: &mut bool,
    ) -> Option<Pick> {
        let area = sidebar::restored_scroll_area(
            ui,
            CENTRE_SCROLL,
            egui::ScrollArea::vertical()
                .id_salt(CENTRE_SCROLL)
                .auto_shrink([false, false]),
        );
        let mut pick = None;
        let output = area.show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 20)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = egui::vec2(8., 8.);
                ui.horizontal(|ui| {
                    ui.text_heading(tr!("time_estimates.estimate"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let can_select = !self.project.estimate.scope.as_ref().unwrap_or(&self.selected).is_empty()
                            || !self.selected.is_empty();
                        scope_control(ui, selection, can_select);
                    });
                });
                ui.text_weak(tr!("estimate_stage.lead"));
                ui.add_space(4.);
                if breakdown.is_empty() {
                    // One message instead of an empty table in every category.
                    ui.text_weak(tr!("estimate_stage.empty"));
                    return;
                }
                self.estimate_figures(ui, breakdown, quote);
                ui.add_space(4.);
                time_by_category(ui, breakdown);
                let mut picker = RowPicker::new(ui, highlighted);
                for category in Category::ALL {
                    ui.add_space(12.);
                    self.estimate_category_header(ui, breakdown, category);
                    match category {
                        Category::Materials => self.estimate_materials(ui, breakdown, &mut picker),
                        Category::Cutting => self.estimate_cutting(ui, breakdown, &mut picker),
                        Category::Joinery => self.estimate_joinery(ui, breakdown, &mut picker),
                        Category::Router => self.estimate_router(ui, breakdown),
                        Category::Sanding | Category::Finishing => {
                            self.estimate_treatment(ui, breakdown, category, scope, &mut picker)
                        }
                    }
                }
                pick = picker.finish(ui);
            });
        });
        sidebar::remember_scroll(ui.ctx(), CENTRE_SCROLL, output.state.clamped_offset());
        pick
    }

    /// The headline figures of the estimate, side by side.
    fn estimate_figures(&self, ui: &mut egui::Ui, breakdown: &Breakdown, quote: &Quote) {
        let duration = &breakdown.time.duration;
        // The figure stays alone on its line; missing prices are noted below it.
        let materials = self.materials_text(breakdown, quote.materials, false);
        let materials_detail = if breakdown.partial() && quote.materials <= 0. {
            tr!("estimate_stage.no_prices").to_owned()
        } else if breakdown.partial() {
            tr!("estimate_stage.partial_prices").to_owned()
        } else {
            tr!("estimate_pricing.drying", time = format_minutes(duration.wait))
        };
        let tax = if quote.taxes.is_empty() {
            tr!("estimate_pricing.without_tax").to_owned()
        } else {
            quote.taxes
                .iter()
                .map(|tax| tr!("estimate_pricing.tax_amount", name = tax.label.as_str(), amount = self.price(tax.amount)))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut cards = vec![
            (tr!("estimate_pricing.labour"), self.price(quote.labour), format_minutes(duration.work)),
            (tr!("estimate_stage.materials_and_supplies"), materials, materials_detail),
        ];
        // Without tax the price before tax is the total, so only one card shows it.
        if !quote.taxes.is_empty() {
            cards.push((
                tr!("estimate_pricing.price_before_tax"),
                self.price(quote.price),
                tr!("estimate_pricing.cost_amount", amount = self.price(quote.cost)),
            ));
        }
        let total_detail = if quote.taxes.is_empty() {
            tr!("estimate_pricing.cost_amount", amount = self.price(quote.cost))
        } else {
            tax
        };
        cards.push((tr!("cutting_view.total"), self.price(quote.total), total_detail));
        figures(ui, &cards);
    }

    fn estimate_category_header(&mut self, ui: &mut egui::Ui, breakdown: &Breakdown, category: Category) {
        let share = shares(breakdown)[category as usize];
        let cost = self.labour_cost(share.minutes) + share.supplies;
        let total = if category != Category::Materials && share.minutes > 0. {
            self.time_and_cost(share.minutes, cost)
        } else {
            self.category_amount(breakdown, category, share)
        };
        let header = ui
            .horizontal(|ui| {
                swatch(ui, category.color());
                ui.text_strong(RichText::new(category.label()).size(16.));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.text_strong(total);
                });
            })
            .response;
        if self.project.estimate.scroll_to == Some(category) {
            ui.scroll_to_rect(header.rect, Some(egui::Align::TOP));
            self.project.estimate.scroll_to = None;
        }
    }

    fn estimate_materials(&self, ui: &mut egui::Ui, breakdown: &Breakdown, picker: &mut RowPicker) {
        let colors = Palette::for_ui(ui);
        let currency = &self.general_settings.stock.currency;
        let code = currency::code(currency);
        if !breakdown.wood.is_empty() {
            let mut table = material_table(ui);
            let unit_price = tr!("time_estimates.unit_price", currency = code);
            let amount = tr!("time_estimates.amount", currency = code);
            table.header_aligned(
                ui,
                [tr!("time_estimates.wood_stock"), tr!("time_estimates.quantity"), &unit_price, &amount],
                aligned(1),
            );
            for (index, wood) in breakdown.wood.iter().enumerate() {
                picker.row(ui, &mut table, ("estimate_wood", index), &wood.objects, None, |column, cell| {
                    let money = |value: Option<f64>| {
                        value.map_or_else(|| "—".to_owned(), |value| currency::format_value(currency, value))
                    };
                    match column {
                        0 => {
                            cell.text_label(wood.name.as_str());
                            if wood.price.is_none() {
                                cell.text_label(
                                    RichText::new(tr!("time_estimates.price_unavailable")).small().color(colors.accent),
                                );
                            }
                            if wood.excluded > 0 {
                                cell.text_label(
                                    RichText::new(tr!("time_estimates.cuts_excluded_label", count = wood.excluded))
                                        .small()
                                        .color(colors.accent),
                                );
                            }
                        }
                        1 => number(cell, tr!("cutting_view.sheet_count", count = wood.quantity)),
                        2 => number(cell, money(wood.price)),
                        _ => number(cell, RichText::new(money(wood.amount())).strong()),
                    }
                });
            }
        } else if let Some(issue) = &breakdown.stock_issue {
            ui.text_label(tr!("time_estimates.no_stock_estimate_yet"));
            ui.text_weak(issue.as_str());
        }
        let layout = self.project.cutting_plan_layout;
        ui.text_weak(tr!(
            "time_estimates.kerf_rotation",
            time_estimates::kerf_text(layout.kerf_mm),
            if layout.allow_rotation { tr!("time_estimates.rotation_on") } else { tr!("time_estimates.rotation_off") }
        ))
        .on_hover_text(tr!("time_estimates.uses_each_part_s_full_bounding_box_with"));
    }

    fn estimate_joinery(&mut self, ui: &mut egui::Ui, breakdown: &Breakdown, picker: &mut RowPicker) {
        ui.text_weak(tr!("time_estimates.counts_all_configured_wood_joints_regardless_of_selection"));
        if !breakdown.time.has_joints() {
            ui.text_weak(tr!("estimate_stage.no_joints"));
            return;
        }
        let cost = self.cost_header();
        let mut table = work_table(ui);
        table.header_aligned(
            ui,
            [
                tr!("time_estimates.joint"),
                tr!("time_estimates.count"),
                tr!("time_estimates.min_joint"),
                tr!("time_estimates.hands_on"),
                &cost,
            ],
            aligned(1),
        );
        for row in breakdown.time.joinery.iter().filter(|row| row.count > 0) {
            let cost = self.money(self.labour_cost(row.work_minutes()));
            let rates = &mut self.joinery_rates;
            picker.row(ui, &mut table, ("estimate_joint", row.kind as u8), &row.objects, Some(2), |column, cell| {
                match column {
                    0 => {
                        cell.text_label(row.kind.label());
                    }
                    1 => number(cell, row.count.to_string()),
                    2 => {
                        let mut minutes = row.minutes_per_joint;
                        if cell
                            .add_sized(
                                [cell.available_width(), cell.spacing().interact_size.y],
                                egui::DragValue::new(&mut minutes).speed(0.5).range(0.0..=f64::MAX),
                            )
                            .on_hover_text(tr!(
                                "time_estimates.default_allowance_is_minutes_per_joint",
                                time_estimates::JoineryRates::default_minutes(row.kind)
                            ))
                            .changed()
                        {
                            rates.set_minutes(row.kind, minutes);
                            cell.ctx().request_repaint();
                        }
                    }
                    3 => number(cell, format_minutes(row.work_minutes())),
                    _ => number(cell, cost.as_str()),
                }
            });
        }
        ui.text_weak(tr!("time_estimates.allowances_cover_layout_cutting_and_fitting_both_parts"));
    }

    fn estimate_router(&mut self, ui: &mut egui::Ui, breakdown: &Breakdown) {
        ui.text_weak(tr!("time_estimates.router_scope"));
        let rows = &breakdown.time.router;
        if rows.is_empty() {
            ui.text_weak(tr!("time_estimates.router_empty"));
            return;
        }
        let cost = self.cost_header();
        let mut table = work_table(ui);
        table.header_aligned(
            ui,
            [
                tr!("router.profile"),
                tr!("time_estimates.count"),
                tr!("app.length"),
                tr!("time_estimates.hands_on"),
                &cost,
            ],
            aligned(1),
        );
        for row in rows {
            table.row(ui, ("estimate_router", row.profile as u8), |column, cell| match column {
                0 => {
                    cell.text_label(row.profile.label());
                }
                1 => number(cell, row.count.to_string()),
                2 => number(cell, self.doc.display.units.format_length(row.meters)),
                3 => number(cell, format_minutes(row.work_minutes(&self.router_rates))),
                _ => number(cell, self.money(self.labour_cost(row.work_minutes(&self.router_rates)))),
            });
        }
        ui.text_weak(tr!("estimate_stage.router_allowance"));
    }

    /// Sheets, pieces and cuts of each material, from the Cut list layout.
    fn estimate_cutting(&mut self, ui: &mut egui::Ui, breakdown: &Breakdown, picker: &mut RowPicker) {
        let rows = &breakdown.time.cutting;
        if rows.is_empty() {
            match &breakdown.cutting_issue {
                Some(issue) => ui.text_weak(issue.as_str()),
                None => ui.text_weak(tr!("estimate_stage.no_cutting")),
            };
            return;
        }
        let mut table = InspectorTable::new(
            ui.available_width(),
            [
                Column::flex(1.),
                Column::fixed(COUNT_WIDTH),
                Column::fixed(COUNT_WIDTH),
                Column::fixed(COUNT_WIDTH),
                Column::fixed(VALUE_WIDTH),
                Column::fixed(VALUE_WIDTH),
            ],
        );
        let cost = self.cost_header();
        table.header_aligned(
            ui,
            [
                tr!("cutting_view.material"),
                tr!("cutting_view.sheets"),
                tr!("cutting_view.pieces"),
                tr!("estimate_stage.cuts"),
                tr!("time_estimates.hands_on"),
                &cost,
            ],
            aligned(1),
        );
        for (index, row) in rows.iter().enumerate() {
            let minutes = row.work_minutes(&self.cutting_rates);
            picker.row(ui, &mut table, ("estimate_cutting", index), &row.objects, None, |column, cell| match column {
                0 => {
                    cell.text_label(row.name.as_str());
                }
                1 => number(cell, row.sheets.to_string()),
                2 => number(cell, row.pieces.to_string()),
                3 => number(cell, row.cuts.to_string()),
                4 => number(cell, format_minutes(minutes)),
                _ => number(cell, self.money(self.labour_cost(minutes))),
            });
        }
        ui.text_weak(tr!(
            "estimate_stage.cutting_allowance",
            kerf = time_estimates::kerf_text(self.project.cutting_plan_layout.kerf_mm)
        ));
    }

    /// Sanding passes, or finishing coats and products, of the wood surfaces in scope.
    fn estimate_treatment(
        &self,
        ui: &mut egui::Ui,
        breakdown: &Breakdown,
        category: Category,
        scope: &BTreeSet<u64>,
        picker: &mut RowPicker,
    ) {
        let sanding = category == Category::Sanding;
        if breakdown.area <= 0. {
            ui.text_weak(if scope.is_empty() {
                tr!("time_estimates.no_visible_surfaces_with_assigned_wood_materials")
            } else {
                tr!("time_estimates.select_faces_or_groups_with_assigned_wood_materials")
            });
            return;
        }
        let tasks: Vec<_> = breakdown
            .time
            .finishing
            .iter()
            .enumerate()
            .filter(|(_, (task, _, _))| is_sanding(*task) == sanding)
            .collect();
        if tasks.is_empty() {
            ui.text_weak(if sanding { tr!("estimate_stage.no_sanding") } else { tr!("estimate_stage.no_finishing") });
        } else {
            let cost = self.cost_header();
            let mut table = work_table(ui);
            table.header_aligned(
                ui,
                [
                    tr!("time_estimates.task"),
                    tr!("cutting_view.parts"),
                    tr!("time_estimates.hands_on"),
                    tr!("time_estimates.drying_waiting"),
                    &cost,
                ],
                aligned(1),
            );
            let none = BTreeSet::new();
            for (index, (task, duration, count)) in tasks {
                let objects = breakdown.task_objects.get(task).unwrap_or(&none);
                picker.row(ui, &mut table, ("estimate_task", index), objects, None, |column, cell| match column {
                    0 => {
                        cell.text_label(task.label());
                    }
                    1 => number(cell, count.to_string()),
                    2 => number(cell, minutes_text(duration.work)),
                    3 => number(cell, minutes_text(duration.wait)),
                    _ => number(cell, self.money(self.labour_cost(duration.work))),
                });
            }
        }
        if sanding {
            let surfaces = if scope.is_empty() {
                tr!("time_estimates.visible_wood_surfaces")
            } else {
                tr!("time_estimates.selected_wood_surfaces")
            };
            ui.text_weak(format!("{} · {surfaces}", self.doc.display.units.format_area(breakdown.area)));
            return;
        }
        ui.text_weak(tr!("time_estimates.includes_final_drying_objects_dry_together_between_steps"));
        if !breakdown.finishes.is_empty() {
            let currency = &self.general_settings.stock.currency;
            let code = currency::code(currency);
            let mut table = material_table(ui);
            let unit_price = tr!("time_estimates.unit_price", currency = code);
            let amount = tr!("time_estimates.amount", currency = code);
            table.header_aligned(
                ui,
                [tr!("estimate_stage.finishing_products"), tr!("time_estimates.quantity"), &unit_price, &amount],
                aligned(1),
            );
            time_estimates::finishing_cost_rows(ui, &mut table, &breakdown.finishes, currency);
            ui.text_weak(tr!("time_estimates.finishes_whole_containers_needs_combined_across_objects_and"));
        }
    }
}

/// Work with a count, times and the labour cost.
fn work_table(ui: &egui::Ui) -> InspectorTable<5> {
    InspectorTable::new(
        ui.available_width(),
        [
            Column::flex(1.),
            Column::fixed(COUNT_WIDTH),
            Column::fixed(VALUE_WIDTH),
            Column::fixed(VALUE_WIDTH),
            Column::fixed(VALUE_WIDTH),
        ],
    )
}

/// Items with a quantity, a unit price and an amount.
fn material_table(ui: &egui::Ui) -> InspectorTable<4> {
    InspectorTable::new(
        ui.available_width(),
        [
            Column::flex(1.),
            Column::fixed(VALUE_WIDTH),
            Column::fixed(VALUE_WIDTH),
            Column::fixed(VALUE_WIDTH),
        ],
    )
}

/// The estimate scope as a compact two-way control: the whole project or the
/// selection. The hover text explains what each one covers.
fn scope_control(ui: &mut egui::Ui, selection: &mut bool, can_select: bool) {
    let colors = Palette::for_ui(ui);
    egui::Frame::new()
        .stroke(Stroke::new(1., colors.border))
        .corner_radius(6)
        .inner_margin(2)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            // Laid out right to left, so the selection is added first.
            for (value, label, hover, enabled) in [
                (
                    true,
                    tr!("estimate_stage.scope_selection"),
                    format!("{}\n{}", tr!("projects.selected_parts_assemblies_visible_only"), tr!("estimate_stage.scope_selected")),
                    can_select,
                ),
                (
                    false,
                    tr!("estimate_stage.scope_whole"),
                    format!("{}\n{}", tr!("projects.whole_project_visible_only"), tr!("estimate_stage.scope_all")),
                    true,
                ),
            ] {
                let response = ui
                    .add_enabled(enabled, egui::Button::selectable(*selection == value, label).corner_radius(4))
                    .on_hover_text(hover.as_str())
                    .on_disabled_hover_text(hover.as_str());
                if response.clicked() {
                    *selection = value;
                }
            }
        });
}

/// A percentage input shown like the totals, such as "21 %" or "7.5 %".
fn percent_input(value: &mut f64, max: f64) -> egui::DragValue<'_> {
    egui::DragValue::new(value)
        .range(0. ..=max)
        .speed(0.1)
        .custom_formatter(|value, _| format!("{} %", estimate_pricing::percent(value)))
        .custom_parser(|text| text.trim().trim_end_matches('%').trim().replace(',', ".").parse().ok())
}

/// The narrowest a headline card gets before the cards wrap onto more rows.
const FIGURE_MIN_WIDTH: f32 = 150.;

/// Headline figures in boxes of equal width: a small caption, the large value below
/// it, and a detail line under the value. Four in a row when they fit, otherwise two
/// or one, so that nothing is cut short.
fn figures(ui: &mut egui::Ui, items: &[(&str, String, String)]) {
    let colors = Palette::for_ui(ui);
    let spacing = ui.spacing().item_spacing.x;
    let available = ui.available_width();
    let width_for = |columns: usize| (available - spacing * (columns as f32 - 1.)) / columns as f32;
    let columns = [items.len().max(1), 2, 1]
        .into_iter()
        .find(|&columns| columns == 1 || width_for(columns) >= FIGURE_MIN_WIDTH)
        .unwrap_or(1);
    let width = width_for(columns).max(0.);
    for row in items.chunks(columns) {
        ui.horizontal_top(|ui| {
            for (caption, value, detail) in row {
                egui::Frame::new()
                    .fill(colors.paper)
                    .stroke(Stroke::new(1., colors.border))
                    .corner_radius(8)
                    .inner_margin(12)
                    .show(ui, |ui| {
                        ui.set_width((width - 26.).max(0.));
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.;
                            ui.add(
                                crate::natural_text::Label::new(RichText::new(*caption).small().color(colors.muted))
                                    .wrap(),
                            );
                            ui.add(crate::natural_text::Label::new(RichText::new(value).size(20.).strong()).wrap());
                            ui.add(
                                crate::natural_text::Label::new(RichText::new(detail).small().color(colors.muted))
                                    .wrap(),
                            );
                        });
                    });
            }
        });
    }
}

/// A bar split by the hands-on time of each category, with a legend.
fn time_by_category(ui: &mut egui::Ui, breakdown: &Breakdown) {
    let shares = shares(breakdown);
    let total: f64 = shares.iter().map(|share| share.minutes).sum();
    if total <= 0. {
        return;
    }
    ui.horizontal(|ui| {
        ui.text_strong(tr!("estimate_stage.time_by_stage"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.text_weak(format_minutes(total));
        });
    });
    let (bar, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 10.), Sense::hover());
    let mut left = bar.left();
    for (category, share) in Category::ALL.into_iter().zip(shares) {
        if share.minutes <= 0. {
            continue;
        }
        let width = bar.width() * (share.minutes / total) as f32;
        let segment = Rect::from_min_max(egui::pos2(left, bar.top()), egui::pos2(left + width, bar.bottom()));
        ui.painter().rect_filled(segment, 2., category.color());
        left += width;
    }
    ui.horizontal_wrapped(|ui| {
        for (category, share) in Category::ALL.into_iter().zip(shares) {
            if share.minutes <= 0. {
                continue;
            }
            swatch(ui, category.color());
            ui.text_label(category.label());
            ui.text_strong(format_minutes(share.minutes));
            ui.add_space(8.);
        }
    });
}

#[cfg(test)]
#[path = "estimate_stage_tests.rs"]
mod tests;
