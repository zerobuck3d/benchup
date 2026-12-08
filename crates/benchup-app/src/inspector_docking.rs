//! Persistent, nested split areas for inspector sections. A center drop joins
//! the hovered stack; a drop within 15 points inside an edge splits that area.
use benchup_core::tr;
use super::*;

const SNAP_RANGE: f32 = 15.;
const DIVIDER: f32 = 6.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in super::super) enum InspectorSide {
    Left,
    Right,
}

impl InspectorSide {
    fn other(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }

    fn scroll_key(self) -> &'static str {
        match self {
            Self::Left => "inspector_left",
            Self::Right => "sidebar_right",
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) enum DockLayout {
    Stack {
        id: u64,
        sections: Vec<InspectorSection>,
    },
    Split {
        id: u64,
        horizontal: bool,
        ratio: f32,
        first: Box<Self>,
        second: Box<Self>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Top,
    Right,
    Bottom,
    Left,
    Center,
}

#[derive(Clone)]
struct Pane {
    id: u64,
    rect: Rect,
    sections: Vec<InspectorSection>,
}

#[derive(Clone, Copy)]
struct DropTarget {
    pane: u64,
    side: Side,
    index: usize,
    preview: Rect,
}

// The inner edge band splits the area; the remaining interior joins the stack.
// At corners the closest edge wins. Drops outside the area cancel docking.
fn drop_target(rect: Rect, pointer: Pos2) -> Option<(Side, Rect)> {
    if !rect.contains(pointer) {
        return None;
    }
    let distances = [
        (pointer.y - rect.top(), Side::Top),
        (rect.right() - pointer.x, Side::Right),
        (rect.bottom() - pointer.y, Side::Bottom),
        (pointer.x - rect.left(), Side::Left),
    ];
    let Some((_, side)) = distances
        .into_iter()
        .filter(|(distance, _)| *distance <= SNAP_RANGE)
        .min_by(|a, b| a.0.total_cmp(&b.0))
    else {
        return Some((Side::Center, rect));
    };
    let mut preview = rect;
    match side {
        Side::Top => preview.max.y = rect.center().y - DIVIDER * 0.5,
        Side::Right => preview.min.x = rect.center().x + DIVIDER * 0.5,
        Side::Bottom => preview.min.y = rect.center().y + DIVIDER * 0.5,
        Side::Left => preview.max.x = rect.center().x - DIVIDER * 0.5,
        Side::Center => {}
    }
    Some((side, preview))
}

fn find_drop_target(panes: &[Pane], pointer: Pos2) -> Option<DropTarget> {
    panes.iter().find_map(|pane| {
        drop_target(pane.rect, pointer).map(|(side, preview)| DropTarget {
            pane: pane.id,
            side: if pane.sections.is_empty() {
                Side::Center
            } else {
                side
            },
            index: 0,
            preview: if pane.sections.is_empty() {
                pane.rect
            } else {
                preview
            },
        })
    })
}

impl DockLayout {
    fn stack(order: &[InspectorSection]) -> Self {
        Self::Stack {
            id: 0,
            sections: order.to_vec(),
        }
    }

    fn stack_mut(&mut self, pane: u64) -> Option<&mut Self> {
        match self {
            Self::Stack { id, .. } if *id == pane => Some(self),
            Self::Split { first, second, .. } => {
                first.stack_mut(pane).or_else(|| second.stack_mut(pane))
            }
            _ => None,
        }
    }

    #[cfg(test)]
    fn pane_for(&self, section: InspectorSection) -> Option<u64> {
        match self {
            Self::Stack { id, sections } if sections.contains(&section) => Some(*id),
            Self::Split { first, second, .. } => {
                first.pane_for(section).or_else(|| second.pane_for(section))
            }
            _ => None,
        }
    }

    fn sections(&self, order: &mut Vec<InspectorSection>) {
        match self {
            Self::Stack { sections, .. } => order.extend(sections),
            Self::Split { first, second, .. } => {
                first.sections(order);
                second.sections(order);
            }
        }
    }

    fn has_visible_sections(&self, show_router: bool) -> bool {
        match self {
            Self::Stack { sections, .. } => sections.iter().any(|s| s.visible(show_router)),
            Self::Split { first, second, .. } => {
                first.has_visible_sections(show_router) || second.has_visible_sections(show_router)
            }
        }
    }

    fn oldest_stack_id(&self) -> u64 {
        match self {
            Self::Stack { id, .. } => *id,
            Self::Split { first, second, .. } => {
                first.oldest_stack_id().min(second.oldest_stack_id())
            }
        }
    }

    fn merge_split(&mut self, split: u64) {
        let Self::Split {
            id, first, second, ..
        } = self
        else {
            return;
        };
        if *id == split {
            let mut sections = Vec::new();
            self.sections(&mut sections);
            // Retain the original stack's identity and its scroll preference.
            *self = Self::Stack {
                id: self.oldest_stack_id(),
                sections,
            };
        } else {
            first.merge_split(split);
            second.merge_split(split);
        }
    }

    fn remove(&mut self, section: InspectorSection) {
        match self {
            Self::Stack { sections, .. } => sections.retain(|s| *s != section),
            Self::Split { first, second, .. } => {
                first.remove(section);
                second.remove(section);
                if matches!(first.as_ref(), Self::Stack { sections, .. } if sections.is_empty()) {
                    *self = *second.clone();
                } else if matches!(second.as_ref(), Self::Stack { sections, .. } if sections.is_empty())
                {
                    *self = *first.clone();
                }
            }
        }
    }

    fn next_id(&self) -> u64 {
        match self {
            Self::Stack { id, .. } => id + 1,
            Self::Split {
                id, first, second, ..
            } => (id + 1).max(first.next_id()).max(second.next_id()),
        }
    }

    // Reject ambiguous IDs/duplicates, empty branches, bad ratios and excessive
    // nesting. Missing sections are valid older data and get appended below.
    fn valid(
        &self,
        depth: usize,
        ids: &mut BTreeSet<u64>,
        seen: &mut Vec<InspectorSection>,
    ) -> bool {
        if depth >= InspectorSection::COUNT {
            return false;
        }
        match self {
            Self::Stack { id, sections } => {
                *id < u64::MAX - 2
                    && ids.insert(*id)
                    && (depth == 0 || !sections.is_empty())
                    && sections.iter().all(|s| {
                        if seen.contains(s) {
                            false
                        } else {
                            seen.push(*s);
                            true
                        }
                    })
            }
            Self::Split {
                id,
                ratio,
                first,
                second,
                ..
            } => {
                *id < u64::MAX - 2
                    && ids.insert(*id)
                    && ratio.is_finite()
                    && (0.1..=0.9).contains(ratio)
                    && first.valid(depth + 1, ids, seen)
                    && second.valid(depth + 1, ids, seen)
            }
        }
    }

    fn append(&mut self, missing: &[InspectorSection]) {
        match self {
            Self::Stack { sections, .. } => sections.extend_from_slice(missing),
            Self::Split { second, .. } => second.append(missing),
        }
    }

    fn dock(&mut self, section: InspectorSection, pane: u64, side: Side, index: usize) -> bool {
        let next_id = self.next_id();
        let Some(Self::Stack { sections, .. }) = self.stack_mut(pane) else {
            return false;
        };
        if sections.as_slice() == [section] {
            return false;
        }
        let side = if sections.is_empty() {
            Side::Center
        } else {
            side
        };
        // Keep the destination's ID alive when the empty source is collapsed.
        self.remove(section);
        let Some(target) = self.stack_mut(pane) else {
            return false;
        };
        if side == Side::Center {
            if let Self::Stack { sections, .. } = target {
                sections.insert(index.min(sections.len()), section);
            }
        } else {
            let fresh = Self::Stack {
                id: next_id,
                sections: vec![section],
            };
            let original = target.clone();
            let (first, second) = if matches!(side, Side::Top | Side::Left) {
                (fresh, original)
            } else {
                (original, fresh)
            };
            *target = Self::Split {
                id: next_id + 1,
                horizontal: matches!(side, Side::Left | Side::Right),
                ratio: 0.5,
                first: Box::new(first),
                second: Box::new(second),
            };
        }
        true
    }

    fn panes(
        &mut self,
        ui: &mut egui::Ui,
        side: InspectorSide,
        rect: Rect,
        panes: &mut Vec<Pane>,
        dragging: bool,
        show_router: bool,
    ) -> Option<u64> {
        match self {
            Self::Stack { id, sections } => {
                panes.push(Pane {
                    id: *id,
                    rect,
                    sections: sections
                        .iter()
                        .copied()
                        .filter(|s| s.visible(show_router))
                        .collect(),
                });
                None
            }
            Self::Split {
                id,
                horizontal,
                ratio,
                first,
                second,
            } => {
                if !first.has_visible_sections(show_router) {
                    return second.panes(ui, side, rect, panes, dragging, show_router);
                }
                if !second.has_visible_sections(show_router) {
                    return first.panes(ui, side, rect, panes, dragging, show_router);
                }
                let span = if *horizontal {
                    rect.width()
                } else {
                    rect.height()
                };
                let divider_width = DIVIDER.min(span.max(0.));
                let available = (span - divider_width).max(0.);
                let offset = available * *ratio;
                let (a, divider, b) = if *horizontal {
                    let x = rect.left() + offset;
                    (
                        Rect::from_min_max(rect.min, egui::pos2(x, rect.bottom())),
                        Rect::from_min_max(
                            egui::pos2(x, rect.top()),
                            egui::pos2(x + divider_width, rect.bottom()),
                        ),
                        Rect::from_min_max(egui::pos2(x + divider_width, rect.top()), rect.max),
                    )
                } else {
                    let y = rect.top() + offset;
                    (
                        Rect::from_min_max(rect.min, egui::pos2(rect.right(), y)),
                        Rect::from_min_max(
                            egui::pos2(rect.left(), y),
                            egui::pos2(rect.right(), y + divider_width),
                        ),
                        Rect::from_min_max(egui::pos2(rect.left(), y + divider_width), rect.max),
                    )
                };
                let response = ui.interact(
                    divider,
                    egui::Id::unique(("inspector_divider", side, *id)),
                    Sense::click_and_drag(),
                );
                let merge = (!dragging && response.double_clicked()).then_some(*id);
                if !dragging && response.dragged() && available > 1. {
                    let delta = ui.input(|i| {
                        if *horizontal {
                            i.pointer.delta().x
                        } else {
                            i.pointer.delta().y
                        }
                    });
                    *ratio = (*ratio + delta / available).clamp(0.1, 0.9);
                }
                response
                    .on_hover_cursor(if *horizontal {
                        egui::CursorIcon::ResizeHorizontal
                    } else {
                        egui::CursorIcon::ResizeVertical
                    })
                    .on_hover_text(tr!("inspector_docking.divider_gestures"));
                ui.painter()
                    .rect_filled(divider, 2, Palette::for_ui(ui).border);
                let first_merge = first.panes(ui, side, a, panes, dragging, show_router);
                let second_merge = second.panes(ui, side, b, panes, dragging, show_router);
                merge.or(first_merge).or(second_merge)
            }
        }
    }
}

#[derive(Default)]
pub(in super::super) struct InspectorLayout {
    pub(super) dock: Option<DockLayout>,
    pub(super) left_dock: Option<DockLayout>,
    heights: [f32; InspectorSection::COUNT],
    show_router: bool,
    drop_target: Option<(InspectorSide, DropTarget)>,
    drag: Option<InspectorDrag>,
}

#[derive(Clone, Copy)]
struct InspectorDrag {
    section: InspectorSection,
    grab_offset: Vec2,
    width: f32,
    fill_height: Option<f32>,
    insertion: Option<(InspectorSide, u64, usize)>,
    started_pass: u64,
}

impl InspectorLayout {
    pub(super) fn restore(
        right: Option<&DockLayout>,
        left: Option<&DockLayout>,
        order: &[InspectorSection; InspectorSection::COUNT],
    ) -> Self {
        let mut right = right.cloned().unwrap_or_else(|| DockLayout::stack(order));
        right.remove(InspectorSection::Fasteners);
        let mut left = match left {
            Some(saved) => saved.clone(),
            None => {
                // Preferences from the single-sidebar layout still own the right
                // sidebar's order and splits. Transfer only the Outliner.
                right.remove(InspectorSection::Outliner);
                DockLayout::stack(&[InspectorSection::Outliner])
            }
        };
        left.remove(InspectorSection::Fasteners);
        let mut present = Vec::new();
        if !right.valid(0, &mut BTreeSet::new(), &mut present)
            || !left.valid(0, &mut BTreeSet::new(), &mut present)
        {
            right = DockLayout::stack(order);
            right.remove(InspectorSection::Outliner);
            left = DockLayout::stack(&[InspectorSection::Outliner]);
            return Self {
                dock: Some(right),
                left_dock: Some(left),
                ..Default::default()
            };
        }
        // Append new sections to the right without changing existing panes.
        let missing: Vec<_> = order
            .iter()
            .copied()
            .filter(|s| !present.contains(s))
            .collect();
        right.append(&missing);
        Self {
            dock: Some(right),
            left_dock: Some(left),
            ..Default::default()
        }
    }

    #[cfg(test)]
    pub(in super::super) fn right_only(order: &[InspectorSection]) -> Self {
        Self {
            dock: Some(DockLayout::stack(order)),
            left_dock: Some(DockLayout::stack(&[])),
            ..Default::default()
        }
    }

    fn dock_mut(&mut self, side: InspectorSide) -> &mut DockLayout {
        match side {
            InspectorSide::Left => self.left_dock.as_mut(),
            InspectorSide::Right => self.dock.as_mut(),
        }
        .expect("inspector docks have been initialized")
    }

    pub(in super::super) fn is_empty(&self, side: InspectorSide) -> bool {
        let dock = match side {
            InspectorSide::Left => &self.left_dock,
            InspectorSide::Right => &self.dock,
        };
        dock.as_ref().is_some_and(|dock| !dock.has_visible_sections(self.show_router))
    }

    pub(in super::super) fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub(super) fn order(&self) -> [InspectorSection; InspectorSection::COUNT] {
        let mut order = Vec::new();
        for dock in [&self.dock, &self.left_dock].into_iter().flatten() {
            dock.sections(&mut order);
        }
        order.try_into().unwrap_or(InspectorSection::ALL)
    }

    fn dock_section(&mut self, section: InspectorSection, side: InspectorSide, target: DropTarget) {
        let show_router = self.show_router;
        let dock = self.dock_mut(side);
        let mut index = target.index;
        if target.side == Side::Center
            && let Some(DockLayout::Stack { sections, .. }) = dock.stack_mut(target.pane)
        {
            // Translate the visible insertion slot into the stored section order.
            index = sections
                .iter()
                .copied()
                .filter(|s| *s != section)
                .enumerate()
                .filter(|(_, neighbor)| neighbor.visible(show_router))
                .nth(target.index)
                .map_or(sections.len(), |(index, _)| index);
        }
        if dock.dock(section, target.pane, target.side, index) {
            self.dock_mut(side.other()).remove(section);
        }
    }

    fn insertion_index(
        &self,
        sections: &[InspectorSection],
        section: InspectorSection,
        pointer_y: f32,
        spacing: f32,
    ) -> usize {
        let mut top = 0.;
        let mut index = 0;
        for &neighbor in sections {
            let height = self.heights[neighbor.index()];
            if neighbor != section {
                if pointer_y < top + (height - spacing).max(0.) * 0.5 {
                    break;
                }
                index += 1;
            }
            // Keep the dragged section's slot in the coordinate system, so a
            // neighbor must be crossed halfway before it moves into that slot.
            top += height;
        }
        index
    }
}

impl BenchUpApp {
    pub(in super::super) fn begin_inspector_layout(&mut self, ui: &egui::Ui) {
        let layout = &mut self.inspector_layout;
        if layout.left_dock.is_none() {
            *layout = InspectorLayout::restore(layout.dock.as_ref(), None, &self.inspector_order);
            self.inspector_order = layout.order();
        }
        layout.show_router = self.tool == Tool::Router || self.router_editor.active;
        layout.drop_target = None;
        if !ui.is_enabled() || !egui::DragAndDrop::has_payload_of_type::<InspectorSection>(ui.ctx())
        {
            self.cancel_inspector_drag(ui.ctx());
        }
    }

    pub(in super::super) fn cancel_inspector_drag(&mut self, ctx: &egui::Context) {
        if self.inspector_layout.drag.take().is_some() {
            egui::DragAndDrop::clear_payload(ctx);
        }
    }

    pub(in super::super) fn inspector_contents(&mut self, ui: &mut egui::Ui, side: InspectorSide) {
        let mut layout = std::mem::take(&mut self.inspector_layout);
        let ctx = ui.ctx().clone();
        let rect = ui.available_rect_before_wrap();
        let mut panes = Vec::new();
        let dragging = layout.drag;
        let show_router = layout.show_router;
        let merge = layout
            .dock_mut(side)
            .panes(ui, side, rect, &mut panes, dragging.is_some(), show_router);
        let pointer = ctx.pointer_interact_pos();
        let mut target = dragging
            .filter(|_| ui.is_enabled())
            .and_then(|_| pointer)
            .filter(|p| ui.clip_rect().contains(*p))
            .and_then(|p| find_drop_target(&panes, p));
        for pane in panes {
            if pane.rect.width() <= 1. || pane.rect.height() <= 1. || pane.sections.is_empty() {
                continue;
            }
            let mut pane_ui = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("inspector_stack", side, pane.id))
                    .max_rect(pane.rect),
            );
            pane_ui.set_clip_rect(pane.rect.intersect(ui.clip_rect()));
            let key = if pane.id == 0 {
                side.scroll_key().to_owned()
            } else {
                format!("{}/{}", side.scroll_key(), pane.id)
            };
            let scroll = restored_scroll_area(
                &pane_ui,
                &key,
                egui::ScrollArea::vertical()
                    .id_salt(("inspector_stack_scroll", pane.id))
                    .content_margin(INSPECTOR_MARGIN)
                    .auto_shrink([false, false]),
            )
            .show_viewport(&mut pane_ui, |ui, viewport| {
                let mut sections = pane.sections.clone();
                let mut show_insertion_slot = false;
                if let Some(drag) = dragging {
                    if let (Some(target), Some(pointer)) = (&mut target, pointer)
                        && target.pane == pane.id
                        && target.side == Side::Center
                    {
                        // Start from the last preview so a stationary pointer
                        // cannot keep moving sections underneath itself.
                        if let Some((previous_side, pane_id, index)) = drag.insertion
                            && previous_side == side
                            && pane_id == pane.id
                        {
                            sections.retain(|s| *s != drag.section);
                            sections.insert(index.min(sections.len()), drag.section);
                        }
                        target.index = layout.insertion_index(
                            &sections,
                            drag.section,
                            pointer.y - ui.cursor().min.y,
                            ui.spacing().item_spacing.y,
                        );
                        sections.retain(|s| *s != drag.section);
                        sections.insert(target.index, drag.section);
                        show_insertion_slot = true;
                    } else if !target.is_some_and(|target| target.pane == pane.id) {
                        sections.retain(|s| *s != drag.section);
                    }
                }
                let fill_height = (pane.sections.len() == 1 && sections.len() == 1
                    && pane.sections[0] != InspectorSection::Router)
                    .then_some((viewport.height() - 2. * f32::from(INSPECTOR_MARGIN)).max(0.));
                self.inspector_stack(
                    ui,
                    &sections,
                    &mut layout,
                    dragging,
                    fill_height,
                    show_insertion_slot,
                );
                if target.is_some_and(|t| t.pane == pane.id)
                    && let Some(pointer) = pointer
                    && ui.input(|i| i.pointer.primary_down())
                {
                    let clip = pane.rect;
                    let speed = ((clip.top() + 32. - pointer.y).max(0.)
                        - (pointer.y - (clip.bottom() - 32.)).max(0.))
                        * 24.;
                    if speed != 0. {
                        let dt = ui.input(|i| i.stable_dt.min(0.05));
                        ui.scroll_with_delta_animation(
                            egui::vec2(0., speed * dt),
                            egui::style::ScrollAnimation::none(),
                        );
                        ctx.request_repaint();
                    }
                }
            });
            remember_scroll(&ctx, &key, scroll.state.clamped_offset());
        }
        ui.allocate_rect(rect, Sense::hover());
        if let Some(split) = merge {
            layout.dock_mut(side).merge_split(split);
            self.inspector_order = layout.order();
            ctx.request_repaint();
        }
        if let Some(target) = target {
            if target.side != Side::Center || layout.is_empty(side) {
                let colors = Palette::for_ui(ui);
                let painter = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::unique("inspector_drop_preview"),
                ));
                painter.rect(
                    target.preview.shrink(2.),
                    6,
                    colors.accent.linear_multiply(0.15),
                    Stroke::new(2., colors.accent),
                    egui::StrokeKind::Inside,
                );
            }
            layout.drop_target = Some((side, target));
        }
        self.inspector_layout = layout;
    }

    pub(in super::super) fn finish_inspector_layout(&mut self, ui: &mut egui::Ui) {
        let mut layout = std::mem::take(&mut self.inspector_layout);
        if let Some(mut drag) = layout.drag {
            let ctx = ui.ctx().clone();
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            if drag.started_pass != ctx.cumulative_pass_nr()
                && let Some(pointer) = ctx.pointer_interact_pos()
            {
                self.inspector_section_panel(
                    ui,
                    drag.section,
                    pointer - drag.grab_offset,
                    drag.width,
                    drag.fill_height,
                    true,
                );
            }
            if ui.input(|i| i.pointer.button_released(egui::PointerButton::Primary)) {
                if let Some((side, target)) = layout.drop_target {
                    layout.dock_section(drag.section, side, target);
                    self.inspector_order = layout.order();
                }
                layout.drag = None;
                egui::DragAndDrop::clear_payload(&ctx);
                ctx.request_repaint();
            } else {
                drag.insertion = layout
                    .drop_target
                    .filter(|(_, target)| target.side == Side::Center)
                    .map(|(side, target)| (side, target.pane, target.index));
                layout.drag = Some(drag);
            }
        }
        self.inspector_layout = layout;
    }

    fn inspector_stack(
        &mut self,
        ui: &mut egui::Ui,
        sections: &[InspectorSection],
        layout: &mut InspectorLayout,
        dragging: Option<InspectorDrag>,
        fill_height: Option<f32>,
        show_insertion_slot: bool,
    ) {
        let origin = ui.cursor().min;
        let width = ui.available_width();
        let spacing = ui.spacing().item_spacing.y;
        let colors = Palette::for_ui(ui);
        let mut top = 0.;
        for &section in sections {
            let index = section.index();
            let pos = origin + egui::vec2(0., top);
            if dragging.is_some_and(|drag| drag.section == section) {
                if show_insertion_slot {
                    let slot = Rect::from_min_size(
                        pos,
                        egui::vec2(width, (layout.heights[index] - spacing - 4.).max(0.)),
                    );
                    ui.painter().rect(
                        slot,
                        8,
                        colors.canvas,
                        Stroke::new(1., colors.green),
                        egui::StrokeKind::Inside,
                    );
                }
            } else {
                let (header, height) =
                    self.inspector_section_panel(ui, section, pos, width, fill_height, false);
                layout.heights[index] = height + spacing;
                if layout.drag.is_none() && header.drag_started_by(egui::PointerButton::Primary) {
                    let press = ui
                        .input(|i| i.pointer.press_origin())
                        .unwrap_or(header.rect.center());
                    if fill_height.is_some() {
                        // A full-height section only needs a header-sized insertion slot.
                        layout.heights[index] = header.rect.height() + spacing;
                    }
                    layout.drag = Some(InspectorDrag {
                        section,
                        // Anchor to the visible header even when its section has scrolled.
                        grab_offset: press - header.rect.min,
                        width,
                        fill_height,
                        insertion: None,
                        started_pass: ui.ctx().cumulative_pass_nr(),
                    });
                    egui::DragAndDrop::set_payload(ui.ctx(), section);
                    ui.ctx().request_repaint();
                }
            }
            top += layout.heights[index];
        }
        ui.allocate_space(egui::vec2(width, (top - spacing).max(0.)));
    }

    fn inspector_section_panel(
        &mut self,
        ui: &mut egui::Ui,
        section: InspectorSection,
        pos: Pos2,
        width: f32,
        fill_height: Option<f32>,
        floating: bool,
    ) -> (egui::Response, f32) {
        let id = egui::Id::unique(("inspector_section", section.id()));
        let colors = Palette::for_ui(ui);
        let mut builder = egui::UiBuilder::new()
            .scope_id(id)
            .max_rect(Rect::from_min_max(
                pos,
                egui::pos2(
                    pos.x + width,
                    fill_height.map_or(f32::INFINITY, |height| pos.y + height),
                ),
            ))
            .layout(egui::Layout::top_down(egui::Align::Min));
        if floating {
            builder = builder.layer_id(egui::LayerId::new(egui::Order::Tooltip, id));
        }
        let mut panel_ui = ui.new_child(builder);
        if floating {
            panel_ui.set_clip_rect(ui.ctx().viewport_rect());
            let opacity = panel_ui.opacity();
            panel_ui.disable();
            panel_ui.set_opacity(opacity);
        }
        let background = floating.then(|| panel_ui.painter().add(egui::Shape::Noop));
        let panel = inspector_section_sized(
            &mut panel_ui,
            section.title(),
            section.id(),
            true,
            (section == InspectorSection::Outliner).then_some(self.doc.model.objects.len()),
            fill_height,
            (!floating).then_some(ui.clip_rect()),
            |ui| match section {
                InspectorSection::Outliner => self.outliner_contents(ui, fill_height.is_some()),
                InspectorSection::EntityInfo => self.entity_info_contents(ui),
                InspectorSection::Components => self.components_contents(ui),
                InspectorSection::Tags => self.tags_contents(ui),
                InspectorSection::Display => self.display_contents(ui),
                InspectorSection::View => self.view_contents(ui),
                InspectorSection::Units => self.units_contents(ui),
                InspectorSection::TimeCostEstimates => self.time_estimates_contents(ui),
                InspectorSection::Materials => self.materials_contents(ui),
                InspectorSection::History => self.history_contents(ui),
                InspectorSection::Appearance => self.appearance_contents(ui),
                InspectorSection::Router => self.router_contents(ui),
                InspectorSection::Fasteners => {}
            },
        );
        if !floating
            && section == InspectorSection::Router
            && std::mem::take(&mut self.router_editor.scroll_to)
        {
            // Reveal the header and as many controls as fit in the current pane.
            let height = panel.response.rect.height().min(ui.clip_rect().height());
            let target = Rect::from_min_size(pos, egui::vec2(width, height));
            ui.scroll_to_rect_animation(target, None, egui::style::ScrollAnimation::none());
        }
        if let Some(background) = background {
            panel_ui.painter().set(
                background,
                egui::Shape::rect_filled(panel.response.rect, 6, Palette::sidebar_fill(ui)),
            );
        }
        let header = panel.inner
            .on_hover_cursor(egui::CursorIcon::Grab)
            .on_hover_text(tr!(
                "inspector_docking.drop_within_15px_inside_an_area_s_edge"
            ));
        if matches!(section, InspectorSection::Materials | InspectorSection::TimeCostEstimates) {
            let rect = inspector_header_action_rect(header.rect);
            // Use the header's layer so the button follows sticky and floating headers.
            let mut action_ui = panel_ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("inspector_header_action", section.id()))
                    .layer_id(header.layer_id)
                    .max_rect(rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            action_ui.set_clip_rect(panel_ui.clip_rect().intersect(header.rect));
            let menu_button = action_ui
                .put(
                    rect,
                    egui::Button::new(icons::ellipsis_atom(colors.muted))
                        .min_size(rect.size())
                        .stroke(Stroke::NONE)
                        // The menu owns pointer gestures within its target.
                        .sense(Sense::click_and_drag()),
                )
                .on_hover_text(tr!("inspector_docking.section_actions"));
            menu_button.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    action_ui.is_enabled(),
                    tr!("inspector_docking.section_actions"),
                )
            });
            egui::Popup::menu(&menu_button)
                .align(egui::emath::RectAlign::BOTTOM_END)
                .style(Self::menu_style)
                .show(|ui| {
                    if section == InspectorSection::Materials {
                        if ui
                            .button(tr!("inspector_docking.settings"))
                            .on_hover_text(
                                tr!("inspector_docking.manage_available_stock_materials_sizes_and_prices"),
                            )
                            .clicked()
                        {
                            self.general_settings.section = settings::Section::StockPricing;
                            self.settings_open = true;
                            ui.close();
                        }
                    } else if ui
                        .add_enabled(!self.project.blocked(), egui::Button::new(tr!("inspector_docking.generate_pdf")))
                        .on_hover_text(tr!("inspector_docking.export_time_and_cost_estimates_as_pdf"))
                        .clicked()
                    {
                        self.export_time_estimates(ui.ctx());
                        ui.close();
                    }
                });
        }
        (header, panel_ui.min_rect().height())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_sections_leave_no_empty_split_and_keep_their_saved_placement() {
        let saved = DockLayout::Split {
            id: 7,
            horizontal: false,
            ratio: 0.5,
            first: Box::new(DockLayout::stack(&[InspectorSection::EntityInfo])),
            second: Box::new(DockLayout::Stack {
                id: 8,
                sections: vec![
                    InspectorSection::History,
                    InspectorSection::TimeCostEstimates,
                    InspectorSection::Router,
                ],
            }),
        };
        let mut dock = saved.clone();
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(300., 600.));
        for show_router in [false, true] {
            let mut panes = Vec::new();
            let _ = ctx.run_test_ui(egui::RawInput::default(), |ui| {
                dock.panes(ui, InspectorSide::Right, rect, &mut panes, false, show_router);
            });
            assert_eq!(panes.len(), if show_router { 2 } else { 1 });
            assert_eq!(panes[0].sections, [InspectorSection::EntityInfo]);
            if show_router {
                assert_eq!(panes[1].sections, [InspectorSection::Router]);
            } else {
                assert_eq!(panes[0].rect, rect);
            }
            assert_eq!(dock, saved);
        }
    }

    #[test]
    fn retired_fastener_pane_is_removed_while_other_docking_survives() {
        let saved = DockLayout::Split {
            id: 90,
            horizontal: true,
            ratio: 0.5,
            first: Box::new(DockLayout::Stack {
                id: 91,
                sections: vec![InspectorSection::Fasteners],
            }),
            second: Box::new(DockLayout::Stack {
                id: 92,
                sections: InspectorSection::ALL.to_vec(),
            }),
        };
        let restored = InspectorLayout::restore(Some(&saved), None, &InspectorSection::ALL);
        assert_eq!(restored.order().last(), Some(&InspectorSection::Outliner));
        assert!(matches!(
            restored.dock,
            Some(DockLayout::Stack { id: 92, .. })
        ));
        assert_eq!(
            restored.left_dock,
            Some(DockLayout::stack(&[InspectorSection::Outliner]))
        );
    }
    #[test]
    fn reordering_waits_for_the_hovered_sections_midpoint_in_both_directions() {
        use InspectorSection::{Components, Outliner, Tags};

        let mut layout = InspectorLayout::default();
        // Full panels are 200, 100, and 200 points tall, plus a 10-point gap.
        layout.heights[Outliner.index()] = 210.;
        layout.heights[Components.index()] = 110.;
        layout.heights[Tags.index()] = 210.;
        let sections = [Outliner, Components, Tags];

        // The dragged slot stays in place while moving through Tags' top half.
        for pointer_y in [225., 320., 419.9] {
            assert_eq!(
                layout.insertion_index(&sections, Components, pointer_y, 10.),
                1
            );
        }
        assert_eq!(layout.insertion_index(&sections, Components, 420., 10.), 2);
        assert_eq!(layout.insertion_index(&sections, Components, 100., 10.), 1);
        assert_eq!(layout.insertion_index(&sections, Components, 99.9, 10.), 0);

        // After swapping down, hold the new position until the pointer crosses
        // the now-hovered section's midpoint in the opposite direction.
        let preview = [Outliner, Tags, Components];
        for pointer_y in [420., 400., 310.] {
            assert_eq!(
                layout.insertion_index(&preview, Components, pointer_y, 10.),
                2
            );
        }
        assert_eq!(layout.insertion_index(&preview, Components, 309.9, 10.), 1);
        let preview = [Components, Outliner, Tags];
        assert_eq!(layout.insertion_index(&preview, Components, 99.9, 10.), 0);
        assert_eq!(layout.insertion_index(&preview, Components, 209.9, 10.), 0);
        assert_eq!(layout.insertion_index(&preview, Components, 210., 10.), 1);
    }

    #[test]
    fn joining_another_stack_uses_each_full_sections_midpoint() {
        use InspectorSection::{Components, Outliner, Tags};

        let mut layout = InspectorLayout::default();
        layout.heights[Outliner.index()] = 210.;
        layout.heights[Tags.index()] = 110.;
        let sections = [Outliner, Tags];
        for (pointer_y, index) in [(99.9, 0), (100., 1), (259.9, 1), (260., 2)] {
            assert_eq!(
                layout.insertion_index(&sections, Components, pointer_y, 10.),
                index
            );
        }
    }

    #[test]
    fn edge_zones_extend_fifteen_points_inward_and_never_outward() {
        let rect = Rect::from_min_size(egui::pos2(100., 200.), egui::vec2(300., 400.));
        for (side, border, direction) in [
            (Side::Top, egui::pos2(250., 200.), egui::vec2(0., -1.)),
            (Side::Right, egui::pos2(400., 400.), egui::vec2(1., 0.)),
            (Side::Bottom, egui::pos2(250., 600.), egui::vec2(0., 1.)),
            (Side::Left, egui::pos2(100., 400.), egui::vec2(-1., 0.)),
        ] {
            for distance in [0., 0.1, 5., 10., 15.] {
                let (actual, preview) = drop_target(rect, border - direction * distance).unwrap();
                assert_eq!(actual, side);
                assert!(rect.contains_rect(preview));
                match side {
                    Side::Left | Side::Right => assert_eq!(preview.width(), 147.),
                    Side::Top | Side::Bottom => assert_eq!(preview.height(), 197.),
                    Side::Center => unreachable!(),
                }
            }
            assert_eq!(
                drop_target(rect, border - direction * 15.1),
                Some((Side::Center, rect))
            );
            for distance in [0.1, 5., 10., 30.] {
                assert!(drop_target(rect, border + direction * distance).is_none());
            }
        }
        assert_eq!(drop_target(rect, rect.center()), Some((Side::Center, rect)));
        assert_eq!(
            drop_target(rect, rect.min + egui::vec2(4., 8.)).unwrap().0,
            Side::Left
        );
        assert_eq!(
            drop_target(rect, rect.min + egui::vec2(8., 4.)).unwrap().0,
            Side::Top
        );
        assert!(drop_target(rect, rect.min - egui::vec2(1., 4.)).is_none());
        let small = Rect::from_min_size(Pos2::ZERO, egui::vec2(40., 40.));
        assert_eq!(
            drop_target(small, small.center()),
            Some((Side::Center, small))
        );
    }

    #[test]
    fn inward_bands_target_the_containing_pane_and_exclude_dividers() {
        let panes = [
            Pane {
                id: 0,
                rect: Rect::from_min_max(egui::pos2(100., 100.), egui::pos2(300., 400.)),
                sections: vec![InspectorSection::Outliner],
            },
            Pane {
                id: 1,
                rect: Rect::from_min_max(egui::pos2(306., 100.), egui::pos2(506., 400.)),
                sections: vec![InspectorSection::Components],
            },
        ];
        let target = find_drop_target(&panes, egui::pos2(105., 250.)).unwrap();
        assert_eq!((target.pane, target.side), (0, Side::Left));
        assert!(find_drop_target(&panes, egui::pos2(99., 250.)).is_none());
        assert!(find_drop_target(&panes, egui::pos2(303., 250.)).is_none());
        let target = find_drop_target(&panes, egui::pos2(295., 250.)).unwrap();
        assert_eq!((target.pane, target.side), (0, Side::Right));
        let target = find_drop_target(&panes, egui::pos2(311., 250.)).unwrap();
        assert_eq!((target.pane, target.side), (1, Side::Left));
        let target = find_drop_target(&panes, egui::pos2(330., 250.)).unwrap();
        assert_eq!((target.pane, target.side), (1, Side::Center));
        let target = find_drop_target(&panes, egui::pos2(406., 250.)).unwrap();
        assert_eq!((target.pane, target.side), (1, Side::Center));
    }

    fn assert_complete(layout: &DockLayout) {
        let mut order = Vec::new();
        layout.sections(&mut order);
        assert_eq!(order.len(), InspectorSection::COUNT);
        for section in InspectorSection::ALL {
            assert!(order.contains(&section));
        }
        assert!(layout.valid(0, &mut BTreeSet::new(), &mut Vec::new()));
    }

    #[test]
    fn all_four_edges_split_and_center_rejoins_collapsing_the_empty_source() {
        for side in [Side::Top, Side::Right, Side::Bottom, Side::Left] {
            let mut layout = DockLayout::stack(&InspectorSection::ALL);
            layout.dock(InspectorSection::Components, 0, side, 0);
            assert_complete(&layout);
            let DockLayout::Split {
                horizontal,
                ratio,
                first,
                second,
                ..
            } = &layout
            else {
                panic!("expected split")
            };
            assert_eq!(*horizontal, matches!(side, Side::Left | Side::Right));
            assert_eq!(*ratio, 0.5);
            let fresh = if matches!(side, Side::Left | Side::Top) {
                first
            } else {
                second
            };
            assert!(
                matches!(fresh.as_ref(), DockLayout::Stack { sections, .. } if sections.as_slice() == [InspectorSection::Components])
            );
            layout.dock(InspectorSection::Components, 0, Side::Center, 2);
            assert_complete(&layout);
            let DockLayout::Stack { id, sections } = layout else {
                panic!("empty source should collapse")
            };
            assert_eq!(id, 0);
            assert_eq!(sections[2], InspectorSection::Components);
        }
    }

    #[test]
    fn nested_splits_accept_moves_from_other_areas_and_preserve_the_rest() {
        let mut layout = DockLayout::stack(&InspectorSection::ALL);
        layout.dock(InspectorSection::Components, 0, Side::Right, 0);
        layout.dock(InspectorSection::Tags, 0, Side::Bottom, 0);
        assert_complete(&layout);
        let mut right = layout.stack_mut(1).unwrap().clone();
        layout.dock(InspectorSection::Components, 3, Side::Left, 0);
        assert_complete(&layout);
        assert!(layout.stack_mut(1).is_none());
        layout.dock(InspectorSection::Tags, 5, Side::Center, 0);
        assert_complete(&layout);
        assert!(
            matches!(layout.stack_mut(5), Some(DockLayout::Stack { sections, .. }) if sections.as_slice() == [InspectorSection::Tags, InspectorSection::Components])
        );
        // Splitting the only section out of its own area, or missing a target,
        // must leave the layout untouched.
        let before = right.clone();
        right.dock(InspectorSection::Components, 1, Side::Bottom, 0);
        right.dock(InspectorSection::Components, 999, Side::Center, 0);
        assert_eq!(right, before);
    }

    #[test]
    fn default_right_sidebar_places_appearance_under_properties() {
        let layout = InspectorLayout::restore(None, None, &InspectorSection::ALL);
        let Some(DockLayout::Stack { sections, .. }) = layout.dock else {
            panic!("expected the default right sidebar stack");
        };
        assert!(sections.starts_with(&[InspectorSection::EntityInfo, InspectorSection::Appearance]));
    }

    #[test]
    fn legacy_orders_and_new_sections_restore_without_reordering_existing_areas() {
        let old: InspectorPreferences = serde_json::from_str("{}").unwrap();
        assert!(old.docking.is_none());
        let mut order = InspectorSection::ALL;
        order.rotate_right(2);
        let restored = InspectorLayout::restore(None, None, &order);
        let mut right_order: Vec<_> = order
            .into_iter()
            .filter(|s| *s != InspectorSection::Outliner)
            .collect();
        assert_eq!(restored.dock, Some(DockLayout::stack(&right_order)));
        assert_eq!(
            restored.left_dock,
            Some(DockLayout::stack(&[InspectorSection::Outliner]))
        );

        let saved = DockLayout::Split {
            id: 9,
            horizontal: true,
            ratio: 0.3,
            first: Box::new(DockLayout::Stack {
                id: 4,
                sections: vec![InspectorSection::Tags],
            }),
            second: Box::new(DockLayout::Stack {
                id: 7,
                sections: vec![InspectorSection::Outliner, InspectorSection::Components],
            }),
        };
        let restored = InspectorLayout::restore(Some(&saved), None, &InspectorSection::ALL);
        right_order = vec![InspectorSection::Tags, InspectorSection::Components];
        right_order.extend(InspectorSection::ALL.into_iter().filter(|s| {
            ![
                InspectorSection::Tags,
                InspectorSection::Components,
                InspectorSection::Outliner,
            ]
            .contains(s)
        }));
        right_order.push(InspectorSection::Outliner);
        assert_eq!(restored.order().as_slice(), right_order.as_slice());
        let DockLayout::Split { ratio, first, .. } = restored.dock.unwrap() else {
            panic!()
        };
        assert_eq!(ratio, 0.3);
        assert!(
            matches!(*first, DockLayout::Stack { id: 4, sections } if sections.as_slice() == [InspectorSection::Tags])
        );
    }

    #[test]
    fn invalid_saved_layouts_fall_back_to_the_legacy_order() {
        let stack = || DockLayout::stack(&InspectorSection::ALL);
        for saved in [
            DockLayout::Stack {
                id: 0,
                sections: vec![],
            },
            DockLayout::Stack {
                id: 0,
                sections: vec![InspectorSection::Tags; 2],
            },
            DockLayout::Stack {
                id: u64::MAX,
                sections: vec![InspectorSection::Tags],
            },
            DockLayout::Split {
                id: 1,
                horizontal: true,
                ratio: f32::NAN,
                first: Box::new(stack()),
                second: Box::new(stack()),
            },
            DockLayout::Split {
                id: 1,
                horizontal: true,
                ratio: 0.,
                first: Box::new(stack()),
                second: Box::new(stack()),
            },
            DockLayout::Split {
                id: 1,
                horizontal: true,
                ratio: 0.5,
                first: Box::new(stack()),
                second: Box::new(stack()),
            },
        ] {
            let defaults = InspectorLayout::restore(None, None, &InspectorSection::ALL);
            let restored = InspectorLayout::restore(Some(&saved), None, &InspectorSection::ALL);
            assert_eq!(restored.dock, defaults.dock);
            assert_eq!(restored.left_dock, defaults.left_dock);
        }
    }

    fn ui_frame(
        ctx: &egui::Context,
        app: &mut BenchUpApp,
        events: Vec<egui::Event>,
    ) -> (egui::FullOutput, Rect) {
        let mut rect = Rect::NOTHING;
        let output = ctx.run_test_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(600., 1000.))),
                events,
                ..Default::default()
            },
            |ui| {
                rect = ui.available_rect_before_wrap();
                if app.inspector_layout.left_dock.is_none() {
                    app.inspector_layout = InspectorLayout::right_only(&app.inspector_order);
                }
                app.begin_inspector_layout(ui);
                app.inspector_contents(ui, InspectorSide::Right);
                app.finish_inspector_layout(ui);
            },
        );
        (output, rect)
    }

    #[test]
    fn parts_pane_scrolls_only_when_the_tree_overflows() {
        for count in [1, 80] {
            let ctx = egui::Context::default();
            let mut doc = Document::default();
            for index in 0..count {
                let start = DVec3::X * f64::from(index) * 2.;
                let edge = doc.model.add_edge(start, start + DVec3::Y).unwrap();
                doc.model
                    .make_object(&BTreeSet::from([edge]), false, &format!("Part {index}"))
                    .unwrap();
            }
            let mut app = BenchUpApp::with_document(doc, None, true);
            app.inspector_layout = InspectorLayout::right_only(&app.inspector_order);
            app.inspector_layout.dock = Some(DockLayout::stack(&[InspectorSection::Outliner]));
            let pane_key = InspectorSide::Right.scroll_key();
            remember_scroll(&ctx, pane_key, egui::vec2(0., 100.));
            remember_scroll(&ctx, "outliner_tree", egui::vec2(0., 100.));

            ui_frame(&ctx, &mut app, vec![]);

            let preferences = app.current_inspector_preferences(&ctx);
            assert_eq!(preferences.scroll_positions[pane_key], [0., 0.]);
            assert_eq!(preferences.scroll_positions["outliner_tree"][1] > 0., count > 1);
        }
    }

    fn header_position(output: &egui::FullOutput, label: &str) -> Pos2 {
        fn locate(shape: &egui::Shape, label: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(text) if text.galley.job.text == label => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| locate(s, label)),
                _ => None,
            }
        }
        output
            .shapes
            .iter()
            .find_map(|s| locate(&s.shape, label))
            .unwrap_or_else(|| panic!("Missing {label}"))
    }

    fn drag(ctx: &egui::Context, app: &mut BenchUpApp, from: Pos2, to: Pos2) {
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        ui_frame(
            ctx,
            app,
            vec![egui::Event::PointerMoved(from), button(from, true)],
        );
        ui_frame(ctx, app, vec![egui::Event::PointerMoved(to)]);
        ui_frame(ctx, app, vec![]);
        ui_frame(ctx, app, vec![button(to, false)]);
    }

    #[test]
    fn mouse_drags_split_on_every_edge_then_rejoin_the_hovered_center() {
        for side in [Side::Top, Side::Right, Side::Bottom, Side::Left] {
            let ctx = egui::Context::default();
            ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.);
            let mut app = BenchUpApp::with_document(Document::default(), None, true);
            // Keep all headers visible and their click targets stable.
            for section in InspectorSection::ALL {
                set_section_open(&ctx, section.id(), false);
            }
            ui_frame(&ctx, &mut app, vec![]);
            let (output, rect) = ui_frame(&ctx, &mut app, vec![]);
            let from = header_position(&output, "Components");
            let mut to = rect.center();
            match side {
                Side::Top => to.y = rect.top() + 5.,
                Side::Right => to.x = rect.right() - 5.,
                Side::Bottom => to.y = rect.bottom() - 5.,
                Side::Left => to.x = rect.left() + 5.,
                Side::Center => unreachable!(),
            }
            drag(&ctx, &mut app, from, to);
            let dock = app.inspector_layout.dock.as_ref().unwrap();
            assert_complete(dock);
            let DockLayout::Split {
                horizontal,
                first,
                second,
                ..
            } = dock
            else {
                panic!("{side:?} did not split")
            };
            assert_eq!(*horizontal, matches!(side, Side::Left | Side::Right));
            let fresh = if matches!(side, Side::Left | Side::Top) {
                first
            } else {
                second
            };
            assert!(
                matches!(fresh.as_ref(), DockLayout::Stack { sections, .. } if sections.as_slice() == [InspectorSection::Components])
            );
            let (output, _) = ui_frame(&ctx, &mut app, vec![]);
            let from = header_position(&output, "Components");
            // Join the center of the original area, on the opposite side.
            let offset = match side {
                Side::Top => egui::vec2(0., rect.height() * 0.25),
                Side::Right => egui::vec2(-rect.width() * 0.25, 0.),
                Side::Bottom => egui::vec2(0., -rect.height() * 0.25),
                Side::Left => egui::vec2(rect.width() * 0.25, 0.),
                Side::Center => unreachable!(),
            };
            drag(&ctx, &mut app, from, rect.center() + offset);
            assert!(matches!(
                app.inspector_layout.dock,
                Some(DockLayout::Stack { id: 0, .. })
            ));
            assert_complete(app.inspector_layout.dock.as_ref().unwrap());
            assert!(!app.project.modified);
        }
    }

    #[test]
    fn escape_and_outside_releases_cancel_without_changing_the_layout() {
        let ctx = egui::Context::default();
        ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.);
        let mut app = BenchUpApp::with_document(Document::default(), None, true);
        for section in InspectorSection::ALL {
            set_section_open(&ctx, section.id(), false);
        }
        ui_frame(&ctx, &mut app, vec![]);
        let (output, rect) = ui_frame(&ctx, &mut app, vec![]);
        let before = app.inspector_layout.dock.clone();
        let from = header_position(&output, "Components");
        let to = egui::pos2(rect.right() - 5., rect.center().y);
        ui_frame(
            &ctx,
            &mut app,
            vec![
                egui::Event::PointerMoved(from),
                egui::Event::PointerButton {
                    pos: from,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        ui_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(to)]);
        ui_frame(
            &ctx,
            &mut app,
            vec![egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(app.inspector_layout.drag.is_none());
        ui_frame(
            &ctx,
            &mut app,
            vec![egui::Event::PointerButton {
                pos: to,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(app.inspector_layout.dock, before);
        let (output, _) = ui_frame(&ctx, &mut app, vec![]);
        drag(
            &ctx,
            &mut app,
            header_position(&output, "Components"),
            rect.min - egui::vec2(1., 1.),
        );
        assert_eq!(app.inspector_layout.dock, before);
        assert!(app.inspector_layout.drag.is_none());
    }

    #[test]
    fn mouse_dragging_a_divider_resizes_the_areas_without_changing_their_sections() {
        for side in [Side::Right, Side::Bottom] {
            let ctx = egui::Context::default();
            ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.);
            let mut app = BenchUpApp::with_document(Document::default(), None, true);
            for section in InspectorSection::ALL {
                set_section_open(&ctx, section.id(), false);
            }
            app.inspector_layout = InspectorLayout::right_only(&app.inspector_order);
            app.inspector_layout.dock.as_mut().unwrap().dock(
                InspectorSection::Components,
                0,
                side,
                0,
            );
            let order = app.inspector_layout.order();
            ui_frame(&ctx, &mut app, vec![]);
            let (_, rect) = ui_frame(&ctx, &mut app, vec![]);
            drag(
                &ctx,
                &mut app,
                rect.center(),
                rect.center() + if side == Side::Right { egui::vec2(50., 0.) } else { egui::vec2(0., 50.) },
            );
            let Some(DockLayout::Split { ratio, .. }) = &app.inspector_layout.dock else {
                panic!()
            };
            assert!(*ratio > 0.5 && *ratio < 0.7, "{side:?}: {ratio}");
            assert_eq!(app.inspector_layout.order(), order);
            assert!(!app.project.modified);
            let mut storage = Storage::default();
            app.persist_inspector_changes(&ctx, Some(&mut storage), false);
            let mut restored = BenchUpApp::with_document(Document::default(), None, true);
            restored.restore_inspector_preferences(&egui::Context::default(), Some(&storage));
            assert_eq!(restored.inspector_layout.dock, app.inspector_layout.dock);
        }
    }

    #[derive(Default)]
    struct Storage {
        values: std::collections::BTreeMap<String, String>,
        flushes: usize,
    }
    impl eframe::Storage for Storage {
        fn get_string(&self, key: &str) -> Option<String> {
            self.values.get(key).cloned()
        }
        fn set_string(&mut self, key: &str, value: String) {
            self.values.insert(key.into(), value);
        }
        fn remove_string(&mut self, key: &str) {
            self.values.remove(key);
        }
        fn flush(&mut self) {
            self.flushes += 1;
        }
    }

    #[test]
    fn sections_cross_sidebars_and_empty_docks_survive_reload() {
        use InspectorSection::{Components, Outliner};

        fn frame(
            ctx: &egui::Context,
            app: &mut BenchUpApp,
            events: Vec<egui::Event>,
        ) -> (egui::FullOutput, f32) {
            let mut left_width = 0.;
            let output = ctx.run_test_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280., 1000.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let left = ui.available_rect_before_wrap().left();
                    app.inspector_panel(ui);
                    left_width = ui.available_rect_before_wrap().left() - left;
                },
            );
            (output, left_width)
        }

        fn drag_between(ctx: &egui::Context, app: &mut BenchUpApp, from: Pos2, to: Pos2) -> f32 {
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(
                ctx,
                app,
                vec![egui::Event::PointerMoved(from), button(from, true)],
            );
            frame(ctx, app, vec![egui::Event::PointerMoved(to)]);
            let (_, left_width) = frame(ctx, app, vec![]);
            frame(ctx, app, vec![button(to, false)]);
            left_width
        }

        let ctx = egui::Context::default();
        ctx.style_mut_of(ctx.theme(), |s| s.animation_time = 0.);
        let mut app = BenchUpApp::with_document(Document::default(), None, true);
        assert_eq!(app.left_inspector_width, 300.);
        app.left_inspector_width = 365.;
        frame(&ctx, &mut app, vec![]);
        let (output, left_width) = frame(&ctx, &mut app, vec![]);
        assert!(left_width >= app.left_inspector_width);
        let outliner = header_position(&output, "Parts");
        let properties = header_position(&output, "Properties");
        assert!(outliner.x < app.left_inspector_width && properties.x > 980.);
        drag_between(&ctx, &mut app, outliner, egui::pos2(1100., 250.));
        assert!(app.inspector_layout.is_empty(InspectorSide::Left));
        assert_eq!(frame(&ctx, &mut app, vec![]).1, 0.);
        assert!(
            app.inspector_layout
                .dock
                .as_ref()
                .unwrap()
                .pane_for(Outliner)
                .is_some()
        );

        let mut storage = Storage::default();
        app.persist_inspector_changes(&ctx, Some(&mut storage), false);
        assert!(storage.flushes > 0);
        assert!(!app.project.modified && app.dirty_since.is_none());
        let ctx = egui::Context::default();
        ctx.style_mut_of(ctx.theme(), |s| s.animation_time = 0.);
        let mut app = BenchUpApp::with_document(Document::default(), None, true);
        app.restore_inspector_preferences(&ctx, Some(&storage));
        assert!(app.inspector_layout.is_empty(InspectorSide::Left));
        assert_eq!(app.left_inspector_width, 365.);

        frame(&ctx, &mut app, vec![]);
        let (output, left_width) = frame(&ctx, &mut app, vec![]);
        assert_eq!(left_width, 0.);
        let drop_target_width = drag_between(
            &ctx,
            &mut app,
            header_position(&output, "Parts"),
            egui::pos2(12., 250.),
        );
        assert!(drop_target_width > 0. && drop_target_width < app.left_inspector_width);
        assert!(
            app.inspector_layout
                .left_dock
                .as_ref()
                .unwrap()
                .pane_for(Outliner)
                .is_some()
        );
        assert!(
            app.inspector_layout
                .dock
                .as_ref()
                .unwrap()
                .pane_for(Outliner)
                .is_none()
        );

        let (output, left_width) = frame(&ctx, &mut app, vec![]);
        assert!(left_width >= app.left_inspector_width);
        drag_between(
            &ctx,
            &mut app,
            header_position(&output, "Components"),
            egui::pos2(150., 995.),
        );
        let left = app.inspector_layout.left_dock.as_ref().unwrap();
        assert!(matches!(
            left,
            DockLayout::Split {
                horizontal: false,
                ..
            }
        ));
        assert!(left.pane_for(Components).is_some());
        assert!(
            app.inspector_layout
                .dock
                .as_ref()
                .unwrap()
                .pane_for(Components)
                .is_none()
        );
    }

    #[test]
    fn double_clicking_a_divider_merges_its_areas_and_saves_immediately() {
        for (parent_side, merge_side) in [(Side::Bottom, Side::Left), (Side::Right, Side::Top)] {
            let ctx = egui::Context::default();
            ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.);
            let mut app = BenchUpApp::with_document(Document::default(), None, true);
            for section in InspectorSection::ALL {
                set_section_open(&ctx, section.id(), section == InspectorSection::EntityInfo);
            }
            let mut dock = DockLayout::stack(&app.inspector_order);
            dock.dock(InspectorSection::Tags, 0, parent_side, 0);
            dock.dock(InspectorSection::Components, 0, merge_side, 0);
            app.inspector_layout = InspectorLayout::right_only(&app.inspector_order);
            app.inspector_layout.dock = Some(dock.clone());
            app.inspector_order = app.inspector_layout.order();
            let order = app.inspector_order;
            let mut storage = Storage::default();
            app.persist_inspector_changes(&ctx, Some(&mut storage), false);
            let flushes = storage.flushes;

            ui_frame(&ctx, &mut app, vec![]);
            let (_, rect) = ui_frame(&ctx, &mut app, vec![]);
            let pos = rect.center()
                - if parent_side == Side::Bottom {
                    egui::vec2(0., rect.height() / 4.)
                } else {
                    egui::vec2(rect.width() / 4., 0.)
                };
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            ui_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), button(true)]);
            ui_frame(&ctx, &mut app, vec![button(false)]);
            assert_eq!(app.inspector_layout.dock.as_ref(), Some(&dock));
            ui_frame(&ctx, &mut app, vec![button(true)]);
            ui_frame(&ctx, &mut app, vec![button(false)]);

            let mut expected = dock;
            let DockLayout::Split { first, .. } = &mut expected else { panic!() };
            **first = DockLayout::Stack {
                id: 0,
                sections: order[..order.len() - 1].to_vec(),
            };
            assert_eq!(app.inspector_layout.dock.as_ref(), Some(&expected));
            assert_eq!(app.inspector_order, order);
            assert!(!app.project.modified);
            assert!(app.dirty_since.is_none());
            app.persist_inspector_changes(&ctx, Some(&mut storage), false);
            assert!(storage.flushes > flushes);

            let restored_ctx = egui::Context::default();
            let mut restored = BenchUpApp::with_document(Document::default(), None, true);
            restored.restore_inspector_preferences(&restored_ctx, Some(&storage));
            assert_eq!(restored.inspector_layout.dock.as_ref(), Some(&expected));
            assert_eq!(restored.inspector_order, order);
            let _ = restored_ctx.run_test_ui(Default::default(), |ui| {
                assert_eq!(restored_header_open(ui, "components", true), Some(false));
                assert_eq!(restored_header_open(ui, "entity_info", false), Some(true));
            });
        }
    }

    #[test]
    fn tags_render_in_sidebar_and_disclosure_saves_without_model_edits() {
        let ctx = egui::Context::default();
        ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.);
        let mut app = BenchUpApp::with_document(Document::default(), None, true);
        app.doc.model.add_tag("Sample").unwrap();
        let model = app.doc.model.clone();
        for section in InspectorSection::ALL {
            set_section_open(&ctx, section.id(), section == InspectorSection::Tags);
        }
        ui_frame(&ctx, &mut app, vec![]);
        let (output, _) = ui_frame(&ctx, &mut app, vec![]);
        let header = header_position(&output, "Tags");
        assert!(header_position(&output, "Sample").y > header.y);
        let order = app.inspector_order;
        for pressed in [true, false] {
            ui_frame(
                &ctx,
                &mut app,
                vec![
                    egui::Event::PointerMoved(header),
                    egui::Event::PointerButton {
                        pos: header,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        let mut storage = Storage::default();
        app.persist_inspector_changes(&ctx, Some(&mut storage), false);
        assert!(storage.flushes > 0);
        assert!(!app.project.modified);
        assert_eq!(app.doc.model, model);
        let restored_ctx = egui::Context::default();
        let mut restored = BenchUpApp::with_document(Document::default(), None, true);
        restored.restore_inspector_preferences(&restored_ctx, Some(&storage));
        assert_eq!(restored.inspector_order, order);
        assert_eq!(restored.inspector_layout.dock, app.inspector_layout.dock);
        ui_frame(&restored_ctx, &mut restored, vec![]);
        let (output, _) = ui_frame(&restored_ctx, &mut restored, vec![]);
        header_position(&output, "Tags");
        let _ = restored_ctx.run_test_ui(egui::RawInput::default(), |ui| {
            ui.push_id("different_docked_or_floating_scope", |ui| {
                assert_eq!(restored_header_open(ui, "tags", true), Some(false));
            });
        });
    }
    #[test]
    fn docking_ratios_and_disclosures_save_immediately_without_model_edits() {
        let ctx = egui::Context::default();
        let mut app = BenchUpApp::with_document(Document::default(), None, true);
        let model = app.doc.model.clone();
        app.inspector_layout = InspectorLayout::right_only(&app.inspector_order);
        let mut storage = Storage::default();
        app.persist_inspector_changes(&ctx, Some(&mut storage), false);
        let dock = app.inspector_layout.dock.as_mut().unwrap();
        dock.dock(InspectorSection::Components, 0, Side::Right, 0);
        dock.dock(InspectorSection::Tags, 0, Side::Bottom, 0);
        if let DockLayout::Split { ratio, .. } = dock {
            *ratio = 0.35;
        }
        app.inspector_order = app.inspector_layout.order();
        set_section_open(&ctx, "components", false);
        let flushes = storage.flushes;
        // Layout changes must save even when the caller's legacy order flag is false.
        app.persist_inspector_changes(&ctx, Some(&mut storage), false);
        assert!(storage.flushes > flushes);
        let restored_ctx = egui::Context::default();
        let mut restored = BenchUpApp::with_document(Document::default(), None, true);
        restored.restore_inspector_preferences(&restored_ctx, Some(&storage));
        assert_eq!(restored.inspector_layout.dock, app.inspector_layout.dock);
        assert_eq!(restored.inspector_order, app.inspector_order);
        // A divider-only change saves independently of section order changes.
        if let Some(DockLayout::Split { ratio, .. }) = &mut restored.inspector_layout.dock {
            *ratio = 0.65;
        }
        let flushes = storage.flushes;
        restored.persist_inspector_changes(&restored_ctx, Some(&mut storage), false);
        assert!(storage.flushes > flushes);
        let mut refreshed = BenchUpApp::with_document(Document::default(), None, true);
        refreshed.restore_inspector_preferences(&restored_ctx, Some(&storage));
        assert_eq!(
            refreshed.inspector_layout.dock,
            restored.inspector_layout.dock
        );
        let _ = restored_ctx.run_test_ui(egui::RawInput::default(), |ui| {
            ui.push_id("different_docked_or_floating_scope", |ui| {
                assert_eq!(restored_header_open(ui, "components", true), Some(false));
            });
        });
        assert_eq!(app.doc.model, model);
        assert!(!app.project.modified);
        assert!(app.dirty_since.is_none());
    }
}
