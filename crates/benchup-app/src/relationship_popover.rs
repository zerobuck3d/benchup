//! Shared relationship popover extracted from Parametric's constraint_relationships.
//! The presentation handles navigation and pointer interaction. Callers supply
//! the two endpoints, dimensional rows and their own solver/transaction.
pub(super) use super::relationship_card::Relationships;
use super::relationship_card::{Card, CardAction, link_blue, marker};
pub(super) struct Row<'a> {
    pub title: &'a str,
    pub other: &'a str,
    pub value: String,
}
use super::*;
use benchup_core::tr;
pub(super) enum Action {
    Close,
    Back,
    Edit(usize),
    Apply,
}
pub(super) struct Draft {
    pub index: usize,
    pub text: String,
}
pub(super) struct Panel<'a> {
    pub name: &'a str,
    pub subtitle: &'a str,
    pub rows: &'a [Row<'a>],
    pub unit: &'a str,
    pub scope_label: &'a str,
    pub choices: [&'a str; 2],
    pub scope: &'a mut bool,
    pub error: Option<&'a str>,
    pub hint: &'a str,
}
impl Relationships {
    fn editor(
        &mut self,
        ui: &mut egui::Ui,
        d: &mut Draft,
        panel: &mut Panel,
        mut c: Card,
    ) -> Option<Action> {
        c.origin = ui.next_widget_position();
        let p = ui.painter().clone();
        let row = &panel.rows[d.index];
        let mut action = None;
        if c.close(ui) {
            action = Some(Action::Close);
        }
        let back = ui
            .interact(
                c.rect(12., 9., 250., 43.),
                ui.scope_id().with("back"),
                Sense::click(),
            )
            .accessible_name(tr!("rel.relationships"))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if back.clicked() {
            action = Some(Action::Back);
        }
        p.line(
            vec![c.at(30., 25.), c.at(25., 30.), c.at(30., 35.)],
            Stroke::new(1.6, c.blue),
        );
        c.text(&p, 42., 30., tr!("rel.relationships"), 15., c.blue);
        c.number(&p, 35., 80., d.index, 13.);
        p.text(
            c.at(61., 80.),
            Align2::LEFT_CENTER,
            tr!("rel.edit"),
            semibold(c.size(23.)),
            c.ink,
        );
        for i in 0..7 {
            let y = 142. + 7. * i as f32;
            p.line_segment(
                [c.at(34., y), c.at(34., y + 3.)],
                Stroke::new(1.5, c.secondary.gamma_multiply(0.65)),
            );
        }

        c.part(
            ui,
            133.,
            panel.name,
            row.title,
            tr!("rel.constrained"),
            false,
        );
        c.part(ui, 197., row.other, panel.subtitle, tr!("rel.anchor"), true);
        c.line(&p, 235.);
        c.text(&p, 22., 264., panel.scope_label, 14., c.secondary);
        let options = panel.choices;
        let r = c.dropdown(ui, 279., options[*panel.scope as usize], "scope", None);
        crate::menu::popup(&r).width(r.rect.width()).show(|ui| {
            for (i, label) in options.iter().enumerate() {
                if ui.selectable_value(panel.scope, i == 1, *label).clicked() {
                    ui.close();
                }
            }
        });

        let label = tr!("rel.distance");
        let field = c.rect(22., 369., 370., 45.);
        p.rect_filled(field, 7, c.field);
        let input = c.rect(37., 369., 294., 45.);
        let r = ui
            .place(
                input,
                egui::TextEdit::singleline(&mut d.text)
                    .font(medium(c.size(18.)))
                    .text_color(c.ink)
                    .align(Align2::LEFT_CENTER)
                    .frame(egui::Frame::NONE)
                    .margin(0)
                    .min_size(input.size())
                    .desired_width(input.width()),
            )
            .accessible_name(format!("{label} ({})", panel.unit));

        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if ui
            .interact(
                c.rect(331., 369., 61., 45.),
                ui.scope_id().with("unit"),
                Sense::click(),
            )
            .clicked()
        {
            r.request_focus();
        }
        p.rect_stroke(
            field,
            7,
            if r.has_focus() {
                Stroke::new(1.7, c.blue)
            } else {
                Stroke::new(1.1, c.stroke.lerp_to_gamma(c.ink, 0.18))
            },
            egui::StrokeKind::Inside,
        );
        c.right(&p, 375., 391., panel.unit, 15., c.secondary);

        c.text(&p, 22., 352., label, 14., c.secondary);
        if panel.error.is_none() {
            c.right(
                &p,
                392.,
                352.,
                &format!("{}   {}", tr!("rel.preview"), row.value),
                14.,
                c.blue,
            );
        }
        let g = p.layout(
            panel.error.unwrap_or(panel.hint).into(),
            FontId::proportional(c.size(14.)),
            if panel.error.is_some() {
                c.danger
            } else {
                c.secondary
            },
            370. * c.scale,
        );
        let y = 443. + g.size().y / c.scale;
        p.galley(c.at(22., 426.), g, c.secondary);
        c.line(&p, y);
        let cancel = tr!("common.cancel");
        let apply = tr!("common.apply");
        let w = |t: &str| {
            (p.layout_no_wrap(t.into(), medium(c.size(15.)), c.ink)
                .size()
                .x
                / c.scale
                + 26.)
                .max(90.)
        };
        let x = 392. - w(cancel);
        if c.button(
            ui,
            c.rect(x, y + 16., w(cancel), 40.),
            cancel,
            c.row,
            c.ink,
            true,
        )
        .clicked()
        {
            action = Some(Action::Back)
        }
        if (c
            .button(
                ui,
                c.rect(x - w(apply) - 10., y + 16., w(apply), 40.),
                apply,
                c.blue,
                c.paper,
                panel.error.is_none(),
            )
            .clicked()
            || enter)
            && panel.error.is_none()
        {
            action = Some(Action::Apply)
        }
        ui.allocate_space(egui::vec2(414., y + 74.) * c.scale);
        action
    }
    pub(super) fn show(
        &mut self,
        ui: &egui::Ui,
        area: Rect,
        left: bool,
        root: u64,
        mut panel: Panel,
        mut draft: Option<&mut Draft>,
    ) -> Option<Action> {
        let ctx = ui.ctx();
        let width = area.width().min((area.width() * 0.36).clamp(275., 414.));
        let card = Card::new(ui, width);
        let side_gap = ((area.width() - 1100.) * 0.22).clamp(0., 56.);
        let layer = selection_toolbar::layer_id();
        let x = if left {
            area.left() + side_gap
        } else {
            area.right() - width - side_gap
        };
        let estimated = if draft.is_some() {
            512.
        } else {
            210. + 78. * (panel.rows.len().min(6) as f32)
        };
        let y = area.top() + ((area.height() - estimated * card.scale) * 0.5).max(0.);
        let mut action = None;
        egui::Area::new(layer.id)
            .order(layer.order)
            .fixed_pos(egui::pos2(x, y))
            .constrain_to(area)
            .default_width(width)
            .movable(false)
            .fade_in(false)
            .show(ctx, |ui| {
                let height = area.height() - 3.;
                ui.spacing_mut().item_spacing.y = 18. * card.scale;
                egui::Frame::popup(ui.style())
                    .corner_radius((15. * card.scale) as u8)
                    .fill(card.paper)
                    .stroke(Stroke::new(1.2, card.border))
                    .inner_margin(0)
                    .show(ui, |ui| {
                        ui.set_width(width - 2.4);
                        let card = Card::new(ui, width - 2.4);
                        // Area remembers the shorter overview. Let the editor grow to
                        // the viewport before resorting to a scrollbar.
                        ui.set_max_height(height);
                        workshop_controls::controls(ui);
                        egui::ScrollArea::vertical()
                            .id_salt(("relationship_card", root, draft.is_some()))
                            .max_height(height)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.push_id((root, draft.as_ref().map(|d| d.index)), |ui| {
                                    if let Some(d) = draft.as_deref_mut() {
                                        action = self.editor(ui, d, &mut panel, card)
                                    } else {
                                        action = self
                                            .overview(
                                                ui,
                                                panel.name,
                                                panel.subtitle,
                                                panel.rows.len(),
                                                |i| {
                                                    let r = &panel.rows[i];
                                                    (
                                                        r.title.to_owned(),
                                                        r.other.to_owned(),
                                                        r.other.to_owned(),
                                                        Some(r.value.clone()),
                                                    )
                                                },
                                                |_, _, _| {},
                                                height,
                                                tr!("rel.reference_edge"),
                                                |_, _, _, _| {},
                                                card,
                                            )
                                            .map(|event| match event {
                                                CardAction::Close => Action::Close,
                                                CardAction::Edit(i) => Action::Edit(i),
                                            })
                                    }
                                });
                            });
                    });
            });
        action
    }
}

fn floating(
    ui: &egui::Ui,
    id: egui::Id,
    rect: Rect,
    label: &str,
    draw: impl FnOnce(&egui::Painter, Rect, bool),
) -> egui::Response {
    egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .default_size(rect.size())
        .movable(false)
        .fade_in(false)
        .show(ui.ctx(), |ui| {
            let (r, response) = ui.allocate_exact_size(rect.size(), Sense::click());
            draw(ui.painter(), r, response.hovered());
            response
                .accessible_name(label)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
        })
        .inner
}
pub(super) fn badge(ui: &egui::Ui, point: Pos2, id: u64) -> bool {
    let blue = link_blue(ui);
    floating(
        ui,
        ui.scope_id().with(("front_fx", id)),
        Rect::from_center_size(point, Vec2::splat(32.)),
        tr!("rel.relationships"),
        |p, r, hot| {
            p.rect_filled(r, 8, if hot { blue.gamma_multiply(0.85) } else { blue });
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                "fx",
                medium(17.),
                Palette::for_ui(ui).paper,
            );
        },
    )
    .on_hover_text(tr!("rel.relationships"))
    .clicked()
}
impl Relationships {
    pub(super) fn connectors(
        &mut self,
        ui: &egui::Ui,
        area: Rect,
        left: bool,
        edges: [(Pos2, Pos2); 3],
        rows: &[Row],
        editing: Option<usize>,
        all: bool,
    ) -> Option<Action> {
        let card = Card::new(ui, 414.);
        let blue = link_blue(ui);
        let colors = Palette::for_ui(ui);
        let dark = ui.visuals().dark_mode;
        let mut free = area.shrink(4.);
        let width = (area.width() * 0.36).clamp(275., 414.)
            + ((area.width() - 1100.) * 0.22).clamp(0., 56.)
            + 10.;
        if left {
            free.min.x += width
        } else {
            free.max.x -= width
        }
        let p = ui.painter().with_clip_rect(area);
        let active = editing.or(self.hover).or(self.connector_hover);
        let mut hover = None;
        let mut click = None;
        let mut used = Vec::new();
        for (index, (a, b)) in edges.into_iter().enumerate() {
            if editing.is_some() && !all && editing != Some(index) {
                continue;
            }
            let hot = active == Some(index);
            let dir = (b - a).normalized();
            let out = if index == 0 {
                egui::vec2(-dir.y, dir.x)
            } else {
                egui::vec2(dir.y, -dir.x)
            };
            let start = a.lerp(b, 0.46);
            if !area.contains(start) || a.distance(b) < 2. {
                continue;
            }
            p.line_segment([a, b], Stroke::new(if hot { 4.5 } else { 2.5 }, blue));
            let end = start + out * 14.;
            let title = &rows[index].value;
            let w = 76. + p.layout_no_wrap(title.clone(), medium(15.), blue).size().x;
            if free.width() < w || free.height() < 44. {
                continue;
            }
            let bounds = free.shrink2(egui::vec2(w * 0.5, 20.));
            let pos = bounds.clamp(start + out * 147.);
            let mut rect = Rect::from_center_size(pos, egui::vec2(w, 38.));
            for dy in [0., 44., -44., 88., -88.] {
                rect.set_center(bounds.clamp(pos + egui::vec2(0., dy)));
                if !used.iter().any(|r| rect.intersects(*r)) {
                    break;
                }
            }
            if used.iter().any(|r| rect.intersects(*r)) {
                continue;
            }
            used.push(rect);
            let bend = if index == 2 {
                egui::pos2(end.x, rect.center().y)
            } else {
                egui::pos2(rect.center().x, end.y)
            };
            for color in [colors.paper, blue] {
                p.line(
                    vec![start, end, bend, rect.center()],
                    Stroke::new(if color == blue { 1.6 } else { 3. }, color),
                );
            }
            marker(&p, end, true, &colors);
            marker(&p, start, false, &colors);
            let response = floating(
                ui,
                ui.scope_id().with(("relation_tag", index)),
                rect,
                title,
                |p, rect, over| {
                    let hot = hot || over;
                    p.rect_filled(
                        rect.translate(egui::vec2(0., 3.)),
                        10,
                        Color32::from_black_alpha(45),
                    );
                    let fill = if dark {
                        if hot {
                            Color32::from_rgb(35, 55, 69)
                        } else {
                            Color32::from_rgb(41, 44, 45)
                        }
                    } else if hot {
                        colors.paper.lerp_to_gamma(blue, 0.10)
                    } else {
                        colors.paper
                    };
                    let stroke = if hot {
                        blue
                    } else if dark {
                        Color32::from_rgb(121, 145, 158)
                    } else {
                        colors.border.lerp_to_gamma(blue, 0.6)
                    };
                    p.rect(
                        rect,
                        10,
                        fill,
                        Stroke::new(1.35, stroke),
                        egui::StrokeKind::Inside,
                    );
                    let left = rect.left_center();
                    Card {
                        origin: left,
                        ..card
                    }
                    .number(&p, 18., 0., index, 11.);
                    paint_symbol(&p, left + egui::vec2(45., 0.), blue);
                    p.text(
                        left + egui::vec2(62., 0.),
                        Align2::LEFT_CENTER,
                        title,
                        medium(15.),
                        card.ink,
                    );
                },
            );
            if response.hovered() {
                hover = Some(index)
            }
            if editing.is_none() && response.clicked() {
                click = Some(Action::Edit(index))
            }
        }
        if self.connector_hover != hover {
            ui.ctx().request_repaint();
            self.connector_hover = hover;
        }
        click
    }
}
fn paint_symbol(p: &egui::Painter, center: Pos2, ink: Color32) {
    let pt = |x, y| center + egui::vec2(x, y);
    let line = |a, b| p.line_segment([a, b], Stroke::new(1.6, ink));
    for s in [-1., 1.] {
        line(pt(s * 8., -5.), pt(s * 8., 5.));
        for t in [-1., 1.] {
            line(pt(s * 5., 0.), pt(s * 2.5, t * 2.5));
        }
    }
    line(pt(-5., 0.), pt(5., 0.));
}
