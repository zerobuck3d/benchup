//! Scope and commit controls shared by new and saved joints.
use super::*;

impl BenchUpApp {
    fn joint_pair_ready(&mut self, ctx: &egui::Context) -> bool {
        let Some(pair) = self.joinery_edit_members() else {
            return false;
        };
        if !self.fastener_pair_eligible(ctx, pair) {
            return false;
        }
        // Eligibility concerns the boards. Keep Revert available if a later
        // change to the cut itself is invalid.
        let revision = self.document_revision(ctx);
        let settings = self.draft_settings().clone();
        self.joinery_dialog
            .orientations
            .supported(&self.doc.model, revision, pair, &settings);
        self.joinery_dialog.orientations.entries[&pair]
            .stock
            .is_some()
    }

    pub(super) fn update_joint_scope(&mut self, ctx: &egui::Context) {
        let mut peers = if !self.joint_pair_ready(ctx) {
            Vec::new()
        } else if let Some(edit) = &self.joinery_dialog.saved_edit {
            self.matching_joints(ctx, edit.id, &edit.original.clone())
                .into_iter()
                .map(Peer::Edit)
                .collect()
        } else {
            self.matching_contacts(
                ctx,
                self.joinery_edit_members().unwrap(),
                self.joinery.settings.depth_axis,
            )
        };
        peers.retain(|peer| peer.editable(self, ctx));
        self.joinery_dialog.peer_count = peers.len();
        if !self.joinery.apply_matching {
            peers.clear();
        }
        self.joinery_dialog.matching = peers;
    }

    fn joint_draft_dirty(&self) -> bool {
        if let Some(edit) = &self.joinery_dialog.saved_edit {
            return edit.members != edit.original.members
                || !matches!(&edit.original.operation, ConnectionOperation::Joinery(s) if *s == edit.settings);
        }
        self.joinery_dialog
            .initial_creation
            .as_ref()
            .is_some_and(|(settings, reverse)| {
                *settings != self.joinery.settings || *reverse != self.joinery.reverse
            })
    }

    pub(super) fn revert_joint_draft(&mut self, ctx: &egui::Context) {
        self.joinery_dialog.preview = None;
        if let Some(edit) = &self.joinery_dialog.saved_edit {
            self.joinery_dialog.saved_edit = SavedEdit::from_connection(edit.id, &edit.original);
        } else if let Some(initial) = &self.joinery_dialog.initial_creation {
            (self.joinery.settings, self.joinery.reverse) = initial.clone();
            self.update_joint_scope(ctx);
            self.refresh_joint_preview();
        }
        let revision = self.document_revision(ctx);
        self.inspect_joint(revision);
        ctx.request_repaint();
    }

    fn joint_heading(&mut self, ui: &mut egui::Ui) {
        let Some(members) = self.joinery_edit_members() else {
            return;
        };
        let Some(id) = self.saved_joint_for_pair(members) else {
            return;
        };
        let ConnectionOperation::Joinery(settings) = &self.doc.model.connections[&id].operation
        else {
            return;
        };
        let kind = palette::short_label(settings.kind, false);
        let location = self
            .joint_locations(ui.ctx())
            .labels
            .get(&id)
            .copied()
            .map(contacts::location_label)
            .unwrap_or_else(|| format!("#{id}"));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 18.;
            egui::Frame::new()
                .fill(palette::quiet_fill(ui))
                .corner_radius(9)
                .inner_margin(egui::Margin::symmetric(8, 1))
                .show(ui, |ui| {
                    ui.label(RichText::new(kind).size(11.).color(palette::muted(ui)));
                });
            ui.label(RichText::new(location).size(13.).color(palette::muted(ui)));
        });
        ui.add_space(2.);
        ui.separator();
    }

    pub(in crate::app) fn wood_joinery_panel(&mut self, ui: &mut egui::Ui, fill_pane: bool) {
        let ready = self.joint_pair_ready(ui.ctx());
        self.joint_heading(ui);
        let height = ui.available_height();
        let compact = height < 270.;
        if fill_pane
            && self.joinery_edit_members().is_some()
            && height >= 145.
            && ui.available_width() >= 180.
        {
            let footer = if !ready {
                0.
            } else if compact {
                130.
            } else {
                194.
            };
            let key = "joinery_stage/editor/fields";
            let scroll = sidebar::restored_scroll_area(
                ui,
                key,
                egui::ScrollArea::vertical()
                    .id_salt(key)
                    .auto_shrink([false, false])
                    .min_scrolled_height(0.)
                    .max_height(height - footer),
            )
            .show(ui, |ui| self.wood_joinery_contents(ui));
            sidebar::remember_scroll(ui.ctx(), key, scroll.state.clamped_offset());
        } else {
            self.wood_joinery_contents(ui);
        }
        if ready
            && self.joint_pair_ready(ui.ctx())
            && (self.joinery_dialog.saved_edit.is_some()
                || self.joinery_dialog.initial_creation.is_some())
        {
            ui.scope(|ui| {
                if compact {
                    ui.spacing_mut().item_spacing.y = 2.;
                }
                self.joint_actions(ui, compact);
            });
        }
    }

    fn joint_actions(&mut self, ui: &mut egui::Ui, compact: bool) {
        let ctx = ui.ctx().clone();
        let peers = self.joinery_dialog.peer_count;
        let all = peers > 0 && self.joinery.apply_matching;
        let members = self.joinery_edit_members().unwrap();
        let names = members
            .map(|id| stage_board_name(&self.doc.model, id))
            .join(" → ");
        let title = tr!("joinery.apply_matching", count = peers + 1);
        let hint = if peers == 0 {
            tr!("joinery.no_identical")
        } else if self.joinery_dialog.saved_edit.is_some() {
            tr!("joinery.identical_saved")
        } else {
            tr!("joinery.identical_contacts")
        };
        ui.separator();
        palette::group_heading(ui, tr!("joinery.apply_to"), None);
        let choose_all = ui
            .add_enabled_ui(peers > 0, |ui| scope_card(ui, all, &title, hint, compact))
            .inner;
        let choose_one = scope_card(ui, !all, tr!("joinery.only_this"), &names, compact);
        if (choose_all && !all) || (choose_one && all) {
            self.joinery.apply_matching = choose_all;
            self.update_joint_scope(&ctx);
            if self.joinery_dialog.preview.is_some() {
                self.refresh_joint_preview();
                let revision = self.document_revision(&ctx);
                self.inspect_joint(revision);
            }
            ctx.request_repaint();
        }
        ui.separator();
        let valid = self
            .joinery_dialog
            .preview
            .as_ref()
            .is_some_and(|p| p.result.is_ok())
            && self.active_defect(members).is_none();
        let dirty = self.joint_draft_dirty();
        let colors = ControlPalette::for_ui(ui);
        let size = egui::vec2(
            ((ui.available_width() - ui.spacing().item_spacing.x) * 0.5).max(1.),
            32.,
        );
        ui.horizontal_wrapped(|ui| {
            ui.visuals_mut().disabled_alpha = 0.42;
            ui.spacing_mut().button_padding.x = 4.;
            let apply = crate::icons::labeled_button(
                "apply",
                RichText::new(tr!("common.apply"))
                    .color(colors.surface)
                    .strong(),
                colors.surface,
            )
            .min_size(size)
            .fill(colors.ink)
            .stroke(Stroke::NONE);
            if ui.add_enabled(valid, apply).clicked() {
                self.apply_joint_preview(&ctx);
            }
            let revert = crate::icons::labeled_button("undo", tr!("joinery.revert"), colors.ink)
                .min_size(size);
            if ui.add_enabled(dirty, revert).clicked() {
                self.revert_joint_draft(&ctx);
            }
        });
    }
}

fn scope_card(ui: &mut egui::Ui, checked: bool, title: &str, detail: &str, compact: bool) -> bool {
    let size = egui::vec2(ui.available_width(), if compact { 26. } else { 44. });
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), checked, title)
    });
    let colors = ControlPalette::for_ui(ui);
    let (fill, border) = colors.choice(response.widget_state(), false);
    let stroke = if checked || response.has_focus() {
        Stroke::new(1.3, colors.ink)
    } else {
        border
    };
    let p = ui.painter();
    p.rect(rect.shrink(0.5), 8, fill, stroke, egui::StrokeKind::Inside);
    let center = rect.left_center() + egui::vec2(16., 0.);
    p.circle_stroke(center, 6., stroke);
    if checked {
        p.circle_filled(center, 3.5, colors.ink);
    }
    let mut truncated = compact;
    for (text, y, size, color) in [
        (title, if compact { 0. } else { -8. }, 13., colors.ink),
        (detail, 8., 11., colors.muted),
    ] {
        if compact && y > 0. {
            break;
        }
        let mut job = egui::text::LayoutJob::simple(
            text.to_owned(),
            palette::label_font(size),
            color,
            (rect.width() - 38.).max(1.),
        );
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let galley = p.layout_job(job);
        truncated |= galley.elided;
        p.galley(
            egui::pos2(rect.left() + 29., center.y + y - galley.size().y * 0.5),
            galley,
            color,
        );
    }
    let clicked = response.clicked();
    if truncated {
        response.on_hover_text(format!("{title}\n{detail}"));
    }
    clicked
}
