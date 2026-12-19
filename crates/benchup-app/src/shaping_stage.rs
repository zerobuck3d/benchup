use super::*;
use sidebar::{
    DockSection, InspectorHeaderAction, InspectorSection, InspectorSide, SectionContents,
};

pub(super) const ROUTES_SEARCH_ID: &str = "shaping_stage/search";

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ShapingSection {
    Routes,
    Outliner,
    Tools,
    Editor,
    Estimate,
    History,
    CrossSection,
}

impl DockSection for ShapingSection {
    type Visibility = ();
    const SECTIONS: &'static [Self] = &[
        Self::Routes,
        Self::Outliner,
        Self::Tools,
        Self::Editor,
        Self::Estimate,
        Self::History,
        Self::CrossSection,
    ];
    const ID_SALT: &'static str = "shaping_stage";

    fn index(self) -> usize {
        self as usize
    }

    fn key(self) -> &'static str {
        match self {
            Self::Routes => "shaping/routes",
            Self::Outliner => "shaping/outliner",
            Self::Tools => "shaping/tools",
            Self::Editor => "shaping/editor",
            Self::Estimate => "shaping/estimate",
            Self::History => "shaping/history",
            Self::CrossSection => "shaping/cross_section",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Routes => tr!("app.main_section.shaping"),
            Self::Outliner => tr!("sidebar.outliner"),
            Self::Tools => tr!("app.tools"),
            Self::Editor => tr!("router.router"),
            Self::Estimate => tr!("time_estimates.router_whole_project"),
            Self::History => tr!("sidebar.history"),
            Self::CrossSection => tr!("view_controls.sections"),
        }
    }

    // Keep hidden sections in saved layouts so existing splits and section order survive.
    fn visible(self, _: ()) -> bool {
        !matches!(self, Self::Outliner | Self::Tools | Self::History | Self::CrossSection)
    }

    fn default_open(self) -> bool {
        matches!(
            self,
            Self::Editor | Self::Routes | Self::Estimate
        )
    }

    fn default_side(self) -> InspectorSide {
        match self {
            Self::Routes | Self::Outliner => InspectorSide::Left,
            _ => InspectorSide::Right,
        }
    }

    fn scroll_key(side: InspectorSide) -> &'static str {
        match side {
            InspectorSide::Left => "shaping/left",
            InspectorSide::Right => "shaping/right",
        }
    }

    fn header_action(self) -> InspectorHeaderAction {
        if self == Self::Outliner {
            InspectorSection::Outliner.header_action()
        } else {
            InspectorHeaderAction::None
        }
    }

    fn flush_body(self) -> bool {
        self == Self::Outliner
    }
}

impl SectionContents<ShapingSection> for BenchUpApp {
    fn sidebar_list(&self, section: ShapingSection) -> Option<sidebar::SidebarList<Self>> {
        (section == ShapingSection::Routes).then(|| sidebar::SidebarList::new(
            section, self.doc.model.routes.len(), |app: &mut Self| sidebar::ListSearch::new(
                ROUTES_SEARCH_ID, tr!("shaping.search_routes"), &mut app.shaping_filter,
            ),
        ))
    }

    fn section_contents(&mut self, ui: &mut egui::Ui, section: ShapingSection, fill_pane: bool) {
        workshop_controls::controls(ui);
        match section {
            ShapingSection::Routes => self.shaping_routes(ui),
            ShapingSection::Outliner => self.outliner_rows(ui, fill_pane, None),
            ShapingSection::Editor => self.router_contents(ui),
            ShapingSection::Estimate => self.shaping_estimate_contents(ui),
            ShapingSection::History => self.history_contents(ui),
            ShapingSection::CrossSection => self.section_controls(ui),
            ShapingSection::Tools => {} // Retired, kept for saved layouts.
        }
    }


    fn section_header_action(&mut self, ui: &mut egui::Ui, section: ShapingSection, rect: Rect) {
        if section == ShapingSection::Outliner {
            self.section_header_action(ui, InspectorSection::Outliner, rect);
        }
    }

    fn take_scroll_request(&mut self, section: ShapingSection) -> bool {
        section == ShapingSection::Editor && std::mem::take(&mut self.router_editor.scroll_to)
    }
}

impl BenchUpApp {
    fn shaping_routes(&mut self, ui: &mut egui::Ui) {
        if self.doc.model.routes.is_empty() {
            if !self.shaping_filter.trim().is_empty() {
                ui.text_weak(tr!("shaping.no_matches"));
            } else if !self.model_has_list_geometry() {
                crate::empty_state::EmptyState::empty_parts().show(ui);
            } else {
                crate::empty_state::EmptyState::new(tr!("shaping.no_routes"), tr!("router.click_edges"))
                    .show_with_actions(ui, 1, |ui| {
                        if ui.button(tr!("sidebar.choose_edge")).clicked() {
                            self.set_tool(Tool::Router);
                            self.router.brush = false;
                        }
                    });
            }
            return;
        }
        let revision = self.document_revision(ui.ctx());
        let model = &self.doc.model;
        let entities = &mut self.outliner_cache.entities;
        entities.update_for_revision(model, revision);
        let query = self.shaping_filter.trim().to_lowercase();
        let mut matched = false;
        let mut picked = None;
        let mut groups = std::collections::BTreeMap::new();
        for (&id, settings) in &model.routes {
            let state = entities.get(id);
            let key = (
                entities.parent(id),
                entities.parent(id).is_none().then_some(id),
                settings.profile as u8,
                settings.width.to_bits(),
                settings.depth.to_bits(),
                settings.offset.to_bits(),
                settings.angle_degrees.to_bits(),
                settings.reverse,
                state.hidden,
                state.locked,
            );
            groups.entry(key).or_insert_with(BTreeSet::new).insert(id);
        }
        for edges in groups.into_values() {
            let id = *edges.first().unwrap();
            let settings = &model.routes[&id];
            let parent = entities.parent(id);
            let edge = if edges.len() == 1 {
                tr!("router.edge", id = id)
            } else {
                tr!("shaping.edge_count", count = edges.len())
            };
            let detail = parent
                .and_then(|parent| model.objects.get(&parent))
                .map_or_else(|| edge.clone(), |piece| format!("{} · {edge}", piece.name));
            let size = crate::cutting_plan::metric_length((settings.width * 10000.).round() as u64);
            let profile = format!("{} · {size}", settings.profile.label());
            if !query.is_empty()
                && !format!("{profile} {detail}")
                    .to_lowercase()
                    .contains(&query)
            {
                continue;
            }
            matched = true;
            let state = entities.get(id);
            let enabled = self.history_preview.is_none() && !state.hidden && !state.locked;
            let row = ui
                .add_enabled_ui(enabled, |ui| {
                    let row = workshop_controls::list_row(
                        ui,
                        "",
                        &profile,
                        &detail,
                        !self.selected.is_disjoint(&edges),
                    );
                    let icon = Rect::from_center_size(
                        egui::pos2(row.rect.left() + 19., row.rect.center().y),
                        Vec2::splat(15.),
                    );
                    icons::ui_tool(ui.painter(), icon, Tool::Router);
                    row
                })
                .inner;
            if row.clicked() {
                picked = Some((parent, edges));
            }
        }
        if !matched {
            ui.text_weak(tr!("shaping.no_matches"));
        }
        if let Some((parent, edges)) = picked {
            self.navigate_context(parent, ui.ctx());
            self.inspect_router_edges(edges, ui.ctx());
        }
    }

    pub(super) fn shaping_stage_sidebars(&mut self, ui: &mut egui::Ui) {
        self.reveal_router_section(ui.ctx());
        if self.inspector {
            let mut layout = std::mem::take(&mut self.shaping_sidebar);
            let mut widths = [self.left_inspector_width, self.inspector_width];
            layout.show_stage_sidebars(ui, &mut widths, 300., self);
            self.shaping_sidebar = layout;
            [self.left_inspector_width, self.inspector_width] = widths;
        }
    }
}
