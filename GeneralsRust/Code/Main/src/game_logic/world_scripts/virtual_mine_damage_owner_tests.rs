//! CPP detonateOnce's guarded Body drain and actual saved continuation.
use super::*;

fn mine_world() -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    let id = world
        .place_land_mine_named("ChinaStandardMine", Team::China, Vec3::ZERO, None)
        .unwrap();
    assert!(
        world.objects[&id].condition.healing.default_auto_heal.is_none(),
        "retail mines are not trainable and do not inherit the separate unit-veterancy healer"
    );
    (world, id)
}

#[test]
fn virtual_detonation_runs_guarded_body_callbacks_once_in_receiving_world() {
    let (mut world, id) = mine_world();
    let (peer, peer_id) = mine_world();
    assert_eq!(id, peer_id);
    world.timing.frame = 77;
    let before = world.objects[&id]
        .effects.mine_data
        .as_ref()
        .unwrap()
        .virtual_mines_remaining;
    assert!(world.trip_virtual_land_mine_with_effects(id, Vec3::ZERO, &mut Default::default()).unwrap());
    let mine = &world.objects[&id];
    let data = mine.effects.mine_data.as_ref().unwrap();
    assert_eq!(data.virtual_mines_remaining, before - 1);
    assert!(!data.ignore_damage);
    assert_eq!(
        data.auto_heal_wake_frame,
        77 + crate::game_logic::host_mines::MINE_AUTO_HEAL_START_DELAY_FRAMES
    );
    assert_eq!(data.last_synced_health, Some(mine.active_body_ledger.health.current));
    assert_eq!(mine.condition.damage.last_damage_source, Some(id));
    assert_eq!(mine.active_body_ledger.last_damage_timestamp, Some(77));
    assert_eq!(world.observations.support.mine_proximity_detonations, 1);
    assert_eq!(
        peer.objects[&id]
            .effects.mine_data
            .as_ref()
            .unwrap()
            .virtual_mines_remaining,
        before
    );

    assert_eq!(peer.observations.support.mine_proximity_detonations, 0);

    let builder = crate::save_load::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&world).unwrap();
    let (mut restored, restored_id) = mine_world();
    assert_eq!(id, restored_id);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert_eq!(
        restored.objects[&id]
            .effects.mine_data
            .as_ref()
            .unwrap()
            .ignore_damage,
        false
    );
    let drained_health = world.objects[&id].active_body_ledger.health.current;
    for frame in [78, 526, 527, 676, 677] {
        world.timing.frame = frame;
        restored.timing.frame = frame;
        world.update_mines_and_demo_traps().unwrap();
        restored.update_mines_and_demo_traps().unwrap();
        let pulses = if frame < 527 {
            0.0
        } else if frame < 677 {
            1.0
        } else {
            2.0
        };
        assert_eq!(
            world.objects[&id].active_body_ledger.health.current,
            drained_health + pulses * crate::game_logic::host_mines::MINE_AUTO_HEAL_AMOUNT,
            "retail 450-frame damage delay then 150-frame healing interval"
        );
        assert_eq!(
            world.objects[&id].active_body_ledger.health.current,
            restored.objects[&id].active_body_ledger.health.current
        );
        assert_eq!(
            world.objects[&id]
                .effects.mine_data
                .as_ref()
                .unwrap()
                .virtual_mines_remaining,
            restored.objects[&id]
                .effects.mine_data
                .as_ref()
                .unwrap()
                .virtual_mines_remaining
        );
        assert_eq!(
            world.objects[&id]
                .effects.mine_data
                .as_ref()
                .unwrap()
                .auto_heal_wake_frame,
            restored.objects[&id]
                .effects.mine_data
                .as_ref()
                .unwrap()
                .auto_heal_wake_frame
        );
    }
    assert_eq!(peer.observations.support.mine_proximity_detonations, 0);
}

#[test]
fn regenerating_disarm_preserves_real_damage_callback_delay_without_blast() {
    let (mut world, id) = mine_world();
    let (peer, peer_id) = mine_world();
    assert_eq!(id, peer_id);
    world.timing.frame = 170;
    assert!(world.clear_mine_internal(id, ObjectId(99001)).unwrap());
    let mine = &world.objects[&id];
    let data = mine.effects.mine_data.as_ref().unwrap();
    assert_eq!(data.virtual_mines_remaining, 0);
    assert!(!data.ignore_damage);
    assert!((mine.active_body_ledger.health.current - crate::game_logic::host_mines::MINE_MIN_HEALTH).abs() < 0.0001);
    assert_eq!(
        data.auto_heal_wake_frame,
        170 + crate::game_logic::host_mines::MINE_AUTO_HEAL_START_DELAY_FRAMES
    );
    assert_eq!(mine.condition.damage.last_damage_source, Some(id));
    assert_eq!(mine.active_body_ledger.last_damage_timestamp, Some(170));
    assert!(mine.status.masked);
    assert_eq!(world.observations.support.mine_clears, 1);
    assert_eq!(world.observations.support.mine_proximity_detonations, 0);
    assert!(peer.objects[&id].active_body_ledger.health.current > mine.active_body_ledger.health.current);

    assert_eq!(peer.observations.support.mine_clears, 0);
}

#[test]
fn last_virtual_charge_fires_once_before_direct_retirement_without_self_damage() {
    let (mut world, id) = mine_world();
    let (peer, _) = mine_world();
    let victim_id = ObjectId(99111);
    let mut template = ThingTemplate::new("MineBlastTarget");
    template.set_health(1000.0);
    let mut victim = Object::new(template, victim_id, Team::USA);
    victim.set_position(Vec3::X);
    world.objects.insert(victim_id, victim);
    let producer_id = ObjectId(99112);
    let mut producer_template = ThingTemplate::new("CapturedMineProducer");
    producer_template.set_health(1000.0);
    let mut producer = Object::new(producer_template, producer_id, Team::USA);
    producer.set_position(Vec3::X);
    world.objects.insert(producer_id, producer);
    {
        let mine = world.objects.get_mut(&id).unwrap();
        let data = mine.effects.mine_data.as_mut().unwrap();
        data.regenerates = false;
        data.num_virtual_mines = 1;
        data.virtual_mines_remaining = 1;
        data.producer_id = Some(producer_id);
        data.detonation_damage = 7.0;
        data.detonation_radius = 20.0;
    }
    world.timing.frame = 211;
    assert!(world.trip_virtual_land_mine_with_effects(id, Vec3::ZERO, &mut Default::default()).unwrap());
    assert_eq!(world.observations.support.mine_proximity_detonations, 1);
    assert!(
        world.objects[&id].status.destroyed,
        "CPP deletion marks status while canonical lookup remains available"
    );
    assert_eq!(world.objects[&victim_id].active_body_ledger.health.current, 993.0);
    assert_eq!(
        world.objects[&producer_id].active_body_ledger.health.current, 1000.0,
        "CPP non-SELF splash excludes original producer even after its team changes"
    );
    let mine = &world.objects[&id];
    assert_eq!(mine.effects.mine_data.as_ref().unwrap().virtual_mines_remaining, 0);
    assert_eq!(
        mine.active_body_ledger.last_damage_timestamp, None,
        "weapon excludes SELF, direct delete cannot fabricate Body damage"
    );
    assert!(
        !mine.status.death.started,
        "CPP terminal detonateOnce requests deletion independently of onDie"
    );
    assert_eq!(
        world
            .objects_to_destroy
            .iter()
            .filter(|event| event.id == id)
            .count(),
        1
    );
    assert_eq!(peer.observations.support.mine_proximity_detonations, 0);
    assert!(
        peer.objects[&id]
            .effects.mine_data
            .as_ref()
            .unwrap()
            .virtual_mines_remaining
            > 0
    );
    world.process_destroy_list();
    assert!(
        world.host_object(id).is_none(),
        "physical removal follows the receiving deletion phase"
    );
}

#[test]
fn reciprocal_mine_callbacks_observe_source_charge_before_outer_decrement() {
    let (mut world, first) = mine_world();
    let (peer, _) = mine_world();
    let second = world
        .place_land_mine_named(
            "ChinaStandardMine",
            Team::USA,
            Vec3::new(10.0, 0.0, 0.0),
            None,
        )
        .unwrap();
    for id in [first, second] {
        let object = world.objects.get_mut(&id).unwrap();
        object.internal_change_health(10.0 - object.active_body_ledger.health.current);
        object.active_body_ledger.health.maximum = 10.0;
        object.active_body_ledger.max_health = 10.0;
        let data = object.effects.mine_data.as_mut().unwrap();
        data.num_virtual_mines = 2;
        data.virtual_mines_remaining = 2;
        data.last_synced_health = Some(10.0);
        data.detonation_damage = 100.0;
    }
    world.timing.frame = 250;
    assert!(world.trip_virtual_land_mine_with_effects(first, Vec3::ZERO, &mut Default::default()).unwrap());
    // Outer A fires with TWO charges still visible. B's immediate onDamage
    // fires back; A completes both nested charges, then B completes its two.
    // The original outer A call finally decrements the already-empty count.
    assert_eq!(world.observations.support.mine_proximity_detonations, 5);
    for id in [first, second] {
        let object = &world.objects[&id];
        let data = object.effects.mine_data.as_ref().unwrap();
        assert_eq!(data.virtual_mines_remaining, 0);
        assert!(!data.ignore_damage);
        assert!(
            (object.active_body_ledger.health.current - crate::game_logic::host_mines::MINE_MIN_HEALTH).abs() < 0.0001
        );
        assert!(object.status.masked);
        assert!(!object.status.death.started);
    }
    assert_eq!(peer.observations.support.mine_proximity_detonations, 0);
    assert_eq!(
        peer.objects[&first]
            .effects.mine_data
            .as_ref()
            .unwrap()
            .virtual_mines_remaining,
        crate::game_logic::host_mines::STANDARD_MINE_NUM_VIRTUAL
    );
}

#[test]
fn authored_standard_mine_weapon_does_not_chain_allied_pad() {
    let (mut world, first) = mine_world();
    let second = world
        .place_land_mine_named(
            "ChinaStandardMine",
            Team::China,
            Vec3::new(10.0, 0.0, 0.0),
            None,
        )
        .unwrap();
    let before_health = world.objects[&second].active_body_ledger.health.current;
    let before_count = world.objects[&second]
        .effects.mine_data
        .as_ref()
        .unwrap()
        .virtual_mines_remaining;
    world.timing.frame = 260;
    assert!(world.trip_virtual_land_mine_with_effects(first, Vec3::ZERO, &mut Default::default()).unwrap());
    assert_eq!(world.observations.support.mine_proximity_detonations, 1);
    assert_eq!(world.objects[&second].active_body_ledger.health.current, before_health);
    assert_eq!(
        world.objects[&second]
            .effects.mine_data
            .as_ref()
            .unwrap()
            .virtual_mines_remaining,
        before_count,
        "retail StructureMineWeapon affects ENEMIES NEUTRALS, never allied pads"
    );
    assert_eq!(world.objects[&second].active_body_ledger.last_damage_timestamp, None);
}

#[test]
fn periodic_mine_healing_runs_body_poison_and_floor_callbacks_before_next_actor() {
    let (mut world, id) = mine_world();
    let (peer, _) = mine_world();
    {
        let mine = world.objects.get_mut(&id).unwrap();
        mine.internal_change_health(50.0 - mine.active_body_ledger.health.current);
        let data = mine.effects.mine_data.as_mut().unwrap();
        data.virtual_mines_remaining = 4;
        data.last_synced_health = Some(50.0);
        data.auto_heal_wake_frame = 500;
        let mut poison =
            crate::game_logic::host_poisoned_behavior::HostPoisonedBehaviorData::default();
        poison.start_poisoned_effects(
            499,
            1.0,
            crate::game_logic::host_usa_pilot::HostDeathType::Poisoned,
        );
        mine.condition.damage.poisoned_behavior = Some(poison);
    }
    world.timing.frame = 500;
    let _ = world.update_land_mine_regen_and_virtual_with_effects(&mut Default::default());
    let mine = &world.objects[&id];
    assert_eq!(mine.active_body_ledger.health.current, 52.0);
    assert_eq!(mine.active_body_ledger.last_healing_timestamp, Some(500));
    assert_eq!(mine.active_body_ledger.last_damage_timestamp, Some(500));
    assert_eq!(mine.condition.damage.last_damage_source, Some(id));
    assert_eq!(
        mine.active_body_ledger.last_damage_info_type,
        Some(crate::game_logic::combat::DamageType::Healing)
    );
    assert!(!mine.condition.damage.poisoned_behavior.as_ref().unwrap().is_active());
    assert_eq!(
        mine.effects.mine_data.as_ref().unwrap().virtual_mines_remaining,
        4,
        "onHealing uses FLOOR, not damage's CEIL"
    );
    assert_eq!(mine.effects.mine_data.as_ref().unwrap().auto_heal_wake_frame, 650);
    assert_eq!(world.observations.support.mine_proximity_detonations, 0);
    assert_eq!(peer.objects[&id].active_body_ledger.last_healing_timestamp, None);
    let builder = crate::save_load::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&world).unwrap();
    let (mut restored, _) = mine_world();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    world.timing.frame = 650;
    restored.timing.frame = 650;
    let _ = world.update_land_mine_regen_and_virtual_with_effects(&mut Default::default());
    let _ = restored.update_land_mine_regen_and_virtual_with_effects(&mut Default::default());
    assert_eq!(world.objects[&id].active_body_ledger.health.current, 54.0);
    assert_eq!(restored.objects[&id].active_body_ledger.health.current, 54.0);
    assert_eq!(restored.objects[&id].active_body_ledger.last_healing_timestamp, Some(650));
}

#[test]
fn creator_disappearance_drains_through_body_without_detonating_virtual_charges() {
    let (mut world, id) = mine_world();
    let (peer, _) = mine_world();
    {
        let mine = world.objects.get_mut(&id).unwrap();
        let synced_health = mine.active_body_ledger.health.current;
        let data = mine.effects.mine_data.as_mut().unwrap();
        data.producer_id = Some(ObjectId(99991));
        data.next_death_check_frame = 300;
        data.last_synced_health = Some(synced_health);
    }
    world.timing.frame = 300;
    let _ = world.update_land_mine_regen_and_virtual_with_effects(&mut Default::default());
    let expected =
        100.0 - (100.0 * crate::game_logic::host_mines::MINE_DEGEN_PERCENT_PER_SECOND / 30.0);
    let mine = &world.objects[&id];
    assert!((mine.active_body_ledger.health.current - expected).abs() < 0.0001);
    assert_eq!(mine.active_body_ledger.last_damage_timestamp, Some(300));
    assert_eq!(mine.condition.damage.last_damage_source, Some(id));
    assert_eq!(
        mine.active_body_ledger.last_damage_info_type,
        Some(crate::game_logic::combat::DamageType::Unresistable)
    );
    assert!(mine.effects.mine_data.as_ref().unwrap().draining);
    assert!(mine.effects.mine_data.as_ref().unwrap().auto_heal_stopped);
    assert_eq!(world.observations.support.mine_proximity_detonations, 0);
    assert_eq!(peer.objects[&id].active_body_ledger.health.current, 100.0);
    assert!(!peer.objects[&id].effects.mine_data.as_ref().unwrap().draining);
    let builder = crate::save_load::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&world).unwrap();
    let (mut restored, _) = mine_world();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    for frame in [301, 302, 303, 304] {
        let previous_health = world.objects[&id].active_body_ledger.health.current;
        world.timing.frame = frame;
        restored.timing.frame = frame;
        let _ = world.update_land_mine_regen_and_virtual_with_effects(&mut Default::default());
        let _ = restored.update_land_mine_regen_and_virtual_with_effects(&mut Default::default());
        assert_eq!(
            world.objects[&id].active_body_ledger.health.current,
            restored.objects[&id].active_body_ledger.health.current
        );
        assert!(
            world.objects[&id].active_body_ledger.health.current < previous_health,
            "real Body drain occurs even when CPP retains previous damage history"
        );
        // CPP ActiveBody556 retains a valid prior source on the next frame
        // when incoming MINE is not Vehicle/Infantry/FactionStructure. The
        // next nonadjacent observation replaces the entire history record.
        let recorded_frame = if frame % 2 == 1 { frame - 1 } else { frame };
        assert_eq!(
            world.objects[&id].active_body_ledger.last_damage_timestamp,
            Some(recorded_frame)
        );
        assert_eq!(
            restored.objects[&id].active_body_ledger.last_damage_timestamp,
            Some(recorded_frame)
        );
        assert_eq!(world.objects[&id].condition.damage.last_damage_source, Some(id));
        assert_eq!(restored.objects[&id].condition.damage.last_damage_source, Some(id));
        assert_eq!(world.observations.support.mine_proximity_detonations, 0);
        assert_eq!(peer.objects[&id].active_body_ledger.health.current, 100.0);
        assert!(!peer.objects[&id].effects.mine_data.as_ref().unwrap().draining);
    }
}

#[test]
fn normal_fixed_step_advances_only_the_authored_mine_healer_once() {
    let (mut world, id) = mine_world();
    {
        let mine = world.objects.get_mut(&id).unwrap();
        mine.internal_change_health(50.0 - mine.active_body_ledger.health.current);
        let data = mine.effects.mine_data.as_mut().unwrap();
        data.virtual_mines_remaining = 4;
        data.last_synced_health = Some(50.0);
        data.auto_heal_wake_frame = 500;
    }
    world.timing.frame = 500;
    world.tick_logic_frame(1.0 / 30.0, None, Some(1));
    assert_eq!(world.timing.frame, 501, "actual fixed-step owner advanced once");
    let mine = &world.objects[&id];
    assert_eq!(
        mine.active_body_ledger.health.current, 52.0,
        "mine phase then generic auto-heal phase cannot duplicate the authored pulse"
    );
    assert_eq!(mine.active_body_ledger.last_healing_timestamp, Some(500));
    assert!(mine.condition.healing.default_auto_heal.is_none());
    assert_eq!(mine.effects.mine_data.as_ref().unwrap().auto_heal_wake_frame, 650);
    assert_eq!(world.observations.support.mine_proximity_detonations, 0);
}

#[test]
fn authored_mine_deadlines_wrap_without_treating_zero_as_uninitialized() {
    let mut data =
        crate::game_logic::host_mines::HostMineData::land_mine_for_template("ChinaStandardMine");
    data.on_damage_at(u32::MAX - 449, 1.0);
    assert_eq!(
        data.auto_heal_wake_frame, 0,
        "CPP unsigned frame plus450 wraps to zero"
    );
    assert_eq!(
        data.tick_regen_auto_heal(u32::MAX - 448, 50.0, 100.0),
        52.0,
        "zero is a real due deadline, not a missing schedule sentinel"
    );
    assert_eq!(
        data.auto_heal_wake_frame,
        (u32::MAX - 448).wrapping_add(150)
    );
    data.auto_heal_wake_frame = u32::MAX - 10;
    assert_eq!(data.tick_regen_auto_heal(u32::MAX - 10, 50.0, 100.0), 52.0);
    assert_eq!(
        data.auto_heal_wake_frame, 139,
        "next authored pulse uses unsigned arithmetic too"
    );
}

#[test]
fn land_mine_splash_uses_land_mine_type_not_unresistable() {
    // MinefieldBehavior.cpp:254 fires detonationWeapon (StructureMineWeapon =
    // DAMAGE_LAND_MINE). Body drain after detonation is DAMAGE_UNRESISTABLE.
    let (mut world, id) = mine_world();
    let victim_id = ObjectId(77101);
    let mut template = ThingTemplate::new("MineSplashTypeVictim");
    template.set_health(500.0).add_kind_of(KindOf::Infantry);
    let mut victim = Object::new(template, victim_id, Team::USA);
    victim.set_position(Vec3::X);
    world.objects.insert(victim_id, victim);
    {
        let mine = world.objects.get_mut(&id).unwrap();
        let data = mine.effects.mine_data.as_mut().unwrap();
        data.regenerates = true;
        data.num_virtual_mines = 5;
        data.virtual_mines_remaining = 5;
        data.detonation_damage = 40.0;
        data.detonation_radius = 25.0;
    }
    world.timing.frame = 44;
    assert!(world.trip_virtual_land_mine_with_effects(id, Vec3::ZERO, &mut Default::default()).unwrap());
    let victim = &world.objects[&victim_id];
    assert!(
        victim.active_body_ledger.health.current < 500.0,
        "infantry must take authored mine splash"
    );
    assert_eq!(
        victim.active_body_ledger.last_damage_info_type,
        Some(crate::game_logic::combat::DamageType::LandMine),
        "splash must carry weapon LandMine type, not Unresistable"
    );
    let mine = &world.objects[&id];
    assert_eq!(
        mine.active_body_ledger.last_damage_info_type,
        Some(crate::game_logic::combat::DamageType::Unresistable),
        "virtual-charge Body drain stays Unresistable (MinefieldBehavior.cpp:284)"
    );
}

#[test]
fn virtual_mine_exempts_its_producer_but_final_blast_hits_it() {
    let (mut world, mine) = mine_world();
    let producer = ObjectId(77102);
    let mut template = ThingTemplate::new("MineProducer");
    template.set_health(500.0).add_kind_of(KindOf::Vehicle);
    let mut actor = Object::new(template, producer, Team::USA);
    actor.set_position(Vec3::X);
    world.objects.insert(producer, actor);
    let pad = world.objects.get_mut(&mine).unwrap();
    let data = pad.effects.mine_data.as_mut().unwrap();
    data.producer_id = Some(producer);
    data.num_virtual_mines = 5;
    data.virtual_mines_remaining = 5;
    data.detonation_damage = 40.0;
    data.detonation_radius = 25.0;

    assert!(
        world
            .trip_virtual_land_mine_with_effects(mine, Vec3::ZERO, &mut Default::default())
            .unwrap()
    );
    assert_eq!(
        world.objects[&producer].active_body_ledger.health.current,
        500.
    );
    assert!(world.manual_detonate_mine(mine).unwrap());
    assert_eq!(
        world.objects[&producer].active_body_ledger.health.current,
        460.
    );
}

#[test]
fn pending_mine_actions_cannot_spend_a_reused_object_id() {
    let (mut world, id) = mine_world();
    let actor = world.objects.handle(id).unwrap();
    let actions = MineActions {
        trips: vec![(actor.clone(), Vec3::ZERO)],
        detonations: vec![(actor, HostMineDetonateReason::Manual)],
        ..Default::default()
    };
    let pad = world.objects.remove(&id).unwrap();
    let remaining = pad
        .effects
        .mine_data
        .as_ref()
        .unwrap()
        .virtual_mines_remaining;
    world.objects.insert(id, pad);
    world
        .apply_mine_actions(actions, &mut Default::default())
        .unwrap();
    let data = world.objects[&id].effects.mine_data.as_ref().unwrap();
    assert!(!data.detonated);
    assert_eq!(data.virtual_mines_remaining, remaining);
    assert_eq!(world.observations.support.mine_proximity_detonations, 0);
    assert_eq!(world.weapons.warheads.mine_manual_detonations, 0);
}
