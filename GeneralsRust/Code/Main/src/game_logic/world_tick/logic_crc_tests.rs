//! Coverage and parity tests for `GameLogic::logic_crc` (`WordCrc`).

use super::super::*;
use glam::Vec3;

fn make_crc_world() -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    world.set_logic_random_seed(0x5EED_1234);
    world.add_player(Player::new(0, Team::USA, "Human", true));
    let mut template = ThingTemplate::new("CrcTank");
    template.set_health(100.0);
    template.add_kind_of(KindOf::Vehicle);
    world.definitions.templates.insert(template.name.clone(), template);
    let id = world
        .create_object_for_player("CrcTank", 0, Vec3::new(10.0, 0.0, 20.0))
        .unwrap();
    (world, id)
}

#[test]
fn identical_worlds_match_and_frame_counter_is_not_hashed() {
    let (mut a, _) = make_crc_world();
    let (mut b, _) = make_crc_world();
    assert_eq!(a.logic_crc(), b.logic_crc());

    // C++ GameLogic::getCRC never hashes m_frame.
    a.timing.frame = 0;
    b.timing.frame = 777;
    assert_eq!(a.logic_crc(), b.logic_crc());
}

#[test]
fn logic_crc_visits_sparse_player_slots_in_id_order() {
    let (mut world, _) = make_crc_world();
    world.add_player(Player::new(7, Team::China, "Seven", false));
    world.add_player(Player::new(2, Team::GLA, "Two", false));
    let initial = world.logic_crc();
    let mut players = std::mem::take(&mut world.roster.players);
    for id in [2, 0, 7] {
        world
            .roster
            .players
            .insert(id, players.remove(&id).unwrap());
    }
    assert_eq!(world.logic_crc(), initial);
    world.get_player_mut(7).unwrap().resources.supplies ^= 1;
    assert_ne!(world.logic_crc(), initial);
}

#[test]
fn logic_crc_detects_object_list_order_changes() {
    let (mut world, first) = make_crc_world();
    let second = world
        .create_object_for_player("CrcTank", 0, Vec3::new(20.0, 0.0, 10.0))
        .unwrap();
    let live_crc = world.logic_crc();
    let continuation = world.continuation_crc();

    // Re-admit the same actor at the head, leaving the world, partition,
    // RNG and both objects' fields unchanged (GameLogic.cpp:3867).
    assert_eq!(world.objects.ordered_ids(), &[second, first]);
    let actor = world.objects.remove(&first).unwrap();
    world.objects.admit(first, actor);
    assert_eq!(world.objects.ordered_ids(), &[first, second]);
    assert_ne!(world.logic_crc(), live_crc);
    assert_eq!(world.continuation_crc(), continuation);

    world
        .get_object_mut(first)
        .unwrap()
        .active_body_ledger
        .health
        .current -= 1.0;
    assert_ne!(world.continuation_crc(), continuation);
}

#[test]
fn logic_crc_detects_cpp_object_core_and_main_simulation_mutations() {
    // 1. Transform rotation (not just position)
    let (base, id) = make_crc_world();
    let base_crc = base.logic_crc();

    {
        let (mut w, id) = make_crc_world();
        w.objects
            .get_mut(&id)
            .unwrap()
            .set_orientation_with_partition_owner(1.25, &mut w.partition_manager);
        assert_ne!(w.logic_crc(), base_crc, "orientation must affect transform CRC");
    }
    // 2. Private status flags
    {
        let (mut w, id) = make_crc_world();
        w.get_object_mut(id).unwrap().status.effectively_dead = true;
        assert_ne!(w.logic_crc(), base_crc, "effectively_dead must affect CRC");
    }
    {
        let (mut w, id) = make_crc_world();
        w.get_object_mut(id).unwrap().set_private_captured(true);
        assert_ne!(w.logic_crc(), base_crc, "private_captured must affect CRC");
    }
    {
        let (mut w, id) = make_crc_world();
        w.get_object_mut(id).unwrap().status.off_map = true;
        assert_ne!(w.logic_crc(), base_crc, "off_map must affect CRC");
    }
    // 3. Upgrades, experience, weapon bonus condition, damage scalar
    {
        let (mut w, id) = make_crc_world();
        w.get_object_mut(id)
            .unwrap()
            .armament.upgrades.completed_object_upgrades
            .insert("Upgrade_AmericaCompositeArmor".into());
        assert_ne!(w.logic_crc(), base_crc, "completed upgrades must affect CRC");
    }
    {
        let (mut w, id) = make_crc_world();
        w.get_object_mut(id).unwrap().veterancy.experience.current = 42.0;
        assert_ne!(w.logic_crc(), base_crc, "experience must affect CRC");
    }
    {
        let (mut w, id) = make_crc_world();
        w.get_object_mut(id).unwrap().armament.upgrades.weapon_bonus_veteran = true;
        assert_ne!(w.logic_crc(), base_crc, "weapon bonus condition must affect CRC");
    }
    {
        let (mut w, id) = make_crc_world();
        w.get_object_mut(id).unwrap().armament.upgrades.body_damage_scalar = 0.75;
        assert_ne!(w.logic_crc(), base_crc, "body_damage_scalar must affect CRC");
    }
    // 4. Weapon slot ammo/cooldown/barrel
    {
        let (mut w, id) = make_crc_world();
        let mut weapon = Weapon::default();
        weapon.ammo = Some(5);
        w.get_object_mut(id).unwrap().armament.weapon = Some(weapon);
        let with_weapon = w.logic_crc();
        assert_ne!(with_weapon, base_crc, "installed weapon must affect CRC");
        w.get_object_mut(id)
            .unwrap()
            .armament.weapon
            .as_mut()
            .unwrap()
            .ammo = Some(4);
        assert_ne!(w.logic_crc(), with_weapon, "weapon ammo change must affect CRC");
    }
    // 5. Status bits, movement target, containment
    {
        let (mut w, id) = make_crc_world();
        w.get_object_mut(id).unwrap().core.object_status_bits |= 1 << 7;
        assert_ne!(w.logic_crc(), base_crc, "object_status_bits must affect CRC");
    }
    {
        let (mut w, id) = make_crc_world();
        w.get_object_mut(id).unwrap().movement.target_position =
            Some(Vec3::new(90.0, 0.0, 45.0));
        assert_ne!(w.logic_crc(), base_crc, "movement target_position must affect CRC");
    }
    {
        let (mut w, id) = make_crc_world();
        w.get_object_mut(id).unwrap().transit.contained_by = Some(ObjectId(999));
        assert_ne!(w.logic_crc(), base_crc, "contained_by must affect CRC");
    }
    let _ = id;
}

#[test]
fn logic_crc_detects_rng_shroud_player_battle_plan_and_ai_group_mutations() {
    let (base, id) = make_crc_world();
    let base_crc = base.logic_crc();

    // 1. RNG stream step
    {
        let (w, _) = make_crc_world();
        let _ = w.timing.logic_random.next_u32();
        assert_ne!(w.logic_crc(), base_crc, "RNG draw must affect CRC");
    }
    // 2. Shroud grid cell state (this world's ShroudManager)
    {
        let (w, _) = make_crc_world();
        {
            let mut shroud = w.services.world_services.shroud().lock().unwrap();
            shroud.init_shroud_grid(160.0, 160.0);
        }
        let with_grid = w.logic_crc();
        assert_ne!(with_grid, base_crc, "shroud grid init must affect CRC");
        {
            let mut shroud = w.services.world_services.shroud().lock().unwrap();
            shroud.do_shroud_reveal(&Vec3::new(40.0, 40.0, 0.0), 80.0, 1u32);
        }
        let after_reveal = w.logic_crc();
        assert_ne!(
            after_reveal,
            with_grid,
            "shroud cell looker change must affect CRC"
        );
        {
            let mut shroud = w.services.world_services.shroud().lock().unwrap();
            shroud.do_shroud_cover(&Vec3::new(40.0, 40.0, 0.0), 80.0, 1u32);
        }
        assert_ne!(
            w.logic_crc(),
            after_reveal,
            "shroud cell active shrouder change must affect CRC"
        );
    }
    // 3. Player battle-plan bonuses & unlocked sciences
    {
        let (mut w, _) = make_crc_world();
        w.special_ops.tactical_powers.battle_plans.set_active_plan(0, HostBattlePlan::HoldTheLine);
        assert_ne!(
            w.logic_crc(),
            base_crc,
            "Player BattlePlanBonuses must affect CRC"
        );
    }
    {
        let (mut w, _) = make_crc_world();
        w.get_player_mut(0)
            .unwrap()
            .unlocked_sciences
            .insert("SCIENCE_A10ThunderboltMissileStrike1".into());
        assert_ne!(
            w.logic_crc(),
            base_crc,
            "Player unlocked_sciences must affect CRC"
        );
    }
    // 4. AI group membership
    {
        let (mut w, id) = make_crc_world();
        w.create_team_ai_group(&[id.0]);
        assert_ne!(w.logic_crc(), base_crc, "AIGroup membership must affect CRC");
    }
    // 5. AI definitions override layer
    {
        let (mut w, _) = make_crc_world();
        let mut draft = w.definitions.map_definitions.ai_definitions.map_override_draft();
        draft.push_override();
        draft.get_active_mut().unwrap().guard_enemy_scan_rate = 1234;
        w.admit_ai_map_overrides(draft).unwrap();
        assert_ne!(w.logic_crc(), base_crc, "AIData override must affect CRC");
    }
    let _ = id;
}

#[test]
#[cfg(panic = "unwind")]
fn logic_crc_keeps_the_shroud_section_after_an_interrupted_reader() {
    let (world, _) = make_crc_world();
    let shroud = world.services.world_services.shroud();
    shroud.lock().unwrap().init_shroud_grid(160.0, 160.0);
    let intact = world.logic_crc();

    // An unwinding reader poisons the lock without modifying any cell.
    let interrupted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = shroud.lock().unwrap();
        panic!("interrupt a shroud read");
    }));
    assert!(interrupted.is_err() && shroud.is_poisoned());
    assert_eq!(world.logic_crc(), intact);

    game_engine::common::system::critical_section::lock_or_recover(shroud).do_shroud_reveal(
        &Vec3::new(40.0, 40.0, 0.0),
        80.0,
        1,
    );
    assert_ne!(world.logic_crc(), intact);
}

#[test]
fn logic_crc_detects_building_production_queue_mutations() {
    let mut w = GameLogic::new();
    w.set_logic_random_seed(0xCAFE);
    w.add_player(Player::new(0, Team::USA, "Human", true));
    let mut b = ThingTemplate::new("CrcBarracks");
    b.set_health(500.0);
    b.add_kind_of(KindOf::Structure);
    w.definitions.templates.insert(b.name.clone(), b);
    let id = w
        .create_object_for_player("CrcBarracks", 0, Vec3::ZERO)
        .unwrap();
    w.get_object_mut(id).unwrap().work.building_data = Some(Box::new(BuildingData::new(BuildingType::Barracks)));
    let before = w.logic_crc();

    w.get_object_mut(id)
        .unwrap()
        .work.building_data
        .as_mut()
        .unwrap()
        .production_queue
        .push(ProductionItem {
            runtime_entry_identity: 1,
            template_name: "AmericaInfantryRanger".into(),
            progress: 0.0,
            total_time: 5.0,
            construction_frames: 10,
            cost: Resources {
                supplies: 225,
                power: 0,
            },
            quantity_total: 1,
            quantity_produced: 0,
            kind: ProductionKind::Unit,
        });
    let queued = w.logic_crc();
    assert_ne!(queued, before, "enqueued production item must affect CRC");

    w.get_object_mut(id)
        .unwrap()
        .work.building_data
        .as_mut()
        .unwrap()
        .production_queue[0]
        .construction_frames = 11;
    assert_ne!(
        w.logic_crc(),
        queued,
        "production construction_frames advance must affect CRC"
    );
}

#[test]
fn enhanced_motion_is_folded_but_classic_matches_the_original_sections() {
    let (mut a, _) = make_crc_world();
    let (mut b, _) = make_crc_world();
    a.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    b.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    assert_ne!(a.logic_crc(), b.logic_crc());
    b.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    assert_eq!(a.logic_crc(), b.logic_crc());
}

#[test]
fn logic_crc_tracks_live_momentum_and_pending_impulses() {
    let (mut world, id) = make_crc_world();
    let idle = world.logic_crc();
    let actor = world.objects.get_mut(&id).unwrap();
    actor.apply_physics_force(Vec3::X, 0);
    assert_ne!(world.logic_crc(), idle);
    let actor = world.objects.get_mut(&id).unwrap();
    actor.motion.physics.pending_velocity_change = Vec3::ZERO;
    actor.set_loose(Vec3::ONE);
    let at_rest = world.logic_crc();
    let actor = world.objects.get_mut(&id).unwrap();
    actor.set_loose(Vec3::ONE).push(Vec3::X * 20., Vec3::ZERO);
    assert_eq!(actor.movement.velocity, Vec3::ZERO);
    let moving = world.logic_crc();
    assert_ne!(moving, at_rest);
    let actor = world.objects.get_mut(&id).unwrap();
    actor.movement.velocity = actor.physical_velocity();
    assert_eq!(world.logic_crc(), moving);
}
