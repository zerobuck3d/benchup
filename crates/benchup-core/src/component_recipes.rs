//! Parametric assemblies keep a recipe on their outer group. The children are
//! ordinary, independent boards for picking, pricing, machining and export.
//! Lengths in recipes are millimetres. World coordinates are metres, front at -Y.
use crate::{
    DVec3, Edge, Face, InstanceTransform, Model, Object, ObjectKind, Ray, StockMaterial, Vertex,
};
use glam::DMat3;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, sync::Arc};
use uuid::Uuid;

#[path = "component_constraints.rs"]
mod drivers;
pub use drivers::Parameter;

type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Cabinet,
    Drawer,
    Door,
    Shelf,
    Handle,
    Knob,
    Custom,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cabinet => tr!("kit.cabinet"),
            Self::Drawer => tr!("kit.drawer"),
            Self::Door => tr!("kit.door"),
            Self::Shelf => tr!("kit.shelf"),
            Self::Handle => tr!("kit.handle"),
            Self::Knob => tr!("kit.knob"),
            Self::Custom => tr!("kit.custom"),
        }
    }
    pub fn hardware(self) -> bool {
        matches!(self, Self::Handle | Self::Knob)
    }
    pub fn front(self) -> bool {
        matches!(self, Self::Drawer | Self::Door)
    }
}

// Saved recipes are value snapshots. Only an explicit edit propagates by UUID,
// and only within the active document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub kind: Kind,
    pub name: String,
    pub link: Option<Uuid>,
    // On new drops the native rigid relation owns the fit. Removing it
    // must also stop refitting, even if the part is still in the same bay.
    #[serde(default)]
    fit_by_relation: bool,
    pub width: f64,
    pub height: f64,
    pub depth: f64,
    pub gap: f64,
    /// Optional left, right and upper reveals by front, from the top down.
    /// Missing entries follow the assembly gap (including pre-reveal files).
    #[serde(default)]
    pub reveals: [[Option<f64>; 3]; 6],
    pub count: u8,
    pub open: u8,
    pub large_bottom: bool,
    pub knob: bool,
    pub formula: String,
    // Older recipes painted the faces. Retain that appearance until a stock
    // material is chosen, so opening a saved project is non-destructive.
    #[serde(default)]
    finish: u8,
    /// Main panel/front, cabinet back/drawer box, drawer bottom. Keep the
    /// definition with its ID for insertion into a different project.
    #[serde(default)]
    pub wood: [Option<(Uuid, StockMaterial)>; 3],
    pub expose: [bool; 3],
    // A custom cell has no nested recipes or references to its source document.
    pub source: Option<Arc<Model>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Front {
    pub gaps: [f64; 3],
    pub bottom: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Opening {
    pub frame: InstanceTransform,
    pub width: f64,
    pub height: f64,
    pub depth: f64,
}

impl Opening {
    fn matches(self, frame: InstanceTransform) -> bool {
        frame.translation.distance(self.frame.translation) < 1e-6
            && frame.linear().abs_diff_eq(self.frame.linear(), 1e-6)
    }
    pub fn corners(self) -> [DVec3; 4] {
        let x = self.frame.linear() * DVec3::X * self.width / 1000.;
        let z = self.frame.linear() * DVec3::Z * self.height / 1000.;
        [DVec3::ZERO, x, x + z, z].map(|v| v + self.frame.translation)
    }
    pub fn hit(self, ray: Ray) -> Option<f64> {
        let inv = self.frame.linear().inverse();
        let p = inv * (ray.origin - self.frame.translation);
        let v = inv * ray.direction;
        if v.y <= 1e-8 {
            return None;
        }
        let t = -p.y / v.y;
        let q = (p + t * v) * 1000.;
        (t >= 0. && q.x >= 0. && q.z >= 0. && q.x <= self.width && q.z <= self.height).then_some(t)
    }
}

impl Part {
    const LEGACY_COLORS: [[u8; 3]; 4] = [
        [219, 176, 124],
        [146, 92, 60],
        [238, 207, 158],
        [228, 228, 222],
    ];
    pub fn legacy_color(&self) -> [u8; 3] {
        Self::LEGACY_COLORS[usize::from(self.finish.min(3))]
    }

    // Same material names as the BenchUp starter projects. Stock dimensions
    // are tenths of a millimetre. Only used definitions enter the document.
    pub fn panel_stock() -> [(Uuid, StockMaterial); 6] {
        let sheet = |key, name: &str, thickness| {
            (
                Uuid::from_u128(key),
                StockMaterial {
                    name: name.into(),
                    dimensions: [thickness, 12200, 24400],
                },
            )
        };
        [
            sheet(0x6d86d6b6c4a14080b14b2d897843b28b, "Birch plywood", 180),
            sheet(0xe223ad5629234ce3b1e7d1f4a115aacd, "Birch plywood", 120),
            sheet(0xbe9971f4798d4b548c6bc846542aeeaa, "Birch plywood", 90),
            sheet(0x867cc9bd02174a9bb86710068870cd10, "White oak", 180),
            sheet(0x97804de85c904eb6aab3c595427ffe48, "Black walnut", 180),
            sheet(0x62c60b182b354adc96a380833fbe28fa, "Hard maple", 180),
        ]
    }

    pub fn new(kind: Kind) -> Self {
        let (width, height, depth, count) = match kind {
            Kind::Cabinet => (1332., 636., 480., 3),
            Kind::Drawer => (480., 600., 400., 2),
            Kind::Shelf => (480., 600., 400., 2),
            Kind::Handle => (160., 16., 32., 1),
            Kind::Knob => (28., 28., 32., 1),
            _ => (480., 600., 18., 1),
        };
        let [panel, back, bottom, oak, ..] = Self::panel_stock();
        let wood = match kind {
            Kind::Cabinet => [Some(panel), Some(back), None],
            Kind::Drawer => [Some(oak), Some(back), Some(bottom)],
            Kind::Door => [Some(oak), None, None],
            Kind::Shelf => [Some(panel), None, None],
            _ => [None, None, None],
        };
        Self {
            wood,
            kind,
            name: kind.label().into(),
            link: None,
            fit_by_relation: false,
            width,
            height,
            depth,
            count,
            gap: 3.,
            reveals: Default::default(),
            open: 0,
            large_bottom: false,
            knob: kind == Kind::Knob,
            formula: if kind == Kind::Custom {
                "W".into()
            } else {
                "W / 3".into()
            },
            finish: 0,
            expose: [true; 3],
            source: None,
        }
    }

    pub fn capture(model: &Model, selected: &BTreeSet<u64>) -> Result<(Self, InstanceTransform)> {
        if model.edit_context.is_some()
            || model.selection_protected(selected)
            || selected
                .iter()
                .any(|&id| model.parent(id).is_some() || !model.objects.contains_key(&id))
        {
            return Err(tr!("kit.protected"));
        }
        let members = model.expand_entities(selected);
        if model
            .connections
            .values()
            .any(|c| c.members.iter().any(|id| members.contains(id)))
        {
            return Err(tr!("kit.protected"));
        }
        let mut cell = model.copy_entities(selected);
        let (min, max) = cell.bounds().ok_or(tr!("kit.invalid"))?;
        let dims = (max - min) * 1000.;
        if dims.min_element() < 1.
            || !cell.connections.is_empty()
            || !cell.routes.is_empty()
            || !cell.drill_patterns.is_empty()
            || !cell.reference_images.is_empty()
            || !cell.dimensions.is_empty()
            || !cell.texts.is_empty()
            || !cell.guides.is_empty()
        {
            return Err(tr!("kit.invalid"));
        }
        cell.constraints.clear();
        cell.length_variables.clear();
        cell.transform_contents(DMat3::IDENTITY, -min);
        cell.capture_rules(model, -min);
        cell.validate_constraints()?;
        for object in cell.objects.values_mut() {
            object.kind = ObjectKind::Group;
            object.definition_entities.clear();
            object.parametric = None;
        }
        let mut part = Self::new(Kind::Custom);
        if selected.len() == 1 {
            part.name = model.objects[selected.first().unwrap()].name.clone();
        }
        part.gap = 0.;
        part.width = dims.x;
        part.depth = dims.y;
        part.height = dims.z;
        part.source = Some(Arc::new(cell));
        Ok((part, InstanceTransform::default().translated(min)))
    }

    pub fn formula_value(&self) -> Result<f64> {
        let err = tr!("kit.bad_formula");
        if self.formula.len() > 80 {
            return Err(err);
        }
        let val = crate::formula::component_mm(&self.formula, self.width).map_err(|_| err)?;
        let max = if self.kind == Kind::Custom {
            self.width
        } else {
            self.width - 2. * self.gap - 10.
        };
        if !val.is_finite() || val < 1. || val > max || (self.kind != Kind::Custom && val < 40.) {
            return Err(err);
        }
        Ok(val)
    }

    pub fn openings(&self, frame: InstanceTransform) -> Vec<Opening> {
        if self.kind != Kind::Cabinet || !(1..=6).contains(&self.count) {
            return vec![];
        }
        let available = self.width - 18. * (1. + f64::from(self.count));
        let mut x = 18.;
        (0..self.count)
            .map(|index| {
                let width = if self.count == 3 {
                    available * [420., 480., 360.][index as usize] / 1260.
                } else {
                    available / f64::from(self.count)
                };
                let local = DVec3::new(x, 0., 18.) / 1000.;
                x += width + 18.;
                Opening {
                    frame: frame.translated(frame.linear() * local),
                    width,
                    height: self.height - 36.,
                    depth: self.depth - 12.,
                }
            })
            .collect()
    }

    pub fn portable_template(mut self) -> Self {
        self.open = 0;
        self.fit_by_relation = false;
        self
    }

    pub fn fitted(&self, opening: Opening) -> Self {
        let mut part = self.clone();
        part.width = opening.width;
        part.height = opening.height;
        if part.kind != Kind::Door && part.expose[2] {
            part.depth = part.depth.min(opening.depth)
        }
        part
    }

    pub fn with_rules(&self, template: &Self) -> Self {
        let mut part = template.clone();
        if part.expose[0] {
            part.reveals = self.reveals;
        }
        part.fit_by_relation = self.fit_by_relation;
        part.width = self.width;
        part.height = self.height;
        part.open = self.open;
        if part.expose[0] {
            part.gap = self.gap
        }
        if part.expose[1] {
            part.count = self.count
        }
        if part.expose[2] {
            part.depth = self.depth
        }
        part
    }

    pub fn front(&self, row: usize) -> Option<Front> {
        let n = usize::from(self.count);
        if !self.kind.front() || row >= n || n > 6 {
            return None;
        }
        let large = self.large_bottom && n > 1;
        let unit = (self.height - self.gap * (n + 1) as f64) / (n + usize::from(large)) as f64;
        let top = self.height - (unit + self.gap) * row as f64;
        let bottom = top
            - self.gap
            - if large && row + 1 == n {
                2. * unit
            } else {
                unit
            };
        let gaps = self.reveals[row].map(|v| v.unwrap_or(self.gap));
        Some(Front {
            gaps,
            bottom,
            y: if row == 0 && self.kind == Kind::Drawer {
                -self.depth * 0.007 * f64::from(self.open)
            } else {
                0.
            },
            width: self.width - gaps[0] - gaps[1],
            height: top - gaps[2] - bottom,
        })
    }

    pub fn build(&self, frame: InstanceTransform) -> Result<Model> {
        let err = tr!("kit.invalid");
        if !frame.valid()
            || self.name.trim().is_empty()
            || self.name.len() > 256
            || !(1..=6).contains(&self.count)
            || self.open > 100
            || self.finish > 3
            || ![self.width, self.depth, self.height]
                .into_iter()
                .all(|d| (1.0..=20000.).contains(&d))
            || self
                .reveals
                .iter()
                .flatten()
                .flatten()
                .any(|v| !(0.0..=50.).contains(v))
            || !(0.0..=50.).contains(&self.gap)
        {
            return Err(err);
        }
        let mut m = Model::default();
        let (w, h, d, g) = (self.width, self.height, self.depth, self.gap);
        let wood = self.legacy_color();
        let n = f64::from(self.count);
        let mut board = |name, x, y, z, a, b, c, role: usize| {
            m.panel(name, [x, y, z], [a, b, c], wood, self.wood[role].as_ref())
        };
        match self.kind {
            Kind::Cabinet => {
                if d < 100. || h < 136. || self.openings(frame).iter().any(|o| o.width < 100.) {
                    return Err(err);
                }
                board(tr!("kit.bottom"), 0., 0., 0., w, d, 18., 0)?;
                board(tr!("kit.top"), 0., 0., h - 18., w, d, 18., 0)?;
                board(tr!("kit.back"), 0., d - 12., 18., w, 12., h - 36., 1)?;
                let mut x = 0.;
                for opening in self.openings(frame) {
                    board(tr!("kit.side"), x, 0., 18., 18., d - 12., h - 36., 0)?;
                    x += opening.width + 18.;
                }
                board(tr!("kit.side"), x, 0., 18., 18., d - 12., h - 36., 0)?;
            }
            Kind::Shelf => {
                if h / (n + 1.) < 20. {
                    return Err(err);
                }
                for i in 1..=self.count {
                    board(
                        Kind::Shelf.label(),
                        g,
                        0.,
                        h * f64::from(i) / (n + 1.) - 9.,
                        w - 2. * g,
                        d,
                        18.,
                        0,
                    )?;
                }
            }
            Kind::Handle | Kind::Knob => m.pull(w / 2., h / 2., 0., w, self.kind == Kind::Knob)?,
            Kind::Drawer | Kind::Door | Kind::Custom => {
                let large = self.large_bottom && self.count > 1;
                let unit = (h - g * (n + 1.)) / (n + if large { 1. } else { 0. });
                let mut top = h - g;
                for i in 0..self.count {
                    let height = if large && i == self.count - 1 {
                        2. * unit
                    } else {
                        unit
                    };
                    let z = top - height;
                    top = z - g;
                    let width = w - 2. * g;
                    if let Kind::Custom = self.kind {
                        let cell = self.source.as_ref().ok_or(err)?;
                        if i == 0 {
                            cell.validate()?;
                            if cell.objects.values().any(|o| o.parametric.is_some()) {
                                return Err(err);
                            }
                        }
                        let (min, max) = cell.bounds().ok_or(err)?;
                        let width = self.formula_value()? - 2. * g;
                        if width < 1. || height < 1. || (max - min).min_element() < 1e-7 {
                            return Err(err);
                        }
                        let scale = DMat3::from_diagonal(
                            DVec3::new(width, d, height) / 1000. / (max - min),
                        );
                        let mut copy = cell.as_ref().clone();
                        copy.transform_contents(
                            scale,
                            DVec3::new((w - width) / 2., 0., z) / 1000. - scale * min,
                        );
                        let (roots, map) = m.paste_mapped(&copy, DVec3::ZERO, true);
                        if roots.is_empty() {
                            return Err(err);
                        }
                        m.copy_internal_rules(
                            &copy,
                            &map,
                            DVec3::new((w - width) / 2., 0., z) / 1000.,
                        );
                        continue;
                    }
                    if height < 60. || width < 80. || (self.kind == Kind::Drawer && d < 80.) {
                        return Err(err);
                    }
                    let front = self.front(usize::from(i)).ok_or(err)?;
                    if front.height < 60. || front.width < 80. {
                        return Err(err);
                    }
                    let y = front.y;
                    m.panel(
                        tr!("kit.front"),
                        [front.gaps[0], y, front.bottom],
                        [front.width, 18., front.height],
                        wood,
                        self.wood[0].as_ref(),
                    )?;
                    if self.kind == Kind::Drawer {
                        let birch = [238, 207, 158];
                        m.panel(
                            tr!("kit.bottom"),
                            [g + 12., y + 18., z + 8.],
                            [width - 24., d - 18., 9.],
                            birch,
                            self.wood[2].as_ref(),
                        )?;
                        for x in [g + 12., w - g - 24.] {
                            m.panel(
                                tr!("kit.side"),
                                [x, y + 18., z + 17.],
                                [12., d - 18., height - 32.],
                                birch,
                                self.wood[1].as_ref(),
                            )?;
                        }
                        m.panel(
                            tr!("kit.back"),
                            [g + 24., y + d - 12., z + 17.],
                            [width - 48., 12., height - 32.],
                            birch,
                            self.wood[1].as_ref(),
                        )?;
                    }
                    let length = if self.knob {
                        28.
                    } else {
                        self.formula_value()?
                    };
                    if length > front.width - 10. {
                        return Err(err);
                    }
                    m.pull(
                        front.gaps[0] + front.width / 2.,
                        front.bottom + front.height * 0.58,
                        y,
                        length,
                        self.knob,
                    )?;
                }
            }
        }
        let children = m.root_entities();
        if children.is_empty() {
            return Err(err);
        }
        let id = m.kit_group(&self.name, children);
        m.objects.get_mut(&id).unwrap().parametric = Some(Arc::new(self.clone()));
        m.install_parameters(id);
        m.transform_contents(frame.linear(), frame.translation);
        if self.kind == Kind::Custom {
            m.transform_template_constraints(frame);
            m.validate_constraints()?;
        }
        Ok(m)
    }
}

impl Model {
    fn kit_group(&mut self, name: &str, entities: BTreeSet<u64>) -> u64 {
        let id = self.id();
        self.objects.insert(
            id,
            Object {
                id,
                name: name.trim().to_owned(),
                parametric: None,
                joinery_axes: None,
                surface_treatment: Default::default(),
                surface_treatment_customized: false,
                stock_material: None,
                stock_material_id: None,
                cut_allowance_tenths_mm: 0,
                outliner_order: None,
                transform: Some(InstanceTransform::default()),
                grain_axis: None,
                kind: ObjectKind::Group,
                entities,
                definition_entities: Default::default(),
            },
        );
        id
    }

    // Construct closed isolated boxes with outward winding. No coplanar
    // inference or merging between adjacent boards.
    fn panel(
        &mut self,
        name: &str,
        base: [f64; 3],
        size: [f64; 3],
        color: [u8; 3],
        stock: Option<&(Uuid, StockMaterial)>,
    ) -> Result<()> {
        let size = DVec3::from_array(size);
        if !size.is_finite() || size.min_element() < 1. {
            return Err(tr!("kit.invalid"));
        }
        let mut entities = BTreeSet::new();
        let ids: [u64; 8] = std::array::from_fn(|i| {
            let id = self.id();
            let offset = DVec3::new((i & 1) as f64, ((i >> 1) & 1) as f64, ((i >> 2) & 1) as f64);
            self.vertices.insert(
                id,
                Vertex {
                    id,
                    position: (DVec3::from_array(base) + size * offset) / 1000.,
                },
            );
            id
        });
        for i in 0..8 {
            for mask in [1, 2, 4] {
                if i & mask == 0 {
                    let id = self.id();
                    self.edges.insert(
                        id,
                        Edge {
                            id,
                            a: ids[i],
                            b: ids[i | mask],
                        },
                    );
                    entities.insert(id);
                }
            }
        }
        for corners in [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ] {
            let id = self.id();
            self.faces.insert(
                id,
                Face {
                    id,
                    vertices: corners.map(|i| ids[i]).to_vec(),
                    holes: vec![],
                },
            );
            if stock.is_none() {
                self.face_colors.insert(id, color);
            }
            entities.insert(id);
        }
        let board = self.kit_group(name, entities);
        if let Some((id, material)) = stock {
            self.stock_materials
                .entry(*id)
                .or_insert_with(|| material.clone());
            self.objects.get_mut(&board).unwrap().stock_material_id = Some(*id);
        }
        Ok(())
    }

    fn pull(&mut self, x: f64, z: f64, y: f64, length: f64, knob: bool) -> Result<()> {
        let color = [61, 58, 54];
        let (name, h) = if knob {
            (Kind::Knob.label(), 28.)
        } else {
            (Kind::Handle.label(), 14.)
        };
        for sign in if knob { &[0.][..] } else { &[-1., 1.][..] } {
            self.panel(
                name,
                [x + sign * length * 0.35 - 6., y - 20., z - 6.],
                [12., 20., 12.],
                color,
                None,
            )?;
        }
        self.panel(
            name,
            [x - length / 2., y - 32., z - h / 2.],
            [length, 12., h],
            color,
            None,
        )
    }

    /// Place an insert and attach its frame to the host in one transaction.
    pub fn insert_fitted(&self, host: u64, insert: &Model) -> Result<(Model, u64)> {
        let mut next = self.clone();
        let ids = next.paste_entities(insert, DVec3::ZERO);
        if ids.len() != 1 {
            return Err(tr!("kit.invalid"));
        }
        let id = *ids.first().unwrap();
        let object = next.objects.get_mut(&id).ok_or(tr!("kit.invalid"))?;
        Arc::make_mut(object.parametric.as_mut().ok_or(tr!("kit.invalid"))?).fit_by_relation = true;
        next.relate(id, host, crate::RelationKind::Rigid, [None; 2])?;
        next.validate()?;
        Ok((next, id))
    }

    pub fn fitted_host(&self, id: u64) -> Option<u64> {
        let host = self.relations.get(&id)?.reference;
        (self.part(id)?.fit_by_relation && self.fitted_to(id, host)).then_some(host)
    }

    /// Refit from the original snapshot. Never translate the rigid assembly or
    /// remove a user-defined mate to make room for the new one.
    pub fn move_fitted(
        &self,
        id: u64,
        host: u64,
        bay: Opening,
        copy: bool,
    ) -> Result<(Model, u64)> {
        let source = self.part(id).ok_or(tr!("kit.invalid"))?;
        let cabinet = self.objects.get(&host).ok_or(tr!("kit.invalid"))?;
        let openings = match self.part(host) {
            Some(p) => p.openings(cabinet.transform.unwrap_or_default()),
            None => self.panel_openings(host),
        };
        if source.kind == Kind::Cabinet
            || source.kind.hardware()
            || !openings.contains(&bay)
            || self.is_locked(host)
            || self.is_hidden(host)
            || self.parent(host).is_some()
            || self.parent(id).is_some()
            || self.selection_protected(&[id].into())
        {
            return Err(tr!("kit.protected"));
        }
        if self.occupant(bay).is_some() {
            return Err(tr!("kit.occupied"));
        }
        if !copy && self.relations.contains_key(&id) && self.fitted_host(id).is_none() {
            return Err(tr!("pv.conflict"));
        }
        let mut fitted = source.fitted(bay);
        if fitted.depth > bay.depth {
            return Err(tr!("kit.invalid"));
        }
        fitted.fit_by_relation = true;
        let mut next = self.clone();
        let moved = if copy {
            let clip = self.copy_entities(&[id].into());
            *next
                .paste_entities(&clip, DVec3::ZERO)
                .first()
                .ok_or(tr!("kit.invalid"))?
        } else {
            id
        };
        next.replace_part(moved, &fitted, bay.frame)?;
        let rule = next.capture_relation(moved, host, crate::RelationKind::Rigid, [None; 2])?;
        next.relations.insert(moved, rule);
        next.resolve_relations(self)?;
        next.validate()?;
        Ok((next, moved))
    }

    fn fitted_to(&self, id: u64, host: u64) -> bool {
        self.relations.get(&id).is_some_and(|r| {
            r.kind == crate::RelationKind::Rigid
                && r.reference == host
                && r.members().next().is_none()
        })
    }

    pub fn part(&self, id: u64) -> Option<&Part> {
        self.objects.get(&id)?.parametric.as_deref()
    }

    // The first save wraps the original geometry without moving it or breaking
    // external references. Further edits use the same validation as catalog parts.
    pub fn bind_part(&self, selected: &BTreeSet<u64>, part: &Part) -> Result<(Model, u64)> {
        let (original, frame) = Part::capture(self, selected)?;
        if part.kind != Kind::Custom || original.source != part.source {
            return Err(tr!("kit.protected"));
        }
        let mut next = self.clone();
        let id = next.kit_group(&part.name, selected.clone());
        let root = next.objects.get_mut(&id).unwrap();
        root.parametric = Some(Arc::new(original));
        root.transform = Some(frame);
        next.install_parameters(id);
        next.replace_part(id, part, frame)?;
        next.resolve_relations(self)?;
        next.validate()?;
        Ok((next, id))
    }

    // Never overwrite subsequent manual edits, joinery or locked descendants.
    // The app evaluates replacements on a candidate and commits the entire
    // resulting model in a single history entry.
    fn replace_part(&mut self, id: u64, part: &Part, frame: InstanceTransform) -> Result<()> {
        let err = tr!("kit.protected");
        let old = self.objects.get(&id).ok_or(err)?.clone();
        let roots = BTreeSet::from([id]);
        let contents = self.expand_entities(&roots);
        if self.edit_context.is_some()
            || self.parent(id).is_some()
            || self.selection_protected(&roots)
            || self
                .connections
                .values()
                .any(|c| c.members.iter().any(|i| contents.contains(i)))
            || contents
                .iter()
                .any(|i| self.routes.contains_key(i) || self.wood_glue.contains_key(i))
        {
            return Err(err);
        }
        let expected = old
            .parametric
            .as_ref()
            .ok_or(err)?
            .build(old.transform.unwrap_or_default())?;
        let actual = self.copy_entities(&roots);
        if actual.vertices.len() != expected.vertices.len()
            || actual.edges.len() != expected.edges.len()
            || actual.faces.len() != expected.faces.len()
            || actual.objects.len() != expected.objects.len()
            || actual
                .vertices
                .values()
                .zip(expected.vertices.values())
                .any(|(a, b)| a.position.distance(b.position) > 1e-6)
            || actual
                .face_colors
                .values()
                .ne(expected.face_colors.values())
            || !actual.dimensions.is_empty()
            || !actual.texts.is_empty()
            || !actual.guides.is_empty()
            || !actual.drill_patterns.is_empty()
        {
            return Err(err);
        }
        let replacement = part.build(frame)?;
        let previous = old.parametric.as_ref().unwrap();
        // Stable topology: retain IDs, nested object labels, stock, colors,
        // measurements, tags and references while updating coordinates.
        if previous.kind != part.kind || previous.source != part.source {
            return Err(err);
        }
        if previous.count == part.count && previous.knob == part.knob {
            for (&key, v) in actual.vertices.keys().zip(replacement.vertices.values()) {
                self.vertices.get_mut(&key).unwrap().position = v.position;
            }
            for (&key, (old_board, new_board)) in actual.objects.keys().filter(|&&k| k != id).zip(
                expected
                    .objects
                    .values()
                    .filter(|o| o.parametric.is_none())
                    .zip(
                        replacement
                            .objects
                            .values()
                            .filter(|o| o.parametric.is_none()),
                    ),
            ) {
                let board = self.objects.get_mut(&key).ok_or(err)?;
                board.transform = new_board.transform;
                if old_board.stock_material_id != new_board.stock_material_id {
                    board.stock_material_id = new_board.stock_material_id;
                    board.stock_material = None;
                    for face in &board.entities {
                        self.face_colors.remove(face);
                    }
                }
            }
            for (key, stock) in replacement.stock_materials {
                self.stock_materials.entry(key).or_insert(stock);
            }
            let root = self.objects.get_mut(&id).unwrap();
            root.parametric = Some(Arc::new(part.clone()));
            root.transform = Some(frame);
            if part.name != previous.name {
                root.name = part.name.clone()
            }
            if previous.expose != part.expose {
                self.refresh_parameters(id)?;
            }
            self.sync_dimensions();
            return Ok(());
        }
        // Rebuilding the board list may discard manual overrides. Ordinary
        // recipe-owned assignments are safe to regenerate.
        if actual
            .objects
            .values()
            .filter(|o| o.id != id)
            .map(|o| o.stock_material_id)
            .ne(expected
                .objects
                .values()
                .filter(|o| o.parametric.is_none())
                .map(|o| o.stock_material_id))
            || contents.iter().any(|i| {
                (*i != id && (self.entity_tags.contains_key(i) || self.hidden.contains(i)))
                    || self.objects.get(i).is_some_and(|o| {
                        (*i == id && o.stock_material_id.is_some())
                            || o.stock_material.is_some()
                            || o.surface_treatment_customized
                            || o.cut_allowance_tenths_mm != 0
                            || o.grain_axis.is_some()
                            || !matches!(o.kind, ObjectKind::Group)
                    })
            })
        {
            return Err(err);
        }
        // A change of topology cannot silently discard a user constraint.
        let mut bindings = std::collections::BTreeMap::new();
        for (edge, c) in &self.constraints {
            if let crate::Constraint::Component {
                owner,
                parameter,
                variable,
            } = c
                && *owner == id
            {
                if let Some(name) = variable {
                    bindings.insert(*parameter, name.clone());
                }
            } else if contents.contains(edge) && *edge != id {
                return Err(err);
            }
        }
        if self.relations.iter().any(|(edge, r)| {
            [*edge, r.reference]
                .into_iter()
                .chain(r.scopes.iter().flatten().copied())
                .chain(r.members())
                .any(|e| e != id && contents.contains(&e))
        }) || self.constraints.contains_key(&id)
        {
            return Err(err);
        }
        // The root ID survives rebuilding. Preserve its external mates.
        let links = self
            .relations
            .iter()
            .filter(|(key, r)| **key == id || r.contains(id) || r.scopes.contains(&Some(id)))
            .map(|(&key, r)| (key, r.clone()))
            .collect::<Vec<_>>();
        let tag = self.entity_tags.get(&id).copied();
        let hidden = self.hidden.contains(&id);
        self.erase(&roots);
        if self.objects.contains_key(&id) {
            return Err(err);
        }
        let fresh = *self
            .paste_entities(&replacement, DVec3::ZERO)
            .first()
            .ok_or(err)?;
        let mut object = self.objects.remove(&fresh).ok_or(err)?;
        object.id = id;
        object.outliner_order = old.outliner_order;
        self.objects.insert(id, object);
        self.relations.extend(links);
        self.restore_bindings(fresh, id, bindings)?;
        if let Some(tag) = tag {
            self.entity_tags.insert(id, tag);
        }
        if hidden {
            self.hidden.insert(id);
        }
        Ok(())
    }

    pub fn adjust_part(&self, id: u64, part: &Part, shared: bool) -> Result<Self> {
        let mut candidate = self.clone();
        candidate.apply_part(id, part, shared)?;
        candidate.resolve_relations(self)?;
        candidate.validate()?;
        Ok(candidate)
    }

    fn apply_part(&mut self, id: u64, part: &Part, shared: bool) -> Result<()> {
        let old = self.part(id).ok_or(tr!("kit.invalid"))?;
        let mut edits = Vec::new();
        let mut refit = Vec::new();
        let link = old.link.filter(|_| shared);
        for (&key, obj) in &self.objects {
            let Some(prev) = self.part(key) else { continue };
            if key != id && (link.is_none() || prev.link != link) {
                continue;
            }
            let next = if shared {
                prev.with_rules(part)
            } else {
                part.clone()
            };
            let frame = obj.transform.unwrap_or_default();
            if prev.kind != Kind::Cabinet && !prev.kind.hardware() {
                for host in self.objects.values().filter(|o| {
                    o.parametric
                        .as_ref()
                        .is_some_and(|p| p.kind == Kind::Cabinet)
                }) {
                    if prev.fit_by_relation && !self.fitted_to(key, host.id) {
                        continue;
                    }
                    for bay in host
                        .parametric
                        .as_ref()
                        .unwrap()
                        .openings(host.transform.unwrap_or_default())
                    {
                        if bay.matches(frame)
                            && (next.width > bay.width + 1e-6
                                || next.height > bay.height + 1e-6
                                || next.depth > bay.depth + 1e-6)
                        {
                            return Err(tr!("kit.invalid"));
                        }
                    }
                }
            }
            if prev.kind == Kind::Cabinet {
                let openings = next.openings(frame);
                for (index, opening) in prev.openings(frame).iter().enumerate() {
                    if let Some(child) = self.occupant(*opening) {
                        if self.fitted_to(child, key) {
                            refit.push((child, key));
                        } else if self.part(child).unwrap().fit_by_relation {
                            continue;
                        }
                        let target = *openings.get(index).ok_or(tr!("kit.invalid"))?;
                        let fitted = self.part(child).unwrap().fitted(target);
                        if fitted.depth > target.depth {
                            return Err(tr!("kit.invalid"));
                        }
                        edits.push((child, fitted, target.frame));
                    }
                }
            }
            edits.push((key, next, frame));
        }
        for (id, p, frame) in edits {
            self.replace_part(id, &p, frame)?;
        }
        // A new divider position changes the relative transform intentionally.
        // Re-capture it before the solver propagates motion to other mates.
        for (child, host) in refit {
            let rule = self.capture_relation(child, host, crate::RelationKind::Rigid, [None; 2])?;
            self.relations.insert(child, rule);
        }
        Ok(())
    }

    /// For a selected conventional carcass, find rectangular bays between
    /// adjacent uprights and horizontal panels. Only consider direct children
    /// and a common front, so unrelated boards cannot invent drop targets.
    pub fn panel_openings(&self, id: u64) -> Vec<Opening> {
        let Some(root) = self.objects.get(&id) else {
            return vec![];
        };
        if root.parametric.is_some()
            || !(4..=64).contains(&root.entities.len())
            || self.is_hidden(id)
            || self.is_locked(id)
        {
            return vec![];
        }
        let frame = root.transform.unwrap_or_default();
        let basis = frame.linear();
        let mut vertical = vec![];
        let mut horizontal = vec![];
        let mut bounds = vec![];
        for &child in &root.entities {
            if !self.is_board_object(child) || self.is_hidden(child) {
                return vec![];
            }
            let Some((lo, hi)) = self.selection_bounds_in_basis(&BTreeSet::from([child]), basis)
            else {
                return vec![];
            };
            let dim = hi - lo;
            if dim.y > 0.08 && dim.x < 0.07 && dim.z > 0.08 {
                vertical.push((lo, hi))
            }
            if dim.y > 0.08 && dim.z < 0.07 && dim.x > 0.08 {
                horizontal.push((lo, hi))
            }
            bounds.push((lo, hi));
        }
        vertical.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
        horizontal.sort_by(|a, b| a.0.z.total_cmp(&b.0.z));
        let mut openings = Vec::new();
        const TOL: f64 = 0.002;
        for pair in vertical.windows(2) {
            let [(l, r), (a, b)] = [pair[0], pair[1]];
            if a.x - r.x < 0.08 || (l.y - a.y).abs() > TOL {
                continue;
            }
            let spans: Vec<_> = horizontal
                .iter()
                .filter(|(lo, hi)| {
                    lo.x <= r.x + TOL && hi.x >= a.x - TOL && (lo.y - l.y).abs() < TOL
                })
                .copied()
                .collect();
            for section in spans.windows(2) {
                let [(bottom, base), (top, lid)] = [section[0], section[1]];
                let height = top.z - base.z;
                if height < 0.08 || base.z < l.z.max(a.z) - TOL || top.z > r.z.min(b.z) + TOL {
                    continue;
                }
                let front = l.y.max(a.y).max(bottom.y).max(top.y);
                let mut rear = r.y.min(b.y).min(base.y).min(lid.y);
                for &(lo, hi) in &bounds {
                    if lo.x < a.x - TOL
                        && hi.x > r.x + TOL
                        && lo.z < top.z - TOL
                        && hi.z > base.z + TOL
                    {
                        rear = rear.min(lo.y)
                    }
                }
                if rear - front > 0.08 {
                    openings.push(Opening {
                        frame: InstanceTransform {
                            translation: basis * DVec3::new(r.x, front, base.z),
                            basis,
                            ..Default::default()
                        },
                        width: (a.x - r.x) * 1000.,
                        depth: (rear - front) * 1000.,
                        height: height * 1000.,
                    });
                }
            }
        }
        openings
    }

    pub fn occupant(&self, opening: Opening) -> Option<u64> {
        self.objects.values().find_map(|object| {
            let part = object.parametric.as_ref()?;
            let frame = object.transform?;
            (part.kind != Kind::Cabinet && !part.kind.hardware() && opening.matches(frame))
                .then_some(object.id)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn add(model: &mut Model, p: &Part, t: InstanceTransform) -> u64 {
        let clip = p.build(t).unwrap();
        clip.validate().unwrap();
        *model.paste_entities(&clip, DVec3::ZERO).first().unwrap()
    }
    #[test]
    fn component_move_refits_without_moving_the_host() {
        let mut scene = Model::default();
        let cabinet = Part::new(Kind::Cabinet);
        let host = add(&mut scene, &cabinet, Default::default());
        let bays = cabinet.openings(Default::default());
        let mut drawer = Part::new(Kind::Drawer).fitted(bays[0]);
        drawer.knob = true;
        let (scene, id) = scene
            .insert_fitted(host, &drawer.build(bays[0].frame).unwrap())
            .unwrap();
        let (moved, same) = scene.move_fitted(id, host, bays[1], false).unwrap();
        assert_eq!(same, id);
        assert_eq!(moved.occupant(bays[0]), None);
        assert_eq!(moved.occupant(bays[1]), Some(id));
        assert_eq!(moved.part(id).unwrap().width, bays[1].width);
        assert_eq!(moved.objects[&host], scene.objects[&host]);
        assert_eq!(moved.fitted_host(id), Some(host));
        let (copied, other) = moved.move_fitted(id, host, bays[0], true).unwrap();
        assert_ne!(id, other);
        assert!(copied.part(other).unwrap().knob);
        assert_eq!(copied.occupant(bays[0]), Some(other));
        assert_eq!(copied.occupant(bays[1]), Some(id));
        assert_eq!(copied.fitted_host(other), Some(host));
        assert!(copied.move_fitted(id, host, bays[0], false).is_err());
    }

    #[test]
    fn component_move_transfers_rigid_attachment_to_rotated_cabinet() {
        let mut m = Model::default();
        let cabinet = Part::new(Kind::Cabinet);
        let old = add(&mut m, &cabinet, Default::default());
        let frame = InstanceTransform {
            basis: DMat3::from_rotation_z(0.6),
            translation: DVec3::X * 4.,
            ..Default::default()
        };
        let new = add(&mut m, &cabinet, frame);
        let from = cabinet.openings(Default::default())[0];
        let to = cabinet.openings(frame)[2];
        let shelf = Part::new(Kind::Shelf)
            .fitted(from)
            .build(from.frame)
            .unwrap();
        let (m, id) = m.insert_fitted(old, &shelf).unwrap();
        let (mut next, _) = m.move_fitted(id, new, to, false).unwrap();
        assert_eq!(next.fitted_host(id), Some(new));
        next.move_selection(&[old].into(), DVec3::Y).unwrap();
        assert_eq!(next.occupant(to), Some(id));
        next.move_selection(&[new].into(), DVec3::Z).unwrap();
        assert_eq!(
            next.occupant(cabinet.openings(frame.translated(DVec3::Z))[2]),
            Some(id)
        );
    }

    #[test]
    fn catalog_builds_real_closed_boards() {
        for k in [
            Kind::Cabinet,
            Kind::Drawer,
            Kind::Door,
            Kind::Shelf,
            Kind::Handle,
            Kind::Knob,
        ] {
            let m = Part::new(k).build(Default::default()).unwrap();
            m.validate().unwrap();
            for &id in m.objects.keys().filter(|&&id| m.is_board_object(id)) {
                assert!(m.solid_volume(id).unwrap() > 0.);
            }
        }
    }
    #[test]
    fn fitted_copies_share_rules_keep_local_inputs_and_undo() {
        let mut m = Model::default();
        let frame = InstanceTransform {
            translation: DVec3::ONE,
            basis: DMat3::from_rotation_z(0.4),
            ..Default::default()
        };
        let mut cabinet = Part::new(Kind::Cabinet);
        let host = add(&mut m, &cabinet, frame);
        let openings = cabinet.openings(frame);
        let mut part = Part::new(Kind::Drawer);
        part.link = Some(Uuid::new_v4());
        let a = add(&mut m, &part.fitted(openings[0]), openings[0].frame);
        part.count = 3;
        let b = add(&mut m, &part.fitted(openings[2]), openings[2].frame);
        assert_eq!(m.occupant(openings[0]), Some(a));
        let mut too_wide = m.part(a).unwrap().clone();
        too_wide.width += 1.;
        assert!(m.adjust_part(a, &too_wide, false).is_err());
        let mut doc = crate::Document::default();
        part.formula = "W / 2".into();
        part.large_bottom = true;
        doc.model = m.adjust_part(a, &part, true).unwrap();
        assert_eq!(doc.model.part(a).unwrap().count, 2);
        assert_eq!(doc.model.part(b).unwrap().count, 3);
        assert_eq!(doc.model.part(b).unwrap().formula_value(), Ok(180.));
        doc.history.record("kit", m.clone(), &doc.model);
        let mut saved: crate::Document =
            serde_json::from_slice(&serde_json::to_vec(&doc).unwrap()).unwrap();
        assert!(saved.history.undo(&mut saved.model));
        assert_eq!(saved.model, m);
        cabinet.width = 1500.;
        let resized = m.adjust_part(host, &cabinet, false).unwrap();
        assert_eq!(resized.occupant(cabinet.openings(frame)[2]), Some(b));
        m.locked.insert(b);
        assert!(m.adjust_part(a, &part, true).is_err());
        assert!(m.adjust_part(a, &part.fitted(openings[0]), false).is_ok());
        assert!(!m.part(a).unwrap().large_bottom);
    }
    #[test]
    fn existing_group_recognizes_rotated_openings_and_preserves_ids_on_capture() {
        let mut m = Model::default();
        let frame = InstanceTransform {
            translation: DVec3::new(-4., 2., 1.),
            basis: DMat3::from_rotation_z(0.7),
            ..Default::default()
        };
        let cabinet = Part::new(Kind::Cabinet);
        let id = add(&mut m, &cabinet, frame);
        m.objects.get_mut(&id).unwrap().parametric = None;
        m.constraints.clear();
        let openings = m.panel_openings(id);
        assert_eq!(openings.len(), 3);
        for (a, b) in openings.iter().zip(cabinet.openings(frame)) {
            assert!(a.frame.translation.distance(b.frame.translation) < 1e-6);
            assert!((a.width - b.width).abs() < 1e-5 && (a.depth - b.depth).abs() < 1e-5);
        }
        let selected = BTreeSet::from([id]);
        let (mut template, _) = Part::capture(&m, &selected).unwrap();
        template.link = Some(Uuid::new_v4());
        let (bound, wrapper) = m.bind_part(&selected, &template).unwrap();
        assert_eq!(bound.parent(id), Some(wrapper));
        assert_eq!(bound.faces, m.faces);
        assert_eq!(bound.edges, m.edges);
        template.count = 2;
        let changed = bound.adjust_part(wrapper, &template, false).unwrap();
        assert_eq!(changed.vertices.len(), 2 * m.vertices.len());
    }

    #[test]
    fn captured_geometry_keeps_shape_and_can_repeat() {
        let mut m = Model::default();
        let id = add(
            &mut m,
            &Part::new(Kind::Drawer),
            InstanceTransform::default().translated(DVec3::Y),
        );
        let (mut cell, frame) = Part::capture(&m, &BTreeSet::from([id])).unwrap();
        let copy = cell.build(frame).unwrap();
        for (a, b) in copy.vertices.values().zip(m.vertices.values()) {
            assert!(a.position.distance(b.position) < 1e-8);
        }
        cell.formula = "W - 20".into();
        cell.count = 2;
        let copy = cell.build(frame).unwrap();
        copy.validate().unwrap();
        assert_eq!(copy.vertices.len(), 2 * m.vertices.len());
        for bad in ["NaN", "W / 0", "W + 10", "-1", "W + abc"] {
            cell.formula = bad.into();
            assert!(cell.build(frame).is_err());
        }
    }
}
