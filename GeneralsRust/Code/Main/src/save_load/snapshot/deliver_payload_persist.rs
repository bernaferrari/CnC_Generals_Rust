//! Continuation for paradrop, leaflet and Sneak Attack missions.

use crate::game_logic::GameLogic;
use crate::game_logic::host_leaflet_drop::HostLeafletDropMission;
use crate::game_logic::host_paradrop::HostParadropMission;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::sneak_attack::{HostSneakAttackMission, PendingSneakShockwave};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct DeliverPayloadRecordSnapshot {
    pub paradrop_next_id: u32,
    pub paradrop_missions: Vec<HostParadropMission>,
    pub paradrop_transports_spawned: u32,
    pub paradrop_parachutes_dropped: u32,
    pub leaflet_next_id: u32,
    pub leaflet_missions: Vec<HostLeafletDropMission>,
    pub leaflet_activation_count: u32,
    pub leaflet_disable_count: u32,
    pub leaflet_transports_spawned: u32,
    pub leaflet_containers_dropped: u32,
    pub sneak_next_id: u32,
    pub sneak_missions: Vec<HostSneakAttackMission>,
    pub sneak_activation_count: u32,
    pub sneak_tunnel_spawn_count: u32,
    pub sneak_shockwave_hit_count: u32,
    pub sneak_pending_shockwaves: Vec<PendingSneakShockwave>,
    pub sneak_multi_pulse_applies: u32,
    pub sneak_tunnel_starts_spawned: u32,
}

pub(crate) fn validate_typed_payload(payload: &DeliverPayloadRecordSnapshot) -> SaveLoadResult<()> {
    let mut ids = std::collections::HashSet::new();
    let mut transports = std::collections::HashSet::new();
    for row in &payload.paradrop_missions {
        use crate::game_logic::host_paradrop::HostParadropPhase;
        if !ids.insert(row.id)
            || row.unit_template.is_empty()
            || row.spawned_unit_ids.len() > row.unit_count as usize
            || row
                .transport_object_id
                .is_some_and(|id| !transports.insert(id))
            || (matches!(
                row.phase,
                HostParadropPhase::Approaching | HostParadropPhase::Dropping
            ) && row.transport_object_id.is_none())
            || !row.target_position.is_finite()
        {
            return Err(corrupted("invalid or duplicate DPLS paradrop mission"));
        }
    }
    let mut ids = std::collections::HashSet::new();
    for row in &payload.leaflet_missions {
        if !ids.insert(row.id) || !row.target_position.is_finite() {
            return Err(corrupted("invalid or duplicate DPLS leaflet mission"));
        }
    }
    let mut ids = std::collections::HashSet::new();
    for row in &payload.sneak_missions {
        if !ids.insert(row.id)
            || row.tunnel_template.is_empty()
            || !row.target_position.is_finite()
            || !row.placement_angle.is_finite()
            || !row.shockwave_damage_total.is_finite()
            || row.shockwave_damage_total < 0.0
        {
            return Err(corrupted("invalid or duplicate DPLS sneak mission"));
        }
    }
    let mut pulses = std::collections::HashSet::new();
    for row in &payload.sneak_pending_shockwaves {
        if !pulses.insert((row.mission_id, row.pulse_index))
            || row.weapon_name.is_empty()
            || !row.target_position.is_finite()
            || !row.damage.is_finite()
            || row.damage < 0.0
            || !row.radius.is_finite()
            || row.radius < 0.0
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
        game_logic.special_ops.deployments.host_paradrops.clear();
        game_logic.special_ops.deployments.host_leaflet_drops.clear();
        game_logic.special_ops.deployments.host_sneak_attacks.clear();
        return Ok(());
    };
    validate_typed_payload(typed)?;
    apply_payload(game_logic, typed);
    Ok(())
}

fn capture(game_logic: &GameLogic) -> DeliverPayloadRecordSnapshot {
    let paradrop = &game_logic.special_ops.deployments.host_paradrops;
    let leaflet = &game_logic.special_ops.deployments.host_leaflet_drops;
    let sneak = &game_logic.special_ops.deployments.host_sneak_attacks;
    DeliverPayloadRecordSnapshot {
        paradrop_next_id: paradrop.next_id(),
        paradrop_missions: paradrop.missions_snapshot(),
        paradrop_transports_spawned: paradrop.transports_spawned,
        paradrop_parachutes_dropped: paradrop.parachutes_dropped,
        leaflet_next_id: leaflet.next_id(),
        leaflet_missions: leaflet.missions_snapshot(),
        leaflet_activation_count: leaflet.activation_count,
        leaflet_disable_count: leaflet.disable_count,
        leaflet_transports_spawned: leaflet.transports_spawned,
        leaflet_containers_dropped: leaflet.containers_dropped,
        sneak_next_id: sneak.next_id(),
        sneak_missions: sneak.missions_snapshot(),
        sneak_activation_count: sneak.activation_count,
        sneak_tunnel_spawn_count: sneak.tunnel_spawn_count,
        sneak_shockwave_hit_count: sneak.shockwave_hit_count,
        sneak_pending_shockwaves: sneak.pending_shockwaves.clone(),
        sneak_multi_pulse_applies: sneak.multi_pulse_applies,
        sneak_tunnel_starts_spawned: sneak.tunnel_starts_spawned,
    }
}

fn apply_payload(game_logic: &mut GameLogic, payload: &DeliverPayloadRecordSnapshot) {
    game_logic.special_ops.deployments.host_paradrops.restore_from_snapshot(
        payload.paradrop_next_id,
        payload.paradrop_missions.iter().cloned(),
    );
    game_logic.special_ops.deployments.host_paradrops.transports_spawned = payload.paradrop_transports_spawned;
    game_logic.special_ops.deployments.host_paradrops.parachutes_dropped = payload.paradrop_parachutes_dropped;

    game_logic.special_ops.deployments.host_leaflet_drops.restore_from_snapshot(
        payload.leaflet_next_id,
        payload.leaflet_missions.iter().cloned(),
    );
    game_logic.special_ops.deployments.host_leaflet_drops.activation_count = payload.leaflet_activation_count;
    game_logic.special_ops.deployments.host_leaflet_drops.disable_count = payload.leaflet_disable_count;
    game_logic.special_ops.deployments.host_leaflet_drops.transports_spawned = payload.leaflet_transports_spawned;
    game_logic.special_ops.deployments.host_leaflet_drops.containers_dropped = payload.leaflet_containers_dropped;

    game_logic.special_ops.deployments.host_sneak_attacks.restore_from_snapshot(
        payload.sneak_next_id,
        payload.sneak_missions.iter().cloned(),
    );
    game_logic.special_ops.deployments.host_sneak_attacks.activation_count = payload.sneak_activation_count;
    game_logic.special_ops.deployments.host_sneak_attacks.tunnel_spawn_count = payload.sneak_tunnel_spawn_count;
    game_logic.special_ops.deployments.host_sneak_attacks.shockwave_hit_count = payload.sneak_shockwave_hit_count;
    game_logic.special_ops.deployments.host_sneak_attacks.pending_shockwaves = payload.sneak_pending_shockwaves.clone();
    game_logic.special_ops.deployments.host_sneak_attacks.multi_pulse_applies = payload.sneak_multi_pulse_applies;
    game_logic.special_ops.deployments.host_sneak_attacks.tunnel_starts_spawned = payload.sneak_tunnel_starts_spawned;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::host_leaflet_drop::HostLeafletDropKind;
    use crate::game_logic::host_paradrop::{
        HostParadropKind, HostParadropPhase, PARADROP_TEMPLATE,
    };
    use generals_sim::sneak_attack::{
        HostSneakAttackKind, HostSneakAttackPhase, GLA_SNEAK_TUNNEL_TEMPLATE,
    };
    use crate::game_logic::{GameLogic, ObjectId, Team};
    use glam::Vec3;

    #[test]
    fn absent_suffix_clears_pre_load_missions() {
        let mut logic = GameLogic::new();
        logic.special_ops.deployments.host_paradrops.queue(
            HostParadropKind::AmericaParadrop,
            ObjectId(1),
            Team::USA,
            Vec3::ZERO,
            0,
            PARADROP_TEMPLATE,
        );
        apply(None, &mut logic).expect("apply");
        assert_eq!(logic.special_ops.deployments.host_paradrops.pending_count(), 0);
        assert_eq!(logic.special_ops.deployments.host_leaflet_drops.pending_count(), 0);
        assert_eq!(logic.special_ops.deployments.host_sneak_attacks.pending_count(), 0);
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
        let drop = world.queue_deployment(
            &SpecialPowerType::Paradrop, source, Vec3::new(240.0, 0.0, 180.0)
        ).unwrap();

        let plane = world.special_ops.deployments.host_paradrops.get(drop).unwrap().transport_object_id.unwrap();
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
            world.timing.frame = frame;
            world.update_paradrop_cargo_planes();
            if first_release.is_some_and(|first| frame >= first + 2 * interval) {
                world.update_paradrops_with_effects(&mut effects);
            } else {
                world.update_paradrops();
            }
            let mission = world.special_ops.deployments.host_paradrops.get(drop).unwrap();
            if mission.phase == HostParadropPhase::Dropping {
                arrival.get_or_insert(frame);
            }
            if mission.spawned_unit_ids.len() > released_frames.len() {
                assert_eq!(mission.spawned_unit_ids.len(), released_frames.len() + 1);
                released_frames.push(frame);
                first_release.get_or_insert(frame);
                let latest = world.get_objects().lookup(mission.spawned_unit_ids.last().unwrap()).unwrap();
                let chute = world.get_objects().lookup(&latest.transit.contained_by.unwrap()).unwrap();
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
                let other = world.queue_deployment(
                    &SpecialPowerType::Paradrop, source, Vec3::new(240.0, 0.0, 180.0)
                ).unwrap();
                overlapping = Some(other);
                assert_ne!(world.special_ops.deployments.host_paradrops.get(other).unwrap().transport_object_id, Some(plane));
                let typed = capture_record(&world).unwrap().unwrap();
                apply(None, &mut world).unwrap();
                apply(Some(&typed), &mut world).unwrap();
                let mission = world.special_ops.deployments.host_paradrops.get(drop).unwrap();
                assert_eq!(mission.spawned_unit_ids.len(), 1);
                assert_eq!(mission.drop_frame, first_release.unwrap() + interval);
                assert_eq!(mission.transport_object_id, Some(plane));
                // This field is a transient cargo steering cache. Simulate a freshly loaded plane.
                world.host_object_mut(plane).unwrap().effects.payload.paradrop_transport_target = None;
            }
        }
        let first = first_release.expect("actual inbound plane released payload");
        let door_delay = crate::game_logic::host_deliver_payload::CARGO_PLANE_DOOR_DELAY_FRAMES;
        assert_eq!(first, arrival.expect("aircraft reached delivery point") + door_delay + 1);
        assert_eq!(released_frames, (0..5).map(|i| first + i * interval).collect::<Vec<_>>());
        assert!(
            world.special_ops.deployments.host_paradrops.get(overlapping.unwrap()).unwrap().is_pending(),
            "one plane completing must not retire the overlapping delivery",
        );

        let mission = world.special_ops.deployments.host_paradrops.get(drop).unwrap();
        assert_eq!(mission.phase, HostParadropPhase::Completed);
        let mut chutes = std::collections::HashSet::new();
        for &id in &mission.spawned_unit_ids {
            let rider = world.get_objects().lookup(&id).unwrap();
            assert_eq!(rider.identity.template_name, AMERICA_RANGER_TEMPLATE);
            assert_eq!(rider.owner_player_id, Some(1));
            assert!(rider.is_held_disabled());
            let chute = rider.transit.contained_by.expect("one chute per released Ranger");
            assert!(chutes.insert(chute));
            let container = world.get_objects().lookup(&chute).unwrap();
            assert_eq!(container.identity.template_name, PARADROP_PARACHUTE_CONTAINER);
            assert_eq!(container.contained_units(), vec![id]);
            assert_eq!(container.parachute_landing_override(), Some(mission.target_position));
        }
        assert_eq!(chutes.len(), 5);
        assert!(world.special_ops.deployments.host_paradrops.parachutes_dropped >= 5);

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
        let drop_id = source.special_ops.deployments.host_paradrops.queue(
            HostParadropKind::AmericaParadrop,
            ObjectId(9),
            Team::USA,
            Vec3::new(10.0, 0.0, 20.0),
            10,
            PARADROP_TEMPLATE,
        );
        source.special_ops.deployments.host_paradrops.transports_spawned = 1;
        let leaflet_id = source.special_ops.deployments.host_leaflet_drops.queue(
            HostLeafletDropKind::UsaLeafletDrop,
            ObjectId(8),
            Team::USA,
            Vec3::new(30.0, 0.0, 40.0),
            20,
        );
        source.special_ops.deployments.host_leaflet_drops.transports_spawned = 1;
        let sneak_id = source.special_ops.deployments.host_sneak_attacks.queue(
            HostSneakAttackKind::GLASneakAttack,
            ObjectId(7),
            Team::GLA,
            Vec3::new(50.0, 0.0, 60.0),
            30,
            GLA_SNEAK_TUNNEL_TEMPLATE,
        );
        source
            .special_ops.deployments.host_sneak_attacks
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

        assert_eq!(loaded.special_ops.deployments.host_paradrops.pending_count(), 1);
        let drop = loaded.special_ops.deployments.host_paradrops.get(drop_id).expect("paradrop");
        assert_eq!(drop.phase, HostParadropPhase::Queued);
        assert_eq!(
            drop.drop_frame,
            source.special_ops.deployments.host_paradrops.get(drop_id).unwrap().drop_frame
        );
        assert_eq!(loaded.special_ops.deployments.host_paradrops.transports_spawned, 1);

        assert_eq!(loaded.special_ops.deployments.host_leaflet_drops.pending_count(), 1);
        let leaflet = loaded.special_ops.deployments.host_leaflet_drops.get(leaflet_id).expect("leaflet");
        assert_eq!(
            leaflet.impact_frame,
            source
                .special_ops.deployments.host_leaflet_drops
                .get(leaflet_id)
                .unwrap()
                .impact_frame
        );

        assert_eq!(loaded.special_ops.deployments.host_sneak_attacks.pending_count(), 1);
        let sneak = loaded.special_ops.deployments.host_sneak_attacks.get(sneak_id).expect("sneak");
        assert_eq!(sneak.phase, HostSneakAttackPhase::Queued);
        assert_eq!(
            sneak.spawn_frame,
            source.special_ops.deployments.host_sneak_attacks.get(sneak_id).unwrap().spawn_frame
        );
        assert_eq!(loaded.special_ops.deployments.host_sneak_attacks.pending_shockwaves.len(), 1);
    }
}

#[cfg(test)]
mod validation_tests {
    use super::*;
    use crate::game_logic::host_leaflet_drop::{HostLeafletDropKind, HostLeafletDropPhase};
    use crate::game_logic::host_paradrop::{HostParadropKind, HostParadropPhase};
    use crate::game_logic::{ObjectId, Team};
    use generals_sim::sneak_attack::{HostSneakAttackKind, HostSneakAttackPhase};

    fn sample_payload() -> DeliverPayloadRecordSnapshot {
        DeliverPayloadRecordSnapshot {
            paradrop_next_id: 1,
            paradrop_missions: vec![HostParadropMission {
                id: 0,
                kind: HostParadropKind::AmericaParadrop,
                source_object: ObjectId(7),
                transport_object_id: Some(ObjectId(19)),
                source_team: Team::USA,
                source_owner_player_id: Some(0),
                target_position: glam::Vec3::new(-0.0, f32::MIN_POSITIVE, 1.0e-42f32),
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
            leaflet_missions: vec![HostLeafletDropMission {
                id: 0,
                kind: HostLeafletDropKind::UsaLeafletDrop,
                source_object: ObjectId(9),
                source_team: Team::USA,
                target_position: glam::Vec3::new(1.0e-42f32, -0.0, f32::MIN_POSITIVE),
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
            sneak_missions: vec![HostSneakAttackMission {
                id: 0,
                kind: HostSneakAttackKind::GLASneakAttack,
                source_object: ObjectId(10),
                source_team: Team::GLA,
                source_owner_player_id: Some(1),
                target_position: glam::Vec3::new(f32::MIN_POSITIVE, 1.0e-42f32, -0.0),
                placement_angle: -0.0,
                activate_frame: 50,
                spawn_frame: 60,
                phase: HostSneakAttackPhase::Queued,
                tunnel_template: "GLASneakAttackTunnelNetwork".into(),
                tunnel_start_object: Some(ObjectId(11)),
                spawned_tunnel_id: Some(ObjectId(12)),
                shockwave_hits: 5,
                shockwave_damage_total: f32::MIN_POSITIVE,
            }],
            sneak_activation_count: 1,
            sneak_tunnel_spawn_count: 2,
            sneak_shockwave_hit_count: 3,
            sneak_pending_shockwaves: vec![PendingSneakShockwave {
                mission_id: 0,
                source_object: ObjectId(10),
                source_team: Team::GLA,
                source_owner_player_id: Some(1),
                target_position: glam::Vec3::new(-0.0, 1.0e-42f32, f32::MIN_POSITIVE),
                apply_frame: 61,
                damage: f32::MIN_POSITIVE,
                radius: 1.0e-42f32,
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
        nan.sneak_missions[0].placement_angle = f32::NAN;
        assert!(validate_typed_payload(&nan).is_err());
        let mut negative = sample_payload();
        negative.sneak_pending_shockwaves[0].radius = -1.0;
        assert!(validate_typed_payload(&negative).is_err());
    }

    #[test]
    fn malformed_dpls_rejects_before_receiver_mutation() {
        let mut target = GameLogic::new();
        target.special_ops.deployments.host_paradrops.queue(
            HostParadropKind::AmericaParadrop,
            ObjectId(1),
            Team::USA,
            glam::Vec3::ZERO,
            0,
            "TestInfantry",
        );
        assert_eq!(target.special_ops.deployments.host_paradrops.pending_count(), 1);

        let mut payload = sample_payload();
        payload.paradrop_missions[0].target_position.x = f32::NAN;
        assert!(apply(Some(&payload), &mut target).is_err());
        assert_eq!(target.special_ops.deployments.host_paradrops.pending_count(), 1);
    }
}
