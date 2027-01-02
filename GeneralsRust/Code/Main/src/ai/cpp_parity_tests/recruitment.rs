//! Unit recruitment, queue_units, try_to_recruit, and waiting work orders.

use crate::game_logic::TeamFactoryFixture as _;
use super::*;

#[test]
fn queue_units_recruits_existing_idle_units() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 50_000;
    logic.add_player(player);
    let mut ranger = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(crate::game_logic::KindOf::Infantry);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        let mut proto = generals_sim::team::TeamPrototype::new("USA_RangerSquad".into());
        proto.set_production_priority(50);
        tf.replace_team_prototype(proto);
    }

    let existing = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("idle ranger");
    let frame = logic.timing.frame;
    if let Some(obj) = logic.host_object_mut(existing) {
        obj.owner_player_id = Some(1);
        obj.set_ai_state(
            crate::game_logic::AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    let mut ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
    let order = AIWorkOrder::new("AmericaInfantryRanger".into(), 1, 100);
    ai.team_queue.push_back(AITeamQueue::new(
        "USA_RangerSquad".into(),
        vec![order],
        false,
        0,
    ));
    ai.team_queue[0].team_id = inactive_team(&logic, "USA_RangerSquad");
    ai.process_team_queue(&mut logic, 0.0);
    let team = ai.team_queue.front().expect("queued team");
    assert_eq!(team.work_orders[0].num_completed, 1);
    assert_eq!(team.work_orders[0].observed_unit_ids, vec![existing]);
    assert!(
        team.work_orders[0].factory_id.is_none(),
        "recruited unit must not also startTraining"
    );
    let dest_id = team.team_id.unwrap();
    assert_eq!(
        logic
            .host_object(existing)
            .map(|o| o.identity.team_instance_name.as_str()),
        Some("USA_RangerSquad"),
        "C++ queueUnits setTeam onto dest instance immediately"
    );
    let members = logic
        .team_factory
        .lock()
        .expect("world team factory")
        .instances()
        .find_by_id(dest_id)
        .and_then(|arc| arc.read().ok().map(|tg| tg.get_members().to_vec()))
        .unwrap_or_default();
    assert!(
        members.contains(&existing.0),
        "leftover dest instance must list the recruited unit"
    );
}

#[test]
fn queue_units_skips_disabled_held_units() {
    // C++ Team::tryToRecruit DISABLED_HELD (Team.cpp:2353-2356).
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 50_000;
    logic.add_player(player);
    let mut ranger = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(crate::game_logic::KindOf::Infantry);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);

    let existing = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("held ranger");
    let frame = logic.timing.frame;
    if let Some(obj) = logic.host_object_mut(existing) {
        obj.owner_player_id = Some(1);
        obj.status.disabled.held = true;
        obj.set_ai_state(
            crate::game_logic::AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    let order = AIWorkOrder::new("AmericaInfantryRanger".into(), 1, 100);
    ai.team_queue.push_back(AITeamQueue::new(
        "USA_RangerSquad".into(),
        vec![order],
        false,
        0,
    ));
    ai.process_team_queue(&mut logic, 0.0);
    let team = ai.team_queue.front().expect("queued team");
    assert_eq!(
        team.work_orders[0].num_completed, 0,
        "DISABLED_HELD unit must not be recruited"
    );
    assert!(team.work_orders[0].observed_unit_ids.is_empty());
}

#[test]
fn try_to_recruit_takes_structures_and_contained() {
    // C++ Team::tryToRecruit has no Structure skip and no contained-by skip.
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 50_000;
    logic.add_player(player);
    let mut pad_t = crate::game_logic::ThingTemplate::new("AmericaWarFactory");
    pad_t.add_kind_of(crate::game_logic::KindOf::Structure);
    logic.definitions.templates.insert("AmericaWarFactory".into(), pad_t);
    let mut ranger_t = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
    ranger_t.add_kind_of(crate::game_logic::KindOf::Infantry);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger_t);

    let pad = logic
        .create_object("AmericaWarFactory", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .expect("pad");
    let frame = logic.timing.frame;
    if let Some(obj) = logic.host_object_mut(pad) {
        obj.owner_player_id = Some(1);
        obj.set_ai_state(
            crate::game_logic::AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    let order = AIWorkOrder::new("AmericaWarFactory".into(), 1, 100);
    ai.team_queue.push_back(AITeamQueue::new(
        "USA_FactoryTeam".into(),
        vec![order],
        false,
        0,
    ));
    ai.process_team_queue(&mut logic, 0.0);
    let team = ai.team_queue.front().expect("queued factory team");
    assert_eq!(
        team.work_orders[0].num_completed, 1,
        "matching structure template must be recruitable"
    );
    assert_eq!(team.work_orders[0].observed_unit_ids, vec![pad]);

    let garrisoned = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("garrisoned");
    let frame = logic.timing.frame;
    if let Some(obj) = logic.host_object_mut(garrisoned) {
        obj.owner_player_id = Some(1);
        obj.transit.contained_by = Some(crate::game_logic::ObjectId(99));
        obj.set_ai_state(
            crate::game_logic::AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    let order = AIWorkOrder::new("AmericaInfantryRanger".into(), 1, 100);
    ai.team_queue.push_back(AITeamQueue::new(
        "USA_RangerSquad".into(),
        vec![order],
        false,
        0,
    ));
    ai.process_team_queue(&mut logic, 0.0);
    let team = ai.team_queue.front().expect("queued ranger team");
    assert_eq!(
        team.work_orders[0].num_completed, 1,
        "contained (not HELD) matching unit must be recruitable"
    );
    assert_eq!(team.work_orders[0].observed_unit_ids, vec![garrisoned]);
}

fn w21_ranger_logic() -> (crate::game_logic::GameLogic, crate::game_logic::ObjectId) {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 50_000;
    logic.add_player(player);
    let mut ranger = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(crate::game_logic::KindOf::Infantry);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let existing = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("ranger");
    let frame = logic.timing.frame;
    if let Some(obj) = logic.host_object_mut(existing) {
        obj.owner_player_id = Some(1);
        obj.set_ai_state(
            crate::game_logic::AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    (logic, existing)
}

/// Queueing a team creates its inactive instance, which then collects the units.
fn inactive_team(logic: &crate::game_logic::GameLogic, name: &str) -> Option<u32> {
    use crate::game_logic::TeamFactoryFixture as _;
    let team = crate::lock_factory(&logic.team_factory).create_inactive_team(name)?;
    Some(crate::read_or_recover(&team).get_id())
}

fn w21_enqueue_and_recruit(logic: &mut crate::game_logic::GameLogic, dest: &str) -> u32 {
    let mut ai = ai_for_world(logic, 1, Team::USA, AIDifficulty::Medium);
    let order = AIWorkOrder::new("AmericaInfantryRanger".into(), 1, 100);
    ai.team_queue
        .push_back(AITeamQueue::new(dest.into(), vec![order], false, 0));
    ai.team_queue[0].team_id = inactive_team(logic, dest);
    ai.process_team_queue(logic, 0.0);
    ai.team_queue.front().unwrap().work_orders[0].num_completed
}

#[test]
fn try_to_recruit_skips_inactive_higher_priority_and_unrecruitable() {
    // C++ Team::tryToRecruit isActive / productionPriority / isRecruitable.
    let (mut logic, existing) = w21_ranger_logic();
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        let mut dest = generals_sim::team::TeamPrototype::new("W21_DestHigh".into());
        dest.set_production_priority(50);
        tf.replace_team_prototype(dest);
        let mut src = generals_sim::team::TeamPrototype::new("W21_InactiveSrc".into());
        src.set_production_priority(0);
        src.set_ai_recruitable(true);
        tf.replace_team_prototype(src);
        if let Some(team) = tf.create_inactive_team("W21_InactiveSrc") {
            if let Ok(mut tg) = team.write() {
                tg.add_member(existing.0);
            }
        }
    }
    if let Some(obj) = logic.host_object_mut(existing) {
        obj.identity.team_instance_name = "W21_InactiveSrc".into();
    }
    assert_eq!(
        w21_enqueue_and_recruit(&mut logic, "W21_DestHigh"),
        0,
        "must not steal from a still-building team"
    );

    let (mut logic, existing) = w21_ranger_logic();
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        let mut dest = generals_sim::team::TeamPrototype::new("W21_DestLow".into());
        dest.set_production_priority(10);
        tf.replace_team_prototype(dest);
        let mut src = generals_sim::team::TeamPrototype::new("W21_HighPriSrc".into());
        src.set_production_priority(50);
        src.set_ai_recruitable(true);
        tf.replace_team_prototype(src);
        if let Some(team) = tf.create_team("W21_HighPriSrc") {
            if let Ok(mut tg) = team.write() {
                tg.add_member(existing.0);
            }
        }
    }
    if let Some(obj) = logic.host_object_mut(existing) {
        obj.identity.team_instance_name = "W21_HighPriSrc".into();
    }
    assert_eq!(
        w21_enqueue_and_recruit(&mut logic, "W21_DestLow"),
        0,
        "must not steal from equal-or-higher priority"
    );

    let (mut logic, existing) = w21_ranger_logic();
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        let mut dest = generals_sim::team::TeamPrototype::new("W21_DestRecruit".into());
        dest.set_production_priority(50);
        tf.replace_team_prototype(dest);
        let mut src = generals_sim::team::TeamPrototype::new("W21_NoRecruitSrc".into());
        src.set_production_priority(0);
        src.set_ai_recruitable(false);
        tf.replace_team_prototype(src);
        if let Some(team) = tf.create_team("W21_NoRecruitSrc") {
            if let Ok(mut tg) = team.write() {
                tg.add_member(existing.0);
            }
        }
    }
    if let Some(obj) = logic.host_object_mut(existing) {
        obj.identity.team_instance_name = "W21_NoRecruitSrc".into();
    }
    assert_eq!(
        w21_enqueue_and_recruit(&mut logic, "W21_DestRecruit"),
        0,
        "must not steal from a non-recruitable team"
    );

    let (mut logic, existing) = w21_ranger_logic();
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        let mut dest = generals_sim::team::TeamPrototype::new("W21_DestUnitFlag".into());
        dest.set_production_priority(50);
        tf.replace_team_prototype(dest);
    }
    if let Some(obj) = logic.host_object_mut(existing) {
        obj.orders.is_recruitable = false;
    }
    assert_eq!(
        w21_enqueue_and_recruit(&mut logic, "W21_DestUnitFlag"),
        0,
        "must not recruit a unit with isRecruitable=false"
    );
}

fn slice41_recruitment_world(
    source_ai_recruitable: bool,
) -> (crate::game_logic::GameLogic, crate::game_logic::ObjectId, u32) {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 50_000;
    logic.add_player(player);
    let mut ranger = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(crate::game_logic::KindOf::Infantry);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let unit = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("recruitable ranger");
    let source_team_id = {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        let mut dest = generals_sim::team::TeamPrototype::new("Slice41_Dest".into());
        dest.set_production_priority(50);
        tf.replace_team_prototype(dest);
        let mut src = generals_sim::team::TeamPrototype::new("Slice41_Source".into());
        src.set_production_priority(0);
        src.set_ai_recruitable(source_ai_recruitable);
        tf.replace_team_prototype(src);
        let team = tf.create_team("Slice41_Source").expect("source team");
        let id = team.read().expect("source team read").get_id();
        team.write().expect("source team write").add_member(unit.0);
        id
    };
    let frame = logic.timing.frame;
    if let Some(obj) = logic.host_object_mut(unit) {
        obj.owner_player_id = Some(1);
        obj.identity.team_instance_name = "Slice41_Source".into();
        obj.identity.team_instance_id = Some(source_team_id);
        obj.set_ai_state(
            crate::game_logic::AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    (logic, unit, source_team_id)
}

fn slice41_try_recruit(logic: &crate::game_logic::GameLogic) -> Option<crate::game_logic::ObjectId> {
    let ai = ai_for_world(logic, 1, Team::USA, AIDifficulty::Medium);
    let ai_data = AiDataView::from_world(logic);
    ai.try_to_recruit(
        logic,
        "Slice41_Dest",
        "AmericaInfantryRanger",
        Vec3::ZERO,
        Some(1_000.0),
        &ai_data,
    )
}

#[test]
fn recruitment_uses_receiving_team_facts_for_same_id_instances() {
    let (recruitable_world, recruitable_unit, recruitable_team_id) =
        slice41_recruitment_world(true);
    let (blocked_world, blocked_unit, blocked_team_id) = slice41_recruitment_world(false);

    assert_eq!(recruitable_unit, blocked_unit);
    assert_eq!(recruitable_team_id, blocked_team_id);
    assert_eq!(
        slice41_try_recruit(&recruitable_world),
        Some(recruitable_unit),
        "the receiving world whose same-ID source team is AI-recruitable must recruit"
    );
    assert_eq!(
        slice41_try_recruit(&blocked_world),
        None,
        "the peer world must not leak the other world's recruitability fact"
    );
}

#[test]
fn try_to_recruit_ranks_xy_not_host_3d() {
    // C++ Team.cpp:2357-2370 / leftover team_members.rs:241-264: leftover XY only.
    // Home leftover Z=80 → host Y=80. Ground unit at leftover XY=10 is nearer
    // than a same-height unit at leftover XY=50; 3D host length_squared flips it.
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 50_000;
    logic.add_player(player);
    let mut ranger = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(crate::game_logic::KindOf::Infantry);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        let mut dest = generals_sim::team::TeamPrototype::new("HQ_1T0_Dest".into());
        dest.set_production_priority(50);
        dest.set_home_location(glam::Vec3::new(0.0, 0.0, 80.0));
        tf.replace_team_prototype(dest);
    }

    let closer_xy = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("leftover-XY nearer ranger");
    let frame = logic.timing.frame;
    if let Some(obj) = logic.host_object_mut(closer_xy) {
        obj.owner_player_id = Some(1);
        obj.set_ai_state(
            crate::game_logic::AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let farther_xy = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            Vec3::new(50.0, 80.0, 0.0),
        )
        .expect("leftover-XY farther ranger");
    if let Some(obj) = logic.host_object_mut(farther_xy) {
        obj.owner_player_id = Some(1);
        obj.set_ai_state(
            crate::game_logic::AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    let mut ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
    let order = AIWorkOrder::new("AmericaInfantryRanger".into(), 1, 100);
    ai.team_queue.push_back(AITeamQueue::new(
        "HQ_1T0_Dest".into(),
        vec![order],
        false,
        0,
    ));
    ai.process_team_queue(&mut logic, 0.0);
    let team = ai.team_queue.front().expect("queued team");
    assert_eq!(
        team.work_orders[0].observed_unit_ids,
        vec![closer_xy],
        "must rank leftover XY, not host 3D that includes leftover Z/up"
    );
    assert_ne!(
        team.work_orders[0].observed_unit_ids,
        vec![farther_xy],
        "same-height leftover-XY-farther unit must lose to leftover-XY nearer"
    );
}

#[test]
fn recruit_waiting_work_orders_joins_destination_team_instance() {
    // C++ queueUnits: unit->setTeam(team->m_team) immediately on recruit.
    let (mut logic, existing) = w21_ranger_logic();
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        let mut dest = generals_sim::team::TeamPrototype::new("HQ_6_RecruitDest".into());
        dest.set_production_priority(50);
        tf.replace_team_prototype(dest);
    }
    assert_eq!(
        w21_enqueue_and_recruit(&mut logic, "HQ_6_RecruitDest"),
        1,
        "default-team ranger must be recruited"
    );
    let obj = logic.host_object(existing).expect("recruited ranger");
    assert_eq!(
        obj.identity.team_instance_name, "HQ_6_RecruitDest",
        "recruited unit must join dest team_instance_name during build"
    );
    let members: Vec<u32> = logic
        .team_factory
        .lock()
        .expect("world team factory")
        .instances()
        .snapshot_for_prototype("HQ_6_RecruitDest")
        .into_iter()
        .flat_map(|arc| {
            arc.read()
                .ok()
                .map(|tg| tg.get_members().to_vec())
                .unwrap_or_default()
        })
        .collect();
    assert!(
        members.contains(&existing.0),
        "leftover dest instance must gain the recruited member"
    );
}
