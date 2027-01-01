//! Design component catalog and transactional editing of linked recipes.
use super::*;
use crate::inspector_table::inspector_field;
use benchup_core::component_recipes::{Kind, Opening, Parameter, Part};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Library {
    pub templates: Vec<Arc<Part>>,
    pub placement: Option<Placement>,
    pub dragging: bool,
    pub editor: Option<Editor>,
    pub live: Option<(u64, Model)>,
    pub all_reveals: bool,
}
pub(super) struct Editor {
    pub selection: BTreeSet<u64>,
    part: Part,
    shared: bool,
    preview: Option<Model>,
    error: Option<&'static str>,
}
pub(super) struct Placement {
    part: Arc<Part>,
    pub targets: Vec<Target>,
    pub target: Option<Opening>,
    replace: Option<u64>,
    pub error: Option<&'static str>,
}
pub(super) struct Target {
    host: u64,
    pub opening: Opening,
    replace: Option<u64>,
}

impl Library {
    pub fn search(&self, filter: &str) -> Vec<Arc<Part>> {
        self.templates
            .iter()
            .cloned()
            .chain(
                [
                    Kind::Cabinet,
                    Kind::Drawer,
                    Kind::Door,
                    Kind::Shelf,
                    Kind::Handle,
                    Kind::Knob,
                ]
                .into_iter()
                .map(|k| Arc::new(Part::new(k))),
            )
            .filter(|p| searchable_selector::matches_query(&p.name, filter))
            .collect()
    }
    pub fn preview(&self, selection: &BTreeSet<u64>, stage: MainSection) -> Option<&Model> {
        if let Some((id, preview)) = &self.live
            && stage == MainSection::Design
            && selection.len() == 1
            && selection.contains(id)
        {
            return Some(preview);
        }
        self.editor
            .as_ref()
            .filter(|e| &e.selection == selection && stage == MainSection::Design)?
            .preview
            .as_ref()
    }
}

fn placement_targets(scene: &Model, part: &Part, conventional: Option<u64>) -> Vec<Target> {
    let mut targets = Vec::new();
    // Ray targets are assembled once, not by walking scene geometry on every move.
    for (&id, object) in &scene.objects {
        let Some(p) = object.parametric.as_ref() else {
            continue;
        };
        if scene.is_hidden(id) || scene.is_locked(id) || scene.parent(id).is_some() {
            continue;
        }
        let frame = object.transform.unwrap_or_default();
        if part.kind.hardware() && p.kind.front() {
            targets.push(Target {
                host: id,
                opening: Opening {
                    frame,
                    width: p.width,
                    height: p.height,
                    depth: p.depth,
                },
                replace: Some(id),
            });
        } else if !part.kind.hardware() && part.kind != Kind::Cabinet {
            for opening in p.openings(frame) {
                targets.push(Target {
                    host: id,
                    opening,
                    replace: scene.occupant(opening),
                });
            }
        }
    }
    if !part.kind.hardware()
        && part.kind != Kind::Cabinet
        && let Some(id) = conventional
    {
        for opening in scene.panel_openings(id) {
            targets.push(Target {
                host: id,
                opening,
                replace: scene.occupant(opening),
            });
        }
    }
    targets
}

fn nearest_target(targets: &[Target], ray: benchup_core::Ray) -> Option<&Target> {
    targets
        .iter()
        .filter_map(|t| Some((t, t.opening.hit(ray)?)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(t, _)| t)
}

pub(super) struct ComponentMove {
    source: u64,
    attached: bool,
    pub targets: Vec<Target>,
    pub target: Option<Opening>,
    copy: bool,
    result: Option<u64>,
}

impl ComponentMove {
    pub fn active(&self) -> bool {
        self.attached || self.target.is_some()
    }
}

impl Modeling {
    // Keep an attached insert stationary between openings. Falling through to
    // ordinary Move here would translate the whole rigid assembly.
    pub(super) fn preview_opening(&mut self, ray: benchup_core::Ray, free: bool) -> bool {
        let Some(moving) = &mut self.component_move else {
            return false;
        };
        let nearest = (!free)
            .then(|| nearest_target(&moving.targets, ray))
            .flatten();
        let target = nearest.map(|t| t.opening);
        if moving.target == target
            && moving.copy == self.copy
            && (self.preview.is_some() || self.error.is_some())
        {
            return moving.active();
        }
        if target.is_none() && !moving.active() {
            return false;
        }
        moving.target = target;
        moving.copy = self.copy;
        moving.result = None;
        self.preview = None;
        self.preview_delta = None;
        self.error = None;
        self.snap = None;
        self.guides.clear();
        self.value = 0.;
        self.direction = DVec3::ZERO;
        let Some(t) = nearest else {
            if moving.attached {
                self.error = Some(tr!("kit.move_opening"));
            }
            return moving.attached;
        };
        let origin = self.base.objects[&moving.source]
            .transform
            .unwrap_or_default()
            .translation;
        self.direction = t.opening.frame.translation - origin;
        self.value = self.direction.length();
        if t.replace == Some(moving.source) && !self.copy {
            self.error = Some(tr!("kit.move_opening"));
        } else {
            match self
                .base
                .move_fitted(moving.source, t.host, t.opening, self.copy)
            {
                Ok((model, id)) => {
                    moving.result = Some(id);
                    self.preview = Some(model);
                }
                Err(msg) => self.error = Some(msg),
            }
        }
        true
    }
}

impl BenchUpApp {
    pub(super) fn begin_component_move(&self) -> Option<ComponentMove> {
        let scene = &self.doc.model;
        if self.tool != Tool::Move
            || self.main_section != MainSection::Design
            || scene.edit_context.is_some()
        {
            return None;
        }
        let source = self.selected_part_id()?;
        let part = scene.part(source)?;
        if part.kind == Kind::Cabinet || part.kind.hardware() {
            return None;
        }
        let host = scene.fitted_host(source);
        let targets = placement_targets(scene, part, host);
        (host.is_some() || !targets.is_empty()).then_some(ComponentMove {
            source,
            attached: host.is_some(),
            targets,
            target: None,
            copy: false,
            result: None,
        })
    }

    pub(super) fn commit_component_move(&mut self, ctx: &egui::Context) -> bool {
        let Some(edit) = &mut self.modeling else {
            return false;
        };
        let Some(moving) = edit.component_move.as_ref().filter(|m| m.active()) else {
            return false;
        };
        if let (Some(id), Some(after)) = (moving.result, edit.preview.take()) {
            let label = if edit.copy {
                tr!("app.move_copy")
            } else {
                Tool::Move.label()
            };
            self.length_input.clear();
            self.commit_kit(ctx, after, label, id);
        } else if let Some(msg) = edit.error {
            self.say(ctx, msg);
        }
        true
    }

    // Component placement uses Move. Ordinary clipboard paste uses Select.
    pub(super) fn placing_component(&self) -> bool {
        self.tool == Tool::Move && self.paste_preview.is_some()
    }

    pub(super) fn cancel_component_placement(&mut self) {
        self.set_tool(Tool::Select);
        self.notice = None;
    }

    pub(super) fn start_library_placement(
        &mut self,
        ctx: &egui::Context,
        part: Arc<Part>,
        drag: bool,
    ) {
        if !self.shared_edit_allowed(ctx) || self.doc.model.edit_context.is_some() {
            self.say(ctx, tr!("kit.protected"));
            return;
        }
        let model = match part.build(Default::default()) {
            Ok(m) => m,
            Err(msg) => {
                self.say(ctx, msg);
                return;
            }
        };
        self.set_tool(Tool::Move);
        self.close_constraint_sheet();
        self.kits.live = None;
        self.kits.editor = None;
        let targets = placement_targets(&self.doc.model, &part, self.selected_part_id());
        self.kits.dragging = drag;
        self.kits.placement = Some(Placement {
            part,
            targets,
            target: None,
            replace: None,
            error: None,
        });
        self.paste_preview = Some(PastePreview {
            clipboard: GeometryClipboard {
                model,
                anchor: DVec3::ZERO,
            },
            point: self.doc.camera.target,
        });
        self.say(
            ctx,
            tr!("sidebar.click_to_place_the_component_escape_to_cancel"),
        );
    }

    /// A bay owns the entire drop, including a rejected one. Only fall back to
    /// ordinary point snapping when the pointer is outside all the bays.
    pub(super) fn fit_library_preview(&mut self, pos: Pos2) -> bool {
        let (Some(placement), Some(preview)) = (&mut self.kits.placement, &mut self.paste_preview)
        else {
            return false;
        };
        let ray = self
            .doc
            .camera
            .ray(dv(pos - self.viewport.min), dv(self.viewport.size()));
        let nearest = nearest_target(&placement.targets, ray);
        let target = nearest.map(|t| t.opening);
        if target.is_some() {
            preview.point = DVec3::ZERO;
            self.hover = None;
            self.snap = None;
        }
        if placement.target == target {
            return target.is_some();
        }
        placement.target = target;
        placement.replace = None;
        placement.error = None;
        let build = match nearest {
            Some(t) if placement.part.kind.hardware() => {
                placement.replace = t.replace;
                t.replace
                    .and_then(|id| self.doc.model.part(id))
                    .ok_or(tr!("kit.invalid"))
                    .and_then(|source| {
                        let mut p = source.clone();
                        p.knob = placement.part.kind == Kind::Knob;
                        p.build(t.opening.frame)
                    })
            }
            Some(t) if t.replace.is_some() => Err(tr!("kit.occupied")),
            Some(t) => {
                let part = placement.part.fitted(t.opening);
                if part.depth > t.opening.depth {
                    Err(tr!("kit.invalid"))
                } else {
                    part.build(t.opening.frame)
                }
            }
            None => placement.part.build(Default::default()),
        };
        match build {
            Ok(model) => preview.clipboard.model = model,
            Err(msg) => {
                placement.error = Some(msg);
                preview.clipboard.model = Model::default();
            }
        }
        target.is_some()
    }

    pub(super) fn handle_library_drag(&mut self, ctx: &egui::Context) -> bool {
        if !self.kits.dragging || self.paste_preview.is_none() {
            return false;
        }
        let (pos, released, cancelled) = ctx.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.primary_released(),
                !i.focused || (!i.pointer.primary_down() && !i.pointer.primary_released()),
            )
        });
        if cancelled {
            self.cancel_component_placement();
        } else if let Some(pos) = pos.filter(|p| self.viewport.contains(*p)) {
            self.update_pointer(pos);
            if released {
                self.finish_library_placement(ctx)
            }
        } else if released {
            self.cancel_component_placement();
        }
        true
    }

    pub(super) fn finish_library_placement(&mut self, ctx: &egui::Context) {
        self.kits.dragging = false;
        let Some(preview) = self.paste_preview.take() else {
            return;
        };
        self.snap = None;
        if self.tool == Tool::Move {
            self.notice = None;
        }
        let Some(placement) = self.kits.placement.take() else {
            self.paste_at(
                ctx,
                &preview.clipboard,
                preview.point - preview.clipboard.anchor,
            );
            return;
        };
        self.set_tool(Tool::Select);
        if let Some(msg) = placement.error {
            self.say(ctx, msg);
            return;
        }
        if let Some(id) = placement.replace {
            if let Some(p) = self.doc.model.part(id) {
                let mut next = p.clone();
                next.knob = placement.part.kind == Kind::Knob;
                self.adjust_instance(ctx, id, &next);
            }
            return;
        }
        let was_empty = self.doc.model.vertices.is_empty();
        if let Some(target) = placement
            .targets
            .iter()
            .find(|t| Some(t.opening) == placement.target)
        {
            match self
                .doc
                .model
                .insert_fitted(target.host, &preview.clipboard.model)
            {
                Ok((after, id)) => {
                    self.commit_kit(ctx, after, tr!("app.paste"), id);
                }
                Err(msg) => {
                    self.say(ctx, msg);
                    return;
                }
            }
        } else {
            self.paste_at(ctx, &preview.clipboard, preview.point);
        }
        if was_empty {
            self.fit_selection(ctx);
        }
        self.show_part_properties(ctx);
    }

    fn show_part_properties(&mut self, ctx: &egui::Context) {
        self.inspector = true;
        sidebar::set_section_open(ctx, "entity_info", true);
        ctx.request_repaint();
    }

    pub(super) fn commit_kit(
        &mut self,
        ctx: &egui::Context,
        after: Model,
        label: &str,
        id: u64,
    ) -> bool {
        let before = std::mem::replace(&mut self.doc.model, after);
        if !self.commit_changed_edit(label, before, ctx) {
            return false;
        }
        self.selected = BTreeSet::from([id]);
        ctx.request_repaint();
        true
    }

    fn adjust_instance(&mut self, ctx: &egui::Context, id: u64, part: &Part) {
        match self.doc.model.adjust_part(id, part, false) {
            Ok(model) => {
                self.commit_kit(ctx, model, tr!("kit.adjust"), id);
            }
            Err(msg) => self.say(ctx, msg),
        }
    }

    pub(super) fn can_save_template(&self) -> bool {
        let model = &self.doc.model;
        self.main_section == MainSection::Design
            && model.edit_context.is_none()
            && !self.selected.is_empty()
            && self
                .selected
                .iter()
                .all(|id| model.objects.contains_key(id))
            && model
                .objects
                .values()
                .all(|o| o.entities.is_disjoint(&self.selected))
    }

    pub(super) fn edit_template(&mut self, ctx: &egui::Context, shared: bool) {
        if !self.can_save_template() || !self.selected_part_edit_allowed(ctx) {
            return;
        }
        let mut part = if let Some(p) = self
            .selected_part_id()
            .and_then(|id| self.doc.model.part(id))
        {
            p.clone()
        } else {
            match Part::capture(&self.doc.model, &self.selected) {
                Ok((result, _)) => result,
                Err(msg) => {
                    self.say(ctx, msg);
                    return;
                }
            }
        };
        if !shared {
            part.link = Some(uuid::Uuid::new_v4());
        }
        self.set_tool(Tool::Select);
        self.show_part_properties(ctx);
        self.close_constraint_sheet();
        self.kits.editor = Some(Editor {
            selection: self.selected.clone(),
            shared,
            part,
            preview: None,
            error: None,
        });
    }

    pub(super) fn make_part_unique(&mut self, ctx: &egui::Context) {
        let Some(id) = self.selected_part_id() else {
            return;
        };
        if !self.selected_part_edit_allowed(ctx) {
            return;
        }
        let Some(mut part) = self.doc.model.part(id).cloned() else {
            return;
        };
        part.link = None;
        part.expose = [true; 3];
        match self.doc.model.adjust_part(id, &part, false) {
            Ok(next) => {
                self.commit_kit(ctx, next, tr!("kit.unique"), id);
            }
            Err(msg) => self.say(ctx, msg),
        }
    }

    // Capture of arbitrary geometry is non-destructive: wrap the selected
    // objects in place, keeping their IDs, colors and relationships intact.
    fn template_candidate(&self, e: &Editor) -> Result<(Model, u64), &'static str> {
        let id = *e.selection.first().ok_or(tr!("kit.invalid"))?;
        let model = &self.doc.model;
        if e.selection.len() == 1 && model.part(id).is_some() {
            return model.adjust_part(id, &e.part, e.shared).map(|m| (m, id));
        }
        model.bind_part(&e.selection, &e.part)
    }

    fn template_editor(&mut self, ui: &mut egui::Ui, mut editor: Editor) {
        let ctx = ui.ctx().clone();
        let shared = editor.shared;
        let label = if shared {
            tr!("kit.edit")
        } else {
            tr!("kit.save")
        };
        ui.text_strong(label);
        let p = &mut editor.part;
        let previous = p.clone();
        if shared {
            let total = self
                .doc
                .model
                .objects
                .values()
                .filter(|o| o.parametric.as_ref().is_some_and(|x| x.link == p.link))
                .count();
            ui.text_weak(tr!("kit.impact", total = total));
        }
        ui.add(
            egui::TextEdit::singleline(&mut p.name)
                .hint_text(tr!("common.name"))
                .desired_width(f32::INFINITY),
        );
        ui.text_weak(tr!("kit.expose"));
        let keys = parameter_labels(p.kind);
        ui.horizontal_wrapped(|ui| {
            for (i, key) in keys.into_iter().enumerate() {
                if let Some(label) = key {
                    ui.checkbox(&mut p.expose[i], label);
                }
            }
        });
        controls(ui, p, None, self.doc.display.units);
        self.component_materials(ui, p);
        if p.kind == Kind::Custom || (p.kind.front() && !p.knob) {
            ui.text_small(if p.kind == Kind::Custom {
                tr!("kit.stretch")
            } else {
                tr!("kit.pull")
            });
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut p.formula)
                        .desired_width(96.)
                        .char_limit(80),
                );
                if let Ok(v) = p.formula_value() {
                    ui.text_label(format!(
                        "= {}",
                        self.doc.display.units.format_length(v / 1000.)
                    ));
                }
            });
        }
        if previous != *p {
            match self.template_candidate(&editor) {
                Ok((preview, _)) => {
                    editor.error = None;
                    editor.preview = Some(preview)
                }
                Err(msg) => {
                    editor.error = Some(msg);
                    editor.preview = None
                }
            }
            ctx.request_repaint();
        }
        if let Some(msg) = editor.error {
            ui.text_colored_label(ui.visuals().error_fg_color, msg);
        }
        let mut save = false;
        let mut cancel = false;
        ui.horizontal(|ui| {
            save = primary_button(ui, tr!("common.save"), editor.error.is_none()).clicked();
            cancel = ui.button(tr!("common.cancel")).clicked();
        });
        if save {
            match self.template_candidate(&editor) {
                Ok((after, id)) => {
                    if self.commit_kit(&ctx, after, label, id) {
                        let template = editor.part.portable_template();
                        self.kits.templates.retain(|p| p.link != template.link);
                        self.kits.templates.insert(0, Arc::new(template));
                        self.component_filter.clear();
                        self.say(&ctx, tr!("kit.mine"));
                    }
                    return;
                }
                Err(msg) => editor.error = Some(msg),
            }
        }
        if !cancel {
            self.kits.editor = Some(editor)
        }
    }

    fn component_materials(&mut self, ui: &mut egui::Ui, part: &mut Part) {
        use super::searchable_selector::{Choice, SearchableSelector};
        let labels: &[&str] = match part.kind {
            Kind::Cabinet => &[tr!("app.stock_material"), tr!("kit.back")],
            Kind::Drawer => &[
                tr!("kit.front_material"),
                tr!("kit.box_material"),
                tr!("kit.bottom"),
            ],
            Kind::Door => &[tr!("kit.front_material")],
            Kind::Shelf => &[tr!("app.stock_material")],
            _ => return,
        };
        let catalog = &self.general_settings.stock;
        let mut materials = self.doc.model.stock_materials.clone();
        materials.extend(catalog.wood_definitions());
        for (id, stock) in part
            .wood
            .iter()
            .flatten()
            .cloned()
            .chain(Part::panel_stock())
        {
            if !materials.values().any(|v| v == &stock) {
                materials.entry(id).or_insert(stock);
            }
        }
        let mut options: Vec<_> = materials
            .iter()
            .map(|(&id, stock)| {
                Choice::new(
                    Some(id),
                    selection_toolbar::material_label(stock, self.doc.display.units),
                )
                .with_wood_swatch(catalog.wood_color(Some(id), stock))
            })
            .collect();
        options.sort_by(|a, b| a.label.cmp(&b.label));
        for (role, &label) in labels.iter().enumerate() {
            let current = &mut part.wood[role];
            let mut id = current.as_ref().map(|(id, _)| *id);
            let selected = if let Some((id, stock)) = current.as_ref() {
                let stock = materials.get(id).unwrap_or(stock);
                egui::Atoms::new((
                    stock_settings::wood_swatch(catalog.wood_color(Some(*id), stock)),
                    stock.name.clone(),
                ))
            } else {
                egui::Atoms::new(tr!("app.unassigned"))
            };
            let key = ["kit/wood/main", "kit/wood/box", "kit/wood/bottom"][role];
            let response = inspector_field(ui, key, label, |ui| {
                SearchableSelector {
                    id_salt: egui::IdSalt::new(key),
                    scroll_key: key,
                    selected,
                    width: ui.available_width(),
                    popup_width: 300.,
                    hint: tr!("stock_settings.search_name_or_size"),
                    empty_text: tr!("stock_settings.no_stock_materials_match_your_search"),
                }
                .show(
                    ui,
                    &mut id,
                    &mut self.stock_material_filter,
                    options.clone(),
                )
                .response
            });
            if response.changed()
                && let Some(id) = id
                && let Some(stock) = materials.get(&id)
            {
                *current = Some((id, stock.clone()));
            }
            if let Some((id, stock)) = current.as_ref() {
                response.on_hover_text(selection_toolbar::material_label(
                    materials.get(id).unwrap_or(stock),
                    self.doc.display.units,
                ));
            }
        }
    }

    pub(super) fn component_properties(&mut self, ui: &mut egui::Ui) -> bool {
        // Keep the selection for cancellation, but don't run the previous
        // assembly's solid measurements or edit its fields during a placement.
        if self.placing_component() {
            if let Some(placement) = &self.kits.placement {
                ui.text_strong(placement.part.name.as_str());
                if let Some(msg) = placement.error {
                    ui.text_colored_label(ui.visuals().error_fg_color, msg);
                } else {
                    ui.text_weak(tr!("kit.place"));
                }
            } else {
                ui.text_weak(tr!("sidebar.click_to_place_the_component_escape_to_cancel"));
            }
            if ui.button(tr!("common.cancel")).clicked() {
                self.cancel_component_placement();
            }
            return true;
        }
        if !self.can_save_template() {
            return false;
        }
        if let Some(e) = self.kits.editor.take()
            && e.selection == self.selected
        {
            self.template_editor(ui, e);
            return true;
        }
        let ctx = ui.ctx().clone();
        let editable = self.selected_part_edit_allowed(&ctx);
        let selected = self
            .selected_part_id()
            .and_then(|id| Some((id, self.doc.model.part(id)?.clone())));
        if let Some((id, p)) = selected {
            ui.horizontal_wrapped(|ui| {
                ui.text_strong(tr!("kit.instance"));
                let native = self.doc.model.constraints.values().any(
                    |c| matches!(c,benchup_core::Constraint::Component{owner,..} if *owner==id),
                );
                if native || p.kind == Kind::Knob {
                    if self.has_constraint(id) && ui.link(tr!("pv.constraints")).clicked() {
                        self.open_relationships(id, &ctx);
                    }
                } else if editable && ui.link(tr!("kit.add_constraints")).clicked() {
                    match self.doc.model.add_component_constraints(id) {
                        Ok(next) => {
                            if self.commit_kit(&ctx, next, tr!("pv.assign"), id) {
                                self.open_relationships(id, &ctx);
                            }
                        }
                        Err(msg) => self.say(&ctx, msg),
                    }
                }
            });
            let mut draft = self
                .kits
                .live
                .as_ref()
                .and_then(|(_, m)| m.part(id))
                .unwrap_or(&p)
                .clone();
            let original = draft.clone();
            ui.add_enabled_ui(editable, |ui| {
                if let Some(edge) = controls(
                    ui,
                    &mut draft,
                    Some((&self.doc.model, id)),
                    self.doc.display.units,
                ) {
                    self.open_relationships(edge, &ctx);
                }
                if draft.link.is_none() {
                    self.component_materials(ui, &mut draft);
                }
            });
            if draft != original {
                // During a drag keep the document untouched. The displayed
                // candidate is committed once on release, so one undo suffices.
                match self.doc.model.adjust_part(id, &draft, false) {
                    Ok(model) => self.kits.live = Some((id, model)),
                    Err(msg) => self.say(&ctx, msg),
                }
            }
            if !ui.input(|i| i.pointer.primary_down())
                && let Some((target, model)) = self.kits.live.take()
                && target == id
                && editable
                && model != self.doc.model
            {
                self.commit_kit(&ctx, model, tr!("kit.adjust"), id);
            }
            if p.link.is_some() {
                if ui
                    .add_enabled(editable, egui::Button::new(tr!("kit.edit")))
                    .clicked()
                {
                    self.edit_template(&ctx, true);
                }
                if ui
                    .add_enabled(editable, egui::Button::new(tr!("kit.unique")))
                    .clicked()
                {
                    self.make_part_unique(&ctx);
                }
            }
            if ui
                .add_enabled(editable, egui::Button::new(tr!("kit.save")))
                .clicked()
            {
                self.edit_template(&ctx, false);
            }
            return true;
        }
        if ui
            .add_enabled(editable, egui::Button::new(tr!("kit.save")))
            .clicked()
        {
            self.edit_template(&ctx, false);
        }
        ui.add_space(6.);
        false
    }
}

fn parameter_labels(kind: Kind) -> [Option<&'static str>; 3] {
    [
        (!kind.hardware() && kind != Kind::Cabinet).then(|| tr!("kit.gap")),
        (!kind.hardware() && kind != Kind::Door).then(|| {
            if kind == Kind::Cabinet {
                tr!("kit.bays")
            } else {
                tr!("kit.repeat")
            }
        }),
        (!kind.hardware() && kind != Kind::Door).then(|| tr!("router.depth")),
    ]
}

fn controls(
    ui: &mut egui::Ui,
    p: &mut Part,
    instance: Option<(&Model, u64)>,
    units: benchup_core::UnitSettings,
) -> Option<u64> {
    let editing = instance.is_none();
    let mut open = None;
    let mut field =
        |ui: &mut egui::Ui, parameter: Parameter, value: &mut f64, min: f64, max: f64| {
            let binding = instance.and_then(|(model, id)| {
                model.constraints.iter().find_map(|(&edge, rule)| {
                    if let benchup_core::Constraint::Component {
                        owner,
                        parameter: key,
                        variable: Some(name),
                    } = rule
                        && *owner == id
                        && *key == parameter
                    {
                        Some((edge, name))
                    } else {
                        None
                    }
                })
            });
            inspector_field(ui, format!("kit/{parameter:?}"), parameter.label(), |ui| {
                if let Some((edge, name)) = binding {
                    let link = ui
                        .link(format!(
                            "ƒx {name} · {}",
                            units.format_length(*value / 1000.)
                        ))
                        .on_hover_text(tr!("pv.shared_hint"));
                    if link.clicked() {
                        open = Some(edge);
                    }
                    return link;
                }
                ui.add(
                    precision::mm_drag(value, units)
                        .range(min..=max)
                        .clamp_existing_to_range(false)
                        .speed(1.),
                )
            });
        };
    if !editing && p.kind != Kind::Knob {
        field(
            ui,
            Parameter::Width,
            &mut p.width,
            if p.kind == Kind::Custom { 1. } else { 60. },
            20000.,
        );
        if !p.kind.hardware() {
            field(ui, Parameter::Height, &mut p.height, 1., 20000.);
        }
    }
    let keys = parameter_labels(p.kind);
    let visible = |i: usize| keys[i].filter(|_| editing || p.expose[i]);
    if visible(2).is_some() {
        field(ui, Parameter::Depth, &mut p.depth, 1., 20000.);
    }
    if visible(0).is_some() {
        field(ui, Parameter::Gap, &mut p.gap, 0., 50.);
    }
    if let Some(label) = visible(1) {
        inspector_field(ui, "kit_count", label, |ui| {
            ui.add(egui::DragValue::new(&mut p.count).range(1..=6))
        });
    }
    if p.kind == Kind::Drawer && !editing {
        inspector_field(ui, "kit_open", tr!("kit.open"), |ui| {
            ui.add(egui::Slider::new(&mut p.open, 0..=100).suffix("%"))
        });
    }
    if p.link.is_none() || editing {
        if matches!(p.kind, Kind::Drawer | Kind::Custom) {
            ui.checkbox(&mut p.large_bottom, tr!("kit.large"));
        }
        if p.kind.front() {
            ui.checkbox(&mut p.knob, tr!("kit.knob"));
        }
    }
    open
}
