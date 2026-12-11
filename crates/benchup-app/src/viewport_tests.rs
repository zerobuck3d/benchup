use super::*;
#[cfg(test)]
use crate::test_ui::ContextExt as _;
use eframe::Storage;

#[derive(Default)]
struct MemoryStorage {
    values: BTreeMap<String, String>,
    flushes: usize,
}
impl Storage for MemoryStorage {
    fn get_string(&self, key: &str) -> Option<String> {
        self.values.get(key).cloned()
    }
    fn set_string(&mut self, key: &str, value: String) {
        self.values.insert(key.to_owned(), value);
    }
    fn remove_string(&mut self, key: &str) {
        self.values.remove(key);
    }
    fn flush(&mut self) {
        self.flushes += 1;
    }
}

struct UiHarness {
    app: BenchUpApp,
    ctx: egui::Context,
    time: f64,
}
impl UiHarness {
    fn new() -> Self {
        let ctx = egui::Context::default();
        apply(&ctx);
        let mut harness = Self {
            app: BenchUpApp::with_document(Document::default(), None, true),
            ctx,
            time: 0.,
        };
        harness.frame(vec![]);
        harness.frame(vec![]);
        harness
    }
    fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        self.time += 0.01;
        self.ctx.run_test_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000., 700.))),
                time: Some(self.time),
                events,
                ..Default::default()
            },
            |ui| {
                self.app.viewport_panel(ui);
            },
        )
    }
    fn pointer(&mut self, pos: Pos2, button: egui::PointerButton, pressed: bool) {
        self.frame(vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
    }
    fn click(&mut self, pos: Pos2) {
        self.pointer(pos, egui::PointerButton::Primary, true);
        self.pointer(pos, egui::PointerButton::Primary, false);
    }
    fn label_in(&mut self, label: &str, rect: Rect) -> Pos2 {
        self.frame(vec![])
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == label => {
                    let pos = text.pos + text.galley.size() * 0.5;
                    rect.contains(pos).then_some(pos)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {label}"))
    }
}

#[test]
fn shape_and_materials_have_a_separate_group_before_camera_buttons() {
    let mut harness = UiHarness::new();
    let viewport = harness.app.viewport;
    let output = harness.frame(vec![]);
    let labels: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.job.text.as_str()),
            _ => None,
        })
        .collect();
    assert!(labels.contains(&"Model"));
    for removed in ["Current", "+", "Custom views"] {
        assert!(!labels.contains(&removed));
    }
    let [shape, materials, cube, front, side, top] =
        ["Shape", "Materials", "3D", "Front", "Side", "Top"]
            .map(|label| harness.label_in(label, viewport));
    let group_rect = |point| {
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect)
                    if rect.corner_radius == egui::CornerRadius::same(9)
                        && rect.rect.contains(point) =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .expect("view control group")
    };
    let appearance = group_rect(shape);
    let camera = group_rect(cube);
    assert!(appearance.contains(materials));
    assert!(
        [front, side, top]
            .into_iter()
            .all(|pos| camera.contains(pos))
    );
    assert!(appearance.right() < camera.left());
    assert!((appearance.top() - camera.top()).abs() < 1.);
}

#[test]
fn quick_view_and_surface_controls_work_during_an_orbit_drag() {
    use egui::accesskit::{Action, ActionRequest, TreeId};

    let mut harness = UiHarness::new();
    harness.ctx.enable_accesskit();
    harness.app.set_tool(Tool::Orbit);
    harness.frame(vec![]);
    harness.time += 1.;
    let viewport = harness.app.viewport;
    let start = viewport.center();
    let yaw = harness.app.doc.camera.yaw;
    harness.pointer(start, egui::PointerButton::Middle, true);
    let output = harness.frame(vec![egui::Event::PointerMoved(
        start + egui::vec2(40., 12.),
    )]);
    assert!(harness.app.navigating());
    assert_ne!(harness.app.doc.camera.yaw, yaw);

    let nodes = output.platform_output.accesskit_update.unwrap().nodes;
    let control = |label| {
        let (id, node) = nodes
            .iter()
            .find(|(_, node)| node.label() == Some(label))
            .unwrap_or_else(|| panic!("missing {label}"));
        assert!(!node.is_disabled(), "{label}");
        *id
    };
    control(tr!("orbit.set_focus"));
    let top = control("Top");
    let x_ray = control("X-Ray");
    let activate = |target_node| {
        egui::Event::AccessKitActionRequest(ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node,
            data: None,
        })
    };
    harness.frame(vec![activate(top), activate(x_ray)]);
    assert_eq!(harness.app.doc.camera.standard_view(), Some(benchup_core::StandardView::Top));
    assert!(harness.app.doc.display.x_ray);
    assert!(harness.app.view_transition.is_none());
    harness.pointer(start + egui::vec2(40., 12.), egui::PointerButton::Middle, false);
    assert!(harness.app.gesture.is_none());
}

#[test]
fn quick_view_buttons_switch_projection_and_restore_through_preferences() {
    use benchup_core::{Projection, StandardView};

    let mut harness = UiHarness::new();
    let camera = harness.app.doc.camera.clone();
    let revision = harness.app.document_model.revision();
    let rect = harness.app.viewport;
    for (label, view) in [
        ("Front", StandardView::Front),
        ("Side", StandardView::Right),
        ("Top", StandardView::Top),
    ] {
        let button = harness.label_in(label, rect);
        harness.click(button);
        assert_eq!(harness.app.doc.camera.standard_view(), Some(view));
        assert_eq!(harness.app.doc.camera.projection, Projection::Parallel);
        assert_eq!(harness.app.doc.camera.target, camera.target);
        assert_eq!(harness.app.doc.camera.distance, camera.distance);
        assert!(harness.app.gesture.is_none());
        assert_eq!(harness.app.document_model.revision(), revision);
    }

    assert!(harness.app.view_transition.is_some());
    let mut storage = MemoryStorage::default();
    harness
        .app
        .persist_inspector_changes(&harness.ctx, Some(&mut storage), false);
    let mut restored = BenchUpApp::with_document(Document::default(), None, true);
    restored.restore_inspector_preferences(&egui::Context::default(), Some(&storage));
    assert_eq!(restored.doc.camera, harness.app.doc.camera);
    assert!(restored.view_transition.is_none());

    let button = harness.label_in("3D", rect);
    harness.click(button);
    assert_eq!(harness.app.doc.camera, camera);
}

#[test]
fn orbit_options_are_inline_before_surface_modes() {
    let mut harness = UiHarness::new();
    harness.app.set_tool(Tool::Orbit);
    harness.frame(vec![]);
    harness.frame(vec![]);
    let viewport = harness.app.viewport;
    let focus = harness.label_in(tr!("orbit.set_focus"), viewport);
    let origin = harness.label_in(harness.app.orbit_origin.label(), viewport);
    let wood = harness.label_in(tr!("design.wood"), viewport);
    assert!(focus.x < origin.x && origin.x < wood.x);
    assert!((focus.y - wood.y).abs() <= 1.);
    assert!((origin.y - wood.y).abs() <= 1.);
    let output = harness.frame(vec![]);
    let outline = |point| {
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect)
                    if rect.rect.contains(point)
                        && rect.stroke.width > 0.
                        && [8, 9].iter().any(|&radius| {
                            rect.corner_radius == egui::CornerRadius::same(radius)
                        }) =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .expect("viewport control outline")
    };
    let strip = outline(wood);
    for point in [focus, origin] {
        let control = outline(point);
        assert!((control.top() - strip.top()).abs() <= 1.);
        assert!((control.bottom() - strip.bottom()).abs() <= 1.);
    }
}

#[test]
fn appearance_buttons_save_without_editing_the_project() {
    use benchup_core::FaceStyle;

    let mut harness = UiHarness::new();
    let rect = harness.app.viewport;
    let revision = harness.app.document_model.revision();
    let mut storage = MemoryStorage::default();

    let shape = harness.label_in("Shape", rect);
    harness.click(shape);
    assert_eq!(harness.app.doc.display.face_style, FaceStyle::Shaded);
    for (label, grain, x_ray) in [
        ("Wood", false, false),
        ("X-Ray", false, true),
        ("Grain", true, false),
    ] {
        let button = harness.label_in(label, rect);
        harness.click(button);
        assert_eq!(harness.app.doc.display.grain_direction, grain);
        assert_eq!(harness.app.doc.display.x_ray, x_ray);
        assert_eq!(harness.app.document_model.revision(), revision);
        assert!(!harness.app.project.modified);

        let before = storage.flushes;
        harness
            .app
            .persist_inspector_changes(&harness.ctx, Some(&mut storage), false);
        assert!(storage.flushes > before);
        let mut restored = BenchUpApp::with_document(Document::default(), None, true);
        restored.restore_inspector_preferences(&egui::Context::default(), Some(&storage));
        assert_eq!(restored.doc.display, harness.app.doc.display);
    }

    let materials = harness.label_in("Materials", rect);
    harness.click(materials);
    assert_eq!(harness.app.doc.display.face_style, FaceStyle::Materials);
}

#[test]
fn quick_view_motion_retargets_from_the_visible_camera_and_yields_to_canvas_input() {
    use super::quick_views::VIEW_TRANSITION_DURATION;

    let mut harness = UiHarness::new();
    let rect = harness.app.viewport;
    let front = harness.label_in("Front", rect);
    let top = harness.label_in("Top", rect);
    harness.click(front);
    let destination = harness.app.doc.camera.clone();
    harness.time += 0.07;
    harness.pointer(top, egui::PointerButton::Primary, true);
    let visible = harness
        .app
        .view_transition
        .as_ref()
        .unwrap()
        .sample(&destination, harness.time + 0.01)
        .unwrap();
    assert!(visible.projection_blend.is_some());
    harness.pointer(top, egui::PointerButton::Primary, false);
    let destination = harness.app.doc.camera.clone();
    assert_eq!(
        harness
            .app
            .view_transition
            .as_ref()
            .unwrap()
            .sample(&destination, harness.time),
        Some(visible)
    );

    harness.pointer(rect.center(), egui::PointerButton::Primary, true);
    assert!(harness.app.view_transition.is_none());
    assert!(harness.app.gesture.is_some());
    assert!(harness.app.doc.camera.projection_blend.is_none());
    harness.pointer(rect.center(), egui::PointerButton::Primary, false);

    harness.click(front);
    let destination = harness.app.doc.camera.clone();
    harness.time += VIEW_TRANSITION_DURATION;
    harness.frame(vec![]);
    assert!(harness.app.view_transition.is_none());
    assert_eq!(harness.app.doc.camera, destination);
}
