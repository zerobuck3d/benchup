//! Customer quote, built from the same scoped costs and durations as Breakdown.
use super::*;
use crate::estimate_pdf::Quote;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(in crate::app) struct QuoteOptions {
    single: bool,
    image: bool,
}
impl Default for QuoteOptions {
    fn default() -> Self {
        Self {
            single: false,
            image: true,
        }
    }
}

#[derive(Default)]
pub(in crate::app) struct QuoteRender {
    key: Option<(u64, BTreeSet<u64>, benchup_core::DisplaySettings)>,
    job: Option<screenshot_dialog::Capture>,
    texture: Option<egui::TextureHandle>,
    pixels: Option<([u32; 2], Vec<u8>)>,
    error: Option<String>,
}

impl BenchUpApp {
    pub(in crate::app) fn prepare_quote_image(&mut self, ctx: &egui::Context) {
        if !self.quote_options.image {
            return;
        }
        let revision = self.document_revision(ctx);
        let Some((device, queue)) = &self.screenshot_gpu else {
            return;
        };
        let cache = &mut self.quote_render;
        if !cache.key.as_ref().is_some_and(|(r, s, d)| {
            *r == revision && s == &self.selected && d == &self.doc.display
        }) {
            *cache = QuoteRender::default();
            cache.key = Some((revision, self.selected.clone(), self.doc.display.clone()));
            let mut model = if self.selected.is_empty() {
                self.doc.model.clone()
            } else {
                self.doc.model.copy_entities(&self.selected)
            };
            model.edit_context = None;
            let mut display = self.doc.display.clone();
            display.face_style = benchup_core::FaceStyle::Materials;
            display.background = [255, 254, 251];
            display.sky = false;
            display.dimensions = false;
            display.hidden_objects = false;
            display.hidden_geometry = false;
            display.x_ray = false;
            display.grain_direction = false;
            display.back_edges = false;
            let doc = Document {
                model,
                display,
                ..Default::default()
            };
            match screenshot_dialog::Capture::quote_preview(device, queue, ctx, doc) {
                Ok(job) => cache.job = Some(job),
                Err(e) => cache.error = Some(e),
            }
        }
        if let Some(job) = &mut cache.job {
            match job.poll(ctx) {
                Ok(None) => ctx.request_repaint_after(std::time::Duration::from_millis(16)),
                Ok(Some(mut views)) => {
                    if let Some(im) = views.pop() {
                        let size = [im.width(), im.height()];
                        let mut rgb = Vec::with_capacity(size[0] as usize * size[1] as usize * 3);
                        for px in im.pixels() {
                            for (v, bg) in px.0[..3].iter().zip([255u16, 254, 251]) {
                                rgb.push(
                                    ((u16::from(*v) * u16::from(px[3])
                                        + bg * (255 - u16::from(px[3]))
                                        + 127)
                                        / 255) as u8,
                                );
                            }
                        }
                        cache.texture = Some(ctx.load_texture(
                            "quote-model",
                            egui::ColorImage::from_rgb(size.map(|v| v as usize), &rgb),
                            egui::TextureOptions::LINEAR,
                        ));
                        cache.pixels = Some((size, rgb));
                    }
                    cache.job = None;
                    ctx.request_repaint();
                }
                Err(e) => {
                    cache.error = Some(e);
                    cache.job = None;
                }
            }
        }
    }

    pub(in crate::app) fn quote_export_ready(&self) -> bool {
        !self.quote_options.image
            || self.screenshot_gpu.is_none()
            || self.quote_render.error.is_some()
            || self.quote_render.pixels.is_some()
    }

    fn quote_sheet(&self, d: &Data) -> Quote {
        let currency = &self.general_settings.stock.currency;
        let meta = &self.doc.quote;
        let duration = &d.time.duration;
        let price = self.estimate_pricing;
        let totals = price.totals(d.materials, duration.work, d.partial);
        let materials = d
            .stocks
            .iter()
            .map(|s| s.name.as_str())
            .chain(d.finishes.iter().map(|s| s.name.as_str()))
            .collect::<Vec<_>>()
            .join(", ");
        let mut components = vec![(
            tr!("estimate_page.materials"),
            materials.clone(),
            (!d.partial).then_some(d.materials),
        )];
        for (name, _, mins) in d.stages().into_iter().filter(|r| r.2 > 0.) {
            components.push((
                name,
                format_minutes(mins),
                price.hourly.map(|r| r * mins / 60.),
            ));
        }
        let factor = 10f64.powi(currency::decimals(currency) as i32);
        let rounded = |v: f64| (v * factor).round() / factor;
        let mut accumulated = 0.;
        let rows = if self.quote_options.single {
            vec![[
                self.doc.name.clone(),
                String::new(),
                money(currency, totals.net),
            ]]
        } else {
            components
                .into_iter()
                .map(|(name, details, value)| {
                    // Round cumulative line amounts so their displayed sum equals the net price.
                    let amount = value.map(|v| {
                        let before = rounded(accumulated);
                        accumulated += v * (1. + price.markup / 100.);
                        rounded(accumulated) - before
                    });
                    [name.into(), details, money(currency, amount)]
                })
                .collect()
        };
        let tax = totals
            .gross
            .zip(totals.net)
            .map(|(a, b)| rounded(a) - rounded(b));
        let contact = |name: &str, email: &str| {
            [name, email]
                .into_iter()
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        };
        let issuer = if self.doc.drawings.designer.is_empty() {
            self.doc
                .project_author
                .as_ref()
                .map_or("", |a| a.name.as_str())
        } else {
            &self.doc.drawings.designer
        };
        Quote {
            name: self.doc.name.clone(),
            reference: meta.reference.clone(),
            client: contact(&self.doc.drawings.client, &meta.client_email),
            issuer: contact(issuer, &meta.issuer_email),
            description: if meta.description.is_empty() {
                materials
            } else {
                meta.description.clone()
            },
            currency: currency.clone(),
            rows,
            totals: vec![
                [tr!("quote.subtotal").into(), money(currency, totals.net)],
                [
                    format!("{} {} %", tr!("estimate_page.vat"), price.vat),
                    money(currency, tax),
                ],
                [
                    tr!("estimate_pdf.total").into(),
                    money(currency, totals.gross),
                ],
            ],
            terms: vec![
                [tr!("quote.valid").into(), meta.validity.clone()],
                [
                    tr!("estimate_page.lead").into(),
                    format_minutes(duration.work + duration.wait),
                ],
                [tr!("quote.payment").into(), meta.payment.clone()],
            ],
            notes: meta.notes.clone(),
            warning: if totals.gross.is_none() {
                tr!("time_estimates.estimate_incomplete").into()
            } else {
                String::new()
            },
            image: None,
        }
    }

    pub(in crate::app) fn export_quote(&mut self, ctx: &egui::Context) {
        self.prepare_quote_image(ctx);
        if !self.quote_export_ready() {
            return;
        }
        let d = Data::read(self);
        let mut sheet = self.quote_sheet(&d);
        if self.quote_options.image {
            sheet.image = self.quote_render.pixels.clone();
        }
        self.queue_pdf_export(ctx, pdf_export::Kind::Quote(sheet));
    }

    pub(in crate::app) fn quote_sidebar(&mut self, ui: &mut Ui, section: estimate_stage::Section) {
        let curr = self.general_settings.stock.currency.clone();
        match section {
            estimate_stage::Section::Pricing => {
                pricing_fields(ui, &mut self.estimate_pricing, &curr)
            }
            estimate_stage::Section::Quote => {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(
                        &mut self.quote_options.single,
                        false,
                        tr!("quote.itemized"),
                    );
                    ui.selectable_value(&mut self.quote_options.single, true, tr!("quote.single"));
                });
                ui.control_checkbox(&mut self.quote_options.image, tr!("quote.image"));
                let m = &mut self.doc.quote;
                let mut changed = false;
                for (i, (label, value)) in [
                    (tr!("quote.reference"), &mut m.reference),
                    (tr!("drawings.client"), &mut self.doc.drawings.client),
                    (tr!("quote.email"), &mut m.client_email),
                    (tr!("quote.from"), &mut self.doc.drawings.designer),
                    (tr!("quote.email"), &mut m.issuer_email),
                    (tr!("quote.valid"), &mut m.validity),
                    (tr!("quote.payment"), &mut m.payment),
                    (tr!("quote.description"), &mut m.description),
                    (tr!("quote.notes"), &mut m.notes),
                ]
                .into_iter()
                .enumerate()
                {
                    changed |= crate::inspector_table::inspector_field(
                        ui,
                        ("quote_field", i),
                        label,
                        |ui| ui.text_edit_singleline(value),
                    )
                    .changed();
                }
                if changed {
                    self.changed_without_geometry(ui.ctx());
                    self.persist();
                }
            }
            estimate_stage::Section::Totals | estimate_stage::Section::Breakdown => {
                let d = Data::frame(self, ui.ctx());
                if section == estimate_stage::Section::Totals {
                    let totals =
                        self.estimate_pricing
                            .totals(d.materials, d.time.duration.work, d.partial);
                    quote_line(
                        ui,
                        tr!("estimate_page.labour"),
                        stage_cost(&curr, self.estimate_pricing, d.time.duration.work),
                    );
                    quote_line(
                        ui,
                        tr!("estimate_page.materials"),
                        money(&curr, Some(d.materials)),
                    );
                    for (label, v) in totals.labels() {
                        quote_line(ui, label, money(&curr, v));
                    }
                } else {
                    use crate::inspector_table::{Column, InspectorTable};
                    let mut table = InspectorTable::new(
                        ui.available_width(),
                        [Column::fixed(13.), Column::flex(1.4), Column::flex(1.0)],
                    )
                    .cell_padding(1.);
                    let mut row = |index: usize, name: &str, color, detail: String, amount| {
                        table.row(ui, ("quote_breakdown", index), |col, cell| match col {
                            0 => dot(cell, color),
                            1 => {
                                cell.label(name);
                                if !detail.is_empty() {
                                    cell.label(RichText::new(&detail).small().weak());
                                }
                            }
                            _ => {
                                cell.with_layout(Layout::top_down(Align::Max), |ui| {
                                    ui.label(weighted(ui, money(&curr, amount), 13., 600.));
                                });
                            }
                        });
                    };
                    row(
                        0,
                        tr!("estimate_page.materials"),
                        STOCK,
                        String::new(),
                        (!d.partial).then_some(d.materials),
                    );
                    for (index, (name, color, mins)) in
                        d.stages().into_iter().enumerate().filter(|(_, s)| s.2 > 0.)
                    {
                        row(
                            index + 1,
                            name,
                            color,
                            format_minutes(mins),
                            self.estimate_pricing.hourly.map(|r| r * mins / 60.),
                        );
                    }
                    ui.separator();
                    let totals =
                        self.estimate_pricing
                            .totals(d.materials, d.time.duration.work, d.partial);
                    quote_line(
                        ui,
                        tr!("estimate_page.labour"),
                        stage_cost(&curr, self.estimate_pricing, d.time.duration.work),
                    );
                    quote_line(ui, tr!("estimate_page.cost"), money(&curr, totals.cost));
                    quote_line(ui, tr!("estimate_page.net"), money(&curr, totals.net));
                }
            }
            _ => {}
        }
    }
}

fn value(text: &str) -> &str {
    if text.is_empty() { "—" } else { text }
}
fn caption(ui: &mut Ui, text: &str) {
    ui.label(weighted(ui, text.to_uppercase(), 10., 600.).color(Color32::from_rgb(110, 116, 122)));
}
fn labelled(ui: &mut Ui, title: &str, text: &str) {
    caption(ui, title);
    ui.label(value(text));
}

pub(super) fn quote_preview(ui: &mut Ui, app: &mut BenchUpApp, d: &Data) {
    let q = app.quote_sheet(d);
    let width = ui.available_width().min(760.);
    let margin = if width > 520. { 42 } else { 18 };
    let image = if app.quote_options.image {
        app.quote_render.texture.as_ref()
    } else {
        None
    };
    ui.vertical_centered(|ui| {
        Frame::new()
            .fill(Color32::from_rgb(255, 254, 251))
            .corner_radius(4)
            .shadow(egui::epaint::Shadow {
                offset: [0, 6],
                blur: 22,
                spread: 0,
                color: Color32::from_black_alpha(42),
            })
            .inner_margin(Margin::symmetric(margin, 32))
            .show(ui, |ui| {
                ui.set_width((width - 2. * f32::from(margin)).max(80.));
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(10., 6.);
                    let ink = Color32::from_rgb(35, 39, 46);
                    ui.visuals_mut().override_text_color = Some(ink);
                    ui.visuals_mut().widgets.active.fg_stroke.color = ink;
                    ui.visuals_mut().widgets.noninteractive.bg_stroke =
                        Stroke::new(1., Color32::from_rgb(230, 226, 218));
                    let brand = |ui: &mut Ui| {
                        ui.horizontal_wrapped(|ui| {
                            let (rect, _) =
                                ui.allocate_exact_size(egui::Vec2::splat(26.), Sense::hover());
                            crate::icons::logo(ui.painter(), rect);
                            ui.label(weighted(ui, "BenchUp", 17., 700.));
                            ui.vertical(|ui| {
                                caption(ui, tr!("estimate_page.quote"));
                                ui.label(weighted(ui, &q.name, 13., 600.));
                            });
                        });
                    };
                    let document_id = |ui: &mut Ui| {
                        ui.small(crate::estimate_pdf::generation_date().unwrap_or_default());
                        ui.small(value(&q.reference));
                    };
                    if width >= 500. {
                        ui.columns(2, |cols| {
                            brand(&mut cols[0]);
                            cols[1].with_layout(Layout::top_down(Align::Max), document_id);
                        });
                    } else {
                        brand(ui);
                        document_id(ui);
                    }
                    ui.separator();
                    ui.add_space(6.);
                    ui.columns(2, |cols| {
                        labelled(&mut cols[0], tr!("quote.prepared"), &q.client);
                        labelled(&mut cols[1], tr!("quote.from"), &q.issuer);
                    });
                    ui.add_space(6.);
                    ui.separator();
                    let picture = |ui: &mut Ui| {
                        if let Some(tex) = image {
                            let w = ui.available_width().min(220.);
                            ui.image((tex.id(), egui::vec2(w, w * 150. / 220.)));
                        } else if app.quote_options.image && app.quote_render.job.is_none() {
                            ui.small(tr!("quote.render_error"));
                        } else if app.quote_render.job.is_some() {
                            ui.spinner();
                        }
                    };
                    let describe = |ui: &mut Ui| {
                        ui.label(weighted(ui, &q.name, 18., 600.));
                        ui.label(&q.description);
                    };
                    if width > 490. && app.quote_options.image {
                        ui.horizontal(|ui| {
                            ui.allocate_ui(egui::vec2(220., 150.), picture);
                            ui.allocate_ui_with_layout(
                                egui::vec2(ui.available_width(), 150.),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.vertical(describe);
                                },
                            );
                        });
                    } else {
                        picture(ui);
                        describe(ui);
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        caption(ui, tr!("quote.description"));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            caption(ui, &tr!("estimate_pdf.amount", &q.currency))
                        });
                    });
                    for [name, detail, amount] in &q.rows {
                        quote_line(ui, name, amount.clone());
                        if !detail.is_empty() {
                            ui.small(detail);
                        }
                        ui.separator();
                    }
                    if !q.warning.is_empty() {
                        ui.label(
                            weighted(ui, &q.warning, 13., 600.)
                                .color(Color32::from_rgb(167, 54, 42)),
                        );
                    }
                    ui.with_layout(Layout::top_down(Align::Max), |ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(ui.available_width().min(280.), 0.),
                            Layout::top_down(Align::Min),
                            |ui| {
                                for (i, [label, amount]) in q.totals.iter().enumerate() {
                                    if i == 2 {
                                        ui.separator();
                                        ui.horizontal(|ui| {
                                            ui.label(weighted(ui, label, 16., 700.));
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.label(weighted(ui, amount, 16., 700.));
                                                },
                                            );
                                        });
                                    } else {
                                        quote_line(ui, label, amount.clone());
                                    }
                                }
                            },
                        );
                    });
                    ui.add_space(6.);
                    ui.separator();
                    if width >= 490. {
                        ui.columns(3, |cols| {
                            for (ui, [label, v]) in cols.iter_mut().zip(&q.terms) {
                                labelled(ui, label, v);
                            }
                        });
                    } else {
                        for [label, v] in &q.terms {
                            labelled(ui, label, v);
                        }
                    }
                    if !q.notes.is_empty() {
                        ui.label(&q.notes);
                    }
                    ui.add_space(24.);
                    ui.columns(2, |cols| {
                        for (ui, name) in cols
                            .iter_mut()
                            .zip([tr!("quote.accepted"), tr!("quote.date")])
                        {
                            ui.separator();
                            caption(ui, name);
                        }
                    });
                });
            });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_details_follow_the_document_and_survive_checkpoint_restoration() {
        let mut old = Document::default();
        let serialized = serde_json::to_string(&old).unwrap();
        assert!(!serialized.contains("\"quote\":"));
        old = Document::from_json(&serialized).unwrap();
        let mut doc = old.clone();
        doc.drawings.client = "Client".into();
        doc.quote.reference = "Test 41".into();
        doc.quote.payment = "On acceptance".into();
        let restored = doc
            .checkpoint(&old.model, &old.history)
            .restore(&old.model, &old.history)
            .unwrap();
        assert_eq!(restored.quote, doc.quote);
        assert_eq!(restored.drawings.client, doc.drawings.client);
        assert!(old.quote.payment.is_empty());
    }

    #[test]
    fn quote_lines_itemised_or_single_match_the_same_rounded_price() {
        let mut app = BenchUpApp::with_document(Document::default(), None, true);
        let mut d = Data::read(&mut app);
        d.partial = false;
        d.materials = 33.33;
        d.time.joinery_work = 7.;
        d.time.router_work = 17.;
        d.time.duration.work = 24.;
        app.estimate_pricing = Pricing {
            hourly: Some(42.),
            markup: 15.,
            vat: 10.,
        };
        let itemised = app.quote_sheet(&d);
        let amount = |row: &str| {
            row.split_whitespace()
                .last()
                .unwrap()
                .parse::<f64>()
                .unwrap()
        };
        let sum: f64 = itemised.rows.iter().map(|r| amount(&r[2])).sum();
        assert!((sum - amount(&itemised.totals[0][1])).abs() < 1e-8);
        app.quote_options.single = true;
        let single = app.quote_sheet(&d);
        assert_eq!(single.rows.len(), 1);
        assert_eq!(single.rows[0][2], itemised.totals[0][1]);
        assert_eq!(single.totals, itemised.totals);
        d.partial = true;
        assert!(!app.quote_sheet(&d).warning.is_empty());
    }
}
