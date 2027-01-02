//! Real owner boundaries; CPP bridge callbacks finish before the next action/FX.
use super::super::*;
use crate::game_logic::combat::DamageType;
use crate::game_logic::host_usa_pilot::HostDeathType;
use crate::game_logic::object::DamageHitContext;
use generals_sim::object::BodyDamageType;
use glam::Vec3 as Coord3D;
use generals_sim::terrain::BridgeInfo;

fn isolated(name: &str, run: impl FnOnce()) {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(module_path!(), name, run);
}

fn bridge(world: &mut GameLogic, position: Vec3) -> (ObjectId, ObjectId, ObjectId, u8) {
    for (name, kind, health) in [
        ("OwnerSpan", KindOf::Bridge, 200.0),
        ("OwnerTower", KindOf::BridgeTower, 100.0),
    ] {
        let mut template = ThingTemplate::new(name);
        template
            .add_kind_of(kind)
            .add_kind_of(KindOf::Structure)
            .set_health(health);
        world.definitions.templates.insert(name.into(), template);
    }
    let span = world
        .create_object("OwnerSpan", Team::USA, position)
        .unwrap();
    let first = world
        .create_object("OwnerTower", Team::USA, position - Vec3::X * 40.0)
        .unwrap();
    let second = world
        .create_object("OwnerTower", Team::USA, position + Vec3::X * 40.0)
        .unwrap();
    let corners = [
        position + Vec3::new(-30.0, 0.0, -10.0),
        position + Vec3::new(-30.0, 0.0, 10.0),
        position + Vec3::new(30.0, 0.0, -10.0),
        position + Vec3::new(30.0, 0.0, 10.0),
    ];
    world
        .economy.infrastructure.bridge_behavior
        .register_span(span, corners[0], corners[1], corners[2], corners[3]);
    world
        .economy.infrastructure.bridge_behavior
        .bind_towers(span, [first, second, ObjectId(0), ObjectId(0)]);
    let coord = |p: Vec3| Coord3D::new(p.x, p.z, p.y);
    let mut info = BridgeInfo::new();
    info.bridge_object_id = span.0;
    info.from_left = coord(corners[0]);
    info.from_right = coord(corners[1]);
    info.to_left = coord(corners[2]);
    info.to_right = coord(corners[3]);
    let layer = world.reserve_owned_bridge(&info);
    world
        .services.world_services
        .terrain()
        .write()
        .unwrap()
        .prepend_bridge_on_layer(
            info,
            "OwnerSpan".into(),
            generals_sim::pathfinding::PathfindLayerEnum::from_u32(layer as u32),
        );
    (span, first, second, layer)
}

fn hit(world: &mut GameLogic, id: ObjectId, amount: f32, kind: DamageType) {
    if kind == DamageType::Healing {
        // Original bridge repair uses Object::attemptHealing, not weapon damage.
        world.apply_owned_healing(id, amount, None).unwrap();
        return;
    }
    world
        .apply_owned_damage(
            id,
            amount,
            None,
            kind,
            HostDeathType::Normal,
            None,
            &DamageHitContext::default(),
        )
        .unwrap();
}

#[test]
fn tower_mirrors_input_fraction_in_slot_order_before_damage_fx() {
    isolated(
        "tower_mirrors_input_fraction_in_slot_order_before_damage_fx",
        || {
            let mut world = GameLogic::new();
            let (span, first, second, _) = bridge(&mut world, Vec3::new(50.0, 5.0, 50.0));
            world
                .apply_owned_damage_with_killer_team_and_after_fx(
                    first,
                    40.0,
                    None,
                    DamageType::Bullet,
                    HostDeathType::Normal,
                    None,
                    &DamageHitContext::default(),
                    None,
                    |owner, victim| {
                        assert_eq!(victim, first);
                        let targets: Vec<_> = owner
                            .feedback.health_events
                            .snapshot_damage()
                            .iter()
                            .map(|e| e.target)
                            .collect();
                        assert_eq!(
                            targets,
                            [first, second, span],
                            "tower siblings precede span at real DamageFX"
                        );
                        // StructureArmor SMALL_ARMS=50%; mirror uses raw 40/100,
                        // not the victim's post-armor 20/100.
                        assert_eq!(owner.objects[&first].active_body_ledger.health.current, 80.0);
                        assert_eq!(owner.objects[&second].active_body_ledger.health.current, 80.0);
                        assert_eq!(owner.objects[&span].active_body_ledger.health.current, 160.0);
                    },
                )
                .unwrap();
        },
    );
}

#[test]
fn owned_linked_bridge_callbacks_ignore_another_world_with_identical_ids() {
    isolated(
        "owned_linked_bridge_callbacks_ignore_another_world_with_identical_ids",
        || {
            let mut first = GameLogic::new();
            let a = bridge(&mut first, Vec3::new(50.0, 5.0, 50.0));
            let mut second = GameLogic::new();
            let b = bridge(&mut second, Vec3::new(50.0, 5.0, 50.0));
            assert_eq!(a, b);
            hit(&mut first, a.1, 25.0, DamageType::Unresistable);
            let _ = second.sync_host_bridge_rubble_and_scaffolds();
            assert_eq!(first.objects[&a.0].active_body_ledger.health.current, 150.0);
            assert_eq!(first.objects[&a.2].active_body_ledger.health.current, 75.0);
            for id in [b.0, b.1, b.2] {
                assert_eq!(
                    second.objects[&id].active_body_ledger.health.current,
                    second.objects[&id].active_body_ledger.health.maximum
                );
            }
            second.reset();
            hit(&mut first, a.1, 25.0, DamageType::Unresistable);
            assert_eq!(first.objects[&a.0].active_body_ledger.health.current, 100.0);
        },
    );
}

#[test]
fn full_bridge_scan_resets_every_record_and_preserves_the_frame_query_gate() {
    isolated(
        "full_bridge_scan_resets_every_record_and_preserves_the_frame_query_gate",
        || {
            let mut world = GameLogic::new();
            let a = bridge(&mut world, Vec3::new(50.0, 5.0, 50.0));
            let b = bridge(&mut world, Vec3::new(150.0, 5.0, 150.0));
            hit(&mut world, a.0, 200.0, DamageType::Unresistable);
            assert!(
                world
                    .services.world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .is_bridge_broken(a.0.0)
            );
            assert!(
                world.objects[&a.1].status.death.started
                    && world.objects[&a.2].status.death.started
            );

            // Crossing a non-rubble threshold still invokes the full terrain scan.
            hit(&mut world, b.0, 80.0, DamageType::Unresistable);
            let terrain = world.services.world_services.terrain().read().unwrap();
            assert!(terrain.bridge_damage_states_changed());
            assert!(
                !terrain.is_bridge_broken(a.0.0),
                "unchanged earlier bridge record is reset by this full scan"
            );
            let mut order = Vec::new();
            terrain.for_each_bridge(|record| order.push(record.get_bridge_info().bridge_object_id));
            assert_eq!(
                order,
                [b.0.0, a.0.0],
                "original source admission prepends terrain records"
            );
            drop(terrain);
            world
                .services.world_services
                .terrain()
                .write()
                .unwrap()
                .begin_host_bridge_frame();
            assert!(
                !world
                    .services.world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .bridge_damage_states_changed()
            );
        },
    );
}

#[test]
fn rubble_splats_only_matching_layer_and_height_before_fx_with_self_source() {
    isolated(
        "rubble_splats_only_matching_layer_and_height_before_fx_with_self_source",
        || {
            let mut world = GameLogic::new();
            let (span, _, _, layer) = bridge(&mut world, Vec3::new(50.0, 5.0, 50.0));
            let mut template = ThingTemplate::new("OwnerOccupant");
            template.add_kind_of(KindOf::Infantry).set_health(100.0);
            world.definitions.templates.insert(template.name.clone(), template);
            let deck = world
                .create_object("OwnerOccupant", Team::USA, Vec3::new(50.0, 5.0, 50.0))
                .unwrap();
            let ground = world
                .create_object("OwnerOccupant", Team::USA, Vec3::new(50.0, 5.0, 50.0))
                .unwrap();
            let high = world
                .create_object("OwnerOccupant", Team::USA, Vec3::new(50.0, 100.0, 50.0))
                .unwrap();
            world.objects.get_mut(&deck).unwrap().motion.pathfind_layer = layer;
            world.objects.get_mut(&high).unwrap().motion.pathfind_layer = layer;
            world
                .apply_owned_damage_with_killer_team_and_after_fx(
                    span,
                    200.0,
                    None,
                    DamageType::Unresistable,
                    HostDeathType::Normal,
                    None,
                    &DamageHitContext::default(),
                    None,
                    |owner, _| {
                        let victim = &owner.objects[&deck];
                        assert_eq!(victim.active_body_ledger.health.current, 0.0);
                        assert_eq!(victim.status.death.kind, HostDeathType::Splatted);
                        assert!(victim.status.death.started);
                        let fall = owner
                            .feedback.health_events
                            .snapshot_damage()
                            .into_iter()
                            .find(|e| e.target == deck)
                            .unwrap();
                        assert_eq!(fall.source, Some(deck));
                        assert_eq!(
                            fall.damage_type_ordinal,
                            DamageType::Falling.to_store() as u32
                        );
                        assert_eq!(owner.objects[&ground].active_body_ledger.health.current, 100.0);
                        assert_eq!(owner.objects[&high].active_body_ledger.health.current, 100.0);
                    },
                )
                .unwrap();
        },
    );
}

#[test]
fn bridge_healing_finishes_mirrors_and_keeps_scaffold_layer_closed() {
    isolated(
        "bridge_healing_finishes_mirrors_and_keeps_scaffold_layer_closed",
        || {
            let mut world = GameLogic::new();
            let (span, first, second, layer) = bridge(&mut world, Vec3::new(50.0, 5.0, 50.0));
            hit(&mut world, span, 200.0, DamageType::Unresistable);
            assert!(world.economy.infrastructure.bridge_behavior.create_scaffolding(span));
            hit(&mut world, first, 25.0, DamageType::Healing);
            assert_eq!(world.objects[&span].active_body_ledger.health.current, 50.0);
            assert_eq!(world.objects[&second].active_body_ledger.health.current, 25.0);
            assert!(
                world
                    .services.world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .is_bridge_repaired(span.0)
            );
            let cell = world
                .pathfinding_system
                .grid
                .world_to_grid(Vec3::new(50.0, 5.0, 50.0));
            assert_eq!(
                world.pathfinding_system.grid.layer_cell_type(layer, cell),
                Some(generals_sim::pathfinding::PathfindCellType::BridgeImpassable)
            );
            let motion = world
                .economy.infrastructure.bridge_behavior
                .span(span)
                .unwrap()
                .scaffold_motion_frames;
            hit(&mut world, first, 25.0, DamageType::Healing);
            assert_eq!(
                world
                    .economy.infrastructure.bridge_behavior
                    .span(span)
                    .unwrap()
                    .scaffold_motion_frames,
                motion,
                "body callbacks never advance scaffold animations"
            );
            assert!(
                !world
                    .services.world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .is_bridge_repaired(span.0),
                "the next full scan clears the previous repaired flag"
            );
        },
    );
}

#[test]
fn repaired_bridge_can_run_its_death_callbacks_again() {
    isolated("repaired_bridge_can_run_its_death_callbacks_again", || {
        let mut world = GameLogic::new();
        let (span, first, second, _) = bridge(&mut world, Vec3::new(50.0, 5.0, 50.0));
        hit(&mut world, span, 200.0, DamageType::Unresistable);
        for id in [span, first, second] {
            assert!(world.objects[&id].status.death.started);
        }
        for id in [span, second] {
            world.objects.get_mut(&id).unwrap().set_indestructible(true);
        }
        hit(&mut world, first, 25.0, DamageType::Healing);
        for id in [span, first, second] {
            assert!(!world.objects[&id].status.death.started);
            assert!(world.objects[&id].active_body_ledger.health.current > 0.0);
            assert!(!world.objects[&id].status.effectively_dead);
        }
        assert_eq!(world.objects[&span].condition.damage.last_damage_source, Some(first));
        assert_eq!(world.objects[&second].condition.damage.last_damage_source, Some(first));
        for id in [span, second] {
            world
                .objects
                .get_mut(&id)
                .unwrap()
                .set_indestructible(false);
        }
        world.timing.frame = 50;
        hit(&mut world, first, 100.0, DamageType::Unresistable);
        for id in [span, first, second] {
            assert!(world.objects[&id].status.death.started);
        }
        assert_eq!(world.economy.infrastructure.bridge_behavior.span(span).unwrap().death_frame, 50);
    });
}

#[test]
fn owned_water_damage_completes_linked_bridge_callbacks_before_returning() {
    isolated(
        "owned_water_damage_completes_linked_bridge_callbacks_before_returning",
        || {
            let mut world = GameLogic::new();
            let mut map = game_engine::map_data::MapData::new();
            map.width = 20;
            map.height = 20;
            map.heightmap = vec![0; 400];
            let mut water =
                game_engine::polygon_trigger::PolygonTrigger::new(7, "Lake".into(), Vec::new());
            water.set_water_area(true);
            for (x, y) in [(0, 0), (80, 0), (80, 80), (0, 80)] {
                water.add_point(glam::IVec3::new(x, y, 20));
            }
            map.polygon_triggers.push(water);
            world
                .services.world_services
                .terrain()
                .write()
                .unwrap()
                .map_state_mut().admit_geometry(map).unwrap();
            let (span, first, second, _) = bridge(&mut world, Vec3::new(50.0, 5.0, 50.0));
            assert_eq!(world.damage_owned_water_candidates(vec![span], 200.0).unwrap(), 1);
            for id in [span, first, second] {
                assert_eq!(world.objects[&id].active_body_ledger.health.current, 0.0);
                assert!(world.objects[&id].status.death.started);
            }
            assert!(
                world
                    .services.world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .is_bridge_broken(span.0)
            );
        },
    );
}

#[test]
fn span_and_tower_callbacks_use_their_distinct_cpp_source_kind_guards() {
    isolated(
        "span_and_tower_callbacks_use_their_distinct_cpp_source_kind_guards",
        || {
            let mut world = GameLogic::new();
            let (span, first, second, _) = bridge(&mut world, Vec3::new(50.0, 5.0, 50.0));
            let (other_span, _, _, _) = bridge(&mut world, Vec3::new(150.0, 5.0, 150.0));
            world
                .apply_owned_damage(
                    span,
                    20.0,
                    Some(other_span),
                    DamageType::Unresistable,
                    HostDeathType::Normal,
                    None,
                    &DamageHitContext::default(),
                )
                .unwrap();
            assert_eq!(
                world.objects[&first].active_body_ledger.health.current, 90.0,
                "a span suppresses tower sources, not another BRIDGE source"
            );
            assert_eq!(world.objects[&second].active_body_ledger.health.current, 90.0);
            world
                .apply_owned_damage(
                    first,
                    10.0,
                    Some(other_span),
                    DamageType::Unresistable,
                    HostDeathType::Normal,
                    None,
                    &DamageHitContext::default(),
                )
                .unwrap();
            assert_eq!(
                world.objects[&span].active_body_ledger.health.current, 180.0,
                "a tower suppresses both BRIDGE and BRIDGE_TOWER sources"
            );
            assert_eq!(world.objects[&second].active_body_ledger.health.current, 90.0);
        },
    );
}

#[test]
fn bridge_scan_identity_does_not_depend_on_a_unique_pathfinder_layer() {
    isolated(
        "bridge_scan_identity_does_not_depend_on_a_unique_pathfinder_layer",
        || {
            let mut world = GameLogic::new();
            let (first, _, _, _) = bridge(&mut world, Vec3::new(50.0, 5.0, 50.0));
            let (second, _, _, _) = bridge(&mut world, Vec3::new(150.0, 5.0, 150.0));
            world
                .services.world_services
                .terrain()
                .write()
                .unwrap()
                .for_each_bridge_mut(|record| {
                    record.set_layer(generals_sim::pathfinding::PathfindLayerEnum::Ground)
                });
            hit(&mut world, first, 200.0, DamageType::Unresistable);
            let terrain = world.services.world_services.terrain().read().unwrap();
            let mut states = Vec::new();
            terrain.for_each_bridge(|record| {
                states.push((
                    record.get_bridge_info().bridge_object_id,
                    record.get_bridge_info().cur_damage_state,
                ))
            });
            assert_eq!(
                states,
                [
                    (second.0, BodyDamageType::Pristine),
                    (first.0, BodyDamageType::Rubble)
                ],
                "layer fallback cannot make distinct terrain records share a body"
            );
            assert!(terrain.is_bridge_broken(first.0));
            assert!(!terrain.is_bridge_broken(second.0));
        },
    );
}

fn payload_radius_bridge_case(amount: f32) {
    let position = Vec3::new(50.0, 5.0, 50.0);
    let mut world = GameLogic::new();
    let own = bridge(&mut world, position);
    let mut foreign = GameLogic::new();
    let other = bridge(&mut foreign, position);
    assert_eq!(own, other);
    world.timing.frame = 10;
    let result = world.apply_fuel_air_radius_damage(
        ObjectId(u32::MAX),
        None,
        Team::USA,
        position,
        amount,
        1.0,
        DamageType::Unresistable,
    ).unwrap();
    // Only the span was directly admitted; repairable bridge husks are not
    // physically destroyed and linked recipients do not inflate strike stats.
    assert_eq!(result, (amount, 1, 0));
    assert_eq!(world.objects[&own.0].active_body_ledger.health.current, 200.0 - amount);
    for id in [own.1, own.2] {
        assert_eq!(
            world.objects[&id].active_body_ledger.health.current,
            100.0 - amount * 0.5,
            "linked towers outside the radius finish before the payload returns"
        );
    }
    if amount == 200.0 {
        for id in [own.0, own.1, own.2] {
            assert!(world.objects[&id].status.death.started);
            assert!(world.objects[&id].status.death.keep_as_rubble);
        }
        let terrain = world.services.world_services.terrain().read().unwrap();
        assert!(terrain.bridge_damage_states_changed());
        assert!(terrain.is_bridge_broken(own.0.0));
    }

    let _ = foreign.sync_host_bridge_rubble_and_scaffolds();
    for id in [other.0, other.1, other.2] {
        assert_eq!(
            foreign.objects[&id].active_body_ledger.health.current,
            foreign.objects[&id].active_body_ledger.health.maximum
        );
    }
    foreign.reset();
    assert_eq!(world.objects[&own.0].active_body_ledger.health.current, 200.0 - amount);
}

#[test]
fn payload_radius_finishes_linked_damage_before_returning() {
    isolated(
        "payload_radius_finishes_linked_damage_before_returning",
        || payload_radius_bridge_case(20.0),
    );
}

#[test]
fn payload_radius_finishes_linked_deaths_without_counting_repairable_husks() {
    isolated(
        "payload_radius_finishes_linked_deaths_without_counting_repairable_husks",
        || payload_radius_bridge_case(200.0),
    );
}

#[test]
fn fuel_air_final_phase_finishes_linked_bridge_callbacks_before_returning() {
    isolated(
        "fuel_air_final_phase_finishes_linked_bridge_callbacks_before_returning",
        || {
            use crate::game_logic::host_fuel_air_gas_slow_death::{
                FuelAirGasPhase, HostFuelAirGasSlowDeathData,
            };
            let position = Vec3::new(50.0, 5.0, 50.0);
            let mut world = GameLogic::new();
            let (span, first, second, _) = bridge(&mut world, position);
            // Final SupW radius is70. Both towers are callback recipients only.
            world.set_fixture_object_position(first, position - Vec3::X * 200.0);
            world.set_fixture_object_position(second, position + Vec3::X * 200.0);
            let mut template = ThingTemplate::new("SupW_AuroraFuelAirGas");
            template.set_health(1.0);
            world.definitions.templates.insert(template.name.clone(), template);
            let gas = world
                .create_object("SupW_AuroraFuelAirGas", Team::USA, position)
                .unwrap();
            let mut data = HostFuelAirGasSlowDeathData::start(0, true);
            data.phase = FuelAirGasPhase::MidpointDone;
            data.initial_fx_queued = true;
            world.objects.get_mut(&gas).unwrap().life.demise.fuel_air_gas_slow_death = Some(data);
            world.timing.frame = 30;
            let admitted_die = world.objects[&gas].status.death.started;
            world.update_fuel_air_gas_slow_death().unwrap();
            assert_eq!(
                world.objects[&gas].status.death.started, admitted_die,
                "FINAL destruction must not admit Object::onDie again"
            );
            assert_eq!(world.weapons.warheads.fuel_air_gas_reg.final_detonations, 1);
            for id in [span, first, second] {
                assert_eq!(world.objects[&id].active_body_ledger.health.current, 0.0);
                assert!(world.objects[&id].status.death.started);
            }
            assert!(
                world
                    .services.world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .is_bridge_broken(span.0)
            );
            assert!(world.objects[&gas].status.destroyed);
            assert_eq!(
                world
                    .objects_to_destroy
                    .iter()
                    .filter(|event| event.id == gas)
                    .count(),
                1
            );
        },
    );
}

// Append to existing world_objects/bridge_body_callback_tests.rs.
// Reuses actual bridge()/hit()/isolated() owner fixtures; no existing-test edits.
#[test]
fn detached_tower_damage_cannot_be_consumed_by_same_id_peer_bridge() {
    isolated(
        "detached_tower_damage_cannot_be_consumed_by_same_id_peer_bridge",
        || {
            let mut owner = GameLogic::new();
            let a = bridge(&mut owner, Vec3::new(50.0, 5.0, 50.0));
            let mut peer = GameLogic::new();
            let b = bridge(&mut peer, Vec3::new(50.0, 5.0, 50.0));
            assert_eq!(a, b);
            let mut detached = owner.objects[&a.1].clone();
            let mut local_health = crate::game_logic::HostHealthEvents::default();
            detached.take_damage_from_immediate_typed(
                25.0,
                None,
                DamageType::Unresistable,
                0,
                &mut local_health,
            );
            assert_eq!(detached.active_body_ledger.health.current, 75.0);
            assert!(!local_health.snapshot_damage().is_empty());
            // This real production residual used to drain every thread's detached
            // bridge observation and incorrectly apply it to this same-ID peer.
            let _ = peer.sync_host_bridge_rubble_and_scaffolds();
            for (world, ids) in [(&owner, a), (&peer, b)] {
                assert_eq!(world.objects[&ids.0].active_body_ledger.health.current, 200.0);
                assert_eq!(world.objects[&ids.1].active_body_ledger.health.current, 100.0);
                assert_eq!(world.objects[&ids.2].active_body_ledger.health.current, 100.0);
            }
            peer.reset();
            let _ = owner.sync_host_bridge_rubble_and_scaffolds();
            assert_eq!(owner.objects[&a.0].active_body_ledger.health.current, 200.0);
            assert_eq!(owner.objects[&a.2].active_body_ledger.health.current, 100.0);
        },
    );
}
#[test]
fn detached_span_death_cannot_break_peer_or_restored_receiving_bridge() {
    isolated(
        "detached_span_death_cannot_break_peer_or_restored_receiving_bridge",
        || {
            let mut owner = GameLogic::new();
            let a = bridge(&mut owner, Vec3::new(50.0, 5.0, 50.0));
            let builder = crate::save_load::snapshot::SnapshotBuilder::new();
            let saved = builder.create_world_snapshot(&owner).unwrap();
            let bytes = generals_save::codec::encode(&saved).unwrap();
            let decoded =
                crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
            let mut receiving = GameLogic::new();
            receiving.definitions.templates = owner.definitions.templates.clone();
            builder
                .restore_from_snapshot(&decoded, &mut receiving)
                .unwrap();
            let mut detached = owner.objects[&a.0].clone();
            let mut local_health = crate::game_logic::HostHealthEvents::default();
            assert!(!detached.take_damage_from_immediate_typed(
                1000.0,
                None,
                DamageType::Unresistable,
                0,
                &mut local_health
            ));
            let _ = receiving.sync_host_bridge_rubble_and_scaffolds();
            assert_eq!(receiving.objects[&a.0].active_body_ledger.health.current, 200.0);
            for tower in [a.1, a.2] {
                assert_eq!(receiving.objects[&tower].active_body_ledger.health.current, 100.0);
                assert!(!receiving.objects[&tower].status.death.started);
            }
            assert!(
                !receiving
                    .services.world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .is_bridge_broken(a.0.0)
            );
            let _ = owner.sync_host_bridge_rubble_and_scaffolds();
            assert_eq!(owner.objects[&a.0].active_body_ledger.health.current, 200.0);
        },
    );
}
#[test]
fn receiving_bridge_damage_fx_observes_slot_order_and_restore_healing_is_immediate() {
    isolated(
        "receiving_bridge_damage_fx_observes_slot_order_and_restore_healing_is_immediate",
        || {
            let mut owner = GameLogic::new();
            let (span, first, second, _) = bridge(&mut owner, Vec3::new(50.0, 5.0, 50.0));
            let mut observed = false;
            owner
                .apply_owned_damage_with_killer_team_and_after_fx(
                    first,
                    40.0,
                    None,
                    DamageType::Unresistable,
                    HostDeathType::Normal,
                    None,
                    &DamageHitContext::default(),
                    None,
                    |world, victim| {
                        observed = true;
                        assert_eq!(victim, first);
                        let targets = world
                            .feedback.health_events
                            .snapshot_damage()
                            .iter()
                            .map(|event| event.target)
                            .collect::<Vec<_>>();
                        assert_eq!(targets, [first, second, span]);
                        assert_eq!(world.objects[&first].active_body_ledger.health.current, 60.0);
                        assert_eq!(world.objects[&second].active_body_ledger.health.current, 60.0);
                        assert_eq!(world.objects[&span].active_body_ledger.health.current, 120.0);
                    },
                )
                .unwrap();
            assert!(observed);
            owner.apply_owned_healing(first, 10.0, None).unwrap();
            assert_eq!(owner.objects[&second].active_body_ledger.health.current, 70.0);
            assert_eq!(owner.objects[&span].active_body_ledger.health.current, 140.0);
            let builder = crate::save_load::snapshot::SnapshotBuilder::new();
            let saved = builder.create_world_snapshot(&owner).unwrap();
            let bytes = generals_save::codec::encode(&saved).unwrap();
            let decoded =
                crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
            let mut receiving = GameLogic::new();
            receiving.definitions.templates = owner.definitions.templates.clone();
            builder
                .restore_from_snapshot(&decoded, &mut receiving)
                .unwrap();
            assert_eq!(
                receiving.economy.infrastructure.bridge_behavior.span_id_for(first),
                Some(span),
                "restore retains actual linked bridge topology"
            );
            receiving.apply_owned_healing(first, 10.0, None).unwrap();
            // No sync/drain/tick may be required to expose original immediate repair.
            assert_eq!(receiving.objects[&first].active_body_ledger.health.current, 80.0);
            assert_eq!(receiving.objects[&second].active_body_ledger.health.current, 80.0);
            assert_eq!(receiving.objects[&span].active_body_ledger.health.current, 160.0);
            assert_eq!(owner.objects[&span].active_body_ledger.health.current, 140.0);
        },
    );
}

// Append to bridge_body_callback_tests.rs. Reuses bridge(), hit(), isolated().
// Callback-phase fixtures exercise the same synchronous visitor as production;
// authored module-order admission remains a separate acceptance obligation.
fn bridge_callback(
    victim: ObjectId,
    kind: DamageType,
) -> crate::game_logic::object::BridgeBodyCallbacks {
    crate::game_logic::object::BridgeBodyCallbacks {
        victim,
        source: None,
        input_amount: 40.0,
        old_state: generals_sim::object::BodyDamageType::Pristine,
        health_changed: true,
        damage_type: kind,
        death_type: HostDeathType::Normal,
    }
}
fn live_mirror_delivery_case(kind: DamageType) {
    let mut owner = GameLogic::new();
    let (span, origin, first, _) = bridge(&mut owner, Vec3::new(50.0, 5.0, 50.0));
    let (other_span, _, _, _) = bridge(&mut owner, Vec3::new(150.0, 5.0, 150.0));
    let old = owner
        .create_object("OwnerTower", Team::USA, Vec3::ZERO)
        .unwrap();
    let replacement = owner
        .create_object("OwnerTower", Team::USA, Vec3::ZERO)
        .unwrap();
    owner
        .economy.infrastructure.bridge_behavior
        .bind_towers(span, [origin, first, old, ObjectId(0)]);
    // This is the actual module callback entry, after an earlier bounded body
    // callback changed maximum. Fraction must use 200 now, not admission's100.
    let callbacks = bridge_callback(origin, kind);
    owner.objects.get_mut(&origin).unwrap().active_body_ledger.health.maximum = 200.0;
    for id in [first, old, replacement, span] {
        let body = owner.objects.get_mut(&id).unwrap();
        body.active_body_ledger.health.current = if kind == DamageType::Healing {
            body.active_body_ledger.health.maximum * 0.5
        } else {
            body.active_body_ledger.health.maximum
        };
    }
    let mut delivered = Vec::new();
    owner.visit_owned_bridge_mirror_recipients(callbacks, |world, target, amount| {
        delivered.push((target, amount));
        if kind == DamageType::Healing {
            world
                .apply_owned_healing(target, amount, Some(origin))
                .unwrap();
        } else {
            world
                .apply_owned_damage(
                    target,
                    amount,
                    Some(origin),
                    kind,
                    HostDeathType::Normal,
                    None,
                    &DamageHitContext::default(),
                )
                .unwrap();
        }
        if target == first {
            world.objects.get_mut(&origin).unwrap().active_body_ledger.health.maximum = 400.0;
            // Change a later real routing slot and its current maximum only
            // after the preceding real damage/heal delivery has completed.
            world.objects.get_mut(&replacement).unwrap().active_body_ledger.health.maximum = 150.0;
            world.objects.get_mut(&replacement).unwrap().active_body_ledger.health.current =
                if kind == DamageType::Healing {
                    75.0
                } else {
                    150.0
                };
            world
                .economy.infrastructure.bridge_behavior
                .bind_towers(span, [origin, first, replacement, ObjectId(0)]);
            world
                .economy.infrastructure.bridge_behavior
                .bind_towers(other_span, [origin, ObjectId(0), ObjectId(0), ObjectId(0)]);
        }
        Ok(())
    }).unwrap();
    assert_eq!(
        delivered,
        [(first, 20.0), (replacement, 30.0), (span, 40.0)],
        "entry fraction is fixed, later slots/maxima live, original span retained"
    );
    assert_eq!(owner.economy.infrastructure.bridge_behavior.span_id_for(origin), Some(other_span));
    if kind == DamageType::Healing {
        assert_eq!(owner.objects[&first].active_body_ledger.health.current, 70.0);
        assert_eq!(owner.objects[&replacement].active_body_ledger.health.current, 105.0);
        assert_eq!(owner.objects[&span].active_body_ledger.health.current, 140.0);
        assert_eq!(owner.objects[&old].active_body_ledger.health.current, 50.0);
    } else {
        assert_eq!(owner.objects[&first].active_body_ledger.health.current, 80.0);
        assert_eq!(owner.objects[&replacement].active_body_ledger.health.current, 120.0);
        assert_eq!(owner.objects[&span].active_body_ledger.health.current, 160.0);
        assert_eq!(owner.objects[&old].active_body_ledger.health.current, 100.0);
    }
    assert_eq!(owner.objects[&other_span].active_body_ledger.health.current, 200.0);
}
#[test]
fn bridge_damage_callback_reads_live_slots_maxima_and_captured_span() {
    isolated(
        "bridge_damage_callback_reads_live_slots_maxima_and_captured_span",
        || live_mirror_delivery_case(DamageType::Unresistable),
    );
}
#[test]
fn bridge_healing_callback_reads_live_slots_maxima_and_captured_span() {
    isolated(
        "bridge_healing_callback_reads_live_slots_maxima_and_captured_span",
        || live_mirror_delivery_case(DamageType::Healing),
    );
}
#[test]
fn bridge_death_callback_reads_later_slot_after_real_preceding_kill() {
    isolated(
        "bridge_death_callback_reads_later_slot_after_real_preceding_kill",
        || {
            let mut owner = GameLogic::new();
            let (span, first, old, _) = bridge(&mut owner, Vec3::new(50.0, 5.0, 50.0));
            let replacement = owner
                .create_object("OwnerTower", Team::USA, Vec3::ZERO)
                .unwrap();
            // Actual span onDie phase already owns its admission latch. This stops
            // a killed tower's recursive span request from reentering this phase.
            owner.objects.get_mut(&span).unwrap().status.death.started = true;
            owner.objects.get_mut(&span).unwrap().active_body_ledger.health.current = 0.0;
            let mut delivered = Vec::new();
            owner.visit_owned_bridge_death_recipients(span, |world, target| {
                delivered.push(target);
                world.apply_owned_kill_with_effects(
                    target,
                    DamageType::Unresistable,
                    HostDeathType::Normal,
                    &mut crate::game_logic::ScriptPresentationEffects::default(),
                )?;
                if target == first {
                    world
                        .economy.infrastructure.bridge_behavior
                        .bind_towers(span, [first, replacement, ObjectId(0), ObjectId(0)]);
                }
                Ok(())
            }).unwrap();
            assert_eq!(delivered, [first, replacement]);
            assert!(owner.objects[&first].status.death.started);
            assert!(owner.objects[&replacement].status.death.started);
            // The first real kill also runs onDamage, which may already kill
            // the old tower through the bridge. The outer onDie traversal must
            // nevertheless resolve the replacement slot before its next kill.
            assert!(owner.objects[&old].status.death.started);
        },
    );
}
#[test]
fn actual_residual_damage_finishes_linked_bridge_callbacks_before_return() {
    isolated(
        "actual_residual_damage_finishes_linked_bridge_callbacks_before_return",
        || {
            let mut owner = GameLogic::new();
            let a = bridge(&mut owner, Vec3::new(50.0, 5.0, 50.0));
            let mut peer = GameLogic::new();
            let b = bridge(&mut peer, Vec3::new(50.0, 5.0, 50.0));
            assert_eq!(a, b);
            let mut effects = crate::game_logic::ScriptPresentationEffects::default();
            assert!(!owner.apply_settled_damage_owned_with_effects(
                a.1,
                25.0,
                None,
                DamageType::Unresistable,
                HostDeathType::Normal,
                None,
                &mut effects
            ).expect("residual damage completes"));
            assert_eq!(owner.objects[&a.1].active_body_ledger.health.current, 75.0);
            assert_eq!(owner.objects[&a.2].active_body_ledger.health.current, 75.0);
            assert_eq!(owner.objects[&a.0].active_body_ledger.health.current, 150.0);
            assert_eq!(peer.objects[&b.0].active_body_ledger.health.current, 200.0);
            assert_eq!(owner.economy.infrastructure.bridge_behavior.mirrors, 1);
            assert_eq!(peer.economy.infrastructure.bridge_behavior.mirrors, 0);
            assert!(!owner.apply_settled_damage_owned_with_effects(
                a.0,
                1000.0,
                None,
                DamageType::Unresistable,
                HostDeathType::Normal,
                None,
                &mut effects
            ).expect("residual damage completes"));
            for id in [a.0, a.1, a.2] {
                assert!(owner.objects[&id].status.death.started);
            }
            assert!(owner.economy.infrastructure.bridge_behavior.death_links > 0);
            assert_eq!(peer.economy.infrastructure.bridge_behavior.death_links, 0);
            assert!(!owner.apply_settled_damage_owned_with_effects(
                ObjectId(u32::MAX),
                1.0,
                None,
                DamageType::Unresistable,
                HostDeathType::Normal,
                None,
                &mut effects
            ).expect("residual damage completes"));
            let _ = peer.sync_host_bridge_rubble_and_scaffolds();
            for id in [b.0, b.1, b.2] {
                assert!(!peer.objects[&id].status.death.started);
            }
            assert_eq!(peer.objects[&b.0].active_body_ledger.health.current, 200.0);
        },
    );
}

#[test]
fn repaired_bridge_begins_new_owned_score_episode_and_preserves_saved_future() {
    isolated(
        "repaired_bridge_begins_new_owned_score_episode_and_preserves_saved_future",
        || {
            let mut world = GameLogic::new();
            // Object::scoreTheKill counts only a playable victim controller
            // and an ENEMIES killer (Object.cpp scoreTheKill).
            world.add_player(crate::game_logic::Player::new(1, Team::USA, "BridgeOwner", true));
            world.add_player(crate::game_logic::Player::new(2, Team::China, "BridgeScorer", false));
            for (from, to) in [(2, 1), (1, 2)] {
                world
                    .get_player_mut(from)
                    .unwrap()
                    .set_map_relationship(to, game_engine::common::game_common::Relationship::Enemies);
            }
            let (span, _, _, _) = bridge(&mut world, Vec3::new(50., 5., 50.));
            world
                .definitions.templates
                .get_mut("OwnerSpan")
                .unwrap()
                .veterancy.experience_values = [25.; 4];
            world
                .objects
                .get_mut(&span)
                .unwrap()
                .template_mut()
                .veterancy.experience_values = [25.; 4];
            let mut attacker = ThingTemplate::new("BridgeScoreSource");
            attacker.set_health(100.).add_kind_of(KindOf::Vehicle);
            attacker.veterancy.is_trainable = true;
            world.definitions.templates.insert(attacker.name.clone(), attacker);
            let source = world
                .create_object("BridgeScoreSource", Team::China, Vec3::ZERO)
                .unwrap();
            for expected in [25., 50.] {
                world
                    .apply_owned_damage(
                        span,
                        1000.,
                        Some(source),
                        DamageType::Unresistable,
                        HostDeathType::Normal,
                        None,
                        &DamageHitContext::default(),
                    )
                    .unwrap();
                assert_eq!(
                    world.objects[&span].life.demise.kill_score_phase,
                    crate::game_logic::kill_credit::KillScorePhase::Complete
                );
                assert!(world.objects[&span].active_body_ledger.kill_experience_awarded);
                assert_eq!(world.objects[&source].veterancy.experience.current, expected);
                let _ = world.mark_object_for_destruction(span, Some(Team::China));
                assert_eq!(world.objects[&source].veterancy.experience.current, expected);
                if expected == 25. {
                    world.apply_owned_healing(span, 200., None).unwrap();
                    assert_eq!(world.objects[&span].active_body_ledger.health.current, 200.);
                    assert_eq!(
                        world.objects[&span].life.demise.kill_score_phase,
                        crate::game_logic::kill_credit::KillScorePhase::Ready
                    );
                    assert!(!world.objects[&span].active_body_ledger.kill_experience_awarded);
                    let builder = crate::save_load::SnapshotBuilder::new();
                    let snapshot = builder.create_world_snapshot(&world).unwrap();
                    let bytes = generals_save::codec::encode(&snapshot).unwrap();
                    let decoded =
                        crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
                    let mut restored = GameLogic::new();
                    // GameState load restores into the same map's Sides: the
                    // player team prototypes exist before the saved roster.
                    restored.add_player(crate::game_logic::Player::new(1, Team::USA, "BridgeOwner", true));
                    restored.add_player(crate::game_logic::Player::new(2, Team::China, "BridgeScorer", false));
                    restored.definitions.templates = world.definitions.templates.clone();
                    builder
                        .restore_from_snapshot(&decoded, &mut restored)
                        .unwrap();
                    assert_eq!(
                        restored.objects[&span].life.demise.kill_score_phase,
                        crate::game_logic::kill_credit::KillScorePhase::Ready
                    );
                    assert!(!restored.objects[&span].active_body_ledger.kill_experience_awarded);
                    restored
                        .apply_owned_damage(
                            span,
                            1000.,
                            Some(source),
                            DamageType::Unresistable,
                            HostDeathType::Normal,
                            None,
                            &DamageHitContext::default(),
                        )
                        .unwrap();
                    assert_eq!(restored.objects[&source].veterancy.experience.current, 50.);
                }
            }
        },
    );
}

#[test]
fn bridge_splat_rechecks_later_live_pose_layer_and_shape_and_skips_prepend_birth() {
    isolated(
        "bridge_splat_rechecks_later_live_pose_layer_and_shape_and_skips_prepend_birth",
        || {
            let mut world = GameLogic::new();
            let (span, _, _, layer) = bridge(&mut world, Vec3::new(50., 5., 50.));
            let mut unit = ThingTemplate::new("LiveSplatRecipient");
            unit.add_kind_of(KindOf::Vehicle).set_health(100.);
            world.definitions.templates.insert("LiveSplatRecipient".into(), unit);
            let entering = world
                .create_object("LiveSplatRecipient", Team::USA, Vec3::new(90., 5., 50.))
                .unwrap();
            let leaving = world
                .create_object("LiveSplatRecipient", Team::USA, Vec3::new(50., 5., 50.))
                .unwrap();
            let recycled = world
                .create_object("LiveSplatRecipient", Team::USA, Vec3::new(50., 5., 50.))
                .unwrap();
            let first = world
                .create_object("LiveSplatRecipient", Team::USA, Vec3::new(50., 5., 50.))
                .unwrap();
            for id in [entering, leaving, recycled, first] {
                world.objects.get_mut(&id).unwrap().motion.pathfind_layer = layer;
            }
            let mut visits = Vec::new();
            let mut born = None;
            world.visit_owned_bridge_splat_recipients(
                span.0,
                generals_sim::pathfinding::PathfindLayerEnum::from_u32(layer as u32),
                |owner, id| {
                    visits.push(id);
                    hit(owner, id, 1., DamageType::Falling);
                    if id == first {
                        owner.objects.get_mut(&leaving).unwrap().motion.pathfind_layer = 0;
                        // Same ID, pose and drawable, but the roster slot now
                        // belongs to a new actor. It did not witness this collapse.
                        let replacement = owner.objects[&recycled].clone();
                        assert!(owner.objects.insert(recycled, replacement).is_some());
                        let mut shape = *owner.objects[&entering].geometry_info();
                        shape.minor_radius = 30.;
                        owner.set_fixture_object_geometry(entering, shape.to_host_geometry());
                        let birth = owner
                            .create_object("LiveSplatRecipient", Team::USA, Vec3::new(50., 5., 50.))
                            .unwrap();
                        owner.objects.get_mut(&birth).unwrap().motion.pathfind_layer = layer;
                        born = Some(birth);
                    }
                    Ok(())
                },
            ).unwrap();
            assert_eq!(
                visits,
                [first, entering],
                "later qualification must read live shape/layer, never a frozen accepted set"
            );
            assert_eq!(world.objects[&recycled].active_body_ledger.health.current, 100.);
            assert_eq!(world.objects[&leaving].active_body_ledger.health.current, 100.);
            assert_eq!(world.objects[&entering].active_body_ledger.health.current, 99.);
            assert_eq!(world.objects[&born.unwrap()].active_body_ledger.health.current, 100.);
        },
    );
}

#[test]
fn bridge_on_die_moves_physics_survivor_and_kills_without_physics_in_original_order() {
    isolated(
        "bridge_on_die_moves_physics_survivor_and_kills_without_physics_in_original_order",
        || {
            let mut world = GameLogic::new();
            world.admit_receiving_module_content(crate::assets::ReceivingObjectContent::from_sources([(
            "bridge-survivors.ini".into(),
            "Object OwnerSpan\nKindOf = BRIDGE STRUCTURE\nBody = ActiveBody B\nMaxHealth = 200\nInitialHealth = 200\nEnd\nEnd\nObject OwnerTower\nKindOf = BRIDGE_TOWER STRUCTURE\nBody = ActiveBody B\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\nObject BridgeFallPhysics\nKindOf = VEHICLE\nBody = ActiveBody B\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = PhysicsBehavior P\nMass = 1\nEnd\nEnd\nObject BridgeFallNoPhysics\nKindOf = VEHICLE\nBody = ActiveBody B\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n".into(),
        )]).unwrap()).unwrap();
            let (span, _, _, layer) = bridge(&mut world, Vec3::new(50., 5., 50.));
            let physics = world
                .create_object("BridgeFallPhysics", Team::USA, Vec3::new(52., 5., 49.))
                .unwrap();
            let no_physics = world
                .create_object("BridgeFallNoPhysics", Team::USA, Vec3::new(48., 5., 51.))
                .unwrap();
            for id in [physics, no_physics] {
                let object = world.objects.get_mut(&id).unwrap();
                object.motion.pathfind_layer = layer;
                object.motion.surface.ground_height = 5.;
            }
            world
                .objects
                .get_mut(&physics)
                .unwrap()
                .set_indestructible(true);
            // Complete the actual current Main partition phase before querying.
            world.tick_physics_collisions_all();
            for id in [physics, no_physics] {
                let (object, partition) = world.host_object_and_partition_mut(id).unwrap();
                let position = object.get_position();
                object.set_position_with_partition_owner(
                    Vec3::new(position.x, 5., position.z),
                    0,
                    &mut Default::default(),
                    partition,
                );
                object.motion.surface.ground_height = 5.;
            }
            world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
            let mut recipients = Vec::new();
            world.visit_owned_bridge_on_die_recipients(span, |_, id, physics| {
                recipients.push((id, physics));
                Ok(())
            }).unwrap();
            let observe = |id| {
                let object = world.host_object(id).unwrap();
                (
                    id,
                    object.get_position(),
                    object.motion.surface.ground_height,
                    object.motion.pathfind_layer,
                    object.is_above_terrain(),
                )
            };
            assert!(
                recipients.contains(&(physics, true)) && recipients.contains(&(no_physics, false)),
                "actual onDie fixture recipients={recipients:?}, span={:?}, physics={:?}, no_physics={:?}",
                observe(span),
                observe(physics),
                observe(no_physics)
            );
            world.economy.infrastructure.bridge_behavior.bind_towers(span, [ObjectId(0); 4]);
            // Execute the same actual span onDie continuation used by authored and
            // fallback paths, retaining its installed admission latch during towers.
            world.objects.get_mut(&span).unwrap().status.death.started = true;
            world.apply_owned_bridge_death_links(span).unwrap();
            assert_eq!(
                world.objects[&physics].motion.pathfind_layer,
                generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
            );
            assert!(world.objects[&physics].motion.physics_motion.allow_to_fall);
            assert_eq!(world.objects[&physics].active_body_ledger.health.current, 100.);
            assert_eq!(
                world.objects[&no_physics].motion.pathfind_layer,
                generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
            );
            assert!(world.objects[&no_physics].status.death.started);
            assert_eq!(world.objects[&no_physics].condition.damage.last_damage_source, None);
        },
    );
}

#[test]
fn bridge_on_die_rechecks_later_live_filter_but_does_not_admit_new_range_members() {
    isolated(
        "bridge_on_die_rechecks_later_live_filter_but_does_not_admit_new_range_members",
        || {
            let mut world = GameLogic::new();
            let (span, _, _, layer) = bridge(&mut world, Vec3::new(50., 5., 50.));
            let mut unit = ThingTemplate::new("BridgeIteratorUnit");
            unit.add_kind_of(KindOf::Vehicle).set_health(100.);
            world.definitions.templates.insert("BridgeIteratorUnit".into(), unit);
            let first = world
                .create_object("BridgeIteratorUnit", Team::USA, Vec3::new(48., 5., 49.))
                .unwrap();
            let later = world
                .create_object("BridgeIteratorUnit", Team::USA, Vec3::new(52., 5., 49.))
                .unwrap();
            for id in [first, later] {
                let object = world.objects.get_mut(&id).unwrap();
                object.motion.pathfind_layer = layer;
                object.motion.surface.ground_height = 5.;
            }
            world.tick_physics_collisions_all();
            for id in [first, later] {
                let (object, partition) = world.host_object_and_partition_mut(id).unwrap();
                let position = object.get_position();
                object.set_position_with_partition_owner(
                    Vec3::new(position.x, 5., position.z),
                    0,
                    &mut Default::default(),
                    partition,
                );
                object.motion.surface.ground_height = 5.;
            }
            // Deliberately derive first from the actual owned iterator, not ID sort.
            let mut visits = Vec::new();
            world.visit_owned_bridge_on_die_recipients(span, |owner, id, _| {
                visits.push(id);
                let other = if id == first { later } else { first };
                owner.objects.get_mut(&other).unwrap().motion.pathfind_layer = 0;
                Ok(())
            }).unwrap();
            assert_eq!(
                visits.len(),
                1,
                "second live layer filter runs after first callback"
            );
        },
    );
}

#[test]
fn bridge_splat_failure_stops_delivery_and_publishes_terrain_change() {
    isolated(
        "bridge_splat_failure_stops_delivery_and_publishes_terrain_change",
        || {
            let mut world = GameLogic::new();
            let position = Vec3::new(50., 5., 50.);
            let (span, _, _, layer) = bridge(&mut world, position);
            let mut unit = ThingTemplate::new("SplatRecipient");
            unit.add_kind_of(KindOf::Vehicle).set_health(100.);
            world
                .definitions
                .templates
                .insert("SplatRecipient".into(), unit);
            let later = world
                .create_object("SplatRecipient", Team::USA, position)
                .unwrap();
            let first = world
                .create_object("SplatRecipient", Team::USA, position)
                .unwrap();
            for id in [first, later] {
                world.objects.get_mut(&id).unwrap().motion.pathfind_layer = layer;
            }
            world
                .objects
                .get_mut(&span)
                .unwrap()
                .active_body_ledger
                .body_damage_state = BodyDamageType::Rubble;
            let mut visits = Vec::new();
            let failure = world
                .update_owned_bridge_damage_states(|_, id| {
                    visits.push(id);
                    Err(generals_sim::GameLogicError::Configuration(
                        "splat failed".into(),
                    ))
                })
                .unwrap_err();
            assert!(
                matches!(failure, generals_sim::GameLogicError::Configuration(message) if message == "splat failed")
            );
            assert_eq!(visits, [first]);
            let terrain = world.services.world_services.terrain().read().unwrap();
            assert!(terrain.bridge_damage_states_changed());
            assert!(terrain.is_bridge_broken(span.0));
        },
    );
}

#[test]
fn span_protection_reaches_only_its_own_towers_and_never_mirrors_back() {
    let mut world = GameLogic::new();
    let mut peer = GameLogic::new();
    let (span, first, second, _) = bridge(&mut world, Vec3::splat(50.0));
    assert_eq!(bridge(&mut peer, Vec3::splat(50.0)).0, span);
    world.set_object_indestructible(span, true);
    for id in [span, first, second] {
        assert!(world.objects[&id].is_indestructible());
        assert!(!peer.objects[&id].is_indestructible());
    }
    world.set_object_indestructible(first, false);
    assert!(world.objects[&span].is_indestructible());
    assert!(world.objects[&second].is_indestructible());
    world.set_object_indestructible(span, false);
    for id in [span, first, second] {
        assert!(!world.objects[&id].is_indestructible());
    }
}
