//! SpawnBehavior and MobMemberSlavedUpdate parity tests.
use super::*;
use crate::game_logic::Team;
use crate::game_logic::host_angry_mob::{
    ANGRY_MOB_EXIT_DELAY_FRAMES, ANGRY_MOB_EXPAND_INTERVAL_FRAMES, ANGRY_MOB_INITIAL_MEMBERS,
    ANGRY_MOB_MAX_MEMBERS, ANGRY_MOB_MEMBER_TEMPLATES,
};

fn make_nexus_logic() -> (GameLogic, ObjectId) {
    make_nexus_logic_with_member_fields("")
}

fn make_nexus_logic_with_member_fields(member_fields: &str) -> (GameLogic, ObjectId) {
    // Literal retail fields: SpawnNumber10/InitialBurst5, Queue exit5000ms,
    // replacement30000ms at30 logic FPS. Do not derive the oracle solely
    // from the production constants used by the host registry.
    assert_eq!(
        (
            ANGRY_MOB_MAX_MEMBERS,
            ANGRY_MOB_INITIAL_MEMBERS,
            ANGRY_MOB_EXIT_DELAY_FRAMES,
            ANGRY_MOB_EXPAND_INTERVAL_FRAMES
        ),
        (10, 5, 150, 900)
    );
    assert_eq!(
        ANGRY_MOB_MEMBER_TEMPLATES,
        &[
            "GLAInfantryAngryMobPistol01",
            "GLAInfantryAngryMobRock02",
            "GLAInfantryAngryMobMolotov02",
            "GLAInfantryAngryMobPistol03",
            "GLAInfantryAngryMobRock04",
            "GLAInfantryAngryMobMolotov02",
            "GLAInfantryAngryMobPistol05",
        ]
    );
    let members = ANGRY_MOB_MEMBER_TEMPLATES
        .iter()
        .map(|name| format!("    SpawnTemplateName = {name}\n"))
        .collect::<String>();
    let mut source = format!(
        "Object GLAInfantryAngryMobNexus\nKindOf = INFANTRY SELECTABLE\nBody = ImmortalBody NexusBody\nMaxHealth = 99999\nInitialHealth = 99999\nEnd\nBehavior = AIUpdateInterface NexusAI\nEnd\nBehavior = SpawnBehavior NexusSpawn\nSpawnNumber = 10\nSpawnReplaceDelay = 30000\n{members}ExitByBudding = Yes\nInitialBurst = 5\nOneShot = No\nAggregateHealth = Yes\nSlavesHaveFreeWill = No\nEnd\nBehavior = QueueProductionExitUpdate NexusExit\nUnitCreatePoint = X:0 Y:0 Z:0\nNaturalRallyPoint = X:0 Y:0 Z:0\nExitDelay = 5000\nInitialBurst = 5\nEnd\nEnd\n"
    );
    let mut defined = std::collections::HashSet::new();
    for name in ANGRY_MOB_MEMBER_TEMPLATES {
        if defined.insert(*name) {
            source.push_str(&format!(
                "Object {name}\nKindOf = INFANTRY SELECTABLE IGNORED_IN_GUI CAN_ATTACK\nVisionRange = 120\nBody = ActiveBody MemberBody\nMaxHealth = 50\nInitialHealth = 50\nEnd\nLocomotor = SET_NORMAL BasicHumanLocomotor\nLocomotor = SET_WANDER BasicHumanLocomotor\nLocomotor = SET_PANIC BasicHumanLocomotor\nBehavior = AIUpdateInterface MemberAI\nEnd\nWeaponSet\nConditions = None\nWeapon = PRIMARY MobMemberTestGun\nEnd\nBehavior = MobMemberSlavedUpdate MemberSlave\n{member_fields}End\nEnd\n"
            ));
        }
    }
    source.push_str("Object AngryMobTestVictim\nKindOf = INFANTRY SELECTABLE\nBody = ActiveBody VictimBody\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n");
    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "owned-mob-spawn.ini".into(),
        source,
    )])
    .unwrap();
    let mut logic = GameLogic::new();
    logic.set_ai_definition_base(game_engine::common::ini::AIData {
        guard_outer_modifier_ai:
            crate::game_logic::host_radar_stealth_vision::VISION_GUARD_OUTER_MODIFIER_AI,
        ..Default::default()
    });
    logic
        .admit_locomotor_definitions(
            crate::game_logic::locomotor_bootstrap::default_host_locomotor_store(),
        )
        .expect("owned locomotor baseline");
    let mut member_gun = generals_sim::weapon::WeaponDefinition::new("MobMemberTestGun".into());
    member_gun.primary_damage = 1.0;
    member_gun.attack_range = 120.0;
    member_gun.min_delay_between_shots = 30;
    member_gun.max_delay_between_shots = 30;
    logic
        .admit_receiving_weapon_snapshot(vec![("MobMemberTestGun".into(), member_gun)])
        .unwrap();
    logic.admit_receiving_module_content(content).unwrap();
    // The map-object filter deliberately omits the authored nexus. Resolve
    // its existing receiving definition lazily before this explicit birth.
    assert!(logic.ensure_host_spawn_template("GLAInfantryAngryMobNexus"));
    // CPP SpawnBehavior::update uses currentTime > replacementTime;
    // offer a real nonzero frame instead of treating frame0 as all due.
    logic.timing.frame = 1;
    let nid = logic
        .create_object(
            "GLAInfantryAngryMobNexus",
            Team::GLA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("nexus");
    if let Some(o) = logic.objects.get_mut(&nid) {
        o.work.construction.percent = 1.0;
        o.status.under_construction = false;
    }
    (logic, nid)
}

fn tick_spawn_modules(logic: &mut GameLogic, nid: ObjectId) {
    let parent = logic.host_object(nid).unwrap();
    let metadata = parent.get_template().construction.production_exit_metadata.unwrap();
    let before_spawn = parent.get_template().queue_exit_precedes_spawn_behavior();
    if before_spawn {
        logic.objects.get_mut(&nid).unwrap().tick_queue_exit(&metadata);
    }
    logic.update_spawn_behavior_with_effects(&mut Default::default()).unwrap();
    if !before_spawn {
        logic.objects.get_mut(&nid).unwrap().tick_queue_exit(&metadata);
    }
}

fn fill_initial_members(logic: &mut GameLogic, nid: ObjectId) {
    let first = logic.timing.frame;
    tick_spawn_modules(logic, nid);
    logic.update_angry_mobs().unwrap();
    assert_eq!(
        live_members(logic, nid).len() as u32,
        ANGRY_MOB_INITIAL_MEMBERS
    );
    // Both SpawnBehavior and QueueProductionExitUpdate count visits, not
    // elapsed frame numbers. Tick them in authored module order each frame.
    for frame in first + 1..=first + ANGRY_MOB_EXIT_DELAY_FRAMES * ANGRY_MOB_MAX_MEMBERS {
        logic.timing.frame = frame;
        tick_spawn_modules(logic, nid);
        logic.update_angry_mobs().unwrap();
        if live_members(logic, nid).len() as u32 == ANGRY_MOB_MAX_MEMBERS {
            return;
        }
    }
    assert_eq!(live_members(logic, nid).len() as u32, ANGRY_MOB_MAX_MEMBERS);
}

fn live_members(logic: &GameLogic, nid: ObjectId) -> Vec<ObjectId> {
    let Some(parent) = logic.host_object(nid) else { return Vec::new(); };
    parent.life.spawn_behavior.child_births().into_iter().filter_map(|(id, birth)| {
        let child = logic.host_object(id)?;
        (parent.spawn_behavior_child_birth_matches(id, &birth, child)
            && child.squad.angry_mob_member && child.is_alive() && !child.status.destroyed)
            .then_some(id)
    }).collect()
}

fn kill_member(logic: &mut GameLogic, mid: ObjectId) {
    logic.apply_host_damage(mid, 1000.0).unwrap();
}

#[test]
fn authored_slave_capability_binds_without_template_name_or_health_overrides() {
    let source = "Object GenericSpawner\nKindOf = INFANTRY SELECTABLE\nBody = ActiveBody Body\nMaxHealth = 500\nInitialHealth = 500\nEnd\nBehavior = SpawnBehavior Spawn\nSpawnNumber = 1\nSpawnTemplateName = GenericSlave\nInitialBurst = 1\nEnd\nBehavior = QueueProductionExitUpdate Exit\nInitialBurst = 1\nEnd\nEnd\nObject GenericSlave\nKindOf = INFANTRY SELECTABLE\nBody = ActiveBody Body\nMaxHealth = 73\nInitialHealth = 41\nEnd\nBehavior = MobMemberSlavedUpdate Slave\nEnd\nEnd\n";
    let content = crate::assets::ReceivingObjectContent::from_sources([
        ("generic-mob-slave.ini".into(), source.into())
    ]).unwrap();
    let mut world = GameLogic::new();
    world.admit_receiving_module_content(content).unwrap();
    assert!(world.ensure_host_spawn_template("GenericSpawner"));
    world.timing.frame = 1;
    let parent = world.create_object("GenericSpawner", Team::GLA, Vec3::ZERO).unwrap();
    world.update_spawn_behavior_with_effects(&mut Default::default()).unwrap();
    let children = live_members(&world, parent);
    assert_eq!(children.len(), 1);
    let child = world.host_object(children[0]).unwrap();
    assert_eq!(child.squad.angry_mob_nexus_id, Some(parent));
    assert_eq!(child.work.producer_id, Some(parent));
    assert_eq!(child.active_body_ledger.health.maximum, 73.0);
    assert_eq!(child.active_body_ledger.health.current, 41.0);
    world.compute_spawn_behavior_aggregate(parent);
    let ordinary_parent = world.host_object(parent).unwrap();
    assert!(!ordinary_parent.status.masked);
    assert_eq!(ordinary_parent.active_body_ledger.health.current, 500.0);
}

#[test]
fn initial_burst_waits_for_queue_exit_on_real_module_visits() {
    let (mut world, nid) = make_nexus_logic();
    tick_spawn_modules(&mut world, nid);
    assert_eq!(live_members(&world, nid).len(), 5);
    for frame in 2..=151 {
        world.timing.frame = frame;
        tick_spawn_modules(&mut world, nid);
        if frame >= 149 {
            assert_eq!(
                live_members(&world, nid).len(),
                if frame == 151 { 6 } else { 5 },
                "frame {frame}"
            );
        }
    }
}

#[test]
fn rapid_spawn_all_spawn_number_then_replace_delay() {
    // CPP SpawnBehavior owns10 slots; QueueProductionExitUpdate gates the
    // first5 and later150-frame exits (reserveDoor/isFreeToExit/budding).
    let (mut logic, nid) = make_nexus_logic();
    fill_initial_members(&mut logic, nid);
    let members = live_members(&logic, nid);
    assert_eq!(members.len() as u32, ANGRY_MOB_MAX_MEMBERS);
    let mut births = members.clone();
    births.sort_unstable();
    assert_eq!(
        births
            .iter()
            .map(|id| logic.host_object(*id).unwrap().identity.template_name.as_str())
            .collect::<Vec<_>>(),
        vec![
            "GLAInfantryAngryMobPistol01",
            "GLAInfantryAngryMobRock02",
            "GLAInfantryAngryMobMolotov02",
            "GLAInfantryAngryMobPistol03",
            "GLAInfantryAngryMobRock04",
            "GLAInfantryAngryMobMolotov02",
            "GLAInfantryAngryMobPistol05",
            "GLAInfantryAngryMobPistol01",
            "GLAInfantryAngryMobRock02",
            "GLAInfantryAngryMobMolotov02",
        ]
    );

    // The spawn module runs at frames 1 + 15*n. Arrange for the first
    // sparse visit after the death deadline to fall exactly at deadline+1.
    while logic.timing.frame % 15 != 0 {
        logic.timing.frame += 1;
        tick_spawn_modules(&mut logic, nid);
    }
    kill_member(&mut logic, members[0]);
    logic.compute_spawn_behavior_aggregate(nid);
    logic.update_angry_mobs().unwrap();
    assert_eq!(live_members(&logic, nid).len() as u32, ANGRY_MOB_MAX_MEMBERS - 1);
    let nexus = logic.host_object(nid).unwrap();
    assert!((nexus.active_body_ledger.health.current - nexus.active_body_ledger.initial_health * 0.9).abs() < 0.1);

    let due = logic.timing.frame + ANGRY_MOB_EXPAND_INTERVAL_FRAMES;
    while logic.timing.frame < due + 1 {
        logic.timing.frame += 1;
        tick_spawn_modules(&mut logic, nid);
        if logic.timing.frame >= due - 1 {
            let expected = if logic.timing.frame == due + 1 { 10 } else { 9 };
            assert_eq!(live_members(&logic, nid).len(), expected, "frame {}", logic.timing.frame);
        }
    }
}
#[test]
fn replacement_deadline_equal_to_sparse_visit_is_not_due() {
    let (mut world, nid) = make_nexus_logic();
    fill_initial_members(&mut world, nid);
    while world.timing.frame % 15 != 1 {
        world.timing.frame += 1;
        tick_spawn_modules(&mut world, nid);
    }
    let member = live_members(&world, nid)[0];
    kill_member(&mut world, member);
    let due = world.timing.frame + ANGRY_MOB_EXPAND_INTERVAL_FRAMES;
    while world.timing.frame < due + 15 {
        world.timing.frame += 1;
        tick_spawn_modules(&mut world, nid);
        if world.timing.frame >= due - 1 {
            assert_eq!(
                live_members(&world, nid).len(),
                if world.timing.frame == due + 15 { 10 } else { 9 },
                "frame {}", world.timing.frame
            );
        }
    }
}

#[test]
fn same_id_peer_and_save_continue_independent_rosters() {
    let (mut owner, nid) = make_nexus_logic();
    let (mut peer, peer_nid) = make_nexus_logic();
    assert_eq!(nid, peer_nid);
    fill_initial_members(&mut owner, nid);
    fill_initial_members(&mut peer, peer_nid);
    let original = live_members(&owner, nid);
    assert_eq!(original, live_members(&peer, peer_nid));
    while owner.timing.frame % 15 != 0 {
        owner.timing.frame += 1;
        tick_spawn_modules(&mut owner, nid);
    }
    kill_member(&mut owner, original[0]);
    let after_death = live_members(&owner, nid);
    assert_eq!(after_death.len(), 9);
    assert_eq!(live_members(&peer, peer_nid), original);

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&owner).unwrap();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let snapshot = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
    let (mut restored, restored_nid) = make_nexus_logic();
    assert_eq!(restored_nid, nid);
    restored.definitions.templates = owner.definitions.templates.clone();
    builder.restore_from_snapshot(&snapshot, &mut restored).unwrap();
    assert_eq!(live_members(&restored, nid), after_death);
    let due = owner.timing.frame + ANGRY_MOB_EXPAND_INTERVAL_FRAMES;
    for world in [&mut owner, &mut restored] {
        while world.timing.frame < due - 1 {
            world.timing.frame += 1;
            tick_spawn_modules(world, nid);
        }
        assert_eq!(live_members(world, nid).len(), 9);
        // The 20-frame queue delay rejects two sparse visits, at due+1
        // and due+16; the replacement succeeds on the third, due+31.
        world.objects.get_mut(&nid).unwrap().work.production.production_exit_state.delay_frames = 20;
        for frame in due..=due + 31 {
            world.timing.frame = frame;
            tick_spawn_modules(world, nid);
            let expected = if frame == due + 31 { 10 } else { 9 };
            assert_eq!(live_members(world, nid).len(), expected, "frame {frame}");
            if frame == due + 1 || frame == due + 16 {
                assert_eq!(world.host_object(nid).unwrap().life.spawn_behavior.schedule.replacement_times(), &[due]);
            }
        }
    }
    assert_eq!(live_members(&owner, nid), live_members(&restored, nid));
    assert_eq!(live_members(&peer, peer_nid), original);
}

#[test]
fn same_id_replacement_resets_only_receiving_world_combat_cadence() {
    let (mut owner, nid) = make_nexus_logic();
    let (mut peer, peer_nid) = make_nexus_logic();
    assert_eq!(nid, peer_nid);
    fill_initial_members(&mut owner, nid);
    fill_initial_members(&mut peer, peer_nid);
    assert_eq!(owner.angry_mobs().active_count(), 1);
    assert_eq!(peer.angry_mobs().active_count(), 1);
    let old_members = live_members(&owner, nid);
    let frame = owner.timing.frame;
    owner.special_ops.unit_abilities.angry_mobs.record_tick_complete(nid, 4.0, 1, 0, frame, true);
    peer.special_ops.unit_abilities.angry_mobs.record_tick_complete(peer_nid, 7.0, 1, 0, frame, true);

    let old_generation = owner.host_object(nid).unwrap().display.visual_object_generation;
    let template = owner.host_object(nid).unwrap().get_template().clone();
    owner.destroy_object(nid).unwrap();
    owner.process_destroy_list();
    assert!(owner.host_object(nid).is_none());
    let replacement = Object::new(template, nid, Team::GLA);
    owner.try_admit_host_object(replacement).unwrap();
    let replacement = owner.objects.get_mut(&nid).unwrap();
    replacement.work.construction.percent = 1.0;
    replacement.status.under_construction = false;
    assert_ne!(replacement.display.visual_object_generation, old_generation);
    assert!(replacement.life.spawn_behavior.child_births().is_empty());
    owner.timing.frame = frame + 1;
    tick_spawn_modules(&mut owner, nid);
    assert_eq!(live_members(&owner, nid).len() as u32, ANGRY_MOB_INITIAL_MEMBERS);
    assert!(live_members(&owner, nid).iter().all(|id| !old_members.contains(id)));
    owner.update_angry_mobs().unwrap();
    assert_eq!(owner.angry_mobs().active_count(), 1);
    let state = &owner.angry_mobs().active_mobs()[0];
    assert_eq!(state.next_tick_frame, frame + 1 + ANGRY_MOB_TICK_INTERVAL_FRAMES);
    assert_eq!(state.total_damage_applied, 0.0);
    peer.timing.frame = frame + 1;
    peer.update_angry_mobs().unwrap();
    let state = &peer.angry_mobs().active_mobs()[0];
    assert_eq!(state.next_tick_frame, frame + 8);
    assert_eq!(state.total_damage_applied, 7.0);
}

#[test]
fn last_member_death_destroys_nexus() {
    // C++ SpawnBehavior::onSpawnDeath (SpawnBehavior.cpp:749-757).
    let (mut logic, nid) = make_nexus_logic();
    fill_initial_members(&mut logic, nid);
    let members = live_members(&logic, nid);
    assert_eq!(members.len() as u32, ANGRY_MOB_MAX_MEMBERS);
    for mid in members {
        kill_member(&mut logic, mid);
    }
    logic.update_angry_mobs().unwrap();
    let nexus_gone = logic
        .host_object(nid)
        .map(|o| !o.is_alive() || o.status.destroyed)
        .unwrap_or(true);
    assert!(
        nexus_gone,
        "last member death must destroy AggregateHealth nexus"
    );
}

#[test]
fn aggregate_nexus_is_masked_and_not_a_weapon_target() {
    let (mut logic, nid) = make_nexus_logic();
    logic.update_spawn_behavior_with_effects(&mut Default::default()).unwrap();
    logic.update_angry_mobs().unwrap();
    let nexus = logic.host_object(nid).expect("nexus");
    assert!(nexus.status.masked, "AggregateHealth masks the nexus");
    assert!(nexus.can_move(), "nexus locomotor/AI accepts move orders");
    let _ = nexus;
    if let Some(n) = logic.objects.get_mut(&nid) {
        n.set_destination(
            glam::Vec3::new(80.0, 0.0, 0.0),
            logic.timing.frame,
            &mut logic.feedback.movement_events.writer(logic.timing.frame),
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert_eq!(
        logic
            .host_object(nid)
            .and_then(|o| o.movement.target_position),
        Some(glam::Vec3::new(80.0, 0.0, 0.0)),
        "move order sticks on the nexus"
    );
    {
        let nexus = logic.host_object(nid).expect("nexus");
        assert!(
            !nexus.is_targetable_by_enemy_of(Team::USA),
            "weapons must not acquire the 99999-HP nexus"
        );
    }
    let members = live_members(&logic, nid);
    assert!(!members.is_empty());
    let member = logic.host_object(members[0]).expect("member");
    assert!(!member.status.masked);
    assert!(
        member.is_targetable_by_enemy_of(Team::USA),
        "weapons must target live members"
    );
    assert_eq!(
        crate::game_logic::host_angry_mob::remap_angry_mob_selection_id(
            member.squad.angry_mob_member,
            member.squad.angry_mob_nexus_id,
            member.id,
        ),
        nid
    );
}

fn spawn_initial_pair(member_fields: &str) -> (GameLogic, ObjectId, GameLogic, ObjectId, ObjectId) {
    let (mut owner, nid) = make_nexus_logic_with_member_fields(member_fields);
    let (mut peer, peer_nid) = make_nexus_logic_with_member_fields(member_fields);
    assert_eq!(nid, peer_nid);
    tick_spawn_modules(&mut owner, nid);
    tick_spawn_modules(&mut peer, peer_nid);
    let members = live_members(&owner, nid);
    assert_eq!(members.len() as u32, ANGRY_MOB_INITIAL_MEMBERS);
    assert_eq!(members, live_members(&peer, peer_nid));
    (owner, nid, peer, peer_nid, members[0])
}

fn set_member_frames(logic: &mut GameLogic, id: ObjectId, frames: i32) {
    let generation = logic.host_object(id).unwrap().display.visual_object_generation;
    let epoch = logic.view.visual_world_epoch;
    logic
        .special_ops.unit_abilities.mob_member_slaved_updates
        .get_valid_mut(id, generation, epoch)
        .expect("constructed member module")
        .state.frames_to_wait = frames;
}

fn force_member_scan(logic: &mut GameLogic, id: ObjectId) {
    set_member_frames(logic, id, 15);
}

fn member_module(
    logic: &GameLogic,
    id: ObjectId,
) -> &generals_sim::object::mob_member_slaved_update::MobMemberSlavedUpdateRuntime {
    let generation = logic.host_object(id).unwrap().display.visual_object_generation;
    logic
        .special_ops.unit_abilities.mob_member_slaved_updates
        .get_valid(id, generation, logic.view.visual_world_epoch)
        .expect("constructed member module")
}

fn set_test_ai_state(logic: &mut GameLogic, id: ObjectId, state: AIState) {
    let frame = logic.timing.frame;
    logic.objects.get_mut(&id).unwrap().set_ai_state(
        state,
        frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
}

fn clear_test_member_motion(logic: &mut GameLogic, id: ObjectId) {
    set_test_ai_state(logic, id, AIState::Idle);
    let object = logic.objects.get_mut(&id).unwrap();
    object.set_status_moving(false);
    object.set_locomotor_goal_none();
    object.movement.clear_path();
    object.targeting.target = None;
}

#[test]
fn mob_member_constructor_desync_and_16_frame_throttle_are_instance_local() {
    let (mut owner, nid, mut peer, peer_nid, mid) = spawn_initial_pair("");
    assert_eq!(nid, peer_nid);
    let members = live_members(&owner, nid);
    let initial: Vec<i32> = members
        .iter()
        .map(|id| member_module(&owner, *id).state.frames_to_wait)
        .collect();
    assert!(
        initial.iter().collect::<std::collections::BTreeSet<_>>().len() > 1,
        "constructor GameLogicRandomValue(0,20) desynchronizes members: {initial:?}"
    );

    use crate::game_logic::host_enum_table_residual as mc;
    let firing_bits = (1u128 << mc::reloading_a_model_bit())
        | (1u128 << mc::between_firing_shots_a_model_bit())
        | (1u128 << mc::preattack_a_model_bit())
        | (1u128 << mc::firing_a_model_bit())
        | (1u128 << mc::using_weapon_a_model_bit());
    owner.objects.get_mut(&mid).unwrap().model_condition_bits =
        (1u128 << mc::weaponset_player_upgrade_model_bit()) | firing_bits;
    set_member_frames(&mut owner, mid, 14);
    set_member_frames(&mut peer, mid, 14);

    owner.update_angry_mob_member_follow();
    assert_eq!(member_module(&owner, mid).state.frames_to_wait, 15);
    assert_eq!(
        owner.host_object(mid).unwrap().model_condition_bits & firing_bits,
        0,
        "pre-throttle player-upgrade weapon maintenance runs on a non-scan frame"
    );
    owner.update_angry_mob_member_follow();
    assert_eq!(member_module(&owner, mid).state.frames_to_wait, 0);
    assert_eq!(member_module(&peer, mid).state.frames_to_wait, 14);
}

#[test]
fn mob_member_save_restore_resumes_the_original_throttle_without_rng_draws() {
    use crate::save_load::snapshot::{SnapshotBuilder, decode_bincode_world_snapshot};

    let (mut source, nexus) = make_nexus_logic_with_member_fields("Squirrelliness = 0.5\n");
    let (mut receiver, receiver_nexus) =
        make_nexus_logic_with_member_fields("Squirrelliness = 0.5\n");
    assert_eq!(nexus, receiver_nexus);
    fill_initial_members(&mut source, nexus);
    fill_initial_members(&mut receiver, receiver_nexus);
    let members = live_members(&source, nexus);
    let member = members[0];
    let victim = members[1];
    let generation = source.host_object(member).unwrap().display.visual_object_generation;
    let state = source
        .special_ops.unit_abilities.mob_member_slaved_updates
        .get_valid_mut(member, generation, source.view.visual_world_epoch)
        .unwrap();
    state.state.frames_to_wait = 14;
    state.state.primary_victim = Some(victim);
    state.state.catch_up_crisis_timer = 3;
    let original_color = state.state.personal_color_bits;
    let original_ratio = state.state.squirrelliness_ratio();
    source.objects.get_mut(&member).unwrap().squad.mob_member_self_tasking = true;
    set_member_frames(&mut receiver, member, 1);

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = decode_bincode_world_snapshot(&bytes).unwrap();
    builder.restore_from_snapshot(&decoded, &mut receiver).unwrap();

    let restored = receiver.host_object(member).unwrap();
    assert!(restored.squad.angry_mob_member);
    assert_eq!(restored.squad.angry_mob_nexus_id, Some(nexus));
    assert!(restored.squad.mob_member_self_tasking);
    let module = member_module(&receiver, member);
    assert_eq!(module.state.frames_to_wait, 14);
    assert_eq!(module.state.primary_victim, Some(victim));
    assert_eq!(module.state.catch_up_crisis_timer, 3);
    assert_eq!(module.state.personal_color_bits, original_color);
    assert_eq!(module.state.squirrelliness_ratio().to_bits(), original_ratio.to_bits());
    assert_eq!(receiver.timing.logic_random.seed_words(), source.timing.logic_random.seed_words());

    source.update_angry_mob_member_follow();
    receiver.update_angry_mob_member_follow();
    assert_eq!(member_module(&source, member).state.frames_to_wait, 15);
    assert_eq!(member_module(&receiver, member).state.frames_to_wait, 15);
    assert_eq!(receiver.timing.logic_random.seed_words(), source.timing.logic_random.seed_words());
}

#[test]
fn mob_member_victim_memory_is_retained_then_evicted_only_by_master_idle() {
    let (mut owner, nid, mut peer, peer_nid, mid) = spawn_initial_pair("");
    assert_eq!(nid, peer_nid);
    let victim = owner
        .create_object("AngryMobTestVictim", Team::USA, glam::Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    let peer_victim = peer
        .create_object("AngryMobTestVictim", Team::USA, glam::Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    assert_eq!(victim, peer_victim);
    for world in [&mut owner, &mut peer] {
        world.set_fixture_object_position(nid, glam::Vec3::ZERO);
        world.set_fixture_object_position(mid, glam::Vec3::new(5.0, 0.0, 0.0));
    }
    set_test_ai_state(&mut owner, nid, AIState::Attacking);
    owner.objects.get_mut(&nid).unwrap().targeting.target = Some(victim);
    force_member_scan(&mut owner, mid);
    owner.update_angry_mob_member_follow();
    assert_eq!(member_module(&owner, mid).state.primary_victim, Some(victim));

    owner.objects.get_mut(&nid).unwrap().targeting.target = None;
    force_member_scan(&mut owner, mid);
    owner.update_angry_mob_member_follow();
    assert_eq!(
        member_module(&owner, mid).state.primary_victim,
        Some(victim),
        "clearing the master's current victim does not evict member memory"
    );
    assert_eq!(owner.host_object(mid).unwrap().squad.mob_member_self_tasking, false);

    clear_test_member_motion(&mut owner, mid);
    set_test_ai_state(&mut owner, nid, AIState::Idle);
    force_member_scan(&mut owner, mid);
    owner.update_angry_mob_member_follow();
    assert_eq!(member_module(&owner, mid).state.primary_victim, None);
    assert_eq!(member_module(&peer, mid).state.primary_victim, None);
}

#[test]
fn mob_member_self_tasking_scan_acquires_only_through_ratio_and_master_ai_gates() {
    let fields = "  Squirrelliness = 1.0\n";
    let (mut owner, nid, mut peer, peer_nid, mid) = spawn_initial_pair(fields);
    assert_eq!(nid, peer_nid);
    let victim = owner
        .create_object("AngryMobTestVictim", Team::USA, glam::Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    let peer_victim = peer
        .create_object("AngryMobTestVictim", Team::USA, glam::Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    assert_eq!(victim, peer_victim);
    for world in [&mut owner, &mut peer] {
        world.set_fixture_object_position(nid, glam::Vec3::ZERO);
        world.set_fixture_object_position(mid, glam::Vec3::new(5.0, 0.0, 0.0));
        set_test_ai_state(world, nid, AIState::Moving);
        clear_test_member_motion(world, mid);
        world.objects.get_mut(&mid).unwrap().orders.last_command_source =
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER;
        force_member_scan(world, mid);
    }
    owner.objects.get_mut(&nid).unwrap().orders.last_command_source =
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;
    peer.objects.get_mut(&peer_nid).unwrap().orders.last_command_source =
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER;
    owner.update_angry_mob_member_follow();
    peer.update_angry_mob_member_follow();
    assert!(
        owner.host_object(mid).unwrap().squad.mob_member_self_tasking,
        "ratio + master-CMD_FROM_AI admission must permit autonomous acquisition"
    );
    assert_eq!(
        owner.host_object(mid).unwrap().orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI
    );
    assert!(
        !peer.host_object(mid).unwrap().squad.mob_member_self_tasking,
        "a player/script master command forbids disobedience even at ratio 1.0"
    );
}

#[test]
fn mob_member_catch_up_crisis_bail_uses_exact_scan_count_threshold() {
    let fields = "  CatchUpCrisisBailTime = 2\n";
    let (mut owner, nid, mut peer, peer_nid, mid) = spawn_initial_pair(fields);
    assert_eq!(nid, peer_nid);
    for world in [&mut owner, &mut peer] {
        world.set_fixture_object_position(nid, glam::Vec3::ZERO);
        world.set_fixture_object_position(mid, glam::Vec3::new(200.0, 0.0, 0.0));
    }
    for expected in [1_u32, 2, 3] {
        force_member_scan(&mut owner, mid);
        owner.update_angry_mob_member_follow();
        if expected < 3 {
            assert_eq!(member_module(&owner, mid).state.catch_up_crisis_timer, expected);
            assert!(!owner.host_object(mid).unwrap().status.on_die_started);
            clear_test_member_motion(&mut owner, mid);
            owner.set_fixture_object_position(mid, glam::Vec3::new(200.0, 0.0, 0.0));
        }
    }
    let member = owner.host_object(mid).unwrap();
    assert!(member.status.on_die_started, "third scan exceeds bail time 2");
    assert_eq!(member.status.death_type, crate::game_logic::host_usa_pilot::HostDeathType::Normal);
    assert!(!peer.host_object(mid).unwrap().status.on_die_started);
}

#[test]
fn mob_member_missing_master_suicides_through_kill_not_direct_destroy() {
    let (mut owner, nid, mut peer, peer_nid, mid) = spawn_initial_pair("");
    assert_eq!(nid, peer_nid);
    owner.destroy_object(nid).unwrap();
    owner.process_destroy_list();
    assert!(owner.host_object(nid).is_none());
    assert!(peer.host_object(peer_nid).is_some());

    owner.update_angry_mob_member_follow();
    let member = owner.host_object(mid).expect("member death starts before physical removal");
    assert!(member.status.on_die_started);
    assert_eq!(member.status.death_type, crate::game_logic::host_usa_pilot::HostDeathType::Normal);
    assert!(peer.host_object(mid).is_some_and(|object| {
        object.is_alive() && !object.status.on_die_started
    }));
}
