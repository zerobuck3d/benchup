//! Stock, finishing, whole-project joinery and routing estimates.
use benchup_core::tr;
use super::*;
use crate::inspector_table::{Column, InspectorTable, product_cell_text};
use benchup_core::{Model, router::Profile, surface_treatment::Task};
use benchup_core::{connections::ConnectionOperation, joinery::JointKind};
use std::collections::{BTreeMap, BTreeSet};

// Research checked 2026-10-29. These are planning assumptions, not universal benchmarks.
// Sanding: Teri Masaschi, 8–10 seconds/foot of travel:
// https://www.finewoodworking.com/project-guides/finishing/are-you-sanding-right
// Assume a 5-inch pad, 50% overlap and two traversals per grit:
// 2 / ((0.3048 / 9) * (0.127 / 2)) / 60 = 15.5 min/m², rounded to 16.
// Resene's stain-only allowance is 0.08 hours/m² = 4.8 min/m² (rounded to 5).
// Its three-coat polyurethane floor system is 0.29 hours/m² = 5.8 min/m²/coat
// (rounded to 6). This is a flat-surface proxy, not a furniture time study.
// Conditioner uses the stain apply/wipe rate as an explicit proxy.
// https://www.resene.com.au/paintdec/productivity-tables/index.htm
// Oil-based Minwax conditioner: 5–15 min penetration, stain within 2 hours.
// https://www.minwax.com/en/products/preparation/pre-stain-wood-conditioner
// PPG/Olympic penetrating oil-based stain: 8 hours minimum before topcoat.
// Faster formulations differ, so the user's label takes precedence.
// https://buyat.ppg.com/rep_pafpainttools_files/Olympic/TDB/626501.pdf
// Oil-based polyurethane: 4–6 hours between coats, 24 hours after the last
// coat before light use. Light use does not mean fully cured.
// https://www.minwax.com/en/products/protective-finishes/fast-drying-polyurethane
type WoodMaterials =
    std::collections::BTreeMap<benchup_core::MaterialId, benchup_core::StockMaterial>;

pub(super) use benchup_core::surface_treatment::{Duration, Settings, Step};

fn joinery_scope() -> &'static str {
    tr!("time_estimates.counts_all_configured_wood_joints_regardless_of_selection")
}
fn joinery_allowance_note() -> &'static str {
    tr!("time_estimates.allowances_cover_layout_cutting_and_fitting_both_parts")
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct JoineryRates(BTreeMap<JointKind, f64>);

impl JoineryRates {
    // Planning allowances for a small shop using power tools and jigs. Simple
    // profiles take less time than joints with multiple cuts and more fitting.
    pub(super) fn default_minutes(kind: JointKind) -> f64 {
        match kind {
            JointKind::MortiseTenon => 15.,
            JointKind::HalfLap => 8.,
            JointKind::TongueGroove => 8.,
            JointKind::Rabbet => 5.,
            JointKind::Dovetail => 25.,
            JointKind::Finger => 15.,
            JointKind::Biscuit | JointKind::Domino => 5.,
            JointKind::Groove => 5.,
            JointKind::LooseTongue => 8.,
        }
    }

    pub(super) fn minutes(&self, kind: JointKind) -> f64 {
        self.0
            .get(&kind)
            .copied()
            .unwrap_or_else(|| Self::default_minutes(kind))
    }

    pub(super) fn set_minutes(&mut self, kind: JointKind, minutes: f64) {
        if minutes.is_finite() && minutes >= 0. {
            self.0.insert(kind, minutes);
        }
    }

    pub(super) fn sanitize(&mut self) {
        self.0
            .retain(|_, minutes| minutes.is_finite() && *minutes >= 0.);
    }
}

/// Editable planning allowances, rather than a machine feed-rate guarantee.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct RouterRates {
    pub setup_minutes: f64,
    pub minutes_per_meter: f64,
}

impl Default for RouterRates {
    fn default() -> Self {
        Self {
            setup_minutes: 5.,
            minutes_per_meter: 1.,
        }
    }
}

impl RouterRates {
    pub(super) fn sanitize(&mut self) {
        let defaults = Self::default();
        if !self.setup_minutes.is_finite() || self.setup_minutes < 0. {
            self.setup_minutes = defaults.setup_minutes;
        }
        if !self.minutes_per_meter.is_finite() || self.minutes_per_meter < 0. {
            self.minutes_per_meter = defaults.minutes_per_meter;
        }
    }
}

/// Editable cutting allowances: handling each stock sheet or board, and each saw cut.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct CuttingRates {
    /// Loading, squaring and clearing offcuts, per sheet or board in the layout.
    pub setup_minutes: f64,
    /// Measuring, setting the fence and making one cut.
    pub minutes_per_cut: f64,
}

impl Default for CuttingRates {
    fn default() -> Self {
        Self { setup_minutes: 5., minutes_per_cut: 1. }
    }
}

impl CuttingRates {
    pub(super) fn sanitize(&mut self) {
        let defaults = Self::default();
        if !self.setup_minutes.is_finite() || self.setup_minutes < 0. {
            self.setup_minutes = defaults.setup_minutes;
        }
        if !self.minutes_per_cut.is_finite() || self.minutes_per_cut < 0. {
            self.minutes_per_cut = defaults.minutes_per_cut;
        }
    }
}

/// The cutting of one material, from the same layout as the Cut list.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct CuttingRow {
    pub name: String,
    /// Stock sheets or boards in the layout.
    pub sheets: usize,
    pub pieces: usize,
    /// Saw cuts counted from the layout.
    pub cuts: usize,
    pub objects: BTreeSet<u64>,
}

impl CuttingRow {
    fn new(section: &crate::cutting_plan::MaterialSection) -> Self {
        Self {
            name: section.material.name.clone(),
            sheets: section.sheets(),
            pieces: section.rows.iter().map(|row| row.quantity).sum(),
            cuts: section.layout.stock.iter().map(|stock| stock.cuts).sum(),
            objects: section.rows.iter().flat_map(|row| row.objects.iter().flatten().copied()).collect(),
        }
    }

    pub(super) fn work_minutes(&self, rates: &CuttingRates) -> f64 {
        self.sheets as f64 * rates.setup_minutes + self.cuts as f64 * rates.minutes_per_cut
    }
}

/// The saw kerf in millimetres, as the Cut list shows it.
pub(super) fn kerf_text(kerf_mm: f64) -> String {
    crate::cutting_plan::metric_length(crate::cutting_layout::tenths(kerf_mm))
}

pub(super) struct RouterRow {
    pub profile: Profile,
    pub count: usize,
    pub meters: f64,
}

impl RouterRow {
    pub(super) fn work_minutes(&self, rates: &RouterRates) -> f64 {
        rates.setup_minutes + self.meters * rates.minutes_per_meter
    }
}

fn router_rows(model: &Model) -> Vec<RouterRow> {
    let mut totals = BTreeMap::<u8, (usize, f64)>::new();
    // Count source paths once. Tessellation, copies used for rendering and
    // selection must never multiply the machining allowance.
    for (&id, settings) in &model.routes {
        if settings.profile == Profile::None {
            continue;
        }
        let Some(edge) = model.edges.get(&id) else {
            continue;
        };
        let meters = model.edge_length(edge);
        if !meters.is_finite() || meters <= 0. {
            continue;
        }
        let total = totals.entry(settings.profile as u8).or_default();
        total.0 += 1;
        total.1 += meters;
    }
    Profile::ALL
        .into_iter()
        .filter_map(|profile| {
            let &(count, meters) = totals.get(&(profile as u8))?;
            Some(RouterRow {
                profile,
                count,
                meters,
            })
        })
        .collect()
}

pub(super) struct JoineryRow {
    pub kind: JointKind,
    pub count: usize,
    pub minutes_per_joint: f64,
    /// The parts joined by joints of this kind.
    pub objects: BTreeSet<u64>,
}

impl JoineryRow {
    pub(super) fn work_minutes(&self) -> f64 {
        self.count as f64 * self.minutes_per_joint
    }
}

pub(super) struct TimeBreakdown {
    pub finishing: Vec<(Task, Duration, usize)>,
    pub joinery: [JoineryRow; JointKind::ALL.len()],
    pub joinery_work: f64,
    pub router: Vec<RouterRow>,
    pub router_work: f64,
    pub cutting: Vec<CuttingRow>,
    pub cutting_work: f64,
    pub duration: Duration,
}

impl TimeBreakdown {
    pub(super) fn has_routes(&self) -> bool { !self.router.is_empty() }

    pub(super) fn has_joints(&self) -> bool {
        self.joinery.iter().any(|row| row.count > 0)
    }
}

// Model collections allow direct edits, so compare a source snapshot rather than
// relying on edit notifications. Scrolling only compares inputs; it never repeats
// face triangulation, solid measurement, or stock packing. Prices and units stay
// outside this cache so changing them updates the UI immediately.
#[derive(Default)]
pub(super) struct EstimateCache {
    source: Option<(Model, BTreeSet<u64>)>,
    glue_area: Option<f64>,
    area: Option<(WoodMaterials, std::collections::BTreeMap<u64, f64>)>,
    materials: Option<(
        crate::cutting_layout::Settings,
        Result<MaterialEstimate, String>,
    )>,
    cutting: Option<(crate::cutting_layout::Settings, Result<Vec<CuttingRow>, String>)>,
    #[cfg(test)]
    material_recomputations: usize,
}

struct MaterialEstimate {
    requirements: Vec<crate::cutting_plan::MaterialRequirement>,
    skipped: usize,
}

impl EstimateCache {
    fn validate(&mut self, model: &Model, selected: &BTreeSet<u64>) {
        let model_changed = self.source.as_ref().is_none_or(|(source, _)| source != model);
        if model_changed {
            self.glue_area = None;
        }
        if model_changed || self.source.as_ref().is_some_and(|(_, selection)| selection != selected) {
            self.source = Some((model.clone(), selected.clone()));
            self.area = None;
            self.materials = None;
            self.cutting = None;
        }
    }

    /// The cutting of every material, laid out exactly as in the Cut list.
    fn cutting(
        &mut self,
        model: &Model,
        selected: &BTreeSet<u64>,
        layout: crate::cutting_layout::Settings,
    ) -> &Result<Vec<CuttingRow>, String> {
        self.validate(model, selected);
        if self.cutting.as_ref().is_none_or(|(previous, _)| *previous != layout) {
            let rows = super::cutting_view::compute(model, selected, layout)
                .map(|view| view.sections.iter().map(CuttingRow::new).collect());
            self.cutting = Some((layout, rows));
        }
        &self.cutting.as_ref().unwrap().1
    }

    fn area(
        &mut self,
        model: &Model,
        selected: &BTreeSet<u64>,
        catalog: &stock_settings::Settings,
    ) -> f64 {
        self.validate(model, selected);
        let wood: WoodMaterials = catalog
            .wood
            .iter()
            .map(|stock| (stock.id, stock.definition()))
            .collect();
        if self
            .area
            .as_ref()
            .is_none_or(|(previous, _)| *previous != wood)
        {
            let area = treatment_areas(model, selected, &wood);
            self.area = Some((wood, area));
        }
        self.area.as_ref().unwrap().1.values().sum()
    }

    fn glue_area(&mut self, model: &Model, selected: &BTreeSet<u64>) -> f64 {
        self.validate(model, selected);
        *self.glue_area.get_or_insert_with(|| {
            if model.wood_glue.is_empty() {
                return 0.;
            }
            let machined = !model.routes.is_empty() || model.connections.values().any(|connection| {
                matches!(connection.operation, benchup_core::connections::ConnectionOperation::Joinery(_))
            });
            if machined {
                model.evaluate_joinery().model.wood_glue_area()
            } else {
                model.wood_glue_area()
            }
        })
    }

    fn materials(
        &mut self,
        model: &Model,
        selected: &BTreeSet<u64>,
        layout: crate::cutting_layout::Settings,
    ) -> &Result<MaterialEstimate, String> {
        let layout = crate::cutting_layout::Settings { show_joinery: false, ..layout };
        self.validate(model, selected);
        if self
            .materials
            .as_ref()
            .is_none_or(|(previous, _)| *previous != layout)
        {
            #[cfg(test)]
            {
                self.material_recomputations += 1;
            }
            self.materials = Some((
                layout,
                crate::cutting_plan::CuttingPlan::collect_assigned(model, selected, layout).map(|plan| {
                    MaterialEstimate {
                        requirements: plan.material_requirements(layout),
                        skipped: plan.skipped,
                    }
                }),
            ));
        }
        &self.materials.as_ref().unwrap().1
    }
}

fn object_has_wood_material(
    model: &Model,
    mut id: u64,
    parents: &std::collections::BTreeMap<u64, u64>,
    wood: &WoodMaterials,
) -> bool {
    loop {
        let object = &model.objects[&id];
        if let Some(material) = model.object_stock_material(object) {
            return if let Some(id) = object.stock_material_id {
                wood.contains_key(&id)
            } else {
                wood.values().any(|stock| stock == material)
            };
        }
        let Some(parent) = parents.get(&id) else {
            return false;
        };
        id = *parent;
    }
}

// Attribute each face once to its nearest object. Material inheritance still follows
// the nearest assigned ancestor, so a child's material overrides its parent's.
fn treatment_areas(
    model: &Model,
    selected: &BTreeSet<u64>,
    wood: &WoodMaterials,
) -> std::collections::BTreeMap<u64, f64> {
    let expanded = model.expand_entities(selected);
    let parents: std::collections::BTreeMap<_, _> = model
        .objects
        .values()
        .flat_map(|object| object.entities.iter().map(move |id| (*id, object.id)))
        .collect();
    let mut areas = std::collections::BTreeMap::new();
    for face in model.faces.values().filter(|face| {
        !model.is_hidden(face.id) && (selected.is_empty() || expanded.contains(&face.id))
    }) {
        let Some(owner) = parents.get(&face.id).copied() else {
            continue;
        };
        let area = model.face_area(face);
        if object_has_wood_material(model, owner, &parents, wood) && area.is_finite() && area > 0. {
            *areas.entry(owner).or_default() += area;
        }
    }
    areas
}

// Apply only edited fields when a selection contains different configurations.
fn apply_treatment_changes(target: &mut Settings, before: &Settings, after: &Settings) {
    fn step(target: &mut Step, before: &Step, after: &Step) {
        macro_rules! apply { ($($field:ident),*) => { $(
            if before.$field != after.$field { target.$field = after.$field; }
        )* }; }
        apply!(
            enabled,
            product_id,
            minutes_per_m2,
            coats,
            drying_hours,
            final_drying_hours
        );
        if before.appearance.tint != after.appearance.tint {
            target.appearance.tint = after.appearance.tint;
        }
        if before.appearance.strength != after.appearance.strength {
            target.appearance.strength = after.appearance.strength;
        }
        if before.appearance.sheen != after.appearance.sheen {
            target.appearance.sheen = after.appearance.sheen;
        }
    }
    target.sanitize();
    // Match by grit rather than position: mixed selections may have different
    // custom lists. Removing a row must not shift edits onto another grit.
    for i in (0..target.sanding_grits.len()).rev() {
        let grit = target.sanding_grits[i];
        if before.sanding_grits.contains(&grit) && !after.sanding_grits.contains(&grit) {
            target.sanding_grits.remove(i);
            target.sanding.remove(i);
            target.sanding_after_varnish.remove(i);
        }
    }
    for (i, grit) in after.sanding_grits.iter().enumerate() {
        let previous = before.sanding_grits.iter().position(|value| value == grit);
        let edited = previous.is_none_or(|j| {
            before.sanding[j] != after.sanding[i]
                || before.sanding_after_varnish[j] != after.sanding_after_varnish[i]
        });
        if !edited {
            continue;
        }
        if let Some(j) = target.sanding_grits.iter().position(|value| value == grit) {
            if let Some(k) = previous {
                step(
                    &mut target.sanding[j],
                    &before.sanding[k],
                    &after.sanding[i],
                );
                if before.sanding_after_varnish[k] != after.sanding_after_varnish[i] {
                    target.sanding_after_varnish[j] = after.sanding_after_varnish[i];
                }
            } else {
                target.sanding[j] = after.sanding[i].clone();
                target.sanding_after_varnish[j] = after.sanding_after_varnish[i];
            }
        } else {
            target.sanding_grits.push(*grit);
            target.sanding.push(after.sanding[i].clone());
            target
                .sanding_after_varnish
                .push(after.sanding_after_varnish[i]);
        }
    }
    // A reorder changes only the relative order of passes in the edited
    // recipe. Keep the positions of extra passes in other selected objects.
    if before.sanding_grits != after.sanding_grits
        && before.sanding_grits.len() == after.sanding_grits.len()
        && before.sanding_grits.iter().all(|grit| after.sanding_grits.contains(grit))
    {
        let order: std::collections::BTreeMap<_, _> = after.sanding_grits.iter()
            .enumerate().map(|(i, &grit)| (grit, i)).collect();
        let slots: Vec<_> = target.sanding_grits.iter().enumerate()
            .filter_map(|(i, grit)| order.contains_key(grit).then_some(i)).collect();
        let mut passes: Vec<_> = slots.iter().map(|&i| (
            target.sanding_grits[i], target.sanding[i].clone(), target.sanding_after_varnish[i],
        )).collect();
        passes.sort_by_key(|(grit, _, _)| order[grit]);
        for (i, (grit, step, between)) in slots.into_iter().zip(passes) {
            target.sanding_grits[i] = grit;
            target.sanding[i] = step;
            target.sanding_after_varnish[i] = between;
        }
    }
    step(&mut target.pre_stain, &before.pre_stain, &after.pre_stain);
    step(&mut target.stain, &before.stain, &after.stain);
    step(&mut target.varnish, &before.varnish, &after.varnish);
    target.sanitize();
}

/// Every treatment task of each object, for its own wood area.
fn treatment_tasks<'a>(
    model: &'a Model,
    areas: &'a BTreeMap<u64, f64>,
    defaults: &'a Settings,
) -> impl Iterator<Item = (u64, Task, Duration)> + 'a {
    areas.iter().flat_map(move |(id, area)| {
        let mut settings = model.objects[id]
            .surface_treatment_override()
            .unwrap_or(defaults)
            .clone();
        settings.sanitize();
        settings.tasks(*area).map(|(task, duration)| (*id, task, duration)).collect::<Vec<_>>()
    })
}

fn object_tasks(
    model: &Model,
    areas: &std::collections::BTreeMap<u64, f64>,
    defaults: &Settings,
) -> Vec<(Task, Duration, usize)> {
    let mut groups = BTreeMap::<Task, (Duration, usize)>::new();
    for (_, task, duration) in treatment_tasks(model, areas, defaults) {
        let (total, count) = groups.entry(task).or_default();
        total.work += duration.work;
        // Objects dry together after each coat; wait for the slowest one.
        total.wait = total.wait.max(duration.wait);
        *count += 1;
    }
    groups
        .into_iter()
        .map(|(task, (duration, count))| (task, duration, count))
        .collect()
}

fn time_breakdown(
    model: &Model,
    areas: &BTreeMap<u64, f64>,
    settings: &Settings,
    rates: &JoineryRates,
    router_rates: &RouterRates,
    cutting: Vec<CuttingRow>,
    cutting_rates: &CuttingRates,
) -> TimeBreakdown {
    let mut counts = BTreeMap::<JointKind, (usize, BTreeSet<u64>)>::new();
    // The persisted relation is the unit of work, even if it has multiple cuts
    // or shares a member with other joints.
    for connection in model.connections.values() {
        if let ConnectionOperation::Joinery(settings) = &connection.operation {
            let (count, objects) = counts.entry(settings.kind).or_default();
            *count += 1;
            objects.extend(connection.members);
        }
    }
    let joinery = JointKind::ALL.map(|kind| {
        let (count, objects) = counts.remove(&kind).unwrap_or_default();
        JoineryRow { kind, count, minutes_per_joint: rates.minutes(kind), objects }
    });
    let joinery_work = joinery.iter().map(JoineryRow::work_minutes).sum();
    let router = router_rows(model);
    let router_work = router.iter().map(|row| row.work_minutes(router_rates)).sum::<f64>();
    let cutting_work = cutting.iter().map(|row| row.work_minutes(cutting_rates)).sum::<f64>();
    let finishing = object_tasks(model, areas, settings);
    let duration = finishing.iter().fold(
        Duration {
            work: cutting_work + joinery_work + router_work,
            wait: 0.,
        },
        |total, (_, task, _)| Duration {
            work: total.work + task.work,
            wait: total.wait + task.wait,
        },
    );
    TimeBreakdown {
        finishing,
        joinery,
        joinery_work,
        router,
        router_work,
        cutting,
        cutting_work,
        duration,
    }
}

#[derive(Debug)]
pub(super) struct FinishCost {
    product_id: Option<benchup_core::MaterialId>,
    pub name: String,
    kind: Option<finish_settings::FinishType>,
    pub containers: Option<f64>,
    pub price: Option<f64>,
    pub amount: Option<f64>,
    pub issue: Option<&'static str>,
}

fn finishing_costs(
    model: &Model,
    areas: &std::collections::BTreeMap<u64, f64>,
    defaults: &Settings,
    products: &[finish_settings::Finish],
) -> Vec<FinishCost> {
    let mut demand = std::collections::BTreeMap::<Option<benchup_core::MaterialId>, f64>::new();
    for (id, area) in areas {
        if !area.is_finite() || *area <= 0. {
            continue;
        }
        let mut settings = model.objects[id]
            .surface_treatment_override()
            .unwrap_or(defaults)
            .clone();
        settings.sanitize();
        for step in [&settings.pre_stain, &settings.stain, &settings.varnish] {
            if step.enabled {
                *demand.entry(step.product_id).or_default() += area * f64::from(step.coats);
            }
        }
    }
    demand
        .into_iter()
        .map(|(id, area)| {
            let product = id.and_then(|id| products.iter().find(|product| product.id == id));
            let Some(product) = product else {
                return FinishCost {
                    product_id: id,
                    name: if id.is_some() {
                        tr!("time_estimates.unavailable_finishing_product")
                    } else {
                        tr!("time_estimates.unassigned_finishing_product")
                    }
                    .into(),
                    kind: None,
                    containers: None,
                    price: None,
                    amount: None,
                    issue: Some(tr!("time_estimates.choose_a_product_for_each_enabled_finishing_step")),
                };
            };
            // Coverage is specified for the exact configured container, regardless of
            // its volume or mass unit. Never convert mass to volume or assume density.
            let containers = product
                .coverage_m2_per_container
                .filter(|coverage| coverage.is_finite() && *coverage > 0.)
                .map(|coverage| (area / coverage).ceil())
                .filter(|quantity| quantity.is_finite() && *quantity > 0.);
            let price = (product.price.is_finite() && product.price > 0.).then_some(product.price);
            let amount = containers
                .zip(price)
                .map(|(quantity, price)| quantity * price)
                .filter(|amount| amount.is_finite());
            FinishCost {
                product_id: id,
                name: product.name.clone(),
                kind: Some(product.finish_type),
                containers,
                price,
                amount,
                issue: if containers.is_none() {
                    Some(tr!("time_estimates.coverage_missing_set_m2_per_container_per_coat"))
                } else if price.is_none() {
                    Some(tr!("time_estimates.price_missing_set_the_price_per_container_in"))
                } else if amount.is_none() {
                    Some(tr!("time_estimates.cost_exceeds_estimate_range"))
                } else {
                    None
                },
            }
        })
        .collect()
}

/// Wood stock to buy for one material, from the same cutting layout as the cut list.
pub(super) struct WoodCost {
    pub name: String,
    /// Stock pieces to buy.
    pub quantity: usize,
    /// Price of one stock piece, when the catalog has one.
    pub price: Option<f64>,
    /// Cuts too large for this stock, left out of the quantity.
    pub excluded: usize,
    /// The parts cut from this material.
    pub objects: BTreeSet<u64>,
}

impl WoodCost {
    pub(super) fn amount(&self) -> Option<f64> {
        self.price.map(|price| self.quantity as f64 * price)
    }
}

/// Everything an estimate is made of: hands-on and drying time, the wood stock to buy
/// and the finishing products, for the parts it covers.
pub(super) struct Breakdown {
    pub time: TimeBreakdown,
    pub wood: Vec<WoodCost>,
    pub finishes: Vec<FinishCost>,
    /// The objects each treatment task applies to.
    pub task_objects: BTreeMap<Task, BTreeSet<u64>>,
    /// Wood surface area that is sanded and finished, in m².
    pub area: f64,
    pub glue_area: f64,
    /// Assigned items that could not be laid out.
    pub skipped: usize,
    /// Why there is no stock estimate, when there is none.
    pub stock_issue: Option<String>,
    /// Why there is no cutting layout, when there is none.
    pub cutting_issue: Option<String>,
}

impl Breakdown {
    pub(super) fn wood_total(&self) -> f64 {
        self.wood.iter().filter_map(WoodCost::amount).sum()
    }

    pub(super) fn finish_total(&self) -> f64 {
        self.finishes.iter().filter_map(|cost| cost.amount).sum()
    }

    /// Wood stock and finishing products, without labour.
    pub(super) fn materials_total(&self) -> f64 {
        self.wood_total() + self.finish_total()
    }

    /// Nothing in scope to estimate: no stock, cutting, joints, routes or treatment.
    pub(super) fn is_empty(&self) -> bool {
        self.wood.is_empty()
            && self.finishes.is_empty()
            && self.time.cutting.is_empty()
            && !self.time.has_joints()
            && !self.time.has_routes()
            && self.time.finishing.is_empty()
    }

    /// Stock sheets and boards to buy.
    pub(super) fn sheets(&self) -> usize {
        self.wood.iter().map(|wood| wood.quantity).sum()
    }

    /// Whether some materials have no price, so the total leaves them out.
    pub(super) fn partial(&self) -> bool {
        self.stock_issue.is_some()
            || self.skipped > 0
            || self.wood.iter().any(|wood| wood.price.is_none() || wood.excluded > 0)
            || self.finishes.iter().any(|cost| cost.amount.is_none())
    }
}

// Monetary values always occupy one line; egui exposes the full value on hover
// when it needs to elide the text to fit a narrow inspector column.
fn price_text(ui: &mut egui::Ui, text: RichText) {
    ui.add(crate::natural_text::Label::new(text).truncate());
}

fn cost_group(ui: &mut egui::Ui, label: &str) {
    let colors = Palette::for_ui(ui);
    ui.separator();
    ui.add(crate::natural_text::Label::new(RichText::new(label).small().strong().color(colors.muted)).truncate());
}

pub(super) fn finishing_cost_rows(
    ui: &mut egui::Ui,
    table: &mut InspectorTable<4>,
    costs: &[FinishCost],
    currency: &str,
) {
    let colors = Palette::for_ui(ui);
    for kind in finish_settings::FinishType::ALL
        .into_iter()
        .map(Some)
        .chain([None])
    {
        if !costs.iter().any(|cost| cost.kind == kind) {
            continue;
        }
        cost_group(
            ui,
            kind.map_or(tr!("time_estimates.unresolved_finishing_products"), |kind| kind.label()),
        );
        for (index, cost) in costs
            .iter()
            .enumerate()
            .filter(|(_, cost)| cost.kind == kind)
        {
            table.row(ui, ("finish_cost", index), |column, ui| {
                let text = match column {
                    0 => cost.name.clone(),
                    1 => cost
                        .containers
                        .map(|value| tr!("time_estimates.container_count", value = value))
                        .unwrap_or_else(|| "—".into()),
                    2 => cost
                        .price
                        .map(|value| currency::format_value(currency, value))
                        .unwrap_or_else(|| "—".into()),
                    _ => cost
                        .amount
                        .map(|value| currency::format_value(currency, value))
                        .unwrap_or_else(|| "—".into()),
                };
                if column >= 2 {
                    price_text(ui, RichText::new(text).strong());
                    return;
                }
                let mut lines = vec![RichText::new(text).strong()];
                if column == 0 {
                    if let Some(issue) = cost.issue {
                        lines.push(RichText::new(issue).small().color(colors.accent));
                    }
                }
                product_cell_text(ui, lines);
            });
        }
    }
}

pub(super) fn glue_area_value(area: f64) -> String {
    if area <= 0. {
        return "—".to_owned();
    }
    let value = if area < 0.005 { "<0.01".to_owned() } else { format!("{area:.2}") };
    tr!("wood_glue.area_m2", value = value)
}

pub(super) fn format_minutes(minutes: f64) -> String {
    // Keep fractional-minute work visible without inflating the total of zero steps.
    if !minutes.is_finite() || minutes >= u64::MAX as f64 {
        return tr!("time_estimates.exceeds_estimate_range").into();
    }
    if minutes > 0. && minutes < 1. {
        return "<1 min".into();
    }
    let rounded = minutes.round() as u64;
    if rounded < 60 {
        return tr!("time_estimates.minutes", minutes = rounded);
    }
    tr!("time_estimates.h_min", rounded / 60, rounded % 60)
}

fn rate_input(ui: &mut egui::Ui, rate: &mut f64) {
    ui.add(egui::DragValue::new(rate).speed(0.5).range(0.0..=f64::MAX));
}

fn wait_input(ui: &mut egui::Ui, hours: &mut f64) {
    ui.add(
        egui::DragValue::new(hours)
            .speed(0.25)
            .range(0.0..=f64::MAX)
            .suffix(" h"),
    );
}

fn finish_controls(
    ui: &mut egui::Ui,
    title: &str,
    wait_label: &str,
    key: &'static str,
    step: &mut Step,
    products: &[finish_settings::Finish],
    filter: &mut String,
    stage: finish_settings::FinishType,
) {
    sidebar::inspector_section(ui, title, key, false, |ui| {
        ui.checkbox(&mut step.enabled, tr!("finish_settings.apply_step"));
        if !step.enabled {
            return;
        }
        let mut table =
            InspectorTable::new(ui.available_width(), [Column::flex(0.4), Column::flex(0.6)])
                .centered();
        for (row, label) in [
            tr!("time_estimates.product"),
            tr!("time_estimates.minutes_m2"),
            tr!("time_estimates.coats"),
            wait_label,
        ]
        .into_iter()
        .enumerate()
        {
            table.row(ui, (key, row), |column, ui| {
                if column == 0 {
                    ui.text_label(label);
                } else {
                    match row {
                        0 => {
                            finish_settings::selector(
                                ui,
                                key,
                                &mut step.product_id,
                                products,
                                filter,
                            );
                        }
                        1 => rate_input(ui, &mut step.minutes_per_m2),
                        2 => {
                            ui.add(egui::DragValue::new(&mut step.coats).range(1..=100));
                        }
                        _ => wait_input(ui, &mut step.drying_hours),
                    }
                }
            });
        }
        if products.is_empty() {
            ui.text_weak(tr!("time_estimates.add_finishing_products_in_settings_material"));
        } else if step
            .product_id
            .is_some_and(|id| !products.iter().any(|product| product.id == id))
        {
            ui.text_weak(tr!("time_estimates.the_selected_product_is_no_longer_in_settings"));
        }
        let mut separate = step.final_drying_hours.is_some();
        if ui
            .checkbox(&mut separate, tr!("time_estimates.different_wait_after_final_coat"))
            .changed()
        {
            step.final_drying_hours = separate.then_some(step.drying_hours);
        }
        if let Some(hours) = &mut step.final_drying_hours {
            table.row(ui, (key, "final_wait"), |column, ui| {
                if column == 0 {
                    ui.text_label(tr!("time_estimates.final_wait"));
                } else {
                    wait_input(ui, hours);
                }
            });
        }
        let product = products.iter().find(|product| Some(product.id) == step.product_id);
        let (tint, strength, sheen) = product.map_or_else(|| stage.preset(), |p| p.visual_preset());
        let visual = product.map_or_else(Default::default, |p| p.appearance);
        for (row, label) in [
            tr!("finish_settings.appearance_color"),
            tr!("finish_settings.coat_strength"),
            tr!("finish_settings.sheen"),
        ].into_iter().enumerate() {
            table.row(ui, (key, "appearance", row), |column, ui| {
                if column == 0 {
                    ui.text_label(label);
                } else {
                    match row {
                        0 => finish_settings::tint_input(ui, &mut step.appearance.tint, visual.tint.or(tint)),
                        1 => finish_settings::strength_input(ui, &mut step.appearance.strength, visual.strength.unwrap_or(strength)),
                        _ => finish_settings::sheen_input(ui, &mut step.appearance.sheen, visual.sheen.unwrap_or(sheen)),
                    }
                }
            });
        }
    });
}

/// Where a sanding and finishing editor is shown. Each place remembers its own
/// disclosures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TreatmentKeys {
    /// Device defaults in Settings.
    Settings,
    /// The selected objects in Properties.
    Entity,
    /// The selected objects in the Estimate stage.
    Estimate,
}

impl TreatmentKeys {
    fn keys(self) -> [&'static str; 5] {
        match self {
            Self::Settings => [
                "settings/treatment/sanding",
                "settings/treatment/finishing",
                "settings/treatment/pre_stain",
                "settings/treatment/stain",
                "settings/treatment/varnish",
            ],
            Self::Entity => [
                "entity/treatment/sanding",
                "entity/treatment/finishing",
                "entity/treatment/pre_stain",
                "entity/treatment/stain",
                "entity/treatment/varnish",
            ],
            Self::Estimate => [
                "estimate/treatment/sanding",
                "estimate/treatment/finishing",
                "estimate/treatment/pre_stain",
                "estimate/treatment/stain",
                "estimate/treatment/varnish",
            ],
        }
    }
}

/// Shared editor for device defaults and document-owned object configurations.
pub(super) fn treatment_controls(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    keys: TreatmentKeys,
    products: &[finish_settings::Finish],
    filters: &mut std::collections::BTreeMap<String, String>,
) {
    let colors = Palette::for_ui(ui);
    let keys = keys.keys();
    sidebar::inspector_section(ui, tr!("time_estimates.sanding"), keys[0], false, |ui| {
        settings.sanitize();
        let mut remove = None;
        let mut swap = None;
        for i in 0..settings.sanding_grits.len() {
            let mut grit = settings.sanding_grits[i];
            let alias = format!("{}/grit/{grit}", keys[0]);
            let section_key = sidebar::item_section_key(ui.ctx(), &alias);
            if sidebar::inspector_section_with_remove(
                ui,
                &tr!("time_estimates.grit_2", grit = grit),
                &section_key,
                |ui| {
                    ui.checkbox(&mut settings.sanding[i].enabled, tr!("finish_settings.apply_step"));
                    let mut table = InspectorTable::new(
                        ui.available_width(),
                        [Column::flex(0.4), Column::flex(0.6)],
                    )
                    .centered();
                    for (row, label) in [tr!("time_estimates.grit_3"), tr!("time_estimates.minutes_m2"), tr!("time_estimates.between_coats")]
                        .into_iter()
                        .enumerate()
                    {
                        table.row(ui, ("sanding", row), |column, ui| {
                            if column == 0 {
                                ui.text_label(label);
                            } else {
                                match row {
                                    0 => {
                                        ui.add(
                                            egui::DragValue::new(&mut grit)
                                                .range(1..=u32::MAX)
                                                .speed(1.),
                                        )
                                        .on_hover_text(tr!("time_estimates.enter_any_positive_grit_number_including_values_above"));
                                    }
                                    1 => {
                                        ui.add_enabled_ui(settings.sanding[i].enabled, |ui| {
                                            rate_input(ui, &mut settings.sanding[i].minutes_per_m2);
                                        });
                                }
                                _ => {
                                    ui.checkbox(&mut settings.sanding_after_varnish[i], "")
                                        .on_hover_text(tr!("time_estimates.between_varnish_coats_sand_after_each_coat_except"));
                                }
                            }
                        }
                    });
                    }
                    ui.horizontal(|ui| {
                        if ui.add_enabled(i > 0, egui::Button::new("↑"))
                            .on_hover_text(tr!("finish_settings.move_sanding_up")).clicked()
                        {
                            swap = Some((i, i - 1));
                        }
                        if ui.add_enabled(i + 1 < settings.sanding_grits.len(), egui::Button::new("↓"))
                            .on_hover_text(tr!("finish_settings.move_sanding_down")).clicked()
                        {
                            swap = Some((i, i + 1));
                        }
                    });
                },
            ) {
                remove = Some(i);
            }
            if !settings
                .sanding_grits
                .iter()
                .enumerate()
                .any(|(j, value)| j != i && *value == grit)
            {
                if settings.sanding_grits[i] != grit {
                    sidebar::rename_item_section(
                        ui.ctx(),
                        &alias,
                        &format!("{}/grit/{grit}", keys[0]),
                    );
                    settings.sanding_grits[i] = grit;
                }
            }
        }
        if let Some(i) = remove {
            settings.sanding_grits.remove(i);
            settings.sanding.remove(i);
            settings.sanding_after_varnish.remove(i);
        } else if let Some((i, j)) = swap {
            settings.sanding_grits.swap(i, j);
            settings.sanding.swap(i, j);
            settings.sanding_after_varnish.swap(i, j);
        }
        if ui
            .add_sized(
                egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                egui::Button::new(tr!("time_estimates.add_grit")),
            )
            .clicked()
        {
            let mut grit = settings
                .sanding_grits
                .iter()
                .copied()
                .max()
                .unwrap_or(0)
                .saturating_add(80)
                .max(1);
            if settings.sanding_grits.contains(&grit) {
                grit = (1..=u32::MAX)
                    .find(|value| !settings.sanding_grits.contains(value))
                    .unwrap_or(1);
            }
            settings.sanding_grits.push(grit);
            settings.sanding.push(Step {
                enabled: true,
                ..Step::default()
            });
            settings.sanding_after_varnish.push(false);
        }
        ui.text_label(
            RichText::new(
                tr!("time_estimates.between_coats_applies_to_varnish_only_enable_varnish"),
            )
            .small()
            .color(colors.muted),
        );
    });
    ui.add_space(8.);
    sidebar::inspector_section(ui, tr!("time_estimates.finishing"), keys[1], false, |ui| {
        let wait = tr!("time_estimates.wait_per_coat");
        for (title, wait_label, key, step, stage) in [
            (
                tr!("time_estimates.pre_stain"),
                tr!("time_estimates.soak_per_coat"),
                keys[2],
                &mut settings.pre_stain,
                finish_settings::FinishType::PreStain,
            ),
            (tr!("time_estimates.stain"), wait, keys[3], &mut settings.stain, finish_settings::FinishType::Stain),
            (tr!("time_estimates.varnish"), wait, keys[4], &mut settings.varnish, finish_settings::FinishType::Varnish),
        ] {
            finish_controls(
                ui,
                title,
                wait_label,
                key,
                step,
                products,
                filters.entry(key.into()).or_default(),
                stage,
            );
        }
        ui.text_weak(tr!("finish_settings.viewport_preview_help"));
    });
    ui.add_space(8.);
    settings.sanitize();
}

/// Only the inputs needed for a report cross the worker boundary; no history,
/// rendering resources or account state is copied.
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct PdfInput {
    name: String,
    model: std::sync::Arc<Model>,
    selected: BTreeSet<u64>,
    display: benchup_core::DisplaySettings,
    settings: Settings,
    joinery_rates: JoineryRates,
    #[serde(default)]
    router_rates: RouterRates,
    #[serde(default)]
    cutting_rates: CuttingRates,
    stock: stock_settings::Settings,
    layout: crate::cutting_layout::Settings,
}
impl PdfInput {
    pub(super) fn render(self) -> Result<Vec<u8>, String> {
        let mut app = BenchUpApp::with_document(Document {
            name: self.name, model: std::sync::Arc::unwrap_or_clone(self.model), display: self.display,
            ..Default::default()
        }, None, false);
        app.selected = self.selected;
        app.time_estimates = self.settings;
        app.joinery_rates = self.joinery_rates;
        app.router_rates = self.router_rates;
        app.cutting_rates = self.cutting_rates;
        app.general_settings.stock = self.stock;
        app.project.cutting_plan_layout = self.layout;
        crate::estimate_pdf::render(&app.time_estimate_report())
    }
}

impl BenchUpApp {
    /// The estimate for `scope`; an empty scope covers every visible part. Joinery and
    /// router work always cover the whole project.
    pub(super) fn estimate_breakdown(&mut self, scope: &BTreeSet<u64>) -> Breakdown {
        let model = &self.doc.model;
        let area = self.estimate_cache.area(model, scope, &self.general_settings.stock);
        let (cutting, cutting_issue) =
            match self.estimate_cache.cutting(model, scope, self.project.cutting_plan_layout) {
                Ok(rows) => (rows.clone(), None),
                Err(message) => (Vec::new(), Some(message.clone())),
            };
        let areas = &self.estimate_cache.area.as_ref().unwrap().1;
        let time = time_breakdown(
            model,
            areas,
            &self.time_estimates,
            &self.joinery_rates,
            &self.router_rates,
            cutting,
            &self.cutting_rates,
        );
        let finishes = finishing_costs(model, areas, &self.time_estimates, &self.general_settings.stock.finishes);
        let mut task_objects = BTreeMap::<Task, BTreeSet<u64>>::new();
        for (id, task, _) in treatment_tasks(model, areas, &self.time_estimates) {
            task_objects.entry(task).or_default().insert(id);
        }
        let glue_area = self.estimate_cache.glue_area(model, scope);
        let catalog = &self.general_settings.stock;
        let (wood, skipped, stock_issue) =
            match self.estimate_cache.materials(model, scope, self.project.cutting_plan_layout) {
                Ok(plan) => (
                    plan.requirements
                        .iter()
                        .map(|required| WoodCost {
                            name: required.material.name.clone(),
                            quantity: required.quantity,
                            price: catalog.wood_price(required.material_id, &required.material),
                            excluded: required.excluded,
                            objects: required.objects.clone(),
                        })
                        .collect(),
                    plan.skipped,
                    None,
                ),
                Err(message) => (Vec::new(), 0, Some(message.clone())),
            };
        Breakdown { time, wood, finishes, task_objects, area, glue_area, skipped, stock_issue, cutting_issue }
    }

    pub(super) fn export_time_estimates(&mut self, ctx: &egui::Context) {
        if self.project.blocked() {
            return;
        }
        self.queue_pdf_export(ctx, pdf_export::Kind::Estimates);
    }

    pub(super) fn estimate_pdf_input(&mut self, ctx: &egui::Context) -> PdfInput {
        self.document_revision(ctx);
        PdfInput {
            name: self.doc.name.clone(), model: self.document_model.shared(),
            selected: self.estimate_parts(), display: self.doc.display.clone(),
            settings: self.time_estimates.clone(), joinery_rates: self.joinery_rates.clone(),
            router_rates: self.router_rates,
            cutting_rates: self.cutting_rates,
            stock: self.general_settings.stock.clone(), layout: self.project.cutting_plan_layout,
        }
    }

    fn time_estimate_report(&mut self) -> crate::estimate_pdf::Report {
        use crate::estimate_pdf::{Group, Report};
        let area = self.estimate_cache.area(
            &self.doc.model,
            &self.selected,
            &self.general_settings.stock,
        );
        let cutting = self
            .estimate_cache
            .cutting(&self.doc.model, &self.selected, self.project.cutting_plan_layout)
            .clone()
            .unwrap_or_default();
        let areas = &self.estimate_cache.area.as_ref().unwrap().1;
        let time = time_breakdown(
            &self.doc.model,
            areas,
            &self.time_estimates,
            &self.joinery_rates,
            &self.router_rates,
            cutting,
            &self.cutting_rates,
        );
        let finishes = finishing_costs(
            &self.doc.model,
            areas,
            &self.time_estimates,
            &self.general_settings.stock.finishes,
        );
        let duration = &time.duration;
        let catalog = &self.general_settings.stock;
        let mut total: f64 = finishes.iter().filter_map(|cost| cost.amount).sum();
        let mut partial = finishes.iter().any(|cost| cost.amount.is_none());
        let mut report = Report {
            name: self.doc.name.clone(),
            currency: currency::code(&catalog.currency).into(),
            tasks: (time.cutting_work > 0.)
                .then(|| [tr!("estimate_stage.cutting").into(), format_minutes(time.cutting_work), format_minutes(0.)])
                .into_iter()
                .chain(time
                .has_joints()
                .then(|| {
                    [
                        tr!("time_estimates.joinery_whole_project_2").into(),
                        format_minutes(time.joinery_work),
                        format_minutes(0.),
                    ]
                }))
                .chain(time.has_routes().then(|| [
                    tr!("time_estimates.router_task").into(), format_minutes(time.router_work), format_minutes(0.),
                ]))
                .chain(time.finishing.iter().map(|(task, duration, count)| {
                    [
                        tr!("time_estimates.objects", count = *count, title = task.label()),
                        format_minutes(duration.work),
                        format_minutes(duration.wait),
                    ]
                }))
                .collect(),
            joinery: time
                .joinery
                .iter()
                .filter(|row| row.count > 0)
                .map(|row| {
                    [
                        row.kind.label().into(),
                        row.count.to_string(),
                        row.minutes_per_joint.to_string(),
                        format_minutes(row.work_minutes()),
                    ]
                })
                .collect(),
            totals: [
                format_minutes(duration.work + duration.wait),
                format_minutes(duration.work),
                format_minutes(duration.wait),
            ],
            ..Default::default()
        };
        report.notes.push(tr!("time_estimates.wood_surfaces_finishing_applies_only_to_objects_assigned",
            self.doc.display.units.format_area(area), if self.selected.is_empty() { tr!("time_estimates.visible") } else { tr!("time_estimates.selected") }));
        if time.cutting_work > 0. {
            report.notes.push(tr!(
                "estimate_stage.cutting_report_note",
                setup = self.cutting_rates.setup_minutes,
                rate = self.cutting_rates.minutes_per_cut,
            ));
        }
        if time.has_routes() {
            report.notes.push(tr!("time_estimates.router_report_note",
                setup = self.router_rates.setup_minutes, rate = self.router_rates.minutes_per_meter));
        }
        report.notes.push(tr!(
            "time_estimates.joinery_whole_project_3",
            JOINERY_SCOPE = joinery_scope(),
            JOINERY_ALLOWANCE_NOTE = joinery_allowance_note(),
        ));
        report.notes.push(tr!("time_estimates.kerf_rotation_stock_uses_each_part_s_full",
            kerf_text(self.project.cutting_plan_layout.kerf_mm),
            if self.project.cutting_plan_layout.allow_rotation { tr!("time_estimates.rotation_on") } else { tr!("time_estimates.rotation_off") }));
        report.notes.push(tr!("time_estimates.finishes_whole_containers_purchased_surface_area_and_coats").into());
        match self.estimate_cache.materials(
            &self.doc.model,
            &self.selected,
            self.project.cutting_plan_layout,
        ) {
            Ok(plan) => {
                partial |= plan.skipped > 0;
                if plan.skipped > 0 {
                    report.notes.push(tr!(
                        "time_estimates.estimate_incomplete_items_omitted",
                        count = plan.skipped
                    ));
                }
                let mut group = Group {
                    title: tr!("time_estimates.wood_stock").into(),
                    rows: Vec::new(),
                };
                for required in &plan.requirements {
                    let price = catalog.wood_price(required.material_id, &required.material);
                    total += required.quantity as f64 * price.unwrap_or(0.);
                    partial |= price.is_none() || required.excluded > 0;
                    let mut item = required.material.name.clone();
                    if price.is_none() {
                        item.push_str(tr!("time_estimates.price_unavailable_add_a_price_in_settings_material"));
                    }
                    if required.excluded > 0 {
                        item.push_str(&tr!(
                            "time_estimates.cuts_excluded_note",
                            count = required.excluded
                        ));
                    }
                    group.rows.push([
                        item,
                        tr!("cutting_view.sheet_count", count = required.quantity),
                        price
                            .map(|value| currency::format_value(&catalog.currency, value))
                            .unwrap_or_else(|| tr!("time_estimates.unavailable").into()),
                        price
                            .map(|value| {
                                currency::format_value(
                                    &catalog.currency,
                                    required.quantity as f64 * value,
                                )
                            })
                            .unwrap_or_else(|| tr!("time_estimates.unavailable").into()),
                    ]);
                }
                if !group.rows.is_empty() {
                    report.costs.push(group);
                }
            }
            Err(message) => {
                partial = true;
                report.notes.push(tr!("time_estimates.no_stock_estimate_yet_assign_stock_materials_to", message = message));
            }
        }
        for kind in finish_settings::FinishType::ALL
            .into_iter()
            .map(Some)
            .chain([None])
        {
            let mut group = Group {
                title: kind
                    .map_or(tr!("time_estimates.unresolved_finishing_products"), |kind| kind.label())
                    .into(),
                rows: Vec::new(),
            };
            for cost in finishes.iter().filter(|cost| cost.kind == kind) {
                let mut item = cost.name.clone();
                if let Some(product) = cost
                    .product_id
                    .and_then(|id| catalog.finishes.iter().find(|product| product.id == id))
                {
                    item.push_str(&tr!(
                        "time_estimates.container",
                        product.container_size,
                        product.container_unit.label()
                    ));
                    if let Some(coverage) = product.coverage_m2_per_container {
                        item.push_str(&tr!("time_estimates.coverage_m2_per_container_per_coat", coverage = coverage));
                    }
                }
                if let Some(issue) = cost.issue {
                    item.push_str(&tr!("time_estimates.product_issue", issue = issue));
                }
                group.rows.push([
                    item,
                    cost.containers
                        .map(|value| tr!("time_estimates.containers", count = value))
                        .unwrap_or_else(|| tr!("time_estimates.unknown").into()),
                    cost.price
                        .map(|value| currency::format_value(&catalog.currency, value))
                        .unwrap_or_else(|| tr!("time_estimates.unavailable").into()),
                    cost.amount
                        .map(|value| currency::format_value(&catalog.currency, value))
                        .unwrap_or_else(|| tr!("time_estimates.unavailable").into()),
                ]);
            }
            if !group.rows.is_empty() {
                report.costs.push(group);
            }
        }
        report.notes.push(tr!("wood_glue.estimate_note", area = glue_area_value(
            self.estimate_cache.glue_area(&self.doc.model, &self.selected)
        )));
        if area <= 0. {
            report.notes.push(
                tr!("time_estimates.no_visible_surfaces_with_assigned_wood_materials_in").into(),
            );
        } else if time.finishing.is_empty() {
            report.notes.push(tr!("time_estimates.no_treatment_tasks_enabled_choose_sanding_grits_or").into());
        }
        report.summary = [
            if report.costs.is_empty() && partial {
                tr!("time_estimates.unavailable").into()
            } else {
                format!(
                    "{} {}{}",
                    report.currency,
                    currency::format_value(&catalog.currency, total),
                    if partial { tr!("time_estimates.partial") } else { "" }
                )
            },
            format_minutes(duration.work),
            format_minutes(duration.wait),
        ];
        if partial {
            report.notes.insert(0, tr!("time_estimates.estimate_incomplete_the_priced_subtotal_excludes_items_with").into());
        }
        report
    }

    pub(super) fn apply_materials_to_children(&mut self, ctx: &egui::Context) {
        if self.doc.model.selection_locked(&self.selected) {
            return;
        }
        let parents: std::collections::BTreeMap<_, _> = self
            .doc
            .model
            .objects
            .values()
            .flat_map(|object| object.entities.iter().map(move |id| (*id, object.id)))
            .collect();
        // Snapshot every source before editing. For nested selections the nearest
        // selected ancestor wins, and selected objects retain their own settings.
        let updates: Vec<_> = self
            .doc
            .model
            .objects
            .keys()
            .filter_map(|id| {
                if self.selected.contains(id) {
                    return None;
                }
                let mut ancestor = parents.get(id).copied();
                while let Some(parent) = ancestor {
                    if self.selected.contains(&parent) {
                        let source = &self.doc.model.objects[&parent];
                        return Some((
                            *id,
                            source.stock_material_id,
                            source.stock_material.clone(),
                            source
                                .surface_treatment_override()
                                .unwrap_or(&self.time_estimates)
                                .clone(),
                        ));
                    }
                    ancestor = parents.get(&parent).copied();
                }
                None
            })
            .collect();
        let before = self.doc.model.clone();
        for (id, material_id, material, treatment) in updates {
            let object = self.doc.model.objects.get_mut(&id).unwrap();
            object.stock_material_id = material_id;
            object.stock_material = material;
            object.surface_treatment = treatment;
            object.surface_treatment_customized = true;
        }
        if self.doc.model != before {
            self.finish_edit(tr!("time_estimates.apply_materials_to_children"), before, ctx);
        }
    }

    /// The sanding and finishing editor for the selected objects with wood. Returns
    /// whether there were any to edit.
    pub(super) fn surface_treatment_info(&mut self, ui: &mut egui::Ui, keys: TreatmentKeys) -> bool {
        // Unassigned imported assemblies have no wood treatment to display.
        // Avoid constructing a parent entry for every piece of mesh geometry.
        if self.doc.model.objects.values().all(|object| object.stock_material_id.is_none() && object.stock_material.is_none()) {return false;}
        let parents: std::collections::BTreeMap<_, _> = self
            .doc
            .model
            .objects
            .values()
            .flat_map(|object| object.entities.iter().map(move |id| (*id, object.id)))
            .collect();
        let objects: Vec<_> = self
            .doc
            .model
            .expand_entities(&self.selected)
            .into_iter()
            .filter(|id| self.doc.model.objects.contains_key(id))
            .filter(|&id| {
                std::iter::successors(Some(id), |id| parents.get(id).copied()).any(|id| {
                    self.doc.model.objects.get(&id).is_some_and(|object| {
                        object.stock_material_id.is_some() || object.stock_material.is_some()
                    })
                })
            })
            .collect();
        let Some(first) = objects.first() else {
            return false;
        };
        let effective = |id: &u64| {
            self.doc.model.objects[id]
                .surface_treatment_override()
                .unwrap_or(&self.time_estimates)
                .clone()
        };
        let mut settings = effective(first);
        let original = settings.clone();
        let mixed = objects.iter().any(|id| effective(id) != original);
        let all_defaults = objects.iter().all(|id| {
            self.doc.model.objects[id]
                .surface_treatment_override()
                .is_none()
        });
        if mixed {
            ui.text_weak(tr!("time_estimates.mixed_sanding_and_finishing_settings_changes_apply_to"));
        }
        let mut reset = false;
        let mut apply_children = false;
        let has_children = self.selected.iter().any(|id| {
            self.doc.model.objects.get(id).is_some_and(|object| {
                self.doc
                    .model
                    .expand_entities(&object.entities)
                    .iter()
                    .any(|child| self.doc.model.objects.contains_key(child))
            })
        });
        ui.add_enabled_ui(!self.doc.model.selection_locked(&self.selected), |ui| {
            treatment_controls(
                ui,
                &mut settings,
                keys,
                &self.general_settings.stock.finishes,
                &mut self.finish_product_filters,
            );
            apply_children = ui
                .add_enabled(has_children, egui::Button::new(tr!("time_estimates.apply_to_all_children"))
                    .min_size(egui::vec2(ui.available_width(), ui.spacing().interact_size.y)))
                .on_hover_text(tr!("time_estimates.copy_each_selected_object_s_stock_material_sanding"))
                .clicked();
            reset = ui
                .add_enabled(!all_defaults, egui::Button::new(tr!("time_estimates.revert_to_defaults"))
                    .min_size(egui::vec2(ui.available_width(), ui.spacing().interact_size.y)))
                .on_hover_text(tr!("time_estimates.restore_sanding_and_finishing_defaults_from_settings_for"))
                .clicked();
        });
        if reset || settings != original {
            let before = self.doc.model.clone();
            for id in objects {
                let object = self.doc.model.objects.get_mut(&id).unwrap();
                if reset {
                    object.surface_treatment = Settings::default();
                    object.surface_treatment_customized = false;
                } else {
                    let mut target = object
                        .surface_treatment_override()
                        .unwrap_or(&self.time_estimates)
                        .clone();
                    apply_treatment_changes(&mut target, &original, &settings);
                    object.surface_treatment = target;
                    object.surface_treatment_customized = true;
                }
            }
            self.finish_edit(tr!("time_estimates.change_sanding_and_finishing"), before, ui.ctx());
        }
        if apply_children {
            self.apply_materials_to_children(ui.ctx());
        }
        true
    }

}

#[cfg(test)]
#[path = "time_estimates_tests.rs"]
mod tests;
