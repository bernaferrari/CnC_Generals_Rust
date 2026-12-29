//! Per-WeaponSet-slot barrel cursors.
//!
//! C++ owns `m_curBarrel` and `m_numShotsForCurBarrel` on each `Weapon`, not
//! on the Object.  Main's host `Weapon` intentionally remains a small shared
//! stat record, so retain the equivalent mutable state next to the Object's
//! three concrete WeaponSet slots instead of widening every host Weapon
//! literal.

use super::*;

pub use generals_sim::weapon::WeaponInstanceState;

pub const WEAPON_BARREL_SLOT_COUNT: usize = 3;

impl AbsentState for [WeaponInstanceState; WEAPON_BARREL_SLOT_COUNT] {
    const ABSENT: &'static Self =
        &[const { WeaponInstanceState::new(1, 1, None) }; WEAPON_BARREL_SLOT_COUNT];
}

impl Object {
    /// Return the exact authored Weapon.ini identity that backs one currently
    /// attached slot.  This intentionally does not use readiness's historical
    /// SECONDARY→PRIMARY fallback: a hand-authored secondary with no template
    /// must not inherit PRIMARY's barrel configuration.
    fn weapon_barrel_source_name_for_slot(&self, slot: u8) -> Option<&str> {
        if self.thing.template.has_receiving_weapon_sets() || self.test_weapon_condition(8) {
            return self.selected_weapon_name(slot);
        }
        match slot {
            0 => self.thing.template.weapons.primary_weapon_name.as_deref(),
            1 => self.thing.template.weapons.secondary_weapon_name.as_deref(),
            2 => self.thing.template.weapons.tertiary_weapon_name.as_deref(),
            _ => None,
        }
    }

    fn shots_per_barrel_for_slot(&self, slot: u8) -> u32 {
        self.borrow_selected_native_weapon_rule(slot)
            .map_or(1, |rule| rule.shots_per_barrel.max(1) as u32)
    }

    /// Synchronize one slot's cursor configuration with its exact active
    /// WeaponSet source.  C++ discards a Weapon instance when a conditional
    /// WeaponSet changes, which resets its barrel cursor; retain that behavior
    /// without resetting unrelated slots.
    fn ensure_weapon_barrel_state_for_slot(&mut self, slot: u8) -> Option<&mut WeaponInstanceState> {
        let index = usize::from(slot);
        if index >= WEAPON_BARREL_SLOT_COUNT {
            return None;
        }

        let shots_per_barrel = self.shots_per_barrel_for_slot(slot);
        let source = self.weapon_barrel_source_name_for_slot(slot).map(str::to_owned);
        let state = &mut self.armament.firing.weapon_instances[index];
        state.bind_source(source.as_deref(), shots_per_barrel);
        Some(state)
    }

    /// Barrel selected for a concrete, currently attached slot before its next
    /// accepted shot.  `None` rejects unavailable slots rather than inventing
    /// a visual/event identity for a missing weapon.
    pub fn fired_barrel_for_slot(&mut self, slot: u8) -> Option<u8> {
        self.armament.slot(slot)?;
        let state = self.ensure_weapon_barrel_state_for_slot(slot)?;
        Some(state.fired_barrel())
    }

    /// Advance only the concrete slot which just fired.
    pub fn advance_weapon_barrel_after_shot(&mut self, slot: u8) {
        if self.armament.slot(slot).is_none() {
            return;
        }
        if let Some(state) = self.ensure_weapon_barrel_state_for_slot(slot) {
            state.advance_after_shot();
        }
    }

    /// Validated draw topology can later supply the actual barrel count for a
    /// slot.  Until then every authored weapon remains one-barrel, which is
    /// safer than guessing from a template or mesh name.
    pub fn set_weapon_barrel_count_for_slot(&mut self, slot: u8, barrel_count: u8) -> bool {
        let Some(state) = self.ensure_weapon_barrel_state_for_slot(slot) else {
            return false;
        };
        state.set_barrel_count(barrel_count);
        true
    }

    /// Runtime state for snapshot capture and focused visual consumers.
    pub fn weapon_barrel_state_for_slot(&self, slot: u8) -> Option<&WeaponInstanceState> {
        self.armament.firing.weapon_instances.get(usize::from(slot))
    }

    pub(in crate::game_logic) fn weapon_instance_revision(&self, slot: u8) -> Option<u64> {
        self.armament.slot(slot)?;
        self.armament
            .firing
            .weapon_revisions
            .get(usize::from(slot))
            .copied()
    }

    /// Snapshot the mutable cursor against the currently selected weapon.
    pub fn weapon_barrel_cursor_for_snapshot(&self, slot: u8) -> Option<(u8, u32)> {
        let state = self.weapon_barrel_state_for_slot(slot)?;
        Some(state.cursor_for_snapshot(
            self.weapon_barrel_source_name_for_slot(slot),
            self.shots_per_barrel_for_slot(slot),
        ))
    }

    /// Restore the two mutable cursor values after authored configuration has
    /// been re-derived.  A saved multi-barrel index is held losslessly until
    /// the W3D topology layer has validated its barrel count; single-barrel
    /// slots apply it immediately.  Invalid values then fail closed to a
    /// fresh cursor instead of indexing a nonexistent draw barrel.
    pub fn restore_weapon_barrel_runtime_for_slot(
        &mut self,
        slot: u8,
        current_barrel: u8,
        shots_left_on_barrel: u32,
    ) -> bool {
        // A pristine authored slot saves (0, 0) until its source is bound.
        // A slot without an authored source instead saves the plain (0, 1).
        if current_barrel == 0
            && self.weapon_barrel_state_for_slot(slot) == Some(&WeaponInstanceState::default())
            && (shots_left_on_barrel == 0
                || shots_left_on_barrel == 1
                    && self.weapon_barrel_source_name_for_slot(slot).is_none())
        {
            return true;
        }
        let Some(state) = self.ensure_weapon_barrel_state_for_slot(slot) else {
            return false;
        };
        state.restore_cursor(current_barrel, shots_left_on_barrel);
        true
    }

    /// Scatter sequences are restored after the saved WeaponSet and barrel
    /// cursors. Bind a pristine slot now so first fire cannot discard its sequence.
    pub(crate) fn restore_weapon_scatter_targets(
        &mut self,
        targets: &[Option<generals_sim::weapon::ScatterTargets>; WEAPON_BARREL_SLOT_COUNT],
    ) {
        for (slot, sequence) in targets.iter().enumerate() {
            if let Some(sequence) = sequence {
                if let Some(state) = self.ensure_weapon_barrel_state_for_slot(slot as u8) {
                    state.restore_scatter_targets(Some(sequence.clone()));
                }
            } else if let Some(states) = self.armament.firing.weapon_instances.present_mut() {
                states[slot].restore_scatter_targets(None);
            }
        }
        self.armament.firing.weapon_instances.clear_if_default();
    }

    /// Reset all slot cursors when a WeaponSet binding is replaced.  The
    /// caller first compares active source identities so ordinary flag writes
    /// that leave the set unchanged do not erase a live firing sequence.
    pub fn reset_weapon_barrel_states(&mut self) {
        let firing = &mut self.armament.firing;
        firing.weapon_instances = Rare::default();
        for revision in &mut firing.weapon_revisions {
            *revision = revision.wrapping_add(1);
        }
    }

    /// Reset only one slot when host code replaces that slot's concrete
    /// `Weapon` directly.  Most runtime condition changes retain their
    /// authored source identity and are handled by `ensure_*`; direct residual
    /// upgrades have no such identity, so they must say that a new instance
    /// was installed instead of inheriting an old barrel cursor.
    pub fn reset_weapon_barrel_state_for_slot(&mut self, slot: u8) {
        let index = usize::from(slot);
        let firing = &mut self.armament.firing;
        let Some(revision) = firing.weapon_revisions.get_mut(index) else {
            return;
        };
        *revision = revision.wrapping_add(1);
        if let Some(states) = firing.weapon_instances.present_mut() {
            states[index] = WeaponInstanceState::default();
            firing.weapon_instances.clear_if_default();
        }
    }

    /// Install or remove a concrete standard WeaponSet slot as one atomic
    /// replacement.
    ///
    /// C++ `WeaponSet::updateWeaponSet` deletes the old `Weapon` and allocates
    /// a new one whenever its selected template set changes.  The narrow host
    /// residuals which model that transition must use this helper rather than
    /// assigning a field directly, so only the replaced slot loses its mutable
    /// barrel cursor.  Do not use it for a same-instance stat adjustment (for
    /// example a horde bonus): that must retain the current cursor.
    pub fn replace_weapon_set_slot(&mut self, slot: u8, weapon: Option<Weapon>) -> bool {
        match slot {
            0 => self.armament.weapon = weapon,
            1 => self.armament.secondary_weapon = weapon.map(Box::new),
            2 => self.armament.tertiary_weapon = weapon.map(Box::new),
            _ => return false,
        }
        self.reset_weapon_barrel_state_for_slot(slot);
        true
    }

    pub(crate) fn active_weapon_barrel_source_identities(&self) -> [Option<String>; 3] {
        std::array::from_fn(|slot| {
            self.weapon_barrel_source_name_for_slot(slot as u8)
                .map(ToOwned::to_owned)
        })
    }

    pub(crate) fn reset_weapon_barrel_states_if_sources_changed(
        &mut self,
        previous_sources: [Option<String>; 3],
    ) {
        if previous_sources != self.active_weapon_barrel_source_identities() {
            self.reset_weapon_barrel_states();
        }
    }
}
