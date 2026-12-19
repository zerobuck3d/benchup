//! The existing time and cost report, scoped by Estimate's own Parts selection.
use super::*;
use sidebar::{
    DockSection, InspectorHeaderAction, InspectorSection, InspectorSide, SectionContents,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Section {
    Parts,
    Materials,
    Pricing,
    Quote,
    Totals,
    Breakdown,
}

impl Section {
    fn inspector(self) -> Option<InspectorSection> {
        match self {
            Self::Parts => Some(InspectorSection::Outliner),
            Self::Materials => Some(InspectorSection::MaterialEstimate),
            _ => None,
        }
    }
}

impl DockSection for Section {
    type Visibility = bool;
    const SECTIONS: &'static [Self] = &[
        Self::Parts,
        Self::Materials,
        Self::Pricing,
        Self::Quote,
        Self::Totals,
        Self::Breakdown,
    ];
    const ID_SALT: &'static str = "estimate_stage";

    fn index(self) -> usize {
        self as usize
    }

    fn key(self) -> &'static str {
        match self {
            Self::Parts => "estimate_stage/parts",
            Self::Materials => "estimate_stage/materials",
            Self::Pricing => "estimate_stage/pricing",
            Self::Quote => "estimate_stage/quote_options",
            Self::Totals => "estimate_stage/totals",
            Self::Breakdown => "estimate_stage/breakdown",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Pricing => tr!("estimate_page.pricing"),
            Self::Quote => tr!("estimate_page.quote"),
            Self::Totals => tr!("quote.totals"),
            Self::Breakdown => tr!("estimate_page.breakdown"),
            _ => DockSection::title(self.inspector().unwrap()),
        }
    }

    fn default_open(self) -> bool {
        true
    }

    fn default_side(self) -> InspectorSide {
        match self {
            Self::Parts | Self::Breakdown => InspectorSide::Left,
            _ => InspectorSide::Right,
        }
    }

    fn visible(self, quote: bool) -> bool {
        match self {
            Self::Parts => true,
            Self::Materials => !quote,
            _ => quote,
        }
    }

    fn scroll_key(side: InspectorSide) -> &'static str {
        match side {
            InspectorSide::Left => "estimate_stage/left",
            InspectorSide::Right => "estimate_stage/right",
        }
    }

    fn header_action(self) -> InspectorHeaderAction {
        self.inspector()
            .map_or(InspectorHeaderAction::None, |s| s.header_action())
    }

    fn flush_body(self) -> bool {
        self.inspector().is_some_and(|s| s.flush_body())
    }
}

struct Sections<'a>(&'a mut BenchUpApp);

impl SectionContents<Section> for Sections<'_> {
    fn stage_visibility(&self) -> bool {
        self.0.estimate_quote
    }

    fn sidebar_list(&self, section: Section) -> Option<sidebar::SidebarList<Self>> {
        (section == Section::Parts).then(|| {
            sidebar::SidebarList::new(
                section,
                self.0.doc.model.objects.len(),
                |host: &mut Self| host.0.parts_search_input(),
            )
        })
    }

    fn section_contents(&mut self, ui: &mut egui::Ui, section: Section, fill_pane: bool) {
        if let Some(inspector) = section.inspector() {
            self.0.section_contents(ui, inspector, fill_pane);
        } else {
            self.0.quote_sidebar(ui, section);
        }
    }

    fn has_footer(&self, side: InspectorSide) -> bool {
        side == InspectorSide::Right
    }

    fn section_footer(&mut self, ui: &mut egui::Ui, _side: InspectorSide) {
        if workshop_controls::export_pdf_button(
            ui,
            !self.0.project.blocked() && (!self.0.estimate_quote || self.0.quote_export_ready()),
        )
        .clicked()
        {
            if self.0.estimate_quote {
                self.0.export_quote(ui.ctx());
            } else {
                self.0.export_time_estimates(ui.ctx());
            }
        }
    }

    fn section_header_action(&mut self, ui: &mut egui::Ui, section: Section, rect: Rect) {
        if let Some(inspector) = section.inspector() {
            self.0.section_header_action(ui, inspector, rect);
        }
    }
}

impl BenchUpApp {
    pub(super) fn estimate_stage(&mut self, ui: &mut egui::Ui) {
        self.viewport = Rect::NOTHING;
        if self.estimate_quote {
            self.prepare_quote_image(ui.ctx());
        }
        let mut layout = std::mem::take(&mut self.estimate_sidebar);
        let mut widths = [self.left_inspector_width, self.inspector_width];
        layout.show_stage_sidebars(ui, &mut widths, 360., &mut Sections(self));
        self.estimate_sidebar = layout;
        [self.left_inspector_width, self.inspector_width] = widths;

        self.estimate_dashboard(ui);
    }
}
