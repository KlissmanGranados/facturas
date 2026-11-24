use std::collections::HashSet;

/// State of the "select all" checkbox over the current results.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MasterState {
    None,
    Partial,
    All,
}

/// Invoices checked in the current results (every page), kept in result order.
#[derive(Debug, Default, Clone)]
pub struct Selection {
    available: Vec<i64>,
    selected: HashSet<i64>,
}

impl Selection {
    /// New results from a new search: nothing stays selected.
    pub fn reset(&mut self, ids: impl IntoIterator<Item = i64>) {
        self.available = ids.into_iter().collect();
        self.selected.clear();
    }

    /// The same search reloaded: keeps the selected ids that are still present.
    pub fn sync(&mut self, ids: impl IntoIterator<Item = i64>) {
        self.available = ids.into_iter().collect();
        let present: HashSet<i64> = self.available.iter().copied().collect();
        self.selected.retain(|id| present.contains(id));
    }

    pub fn toggle(&mut self, id: i64) {
        if !self.selected.remove(&id) && self.available.contains(&id) {
            self.selected.insert(id);
        }
    }

    /// Selects every result, or none when all of them were already selected.
    pub fn toggle_all(&mut self) {
        if self.state() == MasterState::All {
            self.selected.clear();
        } else {
            self.selected = self.available.iter().copied().collect();
        }
    }

    pub fn is_selected(&self, id: i64) -> bool {
        self.selected.contains(&id)
    }

    pub fn count(&self) -> usize {
        self.selected.len()
    }

    pub fn state(&self) -> MasterState {
        if self.selected.is_empty() {
            MasterState::None
        } else if self.selected.len() == self.available.len() {
            MasterState::All
        } else {
            MasterState::Partial
        }
    }

    /// Selected ids in result order.
    pub fn ids(&self) -> Vec<i64> {
        self.available
            .iter()
            .copied()
            .filter(|id| self.selected.contains(id))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded(ids: &[i64]) -> Selection {
        let mut selection = Selection::default();
        selection.reset(ids.iter().copied());
        selection
    }

    #[test]
    fn rows_toggle_and_the_master_state_follows() {
        let mut selection = loaded(&[1, 2, 3]);
        assert_eq!(selection.state(), MasterState::None);
        assert_eq!(selection.count(), 0);
        selection.toggle(2);
        assert!(selection.is_selected(2));
        assert_eq!(selection.state(), MasterState::Partial);
        assert_eq!(selection.count(), 1);
        selection.toggle(1);
        selection.toggle(3);
        assert_eq!(selection.state(), MasterState::All);
        selection.toggle(2);
        assert!(!selection.is_selected(2));
        assert_eq!(selection.state(), MasterState::Partial);
    }

    #[test]
    fn master_selects_every_result_then_none() {
        let mut selection = loaded(&[5, 6, 7]);
        selection.toggle(6);
        selection.toggle_all();
        assert_eq!(selection.state(), MasterState::All);
        assert_eq!(selection.ids(), vec![5, 6, 7]);
        selection.toggle_all();
        assert_eq!(selection.state(), MasterState::None);
        assert!(selection.ids().is_empty());
    }

    #[test]
    fn ids_follow_the_result_order() {
        let mut selection = loaded(&[9, 3, 4]);
        selection.toggle(4);
        selection.toggle(9);
        assert_eq!(selection.ids(), vec![9, 4]);
    }

    #[test]
    fn sync_drops_vanished_ids_and_keeps_the_rest() {
        let mut selection = loaded(&[1, 2, 3]);
        selection.toggle(1);
        selection.toggle(3);
        selection.sync([3, 4]);
        assert_eq!(selection.ids(), vec![3]);
        assert_eq!(selection.count(), 1);
        assert_eq!(selection.state(), MasterState::Partial);
        selection.sync([3]);
        assert_eq!(selection.state(), MasterState::All);
    }

    #[test]
    fn reset_clears_the_selection() {
        let mut selection = loaded(&[1, 2]);
        selection.toggle_all();
        selection.reset([1, 2]);
        assert_eq!(selection.count(), 0);
        assert_eq!(selection.state(), MasterState::None);
    }

    #[test]
    fn unknown_ids_cannot_be_selected_and_empty_results_are_never_all() {
        let mut selection = loaded(&[1]);
        selection.toggle(42);
        assert_eq!(selection.count(), 0);
        let mut empty = loaded(&[]);
        assert_eq!(empty.state(), MasterState::None);
        empty.toggle_all();
        assert_eq!(empty.state(), MasterState::None);
    }
}
