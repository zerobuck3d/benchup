//! Editing a matched set changes only the draft. Both passes, including the
//! section beneath the handles, go through the same contour as a routed edge.
use super::*;
use egui::vec2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) enum SetView {
    #[default]
    Draw,
    Detail,
    Section,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) enum SetShape {
    #[default]
    Shaker,
    Ogee,
    Straight,
}

impl SetShape {
    fn label(self) -> &'static str {
        match self {
            Self::Shaker => tr!("bits.shaker"),
            Self::Ogee => tr!("bits.ogee"),
            Self::Straight => tr!("bits.straight"),
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Straight => "profile_line",
            Self::Shaker => "profile_shaker",
            Self::Ogee => "profile_ogee",
        }
    }

    fn nodes(self, d: f64, offset: f64) -> Vec<Node> {
        match self {
            Self::Straight => vec![Node::new(0., 0.), Node::new(0., offset * 0.5)],
            Self::Shaker => vec![
                Node::new(d, 0.),
                Node::new(0., d * 15_f64.to_radians().tan()),
            ],
            Self::Ogee => {
                let h = (offset * 0.84).min(0.005);
                vec![
                    Node::new(d, 0.),
                    Node {
                        depth: d * 0.5,
                        height: h * 0.5,
                        bend: d / 8.,
                    },
                    Node {
                        depth: 0.,
                        height: h,
                        bend: -d / 8.,
                    },
                ]
            }
        }
    }
}

pub(super) fn new_joint() -> Settings {
    Settings::matched_bit(Pattern::Matched {
        joint: true,
        nodes: SetShape::Straight.nodes(0.009525, 0.00635),
    })
}

pub(super) fn make_editable(s: &mut Settings) {
    if matches!(s.bit.as_ref().unwrap().pattern, Pattern::Matched { .. }) {
        return;
    }
    // Keep the exact factory contour, including all sampled ogee vertices.
    // The last five vertices are the parametric groove and the rear land.
    let mut source = s.clone();
    source.reverse = false;
    let nodes = match contour(&source, false) {
        Ok(path) => path
            .into_iter()
            .take_while(|p| p.y < s.offset)
            .map(|p| Node::new(p.x, p.y))
            .collect(),
        // A cut copied from an unfinished inspector draft can still need repair.
        Err(_) => if source.bit.as_ref().unwrap().pattern == Pattern::Ogee {
            SetShape::Ogee
        } else {
            SetShape::Shaker
        }
        .nodes(s.depth, s.offset),
    };
    bit_mut(s).pattern = Pattern::Matched {
        joint: false,
        nodes,
    };
}

// A quadratic bend of at most a quarter of the depth change is
// monotone. A larger bend also fits if there is room beyond both ends.
pub(super) fn initial_bend(a: Node, b: Node, depth: f64) -> f64 {
    if b.height <= a.height {
        return 0.;
    }
    let monotone = (a.depth - b.depth).abs() * 0.25;
    let inward = (depth - a.depth.max(b.depth)).max(monotone);
    if inward >= 0.001 {
        0.001
    } else if a.depth.min(b.depth) > inward {
        -a.depth.min(b.depth).min(0.001)
    } else {
        inward
    }
}

pub(super) fn rescale(s: &mut Settings, old: f64) {
    let d = s.depth;
    if d > 0.
        && old > 0.
        && let Pattern::Matched { nodes, .. } = &mut bit_mut(s).pattern
    {
        for n in nodes {
            n.depth = n.depth / old * d;
            n.bend = n.bend / old * d;
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Handle {
    Point(usize),
    Groove { inner: bool, bottom: bool },
}

impl Sketch {
    pub(super) fn new_set(lib: &Library) -> Self {
        let mut s = Settings::matched_bit(Pattern::Shaker);
        bit_mut(&mut s).pattern = Pattern::Matched {
            joint: lib.new_joint,
            nodes: lib.new_shape.nodes(s.depth, s.offset),
        };
        bit_mut(&mut s).name = tr!("bits.new_set").into();
        Self::from_draft(s, None, None)
    }

    pub(super) fn remember(&mut self, before: (Settings, usize)) {
        if self.undo.len() >= 64 {
            self.undo.remove(0);
        }
        self.undo.push(before);
        self.redo.clear();
    }

    fn history(&mut self, redo: bool) {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(prev) = from.pop() {
            to.push((self.draft.clone(), self.point));
            (self.draft, self.point) = prev;
            self.handle = None;
        }
    }

    fn set_options(&mut self, ui: &mut egui::Ui, lib: &mut Library, unit: UnitSettings) {
        self.name_field(ui, tr!("bits.set_name"));
        let was_joint = joint(&self.draft);
        let mut use_joint = usize::from(was_joint);
        choose(
            ui,
            &mut use_joint,
            [
                (tr!("bits.panel_door"), "profile_panel"),
                (tr!("bits.joint"), "connections/wood_joinery"),
            ],
        );
        let is_joint = use_joint == 1;
        let d = self.draft.depth;
        let o = self.draft.offset;
        let Pattern::Matched { joint, nodes } = &mut bit_mut(&mut self.draft).pattern else {
            return;
        };
        *joint = is_joint;
        let creating = self.index.is_none() && self.copy_of.is_none();
        let options = [SetShape::Shaker, SetShape::Ogee, SetShape::Straight];
        let shape = options.into_iter().find(|sh| *nodes == sh.nodes(d, o));
        let mut picked = None;
        if is_joint != was_joint && creating {
            lib.new_joint = is_joint;
            if shape.is_some() {
                picked = Some(if is_joint {
                    SetShape::Straight
                } else {
                    SetShape::Shaker
                });
            }
        }
        ui.text_strong(tr!("bits.form"));
        egui::ComboBox::from_id_salt("set_shape")
            .selected_text(shape.map_or(tr!("bits.custom"), SetShape::label))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for sh in options {
                    if ui
                        .add_sized(
                            [ui.available_width(), 30.],
                            egui::Button::selectable(
                                shape == Some(sh),
                                (glyph(sh.icon()), sh.label()),
                            )
                            .gap(6.),
                        )
                        .clicked()
                    {
                        picked = Some(sh);
                    }
                }
            });
        if let Some(shape) = picked {
            *nodes = shape.nodes(d, o);
            self.point = 1;
            if creating {
                lib.new_shape = shape;
            }
        }
        ui.separator();
        dimensions(ui, &mut self.draft, unit, true);
        ui.control_checkbox(&mut self.draft.reverse, tr!("router.reverse"));
        status(ui, &self.draft, unit);
        if lib.set_view == SetView::Draw {
            ui.separator();
            self.properties(ui, unit);
        } else {
            pass(ui, &mut self.draft);
        }
    }

    pub(super) fn show_set(
        &mut self,
        ui: &mut egui::Ui,
        lib: &mut Library,
        unit: UnitSettings,
        detail: &mut detail::Detail,
        speed: f64,
    ) {
        let before = (self.draft.clone(), self.point);
        let mut history = None;
        workshop_controls::controls(ui);
        let width = ui.available_width().max(860.);
        let height = ui.available_height().max(400.);
        let side = (width * 0.28).round().clamp(268., 310.);
        ui.horizontal_top(|ui| {
            ui.set_height(height);
            let center = width - side - 2. * ui.spacing().item_spacing.x - DIVIDER;
            ui.vertical(|ui| {
                ui.set_width(center);
                ui.horizontal(|ui| {
                    let width = ui.available_width() - 2. * (36. + ui.spacing().item_spacing.x);
                    ui.allocate_ui_with_layout(
                        vec2(width, 36.),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            let views = [SetView::Draw, SetView::Detail, SetView::Section];
                            let mut i = views.iter().position(|v| *v == lib.set_view).unwrap();
                            choose(
                                ui,
                                &mut i,
                                [
                                    (tr!("bits.trace"), "rename"),
                                    (tr!("bits.detail"), "settings_cube"),
                                    (tr!("bits.section"), "sections"),
                                ],
                            );
                            lib.set_view = views[i];
                        },
                    );
                    for (redo, kind, label, enabled) in [
                        (false, "undo", tr!("common.undo"), !self.undo.is_empty()),
                        (true, "redo", tr!("common.redo"), !self.redo.is_empty()),
                    ] {
                        if ui
                            .add_enabled(
                                enabled,
                                egui::Button::new(glyph(kind)).min_size(Vec2::splat(36.)),
                            )
                            .accessible_name(label)
                            .on_hover_text(label)
                            .on_disabled_hover_text(label)
                            .clicked()
                        {
                            history = Some(redo);
                        }
                    }
                });
                let draw = lib.set_view == SetView::Draw;
                if draw {
                    self.draw_tools(ui, lib);
                }
                let reserve = if draw { 62. } else { 86. };
                let size = vec2(center, (ui.available_height() - reserve).max(200.));
                let (rect, r) = ui.allocate_exact_size(size, Sense::click_and_drag());
                ui.painter()
                    .rect_filled(rect, 10, Palette::for_ui(ui).canvas);
                if self.draft.valid() {
                    match lib.set_view {
                        SetView::Detail => detail.show(ui, r, &self.draft, lib, speed),
                        SetView::Section => art::joint(ui, rect, &self.draft, lib.gap, Some(unit)),
                        SetView::Draw => self.draw_pair(ui, rect, r, lib, unit),
                    }
                } else if let Err(e) = contour(&self.draft, false) {
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        e,
                        semibold(13.),
                        ui.visuals().error_fg_color,
                    );
                }
                if draw {
                    ui.horizontal_wrapped(|ui| {
                        ui.control_checkbox(&mut lib.snap, tr!("app.snap_to_grid"));
                        ui.separator();
                        symbol(ui, "profile_dot", art::RED);
                        ui.label(tr!("bits.stick"));
                        symbol(ui, "profile_square", art::RED);
                        ui.label(tr!("router.groove"));
                    });
                    ui.text_weak(if lib.tool == 0 {
                        tr!("bits.handles")
                    } else {
                        tr!("bits.insert_hint")
                    });
                } else {
                    gap_controls(ui, lib, center);
                    ui.text_weak(tr!("bits.note"));
                }
            });
            ui.add(egui::Separator::default().vertical().spacing(DIVIDER));
            ui.vertical(|ui| {
                ui.set_width(side);
                let key = "profile_library/set_fields";
                let area = sidebar::restored_scroll_area(
                    ui,
                    key,
                    egui::ScrollArea::vertical()
                        .id_salt(key)
                        .max_height(height)
                        .auto_shrink([false, false]),
                );
                let scroll = area.show(ui, |ui| self.set_options(ui, lib, unit));
                sidebar::remember_scroll(ui.ctx(), key, scroll.state.clamped_offset());
            });
        });
        if let Some(redo) = history {
            self.history(redo);
        } else if self.draft != before.0
            && (!self.dragging || !ui.input(|i| i.pointer.primary_down()))
        {
            self.remember(before);
            self.dragging = ui.input(|i| i.pointer.primary_down());
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.dragging = false;
        }
    }

    fn draw_pair(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        r: egui::Response,
        lib: &Library,
        unit: UnitSettings,
    ) {
        let mut stick = self.draft.clone();
        if cope(&stick) {
            bit_mut(&mut stick).cope = false;
        }
        let Some(map) = art::paint_section(ui, rect, &stick, 1., Some(unit)) else {
            return;
        };
        let d = self.draft.depth;
        let o = self.draft.offset;
        let w = self.draft.width;
        let h = stock(&self.draft);
        let clearance = self.draft.bit.as_ref().unwrap().clearance;
        let imperial = matches!(
            unit.length,
            LengthUnit::Inches | LengthUnit::Feet | LengthUnit::Yards
        );
        let step = if !lib.snap {
            0.00001
        } else if imperial {
            0.0254 / 32.
        } else {
            0.0005
        };
        let round = |v: f64| (v / step).round() * step;
        let pos =
            |x: f64, y: f64| map.origin + vec2(-x as f32 * map.scale.x, y as f32 * map.scale.y);
        let coords = |p: Pos2| {
            let v = (p - map.origin) / map.scale;
            (-v.x as f64, v.y as f64)
        };
        let Pattern::Matched { nodes, .. } = &mut bit_mut(&mut self.draft).pattern else {
            return;
        };
        let mut targets = Vec::new();
        let p = ui.painter_at(rect);
        for (i, node) in nodes.iter().enumerate() {
            let point = pos(node.depth, node.height);
            targets.push((point, Handle::Point(i)));
            if i != self.point {
                p.circle(
                    point,
                    if nodes.len() > 12 { 2.5 } else { 5. },
                    Color32::WHITE,
                    egui::Stroke::new(1.5, art::RED),
                );
            }
        }
        p.circle(
            targets[self.point].0,
            6.,
            art::RED,
            egui::Stroke::new(2., Color32::WHITE),
        );
        for inner in [false, true] {
            for bottom in [false, true] {
                let point = pos(if inner { d } else { 0. }, if bottom { o + w } else { o });
                p.rect(
                    Rect::from_center_size(point, Vec2::splat(9.)),
                    1.,
                    Color32::WHITE,
                    egui::Stroke::new(1.6, art::RED),
                    egui::StrokeKind::Middle,
                );
                targets.push((point, Handle::Groove { inner, bottom }));
            }
        }
        let hit = |v: Pos2| {
            targets
                .iter()
                .filter(|(pt, _)| pt.distance(v) < 10.)
                .min_by(|a, b| a.0.distance(v).total_cmp(&b.0.distance(v)))
                .map(|(_, t)| *t)
        };
        if r.hover_pos().and_then(hit).is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        if (r.clicked() || r.drag_started() || r.secondary_clicked())
            && let Some(start) = ui
                .input(|i| i.pointer.press_origin())
                .or(r.interact_pointer_pos())
        {
            self.handle = hit(start);
            if let Some(Handle::Point(i)) = self.handle {
                self.point = i;
                if r.secondary_clicked() && i > 0 && i + 1 < nodes.len() {
                    nodes.remove(i);
                    self.point -= 1;
                }
            } else if self.handle.is_none()
                && (lib.tool != 0 || r.double_clicked())
                && nodes.len() < 64
            {
                let (x, y) = coords(start);
                let (x, y) = (round(x), round(y));
                if (0. ..=d).contains(&x) && y > 0. && y < nodes.last().unwrap().height {
                    let i = nodes.partition_point(|n| n.height <= y);
                    let mut new = Node::new(x, y);
                    if lib.tool == 2 && y > nodes[i - 1].height {
                        new.bend = initial_bend(nodes[i - 1], new, d);
                    }
                    nodes.insert(i, new);
                    self.point = i;
                }
            }
        }
        if !r.dragged() {
            self.handle = None;
            return;
        }
        let Some(point) = r.interact_pointer_pos() else {
            return;
        };
        let (x, y) = coords(point);
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        match self.handle {
            Some(Handle::Point(i)) => {
                let previous = nodes[i];
                if i + 1 < nodes.len() {
                    nodes[i].depth = round(x).clamp(0., d);
                }
                if i > 0 {
                    let high = nodes.get(i + 1).map_or(o - 0.0001, |v| v.height);
                    nodes[i].height = round(y).max(nodes[i - 1].height).min(high);
                }
                if !self.draft.valid()
                    && let Pattern::Matched { nodes, .. } = &mut bit_mut(&mut self.draft).pattern
                {
                    nodes[i] = previous;
                }
            }
            Some(Handle::Groove { inner, bottom }) => {
                let last = nodes.last().unwrap().height;
                if bottom {
                    self.draft.width = round(y - o).max(clearance + 0.0001).min(h - o - 0.00001);
                } else {
                    self.draft.offset = round(y).max(last + 0.0001).min(h - w - 0.00001);
                }
                if inner {
                    self.draft.depth = round(x).clamp(0.0001, 100.);
                    rescale(&mut self.draft, d);
                }
                if !self.draft.valid() {
                    bit_mut(&mut stick).cope = cope(&self.draft);
                    self.draft = stick;
                }
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shaping_library_initial_arc_stays_inside_both_edges() {
        let mut s = Settings::matched_bit(Pattern::Shaker);
        let d = s.depth;
        for (a, b) in [(d, 0.007), (d, 0.), (d, d), (0., 0.), (0., d)] {
            let first = Node::new(a, 0.);
            let mut next = Node::new(b, 0.002);
            next.bend = initial_bend(first, next, d);
            assert_ne!(next.bend, 0.);
            bit_mut(&mut s).pattern = Pattern::Matched {
                joint: false,
                nodes: vec![first, next, Node::new(0., 0.003)],
            };
            assert!(contour(&s, false).is_ok() && contour(&s, true).is_ok());
        }
    }

    #[test]
    fn shaping_library_copies_both_factory_passes_without_changing_the_source() {
        for mut src in Library::default().sets {
            for reverse in [false, true] {
                src.reverse = reverse;
                bit_mut(&mut src).cope = reverse;
                bit_mut(&mut src).clearance = 0.0002;
                let mut edit = Sketch::new(Some(&src), None);
                assert!(edit.can_save());
                for right in [false, true] {
                    assert_eq!(contour(&src, right), contour(&edit.draft, right));
                }
                let orig = src.clone();
                let before = edit.draft.clone();
                edit.remember((before.clone(), edit.point));
                let Pattern::Matched { nodes, .. } = &mut bit_mut(&mut edit.draft).pattern else {
                    panic!()
                };
                nodes[0].depth *= 0.8;
                if nodes[0].depth == 0. {
                    nodes[0].depth = 0.001;
                }
                for right in [false, true] {
                    assert_ne!(
                        contour(&src, right).unwrap(),
                        contour(&edit.draft, right).unwrap()
                    );
                }
                assert_eq!(src, orig);
                edit.history(false);
                assert_eq!(edit.draft, before);
                edit.history(true);
                assert_ne!(edit.draft, before);
                let mut lib = Library::default();
                lib.save(None, edit.draft.clone());
                let mut reopened = Sketch::new(Some(&lib.saved[0]), Some(0));
                assert_eq!(reopened.draft, edit.draft);
                reopened.draft.width = 0.007;
                lib.save(reopened.index, reopened.draft);
                assert_eq!(lib.saved.len(), 1);
                assert_eq!(lib.saved[0].width, 0.007);
            }
        }
    }

    #[test]
    fn shaping_library_legacy_sets_and_editor_preferences_survive_reload() {
        let mut old = Library::default().sets;
        old.truncate(2);
        old[0].width = 0.005;
        let mut lib: Library =
            serde_json::from_value(serde_json::json!({"sets":old,"current":{"Set":1}})).unwrap();
        lib.sanitize();
        assert_eq!(lib.sets.len(), 3);
        assert_eq!(lib.sets[0].width, 0.005);
        assert_eq!(lib.current, Choice::Set(1));
        assert_eq!(lib.set_view, SetView::Draw);
        for shape in [SetShape::Shaker, SetShape::Straight, SetShape::Ogee] {
            lib.new_shape = shape;
            lib.new_joint = shape == SetShape::Straight;
            let mut edit = Sketch::new_set(&lib);
            assert_eq!(joint(&edit.draft), lib.new_joint);
            assert!(edit.can_save());
            let d = edit.draft.depth;
            edit.draft.depth = 0.011;
            rescale(&mut edit.draft, d);
            assert!(edit.can_save());
            assert!(detail::mesh(&edit.draft, 0.8).is_some());
            lib.save(None, edit.draft);
        }
        lib.set_view = SetView::Section;
        let mut restored: Library =
            serde_json::from_str(&serde_json::to_string(&lib).unwrap()).unwrap();
        restored.sanitize();
        assert_eq!(restored, lib);
    }
}
