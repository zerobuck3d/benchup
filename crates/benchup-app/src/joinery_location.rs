//! A cached assembly diagram for orientation while the camera is close to a joint.
use super::*;
use std::sync::Arc;

#[derive(Clone, PartialEq)]
struct Key {
    revision: u64,
    members: [u64; 2],
    rect: Rect,
    dark: bool,
}

#[derive(Clone)]
struct Plan {
    key: Key,
    mesh: Arc<egui::Mesh>,
    marker: Option<Pos2>,
}

/// The Location inset and joint focus share the workshop's viewing direction.
pub(super) fn orient(camera: &mut Camera) {
    camera.yaw = 58_f64.to_radians();
    camera.pitch = 26_f64.to_radians();
}

// The fixed camera looks toward the three positive faces of each stock box.
const FACES: [[usize; 4]; 3] = [[1, 3, 7, 5], [2, 3, 7, 6], [4, 5, 7, 6]];

struct Board {
    corners: [DVec3; 8],
    bounds: Rect,
    depth: f64,
    active: bool,
}

/// Portion of a selected face whose ray to the eye crosses a nearer face.
/// Clip in stock coordinates, so a long rail can pass both in front of and
/// behind a post regardless of the order of their centres.
fn covered(face: &[DVec3; 4], cover: &Board, axis: usize, eye: DVec3) -> Vec<DVec3> {
    let [lo, hi] = [cover.corners[0], cover.corners[7]];
    let distance = |p: DVec3| (hi[axis] - p[axis]) / eye[axis];
    if face.iter().all(|&p| distance(p) <= 0.) {
        return Vec::new();
    }
    let mut polygon = grid::clip_polygon(face, distance);
    for edge in [(axis + 1) % 3, (axis + 2) % 3] {
        let at_cover = |p: DVec3| p[edge] + eye[edge] * distance(p);
        polygon = grid::clip_polygon(&polygon, |p| at_cover(p) - lo[edge]);
        polygon = grid::clip_polygon(&polygon, |p| hi[edge] - at_cover(p));
        if polygon.len() < 3 {
            break;
        }
    }
    polygon
}

fn plan(model: &Model, key: Key) -> Plan {
    let mut camera = Camera::default();
    orient(&mut camera);
    let right = camera.right();
    let up = camera.up();
    let toward_eye = camera.eye() - camera.target;
    let project = |p: DVec3| egui::pos2(p.dot(right) as f32, -p.dot(up) as f32);
    let mut boards = Vec::new();
    let mut bounds = Rect::NOTHING;
    for (&id, part) in &model.objects {
        if model.is_hidden(id)
            || part
                .entities
                .iter()
                .any(|child| model.objects.contains_key(child))
        {
            continue;
        }
        if let Some((lo, hi)) = model.selection_bounds(&BTreeSet::from([id])) {
            let corners = std::array::from_fn(|n| {
                DVec3::new(
                    if n & 1 == 0 { lo.x } else { hi.x },
                    if n & 2 == 0 { lo.y } else { hi.y },
                    if n & 4 == 0 { lo.z } else { hi.z },
                )
            });
            let footprint = Rect::from_points(&corners.map(project));
            bounds = bounds.union(footprint);
            boards.push(Board {
                corners,
                bounds: footprint,
                depth: (lo + hi).dot(toward_eye),
                active: key.members.contains(&id),
            });
        }
    }
    let scale = (key.rect.width() / bounds.width().max(0.001))
        .min(key.rect.height() / bounds.height().max(0.001));
    let screen = |p: Pos2| key.rect.center() + (p - bounds.center()) * scale;
    let mut mesh = egui::Mesh::default();
    let mut draw = |polygon: &[DVec3], color| {
        if polygon.len() < 3 {
            return;
        }
        let start = mesh.vertices.len() as u32;
        for &p in polygon {
            mesh.colored_vertex(screen(project(p)), color);
        }
        for i in 2..polygon.len() as u32 {
            mesh.add_triangle(start, start + i - 1, start + i);
        }
    };
    let shaded = |base: Color32| [0.12, 0.065, 0.].map(|t| base.lerp_to_gamma(Color32::BLACK, t));
    let stock = shaded(if key.dark {
        Color32::from_rgb(130, 118, 99)
    } else {
        Color32::from_rgb(220, 210, 190)
    });
    let accent = shaded(if key.dark {
        Color32::from_rgb(239, 151, 80)
    } else {
        Color32::from_rgb(188, 119, 68)
    });
    boards.sort_by(|a, b| a.depth.total_cmp(&b.depth));
    let context = || boards.iter().filter(|b| !b.active);
    for board in context() {
        for (face, color) in FACES.into_iter().zip(stock) {
            draw(&face.map(|i| board.corners[i]), color);
        }
    }
    // Only the six selected faces need depth clipping, once per cached plan.
    // Precompose one layer of wood over the accent. Opaque replacement keeps
    // stacked boards from dimming the selection with every additional layer.
    for board in boards.iter().filter(|b| b.active) {
        for (indices, color) in FACES.into_iter().zip(accent) {
            let face = indices.map(|i| board.corners[i]);
            draw(&face, color);
            for other in context().filter(|b| b.bounds.intersects(board.bounds)) {
                for (axis, tint) in stock.into_iter().enumerate() {
                    let patch = covered(&face, other, axis, toward_eye);
                    draw(&patch, color.lerp_to_gamma(tint, 0.48));
                }
            }
        }
    }
    let marker = (boards.iter().filter(|b| b.active).count() == 2)
        .then(|| model.prepare_joinery(key.members).ok())
        .flatten()
        .map(|stock| {
            let overlap = stock.overlap();
            screen(project(
                overlap
                    .frame
                    .world((overlap.bounds.0 + overlap.bounds.1) * 0.5),
            ))
        });
    Plan {
        key,
        mesh: Arc::new(mesh),
        marker,
    }
}

impl BenchUpApp {
    pub(super) fn joinery_location(&mut self, ui: &mut egui::Ui, members: [u64; 2]) {
        ui.label(
            RichText::new(tr!("joinery.location").to_uppercase())
                .size(11.)
                .strong()
                .color(palette::muted(ui)),
        );
        let (rect, response) = ui.allocate_exact_size(egui::vec2(206., 128.), Sense::click());
        if response
            .on_hover_text(tr!("app.fit_model_to_view"))
            .clicked()
        {
            self.select_joinery_boards(ui.ctx());
        }
        let key = Key {
            revision: self.document_revision(ui.ctx()),
            members,
            rect: rect.shrink(9.),
            dark: ui.visuals().dark_mode,
        };
        let id = ui.make_persistent_id("joinery_location_mesh");
        let cached = ui
            .data(|data| data.get_temp::<Plan>(id))
            .filter(|p| p.key == key)
            .unwrap_or_else(|| {
                let plan = plan(&self.doc.model, key);
                ui.data_mut(|data| data.insert_temp(id, plan.clone()));
                plan
            });
        ui.painter().add(egui::Shape::Mesh(cached.mesh));
        if let Some(point) = cached.marker {
            ui.painter()
                .circle_stroke(point, 5., Stroke::new(2., ACCENT));
            ui.painter().circle_filled(point, 2., ACCENT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Resolve the cached triangle colours in submission order, just as egui
    // does. The inset must not depend on how many layers hide the same point.
    fn sample(plan: &Plan, point: Pos2) -> Color32 {
        let mut result = Color32::TRANSPARENT;
        for indices in plan.mesh.triangles() {
            let [a, b, c] = indices.map(|i| plan.mesh.vertices[i as usize]);
            let side = |p: Pos2, q: Pos2| (q - p).rot90().dot(point - p);
            let signs = [side(a.pos, b.pos), side(b.pos, c.pos), side(c.pos, a.pos)];
            if signs.iter().all(|&s| s > 0.) || signs.iter().all(|&s| s < 0.) {
                result = a.color;
            }
        }
        result
    }

    #[test]
    fn location_distinguishes_front_and_occluded_stock_without_accumulating_layers() {
        for dark in [false, true] {
            let (app, _, members) = super::super::tests::fixture();
            let mut model = app.doc.model;
            let key = Key {
                revision: 1,
                members,
                dark,
                rect: Rect::from_min_size(Pos2::ZERO, egui::vec2(188., 110.)),
            };
            let base = plan(&model, key.clone());
            let marker = base.marker.unwrap();
            let mut camera = Camera::default();
            orient(&mut camera);
            let eye = (camera.eye() - camera.target).normalize();
            let pair = model.copy_entities(&BTreeSet::from(members));
            let behind = model.paste_entities(&pair, -eye);
            let front = model.paste_entities(&pair, eye);
            let one = plan(&model, key.clone());
            let next = model.paste_entities(&pair, eye * 2.);
            let two = plan(&model, key.clone());
            model.hidden.extend(front);
            model.hidden.extend(next);
            let only_behind = plan(&model, key.clone());
            for view in [&one, &two, &only_behind] {
                assert!(view.marker.unwrap().distance(marker) < 0.001);
                assert!(view.mesh.vertices.iter().all(|v| v.color.a() == 255));
            }
            // Sample a point on each member away from the overlapping ends.
            for sign in [-1., 1.] {
                let p = marker + egui::vec2(sign * 38., -sign * 10.);
                let visible = sample(&base, p);
                let covered = sample(&one, p);
                assert_ne!(visible, Color32::TRANSPARENT);
                assert_ne!(visible, covered);
                assert_eq!(sample(&two, p), covered);
                assert_eq!(sample(&only_behind, p), visible);
                assert!(covered.r() > covered.b() + 45, "accent lost: {covered:?}");
            }
            model.hidden.extend(behind);
            model.hidden.insert(members[0]);
            let hidden = plan(&model, key);
            assert!(hidden.marker.is_none());
            assert_eq!(hidden.mesh.vertices.len(), 12);
        }
    }
}
