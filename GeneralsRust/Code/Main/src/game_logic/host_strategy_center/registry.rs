use super::battle_plan::neutral_battle_plan_bonuses;
use super::*;

/// One active residual battle-plan selection bookkeeping entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostBattlePlanSelection {
    pub id: u32,
    pub player_id: u32,
    pub plan: HostBattlePlan,
    pub activate_frame: u32,
    pub strategy_center_id: Option<ObjectId>,
    /// Same-team legal army members that received residual bonuses.
    pub buffs: u32,
    /// Strategy Center building residual applied (max-health / detect / sight).
    pub building_bonus: bool,
    /// Same-team legal army members that received DISABLED_PARALYZED residual.
    #[serde(default)]
    pub paralyzed: u32,
}

impl HostBattlePlanRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Drop door residual for a destroyed Strategy Center.
    pub fn clear_door_for_center(&mut self, center_id: ObjectId) {
        self.door_states.retain(|s| s.center_id != center_id);
    }

    pub fn selection_count(&self) -> u32 {
        self.selection_count
    }

    pub fn buff_count(&self) -> u32 {
        self.buff_count
    }

    pub fn building_bonus_count(&self) -> u32 {
        self.building_bonus_count
    }

    pub fn paralyze_count(&self) -> u32 {
        self.paralyze_count
    }

    pub fn turret_fire_count(&self) -> u32 {
        self.turret_fire_count
    }

    pub fn turret_units_hit(&self) -> u32 {
        self.turret_units_hit
    }

    pub fn stealth_detector_enable_count(&self) -> u32 {
        self.stealth_detector_enable_count
    }

    pub fn stealth_detector_disable_count(&self) -> u32 {
        self.stealth_detector_disable_count
    }

    pub fn door_transition_count(&self) -> u32 {
        self.door_transition_count
    }

    pub fn door_active_count(&self) -> u32 {
        self.door_active_count
    }

    pub fn delayed_active_apply_count(&self) -> u32 {
        self.delayed_active_apply_count
    }

    pub fn pack_clear_count(&self) -> u32 {
        self.pack_clear_count
    }

    pub fn turret_recenter_count(&self) -> u32 {
        self.turret_recenter_count
    }

    pub fn turret_idle_scan_start_count(&self) -> u32 {
        self.turret_idle_scan_start_count
    }

    pub fn turret_idle_scan_complete_count(&self) -> u32 {
        self.turret_idle_scan_complete_count
    }

    pub fn turret_hold_start_count(&self) -> u32 {
        self.turret_hold_start_count
    }

    pub fn turret_hold_complete_count(&self) -> u32 {
        self.turret_hold_complete_count
    }

    pub fn turret_idle_recenter_start_count(&self) -> u32 {
        self.turret_idle_recenter_start_count
    }

    pub fn turret_idle_recenter_complete_count(&self) -> u32 {
        self.turret_idle_recenter_complete_count
    }

    pub fn turret_mood_target_acquire_count(&self) -> u32 {
        self.turret_mood_target_acquire_count
    }

    pub fn turret_mood_target_clear_count(&self) -> u32 {
        self.turret_mood_target_clear_count
    }

    pub fn record_turret_mood_target_acquire(&mut self) {
        self.turret_mood_target_acquire_count =
            self.turret_mood_target_acquire_count.saturating_add(1);
    }

    pub fn record_turret_mood_target_clear(&mut self) {
        self.turret_mood_target_clear_count = self.turret_mood_target_clear_count.saturating_add(1);
    }

    pub fn record_turret_fire(&mut self, units_hit: u32) {
        self.turret_fire_count = self.turret_fire_count.saturating_add(1);
        self.turret_units_hit = self.turret_units_hit.saturating_add(units_hit);
    }

    pub fn record_turret_idle_scan_start(&mut self) {
        self.turret_idle_scan_start_count = self.turret_idle_scan_start_count.saturating_add(1);
    }

    pub fn record_turret_idle_scan_complete(&mut self) {
        self.turret_idle_scan_complete_count =
            self.turret_idle_scan_complete_count.saturating_add(1);
    }

    pub fn record_turret_hold_start(&mut self) {
        self.turret_hold_start_count = self.turret_hold_start_count.saturating_add(1);
    }

    pub fn record_turret_hold_complete(&mut self) {
        self.turret_hold_complete_count = self.turret_hold_complete_count.saturating_add(1);
    }

    pub fn record_turret_idle_recenter_start(&mut self) {
        self.turret_idle_recenter_start_count =
            self.turret_idle_recenter_start_count.saturating_add(1);
    }

    pub fn record_turret_idle_recenter_complete(&mut self) {
        self.turret_idle_recenter_complete_count =
            self.turret_idle_recenter_complete_count.saturating_add(1);
    }

    pub fn record_stealth_detector_enable(&mut self) {
        self.stealth_detector_enable_count = self.stealth_detector_enable_count.saturating_add(1);
    }

    pub fn record_stealth_detector_disable(&mut self) {
        self.stealth_detector_disable_count = self.stealth_detector_disable_count.saturating_add(1);
    }

    pub fn record_delayed_active_apply(&mut self) {
        self.delayed_active_apply_count = self.delayed_active_apply_count.saturating_add(1);
    }

    pub fn record_pack_clear(&mut self) {
        self.pack_clear_count = self.pack_clear_count.saturating_add(1);
    }

    /// Record army buff / building / paralyze honesty after delayed ACTIVE apply.
    pub fn record_effect_application(&mut self, buffs: u32, building_bonus: bool, paralyzed: u32) {
        self.buff_count = self.buff_count.saturating_add(buffs);
        if building_bonus {
            self.building_bonus_count = self.building_bonus_count.saturating_add(1);
        }
        self.paralyze_count = self.paralyze_count.saturating_add(paralyzed);
    }

    pub fn selections(&self) -> &[HostBattlePlanSelection] {
        &self.selections
    }

    pub fn door_states(&self) -> &[HostBattlePlanDoorState] {
        &self.door_states
    }

    /// Door residual state for a Strategy Center object id.
    pub fn door_state_for_center(&self, center_id: ObjectId) -> Option<&HostBattlePlanDoorState> {
        self.door_states.iter().find(|s| s.center_id == center_id)
    }

    /// Start pack/unpack door residual for a plan selection on a center.
    ///
    /// First select → UNPACKING (OPENING). Plan switch from Active → PACKING
    /// (or recenter then PACKING for Bombardment) then UNPACKING of desired
    /// (TransitionIdleTime 0 residual).
    ///
    /// `turret_natural`: when leaving Bombardment Active, if false host starts
    /// recenter residual before pack (C++ isTurretInNaturalPosition gate).
    /// `recenter_frames`: angle-based / busy-coast frames when non-natural.
    ///
    /// Returns residual events emitted immediately (Audio / BeganPacking / BeganRecenter).
    pub fn begin_door_residual(
        &mut self,
        center_id: ObjectId,
        player_id: u32,
        plan: HostBattlePlan,
        frame: u32,
        turret_natural: bool,
        recenter_frames: u32,
    ) -> Vec<HostBattlePlanDoorEvent> {
        let existing = self
            .door_states
            .iter()
            .position(|s| s.center_id == center_id);
        let mut events = Vec::new();
        match existing {
            Some(idx) => {
                let state = &mut self.door_states[idx];
                if state.centering_turret {
                    // C++ initiateIntent only writes m_desiredPlan. The ACTIVE
                    // update already driving the recenter owns what happens next.
                    state.desired_plan = Some(plan);
                } else if state.status == HostBattlePlanTransition::Active
                    && state.door_plan.is_some()
                    && state.door_plan != Some(plan)
                {
                    // Leaving Bombardment with non-natural turret → recenter first.
                    if state.door_plan == Some(HostBattlePlan::Bombardment) && !turret_natural {
                        state.begin_recenter(frame, Some(plan), recenter_frames);
                        self.turret_recenter_count = self.turret_recenter_count.saturating_add(1);
                        events.push(HostBattlePlanDoorEvent::BeganRecenter {
                            center_id,
                            player_id,
                        });
                    } else {
                        // Pack current door residual; IDLE/UNPACKING happen on
                        // later update frames (no same-tick cascade).
                        let pack_audio = state.door_plan.map(|p| p.pack_audio());
                        if state.begin_pack(frame, Some(plan)) {
                            self.door_transition_count =
                                self.door_transition_count.saturating_add(1);
                            events.push(HostBattlePlanDoorEvent::BeganPacking {
                                center_id,
                                player_id,
                            });
                            if let Some(event) = pack_audio {
                                events.push(HostBattlePlanDoorEvent::Audio { center_id, event });
                            }
                        }
                    }
                } else if state.status == HostBattlePlanTransition::Active
                    && state.door_plan == Some(plan)
                {
                    // Same plan re-select residual: no door change.
                    state.desired_plan = Some(plan);
                } else {
                    // IDLE/UNPACKING/PACKING: C++ records only the desired plan.
                    // The ordinary transition machine consumes it when ready.
                    state.desired_plan = Some(plan);
                }
            }
            None => {
                let mut state = HostBattlePlanDoorState::new(center_id, player_id);
                state.begin_unpack(plan, frame);
                self.door_states.push(state);
                self.door_transition_count = self.door_transition_count.saturating_add(1);
                events.push(HostBattlePlanDoorEvent::BeganUnpacking {
                    center_id,
                    player_id,
                    plan,
                });
                events.push(HostBattlePlanDoorEvent::Audio {
                    center_id,
                    event: plan.unpack_audio(),
                });
            }
        }
        events
    }

    /// Tick all door residuals; returns lifecycle events (apply/clear/audio).
    pub fn tick_door_residuals(&mut self, frame: u32) -> Vec<HostBattlePlanDoorEvent> {
        let mut events = Vec::new();
        for state in &mut self.door_states {
            let before = state.status;
            let tick_events = state.tick(frame);
            for ev in &tick_events {
                match ev {
                    HostBattlePlanDoorEvent::BeganUnpacking { .. } => {}
                    HostBattlePlanDoorEvent::Audio { .. } => {
                        self.door_transition_count = self.door_transition_count.saturating_add(1);
                    }
                    HostBattlePlanDoorEvent::BecameActive { .. } => {
                        self.door_active_count = self.door_active_count.saturating_add(1);
                    }
                    HostBattlePlanDoorEvent::BeganPacking { .. } => {
                        self.door_transition_count = self.door_transition_count.saturating_add(1);
                    }
                    HostBattlePlanDoorEvent::BeganRecenter { .. } => {
                        self.turret_recenter_count = self.turret_recenter_count.saturating_add(1);
                    }
                }
            }
            // Also count Unpacking→Active if BecameActive was emitted.
            if before == HostBattlePlanTransition::Unpacking
                && state.status == HostBattlePlanTransition::Active
                && !tick_events
                    .iter()
                    .any(|e| matches!(e, HostBattlePlanDoorEvent::BecameActive { .. }))
            {
                self.door_active_count = self.door_active_count.saturating_add(1);
            }
            events.extend(tick_events);
        }
        events
    }

    /// ACTIVE door states are the host's per-center
    /// `m_planAffectingArmy != NONE` rows. Unlike the legacy compatibility
    /// projection below, this never consults `active_by_player`; center-driven
    /// transition logic uses it even when the final center row has just been
    /// removed for BattlePlanUpdate::onDelete.
    pub fn active_center_battle_plan_count_for_player(
        &self,
        player_id: u32,
        plan: HostBattlePlan,
    ) -> i32 {
        self.door_states
            .iter()
            .filter(|state| {
                state.player_id == player_id
                    && state.status == HostBattlePlanTransition::Active
                    && state.door_plan == Some(plan)
            })
            .count() as i32
    }

    /// C++ Player::getBattlePlansActiveSpecific. Duplicate centers count
    /// independently. The legacy no-center immediate path is represented only
    /// when the player has no center state at all.
    pub fn battle_plan_count_for_player(&self, player_id: u32, plan: HostBattlePlan) -> i32 {
        let has_center_state = self
            .door_states
            .iter()
            .any(|state| state.player_id == player_id);
        if has_center_state {
            self.active_center_battle_plan_count_for_player(player_id, plan)
        } else if self.active_plan_for_player(player_id) == Some(plan) {
            1
        } else {
            0
        }
    }

    /// C++ Player::getNumBattlePlansActive.
    pub fn num_battle_plans_active_for_player(&self, player_id: u32) -> i32 {
        self.battle_plan_count_for_player(player_id, HostBattlePlan::Bombardment)
            + self.battle_plan_count_for_player(player_id, HostBattlePlan::HoldTheLine)
            + self.battle_plan_count_for_player(player_id, HostBattlePlan::SearchAndDestroy)
    }

    /// C++ Player::m_battlePlanBonuses projection for newly created or
    /// transferred objects. Duplicate same-plan centers do not multiply the
    /// scalar again because Player::changeBattlePlan applies only at 0→1.
    pub(crate) fn current_battle_plan_bonuses_for_player(
        &self,
        player_id: u32,
    ) -> Option<BattlePlanBonuses> {
        if self.num_battle_plans_active_for_player(player_id) <= 0 {
            return None;
        }
        let mut bonus = neutral_battle_plan_bonuses();
        if self.battle_plan_count_for_player(player_id, HostBattlePlan::Bombardment) > 0 {
            bonus.bombardment = 1;
        }
        if self.battle_plan_count_for_player(player_id, HostBattlePlan::HoldTheLine) > 0 {
            bonus.armor_scalar = HOLD_THE_LINE_ARMOR_DAMAGE_SCALAR;
            bonus.hold_the_line = 1;
        }
        if self.battle_plan_count_for_player(player_id, HostBattlePlan::SearchAndDestroy) > 0 {
            bonus.sight_range_scalar = SEARCH_AND_DESTROY_SIGHT_RANGE_SCALAR;
            bonus.search_and_destroy = 1;
        }
        Some(bonus)
    }

    pub fn active_plan_for_player(&self, player_id: u32) -> Option<HostBattlePlan> {
        self.active_by_player
            .iter()
            .find(|(pid, _)| *pid == player_id)
            .map(|(_, p)| *p)
    }

    pub fn set_active_plan(&mut self, player_id: u32, plan: HostBattlePlan) {
        if let Some(entry) = self
            .active_by_player
            .iter_mut()
            .find(|(pid, _)| *pid == player_id)
        {
            entry.1 = plan;
        } else {
            self.active_by_player.push((player_id, plan));
        }
    }

    pub fn clear_active_plan(&mut self, player_id: u32) {
        self.active_by_player.retain(|(pid, _)| *pid != player_id);
    }

    pub fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// Record a residual battle-plan selection intent.
    ///
    /// Delayed ACTIVE residual: pass buffs/building/paralyzed = 0 here; call
    /// `record_effect_application` + `set_active_plan` when door becomes ACTIVE.
    /// Immediate residual (no center): pass applied counts and set_active=true.
    pub fn record_selection(&mut self, selection: HostBattlePlanSelection, set_active: bool) {
        self.selection_count = self.selection_count.saturating_add(1);
        self.buff_count = self.buff_count.saturating_add(selection.buffs);
        if selection.building_bonus {
            self.building_bonus_count = self.building_bonus_count.saturating_add(1);
        }
        self.paralyze_count = self.paralyze_count.saturating_add(selection.paralyzed);
        if set_active {
            self.set_active_plan(selection.player_id, selection.plan);
        }
        self.selections.push(selection);
        // Keep bookkeeping bounded (residual, not full history Xfer).
        if self.selections.len() > 32 {
            let drain = self.selections.len() - 32;
            self.selections.drain(0..drain);
        }
    }
}
