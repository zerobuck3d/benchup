//! Project-owned assembly and part sheets. Preview and print use the same
//! offscreen GPU scene, orthographic cameras and physical paper composition.
use super::*;

pub(super) const SEARCH_ID: &str = "drawings/search";
use crate::{
    project_files,
    screenshots::{self, Format, Paper, Settings},
};
use benchup_core::{DrawingSet, DrawingSheet};
use eframe::wgpu;
use screenshot_dialog::Capture;
use sidebar::{DockSection, InspectorSide, SectionContents};
use std::collections::BTreeMap;

const VIEWS: [usize; 4] = [1, 2, 5, 7];

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Preferences {
    sheet_filter: String,
    paper: Paper,
    landscape: bool,
    current: usize,
    zoom: f32,
    // Offset from the canvas center, as a fraction of the zoomed paper size.
    pan: Vec2,
    filter: String,
    units: Option<benchup_core::LengthUnit>,
    fraction: benchup_core::LengthFormat,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            sheet_filter: String::new(),
            paper: Paper::A3,
            landscape: true,
            current: 0,
            zoom: 100.,
            pan: Vec2::ZERO,
            filter: String::new(),
            units: None,
            fraction: Default::default(),
        }
    }
}

impl Preferences {
    fn zoom_at(&mut self, anchor: Vec2, fit: Vec2, scroll: f32) {
        let old = self.zoom;
        self.zoom = (old * (scroll * 0.003).exp()).clamp(50., 300.);
        if self.zoom != old && fit.min_elem() > 0. {
            // Keep the same point on the sheet under the cursor.
            self.pan += anchor / fit * (100. / self.zoom - 100. / old);
        }
    }

    fn paper_rect(&mut self, canvas: Rect, fit: Vec2, drag: Vec2) -> Rect {
        let size = fit * (self.zoom / 100.);
        if size.min_elem() > 0. {
            // Keep at least a small strip of the sheet within reach on both axes.
            let overlap = size.min(canvas.size()).min(Vec2::splat(32.));
            let limit = ((canvas.size() + size) * 0.5 - overlap) / size;
            self.pan = (self.pan + drag / size).clamp(-limit, limit);
        }
        Rect::from_center_size(canvas.center() + self.pan * size, size)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) enum Section {
    Sheets,
    Views,
    Set,
    TitleBlock,
}
impl DockSection for Section {
    type Visibility = ();
    const SECTIONS: &'static [Self] = &[Self::Sheets, Self::Views, Self::Set, Self::TitleBlock];
    const ID_SALT: &'static str = "drawings";
    fn index(self) -> usize {
        self as usize
    }
    fn key(self) -> &'static str {
        match self {
            Self::Sheets => "drawings_sheets",
            Self::Views => "drawings_views",
            Self::Set => "drawings_set",
            Self::TitleBlock => "drawings_title_block",
        }
    }
    fn title(self) -> &'static str {
        match self {
            Self::Sheets => tr!("cutting_view.sheets"),
            Self::Views => tr!("drawings.this_sheet"),
            Self::TitleBlock => tr!("drawings.title_block"),
            Self::Set => tr!("drawings.set"),
        }
    }
    fn default_open(self) -> bool {
        true
    }
    fn default_side(self) -> InspectorSide {
        if self == Self::Sheets {
            InspectorSide::Left
        } else {
            InspectorSide::Right
        }
    }
    fn scroll_key(side: InspectorSide) -> &'static str {
        match side {
            InspectorSide::Left => "drawings/left",
            InspectorSide::Right => "drawings/right",
        }
    }
}

#[derive(PartialEq)]
struct PreviewKey {
    revision: u64,
    sheet: DrawingSheet,
    settings: Settings,
    display: benchup_core::DisplaySettings,
    name: String,
    language: benchup_core::i18n::Language,
    units: benchup_core::UnitSettings,
}

#[derive(Default)]
struct SheetThumbnails {
    stamp: Option<(
        u64,
        benchup_core::DisplaySettings,
        Settings,
        benchup_core::UnitSettings,
        Vec<DrawingSheet>,
        benchup_core::i18n::Language,
    )>,
    pages: BTreeMap<usize, Option<egui::TextureHandle>>,
    pending: Option<(usize, Capture)>,
}

impl SheetThumbnails {
    fn update(
        &mut self,
        ctx: &egui::Context,
        scene: &Scene,
        sheets: &[DrawingSheet],
        prefs: &Preferences,
        units: benchup_core::UnitSettings,
        revision: u64,
        visible: &[usize],
        gpu: Option<&(wgpu::Device, wgpu::Queue)>,
    ) {
        let base = settings(&DrawingSheet::default(), prefs);
        let language = benchup_core::i18n::current_language();
        if !self.stamp.as_ref().is_some_and(|(r, d, s, u, p, l)| {
            *r == revision
                && d == &scene.display
                && s == &base
                && *u == units
                && p == sheets
                && *l == language
        }) {
            self.pages.clear();
            self.pending = None;
            self.stamp = Some((
                revision,
                scene.display.clone(),
                base,
                units,
                sheets.to_vec(),
                language,
            ));
        }
        let Some((device, queue)) = gpu else { return };
        self.pages.retain(|i, _| visible.contains(i));
        if let Some((index, capture)) = &mut self.pending {
            match capture.poll_sheet(ctx) {
                Ok(None) => {
                    ctx.request_repaint_after(Duration::from_millis(16));
                    return;
                }
                result => {
                    let texture = result.ok().flatten().map(|im| {
                        ctx.load_texture(
                            "sheet-thumbnail",
                            egui::ColorImage::from_rgba_unmultiplied(
                                [im.width() as usize, im.height() as usize],
                                im.as_raw(),
                            ),
                            egui::TextureOptions::LINEAR,
                        )
                    });
                    self.pages.insert(*index, texture);
                    self.pending = None;
                    ctx.request_repaint();
                }
            }
        }
        if let Some(&i) = visible.iter().find(|i| !self.pages.contains_key(i)) {
            let Some(sheet) = sheets.get(i) else { return };
            if !sheet.views.contains(&true) {
                self.pages.insert(i, None);
                ctx.request_repaint();
                return;
            }
            let job = source(scene, sheet, units).and_then(|doc| {
                Capture::thumbnail(
                    device,
                    queue,
                    ctx,
                    doc,
                    &settings(sheet, prefs),
                    sheet.scale,
                )
            });
            match job {
                Ok(capture) => self.pending = Some((i, capture)),
                Err(_) => {
                    self.pages.insert(i, None);
                }
            }
            ctx.request_repaint();
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    pub preferences: Preferences,
    thumbnails: SheetThumbnails,
    geometry: Option<(u64, std::sync::Arc<Model>)>,
    key: Option<PreviewKey>,
    preview: Option<egui::TextureHandle>,
    capture: Option<Capture>,
    error: Option<String>,
    export: Option<Export>,
}
impl State {
    pub(super) fn export_progress(&self) -> Option<(usize, usize)> {
        self.export
            .as_ref()
            .map(|job| (job.pages.len() + 1, job.sheets.len()))
    }
    pub(super) fn reset_document(&mut self) {
        self.thumbnails = Default::default();
        self.geometry = None;
        self.clear_preview();
    }
    fn clear_preview(&mut self) {
        self.key = None;
        self.preview = None;
        self.capture = None;
        self.error = None;
    }
}

fn title<'a>(sheet: &'a DrawingSheet, model: &'a Model) -> &'a str {
    if !sheet.title.trim().is_empty() {
        return sheet.title.trim();
    }
    if sheet.exploded {
        return tr!("drawings.exploded");
    }
    match sheet.object {
        None => tr!("drawings.assembly"),
        Some(id) => model
            .objects
            .get(&id)
            .map_or(tr!("drawings.missing"), |o| o.name.as_str()),
    }
}
fn settings(sheet: &DrawingSheet, prefs: &Preferences) -> Settings {
    let mut views = [false; 8];
    for (view, on) in VIEWS.into_iter().zip(sheet.views) {
        views[view] = on;
    }
    Settings {
        views,
        paper: prefs.paper,
        landscape: prefs.landscape,
        combined: true,
        format: Format::Pdf,
        dpi: 150,
    }
}
fn caption(
    sheet: &DrawingSheet,
    model: &Model,
    set: &DrawingSet,
    index: usize,
    total: usize,
) -> String {
    let mut fields = vec![format!("{index} / {total}"), title(sheet, model).to_owned()];
    if let Some(material) = sheet
        .object
        .and_then(|id| model.objects.get(&id))
        .and_then(|o| model.object_stock_material(o))
    {
        fields.push(material.name.clone());
    }
    if let Some(scale) = sheet.scale {
        fields.push(format!("1:{scale}"));
    }
    for (label, value) in [
        (tr!("drawings.designer"), &set.designer),
        (tr!("drawings.client"), &set.client),
        (tr!("drawings.revision"), &set.revision),
    ] {
        if !value.trim().is_empty() {
            fields.push(format!("{label}  {value}"));
        }
    }
    fields.join("   ·   ")
}

struct Sections<'a> {
    visible: Vec<usize>,
    thumbnails: &'a SheetThumbnails,
    doc: &'a mut Document,
    prefs: &'a mut Preferences,
    export: bool,
    gpu: bool,
    error: Option<String>,
}
impl SectionContents<Section> for Sections<'_> {
    fn sidebar_list(&self, section: Section) -> Option<sidebar::SidebarList<Self>> {
        (section == Section::Sheets).then(|| sidebar::SidebarList::new(
            section, self.doc.drawings.sheets.len(), |host: &mut Self| sidebar::ListSearch::new(
                SEARCH_ID, tr!("drawings.search"), &mut host.prefs.sheet_filter,
            ),
        ))
    }

    fn has_footer(&self, _side: InspectorSide) -> bool {
        true
    }

    fn section_footer(&mut self, ui: &mut egui::Ui, side: InspectorSide) {
        let model = &self.doc.model;
        let set = &mut self.doc.drawings;
        match side {
            InspectorSide::Left => {
                egui::containers::menu::MenuButton::from_button(
                    egui::Button::new(tr!("drawings.add")).min_size(egui::vec2(
                        ui.available_width(),
                        ui.spacing().interact_size.y,
                    )),
                )
                .ui(ui, |ui| {
                    if ui.button(tr!("drawings.assembly")).clicked() {
                        set.sheets.push(DrawingSheet::default());
                        self.prefs.current = set.sheets.len() - 1;
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            model.objects.len() >= 2,
                            egui::Button::new(tr!("drawings.exploded")),
                        )
                        .clicked()
                    {
                        set.sheets.push(DrawingSheet {
                            exploded: true,
                            views: [false, false, false, true],
                            dimensions: false,
                            ..Default::default()
                        });
                        self.prefs.current = set.sheets.len() - 1;
                        ui.close();
                    }
                    if model.objects.is_empty() {
                        ui.label(tr!("drawings.no_parts"));
                    }
                    if ui.button(tr!("drawings.from_cut_list")).clicked() {
                        match crate::cutting_plan::CuttingPlan::collect_assigned(
                            model,
                            &BTreeSet::new(),
                            Default::default(),
                        ) {
                            Ok(plan) => {
                                let mut existing: BTreeSet<_> =
                                    set.sheets.iter().filter_map(|s| s.object).collect();
                                for id in plan
                                    .groups
                                    .iter()
                                    .flat_map(|g| g.objects.iter().flatten())
                                    .copied()
                                {
                                    if existing.insert(id) {
                                        set.sheets.push(DrawingSheet {
                                            object: Some(id),
                                            ..Default::default()
                                        });
                                    }
                                }
                            }
                            Err(e) => self.error = Some(e),
                        }
                        ui.close();
                    }
                    ui.separator();
                    sidebar::ListSearch::new(
                        "drawings/add/search", tr!("outliner.search_objects"), &mut self.prefs.filter,
                    ).show(ui);
                    let term = self.prefs.filter.to_lowercase();
                    let area = sidebar::restored_scroll_area(
                        ui,
                        "drawings/parts",
                        egui::ScrollArea::vertical()
                            .id_salt("drawings/parts")
                            .max_height(300.),
                    );
                    let output =
                        area.show(ui, |ui| {
                            for obj in model.objects.values().filter(|o| {
                                term.is_empty() || o.name.to_lowercase().contains(&term)
                            }) {
                                if ui.button(&obj.name).clicked() {
                                    set.sheets.push(DrawingSheet {
                                        object: Some(obj.id),
                                        ..Default::default()
                                    });
                                    self.prefs.current = set.sheets.len() - 1;
                                    ui.close();
                                }
                            }
                        });
                    sidebar::remember_scroll(
                        ui.ctx(),
                        "drawings/parts",
                        output.state.clamped_offset(),
                    );
                });
            }
            InspectorSide::Right => {
                let mut included = set.sheets.iter().filter(|s| s.included).peekable();
                let valid = included.peek().is_some()
                    && included.all(|s| {
                        s.views.contains(&true)
                            && s.object.is_none_or(|id| model.objects.contains_key(&id))
                    });
                self.export |= workshop_controls::export_pdf_button(ui, self.gpu && valid).clicked();
            }
        }
    }

    fn section_count(&self, section: Section) -> Option<usize> {
        (section == Section::Set)
            .then_some(self.doc.drawings.sheets.len())
    }
    fn section_contents(&mut self, ui: &mut egui::Ui, section: Section, _: bool) {
        workshop_controls::controls(ui);
        let model = &self.doc.model;
        let set = &mut self.doc.drawings;
        match section {
            Section::Sheets => {
                let mut remove = None;
                let query = self.prefs.sheet_filter.trim().to_lowercase();
                for (i, sheet) in set.sheets.iter_mut().enumerate() {
                    if !query.is_empty() && !title(sheet, model).to_lowercase().contains(&query) {
                        continue;
                    }
                    let selected = i == self.prefs.current;
                    let colors = Palette::for_ui(ui);
                    egui::Frame::new()
                        .fill(if selected {
                            ControlPalette::for_ui(ui).subtle
                        } else {
                            Color32::TRANSPARENT
                        })
                        .corner_radius(10)
                        .inner_margin(6)
                        .show(ui, |ui| {
                            let width = ui.available_width();
                            let paper = settings(sheet, self.prefs).paper_mm();
                            let (r, resp) = ui.allocate_exact_size(
                                egui::vec2(width, width * (paper[1] / paper[0]) as f32),
                                Sense::click(),
                            );
                            if ui.is_rect_visible(r) {
                                self.visible.push(i);
                                ui.painter().rect_filled(r, 3, Color32::WHITE);
                                if let Some(Some(tex)) = self.thumbnails.pages.get(&i) {
                                    ui.painter().image(
                                        tex.id(),
                                        r.shrink(4.),
                                        Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
                                        Color32::WHITE,
                                    );
                                }
                                ui.painter().rect_stroke(
                                    r,
                                    3,
                                    Stroke::new(
                                        1.,
                                        if selected {
                                            colors.accent
                                        } else {
                                            colors.border
                                        },
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            if resp.accessible_name(title(sheet, model)).clicked() {
                                self.prefs.current = i;
                            }
                            let name = title(sheet, model).to_owned();
                            ui.allocate_ui_with_layout(
                                egui::vec2(width, 32.),
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if BenchUpApp::icon_button(
                                        ui, "delete", &tr!("tag_menu.delete", name), true, colors.ink,
                                    ) {
                                        remove = Some(i);
                                    }
                                    ui.control_checkbox(&mut sheet.included, "")
                                        .accessible_name(format!("{} · {name}", tr!("drawings.include")))
                                        .on_hover_text(tr!("drawings.include"));
                                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                        ui.label(RichText::new((i + 1).to_string()).weak());
                                        let response = ui.add(egui::Label::new(&name)
                                            .selectable(false).truncate().sense(Sense::click()));
                                        response.widget_info(|| egui::WidgetInfo::selected(
                                            egui::Role::RadioButton, ui.is_enabled(), selected, &name,
                                        ));
                                        ControlPalette::for_ui(ui).paint_focus(ui, &response, 3);
                                        if response.clicked() {
                                            self.prefs.current = i;
                                        }
                                    });
                                },
                            );
                        });
                }
                if let Some(index) = remove {
                    set.sheets.remove(index);
                    if index < self.prefs.current {
                        self.prefs.current -= 1;
                    }
                    self.prefs.current = self.prefs.current.min(set.sheets.len().saturating_sub(1));
                }
            }
            Section::Views => {
                if let Some(sheet) = set.sheets.get_mut(self.prefs.current) {
                    let hint = if sheet.exploded {
                        tr!("drawings.exploded")
                    } else {
                        sheet
                            .object
                            .and_then(|id| model.objects.get(&id))
                            .map_or(tr!("drawings.assembly"), |o| o.name.as_str())
                    };
                    ui.add(
                        egui::TextEdit::singleline(&mut sheet.title)
                            .hint_text(hint)
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(10, 6)),
                    )
                    .accessible_name(tr!("drawings.this_sheet"));
                    ui.label(RichText::new(tr!("screenshot_dialog.views")).weak());
                    use crate::inspector_table::{Column, InspectorTable};
                    let mut table =
                        InspectorTable::new(ui.available_width(), [Column::flex(1.); 2]);
                    for row in 0..2 {
                        table.row(ui, ("projection", row), |col, ui| {
                            let index = row * 2 + col;
                            ui.control_checkbox(
                                &mut sheet.views[index],
                                screenshots::view_labels()[VIEWS[index]],
                            );
                        });
                    }
                    ui.separator();
                    ui.label(RichText::new(tr!("tools.scale")).small().weak());
                    workshop_controls::group(ui, |ui| {
                        ui.selectable_value(&mut sheet.scale, None, tr!("drawings.fit"));
                        for n in [2, 5, 10] {
                            ui.selectable_value(&mut sheet.scale, Some(n), format!("1:{n}"));
                        }
                        let label = match sheet.scale {
                            Some(n) if ![2, 5, 10].contains(&n) => format!("1:{n}"),
                            _ => "…".to_owned(),
                        };
                        ui.menu_button(label, |ui| {
                            for n in [1, 20, 50, 100] {
                                if ui
                                    .selectable_value(
                                        &mut sheet.scale,
                                        Some(n),
                                        format!("1:{n}"),
                                    )
                                    .clicked()
                                {
                                    ui.close();
                                }
                            }
                        })
                        .response
                        .accessible_name(tr!("tools.scale"));
                    });
                    if !sheet.exploded {
                        ui.control_checkbox(&mut sheet.dimensions, tr!("sidebar.dimensions"));
                    }
                    ui.control_checkbox(&mut sheet.back_edges, tr!("sidebar.back_edges"));
                }
            }
            Section::Set => {
                ui.label(
                    RichText::new(tr!("screenshot_dialog.paper_size"))
                        .small()
                        .weak(),
                );
                workshop_controls::group(ui, |ui| {
                    for (p, name) in [
                        (Paper::A4, "A4"),
                        (Paper::A3, "A3"),
                        (Paper::Letter, tr!("drawings.letter")),
                        (Paper::Tabloid, tr!("drawings.tabloid")),
                    ] {
                        ui.selectable_value(&mut self.prefs.paper, p, name);
                    }
                    let label = match self.prefs.paper {
                        Paper::A5 | Paper::Legal => self.prefs.paper.label(),
                        _ => "…",
                    };
                    ui.menu_button(label, |ui| {
                        for p in [Paper::A5, Paper::Legal] {
                            if ui
                                .selectable_value(&mut self.prefs.paper, p, p.label())
                                .clicked()
                            {
                                ui.close();
                            }
                        }
                    })
                    .response
                    .accessible_name(tr!("screenshot_dialog.paper_size"));
                });
                workshop_controls::group(ui, |ui| {
                    ui.selectable_value(
                        &mut self.prefs.landscape,
                        true,
                        tr!("screenshot_dialog.landscape"),
                    );
                    ui.selectable_value(
                        &mut self.prefs.landscape,
                        false,
                        tr!("screenshot_dialog.portrait"),
                    );
                });
                crate::inspector_table::inspector_field(
                    ui,
                    "drawings/units",
                    tr!("drawings.units"),
                    |ui| {
                        crate::theme::select_box("drawings/units")
                            .width(ui.available_width())
                            .selected_text(
                                self.prefs
                                    .units
                                    .map_or(tr!("drawings.project_units"), |u| u.label()),
                            )
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.prefs.units,
                                    None,
                                    tr!("drawings.project_units"),
                                );
                                for unit in benchup_core::LengthUnit::ALL {
                                    ui.selectable_value(
                                        &mut self.prefs.units,
                                        Some(*unit),
                                        unit.label(),
                                    );
                                }
                            })
                            .response
                    },
                );
                if matches!(
                    self.prefs.units,
                    Some(benchup_core::LengthUnit::Inches | benchup_core::LengthUnit::Feet)
                ) {
                    workshop_controls::group(ui, |ui| {
                        for format in benchup_core::LengthFormat::ALL {
                            ui.selectable_value(&mut self.prefs.fraction, *format, format.label());
                        }
                    });
                }
            }
            Section::TitleBlock => {
                for (label, field) in [
                    (tr!("drawings.designer"), &mut set.designer),
                    (tr!("drawings.client"), &mut set.client),
                    (tr!("drawings.revision"), &mut set.revision),
                ] {
                    crate::inspector_table::inspector_field(
                        ui,
                        ("title_block", label),
                        label,
                        |ui| {
                            ui.add(
                                egui::TextEdit::singleline(field)
                                    .margin(egui::Margin::symmetric(9, 6))
                                    .desired_width(f32::INFINITY),
                            )
                            .accessible_name(label)
                        },
                    );
                }
            }
        }
    }
}

fn drawing_units(doc: &Document, prefs: &Preferences) -> benchup_core::UnitSettings {
    let mut units = doc.display.units;
    if let Some(unit) = prefs.units {
        units.length = unit;
        units.length_format = prefs.fraction;
    }
    units
}

#[derive(Clone)]
struct Scene {
    name: String,
    display: benchup_core::DisplaySettings,
    model: std::sync::Arc<Model>,
}

fn source(
    doc: &Scene,
    sheet: &DrawingSheet,
    units: benchup_core::UnitSettings,
) -> Result<Document, String> {
    let mut model = if sheet.exploded {
        doc.model
            .exploded_drawing()
            .ok_or(tr!("drawings.explode_needs_parts"))?
    } else if let Some(id) = sheet.object {
        if doc.model.is_hidden(id) {
            return Err(tr!("interchange.there_is_no_visible_geometry_to_export").into());
        }
        if !doc.model.objects.contains_key(&id) {
            return Err(tr!("drawings.missing").into());
        }
        doc.model.copy_entities(&BTreeSet::from([id]))
    } else {
        (*doc.model).clone()
    };
    model.edit_context = None;
    if !sheet.dimensions {
        model.dimensions.clear();
    }
    let mut display = doc.display.clone();
    display.units = units;
    display.background = [255; 3];
    display.face_style = benchup_core::FaceStyle::HiddenLine;
    display.back_edges = sheet.back_edges;
    display.dimensions = sheet.dimensions && !sheet.exploded;
    display.edges = true;
    display.grain_direction = false;
    display.x_ray = false;
    display.hidden_geometry = false;
    display.hidden_objects = false;
    display.shadows = false;
    display.ground_shadow = false;
    Ok(Document {
        name: doc.name.clone(),
        model,
        display,
        ..Default::default()
    })
}

/// Group leaf parts by their printed description, dimensions and material.
pub(super) fn sheet_parts(
    model: &Model,
    units: benchup_core::UnitSettings,
) -> Vec<(String, String, String, usize)> {
    let mut rows = BTreeMap::new();
    for (&id, object) in &model.objects {
        if model.is_hidden(id) || !object.entities.iter().any(|e| model.faces.contains_key(e)) {
            continue;
        }
        let dimensions = model
            .joinery_frame(id)
            .ok()
            .and_then(|frame| frame.bounds(model, id))
            .map(|(lo, hi)| {
                let mut dims = (hi - lo).to_array();
                dims.sort_by(|a, b| b.total_cmp(a));
                dims.map(|v| units.format_length(v)).join(" × ")
            })
            .unwrap_or_default();
        let material = model
            .object_stock_material(object)
            .map_or_else(String::new, |m| m.name.clone());
        *rows
            .entry((object.name.clone(), dimensions, material))
            .or_insert(0) += 1;
    }
    rows.into_iter()
        .map(|((part, dim, material), qty)| (part, dim, material, qty))
        .collect()
}

pub(super) fn paint_parts(ui: &egui::Ui, rect: Rect, parts: &[(String, String, String, usize)]) {
    let ink = Color32::from_rgb(41, 46, 48);
    let left = rect.left() + 16.;
    let right = rect.right() - 16.;
    let width = right - left;
    let mut y = rect.top() + rect.height() * 0.64;
    let p = ui.painter();
    p.text(
        egui::pos2(left, y),
        Align2::LEFT_TOP,
        tr!("drawings.parts_schedule").to_uppercase(),
        FontId::proportional(13.),
        ink,
    );
    y += 23.;
    let xs = [
        left,
        left + width * 0.31,
        left + width * 0.41,
        left + width * 0.77,
        right,
    ];
    let row = |y: f32, values: [&str; 4]| {
        p.hline(left..=right, y, Stroke::new(0.7, Color32::GRAY));
        for (i, value) in values.iter().enumerate() {
            let cell =
                Rect::from_min_max(egui::pos2(xs[i], y), egui::pos2(xs[i + 1] - 3., y + 19.));
            p.with_clip_rect(cell.intersect(p.clip_rect())).text(
                cell.left_center(),
                Align2::LEFT_CENTER,
                *value,
                FontId::proportional(11.),
                ink,
            );
        }
    };
    row(
        y,
        [
            tr!("cutting_view.parts"),
            tr!("cutting_plan.qty"),
            tr!("sidebar.dimensions"),
            tr!("sidebar.materials"),
        ],
    );
    y += 19.;
    let limit = (((rect.bottom() - y - 24.) / 19.).floor() as usize).min(parts.len());
    for (name, dimensions, material, count) in &parts[..limit] {
        row(y, [name, &count.to_string(), dimensions, material]);
        y += 19.;
    }
    if limit < parts.len() {
        p.text(
            egui::pos2(left, y + 3.),
            Align2::LEFT_TOP,
            format!("+{}", parts.len() - limit),
            FontId::proportional(11.),
            ink,
        );
    }
}

/// Two paper-space dimension strings per orthographic capture. Project only
/// the eight extent corners; the scene itself stays in the retained GPU pass.
pub(super) fn paint_extents(
    ui: &egui::Ui,
    scene: Rect,
    camera: &Camera,
    (lo, hi): (DVec3, DVec3),
    units: benchup_core::UnitSettings,
) {
    let mut bounds = Rect::NOTHING;
    for x in [lo.x, hi.x] {
        for y in [lo.y, hi.y] {
            for z in [lo.z, hi.z] {
                if let Some(p) = camera.project(DVec3::new(x, y, z), dv(scene.size())) {
                    bounds.extend_with(scene.min + pv(p));
                }
            }
        }
    }
    // A fixed print scale can deliberately crop a large part. Never dimension
    // cropped endpoints as though they were the full part.
    if !bounds.is_finite() || !scene.expand(1.).contains_rect(bounds) {
        return;
    }
    let span = hi - lo;
    let ink = Color32::from_rgb(52, 68, 59);
    let stroke = Stroke::new(1.1, ink);
    let extension = Stroke::new(0.7, Color32::GRAY);
    let font = FontId::proportional(15.);
    let painter = ui.painter();
    let tick = egui::vec2(3., -3.);
    let width = span.dot(camera.right().abs());
    if width > 1e-7 {
        let y = bounds.bottom() + 15.;
        painter.hline(bounds.x_range(), y, stroke);
        for x in [bounds.left(), bounds.right()] {
            painter.vline(x, bounds.bottom() + 3. ..=y + 4., extension);
            let p = egui::pos2(x, y);
            painter.line_segment([p - tick, p + tick], stroke);
        }
        painter.text(
            egui::pos2(bounds.center().x, y + 3.),
            Align2::CENTER_TOP,
            units.format_length(width),
            font.clone(),
            ink,
        );
    }
    let height = span.dot(camera.up().abs());
    if height > 1e-7 {
        let x = bounds.right() + 15.;
        painter.vline(x, bounds.y_range(), stroke);
        for y in [bounds.top(), bounds.bottom()] {
            painter.hline(bounds.right() + 3. ..=x + 4., y, extension);
            let p = egui::pos2(x, y);
            painter.line_segment([p - tick, p + tick], stroke);
        }
        painter.text(
            egui::pos2(x + 5., bounds.center().y),
            Align2::LEFT_CENTER,
            units.format_length(height),
            font,
            ink,
        );
    }
}

impl BenchUpApp {
    pub(super) fn drawings_stage(&mut self, ui: &mut egui::Ui) {
        self.viewport = Rect::NOTHING;
        let ctx = ui.ctx().clone();
        self.drawings.preferences.current = self
            .drawings
            .preferences
            .current
            .min(self.doc.drawings.sheets.len().saturating_sub(1));
        let before = self.doc.drawings.clone();
        let mut widths = [self.left_inspector_width, self.inspector_width];
        let mut sections = Sections {
            visible: Vec::new(),
            thumbnails: &self.drawings.thumbnails,
            doc: &mut self.doc,
            prefs: &mut self.drawings.preferences,
            export: false,
            gpu: self.screenshot_gpu.is_some(),
            error: None,
        };
        self.drawings_sidebar
            .show_stage_sidebars(ui, &mut widths, 340., &mut sections);
        let visible = sections.visible;
        let export = sections.export;
        if let Some(error) = sections.error {
            self.project.error = Some(error);
        }
        [self.left_inspector_width, self.inspector_width] = widths;
        if self.doc.drawings != before {
            self.changed_without_geometry(&ctx);
        }
        if self.doc.drawings.sheets.is_empty() {
            self.drawings.clear_preview();
            self.drawings.thumbnails = SheetThumbnails::default();
            egui::CentralPanel::default().show(ui, |ui| {
                ui.centered_and_justified(|ui| ui.weak(tr!("drawings.no_sheets")));
            });
            return;
        }
        if ui.is_enabled() && !ui.ctx().egui_wants_keyboard_input() && !self.project.blocked() {
            let index = &mut self.drawings.preferences.current;
            ctx.input(|i| {
                if i.key_pressed(Key::ArrowLeft) {
                    *index = index.saturating_sub(1);
                }
                if i.key_pressed(Key::ArrowRight) {
                    *index = (*index + 1).min(self.doc.drawings.sheets.len().saturating_sub(1));
                }
            });
        }
        let revision = self.document_revision(&ctx);
        if self
            .drawings
            .geometry
            .as_ref()
            .is_none_or(|(stamp, _)| *stamp != revision)
        {
            let model = self.document_model.shared();
            // Evaluate joinery before isolating the part so that the mating board
            // is still present when the core computes its mortise or tenon.
            let model = if model.has_machining() {
                std::sync::Arc::new(model.evaluate_joinery().model)
            } else {
                model
            };
            self.drawings.geometry = Some((revision, model));
        }
        let scene = Scene {
            name: self.doc.name.clone(),
            model: self.drawings.geometry.as_ref().unwrap().1.clone(),
            display: self.doc.display.clone(),
        };
        self.drawings.thumbnails.update(
            &ctx,
            &scene,
            &self.doc.drawings.sheets,
            &self.drawings.preferences,
            drawing_units(&self.doc, &self.drawings.preferences),
            revision,
            &visible,
            self.screenshot_gpu.as_ref(),
        );
        if export {
            self.start_drawing_export(&ctx, scene.clone());
        }
        let prefs = &self.drawings.preferences;
        let sheet = &self.doc.drawings.sheets[prefs.current];
        let settings = settings(sheet, prefs);
        let key = PreviewKey {
            revision,
            settings: settings.clone(),
            sheet: DrawingSheet {
                included: true,
                ..sheet.clone()
            },
            display: self.doc.display.clone(),
            name: self.doc.name.clone(),
            language: benchup_core::i18n::current_language(),
            units: drawing_units(&self.doc, prefs),
        };
        if self.drawings.key.as_ref() != Some(&key) {
            self.drawings.clear_preview();
            self.drawings.key = Some(key);
            if settings.views.contains(&true) {
                let capture = self.screenshot_gpu.as_ref().ok_or_else(|| {
                    tr!("screenshot_dialog.a_compatible_gpu_renderer_is_required_for_screenshots")
                        .to_owned()
                }).and_then(|(device, queue)| {
                    let prepared = source(&scene, sheet, drawing_units(&self.doc, &self.drawings.preferences))?;
                    Capture::drawing(device, queue, &ctx, prepared, &settings, false, sheet.scale)
                });
                match capture {
                    Ok(capture) => self.drawings.capture = Some(capture),
                    Err(e) => self.drawings.error = Some(e),
                }
            }
        }
        if let Some(capture) = &mut self.drawings.capture {
            match capture.poll_sheet(&ctx) {
                Ok(Some(page)) => {
                    self.drawings.preview = Some(ctx.load_texture(
                        "drawing_sheet",
                        egui::ColorImage::from_rgba_unmultiplied(
                            [page.width() as usize, page.height() as usize],
                            page.as_raw(),
                        ),
                        egui::TextureOptions::LINEAR,
                    ));
                    self.drawings.capture = None;
                }
                Ok(None) => ctx.request_repaint_after(Duration::from_millis(16)),
                Err(e) => {
                    self.drawings.error = Some(e);
                    self.drawings.capture = None;
                }
            }
        }
        let colors = Palette::for_ui(ui);
        let desk = if ui.visuals().dark_mode {
            colors.canvas
        } else {
            Color32::from_rgb(232, 229, 224)
        };
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(desk).inner_margin(0))
            .show(ui, |ui| {
                workshop_controls::controls(ui);
                let index = self.drawings.preferences.current;
                let count = self.doc.drawings.sheets.len();
                egui::Frame::new()
                    .fill(Palette::sidebar_fill(ui))
                    .inner_margin(egui::Margin::symmetric(14, 8))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add_enabled(index > 0, egui::Button::new("‹"))
                                .accessible_name(tr!("drawings.previous"))
                                .on_hover_text(tr!("drawings.previous"))
                                .clicked()
                            {
                                self.drawings.preferences.current = index - 1;
                            }
                            ui.label(
                                RichText::new(format!(
                                    "{}/{}   {}",
                                    index + 1,
                                    count,
                                    title(sheet, &self.doc.model)
                                ))
                                .size(14.)
                                .strong(),
                            );
                            if ui
                                .add_enabled(index + 1 < count, egui::Button::new("›"))
                                .accessible_name(tr!("drawings.next"))
                                .on_hover_text(tr!("drawings.next"))
                                .clicked()
                            {
                                self.drawings.preferences.current = index + 1;
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let prefs = &mut self.drawings.preferences;
                                    if ui
                                        .add_enabled(prefs.zoom < 300., egui::Button::new("+"))
                                        .clicked()
                                    {
                                        prefs.zoom = (prefs.zoom + 25.).min(300.);
                                    }
                                    ui.label(format!("{:.0} %", prefs.zoom));
                                    if ui
                                        .add_enabled(prefs.zoom > 50., egui::Button::new("−"))
                                        .clicked()
                                    {
                                        prefs.zoom = (prefs.zoom - 25.).max(50.);
                                    }
                                    if ui
                                        .selectable_label(
                                            prefs.zoom == 100. && prefs.pan == Vec2::ZERO,
                                            tr!("drawings.fit"),
                                        )
                                        .clicked()
                                    {
                                        prefs.zoom = 100.;
                                        prefs.pan = Vec2::ZERO;
                                    }
                                },
                            );
                        });
                    });
                if let Some(error) = &self.drawings.error {
                    ui.label(error);
                }
                let sheets = &self.doc.drawings.sheets;
                let footer = if sheet.included {
                    caption(
                        sheet,
                        &self.doc.model,
                        &self.doc.drawings,
                        sheets[..=index].iter().filter(|s| s.included).count(),
                        sheets.iter().filter(|s| s.included).count(),
                    )
                } else {
                    tr!("drawings.excluded").into()
                };
                let (canvas, response) = ui.allocate_exact_size(ui.available_size(), Sense::drag());
                let fit = screenshot_dialog::preview_paper_rect(canvas, &settings);
                let prefs = &mut self.drawings.preferences;
                if response.hovered() && let Some(cursor) = response.hover_pos() {
                    let scroll = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta).y);
                    let speed = self.general_settings.mouse_zoom_speed() as f32;
                    prefs.zoom_at(cursor - canvas.center(), fit.size(), scroll * speed);
                }
                let dragging = response.dragged_by(egui::PointerButton::Primary);
                let delta = if dragging {
                    response.drag_delta()
                } else {
                    Vec2::ZERO
                };
                response.on_hover_cursor(if dragging {
                    egui::CursorIcon::Grabbing
                } else {
                    egui::CursorIcon::Grab
                });
                let paper = prefs.paper_rect(canvas, fit.size(), delta);
                screenshot_dialog::paint_paper(
                    ui,
                    canvas,
                    paper,
                    &settings,
                    self.drawings.preview.as_ref(),
                    self.drawings.capture.is_some(),
                    false,
                    &self.doc.name,
                    tr!("app.main_section.drawings"),
                    &footer,
                );
            });
    }
}

struct Export {
    scene: Scene,
    units: benchup_core::UnitSettings,
    sheets: Vec<DrawingSheet>,
    pages: Vec<screenshots::PdfImage>,
    captions: Vec<String>,
    capture: Option<Capture>,
    prefs: Preferences,
    sender: std::sync::mpsc::Sender<Result<project_files::Outcome, String>>,
}

impl BenchUpApp {
    fn start_drawing_export(&mut self, ctx: &egui::Context, scene: Scene) {
        if self.project.blocked() {
            return;
        }
        let sheets: Vec<_> = self
            .doc
            .drawings
            .sheets
            .iter()
            .filter(|s| s.included)
            .cloned()
            .collect();
        if sheets.is_empty() {
            return;
        }
        let prefs = self.drawings.preferences.clone();
        let captions = sheets
            .iter()
            .enumerate()
            .map(|(i, s)| caption(s, &self.doc.model, &self.doc.drawings, i + 1, sheets.len()))
            .collect();
        let (sender, receiver) = std::sync::mpsc::channel();
        self.project.operation = projects::Operation::DrawingsPdf;
        self.project.pending = Some(receiver);
        self.drawings.export = Some(Export {
            scene,
            units: drawing_units(&self.doc, &prefs),
            sheets,
            pages: Vec::new(),
            captions,
            capture: None,
            prefs,
            sender,
        });
        ctx.request_repaint();
    }
    pub(super) fn poll_drawing_export(&mut self, ctx: &egui::Context) {
        let Some(mut job) = self.drawings.export.take() else {
            return;
        };
        let sheet = &job.sheets[job.pages.len()];
        let settings = settings(sheet, &job.prefs);
        let result = (|| {
            if job.capture.is_none() {
                let (device, queue) = self.screenshot_gpu.as_ref().ok_or(tr!(
                    "screenshot_dialog.a_compatible_gpu_renderer_is_required_for_screenshots"
                ))?;
                job.capture = Some(Capture::drawing(
                    device,
                    queue,
                    ctx,
                    source(&job.scene, sheet, job.units)?,
                    &settings,
                    true,
                    sheet.scale,
                )?);
            }
            job.capture.as_mut().unwrap().poll_sheet(ctx)
        })();
        match result {
            Err(error) => {
                let _ = job.sender.send(Err(error));
                return;
            }
            Ok(Some(page)) => {
                job.pages
                    .push(screenshots::PdfImage::encode(&page, job.pages.len()));
                job.capture = None;
            }
            Ok(None) => {}
        }
        if job.pages.len() < job.sheets.len() {
            self.drawings.export = Some(job);
            ctx.request_repaint_after(Duration::from_millis(16));
        } else {
            let name = job.scene.name;
            let finish = move || {
                let report = tr!("app.main_section.drawings");
                let bytes = screenshots::pdf_book(
                    settings.paper_mm(),
                    job.pages,
                    &name,
                    report,
                    &job.captions,
                );
                #[cfg(not(target_arch = "wasm32"))]
                {
                    project_files::save_named_pdf(
                        report,
                        &tr!("project_files.report_name", name = name, suffix = report),
                        &bytes,
                    )
                }
                #[cfg(target_arch = "wasm32")]
                {
                    project_files::download_pdf(
                        &tr!("project_files.report_name", name = name, suffix = report),
                        &bytes,
                    )
                }
            };
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.project.pending = Some(project_files::run(ctx, finish));
            }
            #[cfg(target_arch = "wasm32")]
            {
                let _ = job.sender.send(finish());
                ctx.request_repaint();
            }
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn drawings_canvas_anchors_zoom_and_restores_framing() {
        let mut prefs: Preferences = serde_json::from_str(r#"{"zoom":125}"#).unwrap();
        let canvas = Rect::from_min_size(Pos2::ZERO, egui::vec2(640., 480.));
        let fit = egui::vec2(608., 430.);
        let cursor = egui::pos2(470., 200.);
        let initial = prefs.paper_rect(canvas, fit, egui::vec2(15., -30.));
        let point = (cursor - initial.min) / initial.size();
        prefs.zoom_at(cursor - canvas.center(), fit, 80.);
        let zoomed = prefs.paper_rect(canvas, fit, Vec2::ZERO);
        assert!(zoomed.width() > initial.width());
        assert!((zoomed.min + point * zoomed.size()).distance(cursor) < 0.001);
        prefs.zoom_at(cursor - canvas.center(), fit, -80.);
        let restored = prefs.paper_rect(canvas, fit, Vec2::ZERO);
        assert!(initial.min.distance(restored.min) < 0.001);
        let delta = egui::vec2(40., -25.);
        let dragged = prefs.paper_rect(canvas, fit, delta);
        assert!(dragged.min.distance(restored.min + delta) < 0.001);
        assert_eq!(prefs, serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap());
        let extreme = prefs.paper_rect(canvas, fit, Vec2::splat(10000.));
        assert!(extreme.intersect(canvas).size().min_elem() >= 31.99);
    }

    #[test]
    fn drawings_preserve_part_sheets_in_project_and_checkpoint() {
        let mut doc = Document::default();
        let edge = doc.model.add_edge(DVec3::ZERO, DVec3::X).unwrap();
        let part = doc
            .model
            .make_object(&BTreeSet::from([edge]), false, "Stile")
            .unwrap();
        doc.model.add_edge(DVec3::Y, DVec3::Y * 2.).unwrap();
        let sheet = DrawingSheet {
            title: "Stile detail".into(),
            object: Some(part),
            views: [false, true, false, false],
            scale: Some(10),
            ..Default::default()
        };
        doc.drawings.sheets.push(sheet.clone());
        doc.drawings.designer = "Léa".into();
        let bytes = project_files::encode(&serde_json::to_string(&doc).unwrap()).unwrap();
        assert_eq!(
            project_files::decode(&bytes).unwrap().drawings,
            doc.drawings
        );
        let checkpoint = serde_json::to_value(doc.checkpoint(&doc.model, &doc.history)).unwrap();
        assert_eq!(checkpoint["metadata"]["drawings"]["designer"], "Léa");
        let legacy = {
            let mut json = serde_json::to_value(&doc).unwrap();
            json.as_object_mut().unwrap().remove("drawings");
            json
        };
        assert_eq!(
            serde_json::from_value::<Document>(legacy).unwrap().drawings,
            DrawingSet::default()
        );
        let scene = Scene {
            name: doc.name.clone(),
            display: doc.display.clone(),
            model: std::sync::Arc::new(doc.model.clone()),
        };
        let isolated = source(&scene, &sheet, doc.display.units).unwrap();
        assert_eq!(isolated.model.edges.len(), 1);
        assert!(isolated.model.dimensions.is_empty());
        assert!(doc.model.dimensions.is_empty());
        assert_eq!(
            settings(&sheet, &Preferences::default()).selected(),
            vec![2]
        );
        assert!(
            source(
                &scene,
                &DrawingSheet {
                    object: Some(u64::MAX),
                    ..sheet
                },
                doc.display.units
            )
            .is_err()
        );
    }

    #[test]
    #[ignore = "Requires a GPU adapter; samples visible creases in the sheet preview and PDF raster"]
    fn drawing_plateau_edges_are_continuous() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let ctx = egui::Context::default();
        apply(&ctx);
        let doc =
            project_files::decode(include_bytes!("../../../assets/start/hall-bench.bup")).unwrap();
        let units = doc.display.units;
        let scene = Scene {
            name: doc.name,
            model: std::sync::Arc::new(doc.model),
            display: doc.display,
        };
        let sheet = DrawingSheet::default();
        let settings = settings(&sheet, &Preferences::default());
        let drawing = source(&scene, &sheet, units).unwrap();
        let points = screenshots::visible_points(&drawing.model);
        let (lo, hi) = points.iter().fold((points[0], points[0]), |(lo, hi), p| {
            (lo.min(*p), hi.max(*p))
        });
        // The top of this bench occupies the full XY bounds. All four edges
        // of its upper rectangle must be visible in an isometric drawing.
        let corners = [
            DVec3::new(lo.x, lo.y, hi.z),
            DVec3::new(hi.x, lo.y, hi.z),
            hi,
            DVec3::new(lo.x, hi.y, hi.z),
        ];
        for export in [false, true] {
            let mut capture = Capture::drawing(
                &device,
                &queue,
                &ctx,
                drawing.clone(),
                &settings,
                export,
                None,
            )
            .unwrap();
            device
                .poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: Some(Duration::from_secs(30)),
                })
                .unwrap();
            let page = capture.poll_sheet(&ctx).unwrap().unwrap();
            let scale = page.width() as f32 / settings.pixels()[0] as f32 * settings.dpi as f32 / 96.;
            let column = page.width() * 55 / 100;
            let size = egui::vec2((page.width() - column) as f32, page.height() as f32) / scale;
            let view = Rect::from_min_max(
                egui::pos2(16., 36.),
                egui::pos2(size.x - 16., size.y * 0.60),
            );
            let camera = screenshots::fitted_camera(
                &points,
                &drawing.camera,
                7,
                [view.width() as u32, view.height() as u32],
            );
            let pixel = |p| {
                (view.min + pv(camera.project(p, dv(view.size())).unwrap())).to_vec2() * scale
                    + egui::vec2(column as f32, 0.)
            };
            let has_ink = |p: egui::Vec2| {
                let x = p.x.floor() as u32;
                let y = p.y.floor() as u32;
                (y - 1..=y + 1).any(|y| (x - 1..=x + 1).any(|x| {
                    let [r, _, _, a] = page.get_pixel(x, y).0;
                    (255 - u16::from(r)) * u16::from(a) / 255 > 38
                }))
            };
            for i in 0..4 {
                let visible = (1..100).filter(|&n| {
                    has_ink(pixel(corners[i].lerp(corners[(i + 1) % 4], n as f64 / 100.)))
                }).count();
                assert!(visible >= 96, "export={export}, edge={i}, visible={visible}/99");
            }
            // The underside of the 25 mm top along the back edge is concealed
            // by the top face. Giving all edges priority over faces would also
            // make this line visible.
            for n in 20..80 {
                let p = corners[2].lerp(corners[3], n as f64 / 100.) - DVec3::Z * 0.025;
                assert!(!has_ink(pixel(p)), "export={export}, rear edge visible at {p:?}");
            }
        }
    }

    #[test]
    #[ignore = "Requires hardware GPU; renders the project and a part sheet through the print path"]
    fn drawings_gpu_pdf() {
        use eframe::wgpu;
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        eprintln!("Drawings GPU: {:?}", adapter.get_info());
        assert_ne!(adapter.get_info().device_type, wgpu::DeviceType::Cpu);
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let ctx = egui::Context::default();
        apply(&ctx);
        let bytes = std::env::var_os("BENCHUP_DRAWINGS_QA_PROJECT")
            .map(|path| std::fs::read(path).unwrap())
            .unwrap_or_else(|| include_bytes!("../../../assets/examples/Example.bup").to_vec());
        let mut doc = project_files::decode(&bytes).unwrap();
        doc.drawings.designer = "Léa".into();
        doc.drawings.revision = "B".into();
        let id = doc
            .model
            .objects
            .values()
            .find(|o| {
                !doc.model.is_hidden(o.id)
                    && o.entities.iter().any(|id| doc.model.faces.contains_key(id))
            })
            .unwrap()
            .id;
        doc.drawings.sheets.push(DrawingSheet {
            object: Some(id),
            ..Default::default()
        });
        let model = if doc.model.has_machining() {
            doc.model.evaluate_joinery().model
        } else {
            doc.model
        };
        let scene = Scene {
            name: doc.name.clone(),
            display: doc.display.clone(),
            model: std::sync::Arc::new(model),
        };
        let prefs = Preferences {
            units: Some(benchup_core::LengthUnit::Millimeters),
            ..Default::default()
        };
        let mut pages = Vec::new();
        let mut captions = Vec::new();
        for (i, sheet) in doc.drawings.sheets.iter().enumerate() {
            let settings = settings(sheet, &prefs);
            let units = benchup_core::UnitSettings {
                length: benchup_core::LengthUnit::Millimeters,
                ..Default::default()
            };
            let prepared = source(&scene, sheet, units).unwrap();
            let mut capture = Capture::drawing(
                &device,
                &queue,
                &ctx,
                prepared,
                &settings,
                true,
                sheet.scale,
            )
            .unwrap();
            device
                .poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: Some(Duration::from_secs(60)),
                })
                .unwrap();
            let page = capture.poll_sheet(&ctx).unwrap().unwrap();
            assert!(page.pixels().filter(|p| p[3] > 0).count() > 1000);
            pages.push(page);
            captions.push(caption(
                sheet,
                &scene.model,
                &doc.drawings,
                i + 1,
                doc.drawings.sheets.len(),
            ));
        }
        let settings = settings(&doc.drawings.sheets[0], &prefs);
        let pdf = screenshots::pdf_pages(
            settings.paper_mm(),
            &pages,
            &doc.name,
            tr!("app.main_section.drawings"),
            &captions,
        );
        let raw = String::from_utf8_lossy(&pdf);
        assert_eq!(raw.matches("/Type /Page ").count(), pages.len());
        assert_eq!(raw.matches("/Logo Do").count(), pages.len());
        if let Some(dir) = std::env::var_os("BENCHUP_PDF_QA_DIR") {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(std::path::Path::new(&dir).join("drawings.pdf"), pdf).unwrap();
        }
    }
}
