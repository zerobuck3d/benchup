use super::*;
use benchup_core::LengthUnit;

struct Template {
    name: &'static str,
    note: &'static str,
    size_mm: [u16; 3],
    parts: usize,
    level: &'static str,
    project: &'static [u8],
    preview: &'static [u8],
}

fn project_cards() -> [Option<Template>; 12] {
    macro_rules! furniture {
        ($file:literal, $name:tt, $note:tt, $size:expr, $count:literal, $level:tt) => {
            Some(Template {
                name: tr!($name),
                note: tr!($note),
                size_mm: $size,
                parts: $count,
                level: tr!($level),
                project: include_bytes!(concat!("../../../assets/start/", $file, ".bup")),
                preview: include_bytes!(concat!("../../../assets/start/", $file, ".png")),
            })
        };
    }
    [
        None, // Blank project
        furniture!(
            "hall-bench",
            "start.hall",
            "start.hall_note",
            [900, 350, 450],
            12,
            "start.beginner"
        ),
        furniture!(
            "bookshelf",
            "start.shelf",
            "start.shelf_note",
            [800, 280, 1600],
            9,
            "start.beginner"
        ),
        furniture!(
            "side-table",
            "start.table",
            "start.table_note",
            [500, 500, 550],
            10,
            "start.intermediate"
        ),
        furniture!(
            "workbench",
            "start.bench",
            "start.bench_note",
            [1500, 600, 900],
            12,
            "start.intermediate"
        ),
        furniture!(
            "box",
            "start.box",
            "start.box_note",
            [300, 200, 140],
            6,
            "start.beginner"
        ),
        furniture!(
            "armchair",
            "start.armchair",
            "start.armchair_note",
            [620, 575, 840],
            19,
            "start.intermediate"
        ),
        furniture!(
            "step-stool",
            "start.step_stool",
            "start.step_stool_note",
            [440, 455, 390],
            11,
            "start.beginner"
        ),
        furniture!(
            "trellis-planter",
            "start.planter",
            "start.planter_note",
            [800, 380, 1100],
            35,
            "start.intermediate"
        ),
        furniture!(
            "tool-tote",
            "start.tool_tote",
            "start.tool_tote_note",
            [460, 220, 250],
            11,
            "start.beginner"
        ),
        furniture!(
            "bed-frame",
            "start.bed_frame",
            "start.bed_frame_note",
            [1540, 2140, 920],
            31,
            "start.intermediate"
        ),
        furniture!(
            "coat-rack",
            "start.coat_rack",
            "start.coat_rack_note",
            [760, 180, 234],
            14,
            "start.beginner"
        ),
    ]
}

fn panel(colors: Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(colors.paper)
        .stroke(Stroke::new(1., colors.border))
        .corner_radius(12)
        .inner_margin(12)
}

// Roboto is the bundled variable face. egui's strong() changes the text color.
fn weighted(ui: &egui::Ui, text: &str, size: f32, weight: f32) -> RichText {
    RichText::new(text)
        .family(sidebar_title_font(ui.style()).family)
        .size(size)
        .variation(b"wght", weight)
}

fn dimensions(mm: [u64; 3], unit: LengthUnit) -> String {
    let lengths = mm.map(|v| {
        let value = v as f64 * 0.001 / unit.factor();
        if unit == LengthUnit::Millimeters {
            format!("{value:.0}")
        } else {
            format!("{value:.2}")
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string()
        }
    });
    format!("{} {}", lengths.join(" × "), unit.symbol())
}

fn card(
    ui: &mut egui::Ui,
    index: usize,
    template: Option<&Template>,
    unit: LengthUnit,
    width: f32,
) -> bool {
    let colors = Palette::for_ui(ui);
    let frame = ui
        .vertical(|ui| {
            panel(colors).show(ui, |ui| {
                ui.set_width(width - 26.);
                let (thumb, _) =
                    ui.allocate_exact_size(egui::vec2(ui.available_width(), 124.), Sense::hover());
                ui.painter().rect_filled(thumb, 7, colors.canvas);
                if let Some(t) = template {
                    let id = egui::Id::unique(("start_preview", index));
                    let texture = ui
                        .ctx()
                        .data_mut(|data| data.get_temp::<egui::TextureHandle>(id));
                    let texture = texture.unwrap_or_else(|| {
                        let rgba = image::load_from_memory(t.preview)
                            .expect("bundled template preview")
                            .into_rgba8();
                        let image = egui::ColorImage::from_rgba_unmultiplied(
                            [rgba.width() as usize, rgba.height() as usize],
                            &rgba,
                        );
                        let texture = ui.ctx().load_texture(
                            format!("start_preview_{index}"),
                            image,
                            Default::default(),
                        );
                        ui.ctx()
                            .data_mut(|data| data.insert_temp(id, texture.clone()));
                        texture
                    });
                    // Each preview holds nine poses from the prototype camera in a 3 × 3 atlas.
                    let hover = ui.rect_contains_pointer(thumb.expand2(egui::vec2(12., 75.)));
                    let turn = ui.ctx().animate_bool_with_time(id.with("turn"), hover, 0.6);
                    let pose = (turn * 8.).round() as usize;
                    let uv = Rect::from_min_size(
                        egui::pos2((pose % 3) as f32 / 3., (pose / 3) as f32 / 3.),
                        Vec2::splat(1. / 3.),
                    );
                    let size = texture.size_vec2() / 3.;
                    let scale = (thumb.width() / size.x).min(thumb.height() / size.y);
                    egui::Image::new((texture.id(), size))
                        .uv(uv)
                        .paint_at(ui, Rect::from_center_size(thumb.center(), size * scale));
                } else {
                    let square = Rect::from_center_size(thumb.center(), Vec2::splat(50.));
                    ui.painter().rect_stroke(
                        square,
                        10,
                        Stroke::new(1., colors.border),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().text(
                        thumb.center(),
                        Align2::CENTER_CENTER,
                        "+",
                        FontId::proportional(24.),
                        colors.muted,
                    );
                }
                ui.add_space(5.);
                ui.label(weighted(
                    ui,
                    template.map_or(tr!("start.blank"), |t| t.name),
                    13.5,
                    600.,
                ));
                let note = template.map_or(tr!("start.blank_note"), |t| t.note);
                ui.add(
                    egui::Label::new(RichText::new(note).small().color(colors.muted)).truncate(),
                )
                .on_hover_text(note);
                ui.add_space(5.);
                if let Some(t) = template {
                    ui.small(dimensions(t.size_mm.map(u64::from), unit));
                    ui.small(format!(
                        "{} · {}",
                        tr!("design.part_count", count = t.parts),
                        t.level
                    ));
                } else {
                    ui.small(tr!("start.any_size"));
                    ui.small(tr!("start.stock"));
                }
            })
        })
        .inner;
    let response = ui
        .interact(
            frame.response.rect,
            ui.scope_id().with(("start_template", index)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            template.map_or(tr!("start.blank"), |t| t.name),
        )
    });
    if response.hovered() || response.has_focus() {
        ui.painter().rect_stroke(
            response.rect,
            12,
            Stroke::new(1.5, colors.accent),
            egui::StrokeKind::Inside,
        );
    }
    response.clicked()
}

impl BenchUpApp {
    fn start_import_formats(&mut self, ui: &mut egui::Ui) {
        let colors = Palette::for_ui(ui);
        ui.set_width(286.);
        ui.spacing_mut().item_spacing.y = 0.;
        for (extension, name, detail, help) in [
            (
                "skp",
                tr!("start.format_skp"),
                tr!("start.skp"),
                tr!("app.editable_groups_holes_and_solid_colors_no_textures"),
            ),
            (
                "stl",
                tr!("start.format_stl"),
                tr!("start.stl"),
                tr!("app.ascii_or_binary_geometry_only_coordinates_interpreted_as"),
            ),
            (
                "obj",
                tr!("start.format_obj"),
                tr!("start.obj"),
                tr!("app.faces_and_lines_including_negative_vertex_indices_metres"),
            ),
            (
                "dxf",
                tr!("start.format_dxf"),
                tr!("start.dxf"),
                tr!("app.text_dxf_line_straight_lwpolyline_arc_and_circle"),
            ),
        ] {
            let background = ui.painter().add(egui::Shape::Noop);
            let row = egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(6, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.;
                        let (badge, _) =
                            ui.allocate_exact_size(egui::vec2(34., 26.), Sense::hover());
                        ui.painter().rect_filled(badge, 6, colors.canvas);
                        let text =
                            weighted(ui, &format!(".{extension}"), 10.5, 600.).color(colors.muted);
                        let galley = egui::WidgetText::from(text).into_galley(
                            ui,
                            None,
                            34.,
                            egui::TextStyle::Small,
                        );
                        ui.painter().galley(
                            badge.center() - galley.size() * 0.5,
                            galley,
                            colors.muted,
                        );
                        ui.vertical(|ui| {
                            ui.label(RichText::new(name).size(13.).color(colors.ink));
                            ui.label(RichText::new(detail).size(12.).color(colors.muted));
                        });
                    });
                });
            let response = ui
                .interact(
                    row.response.rect,
                    ui.scope_id().with(extension),
                    Sense::click(),
                )
                .on_hover_text(help)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.hovered() || response.has_focus() {
                ui.painter().set(
                    background,
                    egui::Shape::rect_filled(response.rect, 8, colors.hovered),
                );
            }
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
            if response.clicked() {
                self.project.import_format = extension.into();
                self.import_model(ui.ctx());
                ui.close();
            }
        }
    }

    fn choose_template(&mut self, template: Option<&Template>, ctx: &egui::Context) {
        if let Some(t) = template {
            match crate::project_files::decode(t.project) {
                Ok(mut doc) => {
                    doc.name = t.name.into();
                    doc.display = self.doc.display.clone();
                    doc.display.units = self.general_settings.default_units;
                    self.replace_project(doc, None, ctx);
                    self.project.modified = true;
                }
                Err(error) => self.project.error = Some(error),
            }
        } else {
            self.new_model(ctx);
        }
    }

    pub(super) fn project_start(&mut self, ui: &mut egui::Ui) {
        let colors = Palette::for_ui(ui);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(colors.canvas))
            .show(ui, |ui| {
                self.viewport = ui.available_rect_before_wrap();
                egui::ScrollArea::vertical()
                    .id_salt("project_start_scroll")
                    .show(ui, |ui| {
                        let width = (ui.available_width() - 36.).clamp(1., 1280.);
                        ui.vertical_centered(|ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(width, 0.),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    self.start_contents(ui, width);
                                },
                            );
                        });
                    });
                if ui.is_enabled()
                    && !self.project.blocked()
                    && let Some(file) = ui.input(|i| i.raw.dropped_files.first().cloned())
                {
                    let extension = file
                        .path()
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if ["skp", "stl", "obj", "dxf"].contains(&extension.as_str()) {
                        self.project.import_format = extension;
                        self.project.operation = projects::Operation::Import;
                    }
                    self.project.pending = Some(crate::project_files::open_start_drop(
                        ui.ctx(),
                        file,
                        self.doc.model.clone(),
                    ));
                }
            });
    }

    fn start_contents(&mut self, ui: &mut egui::Ui, width: f32) {
        let colors = Palette::for_ui(ui);
        ui.set_width(width);
        ui.add_space(26.);
        ui.horizontal_wrapped(|ui| {
            ui.label(weighted(ui, tr!("start.title"), 24., 700.));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let icon = |kind| {
                    egui::Atom::paint(Vec2::splat(16.), move |ui, args| {
                        icons::line_icon(
                            ui.painter(),
                            args.rect.center(),
                            kind,
                            args.fallback_text_color,
                        );
                    })
                };
                let import = ui.add(egui::Button::new((
                    icon("import"),
                    tr!("app.import"),
                    icons::dropdown_atom(colors.ink),
                )));
                egui::Popup::menu(&import)
                    .align(egui::RectAlign::BOTTOM_END)
                    .gap(8.)
                    .width(300.)
                    .frame(
                        egui::Frame::popup(ui.style())
                            .fill(colors.paper)
                            .stroke(Stroke::new(1., colors.border))
                            .corner_radius(12)
                            .inner_margin(6),
                    )
                    .show(|ui| self.start_import_formats(ui));
                if ui
                    .add(egui::Button::new((icon("open"), tr!("common.open"))))
                    .clicked()
                {
                    self.request_project(projects::Action::Open, ui.ctx());
                }
            });
        });
        ui.label(tr!("start.intro"));
        ui.add_space(16.);
        panel(colors).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let units_chosen = self.project.start_units_chosen;
            egui::Sides::new().shrink_left().wrap().show(
                ui,
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(weighted(ui, tr!("start.measure"), 13., 600.));
                        ui.label(tr!("start.units_help"));
                        if units_chosen {
                            ui.small(format!("✓ {}", tr!("start.saved")));
                        }
                    });
                },
                |ui| {
                    segment_group(ui, |ui| {
                        let selected = self.general_settings.default_units.length;
                        let standard = [
                            LengthUnit::Millimeters,
                            LengthUnit::Inches,
                            LengthUnit::Meters,
                        ];
                        // The right side lays out from right to left.
                        for unit in standard
                            .into_iter()
                            .chain((!standard.contains(&selected)).then_some(selected))
                            .rev()
                        {
                            let weight = if selected == unit { 500. } else { 400. };
                            if ui
                                .selectable_label(
                                    selected == unit,
                                    weighted(ui, unit.label(), 13., weight),
                                )
                                .clicked()
                            {
                                self.general_settings.default_units.length = unit;
                                self.doc.display.units.length = unit;
                                self.project.start_units_chosen = true;
                            }
                        }
                    });
                },
            );
        });
        ui.add_space(18.);
        ui.horizontal_wrapped(|ui| {
            ui.label(weighted(ui, tr!("app.new_project"), 13., 600.));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak(tr!("start.templates"));
            });
        });
        ui.add_space(6.);
        let cards = project_cards();
        let gap = 12.;
        let cols = (((ui.available_width() + gap) / (152. + gap)).floor() as usize).clamp(1, 6);
        let width = (ui.available_width() - gap * (cols - 1) as f32) / cols as f32;
        for (row, items) in cards.chunks(cols).enumerate() {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (column, item) in items.iter().enumerate() {
                    if card(
                        ui,
                        row * cols + column,
                        item.as_ref(),
                        self.general_settings.default_units.length,
                        width,
                    ) {
                        self.choose_template(item.as_ref(), ui.ctx());
                    }
                }
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            ui.add_space(22.);
            self.start_recent(ui);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start_recent(&mut self, ui: &mut egui::Ui) {
        ui.label(weighted(ui, tr!("projects.recent_projects"), 13., 600.));
        panel(Palette::for_ui(ui)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if self.project.recent.is_empty() {
                ui.weak(tr!("projects.no_recent_projects"));
            }
            let mut chosen = None;
            for (i, entry) in self.project.recent.iter().enumerate() {
                if i > 0 {
                    ui.separator();
                }
                let mut details = Vec::new();
                if let Some(size) = entry.size_mm {
                    details.push(dimensions(size, self.general_settings.default_units.length));
                }
                if let Some(parts) = entry.parts {
                    details.push(tr!("design.part_count", count = parts));
                }
                if let Some(time) = entry.last_used {
                    let (year, month, day) = crate::estimate_pdf::civil_date((time / 86400) as i64);
                    details.push(format!("{year:04}-{month:02}-{day:02}"));
                }
                details.push(entry.description());
                let row = ui.horizontal(|ui| {
                    let (thumb, _) = ui.allocate_exact_size(egui::vec2(72., 48.), Sense::hover());
                    let colors = Palette::for_ui(ui);
                    ui.painter().rect_filled(thumb, 8, colors.canvas);
                    if let Some(preview) = &entry.preview
                        && preview.size[0] <= 72
                        && preview.size[1] <= 48
                        && !preview.size.contains(&0)
                        && preview.rgba.len() == preview.size[0] * preview.size[1] * 4
                    {
                        let cache_id = ui.scope_id().with(("recent_preview", i));
                        type Cached = (std::sync::Arc<[u8]>, egui::TextureHandle);
                        let cached = ui.ctx().data(|data| data.get_temp::<Cached>(cache_id));
                        let texture = match cached {
                            Some((pixels, texture))
                                if std::sync::Arc::ptr_eq(&pixels, &preview.rgba) =>
                            {
                                texture
                            }
                            _ => {
                                let image = egui::ColorImage::from_rgba_unmultiplied(
                                    preview.size,
                                    &preview.rgba,
                                );
                                let texture = ui.ctx().load_texture(
                                    format!("recent_{i}"),
                                    image,
                                    Default::default(),
                                );
                                ui.ctx().data_mut(|data| {
                                    data.insert_temp(
                                        cache_id,
                                        (preview.rgba.clone(), texture.clone()),
                                    )
                                });
                                texture
                            }
                        };
                        egui::Image::new((texture.id(), texture.size_vec2())).paint_at(
                            ui,
                            Rect::from_center_size(thumb.center(), texture.size_vec2()),
                        );
                    } else {
                        icons::line_icon(ui.painter(), thumb.center(), "open", colors.muted);
                    }
                    ui.vertical(|ui| {
                        ui.add(egui::Label::new(weighted(ui, &entry.name, 13., 600.)).truncate());
                        ui.add(
                            egui::Label::new(
                                RichText::new(details.join("   ·   "))
                                    .small()
                                    .color(colors.muted),
                            )
                            .truncate(),
                        );
                    });
                });
                let response = ui
                    .interact(
                        row.response.rect,
                        ui.scope_id().with(("recent", i)),
                        Sense::click(),
                    )
                    .on_hover_text(entry.description())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, &entry.name)
                });
                if response.clicked() {
                    chosen = Some(i);
                }
            }
            if let Some(index) = chosen {
                self.request_project(projects::Action::Recent(index), ui.ctx());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_start_templates_open_as_new_editable_documents() {
        let ctx = egui::Context::default();
        let mut app = BenchUpApp::with_document(Document::default(), None, true);
        app.general_settings.default_units.length = LengthUnit::Inches;
        let cards = project_cards();
        assert!(cards[0].is_none(), "Blank project must be the first card");
        assert_eq!(cards.iter().flatten().count(), 11);
        for template in cards.into_iter().flatten() {
            app.project.start_open = true;
            app.choose_template(Some(&template), &ctx);
            assert!(app.project.error.is_none(), "{:?}", app.project.error);
            assert!(!app.project.start_open);
            assert!(app.project.modified && app.project.path.is_none());
            assert_eq!(app.doc.name, template.name);
            assert_eq!(app.doc.display.units.length, LengthUnit::Inches);
            assert_eq!(app.doc.model.objects.len(), template.parts);
            let model = &app.doc.model;
            let (min, max) = model.bounds().unwrap();
            assert_eq!(
                ((max - min) * 1000.).round().to_array(),
                template.size_mm.map(f64::from),
                "{}",
                template.name
            );
            for object in model.objects.values() {
                assert!(model.object_stock_material(object).is_some());
                assert!(model.entity_tags.contains_key(&object.id));
            }
            assert!(!model.connections.is_empty());
            assert!(model.validate().is_ok());
            let review = benchup_tools::review::check(model);
            assert_eq!(review["errors"], 0, "{}: {review}", template.name);
            assert!(app.doc.history.is_empty());
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn project_start_opens_dropped_projects_and_imports_dropped_models() {
    use crate::project_files::{Outcome, open_start_drop};
    use std::{
        path::{Path, PathBuf},
        sync::Arc,
    };
    #[derive(Debug)]
    struct File(PathBuf);
    impl egui::DroppedFile for File {
        fn path(&self) -> &Path {
            &self.0
        }
        fn bytes(&self) -> Result<Vec<u8>, String> {
            std::fs::read(&self.0).map_err(|e| e.to_string())
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let example = project_cards().into_iter().flatten().next().unwrap();
    for (name, bytes) in [
        ("saved.bup", example.project),
        (
            "shape.obj",
            b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n" as &[u8],
        ),
    ] {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        let result = open_start_drop(
            &egui::Context::default(),
            Arc::new(File(path)),
            Model::default(),
        )
        .recv_timeout(Duration::from_secs(10))
        .unwrap()
        .unwrap();
        match result {
            Outcome::Opened(doc, Some(_), _) => assert_eq!(doc.model.objects.len(), example.parts),
            Outcome::Imported { model, .. } => assert_eq!(model.faces.len(), 1),
            other => panic!("Unexpected drop outcome {other:?}"),
        }
    }
}
