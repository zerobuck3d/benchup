//! A component dimension has a real edge for picking, but drives the whole
//! recipe (including fitted parts), never a stretch of just the picked board.
use super::*;
use crate::Constraint;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Parameter {
    Width,
    Height,
    Depth,
    Gap,
    Reveal { row: u8, side: u8 },
}

impl Parameter {
    pub fn label(self) -> &'static str {
        match self {
            Self::Width => tr!("app.width"),
            Self::Height => tr!("app.height"),
            Self::Depth => tr!("router.depth"),
            Self::Gap => tr!("kit.gap"),
            Self::Reveal { side: 0, .. } => tr!("kit.left_gap"),
            Self::Reveal { side: 1, .. } => tr!("kit.right_gap"),
            Self::Reveal { .. } => tr!("kit.top_gap"),
        }
    }

    pub fn metres(self, p: &Part) -> Option<f64> {
        Some(
            match self {
                Self::Width => p.width,
                Self::Height => p.height,
                Self::Depth => p.depth,
                Self::Gap => p.gap,
                Self::Reveal { row, side } => *p.front(row as usize)?.gaps.get(side as usize)?,
            } / 1000.,
        )
    }

    fn set(self, p: &mut Part, metres: f64) -> Result<()> {
        let mm = metres * 1000.;
        match self {
            Self::Width => p.width = mm,
            Self::Height => p.height = mm,
            Self::Depth => p.depth = mm,
            Self::Gap => p.gap = mm,
            Self::Reveal { row, side } => {
                self.metres(p).ok_or(tr!("kit.invalid"))?;
                p.reveals[row as usize][side as usize] = Some(mm);
            }
        }
        Ok(())
    }
}

impl Model {
    /// Older projects predate component handles. Install on explicit request
    /// so loading does not rewrite a saved history or re-add removed rules.
    pub fn add_component_constraints(&self, owner: u64) -> Result<Self> {
        let mut next = self.clone();
        if self.part(owner).is_none()
            || self.is_locked(owner)
            || self
                .constraints
                .values()
                .any(|c| matches!(c,Constraint::Component{owner:id,..} if *id==owner))
        {
            return Err(tr!("kit.protected"));
        }
        next.install_parameters(owner);
        if next.constraints.len() == self.constraints.len() {
            return Err(tr!("kit.protected"));
        }
        next.validate()?;
        Ok(next)
    }

    // Only explicitly exposed controls are editable in the shared sheet.
    // Never silently drop a binding when a template hides an input.
    pub(super) fn refresh_parameters(&mut self, owner: u64) -> Result<()> {
        let mut bindings = BTreeMap::new();
        self.constraints.retain(|_, rule| {
            if let Constraint::Component {
                owner: id,
                parameter,
                variable,
            } = rule
                && *id == owner
            {
                if let Some(key) = variable {
                    bindings.insert(*parameter, key.clone());
                }
                return false;
            }
            true
        });
        self.install_parameters(owner);
        self.restore_bindings(owner, owner, bindings)
    }

    pub(super) fn restore_bindings(
        &mut self,
        fresh: u64,
        owner: u64,
        mut bindings: BTreeMap<Parameter, String>,
    ) -> Result<()> {
        for rule in self.constraints.values_mut() {
            if let Constraint::Component {
                owner: id,
                parameter,
                variable,
            } = rule
                && *id == fresh
            {
                *id = owner;
                *variable = bindings.remove(parameter);
            }
        }
        if !bindings.is_empty() {
            return Err(tr!("pv.conflict"));
        }
        Ok(())
    }

    pub(super) fn install_parameters(&mut self, owner: u64) {
        use Parameter::*;
        let Some(p) = self.part(owner) else { return };
        let boards: Vec<_> = self.objects[&owner]
            .entities
            .iter()
            .filter_map(|i| self.objects.get(i))
            .collect();
        let mut handles = Vec::new();
        // Box edge order follows panel(): front bottom, depth, left upright,
        // right depth, right upright, ..., front top.
        let mut handle = |board: usize, index: usize, param| {
            if let Some(edge) = boards.get(board).and_then(|b| {
                b.entities
                    .iter()
                    .filter(|id| self.edges.contains_key(id))
                    .nth(index)
            }) {
                handles.push((*edge, param));
            }
        };
        if p.kind == Kind::Custom {
            let ids = self.expand_entities(&[owner].into());
            let params = [
                Some(Width),
                Some(Height),
                p.expose[2].then_some(Depth),
                p.expose[0].then_some(Gap),
            ];
            handles.extend(
                ids.into_iter()
                    .filter(|id| self.edges.contains_key(id) && !self.constraints.contains_key(id))
                    .zip(params.into_iter().flatten()),
            );
        } else if p.kind != Kind::Knob {
            if p.kind == Kind::Handle {
                handle(2, 0, Width);
            } else {
                handle(0, 0, Width);
                handle(
                    if p.kind == Kind::Cabinet { 3 } else { 0 },
                    if p.kind.front() { 6 } else { 2 },
                    Height,
                );
                if p.expose[2] && p.kind != Kind::Door {
                    handle(if p.kind == Kind::Drawer { 1 } else { 0 }, 1, Depth);
                }
                if p.expose[0] && p.kind != Kind::Cabinet {
                    handle(0, 5, Gap);
                    if p.kind.front() {
                        let stride = 1
                            + if p.kind == Kind::Drawer { 4 } else { 0 }
                            + if p.knob { 2 } else { 3 };
                        for row in 0..p.count {
                            for (side, index) in [2, 4, 8].into_iter().enumerate() {
                                handle(
                                    row as usize * stride,
                                    index,
                                    Reveal {
                                        row,
                                        side: side as u8,
                                    },
                                );
                            }
                        }
                    }
                }
            }
        }
        for (id, parameter) in handles {
            self.constraints.entry(id).or_insert(Constraint::Component {
                owner,
                parameter,
                variable: None,
            });
        }
    }

    pub fn component_dimension(&self, edge: u64) -> Option<(u64, Parameter)> {
        if let Constraint::Component {
            owner, parameter, ..
        } = self.constraints.get(&edge)?
        {
            Some((*owner, *parameter))
        } else {
            None
        }
    }

    // Solve all inputs of the same component together. Moving the host first
    // keeps the bay lookup stable when one variable drives several assemblies.
    pub(crate) fn drive_components(&mut self, changes: Vec<(u64, f64)>) -> Result<()> {
        let mut parts = BTreeMap::new();
        for (edge, value) in changes {
            let (owner, param) = self.component_dimension(edge).ok_or(tr!("kit.invalid"))?;
            let p = self.part(owner).ok_or(tr!("kit.invalid"))?;
            let edited = parts.entry(owner).or_insert_with(|| p.clone());
            param.set(edited, value)?;
        }
        let mut parts: Vec<_> = parts.into_iter().collect();
        parts.sort_by_key(|(_, p)| p.kind != Kind::Cabinet);
        let context = self.edit_context.take();
        for (owner, p) in parts {
            self.apply_part(owner, &p, false)?;
        }
        self.edit_context = context;
        Ok(())
    }

    pub fn set_component_dimension(
        &mut self,
        edge: u64,
        metres: f64,
        variable: Option<String>,
        all_reveals: bool,
    ) -> Result<()> {
        let (owner, param) = self.component_dimension(edge).ok_or(tr!("kit.invalid"))?;
        let mut next = self.clone();
        let mut changes = vec![];
        for (&id, c) in &mut next.constraints {
            if let Constraint::Component {
                owner: other,
                parameter,
                variable: binding,
            } = c
                && *other == owner
                && (edge == id
                    || all_reveals
                        && matches!((param,*parameter),
                    (Parameter::Reveal{row:a,..},Parameter::Reveal{row:b,..}) if a==b))
            {
                *binding = variable.clone();
                changes.push((id, metres));
            }
        }
        next.drive_components(changes)?;
        next.resolve_relations(self)?;
        next.validate()?;
        *self = next;
        Ok(())
    }
}

impl Model {
    /// Copy only rules whose complete geometry travels with the template.
    /// Project variables become local lengths. A pasted template must never
    /// refer to an unrelated project variable just because the names match.
    pub(crate) fn copy_internal_rules(
        &mut self,
        source: &Model,
        map: &BTreeMap<u64, u64>,
        offset: DVec3,
    ) {
        for (id, rule) in &source.constraints {
            let Some(&target) = map.get(id) else { continue };
            let local = match rule {
                Constraint::Component { .. } | Constraint::Overall { .. } => continue,
                Constraint::Variable(key) => {
                    let Some(&v) = source.length_variables.get(key) else {
                        continue;
                    };
                    Constraint::Length(v)
                }
                Constraint::Fixed(_) => {
                    let Some(fixed) = self.fixed_constraint(target) else {
                        continue;
                    };
                    fixed
                }
                Constraint::Coordinate { axis, value } if *axis < 3 => Constraint::Coordinate {
                    axis: *axis,
                    value: *value + offset[*axis],
                },
                Constraint::Plane { origin, normal } => Constraint::Plane {
                    origin: *origin + offset,
                    normal: *normal,
                },
                Constraint::EqualSpacing(edges) => {
                    let Some(edges) = edges
                        .iter()
                        .map(|key| map.get(key).copied())
                        .collect::<Option<_>>()
                    else {
                        continue;
                    };
                    Constraint::EqualSpacing(edges)
                }
                other => other.clone(),
            };
            self.constraints.entry(target).or_insert(local);
        }
        for (id, link) in &source.relations {
            let Some(&target) = map.get(id) else { continue };
            if !std::iter::once(link.reference)
                .chain(link.members())
                .chain(link.scopes.iter().flatten().copied())
                .all(|k| map.contains_key(&k))
            {
                continue;
            }
            let mut local = link.clone();
            local.localize(source);
            local.remap_targets(map);
            self.relations.insert(target, local);
        }
    }

    pub(super) fn transform_template_constraints(&mut self, frame: InstanceTransform) {
        let linear = frame.linear();
        for c in self.constraints.values_mut() {
            match c {
                Constraint::Fixed(points) => {
                    for (_, v) in points {
                        *v = linear * *v + frame.translation;
                    }
                }
                Constraint::Plane { origin, normal } => {
                    *origin = linear * *origin + frame.translation;
                    *normal = (linear.inverse().transpose() * *normal).normalize();
                }
                Constraint::Direction(axis) => *axis = (linear * *axis).normalize(),
                Constraint::Coordinate { axis, value } if *axis < 3 => {
                    *value += frame.translation[*axis]
                }
                _ => {}
            }
        }
    }

    pub(crate) fn capture_rules(&mut self, source: &Model, offset: DVec3) {
        if source.relations.is_empty()
            && source
                .constraints
                .values()
                .all(|c| matches!(c, Constraint::Component { .. }))
        {
            return;
        }
        let identity = self
            .objects
            .keys()
            .chain(self.edges.keys())
            .chain(self.faces.keys())
            .chain(self.vertices.keys())
            .map(|&k| (k, k))
            .collect();
        self.copy_internal_rules(source, &identity, offset);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn edge(m: &Model, id: u64, param: Parameter) -> u64 {
        *m.constraints
            .keys()
            .find(|&&e| m.component_dimension(e) == Some((id, param)))
            .unwrap()
    }

    #[test]
    fn variable_resizes_rotated_host_and_fitted_parts_atomically() {
        let mut m = Model::default();
        let frame = InstanceTransform {
            basis: DMat3::from_rotation_z(0.35),
            translation: DVec3::ONE,
            ..Default::default()
        };
        let cabinet = Part::new(Kind::Cabinet);
        let host = *m
            .paste_entities(&cabinet.build(frame).unwrap(), DVec3::ZERO)
            .first()
            .unwrap();
        let mut children = vec![];
        for (bay, kind) in
            cabinet
                .openings(frame)
                .into_iter()
                .zip([Kind::Drawer, Kind::Shelf, Kind::Door])
        {
            let cell = Part::new(kind).fitted(bay).build(bay.frame).unwrap();
            let (next, id) = m.insert_fitted(host, &cell).unwrap();
            m = next;
            children.push(id);
        }
        let width = edge(&m, host, Parameter::Width);
        m.define_length(None, "Span", 1.332).unwrap();
        m.set_component_dimension(width, 1.332, Some("Span".into()), false)
            .unwrap();
        m.define_length(Some("Span"), "Width", 1.6).unwrap();
        let resized = m.part(host).unwrap();
        assert_eq!(resized.width, 1600.);
        assert_eq!(m.constraints[&width].variable(), Some("Width"));
        for (bay, child) in resized.openings(frame).into_iter().zip(children) {
            assert_eq!(m.occupant(bay), Some(child));
            assert!((m.part(child).unwrap().width - bay.width).abs() < 1e-7);
        }
        let before = m.clone();
        assert!(m.define_length(Some("Width"), "Width", 0.08).is_err());
        assert_eq!(m, before);
        let mut loaded: Model = serde_json::from_slice(&serde_json::to_vec(&m).unwrap()).unwrap();
        loaded.define_length(Some("Width"), "Width", 1.4).unwrap();
        assert_eq!(loaded.part(host).unwrap().width, 1400.);
    }

    #[test]
    fn shared_gap_survives_rebuild_and_context_edits_but_does_not_leak_to_another_project() {
        let mut m = Part::new(Kind::Drawer).build(Default::default()).unwrap();
        let id = *m.root_entities().first().unwrap();
        let key = Parameter::Reveal { row: 1, side: 1 };
        m.define_length(None, "Reveal", 0.005).unwrap();
        let e = edge(&m, id, key);
        assert!(m.enter_object(id));
        m.set_component_dimension(e, 0.005, Some("Reveal".into()), true)
            .unwrap();
        assert_eq!(m.edit_context, Some(id));
        assert_eq!(m.part(id).unwrap().front(1).unwrap().gaps, [5.; 3]);
        assert_eq!(m.part(id).unwrap().front(0).unwrap().gaps, [3.; 3]);
        m.edit_context = None;
        let mut p = m.part(id).unwrap().clone();
        p.count = 3;
        m = m.adjust_part(id, &p, false).unwrap();
        let copy = m.copy_entities(&[id].into());
        let peer = *m.paste_entities(&copy, DVec3::X).first().unwrap();
        m.define_length(Some("Reveal"), "Reveal", 0.009).unwrap();
        for i in [id, peer] {
            assert_eq!(m.part(i).unwrap().front(1).unwrap().gaps, [9.; 3]);
        }
        let mut other = Model::default();
        let fresh = *other.paste_entities(&copy, DVec3::ZERO).first().unwrap();
        assert!(
            other.constraints[&edge(&other, fresh, key)]
                .variable()
                .is_none()
        );
        other.validate().unwrap();
        let mut smaller = m.part(id).unwrap().clone();
        smaller.count = 1;
        assert!(m.adjust_part(id, &smaller, false).is_err());
    }

    #[test]
    fn component_move_keeps_reveal_variables_and_rejects_conflicting_widths() {
        let cabinet = Part::new(Kind::Cabinet);
        let m = cabinet.build(Default::default()).unwrap();
        let host = *m.root_entities().first().unwrap();
        let bays = cabinet.openings(Default::default());
        let drawer = Part::new(Kind::Drawer).fitted(bays[1]);
        let (mut m, id) = m
            .insert_fitted(host, &drawer.build(bays[1].frame).unwrap())
            .unwrap();
        let reveal = Parameter::Reveal { row: 1, side: 1 };
        m.define_length(None, "Reveal", 0.005).unwrap();
        m.set_component_dimension(edge(&m, id, reveal), 0.005, Some("Reveal".into()), true)
            .unwrap();
        let (mut m, _) = m.move_fitted(id, host, bays[0], false).unwrap();
        let (mut copied, other) = m.move_fitted(id, host, bays[1], true).unwrap();
        copied
            .define_length(Some("Reveal"), "Reveal", 0.008)
            .unwrap();
        for item in [id, other] {
            assert_eq!(copied.part(item).unwrap().front(1).unwrap().gaps, [8.; 3]);
        }
        let width = bays[0].width / 1000.;
        m.define_length(None, "Span", width).unwrap();
        m.set_component_dimension(
            edge(&m, id, Parameter::Width),
            width,
            Some("Span".into()),
            false,
        )
        .unwrap();
        assert!(m.move_fitted(id, host, bays[1], false).is_err());
        assert_eq!(m.occupant(bays[0]), Some(id));
    }

    #[test]
    fn fitted_mate_follows_moves_and_rebuilds_until_unlinked() {
        let cabinet = Part::new(Kind::Cabinet);
        let m = cabinet.build(Default::default()).unwrap();
        let host = *m.root_entities().first().unwrap();
        let bay = cabinet.openings(Default::default())[1];
        let insert = Part::new(Kind::Drawer)
            .fitted(bay)
            .build(bay.frame)
            .unwrap();
        let (mut m, id) = m.insert_fitted(host, &insert).unwrap();
        m.move_selection(&[host].into(), DVec3::X).unwrap();
        let target = bay.frame.translation + DVec3::X;
        assert!(
            m.objects[&id]
                .transform
                .unwrap()
                .translation
                .distance(target)
                < 1e-7
        );
        let mut part = m.part(id).unwrap().clone();
        part.count = 4;
        m = m.adjust_part(id, &part, false).unwrap();
        assert_eq!(m.relations[&id].reference, host);
        m.relations.remove(&id);
        let mut wider = cabinet.clone();
        wider.width += 100.;
        m = m.adjust_part(host, &wider, false).unwrap();
        assert_eq!(m.part(id), Some(&part));
        assert!(
            m.objects[&id]
                .transform
                .unwrap()
                .translation
                .distance(target)
                < 1e-7
        );
    }

    #[test]
    fn component_width_is_a_length_in_shared_formula_parser() {
        let mut p = Part::new(Kind::Drawer);
        p.formula = "(W - 2 cm) / 3".into();
        assert!((p.formula_value().unwrap() - 460. / 3.).abs() < 1e-8);
        p.formula = "W * W".into();
        assert!(p.formula_value().is_err());
    }

    #[test]
    fn captured_mates_and_dimensions_remap_without_foreign_variables() {
        let mut m = Part::new(Kind::Shelf).build(Default::default()).unwrap();
        let id = *m.root_entities().first().unwrap();
        let boards = m.objects[&id].entities.clone();
        m.constraints.clear();
        m.objects.get_mut(&id).unwrap().parametric = None;
        m.move_as_one(&boards.iter().copied().collect::<Vec<_>>())
            .unwrap();
        let e = *m.edges.keys().next().unwrap();
        let length = m.edge_length(&m.edges[&e]);
        m.define_length(None, "Original", length).unwrap();
        m.constrain(e, Constraint::Variable("Original".into()))
            .unwrap();
        let (part, frame) = Part::capture(&m, &[id].into()).unwrap();
        let mut project = Model::default();
        for at in [DVec3::ZERO, DVec3::X] {
            let insert = part.build(frame).unwrap();
            assert_eq!(project.paste_entities(&insert, at).len(), 1);
        }
        project.validate().unwrap();
        assert_eq!(project.relations.len(), 2);
        assert_eq!(
            project
                .constraints
                .values()
                .filter(|c| matches!(c, Constraint::Length(_)))
                .count(),
            2
        );
        assert!(project.length_variables.is_empty());
    }

    #[test]
    fn older_components_gain_drivers_without_overwriting_user_constraints() {
        let mut m = Part::new(Kind::Door).build(Default::default()).unwrap();
        let id = *m.root_entities().first().unwrap();
        m.constraints.clear();
        let board = *m.objects[&id].entities.first().unwrap();
        m.constrain(board, m.fixed_constraint(board).unwrap())
            .unwrap();
        let next = m.add_component_constraints(id).unwrap();
        assert_eq!(m.constraints[&board], next.constraints[&board]);
        assert!(next.constraints.len() > 1);
        assert_eq!(next.vertices, m.vertices);
    }

    #[test]
    fn a_hidden_template_input_cannot_be_edited_through_the_sheet() {
        let mut p = Part::new(Kind::Drawer);
        let m = p.build(Default::default()).unwrap();
        let id = *m.root_entities().first().unwrap();
        p.expose[0] = false;
        let next = m.adjust_part(id, &p, true).unwrap();
        assert!(next.constraints.values().all(|rule| !matches!(
            rule,
            Constraint::Component {
                parameter: Parameter::Gap | Parameter::Reveal { .. },
                ..
            }
        )));
        p.expose[0] = true;
        let restored = next.adjust_part(id, &p, true).unwrap();
        assert_eq!(restored.constraints, m.constraints);
    }

    #[test]
    fn fixed_board_blocks_incompatible_component_edit() {
        let mut m = Part::new(Kind::Cabinet).build(Default::default()).unwrap();
        let id = *m.root_entities().first().unwrap();
        let board = *m.objects[&id].entities.first().unwrap();
        m.constrain(board, m.fixed_constraint(board).unwrap())
            .unwrap();
        let before = m.clone();
        assert!(
            m.set_component_dimension(edge(&m, id, Parameter::Width), 1.5, None, false)
                .is_err()
        );
        assert_eq!(m, before);
    }
}
