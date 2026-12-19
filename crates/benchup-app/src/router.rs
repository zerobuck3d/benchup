use super::*;
use benchup_core::{
    router::{Profile, Settings},
    tr,
};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Preferences {
    // Expansion uses the shared "router" section key. Serde ignores the old
    // standalone panel's `open` field when loading existing preferences.
    pub settings: Settings,
    pub brush: bool,
    pub shaping_orbit: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            brush: false,
            shaping_orbit: false,
            settings: Settings {
                profile: Profile::None,
                ..Default::default()
            },
        }
    }
}

#[derive(Default)]
struct ProfileInteraction {
    activated: bool,
}

fn apply_draft(model: &mut Model, draft: &BTreeMap<u64, Settings>) {
    for (&edge, &settings) in draft {
        if settings.profile == Profile::None {
            model.routes.remove(&edge);
        } else {
            model.routes.insert(edge, settings);
        }
    }
}

#[derive(Default)]
pub(super) struct Editor {
    pub(super) active: bool,
    pub(super) reveal: bool,
    pub(super) scroll_to: bool,
    selection: BTreeSet<u64>,
    board: Option<Target>,
    scope: Option<u64>,
    rims: Option<(u64, [BTreeSet<u64>; 2])>,
    surface: bool,
    surface_revision: Option<u64>,
    original: BTreeMap<u64, Option<Settings>>,
    draft: BTreeMap<u64, Settings>,
    validation: Option<Validation>,
    evaluation: benchup_core::joinery::EvaluationCache,
}

/// A grouped piece or the loose geometry at the document root. This is editor
/// state only; machining settings stay attached to their original document edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Loose,
    Object(u64),
}

impl Target {
    fn for_edge(model: &Model, edge: u64) -> Option<Self> {
        model
            .edges
            .contains_key(&edge)
            .then(|| model.parent(edge).map_or(Self::Loose, Self::Object))
    }

    fn protected(self, model: &Model, edges: &BTreeSet<u64>) -> bool {
        if model.locked.is_empty() {
            return false;
        }
        match self {
            Self::Object(id) => model.selection_protected(&BTreeSet::from([id])),
            Self::Loose => edges.iter().any(|edge| {
                model
                    .route_entities(*edge)
                    .is_ok_and(|ids| model.selection_protected(&ids))
            }),
        }
    }
}

struct Validation {
    revision: u64,
    draft: BTreeMap<u64, Settings>,
    result: benchup_core::joinery::GeometryEvaluation,
}

fn size_field(ui: &mut egui::Ui, id: &str, label: &str, meters: &mut f64) {
    let mut mm = *meters * 1000.;
    if crate::inspector_table::inspector_field(ui, id, label, |ui| {
        ui.add(
            egui::DragValue::new(&mut mm)
                .range(*Settings::SIZE.start() * 1000. ..=*Settings::SIZE.end() * 1000.)
                .speed(0.1)
                .suffix(tr!("joinery.mm")),
        )
    })
    .changed()
    {
        *meters = mm / 1000.;
    }
}

pub(super) const SHAPING_PROFILES: [Profile; 4] = [
    Profile::Roundover,
    Profile::Chamfer,
    Profile::Cove,
    Profile::Ogee,
];

/// Match the joinery cards: responsive tiles, visible selection, tooltips and
/// keyboard navigation. Selection still writes the persisted Settings field.
fn profile_selector(ui: &mut egui::Ui, current: &mut Profile, shaping: bool) -> ProfileInteraction {
    if shaping {
        let other = [
            Profile::Bevel,
            Profile::Rabbet,
            Profile::Groove,
            Profile::Bead,
        ];
        // Quick profiles already live in the Shaping rail. Keep the other bits here.
        let mut result = ProfileInteraction::default();
        sidebar::inspector_section(
            ui,
            tr!("shaping.more_profiles"),
            "shaping/more_profiles",
            false,
            |ui| {
                result = profile_grid(ui, current, true, &other);
            },
        );
        return result;
    }
    profile_grid(ui, current, false, &Profile::ALL)
}

fn profile_grid(
    ui: &mut egui::Ui,
    current: &mut Profile,
    shaping: bool,
    profiles: &[Profile],
) -> ProfileInteraction {
    let mut interaction = ProfileInteraction::default();
    let colors = Palette::for_ui(ui);
    let spacing = ui.spacing().item_spacing.x;
    let min_width = if shaping { 60. } else { 145. };
    let columns = ((ui.available_width() + spacing) / (min_width + spacing))
        .floor()
        .clamp(1., if shaping { 4. } else { 3. }) as usize;
    let width = ((ui.available_width() - spacing * (columns - 1) as f32) / columns as f32).max(1.);
    let mut responses = Vec::new();
    ui.push_id("route_profile", |ui| {
        let split = usize::from(profiles.first() == Some(&Profile::None));
        for row in profiles[..split]
            .chunks(1)
            .chain(profiles[split..].chunks(columns))
        {
            let width = if row[0] == Profile::None {
                ui.available_width()
            } else {
                width
            };
            ui.horizontal(|ui| {
                for &profile in row {
                    let mut response = ui
                        .push_id(profile as u8, |ui| {
                            ui.add_sized(
                                [
                                    width,
                                    if profile == Profile::None {
                                        if shaping { 32. } else { 48. }
                                    } else if shaping {
                                        62.
                                    } else {
                                        111.
                                    },
                                ],
                                egui::Button::new("").selected(*current == profile),
                            )
                        })
                        .inner
                        .on_hover_text(profile.label());
                    if response.clicked() {
                        *current = profile;
                        interaction.activated = true;
                        response.mark_changed();
                    }
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::Role::RadioButton,
                            ui.is_enabled(),
                            *current == profile,
                            profile.label(),
                        )
                    });
                    if ui.is_rect_visible(response.rect) {
                        let p = ui.painter().with_clip_rect(response.rect.shrink(3.));
                        if profile == Profile::None {
                            let center =
                                egui::pos2(response.rect.left() + 26., response.rect.center().y);
                            p.circle_stroke(center, 10., Stroke::new(1.5, colors.ink));
                            p.line_segment(
                                [center + egui::vec2(-7., 7.), center + egui::vec2(7., -7.)],
                                Stroke::new(1.5, colors.ink),
                            );
                            p.text(
                                response.rect.center(),
                                Align2::CENTER_CENTER,
                                profile.label(),
                                FontId::proportional(12.),
                                colors.ink,
                            );
                        } else {
                            profile_icon(
                                &p,
                                Rect::from_min_max(
                                    response.rect.min + egui::vec2(12., 8.),
                                    egui::pos2(
                                        response.rect.right() - 12.,
                                        response.rect.top() + if shaping { 31. } else { 76. },
                                    ),
                                ),
                                profile,
                                colors.ink,
                                ui.is_enabled(),
                            );
                            let mut label = egui::text::LayoutJob::simple(
                                profile.label().to_owned(),
                                FontId::proportional(12.),
                                colors.ink,
                                width - 4.,
                            );
                            label.halign = egui::Align::Center;
                            let galley = ui.fonts_mut(|fonts| fonts.layout_job(label));
                            p.galley(
                                egui::pos2(
                                    response.rect.center().x,
                                    response.rect.top() + if shaping { 34. } else { 82. },
                                ),
                                galley,
                                colors.ink,
                            );
                        }
                        if *current == profile {
                            let y = if profile == Profile::None {
                                response.rect.center().y
                            } else {
                                response.rect.top() + 13.
                            };
                            let center = egui::pos2(response.rect.right() - 14., y);
                            p.add(egui::Shape::line(
                                vec![center + egui::vec2(-4., 0.), center + egui::vec2(-1., 3.), center + egui::vec2(5., -4.)],
                                Stroke::new(1.6, colors.ink),
                            ));
                        }
                        if response.has_focus() {
                            p.rect_stroke(
                                response.rect.shrink(2.),
                                4,
                                Stroke::new(1.5, colors.ink),
                                egui::StrokeKind::Inside,
                            );
                        }
                    }
                    responses.push((profile, response));
                }
            });
        }
    });
    if ui.is_enabled()
        && let Some(index) = responses.iter().position(|(_, r)| r.has_focus())
    {
        let step = ui.input(|i| {
            if i.key_pressed(Key::ArrowRight) {
                1
            } else if i.key_pressed(Key::ArrowLeft) {
                -1
            } else if i.key_pressed(Key::ArrowDown) {
                columns as isize
            } else if i.key_pressed(Key::ArrowUp) {
                -(columns as isize)
            } else {
                0
            }
        });
        if step != 0 {
            let next = if !shaping && index == 0 && step == columns as isize {
                1
            } else if !shaping && index <= columns && step == -(columns as isize) {
                0
            } else {
                (index as isize + step).clamp(0, responses.len() as isize - 1) as usize
            };
            *current = responses[next].0;
            interaction.activated = true;
            responses[next].1.request_focus();
        }
    }
    interaction
}

fn profile_boundary(profile: Profile) -> Vec<egui::Vec2> {
    let v = egui::vec2;
    let quarter = |radius: f32, origin: egui::Vec2, convex: bool| {
        (0..=16).map(move |i| {
            let angle = std::f32::consts::FRAC_PI_2 * i as f32 / 16.;
            origin
                + radius
                    * if convex {
                        v(1. - angle.cos(), 1. - angle.sin())
                    } else {
                        v(angle.sin(), angle.cos())
                    }
        })
    };
    match profile {
        Profile::None => vec![v(0., 0.)],
        Profile::Chamfer => vec![v(0., 0.85), v(0.85, 0.)],
        Profile::Bevel => vec![v(0., 0.45), v(0.95, 0.)],
        Profile::Roundover => quarter(0.9, egui::Vec2::ZERO, true).collect(),
        Profile::Cove => quarter(0.9, egui::Vec2::ZERO, false).collect(),
        Profile::Rabbet => vec![v(0., 0.55), v(0.85, 0.55), v(0.85, 0.)],
        Profile::Groove => vec![
            v(0., 0.),
            v(0.3, 0.),
            v(0.3, 0.5),
            v(0.75, 0.5),
            v(0.75, 0.),
        ],
        Profile::Ogee => quarter(0.45, v(0., 0.45), true)
            .chain(quarter(0.45, v(0.45, 0.), false).skip(1))
            .collect(),
        Profile::Bead => std::iter::once(v(0., 1.05))
            .chain(quarter(0.75, v(0.2, 0.2), true))
            .chain(std::iter::once(v(1.05, 0.)))
            .collect(),
    }
}

pub(super) fn profile_tile_icon(p: &egui::Painter, rect: Rect, profile: Profile, ink: Color32) {
    let rect = rect.shrink(1.);
    let scale = rect.width() / 1.5;
    let mut edge = vec![rect.left_bottom()];
    edge.extend(profile_boundary(profile).into_iter().map(|v| rect.min + v * scale));
    edge.push(rect.right_top());
    p.add(egui::Shape::line(edge, Stroke::new(1.6, ink)));
    p.extend(egui::Shape::dashed_line(
        &[rect.left_bottom(), rect.right_bottom(), rect.right_top()],
        Stroke::new(1., ink),
        2.,
        2.,
    ));
}

/// Cross sections show the retained wood and highlighted cutting boundary.
/// Triangulate spans in one mesh so concave profiles fill without antialiased seams.
pub(super) fn profile_icon(
    p: &egui::Painter,
    rect: Rect,
    profile: Profile,
    ink: Color32,
    enabled: bool,
) {
    let v = egui::vec2;
    let boundary = profile_boundary(profile);
    let scale = rect.width().min(rect.height()) / 1.5;
    let span = (rect.width() / scale - 0.15).max(1.35);
    let origin = rect.center() - v(span / 2., 0.675) * scale;
    let at = |point: egui::Vec2| origin + point * scale;
    let wood = Color32::from_rgb(207, 165, 107).gamma_multiply(if enabled { 1. } else { 0.45 });
    let cut = if enabled {
        Color32::from_rgb(66, 140, 194)
    } else {
        ink
    };
    let mut path: Vec<_> = boundary.iter().copied().map(at).collect();
    let last = *boundary.last().unwrap();
    let final_span = [last, v(span, 0.)];
    let mut fill = egui::Mesh::default();
    for pair in boundary.windows(2).chain(std::iter::once(&final_span[..])) {
        if pair[1].x > pair[0].x {
            let base = fill.vertices.len() as u32;
            for point in [pair[0], pair[1], v(pair[1].x, 1.35), v(pair[0].x, 1.35)] {
                fill.colored_vertex(at(point), wood);
            }
            fill.add_triangle(base, base + 1, base + 2);
            fill.add_triangle(base, base + 2, base + 3);
        }
    }
    p.add(egui::Shape::mesh(fill));
    path.extend([at(v(span, 0.)), at(v(span, 1.35)), at(v(0., 1.35))]);
    p.add(egui::Shape::closed_line(path, Stroke::new(1.2, ink)));
    p.add(egui::Shape::line(
        vec![at(v(0., 1.1)), at(v(0., 0.)), at(v(1.1, 0.))],
        Stroke::new(1., ink.gamma_multiply(0.25)),
    ));
    p.add(egui::Shape::line(
        boundary.into_iter().map(at).collect(),
        Stroke::new(2.2, cut),
    ));
}

fn profile_dimensions(ui: &mut egui::Ui, settings: &mut Settings, surface: bool) {
    use crate::inspector_table::inspector_field;
    if settings.profile == Profile::None {
        return;
    }
    let width = if surface {
        tr!("router.width")
    } else {
        match settings.profile {
            Profile::Roundover | Profile::Cove | Profile::Bead => tr!("router.radius"),
            Profile::Ogee => tr!("router.size"),
            _ => tr!("router.width"),
        }
    };
    size_field(ui, "width", width, &mut settings.width);
    if surface
        && !matches!(
            settings.profile,
            Profile::Bevel | Profile::Groove | Profile::Rabbet
        )
    {
        size_field(ui, "depth", tr!("router.depth"), &mut settings.depth);
    }
    match settings.profile {
        Profile::Bevel => {
            inspector_field(ui, "angle", tr!("router.angle"), |ui| {
                ui.add(
                    egui::DragValue::new(&mut settings.angle_degrees)
                        .range(Settings::ANGLE)
                        .suffix(tr!("joinery.degree_symbol")),
                )
            });
        }
        Profile::Rabbet | Profile::Groove => {
            size_field(ui, "depth", tr!("router.depth"), &mut settings.depth);
            if settings.profile == Profile::Groove && !surface {
                size_field(ui, "offset", tr!("router.offset"), &mut settings.offset);
            }
        }
        Profile::Bead => {
            size_field(ui, "shoulder", tr!("router.shoulder"), &mut settings.offset);
        }
        _ => {}
    }
    if !surface
        && matches!(
            settings.profile,
            Profile::Bevel | Profile::Rabbet | Profile::Groove
        )
    {
        ui.control_checkbox(&mut settings.reverse, tr!("router.reverse"));
    }
}

impl BenchUpApp {
    pub(super) fn selected_route_at(&mut self, pos: Pos2) -> Option<u64> {
        if !self
            .selected
            .iter()
            .any(|id| self.doc.model.routes.contains_key(id))
        {
            return None;
        }
        let edge = self.router_edge_at(pos)?;
        (self.selected.contains(&edge) && self.doc.model.routes.contains_key(&edge)).then_some(edge)
    }

    pub(super) fn add_route_selection(
        &self,
        mesh: &mut renderer::Mesh,
        camera: &Camera,
        model: &Model,
        selected_color: Color32,
        hover_color: Color32,
    ) {
        if self.history_preview.is_some() {
            return;
        }
        for id in self
            .selected
            .iter()
            .copied()
            .chain(self.hover.filter(|id| !self.selected.contains(id)))
        {
            if let Some(control) = model.routing_appearance.edge_controls.get(&id)
                && !control.hidden
                && control.parent.is_none_or(|parent| !model.is_hidden(parent))
            {
                let color = if self.selected.contains(&id) {
                    selected_color
                } else {
                    hover_color
                };
                mesh.set_entity(Some(id));
                mesh.world_line(camera, control.points[0], control.points[1], 3., color);
                mesh.set_entity(None);
            }
        }
    }

    pub(super) fn close_router(&mut self) {
        if self.tool == Tool::Router {
            self.set_tool(Tool::Select);
        }
        self.router_editor = Default::default();
    }

    pub(super) fn router_edge_at(&mut self, pos: Pos2) -> Option<u64> {
        self.prepare_picking();
        let model = &self.doc.model;
        let (edge, _) = self.picking_cache.pick_edge(
            model,
            &self.face_cache,
            &self.entity_cache,
            &self.doc.camera,
            dv(self.viewport.size()),
            dv(pos - self.viewport.min),
            8.,
        )?;
        Target::for_edge(model, edge)?;
        model.entity_in_context(edge)?;
        (!model.is_hidden(edge)).then_some(edge)
    }

    pub(super) fn shaping_brush_profile(&self) -> Option<Profile> {
        let profile = self.router.settings.profile;
        (self.main_section == MainSection::Shaping
            && self.tool == Tool::Router
            && self.router.brush
            && SHAPING_PROFILES.contains(&profile))
            .then_some(profile)
    }

    pub(super) fn router_click(&mut self, pos: Pos2, ctx: &egui::Context) {
        let brush = self.shaping_brush_profile();
        let Some(edge) = self.router_edge_at(pos) else {
            self.say(ctx, if brush.is_some() {
                tr!("shaping.apply_profile")
            } else {
                Tool::Router.instructions()
            });
            return;
        };
        if self.doc.model.parent(edge) != self.doc.model.edit_context {
            if self.doc.model.is_locked(edge) {
                self.say(ctx, tr!("app.unlock_the_object_before_opening_it"));
                return;
            }
            // Open each enclosing assembly down to the edge's own group.
            while let Some(owner) = self.doc.model.entity_in_context(edge) {
                if owner == edge {
                    break;
                }
                if !self.doc.model.enter_object(owner) {
                    return;
                }
            }
            self.outliner_anchor = None;
            self.selected.clear();
            self.hover = None;
            self.notice = None;
        }
        // Switching tools clears the transient router editor. Rebuild it after
        // the switch so the Router section shows the clicked edge's profile.
        self.set_tool(Tool::Select);
        self.inspect_router_edge(edge, ctx);
        if let Some(profile) = brush {
            self.shaping_profile_choice(profile, ctx);
        }
    }

    fn load_route_edges(&mut self, board: Target, edges: BTreeSet<u64>) {
        let model = &self.doc.model;
        let original: BTreeMap<_, _> = edges
            .into_iter()
            .filter(|id| Target::for_edge(model, *id) == Some(board))
            .map(|id| (id, model.routes.get(&id).copied()))
            .collect();
        let draft = original
            .iter()
            .map(|(&id, settings)| {
                (
                    id,
                    settings.unwrap_or(Settings {
                        profile: Profile::None,
                        ..self.router.settings
                    }),
                )
            })
            .collect();
        self.router_editor = Editor {
            active: self.router_editor.active,
            reveal: self.router_editor.reveal,
            scroll_to: self.router_editor.scroll_to,
            selection: self.selected.clone(),
            board: Some(board),
            scope: model.edit_context,
            rims: None,
            surface: original.keys().any(|id| model.route_on_surface(*id)),
            surface_revision: None,
            original,
            draft,
            validation: None,
            evaluation: Default::default(),
        };
    }

    fn route_lease_targets(&self, board: Target, edges: &BTreeSet<u64>) -> Option<BTreeSet<u64>> {
        let model = &self.doc.model;
        edges
            .iter()
            .map(|id| {
                (Target::for_edge(model, *id) == Some(board) && !model.is_hidden(*id))
                    .then(|| model.entity_in_context(*id))
                    .flatten()
            })
            .collect()
    }

    fn route_edges_editable(
        &self,
        ctx: &egui::Context,
        board: Target,
        edges: &BTreeSet<u64>,
    ) -> bool {
        !self.project.blocked()
            && self.history_preview.is_none()
            && self.shared_edit_allowed(ctx)
            && !board.protected(&self.doc.model, edges)
            && self
                .route_lease_targets(board, edges)
                .is_some_and(|targets| self.shared_fastener_edit_allowed(ctx, &targets))
    }

    fn validate_router_draft(&mut self, ctx: &egui::Context) {
        if self.router_editor.draft.is_empty() {
            self.router_editor.validation = None;
            return;
        }
        let revision = self.document_revision(ctx);
        let editor = &mut self.router_editor;
        if editor
            .validation
            .as_ref()
            .is_some_and(|preview| preview.revision == revision && preview.draft == editor.draft)
        {
            return;
        }
        let mut source = self.doc.model.clone();
        super::joinery::scope_joints_for_view(&mut source);
        apply_draft(&mut source, &editor.draft);
        editor.validation = Some(Validation {
            revision,
            draft: editor.draft.clone(),
            result: editor.evaluation.evaluate(&source),
        });
    }

    /// Reveal Router on tool activation or when the Router tool inspects an edge. Disclosure
    /// state is then owned by the shared, immediately persisted preferences.
    pub(super) fn reveal_router_section(&mut self, ctx: &egui::Context) {
        if !std::mem::take(&mut self.router_editor.reveal) {
            return;
        }
        self.inspector = true;
        self.router_editor.active = true;
        self.fasteners.open = false;
        let key = if self.main_section == MainSection::Shaping {
            sidebar::DockSection::key(shaping_stage::ShapingSection::Editor)
        } else {
            "router"
        };
        sidebar::set_section_open(ctx, key, true);
        self.router_editor.scroll_to = true;
        ctx.request_repaint();
    }

    pub(super) fn inspect_router_edge(&mut self, edge: u64, ctx: &egui::Context) {
        self.inspect_router_edges(BTreeSet::from([edge]), ctx);
    }

    pub(super) fn inspect_router_edges(&mut self, edges: BTreeSet<u64>, ctx: &egui::Context) {
        let Some(board) = edges
            .first()
            .and_then(|edge| Target::for_edge(&self.doc.model, *edge))
        else {
            return;
        };
        if let Some(targets) = self.route_lease_targets(board, &edges) {
            self.selected = targets;
        }
        self.load_route_edges(board, edges);
        self.router_editor.reveal = true;
        self.reveal_router_section(ctx);
    }

    pub(super) fn router_selection_click(&mut self, pos: Pos2, hit: u64) {
        // Selection still resolves grouped geometry to its normal selectable
        // owner. Keep the actual clicked edge only in the transient editor.
        let edge = if self.doc.model.edges.contains_key(&hit) {
            Some(hit)
        } else if self.doc.model.objects.contains_key(&hit) {
            self.router_edge_at(pos)
        } else {
            None
        };
        if let Some(edge) = edge
            && self
                .doc
                .model
                .entity_in_context(edge)
                .is_some_and(|id| self.selected.contains(&id))
        {
            let board = Target::for_edge(&self.doc.model, edge).unwrap();
            self.load_route_edges(board, BTreeSet::from([edge]));
        } else {
            self.router_editor = Default::default();
        }
    }

    fn shaping_rims(&mut self, ui: &mut egui::Ui, revision: u64, board: Target) {
        let Target::Object(id) = board else { return };
        if self
            .router_editor
            .rims
            .as_ref()
            .is_none_or(|(r, _)| *r != revision)
        {
            let model = &self.doc.model;
            let mut rims = [BTreeSet::new(), BTreeSet::new()];
            if let Ok(frame) = model.joinery_frame(id)
                && let Some((lo, hi)) = frame.bounds(model, id)
            {
                let size = hi - lo;
                let axis = if size.z <= size.x && size.z <= size.y {
                    2
                } else if size.y <= size.x {
                    1
                } else {
                    0
                };
                for edge in model.objects[&id]
                    .entities
                    .iter()
                    .filter_map(|e| model.edges.get(e))
                {
                    if model.is_hidden(edge.id) || model.is_locked(edge.id) {
                        continue;
                    }
                    let ends =
                        [edge.a, edge.b].map(|v| frame.local(model.vertices[&v].position)[axis]);
                    for (i, plane) in [hi[axis], lo[axis]].into_iter().enumerate() {
                        if ends.iter().all(|v| (v - plane).abs() < 1e-7) {
                            rims[i].insert(edge.id);
                        }
                    }
                }
            }
            self.router_editor.rims = Some((revision, rims));
        }
        let (_, rims) = self.router_editor.rims.as_ref().unwrap();
        if rims.iter().all(BTreeSet::is_empty) {
            return;
        }
        let mut choice = None;
        ui.weak(tr!("sidebar.edges"));
        workshop_controls::group(ui, |ui| {
            for (i, label) in [
                tr!("shaping.upper"),
                tr!("shaping.lower"),
                tr!("shaping.both"),
            ]
            .into_iter()
            .enumerate()
            {
                let active = if i < 2 {
                    self.router_editor.draft.keys().eq(rims[i].iter())
                } else {
                    self.router_editor
                        .draft
                        .keys()
                        .copied()
                        .eq(rims[0].union(&rims[1]).copied())
                };
                if ui
                    .add_enabled(
                        i == 2 || !rims[i].is_empty(),
                        egui::Button::selectable(active, label),
                    )
                    .clicked()
                {
                    choice = Some(i);
                }
            }
        });
        if let Some(i) = choice {
            let ids = if i == 2 {
                rims[0].union(&rims[1]).copied().collect()
            } else {
                rims[i].clone()
            };
            if let Some(targets) = self.route_lease_targets(board, &ids) {
                self.selected = targets;
                self.load_route_edges(board, ids);
            }
        }
    }
    pub(super) fn shaping_profile_choice(&mut self, profile: Profile, ctx: &egui::Context) {
        self.router.settings.profile = profile;
        if self.router_editor.scope == self.doc.model.edit_context
            && self.router_editor.selection == self.selected
            && !self.router_editor.draft.is_empty()
        {
            for settings in self.router_editor.draft.values_mut() {
                settings.profile = profile;
            }
            self.apply_router_profile(ctx);
        }
    }
    pub(super) fn shaping_section_card(&self, ui: &egui::Ui, viewport: Rect, bar: Rect) {
        let Some((&edge, settings)) = self
            .selected
            .iter()
            .find_map(|id| self.doc.model.routes.get_key_value(id))
        else {
            return;
        };
        if viewport.width() < 460. || viewport.height() < 410. {
            return;
        }
        let pos = egui::pos2(viewport.left() + 16., bar.bottom() + 12.);
        egui::Area::new(egui::Id::unique("shaping/profile-section"))
            .fixed_pos(pos)
            .order(egui::Order::Foreground)
            .movable(false)
            .interactable(false)
            .show(ui.ctx(), |ui| {
                let colors = Palette::for_ui(ui);
                egui::Frame::popup(ui.style())
                    .corner_radius(12)
                    .inner_margin(12)
                    .show(ui, |ui| {
                        ui.set_width(216.);
                        ui.label(
                            RichText::new(tr!("shaping.section").to_uppercase())
                                .size(11.)
                                .weak()
                                .strong(),
                        );
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(216., 106.), Sense::hover());
                        profile_icon(
                            ui.painter(),
                            Rect::from_center_size(rect.center(), egui::vec2(176., 62.)),
                            settings.profile,
                            colors.ink,
                            true,
                        );
                        let width = crate::cutting_plan::metric_length(
                            (settings.width * 10000.).round() as u64,
                        );
                        ui.label(format!(
                            "{} · {} · {}",
                            settings.profile.label(),
                            width,
                            tr!("router.edge", id = edge)
                        ));
                    });
            });
    }
    pub(super) fn router_contents(&mut self, ui: &mut egui::Ui) {
        if self.router_editor.scope != self.doc.model.edit_context
            || self.router_editor.selection != self.selected
        {
            self.router_editor = Editor {
                active: self.router_editor.active,
                scroll_to: self.router_editor.scroll_to,
                ..Default::default()
            };
        }
        let selected_edge = self
            .selected
            .iter()
            .copied()
            .find(|id| self.doc.model.edges.contains_key(id));
        if self.router_editor.board.is_none()
            && let Some(edge) = selected_edge
        {
            let board = Target::for_edge(&self.doc.model, edge).unwrap();
            self.load_route_edges(board, self.selected.clone());
        }
        if self.selected.is_empty()
            || !self
                .router_editor
                .draft
                .keys()
                .any(|id| self.doc.model.edges.contains_key(id))
        {
            ui.text_weak(if self.shaping_brush_profile().is_some() {
                tr!("shaping.apply_profile")
            } else {
                tr!("router.select_edges")
            });
            self.router_editor.validation = None;
            return;
        }
        let ctx = ui.ctx().clone();
        let scope = self.doc.model.edit_context;
        let board = self
            .router_editor
            .board
            .unwrap_or_else(|| scope.map_or(Target::Loose, Target::Object));
        if self.router_editor.board != Some(board) {
            self.load_route_edges(board, self.selected.clone());
        } else if self.router_editor.original.iter().any(|(id, original)| {
            Target::for_edge(&self.doc.model, *id) != Some(board)
                || self.doc.model.routes.get(id).copied() != *original
        }) {
            self.load_route_edges(board, self.router_editor.draft.keys().copied().collect());
        }
        let revision = self.document_revision(&ctx);
        if self.router_editor.surface_revision != Some(revision) {
            self.router_editor.surface = self
                .router_editor
                .draft
                .keys()
                .any(|id| self.doc.model.route_on_surface(*id));
            self.router_editor.surface_revision = Some(revision);
        }
        let mut settings = self
            .router_editor
            .draft
            .values()
            .next()
            .copied()
            .unwrap_or(self.router.settings);
        let previous = settings;
        // Keep the current cut's dimensions in reach above the gallery in Shaping.
        let shaping = self.main_section == MainSection::Shaping;
        if shaping {
            ui.heading(settings.profile.label());
            if let Some(id) = selected_edge
                .and_then(|id| self.doc.model.parent(id))
                .and_then(|id| self.doc.model.objects.get(&id))
            {
                ui.text_weak(&id.name);
            }
            ui.separator();
        } else {
            ui.text_label(tr!("router.profile"));
        }
        let interaction = profile_selector(ui, &mut settings.profile, shaping);
        if shaping {
            ui.separator();
            ui.label(
                RichText::new(settings.profile.label().to_uppercase())
                    .small()
                    .weak(),
            );
        }
        if shaping
            && !self.router_editor.surface
            && matches!(
                settings.profile,
                Profile::Roundover | Profile::Cove | Profile::Chamfer
            )
        {
            let label = if settings.profile == Profile::Chamfer {
                tr!("router.width")
            } else {
                tr!("router.radius")
            };
            let mut mm = settings.width * 1000.;
            let response = ControlPalette::for_ui(ui).dimension_frame(ui, 8, true, |ui| {
                ui.set_width((ui.available_width() * 0.5).max(72.));
                ui.label(RichText::new(label).weak().size(11.));
                ui.horizontal(|ui| {
                    let response = ui
                        .add(
                            egui::DragValue::new(&mut mm)
                                .range(
                                    *Settings::SIZE.start() * 1000.
                                        ..=*Settings::SIZE.end() * 1000.,
                                )
                                .speed(0.1),
                        )
                        .accessible_name(label);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(tr!("joinery.mm").trim()).small().weak())
                    });
                    response
                })
                .inner
            });
            if response.changed() {
                settings.width = mm / 1000.;
            }
        } else {
            profile_dimensions(ui, &mut settings, self.router_editor.surface);
        }
        if shaping {
            self.shaping_rims(ui, revision, board);
            ui.separator();
            ui.label(
                RichText::new(tr!("shaping.method").to_uppercase())
                    .small()
                    .weak()
                    .strong(),
            );
            let meters: f64 = self
                .router_editor
                .draft
                .keys()
                .filter_map(|id| self.doc.model.edges.get(id))
                .map(|e| self.doc.model.edge_length(e))
                .sum();
            let allowance =
                self.router_rates.setup_minutes + meters * self.router_rates.minutes_per_meter;
            egui::Frame::new()
                .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                .corner_radius(9)
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr!("router.router"));
                        ui.label(RichText::new(settings.profile.label()).strong());
                        ui.label(RichText::new(time_estimates::format_minutes(allowance)).weak());
                    });
                });
            if ui
                .button(tr!("common.remove"))
                .on_hover_text(tr!("router.none"))
                .clicked()
            {
                self.shaping_profile_choice(Profile::None, &ctx);
                return;
            }
        }
        if interaction.activated || settings != previous {
            self.router.settings = settings;
            for draft in self.router_editor.draft.values_mut() {
                *draft = settings;
            }
            self.apply_router_profile(&ctx);
        }
    }

    fn apply_router_profile(&mut self, ctx: &egui::Context) -> bool {
        let Some(board) = self.router_editor.board else {
            return false;
        };
        let edges: BTreeSet<_> = self.router_editor.draft.keys().copied().collect();
        if edges.is_empty() {
            return false;
        }
        if !self.route_edges_editable(ctx, board, &edges) {
            self.say(ctx, tr!("router.protected"));
            return false;
        }
        if self
            .router_editor
            .draft
            .values()
            .all(|settings| settings.profile == Profile::None)
        {
            return self.commit_route_draft(ctx);
        }
        self.validate_router_draft(ctx);
        if let Some((id, error)) = self
            .router_editor
            .validation
            .as_ref()
            .unwrap()
            .result
            .errors
            .iter()
            .find(|(id, _)| Target::for_edge(&self.doc.model, *id) == Some(board))
        {
            self.say(ctx, tr!("router.edge_error", id = id, error = error));
            return false;
        }
        self.commit_route_draft(ctx)
    }

    // The caller checks the evaluated draft and editing permission before committing.
    fn commit_route_draft(&mut self, ctx: &egui::Context) -> bool {
        let before = self.doc.model.clone();
        apply_draft(&mut self.doc.model, &self.router_editor.draft);
        if self.doc.model == before {
            return true;
        }
        if let Err(error) = self.doc.model.validate_routes() {
            self.doc.model = before;
            self.say(ctx, error);
            return false;
        }
        self.finish_edit(tr!("router.applied"), before, ctx);
        for (id, original) in &mut self.router_editor.original {
            *original = self.doc.model.routes.get(id).copied();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_ui::ContextExt as _;

    fn label(shape: &egui::Shape, text: &str) -> Option<Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.job.text == text => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| label(s, text)),
            _ => None,
        }
    }

    #[test]
    fn router_click_opens_the_owning_group_and_returns_to_select_with_its_edge() {
        for depth in 0..=2 {
            for locked in [false, true] {
                let mut model = Model::default();
                model.add_edge(DVec3::ZERO, DVec3::X).unwrap();
                for _ in 0..depth {
                    model
                        .make_object(&model.root_entities(), false, "Assembly")
                        .unwrap();
                }
                let edge = *model.edges.keys().next().unwrap();
                let owner = model.parent(edge);
                if locked && let Some(owner) = owner {
                    model.locked.insert(owner);
                }
                let stock = model.clone();
                let mut app = BenchUpApp::with_document(
                    Document {
                        model,
                        ..Default::default()
                    },
                    None,
                    true,
                );
                app.project.modified = false;
                app.set_tool(Tool::Router);
                app.viewport = Rect::from_min_size(Pos2::new(10., 20.), egui::vec2(800., 600.));
                app.doc.camera.target = DVec3::X * 0.5;
                let point = app.viewport.min
                    + pv(app
                        .doc
                        .camera
                        .project(DVec3::X * 0.5, dv(app.viewport.size()))
                        .unwrap());
                let ctx = egui::Context::default();
                app.router_click(app.viewport.min + egui::vec2(5., 5.), &ctx);
                assert_eq!(app.tool, Tool::Router, "a miss must keep Router active");
                assert!(app.selected.is_empty());
                app.router_click(point, &ctx);
                let blocked = locked && owner.is_some();
                let mut expected = stock;
                expected.edit_context = if blocked { None } else { owner };
                assert_eq!(app.doc.model, expected);
                assert_eq!(app.tool, if blocked { Tool::Router } else { Tool::Select });
                assert!(app.doc.history.is_empty());
                assert!(!app.project.modified);
                if blocked {
                    assert!(app.selected.is_empty());
                    assert!(app.router_editor.draft.is_empty());
                } else {
                    assert_eq!(app.selected, BTreeSet::from([edge]));
                    assert_eq!(app.router_editor.scope, owner);
                    assert!(app.router_editor.draft.contains_key(&edge));
                    assert!(app.inspector);
                    let _ = ctx.run_test_ui(egui::RawInput::default(), |ui| {
                        assert_eq!(
                            sidebar::restored_header_open(ui, "router", false),
                            Some(true)
                        );
                    });
                    // Clicking again inside the open group keeps its scope.
                    app.set_tool(Tool::Router);
                    app.router_click(point, &ctx);
                    assert_eq!(app.doc.model, expected);
                    assert_eq!(app.selected, BTreeSet::from([edge]));
                    assert_eq!(app.tool, Tool::Select);
                }
            }
        }
    }

    #[test]
    fn an_open_line_drawn_on_a_face_applies_a_surface_groove_only_on_activation() {
        for grouped in [false, true] {
            let mut model = Model::default();
            let corners = [DVec3::ZERO, DVec3::X, DVec3::X + DVec3::Y, DVec3::Y];
            for i in 0..4 {
                model.add_edge(corners[i], corners[(i + 1) % 4]).unwrap();
            }
            let face = *model.faces.keys().next().unwrap();
            let normal = benchup_core::faces::plane(&model, &model.faces[&face].vertices)
                .unwrap()
                .normal;
            model.push_pull(face, 0.1 / normal.z).unwrap();
            let group = grouped.then(|| {
                model
                    .make_object(&model.root_entities(), false, "Stock")
                    .unwrap()
            });
            model.edit_context = group;
            let face_count = model.faces.len();
            let edge = model
                .add_edge(DVec3::new(0.2, 0.5, 0.1), DVec3::new(0.8, 0.5, 0.1))
                .unwrap();
            assert_eq!(
                model.faces.len(),
                face_count,
                "an open path must not create a filled face"
            );
            model.edit_context = None;
            let mut app = BenchUpApp::with_document(
                Document {
                    model,
                    ..Default::default()
                },
                None,
                true,
            );
            let stock = app.doc.model.clone();
            let ctx = egui::Context::default();
            app.inspect_router_edge(edge, &ctx);
            assert!(app.router_editor.surface);
            let input = |events| egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(640., 1200.))),
                events,
                ..Default::default()
            };
            let _ = ctx.run_test_ui(input(vec![]), |ui| app.router_contents(ui));
            let output = ctx.run_test_ui(input(vec![]), |ui| app.router_contents(ui));
            let card = output
                .shapes
                .iter()
                .find_map(|s| label(&s.shape, Profile::Groove.label()))
                .unwrap();
            let _ = ctx.run_test_ui(input(vec![egui::Event::PointerMoved(card)]), |ui| {
                app.router_contents(ui)
            });
            assert!(
                app.router_editor.validation.is_none(),
                "hover must not evaluate a routing preview"
            );
            assert_eq!(app.doc.model, stock);
            assert!(app.doc.history.is_empty());
            for pressed in [true, false] {
                let _ = ctx.run_test_ui(
                    input(vec![
                        egui::Event::PointerMoved(card),
                        egui::Event::PointerButton {
                            pos: card,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ]),
                    |ui| app.router_contents(ui),
                );
            }
            assert_eq!(app.doc.model.routes[&edge].profile, Profile::Groove);
            assert_eq!(app.doc.model.vertices, stock.vertices);
            assert!(app.doc.model.evaluate_joinery().errors.is_empty());
            let output = ctx.run_test_ui(input(vec![]), |ui| app.router_contents(ui));
            assert!(
                output
                    .shapes
                    .iter()
                    .any(|s| label(&s.shape, tr!("router.depth")).is_some())
            );
            assert!(app.doc.history.undo(&mut app.doc.model));
            assert!(app.doc.model.routes.is_empty());
        }
    }

    #[test]
    fn ordinary_selection_updates_router_targets_without_revealing_the_inspector() {
        let mut model = Model::default();
        let edge = model.add_edge(DVec3::ZERO, DVec3::X).unwrap();
        let doc = Document { model, ..Default::default() };
        let mut app = BenchUpApp::with_document(doc, None, true);
        app.inspector = false;
        app.selected.insert(edge);
        app.router_selection_click(Pos2::ZERO, edge);
        app.reveal_router_section(&egui::Context::default());
        assert!(app.router_editor.draft.contains_key(&edge));
        assert!(!app.inspector);
        assert!(!app.router_editor.scroll_to);
    }

    #[test]
    fn router_section_requires_an_edge_selection_even_with_router_tool_active() {
        for tool in [Tool::Select, Tool::Router] {
            let mut model = Model::default();
            let edge = model.add_edge(DVec3::ZERO, DVec3::X).unwrap();
            model.add_edge(DVec3::X, DVec3::Y).unwrap();
            model.add_edge(DVec3::Y, DVec3::ZERO).unwrap();
            let face = *model.faces.keys().next().unwrap();
            let mut app = BenchUpApp::with_document(
                Document {
                    model,
                    ..Default::default()
                },
                None,
                true,
            );
            app.set_tool(tool);
            let ctx = egui::Context::default();
            let shows_profiles = |app: &mut BenchUpApp| {
                let output = ctx.run_test_ui(egui::RawInput::default(), |ui| app.router_contents(ui));
                output.shapes.iter().any(|s| label(&s.shape, Profile::Groove.label()).is_some())
            };
            assert!(!shows_profiles(&mut app));
            app.selected.insert(face);
            assert!(!shows_profiles(&mut app));
            app.selected = BTreeSet::from([edge]);
            assert!(shows_profiles(&mut app));
            app.selected.clear();
            assert!(!shows_profiles(&mut app));
            assert!(app.router_editor.validation.is_none());
            assert!(app.doc.history.is_empty());
        }
    }

    #[test]
    fn router_validates_without_editing_stock_and_commits_one_undo_step() {
        let mut model = Model::default();
        let corners = [DVec3::ZERO, DVec3::X, DVec3::X + DVec3::Y, DVec3::Y];
        for i in 0..4 {
            model.add_edge(corners[i], corners[(i + 1) % 4]).unwrap();
        }
        let face = *model.faces.keys().next().unwrap();
        model.push_pull(face, 0.04).unwrap();
        let board = model
            .make_object(&model.root_entities(), false, "Board")
            .unwrap();
        let edge = *model.edges.keys().next().unwrap();
        // Exercise the large-scene cache path with unrelated geometry.
        model.paste_entities(
            &crate::picking::tests::triangle_grid(1024),
            DVec3::splat(5.),
        );
        let source_volume = model.solid_volume(board).unwrap();
        assert!(model.enter_object(board));
        let doc = Document {
            model,
            ..Default::default()
        };
        let mut app = BenchUpApp::with_document(doc, None, true);
        assert!(app.doc.model.enter_object(board) || app.doc.model.edit_context == Some(board));
        app.selected.insert(edge);
        // Router selects the edge and opens its section before applying settings.
        app.set_tool(Tool::Select);
        let ctx = egui::Context::default();
        app.load_route_edges(Target::Object(board), BTreeSet::from([edge]));
        for settings in app.router_editor.draft.values_mut() {
            settings.profile = Profile::Chamfer;
        }
        app.validate_router_draft(&ctx);
        let mut preview = app
            .router_editor
            .validation
            .as_ref()
            .unwrap()
            .result
            .model
            .clone();
        preview.edit_context = None;
        assert!(preview.solid_volume(board).unwrap() < source_volume);
        assert!(app.doc.model.routes.is_empty());
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(800., 600.));
        let render = |app: &mut BenchUpApp| {
            let _ = ctx.run_test_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    ..Default::default()
                },
                |ui| app.paint_scene(ui, rect),
            );
            assert!(
                app.render_face_cache.iter().next().is_some()
                    || app.face_cache.iter().next().is_some()
            );
        };
        render(&mut app);
        let stock = app.doc.model.vertices.clone();
        app.commit_route_draft(&ctx);
        assert!(app.doc.model.routes.contains_key(&edge));
        assert_eq!(app.doc.model.vertices, stock);
        render(&mut app);
        let machined = app.joinery_geometry.result.as_ref().unwrap();
        assert!(machined.errors.is_empty());
        assert!(!machined.model.edges.contains_key(&edge), "applying routing must update the open group immediately");
        assert!(!app.render_model.shared().routing_appearance.faces.is_empty());
        let mut reopened = BenchUpApp::with_document(app.doc.clone(), None, true);
        reopened.doc.model.edit_context = None;
        render(&mut reopened);
        let machined = reopened.joinery_geometry.result.as_ref().unwrap();
        assert!(machined.errors.is_empty());
        assert!(!machined.model.edges.contains_key(&edge));
        assert!(reopened.doc.model.enter_object(board));
        let saved = reopened.doc.model.clone();
        let history_position = reopened.doc.history.position();
        for tool in [Tool::Select, Tool::Router, Tool::Move, Tool::Select] {
            reopened.set_tool(tool);
            render(&mut reopened);
            let machined_in_scope = reopened.joinery_geometry.result.as_ref().unwrap();
            assert!(machined_in_scope.errors.is_empty());
            assert!(!machined_in_scope.model.edges.contains_key(&edge), "routing must stay visible inside its group with {tool:?}");
            let (pick_model, _, _, _) = reopened.joinery_geometry.evaluated_picking(
                &reopened.doc.model, &reopened.doc.display,
            );
            assert!(!pick_model.edges.contains_key(&edge), "picking must use the visible routed geometry");
            assert!(!pick_model.routing_appearance.faces.is_empty());
            assert_eq!(reopened.doc.model, saved);
            assert_eq!(reopened.doc.history.position(), history_position);
        }
        reopened.doc.model.edit_context = None;
        render(&mut reopened);
        assert!(!reopened.joinery_geometry.result.as_ref().unwrap().model.edges.contains_key(&edge));
        assert!(app.doc.history.undo(&mut app.doc.model));
        assert!(app.doc.model.routes.is_empty());
        render(&mut app);
        assert!(app.render_model.shared().edges.contains_key(&edge));
    }
}
