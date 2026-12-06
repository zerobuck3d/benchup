//! The selection helpers shared by the planning stages: parts that are highlighted
//! when selected in the model and selected when clicked.
use super::*;
use cutting_view::Pick;

impl BenchUpApp {
    /// The given objects that are selected, directly, through an enclosing group, or
    /// through their own faces and edges.
    pub(super) fn selected_parts(&self, objects: impl IntoIterator<Item = u64>) -> BTreeSet<u64> {
        let model = &self.doc.model;
        objects
            .into_iter()
            .filter(|id| {
                std::iter::successors(Some(*id), |id| model.parent(*id))
                    .any(|id| self.selected.contains(&id))
                    || model
                        .objects
                        .get(id)
                        .is_some_and(|object| !object.entities.is_disjoint(&self.selected))
            })
            .collect()
    }

    /// Selects clicked parts. Parts from different groups are selected through their
    /// enclosing groups in the deepest context they share, because a selection stays
    /// inside one editing context. `keep_scope` stores what the stage covered before
    /// the first click, so the stage does not shrink to the clicked parts.
    pub(super) fn select_parts(
        &mut self,
        pick: Pick,
        ctx: &egui::Context,
        keep_scope: fn(&mut Self) -> &mut Option<BTreeSet<u64>>,
    ) {
        let model = &self.doc.model;
        let objects: Vec<u64> = pick
            .objects
            .into_iter()
            .filter(|id| model.contains_entity(id))
            .collect();
        let ancestors = |id: u64| -> Vec<Option<u64>> {
            let mut chain: Vec<_> = std::iter::successors(model.parent(id), |id| model.parent(*id))
                .map(Some)
                .collect();
            chain.push(None);
            chain
        };
        let Some(&first) = objects.first() else {
            return;
        };
        let chains: Vec<_> = objects.iter().map(|id| ancestors(*id)).collect();
        let context = chains[0]
            .iter()
            .find(|context| chains.iter().all(|chain| chain.contains(context)))
            .copied()
            .flatten();
        let targets: BTreeSet<u64> = objects
            .iter()
            .filter_map(|id| {
                std::iter::successors(Some(*id), |id| model.parent(*id))
                    .find(|id| model.parent(*id) == context)
            })
            .collect();
        let additive = pick.additive && model.edit_context == context;
        let anchor = targets.first().copied().unwrap_or(first);
        let selected = self.selected.clone();
        keep_scope(self).get_or_insert(selected);
        if !self.prepare_outliner_selection(anchor, ctx) {
            return;
        }
        if additive {
            for target in targets {
                if !self.selected.remove(&target) {
                    self.selected.insert(target);
                }
            }
        } else {
            self.selected = targets;
        }
        self.outliner_anchor = None;
        self.hover = None;
        ctx.request_repaint();
    }
}
