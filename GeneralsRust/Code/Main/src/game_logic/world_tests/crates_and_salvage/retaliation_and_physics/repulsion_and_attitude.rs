use crate::game_logic::TeamFactoryFixture as _;
use super::*;

#[test]
fn drones_do_not_trigger_or_join_retaliation() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "P0", true));
    logic.set_logical_retaliation_mode(0, true);
    // Victim is drone → shouldRetaliateAgainstAggressor false
    let mut vt = ThingTemplate::new("DroneV");
    vt.add_kind_of(KindOf::Drone);
    vt.add_kind_of(KindOf::Vehicle);
    let vid = ObjectId(4421);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.set_position(glam::Vec3::ZERO);
        o
    });
    let mut et = ThingTemplate::new("EnD");
    et.add_kind_of(KindOf::Infantry);
    let eid = ObjectId(4422);
    logic.objects.insert(eid, {
        let mut o = Object::new(et, eid, Team::GLA);
        o.set_position(glam::Vec3::new(30.0, 0.0, 0.0));
        o
    });
    assert!(!logic.should_retaliate_against_aggressor(vid, eid));
}

#[test]
fn damaged_can_be_repulsed_sets_temporary_repulsor() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.set_enable_repulsors(true);
    let mut t = ThingTemplate::new("CivDmg");
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::CanBeRepulsed);
    let id = ObjectId(4301);
    let mut o = Object::new(t, id, Team::Neutral);
    o.active_body_ledger.health.current = 100.0;
    o.active_body_ledger.health.maximum = 100.0;
    logic.objects.insert(id, o);
    let destroyed = logic
        .apply_owned_damage(
            id,
            10.0,
            None,
            crate::game_logic::combat::DamageType::Bullet,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            None,
            &crate::game_logic::object::DamageHitContext::default(),
        )
        .unwrap()
        .expect("receiving Body")
        .destroyed;
    assert!(!destroyed);
    {
        let o = &logic.objects[&id];
        assert!(o.status.repulsor, "damaged civ must flag REPULSOR");
        assert_eq!(o.motion.blocking.repulsor_until_frame, 60);
    }
    // Helper clear after 2 seconds (countdown).
    if let Some(o) = logic.objects.get_mut(&id) {
        for _ in 0..59 {
            o.tick_repulsor_status(0);
        }
        assert!(o.status.repulsor);
        assert_eq!(o.motion.blocking.repulsor_until_frame, 1);
        o.tick_repulsor_status(0);
        assert!(!o.status.repulsor);
        assert_eq!(o.motion.blocking.repulsor_until_frame, 0);
    }
}

#[test]
fn damaged_repulsor_disabled_when_enable_off() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut t = ThingTemplate::new("CivOff");
    t.add_kind_of(KindOf::CanBeRepulsed);
    let id = ObjectId(4302);
    let mut o = Object::new(t, id, Team::Neutral);
    o.active_body_ledger.health.current = 50.0;
    o.active_body_ledger.health.maximum = 50.0;
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let _ = o.take_damage(5.0, 0, &mut health_events);
    assert!(!o.status.repulsor);
}

#[test]
fn set_unit_repulsor_status_flag() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("RepA");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(4201);
    logic.objects.insert(id, Object::new(t, id, Team::USA));
    assert!(!logic.objects[&id].status.repulsor);
    assert!(logic.set_unit_repulsor(id, true));
    assert!(logic.objects[&id].status.repulsor);
    assert!(logic.set_unit_repulsor(id, false));
    assert!(!logic.objects[&id].status.repulsor);
}

#[test]
fn find_closest_repulsor_respects_enable_flag() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut ct = ThingTemplate::new("CivR");
    ct.add_kind_of(KindOf::Infantry);
    ct.add_kind_of(KindOf::CanBeRepulsed);
    let cid = ObjectId(4210);
    let mut civ = Object::new(ct, cid, Team::Neutral);
    civ.sensors.vision.vision_range = 200.0;
    logic.objects.insert(cid, civ);

    let mut et = ThingTemplate::new("EnemyR");
    et.add_kind_of(KindOf::Infantry);
    et.add_kind_of(KindOf::Attackable);
    let eid = ObjectId(4211);
    let mut enemy = Object::new(et, eid, Team::GLA);
    enemy.set_position(glam::Vec3::new(50.0, 0.0, 0.0));
    enemy.set_status_repulsor(true);
    logic.objects.insert(eid, enemy);

    // Disabled by default (C++ m_enableRepulsors = false).
    assert!(logic.find_closest_repulsor(cid, 300.0).is_none());
    logic.set_enable_repulsors(true);
    let found = logic.find_closest_repulsor(cid, 300.0);
    assert_eq!(found.map(|(id, _)| id), Some(eid));
    // Out of range
    assert!(logic.find_closest_repulsor(cid, 10.0).is_none());
}

#[test]
fn try_idle_repulse_flees_flagged_repulsor() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.set_enable_repulsors(true);

    let mut ct = ThingTemplate::new("CivFlee");
    ct.add_kind_of(KindOf::Infantry);
    ct.add_kind_of(KindOf::CanBeRepulsed);
    let cid = ObjectId(4220);
    let mut civ = Object::new(ct, cid, Team::Neutral);
    civ.sensors.vision.vision_range = 200.0;
    civ.set_ai_state(
        AIState::Idle,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    // Ensure can_move
    civ.movement.max_speed = 5.0;
    logic.objects.insert(cid, civ);

    let mut et = ThingTemplate::new("ThreatR");
    et.add_kind_of(KindOf::Infantry);
    let eid = ObjectId(4221);
    let mut enemy = Object::new(et, eid, Team::China);
    enemy.set_position(glam::Vec3::new(40.0, 0.0, 0.0));
    enemy.set_status_repulsor(true);
    logic.objects.insert(eid, enemy);

    assert!(logic.try_idle_repulse(cid));
    let civ = &logic.objects[&cid];
    assert_eq!(civ.motion.movement_yield.move_away_from, Some(eid));
    assert!(civ.motion.movement_yield.move_away_frames > 0);
    assert!(civ.orders.is_panicking, "flee must set MODELCONDITION_PANICKING");
    // INIZH Locomotor.ini PanicHumanLocomotor Speed = 25 (patched ";30").
    assert!(
        (civ.movement.max_speed - 25.0).abs() < 0.05,
        "flee must swap PanicHumanLocomotor speed, got {}",
        civ.movement.max_speed
    );
}

#[test]
fn start_new_game_applies_retail_enable_repulsors() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    assert!(
        !logic.rules.enable_repulsors,
        "C++ TAiData ctor default is false until AIData.ini"
    );
    let mut definitions = game_engine::common::ini::AIData::default();
    definitions.enable_repulsors = true; // authored Default/AIData.ini Yes
    logic.set_ai_definition_base(definitions);
    logic.admit_object_ini_sources(std::iter::empty()).unwrap();
    logic.start_new_game(GameMode::Skirmish).unwrap();
    assert!(
        logic.rules.enable_repulsors,
        "retail Default/AIData.ini EnableRepulsors=Yes on live start_new_game"
    );

    let mut t = ThingTemplate::new("CivLivePanic");
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::CanBeRepulsed);
    let id = ObjectId(4303);
    let mut o = Object::new(t, id, Team::Neutral);
    o.active_body_ledger.health.current = 100.0;
    o.active_body_ledger.health.maximum = 100.0;
    logic.objects.insert(id, o);
    let destroyed = logic
        .apply_owned_damage(
            id,
            10.0,
            None,
            crate::game_logic::combat::DamageType::Bullet,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            None,
            &crate::game_logic::object::DamageHitContext::default(),
        )
        .unwrap()
        .expect("receiving Body")
        .destroyed;
    assert!(!destroyed);
    assert!(
        logic.objects[&id].status.repulsor,
        "damaged CAN_BE_REPULSED must flag REPULSOR when live EnableRepulsors is on"
    );
}

#[test]
fn apply_aidata_enable_repulsors_honors_owned_ini_no() {
    let mut logic = GameLogic::new();
    let mut definitions = game_engine::common::ini::AIData::default();
    definitions.enable_repulsors = false;
    logic.set_ai_definition_base(definitions);
    logic.apply_aidata_enable_repulsors();
    assert!(
        !logic.rules.enable_repulsors,
        "owned EnableRepulsors=No controls the driving world"
    );
}

#[test]
fn set_team_repulsor_applies_to_members() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    for i in 0..2u32 {
        let name = format!("TR{i}");
        let mut t = ThingTemplate::new(&name);
        t.add_kind_of(KindOf::Infantry);
        let id = ObjectId(4230 + i);
        logic.objects.insert(id, Object::new(t, id, Team::GLA));
    }
    let n = logic.set_team_repulsor_by_name("GLA", true);
    assert_eq!(n, 2);
    assert!(logic.objects[&ObjectId(4230)].status.repulsor);
    assert!(logic.objects[&ObjectId(4231)].status.repulsor);
}

#[test]
fn team_panic_swaps_panic_locomotor_set() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("GLAInfantryRebel");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(4240);
    let mut obj = Object::new(t, id, Team::GLA);
    obj.movement.max_speed = 20.0;
    logic.objects.insert(id, obj);
    assert_eq!(logic.set_team_panic_by_name("GLA"), 1);
    let u = &logic.objects[&id];
    assert!(u.orders.is_panicking);
    // INIZH Locomotor.ini PanicHumanLocomotor Speed = 25 (patched ";30").
    assert!(
        (u.movement.max_speed - 25.0).abs() < 0.05,
        "TeamPanic must install PanicHumanLocomotor, got {}",
        u.movement.max_speed
    );
}

#[test]
fn named_unit_panic_is_not_a_noop() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("Civilian");
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::CanBeRepulsed);
    let id = ObjectId(4241);
    let mut obj = Object::new(t, id, Team::Neutral);
    obj.identity.name = "CivA".to_string();
    obj.movement.max_speed = 20.0;
    logic.objects.insert(id, obj);
    assert!(logic.set_named_unit_panic("CivA"));
    let u = &logic.objects[&id];
    assert!(u.orders.is_panicking);
    // INIZH Locomotor.ini PanicHumanLocomotor Speed = 25 (patched ";30").
    assert!((u.movement.max_speed - 25.0).abs() < 0.05);
}

#[test]
fn set_team_attitude_applies_to_all_members() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(1, Team::China, "AI", false));
    for i in 0..3u32 {
        let name = format!("Ta{i}");
        let mut t = ThingTemplate::new(&name);
        t.add_kind_of(KindOf::Infantry);
        let id = ObjectId(3100 + i);
        let mut o = Object::new(t, id, Team::China);
        o.owner_player_id = Some(1);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 40.0,
                ..Default::default()
            },
        );
        logic.objects.insert(id, o);
    }
    // USA control
    let mut t = ThingTemplate::new("UsaCtrl");
    t.add_kind_of(KindOf::Infantry);
    logic.objects.insert(ObjectId(3199), {
        let mut o = Object::new(t, ObjectId(3199), Team::USA);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 40.0,
                ..Default::default()
            },
        );
        o
    });
    let n = logic.set_team_attitude_by_name("China", "SLEEP");
    assert_eq!(n, 3);
    assert_eq!(logic.objects[&ObjectId(3100)].orders.ai_attitude, -2);
    assert_eq!(logic.objects[&ObjectId(3101)].orders.ai_attitude, -2);
    assert_eq!(logic.objects[&ObjectId(3199)].orders.ai_attitude, 0);
    assert!(!logic.mood_allows_attack(ObjectId(3100)));
    assert!(logic.mood_allows_attack(ObjectId(3199)));
}

#[test]
fn scripted_team_attitude_uses_the_admitted_team_instance() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    use generals_sim::scripting::program::{Parameter, ParameterType, ScriptAction, ScriptActionType};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "America", true));
    let mut template = ThingTemplate::new("Hero");
    template.add_kind_of(KindOf::Infantry);
    template.set_health(100.0);
    logic.definitions.templates.insert("Hero".into(), template);
    let id = logic.create_object_for_player("Hero", 1, glam::Vec3::ZERO).unwrap();
    let team = logic.host_object(id).unwrap().identity.team_instance_name.clone();
    let mut action = ScriptAction::new(ScriptActionType::TeamSetAttitude);
    action.add_parameter(Parameter::with_string(ParameterType::Team, team)).unwrap();
    action.add_parameter(Parameter::with_int(ParameterType::AiMood, 2)).unwrap();
    logic.execute_owned_script_action_for_test(&action);

    assert_eq!(logic.host_object(id).unwrap().orders.ai_attitude, 2);
    assert_eq!(logic.ai_group_members_of(id).unwrap(), [id]);
}

#[test]
fn resolve_host_team_name_covers_cpp_aliases() {
    assert_eq!(
        GameLogic::resolve_host_team_name("teamAmerica"),
        Some(crate::game_logic::Team::USA)
    );
    assert_eq!(
        GameLogic::resolve_host_team_name("America"),
        Some(crate::game_logic::Team::USA)
    );
    assert_eq!(
        GameLogic::resolve_host_team_name("GLA"),
        Some(crate::game_logic::Team::GLA)
    );
    assert_eq!(
        GameLogic::resolve_host_team_name("teamChina"),
        Some(crate::game_logic::Team::China)
    );
    assert!(GameLogic::resolve_host_team_name("nope").is_none());
}

#[test]
fn inherit_uses_named_team_proto_not_faction() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use game_engine::common::well_known_keys::key_team_aggressiveness;
    use game_engine::common::ascii_string::AsciiString;
    use game_engine::common::dict::Dict;
    let mut logic = GameLogic::new();

    {
        let mut factory = logic.team_factory.lock().expect("own TeamFactory");
        let mut named = Dict::new();
        named.set_int(key_team_aggressiveness(), 2);
        let _ = factory.init_team(
            AsciiString::from("AmericaTeamRangersInherit"),
            AsciiString::from("PlyrAmerica"),
            false,
            Some(&named),
        );
        // Faction protos as Sleep so a USA/America lookup would apply -2.
        let mut faction = Dict::new();
        faction.set_int(key_team_aggressiveness(), -2);
        let _ = factory.init_team(
            AsciiString::from("America"),
            AsciiString::from("PlyrAmerica"),
            true,
            Some(&faction),
        );
        let _ = factory.init_team(
            AsciiString::from("USA"),
            AsciiString::from("PlyrAmerica"),
            true,
            Some(&faction),
        );
    }

    let mut t = ThingTemplate::new("AmericaRangerNamedAtt");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(4101);
    let mut o = Object::new(t, id, Team::USA);
    o.identity.team_instance_name = "AmericaTeamRangersInherit".into();
    logic.objects.insert(id, o);

    logic.inherit_team_ai_defaults(id);
    assert_eq!(
        logic.objects[&id].orders.ai_attitude, 2,
        "named team proto Aggressive must win over faction Sleep"
    );

    logic.set_unit_attitude(id, -1);
    logic.inherit_team_ai_defaults(id);
    assert_eq!(
        logic.objects[&id].orders.ai_attitude, -1,
        "re-inherit must not clobber scripted attitude"
    );

    if let Some(obj) = logic.objects.get_mut(&id) {
        obj.set_team_with_factory(Team::USA, &logic.team_factory, &mut logic.events.ownership_events);
    }
    assert_eq!(
        logic.objects[&id].orders.ai_attitude, 2,
        "C++ setTeam reapplies named team proto attitude"
    );
}

#[test]
fn create_inherits_authored_team_attack_priority_profile() {
    // C++ Object.cpp:442-448 reads AttackPriorityName from the
    // named Team prototype before onObjectCreated callbacks — never invents
    // a faction-default priority set.
    use crate::game_logic::{
        AttackPriorityInfo, KindOf, Object, ObjectId, Team, ThingTemplate,
    };
    use game_engine::common::well_known_keys::key_team_aggressiveness;
    use game_engine::common::ascii_string::AsciiString;
    use game_engine::common::dict::Dict;

    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::USA,
        "PlyrAmerica",
        true,
    ));
    {
        let mut factory = logic.team_factory.lock().expect("own TeamFactory");
        let mut named = Dict::new();
        named.set_int(key_team_aggressiveness(), 0);
        let _ = factory.init_team(
            AsciiString::from("AmericaTeamPrioInherit"),
            AsciiString::from("PlyrAmerica"),
            false,
            Some(&named),
        );
        assert!(factory.set_team_prototype_attack_priority_name(
            "AmericaTeamPrioInherit",
            "AuthoredHuntPrio",
        ));
    }
    logic.register_attack_priority_set(AttackPriorityInfo::named("AuthoredHuntPrio"));

    let mut t = ThingTemplate::new("AmericaRangerPrioInherit");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(4102);
    let mut o = Object::new(t, id, Team::USA);
    o.identity.team_instance_name = "AmericaTeamPrioInherit".into();
    logic.objects.insert(id, o);

    logic.inherit_team_ai_defaults(id);
    assert_eq!(
        logic.objects[&id].orders.attack_priority_set.as_deref(),
        Some("AuthoredHuntPrio"),
        "named team proto AttackPriorityName must win; no invented faction default"
    );
}

#[test]
fn set_unit_attitude_affects_mood_matrix() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(1, Team::China, "AI", false));
    let mut t = ThingTemplate::new("AttA");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(2901);
    logic.objects.insert(id, {
        let mut o = Object::new(t, id, Team::China);
        o.owner_player_id = Some(1);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 50.0,
                ..Default::default()
            },
        );
        o
    });
    assert!(logic.set_unit_attitude(id, GameLogic::parse_attitude_token("SLEEP")));
    assert!(!logic.mood_allows_attack(id));
    assert!(logic.set_unit_attitude(id, GameLogic::parse_attitude_token("AGGRESSIVE")));
    assert!(logic.mood_allows_attack(id));
    assert_eq!(logic.objects[&id].orders.ai_attitude, 2);
}
