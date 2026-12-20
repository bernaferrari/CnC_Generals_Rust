//! DeliverPayload mission types, plans, and host mission registry.

use super::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Host residual DeliverPayload kind (cargo / superweapon drop family).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HostDeliverPayloadKind {
    /// America Supply Drop Zone crate cargo plane residual
    /// (`OCL_AmericaSupplyDropZoneCrateDrop`).
    SupplyDropZoneCrate,
    /// America Paradrop cargo-plane DeliverPayload residual honesty
    /// (`SUPERWEAPON_Paradrop*`). Infantry spawn is owned by host_paradrop.
    AmericaParadrop,
    /// OCLSpecialPower DeliverPayload bomb residual (Daisy/MOAB/A10/Leaflet bomb path).
    /// Single payload after approach; transport may be a live Object from execute_ocl.
    SuperweaponOclBomb,
    /// SuperweaponCrateDrop cargo-plane DeliverPayload (`SUPERWEAPON_CrateDrop`).
    /// AmericaJetCargoPlane + 200DollarCrate × 10, DropDelay 300ms.
    SuperweaponCrateDrop,
}

impl HostDeliverPayloadKind {
    pub fn label(self) -> &'static str {
        match self {
            HostDeliverPayloadKind::SupplyDropZoneCrate => "SupplyDropZoneCrate",
            HostDeliverPayloadKind::AmericaParadrop => "AmericaParadrop",
            HostDeliverPayloadKind::SuperweaponOclBomb => "SuperweaponOclBomb",
            HostDeliverPayloadKind::SuperweaponCrateDrop => "SuperweaponCrateDrop",
        }
    }

    /// Residual approach frames before delivery state (plane inbound residual).
    pub fn approach_delay_frames(self) -> u32 {
        match self {
            HostDeliverPayloadKind::SupplyDropZoneCrate => CARGO_PLANE_APPROACH_DELAY_FRAMES,
            HostDeliverPayloadKind::AmericaParadrop => CARGO_PLANE_APPROACH_DELAY_FRAMES,
            HostDeliverPayloadKind::SuperweaponOclBomb => {
                SUPERWEAPON_OCL_BOMB_APPROACH_DELAY_FRAMES
            }
            HostDeliverPayloadKind::SuperweaponCrateDrop => CARGO_PLANE_APPROACH_DELAY_FRAMES,
        }
    }

    /// DoorDelay residual frames before first item (AmericaJetCargoPlane module).
    pub fn door_delay_frames(self) -> u32 {
        match self {
            HostDeliverPayloadKind::SupplyDropZoneCrate => CARGO_PLANE_DOOR_DELAY_FRAMES,
            HostDeliverPayloadKind::AmericaParadrop => CARGO_PLANE_DOOR_DELAY_FRAMES,
            HostDeliverPayloadKind::SuperweaponOclBomb => SUPERWEAPON_OCL_BOMB_DOOR_DELAY_FRAMES,
            HostDeliverPayloadKind::SuperweaponCrateDrop => CARGO_PLANE_DOOR_DELAY_FRAMES,
        }
    }

    /// DropDelay residual frames between successive payload items.
    pub fn drop_delay_frames(self) -> u32 {
        match self {
            HostDeliverPayloadKind::SupplyDropZoneCrate => SUPPLY_DROP_DROP_DELAY_FRAMES,
            // Paradrop infantry stagger owned by host_paradrop residual.
            HostDeliverPayloadKind::AmericaParadrop => 0,
            HostDeliverPayloadKind::SuperweaponOclBomb => 0,
            HostDeliverPayloadKind::SuperweaponCrateDrop => {
                crate::game_logic::host_money_crate::SUPERWEAPON_CRATE_DROP_DELAY_FRAMES
            }
        }
    }

    /// Retail transport template name residual honesty.
    pub fn transport_template(self) -> &'static str {
        match self {
            HostDeliverPayloadKind::SupplyDropZoneCrate => SUPPLY_DROP_CARGO_TRANSPORT,
            HostDeliverPayloadKind::AmericaParadrop => PARADROP_CARGO_TRANSPORT,
            HostDeliverPayloadKind::SuperweaponOclBomb => "AmericaJetB52",
            HostDeliverPayloadKind::SuperweaponCrateDrop => SUPPLY_DROP_CARGO_TRANSPORT,
        }
    }

    /// PutInContainer residual honesty (parachute container name).
    pub fn put_in_container(self) -> &'static str {
        match self {
            HostDeliverPayloadKind::SupplyDropZoneCrate => SUPPLY_DROP_PUT_IN_CONTAINER,
            HostDeliverPayloadKind::AmericaParadrop => PARADROP_PUT_IN_CONTAINER,
            HostDeliverPayloadKind::SuperweaponOclBomb => "",
            HostDeliverPayloadKind::SuperweaponCrateDrop => SUPPLY_DROP_PUT_IN_CONTAINER,
        }
    }

    /// Payload unit count residual (0 for Paradrop — spawn owned by host_paradrop).
    pub fn payload_count(self) -> u32 {
        match self {
            HostDeliverPayloadKind::SupplyDropZoneCrate => SUPPLY_DROP_PAYLOAD_COUNT,
            HostDeliverPayloadKind::AmericaParadrop => 0,
            HostDeliverPayloadKind::SuperweaponOclBomb => 1,
            HostDeliverPayloadKind::SuperweaponCrateDrop => {
                crate::game_logic::host_money_crate::SUPERWEAPON_CRATE_DROP_COUNT
            }
        }
    }

    /// Preferred payload template residual.
    pub fn payload_template(self) -> &'static str {
        match self {
            HostDeliverPayloadKind::SupplyDropZoneCrate => SUPPLY_DROP_PAYLOAD_TEMPLATE,
            HostDeliverPayloadKind::AmericaParadrop => "",
            // Overridden at queue time via payload_template string.
            HostDeliverPayloadKind::SuperweaponOclBomb => "DaisyCutterBomb",
            HostDeliverPayloadKind::SuperweaponCrateDrop => "200DollarCrate",
        }
    }

    /// Horizontal spacing between residual payload spawn points.
    pub fn payload_spacing(self) -> f32 {
        match self {
            HostDeliverPayloadKind::SupplyDropZoneCrate => SUPPLY_DROP_CRATE_SPACING,
            HostDeliverPayloadKind::AmericaParadrop => 0.0,
            HostDeliverPayloadKind::SuperweaponOclBomb => 0.0,
            HostDeliverPayloadKind::SuperweaponCrateDrop => {
                crate::game_logic::host_money_crate::SUPERWEAPON_CRATE_DROP_SPACING
            }
        }
    }

    /// DropOffset residual applied to each spawn position (host Y-up).
    pub fn drop_offset(self) -> Vec3 {
        match self {
            HostDeliverPayloadKind::SupplyDropZoneCrate => Vec3::new(
                SUPPLY_DROP_DROP_OFFSET_X,
                SUPPLY_DROP_DROP_OFFSET_Y,
                SUPPLY_DROP_DROP_OFFSET_Z,
            ),
            HostDeliverPayloadKind::AmericaParadrop => Vec3::new(0.0, -10.0, 0.0),
            HostDeliverPayloadKind::SuperweaponOclBomb => Vec3::new(0.0, -10.0, 0.0),
            HostDeliverPayloadKind::SuperweaponCrateDrop => Vec3::new(0.0, -10.0, 0.0),
        }
    }

    /// MaxAttempts residual honesty.
    pub fn max_attempts(self) -> u32 {
        match self {
            HostDeliverPayloadKind::SupplyDropZoneCrate => SUPPLY_DROP_MAX_ATTEMPTS,
            HostDeliverPayloadKind::AmericaParadrop => PARADROP_MAX_ATTEMPTS,
            HostDeliverPayloadKind::SuperweaponOclBomb => PARADROP_MAX_ATTEMPTS,
            HostDeliverPayloadKind::SuperweaponCrateDrop => SUPPLY_DROP_MAX_ATTEMPTS,
        }
    }

    /// PreOpenDistance residual honesty.
    pub fn pre_open_distance(self) -> f32 {
        match self {
            HostDeliverPayloadKind::SupplyDropZoneCrate => SUPPLY_DROP_PRE_OPEN_DISTANCE,
            HostDeliverPayloadKind::AmericaParadrop => PARADROP_PRE_OPEN_DISTANCE,
            HostDeliverPayloadKind::SuperweaponOclBomb => PARADROP_PRE_OPEN_DISTANCE,
            HostDeliverPayloadKind::SuperweaponCrateDrop => SUPPLY_DROP_PRE_OPEN_DISTANCE,
        }
    }

    /// DeliveryDistance residual honesty.
    pub fn delivery_distance(self) -> f32 {
        match self {
            HostDeliverPayloadKind::SupplyDropZoneCrate => SUPPLY_DROP_DELIVERY_DISTANCE,
            HostDeliverPayloadKind::AmericaParadrop => 0.0,
            HostDeliverPayloadKind::SuperweaponOclBomb => 140.0,
            HostDeliverPayloadKind::SuperweaponCrateDrop => {
                crate::game_logic::host_money_crate::SUPERWEAPON_CRATE_DROP_DELIVERY_DISTANCE
            }
        }
    }

    /// Whether this kind should spawn residual payload objects on drop frames.
    pub fn spawns_payload_objects(self) -> bool {
        matches!(
            self,
            HostDeliverPayloadKind::SupplyDropZoneCrate
                | HostDeliverPayloadKind::SuperweaponOclBomb
                | HostDeliverPayloadKind::SuperweaponCrateDrop
        )
    }

    /// Whether BuildingPickup residual cash should credit on drop complete.
    pub fn credits_building_pickup_cash(self) -> bool {
        matches!(self, HostDeliverPayloadKind::SupplyDropZoneCrate)
    }

    pub fn drop_audio(self) -> &'static str {
        match self {
            HostDeliverPayloadKind::SupplyDropZoneCrate => SUPPLY_DROP_CARGO_DROP_AUDIO,
            HostDeliverPayloadKind::AmericaParadrop => "ParadropLanding",
            HostDeliverPayloadKind::SuperweaponOclBomb => "BombDrop",
            HostDeliverPayloadKind::SuperweaponCrateDrop => SUPPLY_DROP_CARGO_DROP_AUDIO,
        }
    }

    /// Absolute frame when item index `i` is due (0-based).
    ///
    /// first_item = activate + approach + door_delay
    /// item_i = first_item + i * drop_delay
    pub fn item_drop_frame(self, activate_frame: u32, item_index: u32) -> u32 {
        let first = activate_frame
            .saturating_add(self.approach_delay_frames())
            .saturating_add(self.door_delay_frames());
        first.saturating_add(item_index.saturating_mul(self.drop_delay_frames()))
    }

    /// Frame when delivery is fully complete (last item due), or approach end
    /// when payload_count is 0 (paradrop bookkeeping).
    pub fn mission_complete_frame(self, activate_frame: u32) -> u32 {
        let count = self.payload_count();
        if count == 0 {
            return activate_frame.saturating_add(self.approach_delay_frames());
        }
        self.item_drop_frame(activate_frame, count.saturating_sub(1))
    }
}

/// Lifecycle of a queued host DeliverPayload mission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostDeliverPayloadPhase {
    /// Queued after OCL / special-power; waiting for approach / door delay.
    Queued,
    /// DropDelay stagger in progress (at least one item spawned, more remaining).
    Dropping,
    /// Payload resolved (all items spawned and/or cash credited).
    Completed,
    /// Cancelled (source died / invalid) before drop complete.
    Cancelled,
}

/// One pending or completed host DeliverPayload cargo mission.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostDeliverPayloadMission {
    pub id: u32,
    pub kind: HostDeliverPayloadKind,
    pub source_object: ObjectId,
    /// Live transport Object spawned by OCLSpecialPower residual (optional).
    pub transport_object_id: Option<ObjectId>,
    pub source_team: super::Team,
    /// Player that owned the source when this deferred mission was queued.
    /// Kept separately from `source_team` because allied same-faction players
    /// must not receive one another's crates or payload ownership.
    #[serde(default)]
    pub source_owner_player_id: Option<u32>,
    pub target_position: Vec3,
    pub activate_frame: u32,
    /// Frame when first payload item is due (approach + door delay).
    pub drop_frame: u32,
    /// Frame when last payload item is due (stagger complete).
    pub complete_frame: u32,
    pub phase: HostDeliverPayloadPhase,
    /// Transport template residual honesty (`AmericaJetCargoPlane`).
    pub transport_template: String,
    /// PutInContainer residual honesty.
    pub put_in_container: String,
    /// Payload template used (or intended) for spawned units.
    pub payload_template: String,
    /// Number of payload units requested at queue time.
    pub payload_count: u32,
    /// Number of payload items already spawned under DropDelay stagger.
    pub items_dropped: u32,
    /// Optional approach delay override (frames). None = kind default.
    pub approach_delay_override: Option<u32>,
    /// Optional door delay override (frames). None = kind default.
    pub door_delay_override: Option<u32>,
    /// Object ids of payload units successfully created.
    pub spawned_payload_ids: Vec<ObjectId>,
    /// BuildingPickup residual cash credited on complete (supply crates).
    pub cash_credited: u32,
    /// MaxAttempts residual honesty.
    pub max_attempts: u32,
    /// PreOpenDistance residual honesty.
    pub pre_open_distance: f32,
    /// DeliveryDistance residual honesty.
    pub delivery_distance: f32,
}

/// Spawn plan for one due payload item (DropDelay stagger).
#[derive(Debug, Clone)]
pub struct HostDeliverPayloadItemPlan {
    pub mission_id: u32,
    pub kind: HostDeliverPayloadKind,
    pub source_object: ObjectId,
    pub source_team: super::Team,
    pub source_owner_player_id: Option<u32>,
    pub target_position: Vec3,
    pub payload_template: String,
    /// 0-based item index within mission.
    pub item_index: u32,
    pub spawn_position: Vec3,
    /// True when this item is the last residual payload for the mission.
    pub is_final_item: bool,
}

impl HostDeliverPayloadMission {
    pub fn effective_approach_delay(&self) -> u32 {
        self.approach_delay_override
            .unwrap_or_else(|| self.kind.approach_delay_frames())
    }
    pub fn effective_door_delay(&self) -> u32 {
        self.door_delay_override
            .unwrap_or_else(|| self.kind.door_delay_frames())
    }
    pub fn item_drop_frame_for(&self, item_index: u32) -> u32 {
        let first = self
            .activate_frame
            .saturating_add(self.effective_approach_delay())
            .saturating_add(self.effective_door_delay());
        first.saturating_add(self.kind.drop_delay_frames().saturating_mul(item_index))
    }
    /// Recompute drop_frame/complete_frame from overrides.
    pub fn recompute_schedule(&mut self) {
        self.drop_frame = self.item_drop_frame_for(0);
        let last = self.payload_count.saturating_sub(1);
        self.complete_frame = self.item_drop_frame_for(last);
    }
}

/// Legacy multi-position plan alias (formation snapshot at first drop).
#[derive(Debug, Clone)]
pub struct HostDeliverPayloadDropPlan {
    pub mission_id: u32,
    pub kind: HostDeliverPayloadKind,
    pub source_object: ObjectId,
    pub source_team: super::Team,
    pub source_owner_player_id: Option<u32>,
    pub target_position: Vec3,
    pub payload_template: String,
    pub spawn_positions: Vec<Vec3>,
}

/// Host registry of DeliverPayload cargo missions.
#[derive(Debug, Clone, Default)]
pub struct HostDeliverPayloadRegistry {
    next_id: u32,
    missions: HashMap<u32, HostDeliverPayloadMission>,
    /// CreateAtEdge AmericaJetCargoPlane flight presentation residual.
    cargo_flights: HashMap<u32, HostCargoPlaneFlight>,
    completed_this_frame: Vec<u32>,
    activated_this_frame: Vec<u32>,
    items_spawned_this_frame: Vec<(u32, ObjectId)>,
    /// Total cargo flights queued (honesty).
    pub flights_queued: u32,
    /// Total payload objects spawned across all missions (honesty).
    pub payload_spawned_total: u32,
    /// Total BuildingPickup residual cash credited via cargo path (honesty).
    pub cash_credited_total: u32,
    /// Total DropDelay stagger item events (honesty).
    pub stagger_items_total: u32,
    /// AmericaCrateParachute residual chute-open events (OpenDist freefall).
    pub crate_parachute_opens: u32,
    /// AmericaCrateParachute residual land events.
    pub crate_parachute_lands: u32,
    /// C++ m_isParachuteDirectly setOverrideDestination residual arms.
    pub parachute_directly_overrides: u32,
    /// Open-chute XZ steps toward DeliverPayload target residual.
    pub parachute_directly_steps: u32,
    /// CreateAtEdge residual edge-spawn events (honesty).
    pub create_at_edge_spawns: u32,
    /// DeliveryDistance band entries observed (honesty).
    pub delivery_band_entries: u32,
    /// Door open residual events (honesty).
    pub door_open_events: u32,
    /// AmericaCrateParachute bone attach presentation builds (honesty).
    pub crate_bone_attach_builds: u32,
    /// ConsiderNewApproach residual entries (honesty).
    pub reapproach_events: u32,
    /// RecoverFromOffMap residual entries (honesty).
    pub off_map_recover_events: u32,
    /// HeadOffMap residual entries (honesty).
    pub head_off_map_events: u32,
    /// DropVariance residual apply events (honesty; includes zero-variance supply path).
    pub drop_variance_applies: u32,
    /// VisiblePayload residual rack drop events (honesty).
    pub visible_payload_drops: u32,
    /// VisiblePayload residual intervals completed (honesty).
    pub visible_payload_intervals: u32,
}

impl HostDeliverPayloadRegistry {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            missions: HashMap::new(),
            cargo_flights: HashMap::new(),
            completed_this_frame: Vec::new(),
            activated_this_frame: Vec::new(),
            items_spawned_this_frame: Vec::new(),
            flights_queued: 0,
            payload_spawned_total: 0,
            cash_credited_total: 0,
            stagger_items_total: 0,
            crate_parachute_opens: 0,
            crate_parachute_lands: 0,
            parachute_directly_overrides: 0,
            parachute_directly_steps: 0,
            create_at_edge_spawns: 0,
            delivery_band_entries: 0,
            door_open_events: 0,
            crate_bone_attach_builds: 0,
            reapproach_events: 0,
            off_map_recover_events: 0,
            head_off_map_events: 0,
            drop_variance_applies: 0,
            visible_payload_drops: 0,
            visible_payload_intervals: 0,
        }
    }

    pub fn clear(&mut self) {
        *self = Self::new();
    }

    pub fn clear_frame_events(&mut self) {
        self.completed_this_frame.clear();
        self.activated_this_frame.clear();
        self.items_spawned_this_frame.clear();
    }

    pub fn next_id(&self) -> u32 {
        self.next_id
    }

    pub fn flights_queued(&self) -> u32 {
        self.flights_queued
    }

    pub fn payload_spawned_total(&self) -> u32 {
        self.payload_spawned_total
    }

    pub fn cash_credited_total(&self) -> u32 {
        self.cash_credited_total
    }

    pub fn stagger_items_total(&self) -> u32 {
        self.stagger_items_total
    }

    pub fn restore_from_snapshot(
        &mut self,
        next_id: u32,
        missions: impl IntoIterator<Item = HostDeliverPayloadMission>,
        flights_queued: u32,
        payload_spawned_total: u32,
        cash_credited_total: u32,
    ) {
        self.clear();
        let mut max_id = 0_u32;
        for mission in missions {
            max_id = max_id.max(mission.id);
            self.missions.insert(mission.id, mission);
        }
        self.next_id = next_id.max(max_id.saturating_add(1)).max(1);
        self.flights_queued = flights_queued;
        self.payload_spawned_total = payload_spawned_total;
        self.cash_credited_total = cash_credited_total;
    }

    pub fn mission_count(&self) -> usize {
        self.missions.len()
    }

    pub fn pending_count(&self) -> usize {
        self.missions
            .values()
            .filter(|m| {
                matches!(
                    m.phase,
                    HostDeliverPayloadPhase::Queued | HostDeliverPayloadPhase::Dropping
                )
            })
            .count()
    }

    pub fn completed_count(&self) -> usize {
        self.missions
            .values()
            .filter(|m| m.phase == HostDeliverPayloadPhase::Completed)
            .count()
    }

    pub fn get(&self, id: u32) -> Option<&HostDeliverPayloadMission> {
        self.missions.get(&id)
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut HostDeliverPayloadMission> {
        self.missions.get_mut(&id)
    }

    pub fn missions_snapshot(&self) -> Vec<HostDeliverPayloadMission> {
        let mut v: Vec<_> = self.missions.values().cloned().collect();
        v.sort_by_key(|m| m.id);
        v
    }

    pub fn pending_of_kind(&self, kind: HostDeliverPayloadKind) -> Vec<&HostDeliverPayloadMission> {
        self.missions
            .values()
            .filter(|m| {
                m.kind == kind
                    && matches!(
                        m.phase,
                        HostDeliverPayloadPhase::Queued | HostDeliverPayloadPhase::Dropping
                    )
            })
            .collect()
    }

    pub fn completed_of_kind(
        &self,
        kind: HostDeliverPayloadKind,
    ) -> Vec<&HostDeliverPayloadMission> {
        self.missions
            .values()
            .filter(|m| m.phase == HostDeliverPayloadPhase::Completed && m.kind == kind)
            .collect()
    }

    pub fn activated_this_frame(&self) -> &[u32] {
        &self.activated_this_frame
    }

    pub fn completed_this_frame(&self) -> &[u32] {
        &self.completed_this_frame
    }

    /// Line-formation drop positions around target + DropOffset residual.
    pub fn drop_positions(
        center: Vec3,
        unit_count: u32,
        spacing: f32,
        drop_offset: Vec3,
    ) -> Vec<Vec3> {
        if unit_count == 0 {
            return Vec::new();
        }
        let n = unit_count as usize;
        let mut positions = Vec::with_capacity(n);
        for i in 0..n {
            let offset = if n > 1 {
                let total_width = (n - 1) as f32 * spacing;
                (i as f32 * spacing) - (total_width / 2.0)
            } else {
                0.0
            };
            positions.push(Vec3::new(
                center.x + offset + drop_offset.x,
                center.y + drop_offset.y,
                center.z + drop_offset.z,
            ));
        }
        positions
    }

    /// Single item formation position for stagger residual.
    pub fn drop_position_for_item(
        center: Vec3,
        unit_count: u32,
        item_index: u32,
        spacing: f32,
        drop_offset: Vec3,
    ) -> Vec3 {
        let positions = Self::drop_positions(center, unit_count, spacing, drop_offset);
        positions
            .get(item_index as usize)
            .copied()
            .unwrap_or(center + drop_offset)
    }

    /// Queue a DeliverPayload cargo mission. Returns host mission id.
    /// Queue SuperweaponOclBomb with approach/door delays matching special-power impact.
    pub fn queue_superweapon_ocl_bomb(
        &mut self,
        source_object: ObjectId,
        source_team: super::Team,
        target_position: Vec3,
        activate_frame: u32,
        payload_template: impl Into<String>,
        impact_delay_frames: u32,
    ) -> u32 {
        self.queue_superweapon_ocl_bomb_for_owner(
            source_object,
            source_team,
            None,
            target_position,
            activate_frame,
            payload_template,
            impact_delay_frames,
        )
    }

    /// Queue a superweapon payload while retaining the exact player that
    /// launched the OCL.  The team-only wrapper remains for old snapshots and
    /// scripted paths that cannot identify a player.
    pub fn queue_superweapon_ocl_bomb_for_owner(
        &mut self,
        source_object: ObjectId,
        source_team: super::Team,
        source_owner_player_id: Option<u32>,
        target_position: Vec3,
        activate_frame: u32,
        payload_template: impl Into<String>,
        impact_delay_frames: u32,
    ) -> u32 {
        let id = self.queue_for_owner(
            HostDeliverPayloadKind::SuperweaponOclBomb,
            source_object,
            source_team,
            source_owner_player_id,
            target_position,
            activate_frame,
            payload_template,
        );
        if let Some(m) = self.missions.get_mut(&id) {
            // Door residual 5f; approach absorbs the rest of impact delay.
            let door = SUPERWEAPON_OCL_BOMB_DOOR_DELAY_FRAMES.min(impact_delay_frames);
            let approach = impact_delay_frames.saturating_sub(door);
            m.approach_delay_override = Some(approach);
            m.door_delay_override = Some(door);
            m.recompute_schedule();
        }
        id
    }

    pub fn queue(
        &mut self,
        kind: HostDeliverPayloadKind,
        source_object: ObjectId,
        source_team: super::Team,
        target_position: Vec3,
        activate_frame: u32,
        payload_template: impl Into<String>,
    ) -> u32 {
        self.queue_for_owner(
            kind,
            source_object,
            source_team,
            None,
            target_position,
            activate_frame,
            payload_template,
        )
    }

    /// Queue a mission with the player identity of its source preserved across
    /// the deferred flight/drop boundary.  The legacy [`Self::queue`] API is
    /// intentionally retained for genuinely team-only callers.
    pub fn queue_for_owner(
        &mut self,
        kind: HostDeliverPayloadKind,
        source_object: ObjectId,
        source_team: super::Team,
        source_owner_player_id: Option<u32>,
        target_position: Vec3,
        activate_frame: u32,
        payload_template: impl Into<String>,
    ) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1).max(1);
        // Spawning kinds: first item after approach + DoorDelay.
        // Non-spawning (Paradrop bookkeeping): complete at approach residual end.
        let drop_frame = if kind.spawns_payload_objects() {
            kind.item_drop_frame(activate_frame, 0)
        } else {
            kind.mission_complete_frame(activate_frame)
        };
        let complete_frame = kind.mission_complete_frame(activate_frame);
        let mission = HostDeliverPayloadMission {
            id,
            kind,
            source_object,
            transport_object_id: None,
            source_team,
            source_owner_player_id,
            target_position,
            activate_frame,
            drop_frame,
            complete_frame,
            approach_delay_override: None,
            door_delay_override: None,
            phase: HostDeliverPayloadPhase::Queued,
            transport_template: kind.transport_template().to_string(),
            put_in_container: kind.put_in_container().to_string(),
            payload_template: payload_template.into(),
            payload_count: kind.payload_count(),
            items_dropped: 0,
            spawned_payload_ids: Vec::new(),
            cash_credited: 0,
            max_attempts: kind.max_attempts(),
            pre_open_distance: kind.pre_open_distance(),
            delivery_distance: kind.delivery_distance(),
        };
        self.missions.insert(id, mission);
        self.activated_this_frame.push(id);
        self.flights_queued = self.flights_queued.saturating_add(1);
        // CreateAtEdge AmericaJetCargoPlane flight residual (presentation state).
        if kind.spawns_payload_objects() {
            let mut flight = HostCargoPlaneFlight::new_supply_drop(id, target_position);
            if kind == HostDeliverPayloadKind::SuperweaponOclBomb {
                flight.transport_template = kind.transport_template().to_string();
                // B52 preferred height residual honesty.
                flight.preferred_height = flight.preferred_height.max(120.0);
                flight.delivery_distance = 140.0;
            } else if kind == HostDeliverPayloadKind::SuperweaponCrateDrop {
                flight.delivery_distance = kind.delivery_distance();
            }
            self.create_at_edge_spawns = self.create_at_edge_spawns.saturating_add(1);
            self.cargo_flights.insert(id, flight);
        }
        id
    }

    /// Residual CreateAtEdge cargo-plane flight presentation for a mission.
    pub fn cargo_flight(&self, mission_id: u32) -> Option<&HostCargoPlaneFlight> {
        self.cargo_flights.get(&mission_id)
    }

    pub fn cargo_flight_mut(&mut self, mission_id: u32) -> Option<&mut HostCargoPlaneFlight> {
        self.cargo_flights.get_mut(&mission_id)
    }

    /// Snapshot of residual cargo flights (sorted by mission id).
    pub fn cargo_flights_snapshot(&self) -> Vec<HostCargoPlaneFlight> {
        let mut v: Vec<_> = self.cargo_flights.values().cloned().collect();
        v.sort_by_key(|f| f.mission_id);
        v
    }

    /// Tick residual CreateAtEdge cargo-plane flights (presentation / approach).
    pub fn tick_cargo_flights(&mut self) {
        let mission_states: Vec<(u32, u32, u32, bool)> = self
            .missions
            .values()
            .map(|m| {
                (
                    m.id,
                    m.items_dropped,
                    m.payload_count,
                    m.phase == HostDeliverPayloadPhase::Completed
                        || m.phase == HostDeliverPayloadPhase::Cancelled,
                )
            })
            .collect();
        for (id, items_dropped, payload_count, complete) in mission_states {
            let Some(flight) = self.cargo_flights.get_mut(&id) else {
                continue;
            };
            let was_band = matches!(
                flight.phase,
                HostCargoPlaneFlightPhase::InDeliveryBand
                    | HostCargoPlaneFlightPhase::DoorOpening
                    | HostCargoPlaneFlightPhase::Delivering
            );
            let was_door = flight.door_open;
            let was_reapproach = flight.phase == HostCargoPlaneFlightPhase::ConsideringNewApproach;
            let was_recover = flight.phase == HostCargoPlaneFlightPhase::RecoveringFromOffMap;
            let was_depart = flight.phase == HostCargoPlaneFlightPhase::Departing;
            flight.tick(items_dropped, payload_count, complete);
            let now_band = matches!(
                flight.phase,
                HostCargoPlaneFlightPhase::InDeliveryBand
                    | HostCargoPlaneFlightPhase::DoorOpening
                    | HostCargoPlaneFlightPhase::Delivering
                    | HostCargoPlaneFlightPhase::Departing
                    | HostCargoPlaneFlightPhase::Complete
            );
            if !was_band && now_band {
                self.delivery_band_entries = self.delivery_band_entries.saturating_add(1);
            }
            if !was_door && flight.door_open {
                self.door_open_events = self.door_open_events.saturating_add(1);
            }
            if !was_reapproach && flight.phase == HostCargoPlaneFlightPhase::ConsideringNewApproach
            {
                self.reapproach_events = self.reapproach_events.saturating_add(1);
            }
            if !was_recover && flight.phase == HostCargoPlaneFlightPhase::RecoveringFromOffMap {
                self.off_map_recover_events = self.off_map_recover_events.saturating_add(1);
            }
            if !was_depart && flight.phase == HostCargoPlaneFlightPhase::Departing {
                self.head_off_map_events = self.head_off_map_events.saturating_add(1);
            }
        }
    }

    /// Build AmericaCrateParachute bone attach residual presentation and record honesty.
    pub fn build_crate_parachute_attach(
        &mut self,
        para_pos: (f32, f32, f32),
        pitch: f32,
        roll: f32,
        chute_open: bool,
    ) -> HostCrateParachuteAttach {
        self.crate_bone_attach_builds = self.crate_bone_attach_builds.saturating_add(1);
        crate_parachute_attach_presentation(para_pos, pitch, roll, chute_open)
    }

    /// Build per-item spawn plans for DropDelay stagger residual.
    ///
    /// At most one item per mission per call (matches C++ one exit per DropDelay tick).
    pub fn plan_due_item_spawns(&self, current_frame: u32) -> Vec<HostDeliverPayloadItemPlan> {
        let mut plans = Vec::new();
        for mission in self.missions.values() {
            if !matches!(
                mission.phase,
                HostDeliverPayloadPhase::Queued | HostDeliverPayloadPhase::Dropping
            ) {
                continue;
            }
            if !mission.kind.spawns_payload_objects() {
                // Paradrop bookkeeping completes at complete_frame without host spawn.
                continue;
            }
            let next_index = mission.items_dropped;
            if next_index >= mission.payload_count {
                continue;
            }
            let due = mission.item_drop_frame_for(next_index);
            if current_frame < due {
                continue;
            }
            let drop_offset = mission.kind.drop_offset();
            let mut spawn_position = if let Some(flight) = self.cargo_flights.get(&mission.id) {
                // C++ DeliveringState drops each contained item from its current
                // transport-carried position, then adds DropOffset. Because the
                // aircraft keeps flying during DropDelay, successive items trace
                // the flight path; they are not a precomputed line centered on
                // the click. ObjectCreationList.cpp:415-490 loads the payload
                // into the transport; DeliverPayloadAIUpdate.cpp:704-724 exits
                // one item and uses `item->getPosition() + variance + offset`.
                Vec3::new(
                    flight.current_pos.x + drop_offset.x,
                    flight.current_pos.y + drop_offset.y,
                    flight.current_pos.z + drop_offset.z,
                )
            } else {
                // Snapshot-legacy rows may predate cargo-flight persistence.
                // Keep the former target-centered fallback only for those rows.
                let fallback = Self::drop_position_for_item(
                    mission.target_position,
                    mission.payload_count,
                    next_index,
                    mission.kind.payload_spacing(),
                    drop_offset,
                );
                Vec3::new(
                    fallback.x,
                    cargo_crate_drop_height(drop_offset.y),
                    fallback.z,
                )
            };
            if !spawn_position.y.is_finite() {
                spawn_position.y = cargo_crate_drop_height(drop_offset.y);
            }
            plans.push(HostDeliverPayloadItemPlan {
                mission_id: mission.id,
                kind: mission.kind,
                source_object: mission.source_object,
                source_team: mission.source_team,
                source_owner_player_id: mission.source_owner_player_id,
                target_position: mission.target_position,
                payload_template: mission.payload_template.clone(),
                item_index: next_index,
                spawn_position,
                is_final_item: next_index + 1 >= mission.payload_count,
            });
        }
        plans.sort_by_key(|p| (p.mission_id, p.item_index));
        plans
    }

    /// Legacy: full formation plan when first item is due (tests / observers).
    pub fn plan_due_drops(&self, current_frame: u32) -> Vec<HostDeliverPayloadDropPlan> {
        let mut plans = Vec::new();
        for mission in self.missions.values() {
            if !matches!(
                mission.phase,
                HostDeliverPayloadPhase::Queued | HostDeliverPayloadPhase::Dropping
            ) || current_frame < mission.drop_frame
            {
                continue;
            }
            // Only emit once at first drop frame while still Queued (observer snapshot).
            if mission.phase != HostDeliverPayloadPhase::Queued && mission.items_dropped > 0 {
                continue;
            }
            let spawn_positions = if mission.kind.spawns_payload_objects() {
                Self::drop_positions(
                    mission.target_position,
                    mission.payload_count,
                    mission.kind.payload_spacing(),
                    mission.kind.drop_offset(),
                )
            } else {
                Vec::new()
            };
            plans.push(HostDeliverPayloadDropPlan {
                mission_id: mission.id,
                kind: mission.kind,
                source_object: mission.source_object,
                source_team: mission.source_team,
                source_owner_player_id: mission.source_owner_player_id,
                target_position: mission.target_position,
                payload_template: mission.payload_template.clone(),
                spawn_positions,
            });
        }
        plans.sort_by_key(|p| p.mission_id);
        plans
    }

    /// Record one staggered payload item spawn.
    ///
    /// When final item is recorded, phase → Completed (cash may be applied later
    /// via [`Self::record_cash_credited`] or [`Self::record_drop_complete`]).
    pub fn record_item_spawned(&mut self, mission_id: u32, spawned_id: Option<ObjectId>) {
        let Some(mission) = self.missions.get_mut(&mission_id) else {
            return;
        };
        if !matches!(
            mission.phase,
            HostDeliverPayloadPhase::Queued | HostDeliverPayloadPhase::Dropping
        ) {
            return;
        }
        if let Some(id) = spawned_id {
            mission.spawned_payload_ids.push(id);
            self.payload_spawned_total = self.payload_spawned_total.saturating_add(1);
            self.items_spawned_this_frame.push((mission_id, id));
        }
        mission.items_dropped = mission.items_dropped.saturating_add(1);
        self.stagger_items_total = self.stagger_items_total.saturating_add(1);
        if mission.items_dropped < mission.payload_count {
            mission.phase = HostDeliverPayloadPhase::Dropping;
        } else {
            mission.phase = HostDeliverPayloadPhase::Completed;
            self.completed_this_frame.push(mission_id);
        }
    }

    /// Credit BuildingPickup residual cash after mission complete.
    pub fn record_cash_credited(&mut self, mission_id: u32, cash_credited: u32) {
        if let Some(mission) = self.missions.get_mut(&mission_id) {
            if cash_credited > 0 {
                mission.cash_credited = mission.cash_credited.saturating_add(cash_credited);
                self.cash_credited_total = self.cash_credited_total.saturating_add(cash_credited);
            }
        }
    }

    /// Record full drop results (legacy / paradrop bookkeeping / bulk complete).
    pub fn record_drop_complete(
        &mut self,
        mission_id: u32,
        spawned_payload_ids: Vec<ObjectId>,
        cash_credited: u32,
    ) {
        if let Some(mission) = self.missions.get_mut(&mission_id) {
            if matches!(
                mission.phase,
                HostDeliverPayloadPhase::Queued | HostDeliverPayloadPhase::Dropping
            ) {
                let spawn_count = spawned_payload_ids.len() as u32;
                // If stagger already spawned some, only count newly provided ids.
                if mission.spawned_payload_ids.is_empty() {
                    mission.spawned_payload_ids = spawned_payload_ids;
                    mission.items_dropped = spawn_count;
                    self.payload_spawned_total =
                        self.payload_spawned_total.saturating_add(spawn_count);
                    self.stagger_items_total = self.stagger_items_total.saturating_add(spawn_count);
                } else if !spawned_payload_ids.is_empty() {
                    for id in spawned_payload_ids {
                        if !mission.spawned_payload_ids.contains(&id) {
                            mission.spawned_payload_ids.push(id);
                            mission.items_dropped = mission.items_dropped.saturating_add(1);
                            self.payload_spawned_total =
                                self.payload_spawned_total.saturating_add(1);
                            self.stagger_items_total = self.stagger_items_total.saturating_add(1);
                        }
                    }
                }
                mission.cash_credited = cash_credited;
                mission.phase = HostDeliverPayloadPhase::Completed;
                self.completed_this_frame.push(mission_id);
                self.cash_credited_total = self.cash_credited_total.saturating_add(cash_credited);
            } else if mission.phase == HostDeliverPayloadPhase::Completed && cash_credited > 0 {
                // Allow late cash attach after stagger complete.
                let delta = cash_credited.saturating_sub(mission.cash_credited);
                mission.cash_credited = cash_credited;
                self.cash_credited_total = self.cash_credited_total.saturating_add(delta);
            }
        }
    }

    /// Cancel one pending mission. Completed missions are historical records
    /// and must not be rewritten when their transport later dies or exits.
    pub fn cancel_mission(&mut self, mission_id: u32) -> bool {
        let Some(mission) = self.missions.get_mut(&mission_id) else {
            return false;
        };
        if !matches!(
            mission.phase,
            HostDeliverPayloadPhase::Queued | HostDeliverPayloadPhase::Dropping
        ) {
            return false;
        }
        mission.phase = HostDeliverPayloadPhase::Cancelled;
        true
    }

    /// Cancel pending missions owned by a destroyed source object.
    pub fn cancel_for_source(&mut self, source: ObjectId) {
        for mission in self.missions.values_mut() {
            if mission.source_object == source
                && matches!(
                    mission.phase,
                    HostDeliverPayloadPhase::Queued | HostDeliverPayloadPhase::Dropping
                )
            {
                mission.phase = HostDeliverPayloadPhase::Cancelled;
            }
        }
    }

    /// AmericaCrateParachute residual honesty (OpenDist chute open observed).
    pub fn record_crate_parachute_open(&mut self) {
        self.crate_parachute_opens = self.crate_parachute_opens.saturating_add(1);
    }

    pub fn record_crate_parachute_land(&mut self) {
        self.crate_parachute_lands = self.crate_parachute_lands.saturating_add(1);
    }

    pub fn record_parachute_directly_override(&mut self) {
        self.parachute_directly_overrides = self.parachute_directly_overrides.saturating_add(1);
    }

    pub fn record_parachute_directly_step(&mut self) {
        self.parachute_directly_steps = self.parachute_directly_steps.saturating_add(1);
    }

    /// Apply DropVariance residual to a drop position and record honesty.
    ///
    /// Supply Drop Zone uses zero variance (identity). ClusterMines / CarpetBomb
    /// OCL residual samples axes with variance **> 0**.
    pub fn apply_drop_variance(
        &mut self,
        pos: Vec3,
        variance: (f32, f32, f32),
        sample_x: f32,
        sample_y: f32,
        sample_z: f32,
    ) -> Vec3 {
        self.drop_variance_applies = self.drop_variance_applies.saturating_add(1);
        apply_drop_variance_residual(pos, variance, sample_x, sample_y, sample_z)
    }

    /// Run one VisiblePayload residual drop interval on a rack and record honesty.
    pub fn record_visible_payload_interval(
        &mut self,
        rack: &mut HostVisiblePayloadRack,
    ) -> Vec<HostVisiblePayloadDropEvent> {
        let events = rack.drop_interval();
        if !events.is_empty() {
            self.visible_payload_intervals = self.visible_payload_intervals.saturating_add(1);
            self.visible_payload_drops = self
                .visible_payload_drops
                .saturating_add(events.len() as u32);
        }
        events
    }

}

/// DropDelay / DoorDelay ms → logic frames residual (30 FPS).
pub fn drop_delay_frames_from_ms(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) / (1000.0 / DELIVER_PAYLOAD_LOGIC_FPS)).round() as u32
}

/// Residual approach band: DeliveryDistance + PreOpenDistance (C++ allowedDistance).
pub fn residual_allowed_delivery_distance(kind: HostDeliverPayloadKind) -> f32 {
    kind.delivery_distance() + kind.pre_open_distance()
}
