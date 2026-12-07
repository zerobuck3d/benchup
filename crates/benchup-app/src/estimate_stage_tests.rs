use super::*;
use crate::test_ui::ContextExt as _;
use benchup_core::connections::{Connection, ConnectionOperation};
use benchup_core::joinery::{JointKind, JointSettings};
use eframe::App as _;
use estimate_pricing::{Pricing, Rounding};

fn blank(size: DVec3) -> Model {
    let mut model = Model::default();
    let corners = [
        DVec3::ZERO,
        DVec3::X * size.x,
        DVec3::new(size.x, size.y, 0.),
        DVec3::Y * size.y,
    ];
    for i in 0..4 {
        model.add_edge(corners[i], corners[(i + 1) % 4]).unwrap();
    }
    let face = *model.faces.keys().next().unwrap();
    let normal = benchup_core::faces::plane(&model, &model.faces[&face].vertices)
        .unwrap()
        .normal;
    model.push_pull(face, size.z / normal.z).unwrap();
    model
}

fn oak() -> stock_settings::Stock {
    stock_settings::Stock {
        name: "Oak board".into(),
        thickness_mm: 20.,
        width_mm: 400.,
        length_mm: 2400.,
        price: 30.,
        ..Default::default()
    }
}

struct Bench {
    top: u64,
    shelf: u64,
}

/// A priced oak top and shelf joined by a half lap.
fn bench() -> (BenchUpApp, Bench) {
    let stock = oak();
    let mut app = BenchUpApp::with_document(Document::default(), None, true);
    let model = &mut app.doc.model;
    model.stock_materials.insert(stock.id, stock.definition());
    let mut board = |size: DVec3, offset: DVec3, name: &str| {
        let entities = model.paste_entities(&blank(size), offset);
        let id = model.make_object(&entities, false, name).unwrap();
        model.objects.get_mut(&id).unwrap().stock_material_id = Some(stock.id);
        id
    };
    let top = board(DVec3::new(0.9, 0.35, 0.02), DVec3::new(0., 0., 0.5), "Top");
    let shelf = board(DVec3::new(0.7, 0.25, 0.02), DVec3::new(0., 0., 0.2), "Shelf");
    model.connections.insert(
        9000,
        Connection {
            members: [top, shelf],
            entry_face: None,
            operation: ConnectionOperation::Joinery(JointSettings {
                kind: JointKind::HalfLap,
                ..Default::default()
            }),
        },
    );
    app.general_settings.stock.wood = vec![stock];
    app.general_settings.stock.currency = "EUR".into();
    (app, Bench { top, shelf })
}

#[derive(Default)]
struct Storage(std::collections::BTreeMap<String, String>);

impl eframe::Storage for Storage {
    fn get_string(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }
    fn set_string(&mut self, key: &str, value: String) {
        self.0.insert(key.into(), value);
    }
    fn remove_string(&mut self, key: &str) {
        self.0.remove(key);
    }
    fn flush(&mut self) {}
}

struct Stage {
    ctx: egui::Context,
    app: BenchUpApp,
    time: f64,
    size: egui::Vec2,
}

fn context() -> egui::Context {
    let ctx = egui::Context::default();
    apply(&ctx);
    ctx.all_styles_mut(|style| {
        style.animation_time = 0.;
        style.scroll_animation = egui::style::ScrollAnimation::none();
    });
    ctx
}

impl Stage {
    fn new(app: BenchUpApp) -> Self {
        Self::with_context(context(), app)
    }

    fn with_context(ctx: egui::Context, mut app: BenchUpApp) -> Self {
        app.main_section = MainSection::Estimate;
        let mut stage = Self { ctx, app, time: 0., size: egui::vec2(1440., 1600.) };
        // Centred table rows settle after they have been measured once.
        for _ in 0..3 {
            stage.frame(vec![]);
        }
        // Fixtures edit the model directly; only what the stage does afterwards counts.
        stage.app.project.modified = false;
        stage.app.dirty_since = None;
        stage
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        self.time += 0.01;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        let mut output = self
            .ctx
            .run_test_ui(input, |ui| app.ui(ui, &mut eframe::Frame::_new_kittest()));
        output.textures_delta.clear();
        output
    }

    /// The preferences the last frame captured. Each frame saves its changes; the test
    /// frames have no storage, so they are saved here, and nothing is left to save.
    fn saved_preferences(&mut self) -> Storage {
        let mut storage = Storage::default();
        self.app.save_inspector_preferences(&mut storage);
        let mut current = Storage::default();
        let ctx = self.ctx.clone();
        self.app.persist_inspector_changes(&ctx, Some(&mut current), false);
        assert!(current.0.is_empty(), "the last frame already recorded every change");
        storage
    }

    /// Presses at `from`, moves to `to` and releases there, as when dragging a section.
    fn drag(&mut self, from: Pos2, to: Pos2) {
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![egui::Event::PointerMoved(from), button(from, true)]);
        self.frame(vec![egui::Event::PointerMoved(to)]);
        self.frame(vec![]);
        self.frame(vec![button(to, false)]);
        self.frame(vec![]);
    }

    fn click(&mut self, pos: Pos2, modifiers: egui::Modifiers) -> egui::FullOutput {
        for pressed in [true, false] {
            self.frame(vec![
                egui::Event::ModifiersChanged(modifiers),
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers,
                },
            ]);
        }
        self.frame(vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)])
    }
}

/// The positions of every text shape that reads exactly `label`, in paint order.
fn texts(output: &egui::FullOutput, label: &str) -> Vec<Pos2> {
    fn visit(shape: &egui::Shape, label: &str, found: &mut Vec<Pos2>) {
        match shape {
            egui::Shape::Text(text) if text.galley.job.text == label => {
                found.push(text.pos + text.galley.rect.center().to_vec2());
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| visit(shape, label, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for shape in &output.shapes {
        visit(&shape.shape, label, &mut found);
    }
    found
}

fn find_text(output: &egui::FullOutput, label: &str) -> Option<Pos2> {
    texts(output, label).into_iter().next()
}

/// The stage's sidebar widths, which share Design's.
fn side_widths(available: f32, left: Option<f32>, right: Option<f32>) -> [f32; 2] {
    sidebar::stage_side_widths(available, CENTRE_MIN_WIDTH, left, right)
}

/// Where the centre of the stage starts.
fn centre_left(app: &BenchUpApp) -> f32 {
    side_widths(1440., Some(app.left_inspector_width), Some(app.inspector_width))[0]
}

#[test]
fn the_estimate_stage_is_enabled_and_restored_like_the_other_stages() {
    assert!(MainSection::Estimate.enabled());
    let ctx = egui::Context::default();
    let mut storage = Storage::default();
    let mut app = BenchUpApp::with_document(Document::default(), None, true);
    app.main_section = MainSection::Estimate;
    app.persist_inspector_changes(&ctx, Some(&mut storage), false);
    let mut restored = BenchUpApp::with_document(Document::default(), None, true);
    restored.restore_inspector_preferences(&ctx, Some(&storage));
    assert_eq!(restored.main_section, MainSection::Estimate);
}

#[test]
fn the_stage_shows_categories_breakdown_and_summary_in_three_panels() {
    let (app, _) = bench();
    let mut stage = Stage::new(app);
    let output = stage.frame(vec![]);
    let lead = find_text(&output, tr!("estimate_stage.lead")).expect("breakdown lead");
    let breakdown = find_text(&output, tr!("estimate_stage.breakdown")).expect("category list");
    let summary = find_text(&output, tr!("cutting_view.summary")).expect("summary");
    assert!(breakdown.x < lead.x && lead.x < summary.x, "{breakdown:?} {lead:?} {summary:?}");
    // Every category is listed on the left and has a section in the centre.
    let centre = centre_left(&stage.app);
    for category in Category::ALL {
        let found = texts(&output, category.label());
        assert!(found.iter().any(|pos| pos.x < centre), "{} in the list", category.label());
        assert!(found.iter().any(|pos| pos.x > centre && pos.x < summary.x), "{} in the centre", category.label());
    }
    // One oak board covers both parts; the joint uses the half-lap allowance.
    assert!(find_text(&output, "Oak board").is_some());
    // Stock is counted in sheets; pieces are the cut parts.
    assert!(find_text(&output, &tr!("cutting_view.sheet_count", count = 1)).is_some());
    assert!(find_text(&output, &tr!("common.pieces", count = 1)).is_none());
    assert!(find_text(&output, &tr!("estimate_pricing.cost_in", currency = "EUR")).is_some());
    assert!(
        texts(&output, tr!("estimate_pricing.cost")).iter().all(|pos| {
            pos.x < centre
                || pos.x > 1440. - side_widths(1440., Some(stage.app.left_inspector_width), Some(stage.app.inspector_width))[1]
        }),
        "cost headers name the currency"
    );
    // A compact scope control replaces the long radios and the scope sentence.
    for label in [tr!("estimate_stage.scope_whole"), tr!("estimate_stage.scope_selection")] {
        assert!(find_text(&output, label).is_some(), "missing {label}");
    }
    for label in [tr!("projects.whole_project_visible_only"), tr!("estimate_stage.scope_all")] {
        assert!(find_text(&output, label).is_none(), "{label} moved to the hover text");
    }
    // The allowances live in Workshop rates on the right, not in the breakdown.
    let right = 1440. - side_widths(1440., Some(stage.app.left_inspector_width), Some(stage.app.inspector_width))[1];
    for label in [
        tr!("estimate_stage.cutting_setup"),
        tr!("estimate_stage.minutes_per_cut"),
        tr!("time_estimates.router_setup"),
        tr!("time_estimates.router_rate"),
    ] {
        let found = texts(&output, label);
        assert!(!found.is_empty() && found.iter().all(|pos| pos.x > right), "{label} in Workshop rates");
    }
    // They are grouped under Cutting and Router headings, which name the work they time.
    let in_right = |label: &str| {
        texts(&output, label).into_iter().find(|pos| pos.x > right).unwrap_or_else(|| panic!("{label} on the right")).y
    };
    let rows = [
        Category::Cutting.label(),
        tr!("estimate_stage.cutting_setup"),
        tr!("estimate_stage.minutes_per_cut"),
        Category::Router.label(),
        tr!("time_estimates.router_setup"),
        tr!("time_estimates.router_rate"),
    ]
    .map(in_right);
    assert!(rows.windows(2).all(|pair| pair[0] < pair[1]), "{rows:?}");
    // Categories without work or amounts show a dash in the list.
    for category in [Category::Router, Category::Sanding, Category::Finishing] {
        let row = texts(&output, category.label()).into_iter().find(|pos| pos.x < centre).unwrap();
        assert!(
            texts(&output, "—").iter().any(|pos| pos.x < centre && (pos.y - row.y).abs() < 20.),
            "{} shows a dash: {row:?} {:?}",
            category.label(),
            texts(&output, "—")
        );
    }
    assert!(!texts(&output, "30.00").is_empty(), "the board price");
    assert!(find_text(&output, JointKind::HalfLap.label()).is_some());
    assert!(!texts(&output, "8 min").is_empty(), "the half-lap time");
    for label in [tr!("app.generate_time_cost_estimates"), tr!("client_quote.generate"), tr!("estimate_stage.sanding_and_finishing")] {
        assert!(find_text(&output, label).is_some(), "missing {label}");
    }
    // The client quote is the primary export, placed last.
    let estimates = find_text(&output, tr!("app.generate_time_cost_estimates")).unwrap();
    let quote = find_text(&output, tr!("client_quote.generate")).unwrap();
    assert!(estimates.y < quote.y);
    // The list is an index of categories; the totals live in the cards and the right panel.
    for label in [tr!("estimate_pricing.cost"), tr!("cutting_view.total")] {
        assert!(texts(&output, label).iter().all(|pos| pos.x > centre), "{label} left the list");
    }
    assert!(!stage.app.project.modified);
    assert!(stage.app.doc.history.undo_label().is_none());
}

#[test]
fn breakdown_shares_split_time_and_materials_by_category() {
    let (mut app, _) = bench();
    app.time_estimates.sanding[0].enabled = true;
    app.time_estimates.stain.enabled = true;
    for object in app.doc.model.objects.values_mut() {
        object.surface_treatment = app.time_estimates.clone();
        object.surface_treatment_customized = true;
    }
    let breakdown = app.estimate_breakdown(&BTreeSet::new());
    let shares = shares(&breakdown);
    assert_eq!(shares[Category::Materials as usize], Share { minutes: 0., supplies: 30. });
    assert_eq!(shares[Category::Joinery as usize].minutes, 8.);
    assert_eq!(shares[Category::Router as usize].minutes, 0.);
    assert!(shares[Category::Sanding as usize].minutes > 0.);
    assert!(shares[Category::Finishing as usize].minutes > 0.);
    let total: f64 = shares.iter().map(|share| share.minutes).sum();
    assert!((total - breakdown.time.duration.work).abs() < 1e-9);
    // Each treatment task knows the parts it covers, so its row can select them.
    assert!(breakdown.task_objects.values().all(|objects| objects.len() == 2));
    assert_eq!(breakdown.wood[0].objects.len(), 2);
    assert_eq!(breakdown.time.joinery[JointKind::ALL.iter().position(|k| *k == JointKind::HalfLap).unwrap()].objects.len(), 2);
}

#[test]
fn clicking_a_row_selects_its_parts_and_keeps_the_scope() {
    let (mut app, bench) = bench();
    app.selected = BTreeSet::from([bench.top]);
    let mut stage = Stage::new(app);
    assert_eq!(stage.app.estimate_parts(), BTreeSet::from([bench.top]));

    // The joint row selects both parts it joins, in the centre table.
    let output = stage.frame(vec![]);
    let joint = find_text(&output, JointKind::HalfLap.label()).expect("joint row");
    stage.click(joint, egui::Modifiers::NONE);
    assert_eq!(stage.app.selected, BTreeSet::from([bench.top, bench.shelf]));
    // The estimate still covers what was selected when the stage opened.
    assert_eq!(stage.app.estimate_parts(), BTreeSet::from([bench.top]));

    // Choosing the whole project forgets the kept selection.
    stage.app.estimate.selection = false;
    assert!(stage.app.estimate_parts().is_empty());

    // Leaving the stage forgets the kept scope, and the PDF follows the selection again.
    stage.app.estimate.selection = true;
    stage.app.main_section = MainSection::Design;
    stage.frame(vec![]);
    assert!(stage.app.project.estimate.scope.is_none());
    assert_eq!(stage.app.estimate_parts(), stage.app.selected);
    assert!(stage.app.doc.history.undo_label().is_none());
    assert!(!stage.app.project.modified);
}

#[test]
fn categories_scroll_the_breakdown_to_their_section() {
    let (app, _) = bench();
    let mut stage = Stage::new(app);
    let output = stage.frame(vec![]);
    let centre = centre_left(&stage.app);
    let finishing = tr!("time_estimates.finishing");
    let entry = texts(&output, finishing).into_iter().find(|pos| pos.x < centre).unwrap();
    stage.click(entry, egui::Modifiers::NONE);
    assert_eq!(stage.app.project.estimate.active, Some(Category::Finishing));
    assert!(stage.app.project.estimate.scroll_to.is_none(), "the centre scrolled");
    assert!(stage.app.selected.is_empty());
}

#[test]
fn scope_choice_and_sections_are_remembered_without_a_model_edit() {
    let old: sidebar::InspectorPreferences = serde_json::from_str("{}").unwrap();
    let (app, _) = bench();
    let restored_old = {
        let ctx = egui::Context::default();
        let mut storage = Storage::default();
        eframe::set_value(&mut storage, sidebar::PREFERENCE_KEY, &old);
        let mut restored = BenchUpApp::with_document(Document::default(), None, true);
        restored.restore_inspector_preferences(&ctx, Some(&storage));
        let areas = sidebar_areas(&restored);
        (restored.estimate, areas)
    };
    assert!(restored_old.0.selection, "older preferences estimate the selection");
    assert_eq!(restored_old.1, default_areas(), "older preferences use the default sidebars");

    let mut stage = Stage::new(app);
    let output = stage.frame(vec![]);
    let hands_on = tr!("time_estimates.sequential_total");
    assert!(find_text(&output, hands_on).is_some());
    stage.click(find_text(&output, tr!("cutting_view.summary")).unwrap(), egui::Modifiers::NONE);
    let output = stage.frame(vec![]);
    assert!(find_text(&output, hands_on).is_none(), "Summary collapses");
    let whole = find_text(&output, tr!("estimate_stage.scope_whole")).unwrap();
    stage.click(whole, egui::Modifiers::NONE);
    assert!(!stage.app.estimate.selection);
    // Workshop rates is a section of its own, remembered like the others.
    let output = stage.frame(vec![]);
    assert!(find_text(&output, tr!("estimate_stage.cutting_setup")).is_some());
    stage.click(find_text(&output, tr!("estimate_stage.workshop_rates")).unwrap(), egui::Modifiers::NONE);
    let output = stage.frame(vec![]);
    assert!(find_text(&output, tr!("estimate_stage.cutting_setup")).is_none(), "Workshop rates collapses");

    // Each frame captures the preferences and saves them when they change; the test
    // frame has no storage, so save what the last frame captured.
    let mut storage = Storage::default();
    stage.app.save_inspector_preferences(&mut storage);
    assert!(!stage.app.project.modified);
    assert!(stage.app.dirty_since.is_none());

    let ctx = context();
    let (mut restored, _) = bench();
    restored.restore_inspector_preferences(&ctx, Some(&storage));
    assert!(!restored.estimate.selection);
    let mut stage = Stage::with_context(ctx, restored);
    let output = stage.frame(vec![]);
    assert!(find_text(&output, tr!("cutting_view.summary")).is_some());
    assert!(find_text(&output, hands_on).is_none(), "Summary stays collapsed");
    assert!(find_text(&output, tr!("estimate_stage.workshop_rates")).is_some());
    assert!(find_text(&output, tr!("estimate_stage.cutting_setup")).is_none(), "Workshop rates stays collapsed");
}

type Areas = [Vec<Vec<EstimateSection>>; 2];

fn sidebar_areas(app: &BenchUpApp) -> Areas {
    [InspectorSide::Left, InspectorSide::Right].map(|side| app.estimate_sidebar.areas(side))
}

fn default_areas() -> Areas {
    use EstimateSection::*;
    [vec![vec![Categories]], vec![vec![Pricing, WorkshopRates, Totals, Summary, SandingFinishing]]]
}

/// The header of `section` in the left or the right sidebar.
fn header(stage: &Stage, output: &egui::FullOutput, section: EstimateSection, left: bool) -> Pos2 {
    let width = stage.size.x;
    let [left_width, right_width] =
        side_widths(width, Some(stage.app.left_inspector_width), Some(stage.app.inspector_width));
    texts(output, section.title())
        .into_iter()
        .find(|pos| if left { pos.x < left_width } else { pos.x > width - right_width })
        .unwrap_or_else(|| panic!("{section:?} is not in the {} sidebar", if left { "left" } else { "right" }))
}

#[test]
fn estimate_sections_dock_like_design_and_their_layout_is_remembered() {
    use EstimateSection::*;
    let (app, _) = bench();
    let mut stage = Stage::new(app);
    let design = stage.app.inspector_layout.saved();
    let cut_list = stage.app.cut_list_sidebar.saved();
    // The categories on the left; the pricing, rates, totals, summary, and sanding and
    // finishing on the right, in that order.
    assert_eq!(sidebar_areas(&stage.app), default_areas());
    let output = stage.frame(vec![]);
    header(&stage, &output, Categories, true);
    let right = [Pricing, WorkshopRates, Totals, Summary, SandingFinishing]
        .map(|section| header(&stage, &output, section, false));
    assert!(right.windows(2).all(|pair| pair[0].y < pair[1].y), "{right:?}");
    // The exports close the Totals section, the primary client quote last.
    let estimates = find_text(&output, tr!("app.generate_time_cost_estimates")).unwrap();
    let client = find_text(&output, tr!("client_quote.generate")).unwrap();
    assert!(right[2].y < estimates.y && estimates.y < client.y && client.y < right[3].y);

    // Drag Summary above Pricing.
    stage.drag(right[3], right[0]);
    assert_eq!(
        sidebar_areas(&stage.app),
        [vec![vec![Categories]], vec![vec![Summary, Pricing, WorkshopRates, Totals, SandingFinishing]]]
    );

    // Drag Totals to the other sidebar, under the categories; its exports go with it.
    let output = stage.frame(vec![]);
    let [left_width, right_width] =
        side_widths(1440., Some(stage.app.left_inspector_width), Some(stage.app.inspector_width));
    let totals = header(&stage, &output, Totals, false);
    stage.drag(totals, egui::pos2(left_width / 2., 1500.));
    assert_eq!(
        sidebar_areas(&stage.app),
        [vec![vec![Categories, Totals]], vec![vec![Summary, Pricing, WorkshopRates, SandingFinishing]]]
    );
    let output = stage.frame(vec![]);
    let client = find_text(&output, tr!("client_quote.generate")).unwrap();
    assert!(client.x < left_width && header(&stage, &output, Totals, true).y < client.y);

    // Drop Pricing on the bottom edge of the right sidebar to split it into a new area.
    let pricing = header(&stage, &output, Pricing, false);
    stage.drag(pricing, egui::pos2(1440. - right_width / 2., 1595.));
    let moved: Areas = [
        vec![vec![Categories, Totals]],
        vec![vec![Summary, WorkshopRates, SandingFinishing], vec![Pricing]],
    ];
    assert_eq!(sidebar_areas(&stage.app), moved);
    assert!(!stage.app.project.modified);
    assert!(stage.app.doc.history.undo_label().is_none());
    // Design's and the Cut list's sidebars keep their own layouts.
    assert_eq!(stage.app.inspector_layout.saved(), design);
    assert_eq!(stage.app.cut_list_sidebar.saved(), cut_list);

    // The layout saves without a model edit and comes back after a restart.
    let storage = stage.saved_preferences();
    assert!(!stage.app.project.modified);
    let ctx = context();
    let (mut restored, _) = bench();
    restored.restore_inspector_preferences(&ctx, Some(&storage));
    let mut restored = Stage::with_context(ctx, restored);
    assert_eq!(sidebar_areas(&restored.app), moved);
    assert_eq!(restored.app.inspector_layout.saved(), design);
    assert_eq!(restored.app.cut_list_sidebar.saved(), cut_list);
    let output = restored.frame(vec![]);
    assert!(header(&restored, &output, Categories, true).y < header(&restored, &output, Totals, true).y);
    assert!(header(&restored, &output, SandingFinishing, false).y < header(&restored, &output, Pricing, false).y);
}

#[test]
fn the_scope_control_puts_whole_project_first_and_marks_the_saved_choice() {
    let [whole, selection] = [tr!("estimate_stage.scope_whole"), tr!("estimate_stage.scope_selection")];
    for selected in [false, true] {
        let (mut app, bench) = bench();
        app.selected = BTreeSet::from([bench.top]);
        app.estimate.selection = selected;
        let mut stage = Stage::new(app);
        stage.ctx.enable_accesskit();
        let first = stage.frame(vec![]);
        let output = stage.frame(vec![]);
        // The same order and state as the Cut list, which shares the control.
        assert_eq!(
            sidebar::scope_segments(&[&first, &output]),
            [(whole.to_owned(), !selected), (selection.to_owned(), selected)]
        );
    }
}

#[test]
fn router_work_is_listed_with_its_profile_length_and_time() {
    let mut model = Model::default();
    let edge = model.add_edge(DVec3::ZERO, DVec3::X * 2.).unwrap();
    model.routes.insert(edge, benchup_core::router::Settings::default());
    let app = BenchUpApp::with_document(Document { model, ..Default::default() }, None, true);
    let mut stage = Stage::new(app);
    let output = stage.frame(vec![]);
    for label in [
        tr!("router.router"),
        tr!("time_estimates.router_setup"),
        benchup_core::router::Profile::Chamfer.label(),
        "7 min",
    ] {
        assert!(find_text(&output, label).is_some(), "missing {label}");
    }
    assert!(stage.app.doc.history.is_empty());
}

#[test]
fn the_estimate_pdf_from_the_stage_covers_the_stage_scope() {
    let (mut app, bench) = bench();
    app.selected = BTreeSet::from([bench.shelf]);
    app.main_section = MainSection::Estimate;
    app.project.estimate.scope = Some(BTreeSet::from([bench.top]));
    let ctx = egui::Context::default();
    let input = app.estimate_pdf_input(&ctx);
    let json = serde_json::to_value(&input).unwrap();
    assert_eq!(json["selected"], serde_json::json!([bench.top]));
    app.main_section = MainSection::Design;
    let json = serde_json::to_value(app.estimate_pdf_input(&ctx)).unwrap();
    assert_eq!(json["selected"], serde_json::json!([bench.shelf]));
}

fn priced(app: &mut BenchUpApp) {
    app.estimate.pricing = Pricing {
        hourly_rate: 60.,
        markup_percent: 25.,
        taxes: vec![estimate_pricing::Tax { name: "GST".into(), rate_percent: 10. }],
        rounding: Rounding::To(10),
    };
    // Keep the arithmetic to joinery; cutting has tests of its own.
    app.cutting_rates = time_estimates::CuttingRates { setup_minutes: 0., minutes_per_cut: 0. };
}

#[test]
fn totals_show_each_step_from_cost_to_the_rounded_total() {
    let (mut app, _) = bench();
    priced(&mut app);
    // 8 minutes of joinery at 60 an hour and one 30.00 board.
    let breakdown = app.estimate_breakdown(&BTreeSet::new());
    let quote = app.estimate_quote(&breakdown);
    assert_eq!((quote.labour, quote.materials, quote.cost), (8., 30., 38.));
    assert_eq!((quote.markup, quote.price), (9.5, 47.5));
    assert_eq!(quote.taxes[0].amount, 4.75);
    assert_eq!(quote.total, 50.);
    let mut stage = Stage::new(app);
    let output = stage.frame(vec![]);
    for (label, value) in [
        (tr!("estimate_pricing.cost"), "EUR 38.00"),
        (&tr!("estimate_pricing.markup_line", percent = "25"), "EUR 9.50"),
        (tr!("estimate_pricing.price_before_tax"), "EUR 47.50"),
        ("GST (10 %)", "EUR 4.75"),
        (tr!("estimate_pricing.rounding"), "EUR -2.25"),
        (tr!("cutting_view.total"), "EUR 50.00"),
    ] {
        assert!(find_text(&output, label).is_some(), "missing {label}");
        assert!(find_text(&output, value).is_some(), "missing {value} for {label}");
    }
    // The joint row prices its own labour; the table header names the currency.
    assert!(find_text(&output, "8.00").is_some());
    // The labour card shows the time alone, without repeating the amount.
    assert!(find_text(&output, "8 min").is_some());
    assert!(find_text(&output, "8 min · EUR 8.00").is_some(), "the labour line of the totals");

    // Currencies without decimals show whole amounts.
    stage.app.general_settings.stock.currency = "JPY".into();
    let output = stage.frame(vec![]);
    assert!(find_text(&output, "JPY 50").is_some());
    assert!(find_text(&output, "JPY 48").is_some(), "the price before tax");
    assert!(!stage.app.project.modified);
}

#[test]
fn without_a_tax_rate_there_is_no_tax_line() {
    let (mut app, _) = bench();
    priced(&mut app);
    app.estimate.pricing.taxes[0].rate_percent = 0.;
    app.estimate.pricing.rounding = Rounding::None;
    let mut stage = Stage::new(app);
    let output = stage.frame(vec![]);
    assert!(find_text(&output, "GST (0 %)").is_none());
    assert!(find_text(&output, tr!("estimate_pricing.rounding")).is_none());
    // Without tax, the price before tax is the total: three cards, and the
    // totals keep the line.
    let centre = centre_left(&stage.app);
    let right = 1440. - side_widths(1440., Some(stage.app.left_inspector_width), Some(stage.app.inspector_width))[1];
    let before_tax = texts(&output, tr!("estimate_pricing.price_before_tax"));
    assert!(before_tax.iter().all(|pos| pos.x < centre || pos.x > right), "no price before tax card");
    assert!(before_tax.iter().any(|pos| pos.x > right));
    // 38.00 cost with a 25 % markup.
    assert!(texts(&output, "EUR 47.50").len() >= 2, "price before tax and total");
}

#[test]
fn pricing_edits_are_remembered_without_a_model_edit_and_older_data_has_no_tax() {
    for old in ["{}", r#"{"estimate":{"selection":false}}"#] {
        let old: sidebar::InspectorPreferences = serde_json::from_str(old).unwrap();
        let ctx = egui::Context::default();
        let mut storage = Storage::default();
        eframe::set_value(&mut storage, sidebar::PREFERENCE_KEY, &old);
        let mut restored = BenchUpApp::with_document(Document::default(), None, true);
        restored.restore_inspector_preferences(&ctx, Some(&storage));
        assert_eq!(restored.estimate.pricing, Pricing::default());
        assert!(restored.estimate.pricing.quote(60., 10.).taxes.is_empty());
    }

    // Type a tax name in the stage: it is user text, kept as typed.
    let (app, _) = bench();
    let mut stage = Stage::new(app);
    let output = stage.frame(vec![]);
    let centre = centre_left(&stage.app);
    let right = 1440. - side_widths(1440., Some(stage.app.left_inspector_width), Some(stage.app.inspector_width))[1];
    let hint = texts(&output, tr!("estimate_pricing.tax"))
        .into_iter()
        .find(|pos| pos.x > right && pos.x > centre)
        .expect("the tax name field");
    stage.click(hint, egui::Modifiers::NONE);
    stage.frame(vec![egui::Event::Text("IVA".into())]);
    stage.frame(vec![]);
    assert_eq!(stage.app.estimate.pricing.taxes[0].name, "IVA");
    assert_eq!(stage.app.estimate.pricing.taxes[0].rate_percent, 0.);
    priced(&mut stage.app);
    stage.frame(vec![]);

    let mut storage = Storage::default();
    stage.app.save_inspector_preferences(&mut storage);
    assert!(!stage.app.project.modified);
    assert!(stage.app.dirty_since.is_none());
    assert!(stage.app.doc.history.undo_label().is_none());
    let mut restored = BenchUpApp::with_document(Document::default(), None, true);
    restored.restore_inspector_preferences(&egui::Context::default(), Some(&storage));
    assert_eq!(restored.estimate.pricing, stage.app.estimate.pricing);
}

#[test]
fn the_client_quote_prices_items_labour_markup_and_tax_without_workshop_times() {
    let (mut app, _) = bench();
    priced(&mut app);
    app.main_section = MainSection::Estimate;
    let quote = app.client_quote();
    assert_eq!(quote.currency, "EUR");
    assert_eq!(quote.materials, vec![["Oak board".to_owned(), tr!("cutting_view.sheet_count", count = 1), "30.00".to_owned()]]);
    assert_eq!(quote.labour, vec![[tr!("app.main_section.joinery").to_owned(), "8.00".to_owned()]]);
    let totals: Vec<_> = quote.totals.iter().map(|[label, amount]| (label.as_str(), amount.as_str())).collect();
    assert_eq!(
        totals,
        vec![
            (tr!("estimate_stage.materials_and_supplies"), "30.00"),
            (tr!("estimate_pricing.labour"), "8.00"),
            (tr!("estimate_pricing.cost"), "38.00"),
            (tr!("estimate_pricing.markup_line", percent = "25").as_str(), "9.50"),
            (tr!("estimate_pricing.price_before_tax"), "47.50"),
            ("GST (10 %)", "4.75"),
            (tr!("estimate_pricing.rounding"), "-2.25"),
            (tr!("estimate_pdf.total"), "50.00"),
        ]
    );
    // Hands-on times and the hourly rate stay in the workshop.
    let text = serde_json::to_string(&quote).unwrap();
    for internal in [format_minutes(8.), "60.00".to_owned(), tr!("estimate_pricing.per_hour").to_owned()] {
        assert!(!text.contains(&internal), "the quote shows {internal}");
    }
    // The browser export sends the quote as JSON.
    let restored: crate::estimate_pdf::ClientQuote = serde_json::from_str(&text).unwrap();
    assert_eq!(restored, quote);
    let bytes = crate::estimate_pdf::render_quote(&quote).unwrap();
    let pdf = String::from_utf8_lossy(&bytes);
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(pdf.contains("/XObject << /Logo 9 0 R >>"), "the shared header logo");
    assert!(pdf.contains("/ToUnicode"));
    assert!(!app.project.modified);
}

#[test]
fn the_client_quote_leaves_out_steps_that_do_not_apply() {
    let (mut app, _) = bench();
    let quote = app.client_quote();
    assert!(quote.labour.is_empty(), "no hourly rate, no labour lines");
    let labels: Vec<_> = quote.totals.iter().map(|[label, _]| label.as_str()).collect();
    assert_eq!(
        labels,
        [
            tr!("estimate_stage.materials_and_supplies"),
            tr!("estimate_pricing.labour"),
            tr!("estimate_pricing.cost"),
            tr!("estimate_pricing.price_before_tax"),
            tr!("estimate_pdf.total"),
        ]
    );
    assert_eq!(quote.notes, vec![tr!("client_quote.amounts_in", currency = "EUR")]);
    assert!(crate::estimate_pdf::render_quote(&quote).is_ok());
}

#[test]
fn cutting_counts_match_the_cut_list_layout_for_the_same_scope() {
    let (mut app, bench) = bench();
    let layout = app.project.cutting_plan_layout;
    for scope in [BTreeSet::new(), BTreeSet::from([bench.top])] {
        let view = cutting_view::compute(&app.doc.model, &scope, layout).unwrap();
        let breakdown = app.estimate_breakdown(&scope);
        let rows = &breakdown.time.cutting;
        assert_eq!(rows.len(), view.sections.len());
        for (row, section) in rows.iter().zip(&view.sections) {
            assert_eq!(row.name, section.material.name);
            assert_eq!(row.sheets, section.sheets());
            assert_eq!(row.pieces, section.rows.iter().map(|row| row.quantity).sum::<usize>());
            assert_eq!(row.cuts, section.layout.stock.iter().map(|stock| stock.cuts).sum::<usize>());
        }
    }
    // Both boards fit on one 400 mm wide board: one rip between them and a
    // crosscut for each.
    let breakdown = app.estimate_breakdown(&BTreeSet::new());
    let row = &breakdown.time.cutting[0];
    assert_eq!((row.sheets, row.pieces, row.cuts), (1, 2, 4));
    assert_eq!(row.objects, BTreeSet::from([bench.top, bench.shelf]));
    // 5 minutes for the board and 1 for each cut, added to the hands-on work.
    assert_eq!(breakdown.time.cutting_work, 9.);
    assert_eq!(breakdown.time.duration.work, 9. + breakdown.time.joinery_work);
}

#[test]
fn cutting_shows_first_with_its_own_table_and_reaches_labour_and_the_quote() {
    let (mut app, _) = bench();
    app.estimate.pricing.hourly_rate = 60.;
    let mut stage = Stage::new(app);
    let output = stage.frame(vec![]);
    for label in [
        tr!("estimate_stage.cutting"),
        tr!("estimate_stage.cutting_setup"),
        tr!("estimate_stage.minutes_per_cut"),
        tr!("cutting_view.sheets"),
        tr!("estimate_stage.cuts"),
        "9.00",
    ] {
        assert!(find_text(&output, label).is_some(), "missing {label}");
    }
    assert_eq!(Category::ALL[1], Category::Cutting);
    // In the breakdown list, cutting comes before joinery.
    let left = side_widths(1440., Some(stage.app.left_inspector_width), Some(stage.app.inspector_width))[0];
    let in_list = |label: &str| {
        texts(&output, label).into_iter().filter(|pos| pos.x < left && pos.y > 120.).map(|pos| pos.y).fold(f32::MAX, f32::min)
    };
    assert!(in_list(tr!("estimate_stage.cutting")) < in_list(tr!("app.main_section.joinery")));
    let quote = stage.app.client_quote();
    assert_eq!(quote.labour[0], [tr!("estimate_stage.cutting").to_owned(), "9.00".to_owned()]);
    // Editing an allowance changes the time without touching the model.
    stage.app.cutting_rates.minutes_per_cut = 2.;
    stage.frame(vec![]);
    let breakdown = stage.app.estimate_breakdown(&BTreeSet::new());
    assert_eq!(breakdown.time.cutting_work, 13.);
    assert!(!stage.app.project.modified);
    assert!(stage.app.doc.history.is_empty());
}

#[test]
fn cutting_allowances_default_restore_and_save_without_a_model_edit() {
    let defaults = time_estimates::CuttingRates::default();
    assert_eq!((defaults.setup_minutes, defaults.minutes_per_cut), (5., 1.));
    for old in ["{}", r#"{"router_rates":{"setup_minutes":3.0,"minutes_per_meter":2.0}}"#] {
        let old: sidebar::InspectorPreferences = serde_json::from_str(old).unwrap();
        let mut storage = Storage::default();
        eframe::set_value(&mut storage, sidebar::PREFERENCE_KEY, &old);
        let mut restored = BenchUpApp::with_document(Document::default(), None, true);
        restored.restore_inspector_preferences(&egui::Context::default(), Some(&storage));
        assert_eq!(restored.cutting_rates, defaults);
    }
    let (app, _) = bench();
    let mut stage = Stage::new(app);
    stage.app.cutting_rates = time_estimates::CuttingRates { setup_minutes: 8.5, minutes_per_cut: 1.5 };
    stage.frame(vec![]);
    let mut storage = Storage::default();
    stage.app.save_inspector_preferences(&mut storage);
    assert!(!stage.app.project.modified);
    assert!(stage.app.dirty_since.is_none());
    let mut restored = BenchUpApp::with_document(Document::default(), None, true);
    restored.restore_inspector_preferences(&egui::Context::default(), Some(&storage));
    assert_eq!(restored.cutting_rates, stage.app.cutting_rates);
    // Invalid saved values fall back to the defaults.
    let mut invalid = time_estimates::CuttingRates { setup_minutes: -1., minutes_per_cut: f64::NAN };
    invalid.sanitize();
    assert_eq!(invalid, defaults);
}

#[test]
fn unpriced_materials_show_a_dash_never_negative_zero_and_the_kerf_in_millimetres() {
    assert_eq!(currency::format_value("EUR", -0.), "0.00");
    assert_eq!(currency::format_value("EUR", -0.001), "0.00");
    assert_eq!(currency::format_value("JPY", -0.2), "0");
    assert_eq!(currency::format_value("EUR", -2.25), "-2.25");
    let (mut app, _) = bench();
    app.general_settings.stock.wood.clear();
    app.doc.display.units.length = benchup_core::LengthUnit::Meters;
    let mut stage = Stage::new(app);
    let output = stage.frame(vec![]);
    assert!(find_text(&output, "-0.00").is_none());
    assert!(texts(&output, "—").len() >= 2, "the headline card and the totals");
    // Nothing is priced, which is not the same as some prices missing.
    assert!(find_text(&output, tr!("estimate_stage.no_prices")).is_some());
    assert!(find_text(&output, tr!("estimate_stage.partial_prices")).is_none());
    let sheets = tr!("cutting_view.sheet_count", count = 1);
    assert!(find_text(&output, &tr!("estimate_stage.stock_no_price", sheets = sheets.as_str())).is_some());
    assert!(find_text(&output, &tr!("time_estimates.stock_pieces_without_price", count = 1)).is_some());
    let kerf = tr!("time_estimates.kerf_rotation", "3 mm", tr!("time_estimates.rotation_on"));
    assert!(find_text(&output, &kerf).is_some(), "missing {kerf}");
    assert!(find_text(&output, &format!("—{}", tr!("time_estimates.partial"))).is_none());
}

/// Every text shape, with its rectangle and whether it was cut short with "…".
fn text_shapes(output: &egui::FullOutput) -> Vec<(String, Rect, bool)> {
    fn visit(shape: &egui::Shape, found: &mut Vec<(String, Rect, bool)>) {
        match shape {
            egui::Shape::Text(text) => {
                found.push((text.galley.job.text.clone(), text.galley.rect.translate(text.pos.to_vec2()), text.galley.elided));
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| visit(shape, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for shape in &output.shapes {
        visit(&shape.shape, &mut found);
    }
    found
}

#[test]
fn headline_cards_put_the_caption_above_the_value_without_truncating_at_any_width() {
    let (mut app, _) = bench();
    priced(&mut app);
    let mut stage = Stage::new(app);
    for (width, sides) in [(2384., 420_f32), (360. + 2. * MIN_INSPECTOR_WIDTH, 0.)] {
        stage.size = egui::vec2(width, 1600.);
        stage.app.left_inspector_width = sides.max(MIN_INSPECTOR_WIDTH);
        stage.app.inspector_width = sides.max(MIN_INSPECTOR_WIDTH);
        for _ in 0..3 {
            stage.frame(vec![]);
        }
        let output = stage.frame(vec![]);
        let [left, right] = side_widths(width, Some(stage.app.left_inspector_width), Some(stage.app.inspector_width));
        let centre = left..width - right;
        let shapes = text_shapes(&output);
        let in_centre = |text: &str| {
            shapes
                .iter()
                .find(|(shape, rect, _)| shape == text && centre.contains(&rect.center().x))
                .unwrap_or_else(|| panic!("missing {text} at {width}"))
                .1
        };
        for (caption, value, detail) in [
            (tr!("estimate_pricing.labour"), "EUR 8.00", "8 min"),
            (tr!("estimate_pricing.price_before_tax"), "EUR 47.50", "Cost EUR 38.00"),
            (tr!("cutting_view.total"), "EUR 50.00", "GST EUR 4.75"),
        ] {
            let (caption, value, detail) = (in_centre(caption), in_centre(value), in_centre(detail));
            assert!(caption.bottom() <= value.top() + 1., "{caption:?} above {value:?}");
            assert!((caption.left() - value.left()).abs() < 1., "one column at {width}");
            assert!(value.bottom() <= detail.top() + 1., "the detail under the value");
        }
        // The cards end above the time bar.
        let cards_end = in_centre(tr!("estimate_stage.time_by_stage")).top();
        let elided: Vec<_> = shapes
            .iter()
            .filter(|(_, rect, elided)| *elided && centre.contains(&rect.center().x) && rect.top() < cards_end)
            .collect();
        assert!(elided.is_empty(), "cut short at {width}: {elided:?}");
    }
}

#[test]
fn totals_and_summary_rows_centre_their_values_and_show_tidy_numbers() {
    let (mut app, _) = bench();
    priced(&mut app);
    let mut stage = Stage::new(app);
    let output = stage.frame(vec![]);
    let right = 1440. - side_widths(1440., Some(stage.app.left_inspector_width), Some(stage.app.inspector_width))[1];
    let shapes = text_shapes(&output);
    let in_panel = |text: &str| {
        shapes
            .iter()
            .find(|(shape, rect, _)| shape == text && rect.center().x > right)
            .unwrap_or_else(|| panic!("missing {text}"))
            .1
    };
    for (label, value) in [
        (tr!("estimate_pricing.cost"), "EUR 38.00"),
        (tr!("estimate_pricing.price_before_tax"), "EUR 47.50"),
        (tr!("cutting_view.total"), "EUR 50.00"),
        (tr!("time_estimates.drying_waiting"), "0 min"),
    ] {
        let (label, value) = (in_panel(label), in_panel(value));
        assert!((label.center().y - value.center().y).abs() < 1., "{label:?} beside {value:?}");
    }
    // A label that wraps keeps its value centred on both lines.
    let glue = in_panel(tr!("wood_glue.estimate_label"));
    let dash = shapes
        .iter()
        .filter(|(text, rect, _)| text == "—" && rect.center().x > right)
        .map(|(_, rect, _)| rect.center().y)
        .min_by(|a, b| (a - glue.center().y).abs().total_cmp(&(b - glue.center().y).abs()))
        .unwrap();
    assert!((dash - glue.center().y).abs() < 1., "no glue shows a dash, centred on the row");
    // Percentages read like the totals.
    assert!(find_text(&output, "25 %").is_some());
    assert!(find_text(&output, "10 %").is_some());
    assert!(shapes.iter().all(|(text, _, _)| !text.starts_with("0 h ")), "no leading zero hours");
}

#[test]
fn totals_show_the_labour_amount_on_one_line() {
    let (mut app, _) = bench();
    priced(&mut app);
    app.cutting_rates = time_estimates::CuttingRates::default();
    for size in [egui::vec2(1280., 860.), egui::vec2(2384., 1540.)] {
        let mut stage = Stage::new(app_clone(&app));
        stage.size = size;
        for _ in 0..3 {
            stage.frame(vec![]);
        }
        let output = stage.frame(vec![]);
        let right = size.x - side_widths(size.x, Some(stage.app.left_inspector_width), Some(stage.app.inspector_width))[1];
        let labour = texts(&output, tr!("estimate_pricing.labour")).into_iter().find(|pos| pos.x > right).unwrap();
        let value = text_shapes(&output)
            .into_iter()
            .find(|(_, rect, _)| rect.center().x > right && (rect.center().y - labour.y).abs() < 1. && rect.center().x > labour.x + 20.)
            .expect("the labour amount");
        assert_eq!(value.0, "EUR 17.00", "17 minutes at 60 an hour, without the time");
        assert_eq!(value.1.height().round(), text_shapes(&output).iter().find(|(text, rect, _)| text == tr!("estimate_pricing.labour") && rect.center().x > right).unwrap().1.height().round(), "one line at {size:?}");
    }
}

fn app_clone(app: &BenchUpApp) -> BenchUpApp {
    let mut clone = BenchUpApp::with_document(app.doc.clone(), None, true);
    clone.general_settings = app.general_settings.clone();
    clone.estimate = app.estimate.clone();
    clone.cutting_rates = app.cutting_rates;
    clone
}

#[test]
fn an_empty_project_shows_one_message_and_no_incomplete_warning() {
    let mut app = BenchUpApp::with_document(Document::default(), None, true);
    app.general_settings.stock.currency = "EUR".into();
    let mut stage = Stage::new(app);
    let output = stage.frame(vec![]);
    assert_eq!(texts(&output, tr!("estimate_stage.empty")).len(), 1);
    assert!(find_text(&output, tr!("time_estimates.estimate_incomplete")).is_none());
    assert!(find_text(&output, tr!("time_estimates.no_stock_estimate_yet")).is_none());
    let centre = centre_left(&stage.app);
    let right = 1440. - side_widths(1440., Some(stage.app.left_inspector_width), Some(stage.app.inspector_width))[1];
    for category in Category::ALL {
        assert!(
            texts(&output, category.label()).iter().all(|pos| pos.x < centre || pos.x > right || pos.y < 120.),
            "{} is hidden in the centre",
            category.label()
        );
    }
}
