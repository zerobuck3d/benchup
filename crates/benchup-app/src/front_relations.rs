//! Adapter between the shared Parametric card and the component recipe.
//! Only the selected front's three edges are projected. The solid preview
//! follows the same GPU path and transaction boundary as the inspector.
use super::*;
use benchup_core::{
    InstanceTransform,
    component_recipes::{Front, Opening},
};
use relationship_popover::{Action, Draft, Panel, Relationships, Row};

pub(super) struct View {
    pub id: u64,
    row: usize,
    revision: u64,
    card: Relationships,
    draft: Option<Draft>,
    pub preview: Option<Model>,
    error: Option<&'static str>,
}
impl View {
    fn new(id: u64, row: usize, revision: u64) -> Self {
        Self {
            id,
            row,
            revision,
            card: Default::default(),
            draft: None,
            preview: None,
            error: None,
        }
    }
    pub(super) fn hint(&self) -> &'static str {
        if self.draft.is_some() {
            tr!("kit.preview_hint")
        } else {
            tr!("kit.relations_hint")
        }
    }
    fn back(&mut self) {
        self.draft = None;
        self.preview = None;
        self.error = None;
        self.card = Default::default();
    }
    fn update(&mut self, m: &Model, all: bool) {
        let d = self.draft.as_ref().unwrap();
        let mut part = m.part(self.id).unwrap().clone();
        let result =
            precision::length(&d.text, benchup_core::LengthUnit::Millimeters).and_then(|v| {
                let mm = v * 1000.;
                for side in 0..3 {
                    if all || side == d.index {
                        part.reveals[self.row][side] = (mm != part.gap).then_some(mm);
                    }
                }
                m.adjust_part(self.id, &part, false)
            });
        (self.preview, self.error) = match result {
            Ok(m) => (Some(m), None),
            Err(e) => (None, Some(e)),
        };
    }
}
fn plane(frame: InstanceTransform, f: Front) -> Opening {
    Opening {
        frame: frame.translated(frame.linear() * DVec3::new(f.gaps[0], f.y, f.bottom) / 1000.),
        width: f.width,
        height: f.height,
        depth: 18.,
    }
}
fn mm(v: f64) -> String {
    format!("{v:.5}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}
impl BenchUpApp {
    pub(super) fn open_front_at(&mut self, ctx: &egui::Context, id: u64, pos: Pos2) {
        self.kits.relations = None;
        let Some(part) = self
            .doc
            .model
            .part(id)
            .filter(|p| p.kind.front() && p.expose[0])
        else {
            return;
        };
        let frame = self.doc.model.objects[&id].transform.unwrap_or_default();
        let ray = self
            .doc
            .camera
            .ray(dv(pos - self.viewport.min), dv(self.viewport.size()));
        if let Some(row) = (0..usize::from(part.count)).find(|&i| {
            part.front(i)
                .is_some_and(|f| plane(frame, f).hit(ray).is_some())
        }) {
            let revision = self.document_revision(ctx);
            self.kits.relations = Some(View::new(id, row, revision));
            ctx.request_repaint();
        }
    }
    pub(super) fn back_from_front(&mut self, ctx: &egui::Context) {
        if let Some(v) = self.kits.relations.as_mut()
            && v.draft.is_some()
        {
            v.back()
        } else {
            self.kits.relations = None;
        }
        ctx.request_repaint();
    }
    pub(super) fn sync_front_relations(&mut self, ctx: &egui::Context) {
        let Some(v) = self.kits.relations.as_ref() else {
            return;
        };
        let (id, revision) = (v.id, v.revision);
        if self.selected_part_id() != Some(id)
            || self.main_section != MainSection::Design
            || self.tool != Tool::Select
            || self.kits.editor.is_some()
            || self.kits.live.is_some()
            || self.paste_preview.is_some()
            || !self.selected_part_edit_allowed(ctx)
            || self.document_revision(ctx) != revision
        {
            self.kits.relations = None;
            ctx.request_repaint();
        }
    }
    pub(super) fn front_relations(&mut self, ui: &egui::Ui, rect: Rect, area: Rect) -> bool {
        let ctx = ui.ctx();
        let Some(id) = self.selected_part_id() else {
            return false;
        };
        if self.kits.editor.is_some()
            || self.kits.live.is_some()
            || !self.selected_part_edit_allowed(ctx)
            || self.viewport_menu_open(ctx)
        {
            return false;
        }
        let Some(part) = self
            .doc
            .model
            .part(id)
            .filter(|p| p.kind.front() && p.expose[0])
        else {
            return false;
        };
        let frame = self.doc.model.objects[&id].transform.unwrap_or_default();
        let row = self.kits.relations.as_ref().map_or(0, |v| v.row);
        let shown = self
            .kits
            .relations
            .as_ref()
            .and_then(|v| v.preview.as_ref())
            .and_then(|m| m.part(id))
            .unwrap_or(part);
        let Some(f) = shown.front(row) else {
            return false;
        };
        let project = |p| {
            self.doc
                .camera
                .project(p, dv(rect.size()))
                .map(|q| rect.min + pv(q))
        };
        let [Some(bl), Some(br), Some(tr), Some(tl)] = plane(frame, f).corners().map(project)
        else {
            return false;
        };
        let center = bl.lerp(tr, 0.5);
        let fx = tl.lerp(tr, 0.67) - egui::vec2(0., 28.);
        if area.contains(fx) && relationship_popover::badge(ui, fx, id) {
            let rev = self.document_revision(ctx);
            self.kits.relations = Some(View::new(id, row, rev));
            ctx.request_repaint();
            return true;
        }
        let Some(mut view) = self.kits.relations.take() else {
            return false;
        };
        let left = center.x >= area.center().x;
        let title = if row == 0 {
            tr!("kit.upper_front").to_owned()
        } else {
            format!("{} {}", tr!("kit.face"), row + 1)
        };
        let labels = [
            tr!("kit.left_gap"),
            tr!("kit.right_gap"),
            tr!("kit.top_gap"),
        ];
        let previous = if row > 1 {
            format!("{} {}", tr!("kit.face"), row)
        } else {
            tr!("kit.upper_front").to_owned()
        };
        let refs = [
            tr!("kit.left_side"),
            tr!("kit.right_side"),
            if row == 0 {
                tr!("kit.upper_panel")
            } else {
                previous.as_str()
            },
        ];
        let rows: [Row; 3] = std::array::from_fn(|i| Row {
            title: labels[i],
            other: refs[i],
            value: format!("{} mm", mm(f.gaps[i])),
        });
        let hint = format!(
            "{} · {} × {} mm",
            tr!("kit.face"),
            mm(f.width),
            mm(f.height)
        );
        let old = self.kits.all_reveals;
        let before = view.draft.as_ref().map(|d| d.text.clone());
        let edges = [(tl, bl), (tr, br), (tl, tr)];
        let hit = view.card.connectors(
            ui,
            area,
            left,
            edges,
            &rows,
            view.draft.as_ref().map(|d| d.index),
            old,
        );
        let panel = Panel {
            name: &title,
            subtitle: &part.name,
            rows: &rows,
            unit: "mm",
            scope_label: tr!("kit.scope"),
            choices: [tr!("kit.one_gap"), tr!("kit.all_gaps")],
            scope: &mut self.kits.all_reveals,
            error: view.error,
            hint: &hint,
        };
        let action = view
            .card
            .show(ui, area, left, id, panel, view.draft.as_mut())
            .or(hit);
        if old != self.kits.all_reveals || view.draft.as_ref().map(|d| &d.text) != before.as_ref() {
            view.update(&self.doc.model, self.kits.all_reveals);
            ctx.request_repaint();
        }
        if let Some(action) = action {
            ctx.request_repaint();
            match action {
                Action::Close => return true,
                Action::Back => view.back(),
                Action::Edit(index) => {
                    view.card.hover = None;
                    view.card.connector_hover = None;
                    view.draft = Some(Draft {
                        index,
                        text: mm(f.gaps[index]),
                    });
                    if self.kits.all_reveals && f.gaps.iter().any(|n| *n != f.gaps[index]) {
                        view.update(&self.doc.model, true);
                    }
                }
                Action::Apply => {
                    if let Some(model) = view.preview.take()
                        && model != self.doc.model
                    {
                        self.commit_kit(ctx, model, tr!("kit.adjust"), id);
                        view.revision = self.document_revision(ctx);
                    }
                    view.back();
                }
            }
        }
        self.kits.relations = Some(view);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use benchup_core::component_recipes::{Kind, Part};
    #[test]
    fn front_relations_preview_is_local_and_cancelable() {
        let mut part = Part::new(Kind::Drawer);
        part.width = 360.;
        part.large_bottom = true;
        let m = part.build(Default::default()).unwrap();
        let id = *m.root_entities().first().unwrap();
        let mut view = View::new(id, 0, 1);
        view.draft = Some(Draft {
            index: 1,
            text: "8".into(),
        });
        view.update(&m, false);
        let preview = view.preview.as_ref().unwrap();
        let changed = preview.part(id).unwrap();
        let front = changed.front(0).unwrap();
        assert_eq!([front.width, front.height], [349., 197.]);
        assert_ne!(preview.vertices, m.vertices);
        assert_eq!(changed.front(1), part.front(1));
        assert_eq!(m.part(id), Some(&part));
        view.update(&m, true);
        assert_eq!(
            view.preview
                .as_ref()
                .unwrap()
                .part(id)
                .unwrap()
                .front(0)
                .unwrap()
                .gaps,
            [8.; 3]
        );
        view.draft.as_mut().unwrap().text = "99".into();
        view.update(&m, false);
        assert!(view.error.is_some() && view.preview.is_none());
        view.back();
        assert!(view.error.is_none() && view.draft.is_none());
    }
}
