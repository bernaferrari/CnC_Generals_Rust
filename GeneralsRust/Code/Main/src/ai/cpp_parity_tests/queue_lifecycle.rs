use crate::game_logic::TeamFactoryFixture as _;
use super::*;

#[test]
fn check_queued_teams_zero_idle_frames_never_expires() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut proto = generals_sim::team::TeamPrototype::new("HQ_80_Never".into());
    proto.set_initial_idle_frames(0);
    logic
        .team_factory
        .lock()
        .expect("team factory")
        .replace_team_prototype(proto);
    let mut ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
    let mut order = AIWorkOrder::new("AmericaInfantryRanger".into(), 2, 100);
    order.num_completed = 0;
    ai.team_queue.push_back(AITeamQueue::new(
        "HQ_80_Never".into(),
        vec![order],
        false,
        0,
    ));
    ai.check_queued_teams(&mut logic, 999.0);
    assert_eq!(
        ai.team_queue.len(),
        1,
        "InitialIdleFrames < 1 is unlimited; team must not expire"
    );
    assert!(ai.team_ready_queue.is_empty());
}

#[test]
fn check_queued_teams_disbands_expired_incomplete_team() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::USA,
        "USA AI",
        false,
    ));
    let mut ranger_t = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
    ranger_t.add_kind_of(crate::game_logic::KindOf::Infantry);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger_t);
    let ranger = logic
        .create_object_for_player("AmericaInfantryRanger", 1, Vec3::ZERO)
        .expect("ranger");
    let inst_id = {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        let mut proto = generals_sim::team::TeamPrototype::new("HQ_9_Disband".into());
        proto.set_initial_idle_frames(30);
        tf.replace_team_prototype(proto);
        let team = tf.create_inactive_team("HQ_9_Disband").expect("raising squad");
        Some(team.read().unwrap().get_id())
    };

    let mut ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
    // A name alone leaves the new recruit registered with its default squad.
    ai.assign_host_unit_to_team(&mut logic, ranger, inst_id, "HQ_9_Disband");
    assert_eq!(logic.host_object(ranger).unwrap().identity.team_instance_id, inst_id);
    let mut order = AIWorkOrder::new("AmericaInfantryRanger".into(), 2, 100);
    order.num_completed = 0;
    order.observed_unit_ids.push(ranger);
    let mut q = AITeamQueue::new("HQ_9_Disband".into(), vec![order], false, 0);
    q.team_id = inst_id;
    ai.team_queue.push_back(q);

    ai.check_queued_teams(&mut logic, 2.0);
    assert!(
        ai.team_queue.is_empty() && ai.team_ready_queue.is_empty(),
        "expired team below minimum must disband"
    );
    let default = logic.default_host_team_instance_name(Some(1), Team::USA);
    assert_eq!(
        logic
            .host_object(ranger)
            .map(|o| o.identity.team_instance_name.clone())
            .unwrap_or_default(),
        default,
        "disband must transfer recruits to the default team"
    );
    assert!(
        ai.team_instance_gone(inst_id),
        "non-singleton leftover instance must be deleted on disband"
    );
}
