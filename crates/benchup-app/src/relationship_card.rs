//! Shared 8052 relationship card and row navigation. The solver owns the
//! data and supplies symbols for non-dimensional constraints.
use super::*;
const BLUE: Color32 = Color32::from_rgb(32, 115, 240);
pub(super) enum CardAction {
    Close,
    Edit(usize),
}
#[derive(Default)]
pub(super) struct Relationships {
    pub hover: Option<usize>,
    pub connector_hover: Option<usize>,
}
pub(super) fn link_blue(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(136, 207, 255)
    } else {
        Color32::from_rgb(30, 92, 181)
    }
}

pub(super) fn marker(p: &egui::Painter, pos: Pos2, reference: bool, colors: &Palette) {
    let ink = if reference {
        Color32::from_rgb(245, 194, 125)
    } else if p.ctx().theme() == egui::Theme::Dark {
        Color32::from_rgb(136, 207, 255)
    } else {
        BLUE
    };
    p.circle_filled(pos, 7., colors.paper);
    p.circle(
        pos,
        4.8,
        if reference { colors.paper } else { ink },
        Stroke::new(2., ink),
    );
}
// The design uses a 414 pt card. Scale the layout together only when
// both inspectors leave a narrow canvas. Keep small type readable.
#[derive(Clone, Copy)]
pub(super) struct Card {
    pub(super) origin: Pos2,
    pub(super) scale: f32,
    pub(super) ink: Color32,
    pub(super) secondary: Color32,
    pub(super) blue: Color32,
    pub(super) amber: Color32,
    pub(super) paper: Color32,
    pub(super) border: Color32,
    pub(super) row: Color32,
    pub(super) rule: Color32,
    pub(super) field: Color32,
    pub(super) stroke: Color32,
    pub(super) danger: Color32,
}

impl Card {
    pub(super) fn new(ui: &egui::Ui, width: f32) -> Self {
        let p = Palette::for_ui(ui);
        let dark = ui.visuals().dark_mode;
        let workshop = dark && Appearance::for_ui(ui).theme == ColorTheme::Workshop;
        let shade = |[r, g, b]: [u8; 3], fallback| {
            if workshop {
                Color32::from_rgb(r, g, b)
            } else {
                fallback
            }
        };
        Self {
            origin: ui.next_widget_position(),
            scale: width / 414.,
            ink: shade([246, 242, 233], p.ink),
            secondary: shade([196, 192, 182], p.muted),
            blue: link_blue(ui),
            amber: if dark {
                Color32::from_rgb(245, 194, 125)
            } else {
                Color32::from_rgb(164, 85, 8)
            },
            paper: shade([47, 46, 42], p.paper),
            border: shade([98, 94, 85], ControlPalette::for_ui(ui).border),
            row: shade([54, 53, 48], p.surface),
            rule: shade([73, 71, 64], p.border),
            field: shade([36, 35, 32], p.canvas),
            stroke: shade([85, 82, 75], ControlPalette::for_ui(ui).hover_border),
            danger: if dark {
                Color32::from_rgb(240, 185, 165)
            } else {
                ui.visuals().error_fg_color
            },
        }
    }
    pub(super) fn at(self, x: f32, y: f32) -> Pos2 {
        self.origin + egui::vec2(x, y) * self.scale
    }
    pub(super) fn rect(self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.at(x, y), egui::vec2(w, h) * self.scale)
    }
    pub(super) fn size(self, n: f32) -> f32 {
        (n * self.scale).max(11.5)
    }
    pub(super) fn text(self, p: &egui::Painter, x: f32, y: f32, t: &str, z: f32, color: Color32) {
        p.text(
            self.at(x, y),
            Align2::LEFT_CENTER,
            t,
            if color == self.secondary {
                FontId::proportional(self.size(z))
            } else {
                medium(self.size(z))
            },
            color,
        );
    }
    pub(super) fn right(
        self,
        p: &egui::Painter,
        x: f32,
        y: f32,
        t: &str,
        z: f32,
        color: Color32,
    ) -> f32 {
        p.text(
            self.at(x, y),
            Align2::RIGHT_CENTER,
            t,
            if color == self.secondary {
                FontId::proportional(self.size(z))
            } else {
                medium(self.size(z))
            },
            color,
        )
        .left()
    }
    pub(super) fn line(self, p: &egui::Painter, y: f32) {
        p.line_segment(
            [self.at(22., y), self.at(392., y)],
            Stroke::new(1., self.rule),
        );
    }
    pub(super) fn number(self, p: &egui::Painter, x: f32, y: f32, index: usize, r: f32) {
        let center = self.at(x, y);
        p.circle_filled(center, (r * self.scale).max(9.), self.blue);
        p.text(
            center,
            Align2::CENTER_CENTER,
            (index + 1).to_string(),
            semibold(self.size(if index >= 99 { 10. } else { r + 2. })),
            self.paper,
        );
    }
    pub(super) fn close(self, ui: &egui::Ui) -> bool {
        let bounds = self.rect(363., 9., 42., 42.);
        let button = ui
            .interact(bounds, ui.scope_id().with("close"), Sense::click())
            .accessible_name(tr!("common.close"))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if button.hovered() {
            ui.painter().circle_filled(bounds.center(), 14., self.row);
        }
        let center = bounds.center();
        for sign in [-1., 1.] {
            let offset = egui::vec2(5., 5. * sign) * self.scale;
            ui.painter().line_segment(
                [center - offset, center + offset],
                Stroke::new(1.6, self.secondary),
            );
        }
        button.clicked()
    }
    pub(super) fn part(
        self,
        ui: &egui::Ui,
        y: f32,
        name: &str,
        detail: &str,
        role: &str,
        reference: bool,
    ) {
        let p = ui.painter();
        marker(p, self.at(34., y), reference, &Palette::for_ui(ui));
        let right = self.right(
            p,
            390.,
            y,
            role,
            14.,
            if reference { self.amber } else { self.blue },
        );
        let p = p.with_clip_rect(p.clip_rect().intersect(Rect::from_min_max(
            self.at(60., y - 26.),
            egui::pos2(right - 5., self.at(0., y + 26.).y),
        )));
        self.text(&p, 60., y - 9., name, 16., self.ink);
        self.text(&p, 60., y + 13., detail, 14., self.secondary);
    }
    pub(super) fn button(
        self,
        ui: &egui::Ui,
        bounds: Rect,
        label: &str,
        fill: Color32,
        fg: Color32,
        enabled: bool,
    ) -> egui::Response {
        let r = ui
            .interact(
                bounds,
                ui.scope_id().with(label),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            )
            .accessible_name(label);
        let hot = enabled && (r.hovered() || r.has_focus());
        let p = ui.painter();
        if fill != Color32::TRANSPARENT || hot {
            let stroke = if fill == self.row {
                Stroke::new(1., self.stroke)
            } else {
                Stroke::NONE
            };
            let normal = if fill == Color32::TRANSPARENT {
                self.paper
            } else {
                fill
            };
            let color = if !enabled {
                normal.lerp_to_gamma(self.paper, 0.48)
            } else if hot {
                normal.lerp_to_gamma(self.ink, 0.1)
            } else {
                normal
            };
            p.rect(bounds, 7, color, stroke, egui::StrokeKind::Inside);
        }
        p.text(
            bounds.center(),
            Align2::CENTER_CENTER,
            label,
            medium(self.size(15.)),
            fg,
        );
        if enabled {
            r.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            r
        }
    }
    pub(super) fn dropdown(
        self,
        ui: &egui::Ui,
        y: f32,
        label: &str,
        id: &str,
        icon: Option<&dyn Fn(&egui::Painter, Pos2, Color32)>,
    ) -> egui::Response {
        let bounds = self.rect(22., y, 370., 43.);
        let r = ui
            .interact(bounds, ui.scope_id().with(id), Sense::click())
            .accessible_name(label)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let p = ui.painter();
        p.rect(
            bounds,
            7,
            self.field,
            Stroke::new(
                1.,
                if r.hovered() || r.has_focus() {
                    self.blue
                } else {
                    self.stroke
                },
            ),
            egui::StrokeKind::Inside,
        );
        let center = self.at(369., y + 21.);
        let delta = egui::vec2(4., -2.) * self.scale;
        let low = center - egui::vec2(0., delta.y);
        for s in [-1., 1.] {
            p.line_segment(
                [low, center + egui::vec2(delta.x * s, delta.y)],
                Stroke::new(1.6, self.secondary),
            );
        }

        let start = if let Some(draw) = icon {
            draw(p, self.at(45., y + 21.), self.blue);
            67.
        } else {
            35.
        };
        let p = p.with_clip_rect(
            p.clip_rect()
                .intersect(self.rect(start, y, 350. - start, 43.)),
        );
        self.text(&p, start, y + 21., label, 16., self.ink);
        r
    }
}
impl Relationships {
    pub(super) fn overview(
        &mut self,
        ui: &mut egui::Ui,
        name: &str,
        subtitle: &str,
        count: usize,
        get_row: impl Fn(usize) -> (String, String, String, Option<String>),
        heading_action: impl FnOnce(Card, &egui::Ui, Option<f32>),
        height: f32,
        reference_label: &str,
        symbol: impl Fn(usize, &egui::Painter, Pos2, Color32),
        card: Card,
    ) -> Option<CardAction> {
        let mut action = None;
        let mut c = card;
        c.origin = ui.next_widget_position();
        let p = ui.painter().clone();

        // Only the list can scroll. Reserve room for the title, visibility
        // control and legend even when the undo banner takes up space.
        let available = height / c.scale;
        let compact = available < 280.;
        let top = if compact { 55. } else { 139. };
        let footer = if count == 0 || available < 144. {
            10.
        } else if compact {
            44.
        } else {
            79.
        };
        let list_height = (count.min(3) as f32 * 78. - 8.)
            .min(available - top - footer)
            .max(0.);
        let end = top + list_height;
        ui.allocate_space(egui::vec2(414., end + footer) * c.scale);
        if !compact {
            let tile = c.rect(22., 20., 44., 44.);
            p.rect(
                tile,
                10,
                if ui.visuals().dark_mode {
                    Color32::from_rgb(38, 57, 69)
                } else {
                    c.paper.lerp_to_gamma(c.blue, 0.12)
                },
                Stroke::new(1., c.border.lerp_to_gamma(c.blue, 0.25)),
                egui::StrokeKind::Inside,
            );
            let pt = |x, y| tile.center() + egui::vec2(x, y) * c.scale;
            let stroke = Stroke::new(1.6, c.blue);
            p.line(
                vec![
                    pt(0., -11.),
                    pt(10., -5.),
                    pt(10., 6.),
                    pt(0., 11.),
                    pt(-10., 6.),
                    pt(-10., -5.),
                    pt(0., -11.),
                ],
                stroke,
            );
            p.line(vec![pt(-10., -5.), pt(0., 0.), pt(10., -5.)], stroke);
            p.line_segment([pt(0., 0.), pt(0., 11.)], stroke);

            p.with_clip_rect(p.clip_rect().intersect(c.rect(80., 10., 280., 42.)))
                .text(
                    c.at(80., 30.),
                    Align2::LEFT_CENTER,
                    name,
                    semibold(c.size(21.)),
                    c.ink,
                );
            c.text(&p, 80., 54., subtitle, 15., c.secondary);
            c.line(&p, 84.);
        }
        if c.close(ui) {
            action = Some(CardAction::Close);
        }
        let heading = if compact {
            Card {
                origin: c.at(0., -84.),
                ..c
            }
        } else {
            c
        };
        let title = p.text(
            heading.at(22., 114.),
            Align2::LEFT_CENTER,
            tr!("rel.relationships"),
            semibold(c.size(16.)),
            c.ink,
        );
        let pill = Rect::from_min_size(
            title.right_center() + egui::vec2(10., -11.) * c.scale,
            egui::vec2(
                if count > 99 {
                    39.
                } else if count > 9 {
                    31.
                } else {
                    25.
                },
                22.,
            ) * c.scale,
        );
        p.rect_filled(pill, 8, c.row.lerp_to_gamma(c.ink, 0.10));
        p.text(
            pill.center(),
            Align2::CENTER_CENTER,
            count.to_string(),
            medium(c.size(13.)),
            c.ink,
        );
        heading_action(c, ui, (!compact).then_some(pill.right()));
        let old = self.hover.take();
        if list_height > 0. {
            let bounds = c.rect(0., top, 408., list_height);
            let mut list = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("relationship_rows")
                    .max_rect(bounds),
            );
            list.set_clip_rect(bounds.intersect(ui.clip_rect()));
            list.spacing_mut().item_spacing.y = 8. * c.scale;
            let scroll = &mut list.spacing_mut().scroll;
            scroll.content_margin = egui::Margin::ZERO;
            scroll.floating = true;
            scroll.bar_width = (8. * c.scale).max(6.);
            scroll.floating_width = (5. * c.scale).max(4.);
            scroll.dormant_handle_opacity = 0.70;
            scroll.dormant_background_opacity = 0.14;
            let area = egui::ScrollArea::vertical()
                .id_salt("relationships")
                .max_height(bounds.height())
                .min_scrolled_height(0.)
                .auto_shrink([false, false]);
            area.show_rows(&mut list, 70. * c.scale, count, |ui, visible| {
                let c = Card {
                    origin: ui.next_widget_position(),
                    ..c
                };
                let p = ui.painter().clone();
                for (slot, i) in visible.enumerate() {
                    let (title, name, detail, value) = get_row(i);
                    let label = format!("{title} · {detail}");
                    let y = slot as f32 * 78.;
                    let r = c.rect(19., y, 376., 70.);
                    let res = ui
                        .interact(
                            r,
                            ui.scope_id().with(("relationship_row", i)),
                            Sense::click(),
                        )
                        .accessible_name(&label)
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if res.clicked() {
                        action = Some(CardAction::Edit(i));
                    }
                    if res.hovered() {
                        self.hover = Some(i);
                    }
                    let active =
                        res.hovered() || res.has_focus() || self.connector_hover == Some(i);
                    let fill = if active {
                        c.paper.lerp_to_gamma(c.blue, 0.12)
                    } else {
                        c.row
                    };
                    p.rect(
                        r,
                        9,
                        fill,
                        Stroke::new(1., if active { c.blue } else { c.rule }),
                        egui::StrokeKind::Inside,
                    );
                    c.number(&p, 44., y + 35., i, 12.);
                    let center = c.at(374., y + 35.);
                    for sign in [-1., 1.] {
                        p.line_segment(
                            [
                                center + egui::vec2(-2., sign * 4.5),
                                center + egui::vec2(2.5, 0.),
                            ],
                            Stroke::new(1.4, c.secondary),
                        );
                    }
                    let limit = if let Some(n) = value {
                        c.right(&p, 353., y + 35., &n, 16., c.blue)
                    } else {
                        symbol(i, &p, c.at(342., y + 35.), c.blue);
                        c.at(330., y).x
                    };
                    let p = p.with_clip_rect(p.clip_rect().intersect(Rect::from_min_max(
                        r.min,
                        egui::pos2(limit - 6., r.bottom()),
                    )));
                    c.text(&p, 70., y + 23., &title, 16., c.ink);
                    c.text(&p, 70., y + 46., &name, 15., c.secondary);
                    res.on_hover_text(label);
                }
            });
        }
        if old != self.hover {
            ui.ctx().request_repaint();
        }
        if footer > 10. {
            let legend_y = end + if compact { 22. } else { 41. };
            let colors = Palette::for_ui(ui);
            for (x, reference, label) in [
                (29., false, tr!("rel.constrained_edge")),
                (233., true, reference_label),
            ] {
                marker(&p, c.at(x, legend_y), reference, &colors);
                c.text(&p, x + 17., legend_y, label, 14., c.secondary);
            }
        }
        action
    }
}
