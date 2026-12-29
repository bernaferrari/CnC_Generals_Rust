//! CPP InGameUI.cpp3173/3203: local selection changes stamp their mutation frame.
use super::super::*;

impl GameLogic {
    /// Called by the local UI producer, after selecting its drawable. Enemy
    /// objects may be selected too; controlling-player identity is not a gate.
    pub(crate) fn admit_local_drawable_selected(&mut self, id: ObjectId) {
        if !self.objects.get(&id).is_some_and(|object| object.status.selected)
            || self.selection.selected_objects.contains(&id)
        {
            return;
        }
        // Original selected drawable list uses push_front.
        self.selection.selected_objects.insert(0, id);
        self.selection.selection_changed_frame = self.timing.frame;
    }

    /// Removal does not require the object still to exist (onDelete boundary).
    pub(crate) fn admit_local_drawable_deselected(&mut self, id: ObjectId) {
        if self.selection.selected_objects.contains(&id) {
            self.selection.selected_objects.retain(|selected| *selected != id);
            self.selection.selection_changed_frame = self.timing.frame;
        }
    }

    /// Object-local hidden/status/contain effects cannot borrow their world.
    /// Their driving operation admits the actual deselect before continuing.
    pub(crate) fn admit_object_drawable_deselection(&mut self, id: ObjectId) {
        if self.objects.get(&id).is_none_or(|object| !object.status.selected) {
            self.deselect_drawable(id);
        }
    }

    pub(crate) fn apply_player_drawable_selection(
        &mut self,
        player_id: u32,
        ids: &[ObjectId],
        replace: bool,
    ) {
        let Some(player) = self.roster.players.get(&player_id) else {
            return;
        };
        let local = self.is_local_player(player_id);
        let previous = if replace {
            player.selected_objects.clone()
        } else {
            Vec::new()
        };
        for id in previous {
            if let Some(object) = self.objects.get_mut(&id) {
                object.deselect();
            }
            if local {
                self.admit_local_drawable_deselected(id);
            }
        }
        if replace
            && let Some(player) = self.roster.players.get_mut(&player_id)
        {
            player.selected_objects.clear();
        }
        for &id in ids {
            if let Some(object) = self.objects.get_mut(&id) {
                object.select();
            } else {
                continue;
            }
            if local {
                self.admit_local_drawable_selected(id);
            }
            let Some(player) = self.roster.players.get_mut(&player_id) else {
                return;
            };
            let selected = &mut player.selected_objects;
            if !selected.contains(&id) {
                selected.push(id);
            }
        }
    }

    pub(crate) fn clear_player_drawable_selection(&mut self, player_id: u32) {
        let ids = self
            .roster.players
            .get(&player_id)
            .map(|p| p.selected_objects.clone())
            .unwrap_or_default();
        for id in ids {
            self.deselect_drawable(id);
        }
    }

    /// ScriptActions calls the local UI directly, bypassing the normal
    /// GameLogic selection filter and synthesized VoiceSelect.
    pub(in crate::game_logic) fn force_select_local_drawable(
        &mut self,
        id: ObjectId,
    ) -> Option<(u32, Vec3)> {
        let player_id = self.local_player_id()?;
        let object = self.objects.get(&id).filter(|object| object.display.visuals.has_drawable)?;
        let position = object.get_position();
        for previous in std::mem::take(&mut self.selection.selected_objects) {
            if let Some(object) = self.objects.get_mut(&previous) {
                object.deselect();
            }
        }
        let object = self.objects.get_mut(&id).expect("validated selection target");
        object.select_drawable_unconditionally();
        object.flash_as_selected();
        self.admit_local_drawable_selected(id);
        self.client_visible_contained_flash_as_selected(id);
        self.roster.players
            .get_mut(&player_id)
            .expect("validated local player")
            .selected_objects = vec![id];
        Some((player_id, position))
    }

    pub(crate) fn is_local_selection_player(&self, id: u32) -> bool {
        self.is_local_player(id)
    }

    /// Direct `TheInGameUI->selectDrawable` admission used by
    /// `SpawnBehavior::computeAggregateStates`. The UI half is deliberately
    /// not gated by `Object::isMassSelectable`; the follow-on logical player
    /// selection is, matching `GameLogic::selectObject(..., false, ...)`.
    pub(in crate::game_logic) fn admit_spawn_aggregate_drawable_selection(
        &mut self,
        id: ObjectId,
    ) -> bool {
        let newly_selected = {
            let Some(object) = self.objects.get_mut(&id) else {
                return false;
            };
            if object.status.selected {
                false
            } else {
                object.select_drawable_unconditionally();
                object.flash_as_selected();
                true
            }
        };
        if !newly_selected {
            return false;
        }
        self.admit_local_drawable_selected(id);
        self.client_visible_contained_flash_as_selected(id);
        let mass_selectable = self.objects.get(&id).is_some_and(|object| {
            object.is_selectable() && !object.is_kind_of(KindOf::Structure)
        });
        if mass_selectable && let Some(player_id) = self.local_player_id() {
            if let Some(player) = self.roster.players.get_mut(&player_id)
                && !player.selected_objects.contains(&id)
            {
                player.selected_objects.push(id);
            }
        }
        true
    }
}
