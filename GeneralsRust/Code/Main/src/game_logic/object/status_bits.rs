use generals_sim::object::locomotor::FinalPosition;
use super::*;
use game_engine::common::system::object_status_types::ObjectStatusMaskType as Mask;
use generals_sim::scripting::object_actions::ObjectPanelFlag;
use generals_sim::stealth_detector::{DetectorState, StealthDetectorUpdateModuleData};

const PROJECTED_STATUS_MASK: u64 =
    Mask::STEALTHED.bits() | Mask::DETECTED.bits() | Mask::BOOBY_TRAPPED.bits();

fn implied_script_disable_deadline(active: bool) -> u32 {
    use game_engine::common::game_common::{FOREVER, NEVER};
    if active { FOREVER } else { NEVER }
}

#[derive(PartialEq, Eq)]
enum AiTransitionOrigin {
    External,
    StateResult,
}

impl Object {
    pub fn select(&mut self) {
        if self.is_selectable() {
            self.select_drawable_unconditionally();
        }
    }

    /// InGameUI::selectDrawable can be called without the GameLogic selection filter.
    pub(in crate::game_logic) fn select_drawable_unconditionally(&mut self) {
        self.status.selected = true;
    }

    pub fn deselect(&mut self) {
        self.status.selected = false;
    }

    /// C++ `Drawable::m_hidden || m_hiddenByStealth`.
    #[inline]
    pub fn drawable_is_effectively_hidden(&self) -> bool {
        generals_presentation::draw::drawable_is_hidden(
            self.display.appearance.drawable_hidden,
            self.display.appearance.camo_stealth_look == 5,
        )
    }

    /// C++ `Drawable::setDrawableHidden` → `updateHiddenStatus`.
    pub fn set_drawable_hidden(&mut self, hidden: bool) {
        if self.display.appearance.drawable_hidden == hidden {
            return;
        }
        self.display.appearance.drawable_hidden = hidden;
        self.update_drawable_hidden_status();
    }

    /// C++ `Drawable::updateHiddenStatus` — deselect when hidden/stealth-invisible.
    pub fn update_drawable_hidden_status(&mut self) {
        if self.drawable_is_effectively_hidden() && self.status.selected {
            self.deselect();
        }
    }

    /// Host combat: mark attacking and log for GameWorld status channel.
    pub fn set_status_attacking(&mut self, attacking: bool) {
        self.status.attacking = attacking;
        // AIStates.cpp:5544/5688 pairs OBJECT_STATUS_IS_ATTACKING with
        // MODELCONDITION_ATTACKING at attack-state enter/exit.
        let bit = 1u128 << crate::game_logic::host_enum_table_residual::MC_BIT_ATTACKING;
        if attacking {
            self.model_condition_bits |= bit;
        } else {
            self.model_condition_bits &= !bit;
        }
    }

    /// C++ Object::setStatus writes the firing bit. The helper observes it.
    pub fn set_status_firing_weapon(&mut self, firing: bool) {
        self.status.is_firing_weapon = firing;
    }

    /// Host weapon aim residual + status channel log.
    pub fn set_status_aiming_weapon(&mut self, aiming: bool) {
        self.status.is_aiming_weapon = aiming;
    }

    /// Host stealth residual + status channel log.
    pub fn set_status_stealthed(&mut self, stealthed: bool) {
        self.status.stealthed = stealthed;
    }

    /// Host detection residual + status channel log.
    pub fn set_status_detected(&mut self, detected: bool) {
        self.status.detected = detected;
    }

    /// Raw mask consumers receive a projection of canonical ObjectStatus.
    /// Visibility and BOOBY_TRAPPED remain stored only in ObjectStatus; the
    /// mask bit is retained at the Xfer boundary for C++ wire parity.
    pub(crate) fn object_status_mask_for_queries(&self) -> u64 {
        let mut bits = self.core.object_status_bits & !PROJECTED_STATUS_MASK;
        if self.status.stealthed {
            bits |= Mask::STEALTHED.bits();
        }
        if self.status.detected {
            bits |= Mask::DETECTED.bits();
        }
        if self.status.booby_trapped {
            bits |= Mask::BOOBY_TRAPPED.bits();
        }
        bits
    }

    pub(crate) fn apply_object_status_mask_bits(&mut self, mask: u64) {
        self.status.stealthed |= mask & Mask::STEALTHED.bits() != 0;
        self.status.detected |= mask & Mask::DETECTED.bits() != 0;
        self.status.booby_trapped |= mask & Mask::BOOBY_TRAPPED.bits() != 0;
        self.core.object_status_bits |= mask & !PROJECTED_STATUS_MASK;
    }

    pub(crate) fn clear_object_status_mask_bits(&mut self, mask: u64) {
        if mask & Mask::STEALTHED.bits() != 0 {
            self.status.stealthed = false;
        }
        if mask & Mask::DETECTED.bits() != 0 {
            self.status.detected = false;
        }
        if mask & Mask::BOOBY_TRAPPED.bits() != 0 {
            self.status.booby_trapped = false;
        }
        self.core.object_status_bits &= !mask;
    }

    /// Host EMP disable residual + status channel log.
    pub fn set_status_disabled_emp(&mut self, disabled: bool) {
        let was_disabled = self.has_disabled_type();
        self.status.disabled_emp = disabled;
        self.note_disabled_status_transition(was_disabled);
    }

    /// Host weapon jam residual + status channel log.
    pub fn set_status_weapons_jammed(&mut self, jammed: bool) {
        self.status.weapons_jammed = jammed;
    }

    pub fn set_status_moving(&mut self, moving: bool) {
        self.status.moving = moving;
        let mc = 1u128 << crate::game_logic::host_enum_table_residual::MC_BIT_MOVING;
        let dock = crate::game_logic::host_enum_table_residual::moving_model_bit();
        let dock_mask = 1u128 << dock;
        if moving {
            self.model_condition_bits |= mc;
            if dock != crate::game_logic::host_enum_table_residual::MC_BIT_MOVING {
                self.model_condition_bits |= dock_mask;
            }
        } else {
            self.model_condition_bits &= !mc;
            if dock != crate::game_logic::host_enum_table_residual::MC_BIT_MOVING {
                self.model_condition_bits &= !dock_mask;
            }
        }
    }

    /// Clears `MODELCONDITION_MOVING` only. Does not touch `status.moving`.
    pub fn clear_moving_model_bits(&mut self) {
        let mc = 1u128 << crate::game_logic::host_enum_table_residual::MC_BIT_MOVING;
        let dock = crate::game_logic::host_enum_table_residual::moving_model_bit();
        self.model_condition_bits &= !mc;
        if dock != crate::game_logic::host_enum_table_residual::MC_BIT_MOVING {
            self.model_condition_bits &= !(1u128 << dock);
        }
    }

    /// C++ `AIInternalMoveToState::update` cliff model (AIStates.cpp:1805-1841).
    /// Model bits only. `unpinched_cliff` is pathfinder `CELL_CLIFF` and not pinched.
    pub fn stamp_internal_move_cliff_model(&mut self, unpinched_cliff: bool) {
        let climb = 1u128 << crate::game_logic::host_enum_table_residual::climbing_model_bit();
        let rappel = 1u128 << crate::game_logic::host_enum_table_residual::rappelling_model_bit();
        let moving = 1u128 << crate::game_logic::host_enum_table_residual::MC_BIT_MOVING;
        let dock = crate::game_logic::host_enum_table_residual::moving_model_bit();
        if unpinched_cliff && self.motion.locomotor.moving_backwards {
            self.model_condition_bits &= !climb;
            self.model_condition_bits |= rappel | moving;
        } else if unpinched_cliff {
            self.model_condition_bits &= !rappel;
            self.model_condition_bits |= climb | moving;
        } else {
            self.model_condition_bits &= !(climb | rappel);
            self.model_condition_bits |= moving;
        }
        if dock != crate::game_logic::host_enum_table_residual::MC_BIT_MOVING {
            self.model_condition_bits |= 1u128 << dock;
        }
    }

    /// Compatibility for labels-only callers. New terrain producers supply an
    /// exact receiving identity through stamp_pending_waypoint instead.
    pub fn stamp_pending_waypoint_labels(
        &mut self,
        labels: impl IntoIterator<Item = impl Into<String>>,
    ) {
        self.motion.navigation.pending_waypoint_id = None;
        self.motion.navigation.pending_waypoint_labels = labels.into_iter().map(Into::into).collect();
    }

    pub(crate) fn stamp_pending_waypoint(&mut self, id: u32, labels: [String; 3]) {
        self.motion.navigation.pending_waypoint_id = Some(id);
        self.motion.navigation.pending_waypoint_labels = labels.into();
    }

    /// Nonexact Follow publishes its terminal; Exact publishes its admitted
    /// start on exit. The producer already selected the correct identity.
    pub fn commit_completed_waypoint_labels(&mut self) {
        if self.motion.navigation.pending_waypoint_id.is_some() || !self.motion.navigation.pending_waypoint_labels.is_empty() {
            self.motion.navigation.completed_waypoint_id = self.motion.navigation.pending_waypoint_id.take();
            self.motion.navigation.completed_waypoint_labels = std::mem::take(&mut self.motion.navigation.pending_waypoint_labels);
        }
    }

    /// The locomotor reached the admitted route's final node. Ordinary Follow
    /// publishes its terminal here; Panic owns its separate next-waypoint step.
    /// Cancellation must use clear_pending_waypoint_labels instead.
    pub(crate) fn note_waypoint_path_arrival(&mut self) {
        if !matches!(self.ai_state(), AIState::Panic) {
            self.commit_completed_waypoint_labels();
        }
    }

    pub fn clear_pending_waypoint_labels(&mut self) {
        self.unit_ai_runtime.set_linked_waypoint(None);
        // AIFollowWaypointPathExactState::onExit publishes m_lastWaypoint even
        // for an interrupted command. Ordinary Follow has no such exit effect.
        if self.motion.navigation.is_exact_path && self.motion.navigation.pending_waypoint_id.is_some() {
            self.commit_completed_waypoint_labels();
        }
        self.motion.navigation.pending_waypoint_id = None;
        self.motion.navigation.pending_waypoint_labels.clear();
    }

    /// AIUpdate.cpp993/1117: one actual AI-update observation, then next wake
    /// clears it before the new state update. Presentation/query never clears.
    pub(crate) fn begin_waypoint_completion_observation(&mut self) {
        self.motion.navigation.completed_waypoint_id = None;
        self.motion.navigation.completed_waypoint_labels.clear();
    }

    pub fn set_status_disabled_hacked(&mut self, v: bool) {
        let was_disabled = self.has_disabled_type();
        self.status.disabled_hacked = v;
        self.note_disabled_status_transition(was_disabled);
    }

    pub fn set_status_disabled_unmanned(&mut self, v: bool) {
        let was_disabled = self.has_disabled_type();
        self.status.disabled_unmanned = v;
        self.note_disabled_status_transition(was_disabled);
    }

    pub fn set_status_disabled_paralyzed(&mut self, v: bool) {
        let was_disabled = self.has_disabled_type();
        self.status.disabled_paralyzed = v;
        self.note_disabled_status_transition(was_disabled);
    }

    pub fn set_status_disabled_subdued(&mut self, v: bool) {
        let was_disabled = self.has_disabled_type();
        self.status.disabled_subdued = v;
        self.note_disabled_status_transition(was_disabled);
    }

    /// C++ Object::setStatus / clearStatus residual via StatusBitsUpgrade.
    pub fn apply_status_bits_upgrade_masks(
        &mut self,
        set_names: &[&str],
        clear_names: &[&str],
    ) -> (u32, u32) {
        use crate::game_logic::host_status_bits_upgrade::{
            apply_status_bits_upgrade, object_status_mask_from_names, status_bits_has,
        };
        // Older value fixtures/snapshots may carry only one representation.
        // Normalize the effective construction status before applying a mask.
        let uc_before = self.under_construction_status();
        self.set_status_under_construction(uc_before);
        let before = self.object_status_mask_for_queries();
        let after = apply_status_bits_upgrade(before, set_names, clear_names);
        // StatusBitsUpgrade calls Object::setStatus then Object::clearStatus.
        // Keep projected statuses in ObjectStatus alone; expose their legacy
        // mask bits only through object_status_mask_for_queries/Xfer.
        self.status.stealthed = after & Mask::STEALTHED.bits() != 0;
        self.status.detected = after & Mask::DETECTED.bits() != 0;
        self.status.booby_trapped = after & Mask::BOOBY_TRAPPED.bits() != 0;
        self.core.object_status_bits = after & !PROJECTED_STATUS_MASK;
        if status_bits_has(self.core.object_status_bits, "DESTROYED") {
            self.status.destroyed = true;
        }
        let uc_after = status_bits_has(self.core.object_status_bits, "UNDER_CONSTRUCTION");
        self.status.under_construction = uc_after;
        if uc_after && !uc_before {
            self.work.construction.power_admitted = false;
        }
        if status_bits_has(self.core.object_status_bits, "REPULSOR") {
            self.status.repulsor = true;
        }
        if status_bits_has(self.core.object_status_bits, "SOLD") {
            // best-effort: sold residual if field exists
            let _ = self.status.sold;
            self.status.sold = true;
        }
        let set_m = object_status_mask_from_names(set_names);
        let clear_m = object_status_mask_from_names(clear_names);
        let set_count = set_m.count_ones();
        let clear_count = (before & clear_m).count_ones();
        (set_count, clear_count)
    }

    pub fn has_object_status_bit(&self, name: &str) -> bool {
        if name.eq_ignore_ascii_case("STEALTHED") {
            return self.status.stealthed;
        }
        if name.eq_ignore_ascii_case("DETECTED") {
            return self.status.detected;
        }
        if name.eq_ignore_ascii_case("BOOBY_TRAPPED") {
            return self.status.booby_trapped;
        }
        // The three projected bits are handled above. All remaining bits use the stored mask.
        crate::game_logic::host_status_bits_upgrade::status_bits_has(self.core.object_status_bits, name)
    }

    fn set_flammable_model_condition(&mut self, bit: u32, active: bool) {
        let mask = 1u128 << bit;
        let next = if active {
            self.model_condition_bits | mask
        } else {
            self.model_condition_bits & !mask
        };
        if next != self.model_condition_bits {
            self.model_condition_bits = next;
            self.display.visuals.visual_draw_state_revision =
                self.display.visuals.visual_draw_state_revision.saturating_add(1).max(1);
        }
    }

    fn apply_flammable_ignition_visuals(
        &mut self,
        source: Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
        body_fx: &mut BodyStateFxReceiver<'_>,
    ) {
        self.apply_status_bits_upgrade_masks(&["AFLAME"], &[]);
        if let Some(fire) = self.condition.damage.fire_spread.as_mut() {
            fire.body_aflame = true;
        }
        body_fx(self, BodyStateFx::BodyParticleState, source);
        self.set_flammable_model_condition(
            crate::game_logic::host_enum_table_residual::aflame_model_bit(),
            true,
        );
    }

    pub(super) fn apply_flammable_ignite_visuals_with_body_fx(
        &mut self,
        source: Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
        frame: u32,
        body_fx: &mut BodyStateFxReceiver<'_>,
    ) {
        self.apply_flammable_ignition_visuals(source, body_fx);
        // FlammableUpdate::tryToIgnite starts sound and spreading before
        // committing the private status and wake timers.
        body_fx(self, BodyStateFx::FlammableIgnition { frame }, source);
        if let Some(fire) = self.condition.damage.fire_spread.as_mut() {
            fire.finish_ignition(frame);
        }
    }

    #[cfg(test)]
    pub(super) fn apply_flammable_ignite_visuals(&mut self) {
        self.apply_flammable_ignition_visuals(None, &mut Object::standalone_body_fx);
    }

    /// FlammableUpdate.cpp:119–123 sets the Object and model burn bits.
    pub(in crate::game_logic) fn apply_flammable_smoldering_visuals(&mut self) {
        self.apply_status_bits_upgrade_masks(&["BURNED"], &[]);
        self.set_flammable_model_condition(
            crate::game_logic::host_enum_table_residual::smoldering_model_bit(),
            true,
        );
    }

    /// FlammableUpdate.cpp:139–142 clears Object AFLAME, updates Body
    /// particles, then clears the model condition.
    pub(in crate::game_logic) fn apply_flammable_extinguish_visuals_with_body_fx(
        &mut self,
        body_fx: &mut BodyStateFxReceiver<'_>,
    ) {
        self.apply_status_bits_upgrade_masks(&[], &["AFLAME"]);
        body_fx(self, BodyStateFx::BodyParticleState, None);
        self.set_flammable_model_condition(
            crate::game_logic::host_enum_table_residual::aflame_model_bit(),
            false,
        );
    }

    /// C++ `Object::isScriptUnsellable`.
    pub fn is_script_unsellable(&self) -> bool {
        self.core.script_unsellable
    }

    /// C++ `setScriptStatus(OBJECT_STATUS_SCRIPT_UNSELLABLE)`.
    pub fn set_script_unsellable(&mut self, v: bool) {
        self.core.script_unsellable = v;
    }

    /// C++ `Object::markSingleUseCommandUsed`.
    pub fn mark_single_use_command_used(&mut self) {
        self.core.single_use_command_used = true;
    }

    /// C++ `OBJECT_STATUS_SCRIPT_UNSTEALTHED`.
    pub fn is_script_unstealthed(&self) -> bool {
        self.core.script_unstealthed
    }

    /// C++ `setScriptStatus(OBJECT_STATUS_SCRIPT_UNSTEALTHED, !enabled)`.
    pub fn set_script_unstealthed(&mut self, v: bool) {
        self.core.script_unstealthed = v;
    }

    /// C++ `OBJECT_STATUS_SCRIPT_TARGETABLE` (map `objectTargetable`).
    pub fn is_script_targetable(&self) -> bool {
        self.core.script_targetable
    }

    /// C++ `setScriptStatus(OBJECT_STATUS_SCRIPT_TARGETABLE)`.
    pub fn set_script_targetable(&mut self, v: bool) {
        self.core.script_targetable = v;
    }

    /// C++ `ActiveBody::isIndestructible`.
    pub fn is_indestructible(&self) -> bool {
        self.active_body_ledger.indestructible
    }

    /// C++ `ActiveBody::setIndestructible` flag write (tower mirror is GameLogic).
    pub fn set_indestructible(&mut self, v: bool) {
        self.active_body_ledger.indestructible = v;
    }

    fn note_disabled_status_transition(&mut self, was_disabled: bool) {
        // CPP Object.h559: disabled edges observe only m_disabledMask.
        // UNDER_CONSTRUCTION belongs to Main action eligibility, not this mask.
        let disabled = self.has_disabled_type();
        if disabled != was_disabled {
            self.on_disabled_edge(disabled);
        }
    }

    /// C++ DISABLED_SCRIPT_DISABLED.
    pub fn set_status_disabled_script_disabled(&mut self, v: bool) {
        let was_disabled = self.has_disabled_type();
        self.status.disabled_script_disabled = v;
        self.status.disabled_script_disabled_until_frame = implied_script_disable_deadline(v);
        self.note_disabled_status_transition(was_disabled);
    }

    /// C++ DISABLED_SCRIPT_UNDERPOWERED.
    pub fn set_status_disabled_script_underpowered(&mut self, v: bool) {
        let was_disabled = self.has_disabled_type();
        self.status.disabled_script_underpowered = v;
        self.status.disabled_script_underpowered_until_frame = implied_script_disable_deadline(v);
        self.note_disabled_status_transition(was_disabled);
    }

    /// C++ DISABLED_HELD (Battle Bus second life / contain freeze).
    pub fn set_status_disabled_held(&mut self, v: bool) {
        let was_disabled = self.has_disabled_type();
        self.set_held_mask_without_callbacks(v);
        self.note_disabled_status_transition(was_disabled);
    }

    pub(crate) fn set_held_mask_without_callbacks(&mut self, held: bool) {
        use game_engine::common::game_common::{FOREVER, NEVER};
        self.status.disabled_held = held;
        self.status.disabled_held_until_frame = if held { FOREVER } else { NEVER };
    }

    pub(crate) fn held_disable_deadline(&self) -> u32 {
        use game_engine::common::game_common::{FOREVER, NEVER};
        let deadline = self.status.disabled_held_until_frame;
        if self.status.disabled_held && deadline == NEVER {
            return FOREVER;
        }
        deadline
    }

    /// C++ OBJECT_STATUS_MISSILE_KILLING_SELF.
    pub fn set_status_missile_killing_self(&mut self, v: bool) {
        self.status.missile_killing_self = v;
    }

    pub fn is_script_disabled(&self) -> bool {
        self.status.script_status_disabled
    }

    /// C++ `setScriptStatus(OBJECT_STATUS_SCRIPT_DISABLED, disabled)`.
    pub fn set_script_disabled(&mut self, disabled: bool) {
        self.apply_script_status_disabled_side_effects(disabled);
    }

    pub fn is_script_underpowered(&self) -> bool {
        self.status.script_status_underpowered
    }

    /// C++ `setScriptStatus(OBJECT_STATUS_SCRIPT_UNPOWERED, underpowered)`.
    pub fn set_script_underpowered(&mut self, underpowered: bool) {
        self.apply_script_status_underpowered_side_effects(underpowered);
    }

    fn apply_script_status_disabled_side_effects(&mut self, disabled: bool) {
        self.apply_script_status_disabled_with_partition_context(disabled, None);
    }
    #[cfg(test)]
    pub(crate) fn set_script_disabled_with_partition_owner(
        &mut self,
        disabled: bool,
        partition: &mut crate::game_logic::partition_manager::PartitionManager,
    ) {
        self.apply_script_status_disabled_with_partition_context(disabled, Some(partition));
    }
    fn apply_script_status_disabled_with_partition_context(
        &mut self,
        disabled: bool,
        partition: Option<&mut crate::game_logic::partition_manager::PartitionManager>,
    ) {
        self.require_partition_owner(partition.as_deref());
        if self.status.script_status_disabled == disabled {
            return;
        }
        self.status.script_status_disabled = disabled;
        // C++ setScriptStatus1019: dirty before the single disabled callback.
        if let Some(partition) = partition {
            partition.mark_receiving_object_dirty(
                self.id.0,
                &self.display.visual_draw_identity_token,
                true,
            );
        }
        self.set_status_disabled_script_disabled(disabled);
    }

    fn apply_script_status_underpowered_side_effects(&mut self, underpowered: bool) {
        self.apply_script_status_underpowered_with_partition_context(underpowered, None);
    }
    #[cfg(test)]
    pub(crate) fn set_script_underpowered_with_partition_owner(
        &mut self,
        underpowered: bool,
        partition: &mut crate::game_logic::partition_manager::PartitionManager,
    ) {
        self.apply_script_status_underpowered_with_partition_context(underpowered, Some(partition));
    }
    fn apply_script_status_underpowered_with_partition_context(
        &mut self,
        underpowered: bool,
        partition: Option<&mut crate::game_logic::partition_manager::PartitionManager>,
    ) {
        self.require_partition_owner(partition.as_deref());
        if self.status.script_status_underpowered == underpowered {
            return;
        }
        self.status.script_status_underpowered = underpowered;
        // C++ setScriptStatus1019: dirty before the single disabled callback.
        if let Some(partition) = partition {
            partition.mark_receiving_object_dirty(
                self.id.0,
                &self.display.visual_draw_identity_token,
                true,
            );
        }
        self.set_status_disabled_script_underpowered(underpowered);
    }

    #[cfg(test)]
    pub(crate) fn set_awestruck_until(&mut self, deadline: u32, frame: u32) {
        self.set_remaining_disabled_until(false, deadline, frame);
    }
    #[cfg(test)]
    pub(crate) fn set_brainwashed_until(&mut self, deadline: u32, frame: u32) {
        self.set_remaining_disabled_until(true, deadline, frame);
    }
    #[cfg(test)]
    pub(crate) fn clear_brainwashed(&mut self) -> bool {
        self.clear_remaining_disabled(true)
    }

    /// Original setDisabledUntil: assign the deadline, including a shorter
    /// refresh; a deadline at/before the driving frame does not set the bit.
    #[cfg(test)]
    fn set_remaining_disabled_until(&mut self, brainwashed: bool, deadline: u32, frame: u32) {
        let previous = if brainwashed {
            self.status.disabled_brainwashed_until_frame
        } else {
            self.status.disabled_awestruck_until_frame
        };
        if previous == deadline {
            return;
        }
        let was_disabled = self.has_disabled_type();
        if brainwashed {
            self.status.disabled_brainwashed_until_frame = deadline;
            self.status.disabled_brainwashed = deadline > frame;
        } else {
            self.status.disabled_awestruck_until_frame = deadline;
            self.status.disabled_awestruck = deadline > frame;
        }
        self.note_disabled_status_transition(was_disabled);
    }

    #[cfg(test)]
    fn clear_remaining_disabled(&mut self, brainwashed: bool) -> bool {
        let active = if brainwashed {
            self.status.disabled_brainwashed
        } else {
            self.status.disabled_awestruck
        };
        if !active {
            return false;
        }
        let was_disabled = self.has_disabled_type();
        if brainwashed {
            self.status.disabled_brainwashed = false;
            self.status.disabled_brainwashed_until_frame = 0;
        } else {
            self.status.disabled_awestruck = false;
            self.status.disabled_awestruck_until_frame = 0;
        }
        self.note_disabled_status_transition(was_disabled);
        true
    }

    #[cfg(test)]
    pub(crate) fn tick_remaining_disabled(&mut self, frame: u32) {
        if self.status.disabled_awestruck && frame >= self.status.disabled_awestruck_until_frame {
            self.clear_remaining_disabled(false);
        }
        if self.status.disabled_brainwashed && frame >= self.status.disabled_brainwashed_until_frame
        {
            self.clear_remaining_disabled(true);
        }
    }

    pub fn is_held_disabled(&self) -> bool {
        self.status.disabled_held
    }

    /// Apply a named object panel change to this actor.
    #[cfg(test)]
    pub fn apply_object_panel_flag(&mut self, flag_to_change: &str, new_val: bool) {
        if let Some(flag) = ObjectPanelFlag::parse(flag_to_change) {
            self.apply_panel_flag(flag, new_val);
        }
    }

    pub(in crate::game_logic) fn apply_panel_flag(&mut self, flag: ObjectPanelFlag, value: bool) {
        match flag {
            ObjectPanelFlag::Enabled => self.set_script_disabled(!value),
            ObjectPanelFlag::Powered => self.set_script_underpowered(!value),
            ObjectPanelFlag::Unsellable => self.set_script_unsellable(value),
            ObjectPanelFlag::Indestructible => self.set_indestructible(value),
            ObjectPanelFlag::PlayerTargetable => self.set_script_targetable(value),
            ObjectPanelFlag::AiRecruitable => {
                if self.has_ai_update_interface() {
                    self.orders.is_recruitable = value;
                }
            }
            ObjectPanelFlag::Selectable => {
                self.apply_selectable_panel_flag(value);
            }
        }
    }

    /// ScriptActions.cpp compares the effective value before calling Object::setSelectable.
    pub(in crate::game_logic) fn apply_selectable_panel_flag(&mut self, value: bool) -> bool {
        if self.is_selectable() == value {
            return false;
        }
        self.core.selectable = value;
        if !value {
            // Drawable::setSelectable(false) drops the local selection immediately.
            self.deselect();
        }
        true
    }

    /// C++ `Object::maskObject`: change this object's MASKED bit and deselect.
    pub fn set_status_masked(&mut self, v: bool) {
        self.status.masked = v;

        if v {
            self.deselect();
        }
    }

    pub fn set_status_disguised(&mut self, v: bool) {
        self.status.disguised = v;
    }
    pub fn set_status_no_collisions(&mut self, v: bool) {
        self.status.no_collisions = v;
    }

    pub fn set_status_private_captured(&mut self, v: bool) {
        self.status.private_captured = v;
    }

    pub fn set_status_disguise_transitioning_to(&mut self, v: bool) {
        self.status.disguise_transitioning_to = v;
    }

    pub fn set_status_disguise_halfpoint_reached(&mut self, v: bool) {
        self.status.disguise_halfpoint_reached = v;
    }

    pub fn set_status_faerie_fire(&mut self, v: bool) {
        self.status.faerie_fire = v;
    }

    pub fn set_status_booby_trapped(&mut self, v: bool) {
        self.status.booby_trapped = v;
    }

    pub fn set_status_eject_invulnerable(&mut self, v: bool) {
        self.status.eject_invulnerable = v;
    }

    pub fn set_status_parachuting(&mut self, v: bool) {
        self.status.parachuting = v;
    }

    pub fn set_status_parachute_open(&mut self, v: bool) {
        self.status.parachute_open = v;
    }

    pub fn set_status_parachute_landing_override_set(&mut self, v: bool) {
        self.status.parachute_landing_override_set = v;
    }
    pub fn set_status_using_ability(&mut self, v: bool) {
        self.status.using_ability = v;
    }
    pub fn set_status_deployed(&mut self, v: bool) {
        self.status.deployed = v;
    }
    pub(crate) fn under_construction_status(&self) -> bool {
        self.status.under_construction || self.has_object_status_bit("UNDER_CONSTRUCTION")
    }

    /// Value-only mutation. The GameLogic owner executes synchronous status
    /// callbacks after releasing this Object borrow.
    pub fn set_status_under_construction(&mut self, v: bool) {
        if v && !self.under_construction_status() {
            self.work.construction.power_admitted = false;
        }
        let mask = crate::game_logic::host_status_bits_upgrade::object_status_mask_from_names(&[
            "UNDER_CONSTRUCTION",
        ]);
        self.core.object_status_bits = if v {
            self.core.object_status_bits | mask
        } else {
            self.core.object_status_bits & !mask
        };
        self.status.under_construction = v;
    }
    pub fn set_status_sold(&mut self, v: bool) {
        self.status.sold = v;
    }
    pub fn set_status_reconstructing(&mut self, v: bool) {
        self.status.reconstructing = v;
    }
    pub fn set_status_unselectable(&mut self, v: bool) {
        self.status.unselectable = v;
    }
    pub fn set_status_ignoring_stealth(&mut self, v: bool) {
        self.status.ignoring_stealth = v;
    }
    pub fn set_status_repulsor(&mut self, v: bool) {
        self.status.repulsor = v;
    }

    /// Arm temporary repulsor helper countdown (C++ ObjectRepulsorHelper residual).
    pub fn arm_repulsor_countdown(&mut self, remaining_frames: u32) {
        self.motion.blocking.repulsor_until_frame = remaining_frames;
        self.set_status_repulsor(true);
    }
    pub fn set_status_disabled_underpowered(&mut self, v: bool) {
        use game_engine::common::game_common::{FOREVER, NEVER};
        let was_disabled = self.has_disabled_type();
        self.status.disabled_underpowered = v;
        self.status.disabled_underpowered_until_frame = if v { FOREVER } else { NEVER };
        self.note_disabled_status_transition(was_disabled);
    }
    pub fn set_status_disabled_freefall(&mut self, v: bool) {
        let was_disabled = self.has_disabled_type();
        self.status.disabled_freefall = v;
        self.note_disabled_status_transition(was_disabled);
    }
    pub fn set_status_is_carbomb(&mut self, v: bool) {
        self.status.is_carbomb = v;
    }
    pub fn set_status_hijacked(&mut self, v: bool) {
        self.status.hijacked = v;
    }
    pub fn set_status_force_attack(&mut self, v: bool) {
        self.targeting.force_attack = v;
    }

    pub fn set_detector_state(
        &mut self,
        is_detector: bool,
        detection_range: f32,
        detection_rate_frames: u32,
    ) {
        self.sensors.detector.configure(is_detector, detection_range, detection_rate_frames);
        if self.sensors.detector.enabled {
            self.refresh_detector_filters();
        }
    }

    /// C++ `StealthDetectorUpdateModuleData` ExtraRequired/ForbiddenKindOf
    /// (StealthDetectorUpdate.cpp:53-54, :168) from this template's authored
    /// module; an object without the module keeps its explicit filters.
    fn refresh_detector_filters(&mut self) {
        let filters = self.authored_stealth_detector().map(|data| {
            (data.extra_detect_kindof, data.extra_detect_kindof_not)
        });
        if let Some((required, forbidden)) = filters {
            self.sensors.detector.required_kinds = required;
            self.sensors.detector.forbidden_kinds = forbidden;
        }
    }

    /// The authored `StealthDetectorUpdate` module data, if this template declares one.
    pub(crate) fn authored_stealth_detector(
        &self,
    ) -> Option<impl std::ops::Deref<Target = StealthDetectorUpdateModuleData> + '_> {
        self.thing()
            .template
            .authored_module_data::<StealthDetectorUpdateModuleData>("StealthDetectorUpdate")
    }

    /// C++ `StealthDetectorUpdate` construction (StealthDetectorUpdate.cpp:53-120):
    /// any template authoring the module detects, enabled unless
    /// `InitiallyDisabled`, with its authored DetectionRange (0 = vision range),
    /// DetectionRate and Extra{Required,Forbidden}KindOf. Returns whether the
    /// module is authored.
    pub(crate) fn install_authored_stealth_detector(&mut self) -> bool {
        let Some(configured) = self.authored_stealth_detector().map(|data| {
            DetectorState::from_authored(&data, self.sensors.detector.next_scan_frame)
        }) else {
            return false;
        };
        self.sensors.detector = configured.into();
        true
    }

    /// C++ `StealthDetectorUpdate` ctor: random first wake so detectors do not
    /// all scan / IR-ping on the same frame.
    ///
    /// `setSDEnabled(true)` stays `next_detection_scan_frame = 0` (immediate).
    pub fn apply_stealth_detector_ctor_stagger(
        &mut self,
        frame: u32,
        random: &game_engine::common::random_value::SessionRandom,
    ) {
        if !self.sensors.detector.enabled {
            return;
        }
        if self.sensors.detector.rate_frames == 0 {
            // StealthDetectorUpdateModuleData ctor: m_updateRate = 1 unless authored.
            let rate = self.authored_stealth_detector()
                .map_or(1, |data| data.update_rate.max(1));
            self.sensors.detector.rate_frames = rate;
        }
        self.refresh_detector_filters();
        self.sensors.detector.stagger_first_scan(frame, random);
    }

    pub fn set_entity_power(&mut self, provided: i32, consumed: i32) {
        let provided = provided.max(0);
        let consumed = consumed.max(0);
        if self.work.production.power_provided != provided || self.work.production.power_consumed != consumed {
            self.work.production.power_provided = provided;
            self.work.production.power_consumed = consumed;
        }
    }

    /// C++ Object::setWeaponLock.
    /// Returns whether the requested slot exists and the lock type is valid.
    /// A temporary request leaves an existing permanent lock unchanged.
    pub fn set_weapon_lock(&mut self, slot: u8, lock_type: WeaponLockType) -> bool {
        if lock_type == WeaponLockType::NotLocked {
            return false;
        }
        if self.armament.slot(slot).is_none() {
            return false;
        }
        // Permanent lock cannot be overridden by temporary (C++ WeaponSet residual).
        if self.armament.firing.weapon_lock_type == WeaponLockType::LockedPermanently
            && lock_type == WeaponLockType::LockedTemporarily
        {
            return true;
        }
        self.armament.firing.weapon_lock_type = lock_type;
        self.armament.firing.weapon_lock_slot = slot;
        self.set_active_weapon_slot(slot);
        true
    }

    /// C++ Object::releaseWeaponLock.
    pub fn release_weapon_lock(&mut self, lock_type: WeaponLockType) {
        match lock_type {
            WeaponLockType::NotLocked => {}
            WeaponLockType::LockedTemporarily => {
                if self.armament.firing.weapon_lock_type == WeaponLockType::LockedTemporarily {
                    self.armament.firing.weapon_lock_type = WeaponLockType::NotLocked;
                    // `active_weapon_slot == 2` is the host's explicit-manual
                    // marker for a manual-only tertiary weapon.  Once a C++
                    // temporary lock has completed or been cancelled, retain
                    // neither that marker nor the special attack selection:
                    // the next ordinary chooser may consider only PRIMARY /
                    // SECONDARY again.  Slot zero is deliberately used even
                    // when absent; the chooser then falls through to an
                    // existing SECONDARY rather than inventing TERTIARY.
                    self.set_active_weapon_slot(0);
                }
            }
            WeaponLockType::LockedPermanently => {
                // Permanent release clears any lock.
                self.armament.firing.weapon_lock_type = WeaponLockType::NotLocked;
            }
        }
    }

    pub fn is_weapon_locked(&self) -> bool {
        self.armament.firing.weapon_lock_type != WeaponLockType::NotLocked
    }

    /// C++ Drawable::setEmoticon (duration in logic frames @ 30Hz).
    pub fn set_surrendered(
        &mut self,
        surrendered: bool,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        self.orders.is_surrendered = surrendered;
        if surrendered {
            self.clear_target(audio);
            self.set_force_attack(false);
            self.stop_moving(audio);
        }
    }

    pub fn set_emoticon(&mut self, name: &str, duration_frames: i32) {
        // C++ Drawable::setEmoticon: duration < 0 is FOREVER; 0 clears.
        if name.is_empty() || duration_frames == 0 {
            self.display.appearance.emoticon = Default::default();
            return;
        }
        self.display.appearance.emoticon.name = name.to_string();
        self.display.appearance.emoticon.frames_left = if duration_frames < 0 {
            i32::MAX
        } else {
            duration_frames
        };
    }

    /// C++ `Drawable::setFlashCount` / `setFlashColor`.
    pub fn set_script_flash(&mut self, seconds: i32, color: u32) {
        if seconds > 0 {
            self.set_team_script_flash(seconds, color);
        }
    }

    /// Team flash writes the signed count even for a nonpositive duration.
    pub(in crate::game_logic) fn set_team_script_flash(&mut self, seconds: i32, color: u32) {
        self.display.appearance.script_flash.set_flash(seconds, color);
    }

    /// C++ `Object::setCustomIndicatorColor` (`0` removes custom color).
    pub fn set_custom_indicator_color_raw(&mut self, color_raw: u32) {
        self.display.appearance.custom_indicator_color = if color_raw == 0 {
            None
        } else {
            Some(color_raw)
        };
    }

    pub fn set_active_weapon_slot(&mut self, slot: u8) {
        if self.armament.firing.active_weapon_slot != slot {
            // WeaponSet keeps PRE_ATTACK on the selected Weapon (WeaponSet.cpp
            // 1035-1057); FireWeaponState exits when that weapon changes
            // (AIStates.cpp 5182-5207). Do not transfer a ground wind-up to
            // the newly selected slot. Object-target wind-ups retain their
            // existing target-specific handling.
            if self.targeting.target_location.is_some()
                && self.armament.firing.pre_attack_target.is_none()
                && self.armament.firing.pre_attack_ready_at > 0.0
            {
                self.armament.firing.pre_attack_ready_at = 0.0;
                self.clear_leech_range_mode_for_all_weapons();
            }
            self.armament.firing.active_weapon_slot = slot;
        }
    }

    pub fn set_special_power_ready(&mut self, ready: bool) {
        self.abilities.powers.special_power_ready = ready;
        if ready {
            if let Some(timers) = self.abilities.special_powers.present_mut() {
                timers.cooldowns.clear();
                for (remaining, _) in timers.authored_special_power_timers.values_mut() {
                    *remaining = 0.0;
                }
            }
            self.abilities.powers.special_power_cooldown_remaining = 0.0;
        }
    }

    pub fn set_stored_supplies(&mut self, supplies: u32) {
        self.work.stored_resources.supplies = supplies;
    }

    pub(crate) fn warehouse_boxes(&self) -> i32 {
        self.work.supply.warehouse_boxes
    }

    pub(crate) fn set_warehouse_boxes(&mut self, boxes: i32) {
        self.work.supply
            .set_stock(boxes, self.thing.template.docking.dock_starting_boxes.unwrap_or(0));
    }

    pub(crate) fn carried_supply_boxes(&self) -> i32 {
        self.work.supply.carried_boxes
    }

    pub(crate) fn set_carried_supply_boxes(&mut self, boxes: i32) {
        let capacity = self
            .thing
            .template
            .docking.supply_truck_metadata
            .map_or(0, |metadata| metadata.max_boxes);
        self.work.supply.set_cargo(boxes, capacity);
    }

    pub(crate) fn supply_carrier_has_cargo(&self) -> bool {
        if self.thing.template.docking.supply_truck_metadata.is_some() {
            self.work.supply.carried_boxes != 0
        } else {
            self.work.stored_resources.supplies != 0
        }
    }

    pub(crate) fn has_positive_supply_cargo(&self) -> bool {
        if self.thing.template.docking.supply_truck_metadata.is_some() {
            self.work.supply.carried_boxes > 0
        } else {
            self.work.stored_resources.supplies > 0
        }
    }

    /// Set the AI state for autonomous behavior
    /// Apply the canonical combat-status state.
    ///
    /// Does not re-log host_ai_state (state already last-written). Syncs
    /// moving/attacking status bits from the authoritative ordinal.

    pub fn set_ai_state(
        &mut self,
        state: AIState,
        frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        self.set_ai_state_entry(state, audio, false, frame, AiTransitionOrigin::External);
    }
    /// Apply a root state's own result without unlocking external commands.
    pub(crate) fn set_ai_root_state_from_result(
        &mut self,
        state: AIState,
        frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        self.set_ai_state_entry(state, audio, false, frame, AiTransitionOrigin::StateResult);
    }
    pub(crate) fn set_ai_child_state(
        &mut self,
        state: AIState,
        frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) -> bool {
        if !self.unit_ai_runtime.can_enter_child() || self.unit_ai_runtime.machine_locked() {
            return false;
        }
        self.set_ai_state_entry(state, audio, true, frame, AiTransitionOrigin::External);
        true
    }
    fn set_ai_state_entry(
        &mut self,
        state: AIState,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        nested: bool,
        frame: u32,
        origin: AiTransitionOrigin,
    ) {
        if self.unit_ai_runtime.machine_locked() && origin == AiTransitionOrigin::External {
            return;
        }

        if !nested && state != AIState::Moving {
            self.unit_ai_runtime.cancel_tighten_path_check();
        }

        // Leaving the host's Follow movement family exits Exact as well as
        // successful arrival. Same-family replacement is handled at accepted
        // path admission, where the outgoing order is still observable.
        if self.ai_state() != state
            && state != AIState::Moving
            && (self.motion.navigation.pending_waypoint_id.is_some() || self.unit_ai_runtime.linked_waypoint().is_some())
        {
            self.clear_pending_waypoint_labels();
        }
        if !matches!(state, AIState::Moving) && !self.has_temporary_ai_move() {
            self.motion.navigation.movement_goal_object = None;
        }
        if matches!(
            self.ai_state(),
            AIState::GuardingArea | AIState::GuardingObject
        ) && !matches!(state, AIState::GuardingArea | AIState::GuardingObject)
            && !nested
            // AIStateMachine::setTemporaryState suspends the base Guard
            // machine. Only the explicitly admitted exit-path overlay retains
            // it; an ordinary move order still exits Guard.
            && !(state == AIState::Moving
                && self.unit_ai_runtime.quick_exit_deadline().is_some()
                && self.motion.collision.can_path_through_units
                && !self.adjust_destinations())
        {
            self.unit_ai_runtime.clear_guard();
        }
        // C++ `StateMachine::internalSetState` fires `onExit(EXIT_RESET)` then
        // `AIDockMachine::halt` → `cancelDock`. Leaving a live dock session
        // must free the approach slot so a re-tasked truck cannot ghost-jam.
        if crate::game_logic::host_supply_gather::is_live_dock_ai_state(&self.ai_state())
            && self.ai_state() != state
        {
            self.work.docking.cancel_epoch = self.work.docking.cancel_epoch.wrapping_add(1);
        }
        let was_entering = matches!(self.ai_state(), AIState::Entering);
        let leaving_panic_state = self.ai_state() == AIState::Panic && state != AIState::Panic;
        let entering_move = matches!(
            state,
            AIState::Moving | AIState::AttackMoving | AIState::Panic
        ) && self.ai_state() != state;
        if !matches!(
            state,
            AIState::FacingObject | AIState::FacingPosition | AIState::SpecialAbility
        ) && self.face_active()
        {
            self.set_face_active(false);
            if self.motion.locomotor.locomotor_goal_type == LocoGoalType::Angle {
                self.set_locomotor_goal_none();
            }
        }
        if matches!(state, AIState::Idle) && !matches!(self.ai_state(), AIState::Idle) {
            // C++ AIIdleState::onEnter → resetNextMoodCheckTime.
            self.orders.idle_mood_reset_pending = true;
        } else if !matches!(state, AIState::Idle) {
            self.orders.idle_mood_reset_pending = false;
        }
        let leaving_move = matches!(
            self.ai_state(),
            AIState::Moving | AIState::AttackMoving | AIState::Panic
        ) && !matches!(
            state,
            AIState::Moving | AIState::AttackMoving | AIState::Panic
        );
        if leaving_panic_state {
            self.exit_base_ai_panic_owned();
        }
        if leaving_move {
            self.set_status_moving(false);
            audio.stop_loop(self);
            if self.motion.locomotor.ultra_accurate
                && crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(self)
            {
                if let Some(goal) = self.motion.navigation.path_goal_position.or(self.motion.navigation.requested_destination) {
                    let dx = goal.x - self.get_position().x;
                    let dz = goal.z - self.get_position().z;
                    let cell = crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;
                    if dx * dx + dz * dz < cell * cell {
                        self.motion.navigation.final_position = FinalPosition::new(goal, false);
                    }
                }
            }
        }
        if matches!(state, AIState::AttackMoving)
            && !matches!(self.ai_state(), AIState::AttackMoving)
        {
            self.motion.navigation.attack_move_retry_count = 5;
            self.motion.navigation.attack_move_sleep_until = 0;
            self.orders.attack_move_command_src = Some(self.orders.last_command_source);
        }
        if nested {
            self.unit_ai_runtime.enter_child(state);
        } else if state == AIState::Patrolling && self.is_hunting() {
            self.unit_ai_runtime.enter_hunt();
        } else {
            self.unit_ai_runtime.enter_root(state);
        }
        if !nested && state == AIState::AttackMoving {
            if let Some(goal) = self.motion.navigation.requested_destination {
                self.unit_ai_runtime.set_attack_move_goal(goal);
            }
        }
        if entering_move && self.is_kind_of(crate::game_logic::KindOf::Immobile) {
            self.unit_ai_runtime.enter_root(AIState::Idle);
            self.set_status_moving(false);
        } else if entering_move {
            // C++ friend_startingMove on move-state onEnter, not path install.
            self.motion.blocking.num_frames_blocked = 0;
            self.motion.blocking.is_blocked_and_stuck = false;
            self.set_status_moving(true);
            self.start_move_at_frame(frame);
            if self.is_motive(frame)
                || (self.is_kind_of(crate::game_logic::KindOf::Dozer)
                    && self.is_kind_of(crate::game_logic::KindOf::Harvester))
            {
                let mc = 1u128 << crate::game_logic::host_enum_table_residual::MC_BIT_MOVING;
                self.model_condition_bits |= mc;
            }
            self.motion.blocking.try_one_more_repath = true;
            if self.motion.locomotor.ultra_accurate {
                self.set_adjust_destinations(false);
            }
        }
        if matches!(self.ai_state(), AIState::Constructing | AIState::Repairing) {
            // Assignment: ULTRA_ACCURATE on dozer/worker precision approach.
            self.set_ultra_accurate(true);
        }
        // C++ AIEnterState::onEnter / onExit setAllowInvalidPosition
        // (AIStates.cpp:6227, :6247) so infantry are not 3x3-shoved off
        // building cells while walking in.
        if matches!(self.ai_state(), AIState::Entering) {
            self.set_allow_invalid_position(true);
        } else if was_entering {
            self.set_allow_invalid_position(false);
            // C++ AIEnterState::onExit clears ignoreObstacle.
            self.motion.blocking.ignored_obstacle_id = None;
        }
    }
}

#[cfg(test)]
mod disabled_mask_edge_tests {
    use super::*;

    fn construction_radar(id: u32, owner: u32) -> Object {
        let mut template = ThingTemplate::new("RawDisabledMaskWitness");
        template.vision.radar_upgrade_rules =
            Some(vec![crate::game_logic::host_radar::RadarUpgradeRules {
                triggered_by: vec![],
                conflicts_with: vec![],
                removes_upgrades: vec![],
                fx_list: None,
                requires_all: false,
                disable_proof: false,
                valid: true,
            }]);
        let mut object = Object::new(template, ObjectId(id), Team::USA);
        object.owner_player_id = Some(owner);
        object.status.under_construction = true;
        object.armament.upgrades.applied_modules.radar_upgrade_executed = vec![true];
        object.armament.upgrades.applied_modules.radar_upgrade_contributors = vec![vec![owner]];
        object
    }

    #[test]
    fn construction_does_not_hide_first_or_last_actual_disabled_edge() {
        // These are actual status setters used by Body, scripts, containment,
        // power and timers; each must deliver the existing Radar callback.
        let setters: &[fn(&mut Object, bool)] = &[
            Object::set_status_disabled_emp,
            Object::set_status_disabled_hacked,
            Object::set_status_disabled_unmanned,
            Object::set_status_disabled_paralyzed,
            Object::set_status_disabled_subdued,
            Object::set_status_disabled_script_disabled,
            Object::set_status_disabled_script_underpowered,
            Object::set_status_disabled_held,
            Object::set_status_disabled_underpowered,
            Object::set_status_disabled_freefall,
        ];
        for set in setters {
            let mut object = construction_radar(1, 3);
            assert!(object.is_disabled()); // Existing construction action guard remains.
            assert!(!object.has_disabled_type());
            set(&mut object, true);
            let edges = object.take_radar_disabled_edges();
            assert_eq!(edges.len(), 1);
            assert!(edges[0].becoming_disabled);
            assert_eq!(edges[0].player_id, Some(3));
            assert!(object.armament.upgrades.applied_modules.radar_upgrade_contributors[0].is_empty());
            set(&mut object, true);
            assert!(object.take_radar_disabled_edges().is_empty());
            set(&mut object, false);
            let edges = object.take_radar_disabled_edges();
            assert_eq!(edges.len(), 1);
            assert!(!edges[0].becoming_disabled);
            assert_eq!(object.armament.upgrades.applied_modules.radar_upgrade_contributors[0], vec![3]);
            assert!(object.is_disabled());
            assert!(!object.has_disabled_type());
        }
    }

    #[test]
    fn overlapping_types_and_same_id_peer_keep_original_callback_history() {
        let mut receiving = construction_radar(1, 3);
        let mut peer = construction_radar(1, 9);
        receiving.set_status_disabled_emp(true);
        assert_eq!(receiving.take_radar_disabled_edges().len(), 1);
        receiving.set_status_disabled_hacked(true);
        receiving.set_status_disabled_emp(false);
        assert!(receiving.take_radar_disabled_edges().is_empty());
        assert!(receiving.has_disabled_type());
        assert!(peer.take_radar_disabled_edges().is_empty());
        assert_eq!(peer.armament.upgrades.applied_modules.radar_upgrade_contributors[0], vec![9]);
        receiving.set_status_disabled_hacked(false);
        let edges = receiving.take_radar_disabled_edges();
        assert_eq!(edges.len(), 1);
        assert!(!edges[0].becoming_disabled);
        assert_eq!(edges[0].player_id, Some(3));
        assert_eq!(receiving.armament.upgrades.applied_modules.radar_upgrade_contributors[0], vec![3]);
    }
}
