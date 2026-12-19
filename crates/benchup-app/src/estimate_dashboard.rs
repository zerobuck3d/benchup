//! Estimate's central report. Quantities, allowances and drying times come from
//! the same packing and treatment calculations as the inspector and PDF.
use super::*;
use egui::{Align, Color32, Frame, Layout, Margin, Sense, Ui};

#[path = "estimate_quote.rs"]
mod quote;
use quote::quote_preview;
pub(in crate::app) use quote::{QuoteOptions, QuoteRender};

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(in crate::app) struct Pricing {
    hourly: Option<f64>,
    markup: f64,
    vat: f64,
}

pub(super) struct Totals {
    cost: Option<f64>,
    net: Option<f64>,
    gross: Option<f64>,
}

impl Pricing {
    pub(in crate::app) fn sanitize(&mut self) {
        self.hourly = self
            .hourly
            .filter(|v| v.is_finite() && *v >= 0.)
            .map(|v| v.min(1e9));
        for (value, max) in [(&mut self.markup, 10000.), (&mut self.vat, 100.)] {
            *value = if value.is_finite() {
                value.clamp(0., max)
            } else {
                0.
            };
        }
    }

    pub(super) fn totals(self, materials: f64, minutes: f64, partial: bool) -> Totals {
        let labour = if minutes == 0. {
            Some(0.)
        } else {
            self.hourly.map(|rate| rate * minutes / 60.)
        };
        let cost = labour
            .map(|v| v + materials)
            .filter(|v| !partial && v.is_finite());
        let net = cost.map(|v| v * (1. + self.markup / 100.));
        let gross = net.map(|v| v * (1. + self.vat / 100.));
        Totals { cost, net, gross }
    }
}

impl Totals {
    pub(super) fn labels(&self) -> [(&'static str, Option<f64>); 3] {
        [
            (tr!("estimate_page.cost"), self.cost),
            (tr!("estimate_page.net"), self.net),
            (tr!("estimate_page.gross"), self.gross),
        ]
    }
}

pub(super) fn money(code: &str, value: Option<f64>) -> String {
    value
        .map(|v| {
            format!(
                "{} {}",
                currency::code(code),
                currency::format_value(code, v)
            )
        })
        .unwrap_or_else(|| "—".into())
}

#[derive(Clone, Copy)]
struct Paper {
    bg: Color32,
    panel: Color32,
    line: Color32,
    ink: Color32,
    muted: Color32,
    faint: Color32,
}

impl Paper {
    fn new(dark: bool) -> Self {
        let rgb = Color32::from_rgb;
        if dark {
            Self {
                bg: rgb(25, 24, 20),
                panel: rgb(34, 33, 28),
                line: rgb(52, 50, 43),
                ink: rgb(236, 231, 220),
                muted: rgb(170, 164, 151),
                faint: rgb(148, 142, 129),
            }
        } else {
            Self {
                bg: rgb(245, 244, 241),
                panel: Color32::WHITE,
                line: rgb(232, 229, 223),
                ink: rgb(29, 33, 38),
                muted: rgb(111, 116, 123),
                faint: rgb(154, 160, 166),
            }
        }
    }

    fn field(self, ui: &mut Ui, field: egui::DragValue<'_>) -> egui::Response {
        let width = ui.available_width().min(86.);
        Frame::new()
            .fill(self.bg)
            .corner_radius(6)
            .show(ui, |ui| {
                ui.visuals_mut().button_frame = false;
                ui.add_sized([width, 26.], field)
            })
            .inner
    }
    fn card(self, padding: Margin) -> Frame {
        Frame::new()
            .fill(self.panel)
            .stroke(Stroke::new(1., self.line))
            .corner_radius(10)
            .inner_margin(padding)
    }

    fn caption(self, ui: &mut Ui, text: &str) {
        ui.label(
            weighted(ui, text.to_uppercase(), 11., 600.)
                .strong()
                .color(self.faint),
        );
    }
}

const STOCK: Color32 = Color32::from_rgb(207, 167, 113);
const JOINT: Color32 = Color32::from_rgb(196, 106, 74);
const ROUTE: Color32 = Color32::from_rgb(154, 134, 194);
const SAND: Color32 = Color32::from_rgb(214, 179, 92);
const FINISH: Color32 = Color32::from_rgb(111, 156, 120);

struct StockLine {
    name: String,
    dimensions: [u64; 3],
    count: usize,
    price: Option<f64>,
    index: Option<usize>,
    excluded: usize,
}

struct Data {
    time: TimeBreakdown,
    stocks: Vec<StockLine>,
    finishes: Vec<FinishCost>,
    materials: f64,
    partial: bool,
    area: String,
    glue: String,
    issue: Option<String>,
}

impl Data {
    fn frame(app: &mut BenchUpApp, ctx: &egui::Context) -> std::sync::Arc<Self> {
        let id = egui::Id::unique("estimate_stage/frame_data");
        let pass = ctx.cumulative_pass_nr();
        if let Some((_, snapshot)) = ctx
            .data(|m| m.get_temp::<(u64, std::sync::Arc<Self>)>(id))
            .filter(|(n, _)| *n == pass)
        {
            return snapshot;
        }
        let snapshot = std::sync::Arc::new(Self::read(app));
        ctx.data_mut(|m| m.insert_temp(id, (pass, snapshot.clone())));
        snapshot
    }
    fn read(app: &mut BenchUpApp) -> Self {
        let model = &app.doc.model;
        let catalog = &app.general_settings.stock;
        let area = app.estimate_cache.area(model, &app.selected, catalog);
        let areas = &app.estimate_cache.area.as_ref().unwrap().1;
        let time = time_breakdown(
            model,
            areas,
            &app.time_estimates,
            &app.joinery_rates,
            &app.router_rates,
        );
        let finishes = finishing_costs(model, areas, &app.time_estimates, &catalog.finishes);
        let mut materials: f64 = finishes.iter().filter_map(|row| row.amount).sum();
        let mut partial = finishes.iter().any(|row| row.amount.is_none());
        let mut issue = None;
        let mut stocks = Vec::new();
        match app
            .estimate_cache
            .materials(model, &app.selected, app.project.cutting_plan_layout)
        {
            Ok(plan) => {
                if plan.skipped > 0 {
                    partial = true;
                    issue = Some(tr!(
                        "time_estimates.estimate_incomplete_items_omitted",
                        count = plan.skipped
                    ));
                }
                for row in &plan.requirements {
                    let price = catalog.wood_price(row.material_id, &row.material);
                    let index = price.and_then(|_| {
                        catalog
                            .wood
                            .iter()
                            .position(|s| Some(s.id) == row.material_id)
                    });
                    materials += price.unwrap_or_default() * row.quantity as f64;
                    partial |= price.is_none() || row.excluded > 0;
                    stocks.push(StockLine {
                        name: row.material.name.clone(),
                        dimensions: row.material.dimensions,
                        count: row.quantity,
                        price,
                        index,
                        excluded: row.excluded,
                    });
                }
            }
            Err(message) => {
                partial = true;
                issue = Some(message.clone());
            }
        }
        Self {
            time,
            stocks,
            finishes,
            materials,
            partial,
            issue,
            area: app.doc.display.units.format_area(area),
            glue: glue_area_value(app.estimate_cache.glue_area(model, &app.selected)),
        }
    }

    fn stages(&self) -> [(&'static str, Color32, f64); 4] {
        let mut sanding = 0.;
        let mut finishing = 0.;
        for (task, d, _) in &self.time.finishing {
            if matches!(task, Task::Sanding(_)) {
                sanding += d.work;
            } else {
                finishing += d.work;
            }
        }
        [
            (
                tr!("app.main_section.joinery"),
                JOINT,
                self.time.joinery_work,
            ),
            (tr!("router.router"), ROUTE, self.time.router_work),
            (tr!("time_estimates.sanding"), SAND, sanding),
            (tr!("time_estimates.finishing"), FINISH, finishing),
        ]
    }
}

fn weighted(ui: &Ui, text: impl Into<String>, size: f32, weight: f32) -> RichText {
    RichText::new(text)
        .font(crate::theme::sidebar_title_font(ui.style()))
        .size(size)
        .variation(b"wght", weight)
}

fn dot(ui: &mut Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(10., 10.), Sense::hover());
    ui.painter().rect_filled(r, 3., color);
}

fn heading(ui: &mut Ui, paper: Paper, name: &str, color: Color32, total: &str) {
    ui.horizontal_wrapped(|ui| {
        dot(ui, color);
        ui.label(weighted(ui, name, 15., 700.));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(weighted(ui, total, 13., 600.).color(paper.ink));
        });
    });
}

fn kpis(ui: &mut Ui, p: Paper, values: [(&str, String, String); 4]) {
    let n = if ui.available_width() >= 720. {
        4
    } else if ui.available_width() >= 325. {
        2
    } else {
        1
    };
    for chunk in values.chunks(n) {
        ui.columns(n, |cols| {
            for (ui, (label, value, detail)) in cols.iter_mut().zip(chunk) {
                p.card(Margin::symmetric(14, 12)).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 3.;
                    p.caption(ui, label);
                    ui.label(weighted(ui, value, 22., 600.));
                    ui.label(RichText::new(detail).size(11.).color(p.muted));
                });
            }
        });
    }
}

fn stage_panel(ui: &mut Ui, p: Paper, data: &Data, curr: &str) {
    p.card(Margin::symmetric(16, 14)).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.spacing_mut().interact_size.y = 18.;
        ui.spacing_mut().item_spacing.y = 6.;
        ui.horizontal(|ui| {
            p.caption(ui, tr!("estimate_page.stages"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                p.caption(ui, &format_minutes(data.time.duration.work))
            });
        });
        let total = data.time.duration.work;
        let stages = data.stages();
        let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 14.), Sense::hover());
        ui.painter().rect_filled(r, 7., p.bg);
        let mut minutes = 0.;
        for (_, color, value) in stages.iter().filter(|s| s.2 > 0.) {
            let start = minutes;
            minutes += value;
            let rect = Rect::from_x_y_ranges(
                egui::lerp(r.x_range(), (start / total) as f32)
                    ..=egui::lerp(r.x_range(), (minutes / total) as f32),
                r.y_range(),
            );
            let left = if start == 0. { 7 } else { 0 };
            let right = if minutes >= total - 1e-8 { 7 } else { 0 };
            ui.painter().rect_filled(
                rect,
                egui::CornerRadius {
                    nw: left,
                    sw: left,
                    ne: right,
                    se: right,
                },
                *color,
            );
        }
        ui.horizontal_wrapped(|ui| {
            for (name, color, work) in stages.iter().filter(|s| s.2 > 0.) {
                ui.horizontal(|ui| {
                    dot(ui, *color);
                    ui.label(RichText::new(*name).size(12.).color(p.muted));
                    ui.label(RichText::new(format_minutes(*work)).size(12.));
                });
            }
        });
        if total == 0. {
            ui.label(RichText::new(tr!("time_estimates.no_finishing_tasks")).color(p.muted));
        }
        ui.add_space(4.);
        p.caption(ui, tr!("estimate_page.drivers"));
        let driver = |ui: &mut Ui, percent: f64, note: String| {
            ui.horizontal_wrapped(|ui| {
                ui.label(weighted(ui, format!("{percent:.0} %"), 13., 600.).color(
                    if ui.visuals().dark_mode {
                        Color32::from_rgb(255, 132, 115)
                    } else {
                        Color32::from_rgb(198, 57, 43)
                    },
                ));
                ui.label(note);
            });
        };
        let mut ranked = stages;
        ranked.sort_by(|a, b| b.2.total_cmp(&a.2));
        for (stage, _, work) in ranked.iter().filter(|s| s.2 > 0.).take(2) {
            driver(
                ui,
                *work * 100. / total,
                tr!(
                    "estimate_page.share_labour",
                    stage = stage,
                    duration = format_minutes(*work)
                ),
            );
        }
        let priced = data
            .stocks
            .iter()
            .filter_map(|r| Some((&r.name, r.price? * r.count as f64)))
            .chain(
                data.finishes
                    .iter()
                    .filter_map(|r| Some((&r.name, r.amount?))),
            );
        if let Some((item, amount)) = priced
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .filter(|r| r.1 > 0.)
        {
            driver(
                ui,
                amount * 100. / data.materials,
                tr!(
                    "estimate_page.share_material",
                    item = item,
                    amount = money(curr, Some(amount))
                ),
            );
        }
    });
}

fn table<T, const N: usize>(
    ui: &mut Ui,
    p: Paper,
    id: &str,
    columns: [(&str, f32); N],
    rows: &[T],
    mut cell: impl FnMut(usize, &T, &mut Ui),
) {
    ui.push_id(id, |ui| {
        p.card(Margin::ZERO).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.;
            let wide = ui.available_width() >= 455.;
            let mut grid =
                InspectorTable::new(ui.available_width(), columns.map(|(_, w)| Column::flex(w)))
                    .cell_padding(10.);
            if wide {
                Frame::new().fill(p.bg).show(ui, |ui| {
                    grid.row(ui, "headers", |i, ui| {
                        let align = if i == 0 { Align::Min } else { Align::Max };
                        ui.with_layout(Layout::top_down(align), |ui| p.caption(ui, columns[i].0));
                    });
                });
            }
            for (idx, row) in rows.iter().enumerate() {
                if wide {
                    let rect = grid.row(ui, idx, |i, ui| {
                        let align = if i == 0 { Align::Min } else { Align::Max };
                        ui.with_layout(Layout::top_down(align), |ui| {
                            ui.add_space(10.);
                            cell(i, row, ui);
                            ui.add_space(10.);
                        });
                    });
                    ui.painter()
                        .hline(rect.x_range(), rect.top(), Stroke::new(1., p.line));
                } else {
                    Frame::new().inner_margin(8).show(ui, |ui| {
                        cell(0, row, ui);
                        for (i, (label, _)) in columns.iter().enumerate().skip(1) {
                            ui.horizontal_wrapped(|ui| {
                                p.caption(ui, label);
                                cell(i, row, ui);
                            });
                        }
                    });
                    ui.separator();
                }
            }
        })
    });
}

fn material_table(ui: &mut Ui, p: Paper, d: &Data, catalog: &mut stock_settings::Settings) {
    let curr = catalog.currency.clone();
    let total: f64 = d
        .stocks
        .iter()
        .filter_map(|r| r.price.map(|price| price * r.count as f64))
        .sum();
    let suffix = if d.stocks.iter().any(|r| r.price.is_none() || r.excluded > 0) {
        tr!("time_estimates.partial")
    } else {
        ""
    };
    heading(
        ui,
        p,
        tr!("estimate_pdf.materials"),
        STOCK,
        &format!("{}{suffix}", money(&curr, Some(total))),
    );
    let unit_price = tr!("estimate_pdf.unit_price", currency::code(&curr));
    let columns = [
        (tr!("time_estimates.item"), 0.44),
        (tr!("cutting_view.quantity"), 0.13),
        (unit_price.as_str(), 0.22),
        (tr!("estimate_page.cost"), 0.21),
    ];
    table(ui, p, "stocks", columns, &d.stocks, |i, r, ui| match i {
        0 => {
            ui.label(&r.name);
            let label = if r.excluded > 0 {
                tr!("time_estimates.cuts_excluded_label", count = r.excluded)
            } else {
                cutting_view::dimensions_mm(r.dimensions)
            };
            ui.label(RichText::new(label).small().color(p.muted));
        }
        1 => {
            ui.label(r.count.to_string());
        }
        2 => {
            if let Some(stock) = r.index.and_then(|idx| catalog.wood.get_mut(idx)) {
                p.field(ui, currency::price_input(&curr, &mut stock.price));
            } else {
                ui.label(tr!("time_estimates.price_unavailable"));
            }
        }
        _ => {
            ui.label(money(&curr, r.price.map(|price| price * r.count as f64)));
        }
    });
    if let Some(note) = &d.issue {
        ui.label(RichText::new(note).color(p.muted));
    }
    if !d.finishes.is_empty() {
        heading(
            ui,
            p,
            tr!("estimate_page.materials"),
            FINISH,
            &money(&curr, Some(d.materials - total)),
        );
        table(
            ui,
            p,
            "products",
            columns,
            &d.finishes,
            |i, r, ui| match i {
                0 => {
                    ui.label(&r.name);
                    if let Some(note) = r.issue {
                        ui.small(note);
                    }
                }
                1 => {
                    ui.label(
                        r.containers
                            .map(|q| tr!("time_estimates.containers", count = q))
                            .unwrap_or_else(|| "—".into()),
                    );
                }
                2 => {
                    if let Some(product) = catalog
                        .finishes
                        .iter_mut()
                        .find(|f| Some(f.id) == r.product_id)
                    {
                        p.field(ui, currency::price_input(&curr, &mut product.price));
                    } else {
                        ui.label(money(&curr, r.price));
                    }
                }
                _ => {
                    ui.label(money(&curr, r.amount));
                }
            },
        );
    }
    if d.partial {
        ui.label(
            RichText::new(tr!(
                "time_estimates.estimate_incomplete_the_priced_subtotal_excludes_items_with"
            ))
            .color(p.muted),
        );
    }
}

fn stage_cost(curr: &str, pricing: Pricing, mins: f64) -> String {
    let time = format_minutes(mins);
    match pricing.hourly {
        Some(rate) => format!("{time} · {}", money(curr, Some(rate * mins / 60.))),
        None => time,
    }
}

fn operations(ui: &mut Ui, p: Paper, app: &mut BenchUpApp, d: &Data) {
    let curr = &app.general_settings.stock.currency;
    let pricing = app.estimate_pricing;
    heading(
        ui,
        p,
        tr!("time_estimates.joinery_whole_project"),
        JOINT,
        &stage_cost(curr, pricing, d.time.joinery_work),
    );
    table(
        ui,
        p,
        "joints",
        [
            (tr!("time_estimates.joint"), 0.44),
            (tr!("cutting_view.quantity"), 0.13),
            (tr!("time_estimates.min_joint"), 0.17),
            (tr!("time_estimates.hands_on"), 0.13),
            (tr!("estimate_page.cost"), 0.13),
        ],
        &d.time.joinery,
        |i, row, ui| match i {
            0 => {
                ui.label(row.kind.label());
            }
            1 => {
                ui.label(row.count.to_string());
            }
            2 => {
                let mut rate = row.minutes_per_joint;
                if p.field(
                    ui,
                    egui::DragValue::new(&mut rate)
                        .range(0. ..=f64::MAX)
                        .speed(0.5),
                )
                .on_hover_text(tr!(
                    "time_estimates.default_allowance_is_minutes_per_joint",
                    JoineryRates::default_minutes(row.kind)
                ))
                .changed()
                {
                    app.joinery_rates.set_minutes(row.kind, rate);
                }
            }
            3 => {
                ui.label(format_minutes(row.work_minutes()));
            }
            _ => {
                ui.label(money(
                    curr,
                    pricing.hourly.map(|r| r * row.work_minutes() / 60.),
                ));
            }
        },
    );
    ui.label(RichText::new(joinery_scope()).small().color(p.muted));
    ui.label(
        RichText::new(joinery_allowance_note())
            .small()
            .color(p.muted),
    );
    heading(
        ui,
        p,
        tr!("time_estimates.router_whole_project"),
        ROUTE,
        &stage_cost(curr, pricing, d.time.router_work),
    );
    p.card(Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        router_estimate_contents(
            ui,
            &d.time.router,
            &mut app.router_rates,
            &app.doc.display.units,
        );
    });
    for (sanding, name, color, work) in [
        (true, tr!("time_estimates.sanding"), SAND, d.stages()[2].2),
        (
            false,
            tr!("time_estimates.finishing"),
            FINISH,
            d.stages()[3].2,
        ),
    ] {
        let rows: Vec<_> = d
            .time
            .finishing
            .iter()
            .filter(|(task, _, _)| matches!(task, Task::Sanding(_)) == sanding)
            .collect();
        if rows.is_empty() {
            continue;
        }
        heading(ui, p, name, color, &stage_cost(curr, pricing, work));
        table(
            ui,
            p,
            name,
            [
                (tr!("time_estimates.task"), 0.44),
                (tr!("time_estimates.count"), 0.13),
                (tr!("time_estimates.hands_on"), 0.16),
                (tr!("time_estimates.drying_waiting"), 0.14),
                (tr!("estimate_page.cost"), 0.13),
            ],
            &rows,
            |i, (task, dur, count), ui| {
                ui.label(match i {
                    0 => task.label(),
                    1 => count.to_string(),
                    2 => format_minutes(dur.work),
                    3 => format_minutes(dur.wait),
                    _ => money(curr, pricing.hourly.map(|r| r * dur.work / 60.)),
                });
            },
        );
    }
}

fn pricing_fields(ui: &mut Ui, pricing: &mut Pricing, curr: &str) {
    let mut table =
        InspectorTable::new(ui.available_width(), [Column::flex(1.), Column::flex(0.9)]);
    table.row(ui, "quote_labour_rate", |i, cell| {
        if i == 0 {
            let mut enabled = pricing.hourly.is_some();
            if cell
                .control_checkbox(&mut enabled, tr!("estimate_page.rate"))
                .changed()
            {
                pricing.hourly = enabled.then_some(0.);
            }
        } else if let Some(rate) = &mut pricing.hourly {
            cell.add(currency::price_input(curr, rate).suffix(" / h"));
        } else {
            cell.label("—");
        }
    });
    for (id, label, value, max) in [
        (
            "quote_markup",
            tr!("estimate_page.markup"),
            &mut pricing.markup,
            10000.,
        ),
        (
            "quote_vat",
            tr!("estimate_page.vat"),
            &mut pricing.vat,
            100.,
        ),
    ] {
        table.row(ui, id, |i, cell| {
            if i == 0 {
                cell.label(label);
            } else {
                cell.add(
                    egui::DragValue::new(&mut *value)
                        .range(0. ..=max)
                        .suffix(" %"),
                );
            }
        });
    }
}

// Allocate both tabs before painting either state. Active, hover and focus
// only change colours, so borders and button styling cannot shift the labels.
fn switch_mode(ui: &mut Ui, p: Paper, quote: &mut bool) {
    let font = egui::FontId::proportional(13.);
    let labels = [tr!("estimate_page.breakdown"), tr!("estimate_page.quote")];
    let galleys = labels.map(|label| {
        ui.painter()
            .layout_no_wrap(label.into(), font.clone(), p.ink)
    });
    let widths = galleys.each_ref().map(|g| (g.size().x + 44.).max(84.));
    let (outer, _) = ui.allocate_exact_size(
        egui::vec2(widths.iter().sum::<f32>() + 10., 36.),
        Sense::hover(),
    );
    ui.painter().rect(
        outer,
        9.,
        p.bg,
        Stroke::new(1., p.line),
        egui::StrokeKind::Inside,
    );
    let mut x = outer.left() + 4.;
    let responses = std::array::from_fn::<_, 2, _>(|i| {
        let rect = Rect::from_min_size(egui::pos2(x, outer.top() + 4.), egui::vec2(widths[i], 28.));
        x += widths[i] + 2.;
        ui.interact(
            rect,
            egui::Id::unique(("estimate_stage/mode", i)),
            Sense::click(),
        )
    });
    if let Some(i) = responses.iter().position(|r| r.clicked()) {
        *quote = i == 1;
    }
    for (i, response) in responses.iter().enumerate() {
        let rect = response.rect;
        let selected = *quote == (i == 1);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Tab, ui.is_enabled(), selected, labels[i])
        });
        if selected || response.hovered() || response.has_focus() {
            ui.painter().rect(
                rect,
                6.,
                if selected {
                    p.panel
                } else {
                    p.bg.lerp_to_gamma(p.panel, 0.4)
                },
                Stroke::new(
                    1.,
                    if response.has_focus() {
                        p.muted
                    } else {
                        p.line
                    },
                ),
                egui::StrokeKind::Inside,
            );
        }
        let ink = if selected { p.ink } else { p.muted };
        let start = rect.center().x - (galleys[i].size().x + 21.) * 0.5;
        crate::icons::sized_line_icon(
            ui.painter(),
            egui::pos2(start + 7., rect.center().y),
            ["cut_list", "export_pdf"][i],
            ink,
            15.,
        );
        ui.painter().galley_with_override_text_color(
            egui::pos2(start + 21., rect.center().y - galleys[i].size().y * 0.5),
            galleys[i].clone(),
            ink,
        );
    }
}

fn facts(ui: &mut Ui, p: Paper, totals: &Totals, curr: &str, minutes: f64) {
    let mut job = egui::text::LayoutJob::default();
    for (label, value) in std::iter::once((tr!("estimate_page.labour"), format_minutes(minutes)))
        .chain(totals.labels().map(|(name, v)| (name, money(curr, v))))
    {
        let gap = if job.text.is_empty() { "" } else { "    " };
        RichText::new(format!("{gap}{label} "))
            .size(12.5)
            .color(p.muted)
            .append_to(&mut job, ui.style(), Default::default(), Align::Center);
        weighted(ui, value, 13., 600.).color(p.ink).append_to(
            &mut job,
            ui.style(),
            Default::default(),
            Align::Center,
        );
    }
    ui.add(egui::Label::new(job).wrap());
}

fn quote_line(ui: &mut Ui, label: &str, value: String) {
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(value).strong())
        });
    });
}

impl BenchUpApp {
    fn breakdown(&mut self, ui: &mut Ui, p: Paper, d: &Data, curr: &str, totals: &Totals) {
        let duration = &d.time.duration;
        if self.doc.model.objects.is_empty()
            && self.doc.model.connections.is_empty()
            && self.doc.model.edges.is_empty()
            && self.doc.model.faces.is_empty()
        {
            p.card(Margin::same(16)).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                crate::empty_state::EmptyState::new(
                    tr!("time_estimates.no_estimates_yet"),
                    tr!("time_estimates.draw_or_import_parts_to_estimate_time_and"),
                )
                .show(ui);
            });
            operations(ui, p, self, d);
            return;
        }
        let rate = self.estimate_pricing.hourly;
        let share = totals.cost.filter(|v| *v > 0.).map(|v| {
            tr!(
                "estimate_page.share",
                value = (100. * d.materials / v).round() as u64
            )
        });
        let cost_detail = if d.partial {
            tr!("time_estimates.estimate_incomplete").to_owned()
        } else {
            share.unwrap_or_default()
        };
        kpis(
            ui,
            p,
            [
                (
                    tr!("estimate_page.labour"),
                    format_minutes(duration.work),
                    rate.map(|v| {
                        format!(
                            "{} · {} / h",
                            money(curr, Some(v * duration.work / 60.)),
                            money(curr, Some(v))
                        )
                    })
                    .unwrap_or_else(|| tr!("estimate_page.rate_needed").into()),
                ),
                (
                    tr!("estimate_page.materials"),
                    money(curr, Some(d.materials)),
                    cost_detail,
                ),
                (
                    tr!("estimate_page.net"),
                    money(curr, totals.net),
                    format!(
                        "{} {} %",
                        tr!("estimate_page.markup"),
                        self.estimate_pricing.markup
                    ),
                ),
                (
                    tr!("estimate_page.lead"),
                    format_minutes(duration.work + duration.wait),
                    format!(
                        "{} · {}",
                        tr!("time_estimates.drying_waiting"),
                        format_minutes(duration.wait)
                    ),
                ),
            ],
        );
        ui.add_space(5.);
        stage_panel(ui, p, d, curr);
        ui.add_space(3.);
        material_table(ui, p, d, &mut self.general_settings.stock);
        operations(ui, p, self, d);
        ui.label(if self.selected.is_empty() {
            tr!("time_estimates.materials_all_visible_parts")
        } else {
            tr!("time_estimates.materials_selected_parts")
        });
        ui.label(format!(
            "{} · {}",
            if self.selected.is_empty() {
                tr!("time_estimates.visible_wood_surfaces")
            } else {
                tr!("time_estimates.selected_wood_surfaces")
            },
            d.area
        ));
        ui.label(tr!(
            "time_estimates.finishing_applies_only_to_objects_assigned_a_material"
        ));
        ui.label(tr!(
            "time_estimates.includes_final_drying_objects_dry_together_between_steps"
        ));
        ui.label(tr!("wood_glue.estimate_note", area = &d.glue));
        ui.label(tr!(
            "time_estimates.kerf_rotation",
            self.doc
                .display
                .units
                .format_length(self.project.cutting_plan_layout.kerf_mm / 1000.),
            if self.project.cutting_plan_layout.allow_rotation {
                tr!("time_estimates.rotation_on")
            } else {
                tr!("time_estimates.rotation_off")
            }
        ));
    }

    pub(in crate::app) fn estimate_dashboard(&mut self, ui: &mut Ui) {
        let p = Paper::new(ui.visuals().dark_mode);
        let d = Data::frame(self, ui.ctx());
        let curr = self.general_settings.stock.currency.clone();
        let totals = self
            .estimate_pricing
            .totals(d.materials, d.time.duration.work, d.partial);
        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.bg))
            .show(ui, |ui| {
                let visuals = ui.visuals_mut();
                visuals.override_text_color = Some(p.ink);
                visuals.widgets.inactive.weak_bg_fill = p.bg;
                visuals.widgets.inactive.bg_fill = p.bg;
                visuals.widgets.inactive.bg_stroke = Stroke::NONE;
                visuals.widgets.noninteractive.bg_stroke = Stroke::new(1., p.line);
                Frame::new()
                    .fill(p.panel)
                    .inner_margin(Margin::symmetric(22, 12))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        if ui.available_width() > 930. {
                            ui.horizontal(|ui| {
                                switch_mode(ui, p, &mut self.estimate_quote);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    facts(ui, p, &totals, &curr, d.time.duration.work)
                                });
                            });
                        } else {
                            switch_mode(ui, p, &mut self.estimate_quote);
                            facts(ui, p, &totals, &curr, d.time.duration.work);
                        }
                    });
                let key = if self.estimate_quote {
                    "estimate_stage/quote"
                } else {
                    "estimate_stage/report"
                };
                let area = sidebar::restored_scroll_area(
                    ui,
                    key,
                    egui::ScrollArea::vertical()
                        .id_salt(key)
                        .auto_shrink([false, false]),
                );
                let out = area.show(ui, |ui| {
                    let pad = if ui.available_width() < 540. { 10 } else { 26 };
                    Frame::new()
                        .inner_margin(Margin::symmetric(pad, 22))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing = egui::vec2(10., 9.);
                            if self.estimate_quote {
                                quote_preview(ui, self, &d);
                            } else {
                                self.breakdown(ui, p, &d, &curr, &totals);
                            }
                        });
                });
                sidebar::remember_scroll(ui.ctx(), key, out.state.clamped_offset());
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_tabs_keep_their_hitboxes_and_label_positions_through_clicks_at_both_widths() {
        use crate::test_ui::ContextExt as _;
        for width in [1848., 1032.] {
            let ctx = egui::Context::default();
            crate::theme::apply(&ctx);
            let mut app = BenchUpApp::with_document(Document::default(), None, true);
            let labels = [tr!("estimate_page.breakdown"), tr!("estimate_page.quote")];
            let frame = |app: &mut BenchUpApp, events: Vec<egui::Event>| {
                let out = ctx.run_test_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 850.))),
                        events,
                        ..Default::default()
                    },
                    |ui| app.estimate_stage(ui),
                );
                std::array::from_fn::<_, 2, _>(|i| {
                    let rect = ctx
                        .read_response(egui::Id::unique(("estimate_stage/mode", i)))
                        .unwrap()
                        .rect;
                    let text = out
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Text(t)
                                if t.galley.job.text == labels[i] && rect.contains(t.pos) =>
                            {
                                Some(t.visual_bounding_rect())
                            }
                            _ => None,
                        })
                        .unwrap();
                    let icon = out
                        .shapes
                        .iter()
                        .filter_map(|s| match &s.shape {
                            egui::Shape::Mesh(mesh) => Some(mesh.calc_bounds()),
                            _ => None,
                        })
                        .filter(|b| rect.contains_rect(*b) && b.right() < text.left())
                        .fold(Rect::NOTHING, Rect::union);
                    assert!(icon.is_positive());
                    let active = out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.rect == rect && r.fill == Paper::new(ctx.global_style().visuals.dark_mode).panel));
                    assert_eq!(active, app.estimate_quote == (i == 1));
                    (rect, text, icon)
                })
            };
            frame(&mut app, vec![]);
            let base = frame(&mut app, vec![]);
            for i in [1, 0, 1, 0] {
                let pos = base[i].0.center();
                for pressed in [true, false] {
                    assert_eq!(
                        frame(
                            &mut app,
                            vec![
                                egui::Event::PointerMoved(pos),
                                egui::Event::PointerButton {
                                    pos,
                                    button: egui::PointerButton::Primary,
                                    pressed,
                                    modifiers: egui::Modifiers::NONE
                                }
                            ]
                        ),
                        base
                    );
                }
                assert_eq!(app.estimate_quote, i == 1);
                assert_eq!(frame(&mut app, vec![]), base);
            }
        }
    }

    #[test]
    fn quote_uses_hands_on_minutes_adds_markup_before_tax_and_preserves_unknowns() {
        let p = Pricing {
            hourly: Some(40.),
            markup: 25.,
            vat: 20.,
        };
        let t = p.totals(60., 60., false);
        assert_eq!(
            (t.cost, t.net, t.gross),
            (Some(100.), Some(125.), Some(150.))
        );
        assert!(p.totals(60., 60., true).gross.is_none());
        assert!(Pricing::default().totals(60., 60., false).cost.is_none());
        assert_eq!(Pricing::default().totals(60., 0., false).cost, Some(60.));
        assert_eq!(
            Pricing {
                hourly: Some(0.),
                ..p
            }
            .totals(60., 60., false)
            .cost,
            Some(60.)
        );
    }
}
