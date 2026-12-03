use super::{HostBattlePlanDoorState, HostBattlePlanRegistry, HostBattlePlanSelection};
use crate::save_load::snapshot::{
    BattlePlanDoorStateSnapshot, BattlePlanRegistrySnapshot, BattlePlanSelectionSnapshot,
};

impl HostBattlePlanRegistry {
    pub(crate) fn capture_snapshot(&self) -> BattlePlanRegistrySnapshot {
        BattlePlanRegistrySnapshot {
            next_id: self.next_id,
            active_by_player: self.active_by_player.clone(),
            selections: self
                .selections
                .iter()
                .map(|row| BattlePlanSelectionSnapshot {
                    id: row.id,
                    player_id: row.player_id,
                    plan: row.plan,
                    activate_frame: row.activate_frame,
                    strategy_center_id: row.strategy_center_id,
                    buffs: row.buffs,
                    building_bonus: row.building_bonus,
                    paralyzed: row.paralyzed,
                })
                .collect(),
            door_states: self
                .door_states
                .iter()
                .map(|row| BattlePlanDoorStateSnapshot {
                    center_id: row.center_id,
                    player_id: row.player_id,
                    status: row.status,
                    door_plan: row.door_plan,
                    door: row.door,
                    next_ready_frame: row.next_ready_frame,
                    desired_plan: row.desired_plan,
                    centering_turret: row.centering_turret,
                })
                .collect(),
            selection_count: self.selection_count,
            buff_count: self.buff_count,
            building_bonus_count: self.building_bonus_count,
            paralyze_count: self.paralyze_count,
            turret_fire_count: self.turret_fire_count,
            turret_units_hit: self.turret_units_hit,
            stealth_detector_enable_count: self.stealth_detector_enable_count,
            stealth_detector_disable_count: self.stealth_detector_disable_count,
            door_transition_count: self.door_transition_count,
            door_active_count: self.door_active_count,
            delayed_active_apply_count: self.delayed_active_apply_count,
            pack_clear_count: self.pack_clear_count,
            turret_recenter_count: self.turret_recenter_count,
            turret_idle_scan_start_count: self.turret_idle_scan_start_count,
            turret_idle_scan_complete_count: self.turret_idle_scan_complete_count,
            turret_hold_start_count: self.turret_hold_start_count,
            turret_hold_complete_count: self.turret_hold_complete_count,
            turret_idle_recenter_start_count: self.turret_idle_recenter_start_count,
            turret_idle_recenter_complete_count: self.turret_idle_recenter_complete_count,
            turret_mood_target_acquire_count: self.turret_mood_target_acquire_count,
            turret_mood_target_clear_count: self.turret_mood_target_clear_count,
        }
    }

    pub(crate) fn from_snapshot(registry: &BattlePlanRegistrySnapshot) -> Self {
        Self {
            next_id: registry.next_id,
            active_by_player: registry.active_by_player.clone(),
            selections: registry
                .selections
                .iter()
                .map(|row| HostBattlePlanSelection {
                    id: row.id,
                    player_id: row.player_id,
                    plan: row.plan,
                    activate_frame: row.activate_frame,
                    strategy_center_id: row.strategy_center_id,
                    buffs: row.buffs,
                    building_bonus: row.building_bonus,
                    paralyzed: row.paralyzed,
                })
                .collect(),
            door_states: registry
                .door_states
                .iter()
                .map(|row| HostBattlePlanDoorState {
                    center_id: row.center_id,
                    player_id: row.player_id,
                    status: row.status,
                    door_plan: row.door_plan,
                    door: row.door,
                    next_ready_frame: row.next_ready_frame,
                    desired_plan: row.desired_plan,
                    centering_turret: row.centering_turret,
                })
                .collect(),
            selection_count: registry.selection_count,
            buff_count: registry.buff_count,
            building_bonus_count: registry.building_bonus_count,
            paralyze_count: registry.paralyze_count,
            turret_fire_count: registry.turret_fire_count,
            turret_units_hit: registry.turret_units_hit,
            stealth_detector_enable_count: registry.stealth_detector_enable_count,
            stealth_detector_disable_count: registry.stealth_detector_disable_count,
            door_transition_count: registry.door_transition_count,
            door_active_count: registry.door_active_count,
            delayed_active_apply_count: registry.delayed_active_apply_count,
            pack_clear_count: registry.pack_clear_count,
            turret_recenter_count: registry.turret_recenter_count,
            turret_idle_scan_start_count: registry.turret_idle_scan_start_count,
            turret_idle_scan_complete_count: registry.turret_idle_scan_complete_count,
            turret_hold_start_count: registry.turret_hold_start_count,
            turret_hold_complete_count: registry.turret_hold_complete_count,
            turret_idle_recenter_start_count: registry.turret_idle_recenter_start_count,
            turret_idle_recenter_complete_count: registry.turret_idle_recenter_complete_count,
            turret_mood_target_acquire_count: registry.turret_mood_target_acquire_count,
            turret_mood_target_clear_count: registry.turret_mood_target_clear_count,
        }
    }
}
