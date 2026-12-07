use super::*;
use crate::cutting_layout::Settings as LayoutSettings;
use crate::cutting_plan::CuttingPlan;
use crate::test_ui::ContextExt as _;
use eframe::App as _;

fn material() -> benchup_core::StockMaterial {
    benchup_core::StockMaterial {
        name: "Oak".into(),
        dimensions: [200, 12200, 24400],
    }
}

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

fn add_board(model: &mut Model, size: DVec3, offset: DVec3, name: &str) -> u64 {
    let entities = model.paste_entities(&blank(size), offset);
    let id = model.make_object(&entities, false, name).unwrap();
    model.objects.get_mut(&id).unwrap().stock_material = Some(material());
    id
}

struct Bench {
    top: u64,
    shelf: u64,
    frame: u64,
    legs: [u64; 2],
}

/// A top and a shelf at the root, and two legs inside a Frame group.
fn bench(model: &mut Model) -> Bench {
    let top = add_board(model, DVec3::new(0.9, 0.35, 0.02), DVec3::new(0., 0., 0.5), "Top");
    let shelf = add_board(model, DVec3::new(0.7, 0.25, 0.02), DVec3::new(0., 0., 0.2), "Shelf");
    let legs = [0., 0.8].map(|x| {
        add_board(model, DVec3::new(0.02, 0.02, 0.45), DVec3::new(x, 1., 0.), "Leg")
    });
    let frame = model.make_object(&BTreeSet::from(legs), false, "Frame").unwrap();
    // Grouping gives the wrapped parts new ids.
    let legs: Vec<u64> = model.objects[&frame]
        .entities
        .iter()
        .copied()
        .filter(|id| model.objects.contains_key(id))
        .collect();
    Bench { top, shelf, frame, legs: [legs[0], legs[1]] }
}

fn app_with_bench() -> (BenchUpApp, Bench) {
    let mut app = BenchUpApp::with_document(Document::default(), None, true);
    let bench = bench(&mut app.doc.model);
    (app, bench)
}

fn view(model: &Model) -> CutView {
    let settings = LayoutSettings::default();
    CuttingPlan::collect_with_layout(model, &BTreeSet::new(), settings)
        .unwrap()
        .view(settings)
}

/// The sidebar widths of the stage, which keeps room for the cut table.
fn side_widths(available: f32, left: Option<f32>, right: Option<f32>) -> [f32; 2] {
    sidebar::stage_side_widths(available, CENTRE_MIN_WIDTH, left, right)
}

fn pick(objects: &[u64], additive: bool) -> Pick {
    Pick { objects: objects.to_vec(), additive }
}

#[test]
fn cut_rows_and_sheet_pieces_keep_the_object_of_each_piece() {
    let (app, bench) = app_with_bench();
    let view = view(&app.doc.model);
    let mut objects = BTreeSet::new();
    for section in &view.sections {
        for row in &section.rows {
            assert_eq!(row.objects.len(), row.quantity);
            assert_eq!(row.parts.len(), row.quantity);
            objects.extend(row.objects.iter().flatten());
        }
        for placement in section.layout.stock.iter().flat_map(|stock| &stock.placements) {
            let row = section.rows.iter().find(|row| row.mark == placement.mark).unwrap();
            assert!(row.objects[placement.part_index].is_some());
        }
    }
    assert_eq!(
        objects,
        BTreeSet::from([bench.top, bench.shelf, bench.legs[0], bench.legs[1]])
    );
    let leg_row = view.sections[0].rows.iter().find(|row| row.quantity == 2).unwrap();
    assert!(leg_row.parts.iter().all(|path| path == "Frame/Leg"));
}

#[test]
fn the_document_snapshot_used_by_the_stage_keeps_document_object_ids() {
    let (mut app, bench) = app_with_bench();
    let ctx = egui::Context::default();
    app.document_revision(&ctx);
    let view = view(&app.document_model.shared());
    let objects: BTreeSet<u64> = view
        .sections
        .iter()
        .flat_map(|section| &section.rows)
        .flat_map(|row| row.objects.iter().flatten().copied())
        .collect();
    assert!(objects.contains(&bench.top) && objects.contains(&bench.legs[1]));
    assert!(objects.iter().all(|id| app.doc.model.objects.contains_key(id)));
}

#[test]
fn picking_parts_selects_them_in_their_shared_editing_context() {
    let (mut app, bench) = app_with_bench();
    let ctx = egui::Context::default();

    app.select_cut_parts(pick(&[bench.top], false), &ctx);
    assert_eq!(app.selected, BTreeSet::from([bench.top]));
    assert_eq!(app.doc.model.edit_context, None);

    // A leg is selected inside its group, like a click on it in the Outliner.
    app.select_cut_parts(pick(&[bench.legs[0]], false), &ctx);
    assert_eq!(app.doc.model.edit_context, Some(bench.frame));
    assert_eq!(app.selected, BTreeSet::from([bench.legs[0]]));
    app.select_cut_parts(pick(&[bench.legs[1]], true), &ctx);
    assert_eq!(app.selected, BTreeSet::from(bench.legs));

    // Parts in different groups are selected through the groups at the root.
    app.select_cut_parts(pick(&[bench.legs[0], bench.top], false), &ctx);
    assert_eq!(app.doc.model.edit_context, None);
    assert_eq!(app.selected, BTreeSet::from([bench.frame, bench.top]));

    // Adding toggles parts in the current context.
    app.select_cut_parts(pick(&[bench.shelf], true), &ctx);
    assert_eq!(app.selected, BTreeSet::from([bench.frame, bench.top, bench.shelf]));
    app.select_cut_parts(pick(&[bench.top], true), &ctx);
    assert_eq!(app.selected, BTreeSet::from([bench.frame, bench.shelf]));

    // Adding a part from another context replaces the selection there.
    app.select_cut_parts(pick(&[bench.legs[1]], true), &ctx);
    assert_eq!(app.doc.model.edit_context, Some(bench.frame));
    assert_eq!(app.selected, BTreeSet::from([bench.legs[1]]));
    assert!(app.doc.history.undo_label().is_none());
    assert!(!app.project.modified);
}

#[test]
fn locked_groups_keep_their_parts_out_of_the_selection() {
    let (mut app, bench) = app_with_bench();
    let ctx = egui::Context::default();
    app.doc.model.locked.insert(bench.frame);
    app.selected = BTreeSet::from([bench.top]);
    app.select_cut_parts(pick(&[bench.legs[0]], false), &ctx);
    assert_eq!(app.doc.model.edit_context, None);
    assert_eq!(app.selected, BTreeSet::from([bench.top]));
}

#[test]
fn rows_are_highlighted_for_selected_parts_groups_and_faces() {
    let (mut app, bench) = app_with_bench();
    let view = view(&app.doc.model);
    assert!(app.selected_cut_parts(&view).is_empty());
    app.selected = BTreeSet::from([bench.frame]);
    assert_eq!(app.selected_cut_parts(&view), BTreeSet::from(bench.legs));
    let face = *app.doc.model.objects[&bench.top]
        .entities
        .iter()
        .find(|id| app.doc.model.faces.contains_key(id))
        .unwrap();
    app.selected = BTreeSet::from([face]);
    assert_eq!(app.selected_cut_parts(&view), BTreeSet::from([bench.top]));
}

#[test]
fn side_panels_keep_room_for_the_cut_table() {
    assert_eq!(side_widths(1440., Some(300.), Some(320.)), [300., 320.]);
    let [left, right] = side_widths(1000., Some(600.), Some(600.));
    assert!(left + right <= 1000. - CENTRE_MIN_WIDTH + 0.5, "{left} {right}");
    assert!(left >= MIN_INSPECTOR_WIDTH && right >= MIN_INSPECTOR_WIDTH);
    let [left, right] = side_widths(600., Some(300.), Some(300.));
    assert_eq!(left, right);
    assert!(left + right <= 600. - CENTRE_MIN_WIDTH + 0.5);
    // A side without sections shrinks to a strip, like Design's empty sidebars.
    assert_eq!(side_widths(1440., None, Some(320.)), [EMPTY_INSPECTOR_WIDTH, 320.]);
    let [left, right] = side_widths(800., Some(900.), None);
    assert_eq!(right, EMPTY_INSPECTOR_WIDTH);
    assert!(left + right <= 800. - CENTRE_MIN_WIDTH + 0.5, "{left} {right}");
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
}

impl Stage {
    fn new(app: BenchUpApp) -> Self {
        let ctx = egui::Context::default();
        apply(&ctx);
        ctx.all_styles_mut(|style| {
            style.animation_time = 0.;
            // Scrolling to a selection animates in the app; jump straight there in tests.
            style.scroll_animation = egui::style::ScrollAnimation::none();
        });
        Self::with_context(ctx, app)
    }

    fn with_context(ctx: egui::Context, mut app: BenchUpApp) -> Self {
        app.main_section = MainSection::CutList;
        let mut stage = Self { ctx, app, time: 0. };
        // The layout runs in the background; wait for it before interacting.
        for _ in 0..200 {
            let output = stage.frame(vec![]);
            if find_text(&output, tr!("cutting_view.calculating")).is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        stage.frame(vec![]);
        // Fixtures edit the model directly; only what the stage does afterwards counts.
        stage.app.project.modified = false;
        stage
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        self.time += 0.01;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1440., 900.))),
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

    /// The preferences the stage saved at the end of its last frame. The app saves them
    /// immediately to its storage; test frames have none, so write them here.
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

/// The number of lines of the first text reading `label` to the right of `min_x`.
fn text_rows(output: &egui::FullOutput, label: &str, min_x: f32) -> Option<usize> {
    fn visit(shape: &egui::Shape, label: &str, min_x: f32) -> Option<usize> {
        match shape {
            egui::Shape::Text(text) if text.galley.job.text == label && text.pos.x >= min_x => {
                Some(text.galley.rows.len())
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| visit(shape, label, min_x)),
            _ => None,
        }
    }
    output.shapes.iter().find_map(|shape| visit(&shape.shape, label, min_x))
}

fn find_text(output: &egui::FullOutput, label: &str) -> Option<Pos2> {
    texts(output, label).into_iter().next()
}

#[test]
fn the_stage_lists_parts_stock_and_summary_beside_the_cut_table() {
    let (app, _) = app_with_bench();
    let mut stage = Stage::new(app);
    let output = stage.frame(vec![]);
    let lead = find_text(&output, tr!("cutting_view.lead")).expect("cut table lead");
    for label in [
        tr!("cutting_view.parts"),
        tr!("cutting_view.stock_to_buy"),
        tr!("cutting_view.summary"),
        tr!("cutting_view.layout_options"),
        tr!("projects.generate_pdf"),
        tr!("projects.workshop_labels"),
    ] {
        assert!(find_text(&output, label).is_some(), "missing {label}");
    }
    // Parts on the left, the table in the centre and the totals on the right.
    let part = texts(&output, "Leg").into_iter().map(|pos| pos.x).fold(f32::MAX, f32::min);
    let stock = find_text(&output, tr!("cutting_view.stock_to_buy")).unwrap();
    assert!(part < lead.x && lead.x < stock.x, "{part} {lead:?} {stock:?}");
    assert!(find_text(&output, &tr!("cutting_view.sheet_count", count = 1)).is_some());
    // Labels in the right panel get most of its width instead of wrapping letter by letter.
    for label in ["Oak", tr!("cutting_view.pieces"), tr!("cutting_view.material_cost")] {
        let rows = text_rows(&output, label, lead.x);
        assert_eq!(rows, Some(1), "{label} wraps in the right panel");
    }
    assert!(!stage.app.project.modified);
}

#[test]
fn clicking_parts_in_the_stage_selects_them_and_keeps_the_scope() {
    let (mut app, bench) = app_with_bench();
    app.selected = BTreeSet::from([bench.top, bench.shelf]);
    let mut stage = Stage::new(app);
    assert!(stage.app.cut_report_selection());

    // The parts list draws first, so the first "Shelf" is its row on the left.
    let output = stage.frame(vec![]);
    let shelf = find_text(&output, "Shelf").expect("shelf in the parts list");
    stage.click(shelf, egui::Modifiers::NONE);
    assert_eq!(stage.app.selected, BTreeSet::from([bench.shelf]));
    // The list still covers what was selected when the stage opened.
    assert_eq!(stage.app.cut_scope(), &BTreeSet::from([bench.top, bench.shelf]));
    let output = stage.frame(vec![]);
    assert!(find_text(&output, "Top").is_some());

    let top = find_text(&output, "Top").unwrap();
    stage.click(top, egui::Modifiers::SHIFT);
    assert_eq!(stage.app.selected, BTreeSet::from([bench.top, bench.shelf]));

    // Leaving the stage forgets the kept scope.
    stage.app.main_section = MainSection::Design;
    stage.frame(vec![]);
    assert!(stage.app.project.cut_scope.is_none());
    assert!(stage.app.doc.history.undo_label().is_none());
}

#[test]
fn collapsed_stage_sections_are_remembered_without_a_model_edit() {
    let (app, _) = app_with_bench();
    let mut stage = Stage::new(app);
    let output = stage.frame(vec![]);
    let pieces = tr!("cutting_view.pieces");
    assert!(find_text(&output, pieces).is_some());
    stage.click(find_text(&output, tr!("cutting_view.summary")).unwrap(), egui::Modifiers::NONE);
    let output = stage.frame(vec![]);
    assert!(find_text(&output, pieces).is_none(), "Summary collapses");

    let storage = stage.saved_preferences();
    assert!(!stage.app.project.modified);

    let ctx = egui::Context::default();
    apply(&ctx);
    ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.);
    let (mut restored, _) = app_with_bench();
    restored.restore_inspector_preferences(&ctx, Some(&storage));
    let mut stage = Stage::with_context(ctx, restored);
    let output = stage.frame(vec![]);
    assert!(find_text(&output, tr!("cutting_view.summary")).is_some());
    assert!(find_text(&output, pieces).is_none(), "Summary stays collapsed");
}

/// Boards of different lengths, so each one has its own row in the cut table.
fn many_boards(count: usize) -> (BenchUpApp, Vec<u64>) {
    let mut app = BenchUpApp::with_document(Document::default(), None, true);
    let boards = (0..count)
        .map(|index| {
            let size = DVec3::new(0.2 + 0.01 * index as f64, 0.1, 0.02);
            let offset = DVec3::new(0., 0.2 * index as f64, 0.);
            add_board(&mut app.doc.model, size, offset, &format!("Board {index}"))
        })
        .collect();
    (app, boards)
}

#[test]
fn a_selection_out_of_view_scrolls_into_the_parts_list_and_the_table() {
    let (mut app, boards) = many_boards(60);
    // Rows are sorted by name, so "Board 9" comes last, below the visible rows.
    app.selected = BTreeSet::from([boards[9]]);
    app.project.cutting_plan_selection_preference = Some(false);
    let mut stage = Stage::new(app);
    // A few more frames: the lists must settle on the selection, not scroll past it.
    for _ in 0..5 {
        stage.frame(vec![]);
    }
    let output = stage.frame(vec![]);
    let [left_width, _] = side_widths(1440., Some(stage.app.left_inspector_width), Some(stage.app.inspector_width));
    let visible = |pos: &Pos2| pos.y > 0. && pos.y < 900.;
    let shown = texts(&output, "Board 9");
    assert!(
        shown.iter().any(|pos| pos.x < left_width && visible(pos)),
        "the parts list shows the selected board: {shown:?}"
    );
    assert!(
        shown.iter().any(|pos| pos.x > left_width && visible(pos)),
        "the cut table shows the selected board: {shown:?}"
    );
    // Without a selection, both lists start at the top.
    let (app, _) = many_boards(60);
    let mut stage = Stage::new(app);
    let output = stage.frame(vec![]);
    assert!(texts(&output, "Board 9").iter().all(|pos| !visible(pos)));
}

/// The right edges of the texts reading `label` between `min_x` and `max_x`.
fn right_edges(output: &egui::FullOutput, label: &str, min_x: f32, max_x: f32) -> Vec<f32> {
    fn visit(shape: &egui::Shape, label: &str, range: (f32, f32), found: &mut Vec<f32>) {
        match shape {
            egui::Shape::Text(text)
                if text.galley.job.text == label && text.pos.x > range.0 && text.pos.x < range.1 =>
            {
                found.push(text.pos.x + text.galley.rect.max.x);
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| visit(shape, label, range, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for shape in &output.shapes {
        visit(&shape.shape, label, (min_x, max_x), &mut found);
    }
    found
}

#[test]
fn the_cut_table_has_one_right_aligned_column_per_dimension() {
    let (app, _) = many_boards(3);
    let mut stage = Stage::new(app);
    let output = stage.frame(vec![]);
    let [left, right] = side_widths(1440., Some(stage.app.left_inspector_width), Some(stage.app.inspector_width));
    let (min_x, max_x) = (left, 1440. - right);
    // Board 1 is 210 × 100 × 20 mm; long lengths stay in millimetres too.
    let columns = [
        (tr!("cutting_view.quantity"), "1".to_owned()),
        (tr!("app.length"), tr!("cutting_plan.mm", 210)),
        (tr!("app.width"), tr!("cutting_plan.mm", 100)),
        (tr!("stock_settings.thickness"), tr!("cutting_plan.mm", 20)),
    ];
    let mut previous = min_x;
    for (header, value) in columns {
        let header_edge = *right_edges(&output, header, min_x, max_x)
            .first()
            .unwrap_or_else(|| panic!("missing the {header} column"));
        let values = right_edges(&output, &value, min_x, max_x);
        assert!(
            values.iter().any(|edge| (header_edge - edge).abs() < 1.),
            "{value} lines up with {header} at {header_edge}: {values:?}"
        );
        assert!(header_edge > previous, "{header} comes after the previous column");
        previous = header_edge;
    }
}

/// The header of `section` in the left or the right sidebar.
fn header(stage: &Stage, output: &egui::FullOutput, section: CutListSection, left: bool) -> Pos2 {
    let [left_width, right_width] =
        side_widths(1440., Some(stage.app.left_inspector_width), Some(stage.app.inspector_width));
    texts(output, section.title())
        .into_iter()
        .find(|pos| if left { pos.x < left_width } else { pos.x > 1440. - right_width })
        .unwrap_or_else(|| panic!("{section:?} is not in the {} sidebar", if left { "left" } else { "right" }))
}

#[test]
fn cut_list_sections_dock_like_design_and_their_layout_is_remembered() {
    use CutListSection::{Layout, Parts, Stock, Summary};
    let (app, _) = app_with_bench();
    let mut stage = Stage::new(app);
    let areas = |stage: &Stage| {
        [InspectorSide::Left, InspectorSide::Right].map(|side| stage.app.cut_list_sidebar.areas(side))
    };
    // Parts on the left; Stock to buy, Summary and Layout on the right, in that order.
    assert_eq!(areas(&stage), [vec![vec![Parts]], vec![vec![Stock, Summary, Layout]]]);
    let output = stage.frame(vec![]);
    header(&stage, &output, Parts, true);
    let [stock, summary, layout] = [Stock, Summary, Layout].map(|section| header(&stage, &output, section, false));
    assert!(stock.y < summary.y && summary.y < layout.y, "{stock:?} {summary:?} {layout:?}");

    // Drag Summary above Stock to buy.
    stage.drag(summary, stock);
    assert_eq!(areas(&stage), [vec![vec![Parts]], vec![vec![Summary, Stock, Layout]]]);

    // Drag Layout to the other sidebar, under Parts.
    let output = stage.frame(vec![]);
    let [left_width, right_width] =
        side_widths(1440., Some(stage.app.left_inspector_width), Some(stage.app.inspector_width));
    let layout = header(&stage, &output, Layout, false);
    stage.drag(layout, egui::pos2(left_width / 2., 860.));
    assert_eq!(areas(&stage), [vec![vec![Parts, Layout]], vec![vec![Summary, Stock]]]);

    // Drop Stock to buy on the bottom edge of the right sidebar to split it into a new area.
    let output = stage.frame(vec![]);
    let stock = header(&stage, &output, Stock, false);
    stage.drag(stock, egui::pos2(1440. - right_width / 2., 895.));
    assert_eq!(areas(&stage), [vec![vec![Parts, Layout]], vec![vec![Summary], vec![Stock]]]);
    assert!(!stage.app.project.modified);
    assert!(stage.app.doc.history.undo_label().is_none());

    // The layout saves without a model edit and comes back after a restart.
    let storage = stage.saved_preferences();
    assert!(!stage.app.project.modified);
    let ctx = egui::Context::default();
    apply(&ctx);
    ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.);
    let (mut restored, _) = app_with_bench();
    restored.restore_inspector_preferences(&ctx, Some(&storage));
    let mut restored = Stage::with_context(ctx, restored);
    assert_eq!(areas(&restored), [vec![vec![Parts, Layout]], vec![vec![Summary], vec![Stock]]]);
    let output = restored.frame(vec![]);
    let parts = header(&restored, &output, Parts, true);
    assert!(parts.y < header(&restored, &output, Layout, true).y);
    assert!(header(&restored, &output, Summary, false).y < header(&restored, &output, Stock, false).y);
}

#[test]
fn areas_use_square_metres_and_the_summary_names_the_total_of_several_materials() {
    let (mut app, _) = app_with_bench();
    let mut stage = Stage::new(app);
    let output = stage.frame(vec![]);
    // One material: the Summary's net area is the one under its heading.
    let area = tr!("cutting_view.area_m2", area = 0.508);
    assert!(find_text(&output, &area).is_some(), "{area}");
    assert!(find_text(&output, tr!("cutting_view.net_area")).is_some());
    let line = tr!("cutting_plan.net_cut_area_m2", pieces = tr!("common.pieces", count = 4), area = 0.508);
    assert!(line.ends_with("m²") && find_text(&output, &line).is_some(), "{line}");
    let heading = tr!("cutting_view.material_heading", "Oak", tr!("cutting_view.dimensions_mm", 2440, 1220, 20));
    assert!(heading.contains('×') && find_text(&output, &heading).is_some(), "{heading}");

    // A second material gets its own net area, and the Summary labels the sum as a total.
    (app, _) = app_with_bench();
    let pine = add_board(&mut app.doc.model, DVec3::new(0.5, 0.2, 0.02), DVec3::new(2., 0., 0.), "Rail");
    app.doc.model.objects.get_mut(&pine).unwrap().stock_material = Some(benchup_core::StockMaterial {
        name: "Pine".into(),
        dimensions: [200, 12200, 24400],
    });
    let mut stage = Stage::new(app);
    let output = stage.frame(vec![]);
    assert!(find_text(&output, tr!("cutting_view.net_area_total")).is_some());
    assert!(find_text(&output, &tr!("cutting_view.area_m2", area = 0.608)).is_some());
}

/// Every text galley reading `label`, with where it was painted.
fn galleys(output: &egui::FullOutput, label: &str) -> Vec<(Pos2, std::sync::Arc<egui::Galley>)> {
    fn visit(shape: &egui::Shape, label: &str, found: &mut Vec<(Pos2, std::sync::Arc<egui::Galley>)>) {
        match shape {
            egui::Shape::Text(text) if text.galley.job.text == label => found.push((text.pos, text.galley.clone())),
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

#[test]
fn part_names_get_the_free_width_and_sizes_line_up_in_millimetres() {
    let mut app = BenchUpApp::with_document(Document::default(), None, true);
    add_board(&mut app.doc.model, DVec3::new(0.5913, 0.363, 0.015), DVec3::ZERO, "Costado izquierdo");
    add_board(&mut app.doc.model, DVec3::new(0.7, 0.4, 0.015), DVec3::new(0., 1., 0.), "Puerta izquierda");
    let mut stage = Stage::new(app);
    let output = stage.frame(vec![]);
    let [left_width, _] = side_widths(1440., Some(stage.app.left_inspector_width), Some(stage.app.inspector_width));
    let in_parts = |label: &str| {
        galleys(&output, label)
            .into_iter()
            .find(|(pos, _)| pos.x < left_width)
            .unwrap_or_else(|| panic!("{label} is not in the parts list"))
    };
    let sizes = [
        tr!("cutting_view.dimensions_mm", "591.3", 363, 15),
        tr!("cutting_view.dimensions_mm", 700, 400, 15),
    ];
    let mut names = Vec::new();
    for (name, size) in ["Costado izquierdo", "Puerta izquierda"].into_iter().zip(&sizes) {
        let (name_pos, name_galley) = in_parts(name);
        let (size_pos, size_galley) = in_parts(size);
        assert!(!name_galley.elided, "{name} is cut short at the default width");
        assert!(!size_galley.elided, "{size} is cut short");
        assert!(name_pos.x + name_galley.rect.max.x < size_pos.x, "{name} overlaps its size");
        names.push((name_pos.x, size_pos.x + size_galley.rect.max.x));
    }
    // Names start at one x and the sizes end at one x, whatever their length.
    assert!((names[0].0 - names[1].0).abs() < 0.5, "{names:?}");
    assert!((names[0].1 - names[1].1).abs() < 0.5, "{names:?}");
}

#[test]
fn sizes_read_length_width_thickness_in_millimetres_like_the_cut_table() {
    let mut app = BenchUpApp::with_document(Document::default(), None, true);
    add_board(&mut app.doc.model, DVec3::new(0.5913, 0.363, 0.015), DVec3::ZERO, "Costado izquierdo");
    add_board(&mut app.doc.model, DVec3::new(3., 0.1, 0.02), DVec3::new(0., 1., 0.), "Larguero");
    let mut stage = Stage::new(app);
    let output = stage.frame(vec![]);
    let [left, right] = side_widths(1440., Some(stage.app.left_inspector_width), Some(stage.app.inspector_width));
    let (min_x, max_x) = (left, 1440. - right);
    // The table's columns run length, width, thickness from left to right.
    let column = |header: String| {
        right_edges(&output, &header, min_x, max_x).first().copied().unwrap_or_else(|| panic!("missing {header}"))
    };
    let columns = [tr!("app.length"), tr!("app.width"), tr!("stock_settings.thickness")].map(|h| column(h.to_owned()));
    assert!(columns[0] < columns[1] && columns[1] < columns[2], "{columns:?}");

    // The parts list writes each piece in that order, and the stock follows it,
    // in millimetres, both under the material heading and in Stock to buy.
    let piece = tr!("cutting_view.dimensions_mm", "591.3", 363, 15);
    assert!(texts(&output, &piece).iter().any(|pos| pos.x < left), "{piece} in the parts list");
    let stock = tr!("cutting_view.dimensions_mm", 2440, 1220, 20);
    let heading = tr!("cutting_view.material_heading", "Oak", stock.as_str());
    assert!(texts(&output, &heading).iter().any(|pos| pos.x > min_x && pos.x < max_x), "{heading} in the centre");
    assert!(texts(&output, &stock).iter().any(|pos| pos.x > max_x), "{stock} in Stock to buy");
    // A piece longer than the stock is reported with the same size text.
    let too_long = tr!("cutting_view.dimensions_mm", 3000, 100, 20);
    let reported = (0..2).any(|index| {
        let line = tr!(
            "cutting_view.oversized_piece",
            count = 1,
            mark = crate::cutting_plan::piece_mark(index),
            size = too_long.as_str()
        );
        find_text(&output, &line).is_some()
    });
    assert!(reported, "the oversized piece reads {too_long}");
    assert!(texts(&output, &tr!("cutting_plan.cm", 244)).is_empty(), "no centimetres in the stage");
}

#[test]
fn layout_options_use_the_shared_scope_control_and_one_value_column() {
    let (mut app, bench) = app_with_bench();
    app.selected = BTreeSet::from([bench.top]);
    let mut stage = Stage::new(app);
    let output = stage.frame(vec![]);
    let [_, right_width] = side_widths(1440., Some(stage.app.left_inspector_width), Some(stage.app.inspector_width));
    let right_left = 1440. - right_width;
    let in_right = |output: &egui::FullOutput, label: &str| {
        texts(output, label).into_iter().find(|pos| pos.x > right_left).unwrap_or_else(|| panic!("missing {label}"))
    };
    // The long radio labels give way to the compact control, explained on hover.
    assert!(texts(&output, tr!("projects.whole_project_visible_only")).is_empty());
    let whole = in_right(&output, tr!("estimate_stage.scope_whole"));
    let selection = in_right(&output, tr!("estimate_stage.scope_selection"));
    assert!((whole.y - selection.y).abs() < 1. && whole.x < selection.x);
    assert!(stage.app.cut_report_selection());
    stage.click(whole, egui::Modifiers::NONE);
    assert!(!stage.app.cut_report_selection());
    assert_eq!(stage.app.project.cutting_plan_selection_preference, Some(false));
    let output = stage.frame(vec![]);
    stage.click(in_right(&output, tr!("estimate_stage.scope_selection")), egui::Modifiers::NONE);
    assert_eq!(stage.app.project.cutting_plan_selection_preference, Some(true));
    assert!(!stage.app.project.modified);

    // Labels share one column and values another, as in Design's sections.
    let output = stage.frame(vec![]);
    let labels = [
        tr!("projects.saw_kerf_cut_width"),
        tr!("projects.edge_trim"),
        tr!("projects.cut_layout_strategy"),
    ]
    .map(|label| in_right(&output, label));
    let values = [
        in_right(&output, "3.0"),
        in_right(&output, "0.0"),
        in_right(&output, stage.app.project.cutting_plan_layout.strategy.label()),
    ];
    let middle = right_left + right_width / 2.;
    for (label, value) in labels.iter().zip(&values) {
        assert!(label.x < middle && value.x > middle, "{label:?} {value:?}");
        assert!((label.y - value.y).abs() < 2., "{label:?} {value:?}");
        assert!(label.y > whole.y);
    }
    assert!(labels.windows(2).all(|pair| pair[0].y < pair[1].y));
}

#[test]
fn the_scope_control_puts_whole_project_first_and_marks_the_saved_choice() {
    let [whole, selection] = [tr!("estimate_stage.scope_whole"), tr!("estimate_stage.scope_selection")];
    for selected in [false, true] {
        let (mut app, bench) = app_with_bench();
        app.selected = BTreeSet::from([bench.top]);
        app.project.cutting_plan_selection_preference = Some(selected);
        let mut stage = Stage::new(app);
        stage.ctx.enable_accesskit();
        let first = stage.frame(vec![]);
        let output = stage.frame(vec![]);
        // The same order and state as the Estimate, which shares the control.
        assert_eq!(
            sidebar::scope_segments(&[&first, &output]),
            [(whole.to_owned(), !selected), (selection.to_owned(), selected)]
        );
    }
}

#[test]
fn the_selection_scope_is_disabled_without_a_selection() {
    let (app, _) = app_with_bench();
    let mut stage = Stage::new(app);
    let output = stage.frame(vec![]);
    let selection = texts(&output, tr!("estimate_stage.scope_selection"))[0];
    stage.click(selection, egui::Modifiers::NONE);
    assert!(!stage.app.cut_report_selection());
    assert_eq!(stage.app.project.cutting_plan_selection_preference, None);
}
