//! Persist live Paradrop / Leaflet / SneakAttack mid-flight registries.
//!
//! C++ `DeliverPayloadAIUpdate::xfer` v5 writes approach / drop-delay / decal
//! so a cargo plane still dumps remaining payloads after load. The leftover
//! `DeliverPayloadAIUpdate` struct carries those fields but has no instance
//! Snapshotable xfer (only its ModuleData does), so live persistence is here.
//! Live host queues the
//! same mid-flight work on `host_paradrops` / `host_leaflet_drops` /
//! `host_sneak_attacks`, which `GameLogic` construct clears and snapshot
//! never rebound — save mid-approach cancelled the drop.
//!
//! The typed record rebinds this work to the receiving world.

use crate::game_logic::host_leaflet_drop::HostLeafletDropMission;
use crate::game_logic::host_paradrop::HostParadropMission;
use crate::game_logic::host_sneak_attack::{HostSneakAttackMission, PendingSneakShockwave};
use crate::game_logic::GameLogic;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};


struct RuntimeDeliverPayload {
    paradrop_next_id: u32,
    paradrop_missions: Vec<HostParadropMission>,
    paradrop_transports_spawned: u32,
    paradrop_parachutes_dropped: u32,
    leaflet_next_id: u32,
    leaflet_missions: Vec<HostLeafletDropMission>,
    leaflet_activation_count: u32,
    leaflet_disable_count: u32,
    leaflet_transports_spawned: u32,
    leaflet_containers_dropped: u32,
    sneak_next_id: u32,
    sneak_missions: Vec<HostSneakAttackMission>,
    sneak_activation_count: u32,
    sneak_tunnel_spawn_count: u32,
    sneak_shockwave_hit_count: u32,
    sneak_pending_shockwaves: Vec<PendingSneakShockwave>,
    sneak_multi_pulse_applies: u32,
    sneak_tunnel_starts_spawned: u32,
}


/// Schema-107 typed DPLS continuation. Mission row order is the owner's
/// canonical sorted order; all finite f32 values retain exact IEEE bits,
/// including -0.0 and subnormals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DeliverPayloadRecordSnapshot {
    pub paradrop_next_id: u32,
    pub paradrop_missions: Vec<ParadropMissionSnapshot>,
    pub paradrop_transports_spawned: u32,
    pub paradrop_parachutes_dropped: u32,
    pub leaflet_next_id: u32,
    pub leaflet_missions: Vec<LeafletMissionSnapshot>,
    pub leaflet_activation_count: u32,
    pub leaflet_disable_count: u32,
    pub leaflet_transports_spawned: u32,
    pub leaflet_containers_dropped: u32,
    pub sneak_next_id: u32,
    pub sneak_missions: Vec<SneakMissionSnapshot>,
    pub sneak_activation_count: u32,
    pub sneak_tunnel_spawn_count: u32,
    pub sneak_shockwave_hit_count: u32,
    pub sneak_pending_shockwaves: Vec<PendingSneakShockwaveSnapshot>,
    pub sneak_multi_pulse_applies: u32,
    pub sneak_tunnel_starts_spawned: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParadropMissionSnapshot {
    pub id: u32,
    pub kind: crate::game_logic::host_paradrop::HostParadropKind,
    pub source_object: crate::game_logic::ObjectId,
    pub transport_object_id: Option<crate::game_logic::ObjectId>,
    pub source_team: crate::game_logic::Team,
    pub source_owner_player_id: Option<u32>,
    pub target_position_bits: [u32; 3],
    pub activate_frame: u32,
    pub drop_frame: u32,
    pub phase: crate::game_logic::host_paradrop::HostParadropPhase,
    pub unit_template: String,
    pub unit_count: u32,
    pub spawned_unit_ids: Vec<crate::game_logic::ObjectId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeafletMissionSnapshot {
    pub id: u32,
    pub kind: crate::game_logic::host_leaflet_drop::HostLeafletDropKind,
    pub source_object: crate::game_logic::ObjectId,
    pub source_team: crate::game_logic::Team,
    pub target_position_bits: [u32; 3],
    pub activate_frame: u32,
    pub impact_frame: u32,
    pub phase: crate::game_logic::host_leaflet_drop::HostLeafletDropPhase,
    pub disables: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SneakMissionSnapshot {
    pub id: u32,
    pub kind: crate::game_logic::host_sneak_attack::HostSneakAttackKind,
    pub source_object: crate::game_logic::ObjectId,
    pub source_team: crate::game_logic::Team,
    pub source_owner_player_id: Option<u32>,
    pub target_position_bits: [u32; 3],
    pub placement_angle_bits: u32,
    pub activate_frame: u32,
    pub spawn_frame: u32,
    pub phase: crate::game_logic::host_sneak_attack::HostSneakAttackPhase,
    pub tunnel_template: String,
    pub tunnel_start_object: Option<crate::game_logic::ObjectId>,
    pub spawned_tunnel_id: Option<crate::game_logic::ObjectId>,
    pub shockwave_hits: u32,
    pub shockwave_damage_total_bits: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingSneakShockwaveSnapshot {
    pub mission_id: u32,
    pub source_object: crate::game_logic::ObjectId,
    pub source_team: crate::game_logic::Team,
    pub source_owner_player_id: Option<u32>,
    pub target_position_bits: [u32; 3],
    pub apply_frame: u32,
    pub damage_bits: u32,
    pub radius_bits: u32,
    pub weapon_name: String,
    pub pulse_index: u8,
}

fn vec3_bits(v: glam::Vec3) -> [u32; 3] {
    [v.x.to_bits(), v.y.to_bits(), v.z.to_bits()]
}

fn vec3_from_bits(bits: [u32; 3]) -> glam::Vec3 {
    glam::Vec3::new(f32::from_bits(bits[0]), f32::from_bits(bits[1]), f32::from_bits(bits[2]))
}

fn finite_vec3(bits: [u32; 3]) -> bool {
    bits.iter().all(|bits| f32::from_bits(*bits).is_finite())
}

fn paradrop_to_typed(m: &HostParadropMission) -> ParadropMissionSnapshot {
    ParadropMissionSnapshot {
        id: m.id,
        kind: m.kind,
        source_object: m.source_object,
        transport_object_id: m.transport_object_id,
        source_team: m.source_team,
        source_owner_player_id: m.source_owner_player_id,
        target_position_bits: vec3_bits(m.target_position),
        activate_frame: m.activate_frame,
        drop_frame: m.drop_frame,
        phase: m.phase,
        unit_template: m.unit_template.clone(),
        unit_count: m.unit_count,
        spawned_unit_ids: m.spawned_unit_ids.clone(),
    }
}

fn paradrop_to_runtime(m: &ParadropMissionSnapshot) -> HostParadropMission {
    HostParadropMission {
        id: m.id,
        kind: m.kind,
        source_object: m.source_object,
        transport_object_id: m.transport_object_id,
        source_team: m.source_team,
        source_owner_player_id: m.source_owner_player_id,
        target_position: vec3_from_bits(m.target_position_bits),
        activate_frame: m.activate_frame,
        drop_frame: m.drop_frame,
        phase: m.phase,
        unit_template: m.unit_template.clone(),
        unit_count: m.unit_count,
        spawned_unit_ids: m.spawned_unit_ids.clone(),
    }
}

fn leaflet_to_typed(m: &HostLeafletDropMission) -> LeafletMissionSnapshot {
    LeafletMissionSnapshot {
        id: m.id,
        kind: m.kind,
        source_object: m.source_object,
        source_team: m.source_team,
        target_position_bits: vec3_bits(m.target_position),
        activate_frame: m.activate_frame,
        impact_frame: m.impact_frame,
        phase: m.phase,
        disables: m.disables,
    }
}

fn leaflet_to_runtime(m: &LeafletMissionSnapshot) -> HostLeafletDropMission {
    HostLeafletDropMission {
        id: m.id,
        kind: m.kind,
        source_object: m.source_object,
        source_team: m.source_team,
        target_position: vec3_from_bits(m.target_position_bits),
        activate_frame: m.activate_frame,
        impact_frame: m.impact_frame,
        phase: m.phase,
        disables: m.disables,
    }
}

fn sneak_to_typed(m: &HostSneakAttackMission) -> SneakMissionSnapshot {
    SneakMissionSnapshot {
        id: m.id,
        kind: m.kind,
        source_object: m.source_object,
        source_team: m.source_team,
        source_owner_player_id: m.source_owner_player_id,
        target_position_bits: vec3_bits(m.target_position),
        placement_angle_bits: m.placement_angle.to_bits(),
        activate_frame: m.activate_frame,
        spawn_frame: m.spawn_frame,
        phase: m.phase,
        tunnel_template: m.tunnel_template.clone(),
        tunnel_start_object: m.tunnel_start_object,
        spawned_tunnel_id: m.spawned_tunnel_id,
        shockwave_hits: m.shockwave_hits,
        shockwave_damage_total_bits: m.shockwave_damage_total.to_bits(),
    }
}

fn sneak_to_runtime(m: &SneakMissionSnapshot) -> HostSneakAttackMission {
    HostSneakAttackMission {
        id: m.id,
        kind: m.kind,
        source_object: m.source_object,
        source_team: m.source_team,
        source_owner_player_id: m.source_owner_player_id,
        target_position: vec3_from_bits(m.target_position_bits),
        placement_angle: f32::from_bits(m.placement_angle_bits),
        activate_frame: m.activate_frame,
        spawn_frame: m.spawn_frame,
        phase: m.phase,
        tunnel_template: m.tunnel_template.clone(),
        tunnel_start_object: m.tunnel_start_object,
        spawned_tunnel_id: m.spawned_tunnel_id,
        shockwave_hits: m.shockwave_hits,
        shockwave_damage_total: f32::from_bits(m.shockwave_damage_total_bits),
    }
}

fn shockwave_to_typed(m: &PendingSneakShockwave) -> PendingSneakShockwaveSnapshot {
    PendingSneakShockwaveSnapshot {
        mission_id: m.mission_id,
        source_object: m.source_object,
        source_team: m.source_team,
        source_owner_player_id: m.source_owner_player_id,
        target_position_bits: vec3_bits(m.target_position),
        apply_frame: m.apply_frame,
        damage_bits: m.damage.to_bits(),
        radius_bits: m.radius.to_bits(),
        weapon_name: m.weapon_name.clone(),
        pulse_index: m.pulse_index,
    }
}

fn shockwave_to_runtime(m: &PendingSneakShockwaveSnapshot) -> PendingSneakShockwave {
    PendingSneakShockwave {
        mission_id: m.mission_id,
        source_object: m.source_object,
        source_team: m.source_team,
        source_owner_player_id: m.source_owner_player_id,
        target_position: vec3_from_bits(m.target_position_bits),
        apply_frame: m.apply_frame,
        damage: f32::from_bits(m.damage_bits),
        radius: f32::from_bits(m.radius_bits),
        weapon_name: m.weapon_name.clone(),
        pulse_index: m.pulse_index,
    }
}

fn typed_to_runtime(payload: &DeliverPayloadRecordSnapshot) -> RuntimeDeliverPayload {
    RuntimeDeliverPayload {
        paradrop_next_id: payload.paradrop_next_id,
        paradrop_missions: payload.paradrop_missions.iter().map(paradrop_to_runtime).collect(),
        paradrop_transports_spawned: payload.paradrop_transports_spawned,
        paradrop_parachutes_dropped: payload.paradrop_parachutes_dropped,
        leaflet_next_id: payload.leaflet_next_id,
        leaflet_missions: payload.leaflet_missions.iter().map(leaflet_to_runtime).collect(),
        leaflet_activation_count: payload.leaflet_activation_count,
        leaflet_disable_count: payload.leaflet_disable_count,
        leaflet_transports_spawned: payload.leaflet_transports_spawned,
        leaflet_containers_dropped: payload.leaflet_containers_dropped,
        sneak_next_id: payload.sneak_next_id,
        sneak_missions: payload.sneak_missions.iter().map(sneak_to_runtime).collect(),
        sneak_activation_count: payload.sneak_activation_count,
        sneak_tunnel_spawn_count: payload.sneak_tunnel_spawn_count,
        sneak_shockwave_hit_count: payload.sneak_shockwave_hit_count,
        sneak_pending_shockwaves: payload.sneak_pending_shockwaves.iter().map(shockwave_to_runtime).collect(),
        sneak_multi_pulse_applies: payload.sneak_multi_pulse_applies,
        sneak_tunnel_starts_spawned: payload.sneak_tunnel_starts_spawned,
    }
}

pub(crate) fn validate_typed_payload(
    payload: &DeliverPayloadRecordSnapshot,
) -> SaveLoadResult<()> {
    let mut ids = std::collections::HashSet::new();
    let mut transports = std::collections::HashSet::new();
    for row in &payload.paradrop_missions {
        use crate::game_logic::host_paradrop::HostParadropPhase;
        if !ids.insert(row.id)
            || row.unit_template.is_empty()
            || row.spawned_unit_ids.len() > row.unit_count as usize
            || row.transport_object_id.is_some_and(|id| !transports.insert(id))
            || (matches!(row.phase, HostParadropPhase::Approaching | HostParadropPhase::Dropping)
                && row.transport_object_id.is_none())
            || !finite_vec3(row.target_position_bits)
        {
            return Err(corrupted("invalid or duplicate DPLS paradrop mission"));
        }
    }
    let mut ids = std::collections::HashSet::new();
    for row in &payload.leaflet_missions {
        if !ids.insert(row.id) || !finite_vec3(row.target_position_bits) {
            return Err(corrupted("invalid or duplicate DPLS leaflet mission"));
        }
    }
    let mut ids = std::collections::HashSet::new();
    for row in &payload.sneak_missions {
        let angle = f32::from_bits(row.placement_angle_bits);
        let damage = f32::from_bits(row.shockwave_damage_total_bits);
        if !ids.insert(row.id)
            || row.tunnel_template.is_empty()
            || !finite_vec3(row.target_position_bits)
            || !angle.is_finite()
            || !damage.is_finite()
            || damage < 0.0
        {
            return Err(corrupted("invalid or duplicate DPLS sneak mission"));
        }
    }
    let mut pulses = std::collections::HashSet::new();
    for row in &payload.sneak_pending_shockwaves {
        let damage = f32::from_bits(row.damage_bits);
        let radius = f32::from_bits(row.radius_bits);
        if !pulses.insert((row.mission_id, row.pulse_index))
            || row.weapon_name.is_empty()
            || !finite_vec3(row.target_position_bits)
            || !damage.is_finite()
            || damage < 0.0
            || !radius.is_finite()
            || radius < 0.0
        {
            return Err(corrupted("invalid or duplicate DPLS pending shockwave"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("deliver-payload continuation: {error}"))
}

impl DeliverPayloadRecordSnapshot {
    fn is_empty(&self) -> bool {
        self.paradrop_missions.is_empty()
            && self.paradrop_transports_spawned == 0
            && self.paradrop_parachutes_dropped == 0
            && self.leaflet_missions.is_empty()
            && self.leaflet_activation_count == 0
            && self.leaflet_disable_count == 0
            && self.leaflet_transports_spawned == 0
            && self.leaflet_containers_dropped == 0
            && self.sneak_missions.is_empty()
            && self.sneak_activation_count == 0
            && self.sneak_tunnel_spawn_count == 0
            && self.sneak_shockwave_hit_count == 0
            && self.sneak_pending_shockwaves.is_empty()
            && self.sneak_multi_pulse_applies == 0
            && self.sneak_tunnel_starts_spawned == 0
    }
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<DeliverPayloadRecordSnapshot>> {
    let payload = capture(game_logic);
    if payload.is_empty() {
        return Ok(None);
    }
    validate_typed_payload(&payload)?;
    Ok(Some(payload))
}

pub(super) fn apply(
    saved: Option<&DeliverPayloadRecordSnapshot>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    // Fail-closed: a reused GameLogic must not keep pre-load mid-flight drops.
    let Some(typed) = saved else {
        game_logic.host_paradrops.clear();
        game_logic.host_leaflet_drops.clear();
        game_logic.host_sneak_attacks.clear();
        return Ok(());
    };
    validate_typed_payload(typed)?;
    game_logic.host_paradrops.clear();
    game_logic.host_leaflet_drops.clear();
    game_logic.host_sneak_attacks.clear();
    apply_payload(game_logic, typed_to_runtime(typed));
    Ok(())
}

fn capture(game_logic: &GameLogic) -> DeliverPayloadRecordSnapshot {
    let paradrop = &game_logic.host_paradrops;
    let leaflet = &game_logic.host_leaflet_drops;
    let sneak = &game_logic.host_sneak_attacks;
    DeliverPayloadRecordSnapshot {
        paradrop_next_id: paradrop.next_id(),
        paradrop_missions: paradrop.missions_snapshot().iter().map(paradrop_to_typed).collect(),
        paradrop_transports_spawned: paradrop.transports_spawned,
        paradrop_parachutes_dropped: paradrop.parachutes_dropped,
        leaflet_next_id: leaflet.next_id(),
        leaflet_missions: leaflet.missions_snapshot().iter().map(leaflet_to_typed).collect(),
        leaflet_activation_count: leaflet.activation_count,
        leaflet_disable_count: leaflet.disable_count,
        leaflet_transports_spawned: leaflet.transports_spawned,
        leaflet_containers_dropped: leaflet.containers_dropped,
        sneak_next_id: sneak.next_id(),
        sneak_missions: sneak.missions_snapshot().iter().map(sneak_to_typed).collect(),
        sneak_activation_count: sneak.activation_count,
        sneak_tunnel_spawn_count: sneak.tunnel_spawn_count,
        sneak_shockwave_hit_count: sneak.shockwave_hit_count,
        sneak_pending_shockwaves: sneak.pending_shockwaves.iter().map(shockwave_to_typed).collect(),
        sneak_multi_pulse_applies: sneak.multi_pulse_applies,
        sneak_tunnel_starts_spawned: sneak.tunnel_starts_spawned,
    }
}

fn apply_payload(game_logic: &mut GameLogic, payload: RuntimeDeliverPayload) {
    game_logic
        .host_paradrops
        .restore_from_snapshot(payload.paradrop_next_id, payload.paradrop_missions);
    game_logic.host_paradrops.transports_spawned = payload.paradrop_transports_spawned;
    game_logic.host_paradrops.parachutes_dropped = payload.paradrop_parachutes_dropped;

    game_logic
        .host_leaflet_drops
        .restore_from_snapshot(payload.leaflet_next_id, payload.leaflet_missions);
    game_logic.host_leaflet_drops.activation_count = payload.leaflet_activation_count;
    game_logic.host_leaflet_drops.disable_count = payload.leaflet_disable_count;
    game_logic.host_leaflet_drops.transports_spawned = payload.leaflet_transports_spawned;
    game_logic.host_leaflet_drops.containers_dropped = payload.leaflet_containers_dropped;

    game_logic
        .host_sneak_attacks
        .restore_from_snapshot(payload.sneak_next_id, payload.sneak_missions);
    game_logic.host_sneak_attacks.activation_count = payload.sneak_activation_count;
    game_logic.host_sneak_attacks.tunnel_spawn_count = payload.sneak_tunnel_spawn_count;
    game_logic.host_sneak_attacks.shockwave_hit_count = payload.sneak_shockwave_hit_count;
    game_logic.host_sneak_attacks.pending_shockwaves = payload.sneak_pending_shockwaves;
    game_logic.host_sneak_attacks.multi_pulse_applies = payload.sneak_multi_pulse_applies;
    game_logic.host_sneak_attacks.tunnel_starts_spawned = payload.sneak_tunnel_starts_spawned;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::host_leaflet_drop::HostLeafletDropKind;
    use crate::game_logic::host_paradrop::{
        HostParadropKind, HostParadropPhase, PARADROP_RESIDUAL_TEMPLATE,
    };
    use crate::game_logic::host_sneak_attack::{
        HostSneakAttackKind, HostSneakAttackPhase, GLA_SNEAK_TUNNEL_TEMPLATE,
    };
    use crate::game_logic::{GameLogic, ObjectId, Team};
    use glam::Vec3;

    #[test]
    fn absent_suffix_clears_pre_load_missions() {
        let mut logic = GameLogic::new();
        logic.host_paradrops.queue(
            HostParadropKind::AmericaParadrop,
            ObjectId(1),
            Team::USA,
            Vec3::ZERO,
            0,
            PARADROP_RESIDUAL_TEMPLATE,
        );
        apply(None, &mut logic).expect("apply");
        assert_eq!(logic.host_paradrops.pending_count(), 0);
        assert_eq!(logic.host_leaflet_drops.pending_count(), 0);
        assert_eq!(logic.host_sneak_attacks.pending_count(), 0);
    }

    #[test]
    fn ranger_paradrop_resumes_stagger_and_keeps_a_container_for_each_rider() {
        use crate::assets::pristine_bones::{PristineBoneAssets, PristineBoneSource};
        use crate::command_system::SpecialPowerType;
        use crate::game_logic::host_paradrop::{
            AMERICA_RANGER_TEMPLATE, PARADROP_DROP_DELAY_FRAMES, PARADROP_PARACHUTE_CONTAINER,
        };
        use crate::game_logic::{Player, ScriptPresentationEffects};

        struct NoBones;
        impl PristineBoneAssets for NoBones {
            fn pristine_bones_for_draws(
                &self,
                _: &PristineBoneSource<'_>,
                _: &str,
                _: i32,
                _: usize,
            ) -> Result<Vec<glam::Mat4>, String> {
                Ok(Vec::new())
            }
        }

        let mut world = GameLogic::new();
        world.admit_object_ini_sources([(
            "paradrop-delivery.ini".into(),
            r#"
Object DropSource
 KindOf = STRUCTURE
End
Object AmericaInfantryRanger
 KindOf = INFANTRY
End
Object AmericaJetCargoPlane
 KindOf = AIRCRAFT VEHICLE
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 800
  InitialHealth = 800
 End
 Behavior = PhysicsBehavior ModuleTag_Physics
  Mass = 20
 End
End
Object AmericaParachute
 KindOf = PARACHUTE
 Behavior = ParachuteContain ModuleTag_Parachute
  AllowInsideKindOf = INFANTRY
  ParachuteOpenDist = 25
 End
 Behavior = PhysicsBehavior ModuleTag_Physics
  Mass = 1
 End
End
"#.into(),
        )]).unwrap();
        world.add_player(Player::new(1, Team::USA, "Paradrops", true));
        let source = world.create_object_for_player("DropSource", 1, Vec3::ZERO).unwrap();
        let drop = world.queue_paradrop(
            &SpecialPowerType::Paradrop, source, Vec3::new(240.0, 0.0, 180.0)
        ).unwrap();

        let plane = world.host_paradrops.get(drop).unwrap().transport_object_id.unwrap();
        let interval = PARADROP_DROP_DELAY_FRAMES + 1;
        let mut effects = ScriptPresentationEffects {
            pristine_bones: Some(&NoBones),
            ..Default::default()
        };
        let mut arrival = None;
        let mut first_release = None;
        let mut overlapping = None;
        let mut released_frames = Vec::new();
        let mut previous_release_position: Option<Vec3> = None;
        for frame in 0..200 {
            world.frame = frame;
            world.update_paradrop_cargo_planes();
            if first_release.is_some_and(|first| frame >= first + 2 * interval) {
                world.update_paradrops_with_effects(&mut effects);
            } else {
                world.update_paradrops();
            }
            let mission = world.host_paradrops.get(drop).unwrap();
            if mission.phase == HostParadropPhase::Dropping {
                arrival.get_or_insert(frame);
            }
            if mission.spawned_unit_ids.len() > released_frames.len() {
                assert_eq!(mission.spawned_unit_ids.len(), released_frames.len() + 1);
                released_frames.push(frame);
                first_release.get_or_insert(frame);
                let latest = world.get_objects().lookup(mission.spawned_unit_ids.last().unwrap()).unwrap();
                let chute = world.get_objects().lookup(&latest.contained_by.unwrap()).unwrap();
                let carrier = world.get_objects().lookup(&plane).unwrap();
                assert_eq!(chute.get_position(), carrier.get_position() - Vec3::Y * 10.0);
                let release_position = chute.get_position();
                if let Some(previous) = previous_release_position {
                    let heading = carrier.get_orientation();
                    let speed =
                        crate::game_logic::host_deliver_payload::B52_SPEED_PER_FRAME;
                    let expected = Vec3::new(heading.cos(), 0.0, heading.sin())
                        * (speed * interval as f32);
                    let actual = release_position - previous;
                    assert!(
                        (Vec3::new(actual.x, 0.0, actual.z) - expected).length() < 0.001,
                        "each release must advance along the flight path: {actual:?} vs {expected:?}",
                    );
                }
                previous_release_position = Some(release_position);
            }
            let completed = mission.phase == HostParadropPhase::Completed;
            world
                .integrate_owned_physics_motion_with_effects(&mut Default::default())
                .unwrap();
            if completed {
                break;
            }
            if first_release.is_some_and(|first| frame == first + 1) {
                let other = world.queue_paradrop(
                    &SpecialPowerType::Paradrop, source, Vec3::new(240.0, 0.0, 180.0)
                ).unwrap();
                overlapping = Some(other);
                assert_ne!(world.host_paradrops.get(other).unwrap().transport_object_id, Some(plane));
                let typed = capture_record(&world).unwrap().unwrap();
                apply(None, &mut world).unwrap();
                apply(Some(&typed), &mut world).unwrap();
                let mission = world.host_paradrops.get(drop).unwrap();
                assert_eq!(mission.spawned_unit_ids.len(), 1);
                assert_eq!(mission.drop_frame, first_release.unwrap() + interval);
                assert_eq!(mission.transport_object_id, Some(plane));
                // This field is a transient cargo steering cache. Simulate a freshly loaded plane.
                world.host_object_mut(plane).unwrap().paradrop_transport_target = None;
            }
        }
        let first = first_release.expect("actual inbound plane released payload");
        let door_delay = crate::game_logic::host_deliver_payload::CARGO_PLANE_DOOR_DELAY_FRAMES;
        assert_eq!(first, arrival.expect("aircraft reached delivery point") + door_delay + 1);
        assert_eq!(released_frames, (0..5).map(|i| first + i * interval).collect::<Vec<_>>());
        assert!(
            world.host_paradrops.get(overlapping.unwrap()).unwrap().is_pending(),
            "one plane completing must not retire the overlapping delivery",
        );

        let mission = world.host_paradrops.get(drop).unwrap();
        assert_eq!(mission.phase, HostParadropPhase::Completed);
        let mut chutes = std::collections::HashSet::new();
        for &id in &mission.spawned_unit_ids {
            let rider = world.get_objects().lookup(&id).unwrap();
            assert_eq!(rider.template_name, AMERICA_RANGER_TEMPLATE);
            assert_eq!(rider.owner_player_id, Some(1));
            assert!(rider.is_held_disabled());
            let chute = rider.contained_by.expect("one chute per released Ranger");
            assert!(chutes.insert(chute));
            let container = world.get_objects().lookup(&chute).unwrap();
            assert_eq!(container.template_name, PARADROP_PARACHUTE_CONTAINER);
            assert_eq!(container.contained_units(), vec![id]);
            assert_eq!(container.parachute_landing_override(), Some(mission.target_position));
        }
        assert_eq!(chutes.len(), 5);
        assert!(world.host_paradrops.parachutes_dropped >= 5);

        let riders = mission.spawned_unit_ids.clone();
        let presentation =
            crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 1)
                .unwrap();
        let inputs = world.with_own_services(|| presentation.unit_render_inputs());
        for rider in riders {
            assert_eq!(
                inputs.iter().filter(|input| input.id == rider).count(),
                1,
                "a parachuting Ranger stays visible while held by the chute",
            );
        }
    }

    #[test]
    fn snapshot_round_trips_mid_flight_paradrop_leaflet_sneak() {
        let mut source = GameLogic::new();
        let drop_id = source.host_paradrops.queue(
            HostParadropKind::AmericaParadrop,
            ObjectId(9),
            Team::USA,
            Vec3::new(10.0, 0.0, 20.0),
            10,
            PARADROP_RESIDUAL_TEMPLATE,
        );
        source.host_paradrops.transports_spawned = 1;
        let leaflet_id = source.host_leaflet_drops.queue(
            HostLeafletDropKind::UsaLeafletDrop,
            ObjectId(8),
            Team::USA,
            Vec3::new(30.0, 0.0, 40.0),
            20,
        );
        source.host_leaflet_drops.transports_spawned = 1;
        let sneak_id = source.host_sneak_attacks.queue(
            HostSneakAttackKind::GLASneakAttack,
            ObjectId(7),
            Team::GLA,
            Vec3::new(50.0, 0.0, 60.0),
            30,
            GLA_SNEAK_TUNNEL_TEMPLATE,
        );
        source
            .host_sneak_attacks
            .pending_shockwaves
            .push(PendingSneakShockwave {
                mission_id: sneak_id,
                source_object: ObjectId(7),
                source_team: Team::GLA,
                source_owner_player_id: None,
                target_position: Vec3::new(50.0, 0.0, 60.0),
                apply_frame: 31,
                damage: 10.0,
                radius: 35.0,
                weapon_name: "SneakAttackShockwaveWeaponSmall".to_string(),
                pulse_index: 0,
            });

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            snapshot.lifecycle_records.deliver_payloads.is_some(),
            "deliver_payloads continuation must be captured"
        );

        let mut loaded = GameLogic::new();
        builder
            .restore_from_snapshot(&snapshot, &mut loaded)
            .expect("restore");

        assert_eq!(loaded.host_paradrops.pending_count(), 1);
        let drop = loaded.host_paradrops.get(drop_id).expect("paradrop");
        assert_eq!(drop.phase, HostParadropPhase::Queued);
        assert_eq!(
            drop.drop_frame,
            source.host_paradrops.get(drop_id).unwrap().drop_frame
        );
        assert_eq!(loaded.host_paradrops.transports_spawned, 1);

        assert_eq!(loaded.host_leaflet_drops.pending_count(), 1);
        let leaflet = loaded.host_leaflet_drops.get(leaflet_id).expect("leaflet");
        assert_eq!(
            leaflet.impact_frame,
            source
                .host_leaflet_drops
                .get(leaflet_id)
                .unwrap()
                .impact_frame
        );

        assert_eq!(loaded.host_sneak_attacks.pending_count(), 1);
        let sneak = loaded.host_sneak_attacks.get(sneak_id).expect("sneak");
        assert_eq!(sneak.phase, HostSneakAttackPhase::Queued);
        assert_eq!(
            sneak.spawn_frame,
            source.host_sneak_attacks.get(sneak_id).unwrap().spawn_frame
        );
        assert_eq!(loaded.host_sneak_attacks.pending_shockwaves.len(), 1);
    }
}

#[cfg(test)]
mod typed_wire_tests {
    use super::*;
    use crate::game_logic::host_leaflet_drop::{HostLeafletDropKind, HostLeafletDropPhase};
    use crate::game_logic::host_paradrop::{HostParadropKind, HostParadropPhase};
    use crate::game_logic::host_sneak_attack::{HostSneakAttackKind, HostSneakAttackPhase};
    use crate::game_logic::{ObjectId, Team};

    fn sample_payload() -> DeliverPayloadRecordSnapshot {
        DeliverPayloadRecordSnapshot {
            paradrop_next_id: 1,
            paradrop_missions: vec![ParadropMissionSnapshot {
                id: 0,
                kind: HostParadropKind::AmericaParadrop,
                source_object: ObjectId(7),
                transport_object_id: Some(ObjectId(19)),
                source_team: Team::USA,
                source_owner_player_id: Some(0),
                target_position_bits: [
                    (-0.0f32).to_bits(),
                    f32::MIN_POSITIVE.to_bits(),
                    1.0e-42f32.to_bits(),
                ],
                activate_frame: 10,
                drop_frame: 20,
                phase: HostParadropPhase::Queued,
                unit_template: "TestInfantry".into(),
                unit_count: 5,
                spawned_unit_ids: vec![ObjectId(8)],
            }],
            paradrop_transports_spawned: 1,
            paradrop_parachutes_dropped: 2,
            leaflet_next_id: 1,
            leaflet_missions: vec![LeafletMissionSnapshot {
                id: 0,
                kind: HostLeafletDropKind::UsaLeafletDrop,
                source_object: ObjectId(9),
                source_team: Team::USA,
                target_position_bits: [
                    1.0e-42f32.to_bits(),
                    (-0.0f32).to_bits(),
                    f32::MIN_POSITIVE.to_bits(),
                ],
                activate_frame: 30,
                impact_frame: 40,
                phase: HostLeafletDropPhase::Queued,
                disables: 3,
            }],
            leaflet_activation_count: 1,
            leaflet_disable_count: 2,
            leaflet_transports_spawned: 3,
            leaflet_containers_dropped: 4,
            sneak_next_id: 1,
            sneak_missions: vec![SneakMissionSnapshot {
                id: 0,
                kind: HostSneakAttackKind::GLASneakAttack,
                source_object: ObjectId(10),
                source_team: Team::GLA,
                source_owner_player_id: Some(1),
                target_position_bits: [
                    f32::MIN_POSITIVE.to_bits(),
                    1.0e-42f32.to_bits(),
                    (-0.0f32).to_bits(),
                ],
                placement_angle_bits: (-0.0f32).to_bits(),
                activate_frame: 50,
                spawn_frame: 60,
                phase: HostSneakAttackPhase::Queued,
                tunnel_template: "GLASneakAttackTunnelNetwork".into(),
                tunnel_start_object: Some(ObjectId(11)),
                spawned_tunnel_id: Some(ObjectId(12)),
                shockwave_hits: 5,
                shockwave_damage_total_bits: f32::MIN_POSITIVE.to_bits(),
            }],
            sneak_activation_count: 1,
            sneak_tunnel_spawn_count: 2,
            sneak_shockwave_hit_count: 3,
            sneak_pending_shockwaves: vec![PendingSneakShockwaveSnapshot {
                mission_id: 0,
                source_object: ObjectId(10),
                source_team: Team::GLA,
                source_owner_player_id: Some(1),
                target_position_bits: [
                    (-0.0f32).to_bits(),
                    1.0e-42f32.to_bits(),
                    f32::MIN_POSITIVE.to_bits(),
                ],
                apply_frame: 61,
                damage_bits: f32::MIN_POSITIVE.to_bits(),
                radius_bits: 1.0e-42f32.to_bits(),
                weapon_name: "SneakAttackShockwaveWeaponSmall".into(),
                pulse_index: 0,
            }],
            sneak_multi_pulse_applies: 4,
            sneak_tunnel_starts_spawned: 5,
        }
    }

    #[test]
    fn duplicate_or_nonfinite_dpls_rows_are_rejected() {
        let mut duplicate = sample_payload();
        duplicate
            .paradrop_missions
            .push(duplicate.paradrop_missions[0].clone());
        assert!(validate_typed_payload(&duplicate).is_err());
        let mut duplicate_pulse = sample_payload();
        duplicate_pulse
            .sneak_pending_shockwaves
            .push(duplicate_pulse.sneak_pending_shockwaves[0].clone());
        assert!(validate_typed_payload(&duplicate_pulse).is_err());
        let mut nan = sample_payload();
        nan.sneak_missions[0].placement_angle_bits = f32::NAN.to_bits();
        assert!(validate_typed_payload(&nan).is_err());
        let mut negative = sample_payload();
        negative.sneak_pending_shockwaves[0].radius_bits = (-1.0f32).to_bits();
        assert!(validate_typed_payload(&negative).is_err());
    }

    #[test]
    fn malformed_dpls_rejects_before_receiver_mutation() {
        let mut target = GameLogic::new();
        target.host_paradrops.queue(
            HostParadropKind::AmericaParadrop,
            ObjectId(1),
            Team::USA,
            glam::Vec3::ZERO,
            0,
            "TestInfantry",
        );
        assert_eq!(target.host_paradrops.pending_count(), 1);

        let mut payload = sample_payload();
        payload.paradrop_missions[0].target_position_bits[0] = f32::NAN.to_bits();
        assert!(apply(Some(&payload), &mut target).is_err());
        assert_eq!(target.host_paradrops.pending_count(), 1);
    }
}
