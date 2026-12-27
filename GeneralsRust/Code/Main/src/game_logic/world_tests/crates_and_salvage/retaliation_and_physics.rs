//! Behavior suite extracted from `crates_and_salvage`.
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
    o.health.current = 100.0;
    o.health.maximum = 100.0;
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
        assert_eq!(o.repulsor_until_frame, 60);
    }
    // Helper clear after 2 seconds (countdown).
    if let Some(o) = logic.objects.get_mut(&id) {
        for _ in 0..59 {
            o.tick_repulsor_status(0);
        }
        assert!(o.status.repulsor);
        assert_eq!(o.repulsor_until_frame, 1);
        o.tick_repulsor_status(0);
        assert!(!o.status.repulsor);
        assert_eq!(o.repulsor_until_frame, 0);
    }
}

#[test]
fn damaged_repulsor_disabled_when_enable_off() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut t = ThingTemplate::new("CivOff");
    t.add_kind_of(KindOf::CanBeRepulsed);
    let id = ObjectId(4302);
    let mut o = Object::new(t, id, Team::Neutral);
    o.health.current = 50.0;
    o.health.maximum = 50.0;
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
    civ.vision_range = 200.0;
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
    civ.vision_range = 200.0;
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
    assert_eq!(civ.movement_yield.move_away_from, Some(eid));
    assert!(civ.movement_yield.move_away_frames > 0);
    assert!(civ.is_panicking, "flee must set MODELCONDITION_PANICKING");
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
        !logic.enable_repulsors,
        "C++ TAiData ctor default is false until AIData.ini"
    );
    let mut definitions = game_engine::common::ini::AIData::default();
    definitions.enable_repulsors = true; // authored Default/AIData.ini Yes
    logic.set_ai_definition_base(definitions);
    logic.admit_object_ini_sources(std::iter::empty()).unwrap();
    logic.start_new_game(GameMode::Skirmish).unwrap();
    assert!(
        logic.enable_repulsors,
        "retail Default/AIData.ini EnableRepulsors=Yes on live start_new_game"
    );

    let mut t = ThingTemplate::new("CivLivePanic");
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::CanBeRepulsed);
    let id = ObjectId(4303);
    let mut o = Object::new(t, id, Team::Neutral);
    o.health.current = 100.0;
    o.health.maximum = 100.0;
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
        !logic.enable_repulsors,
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
    assert!(u.is_panicking);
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
    obj.name = "CivA".to_string();
    obj.movement.max_speed = 20.0;
    logic.objects.insert(id, obj);
    assert!(logic.set_named_unit_panic("CivA"));
    let u = &logic.objects[&id];
    assert!(u.is_panicking);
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
    assert_eq!(logic.objects[&ObjectId(3100)].ai_attitude, -2);
    assert_eq!(logic.objects[&ObjectId(3101)].ai_attitude, -2);
    assert_eq!(logic.objects[&ObjectId(3199)].ai_attitude, 0);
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
    logic.templates.insert("Hero".into(), template);
    let id = logic.create_object_for_player("Hero", 1, glam::Vec3::ZERO).unwrap();
    let team = logic.host_object(id).unwrap().team_instance_name.clone();
    let mut action = ScriptAction::new(ScriptActionType::TeamSetAttitude);
    action.add_parameter(Parameter::with_string(ParameterType::Team, team)).unwrap();
    action.add_parameter(Parameter::with_int(ParameterType::AiMood, 2)).unwrap();
    logic.execute_owned_script_action_for_test(&action);

    assert_eq!(logic.host_object(id).unwrap().ai_attitude, 2);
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
    o.team_instance_name = "AmericaTeamRangersInherit".into();
    logic.objects.insert(id, o);

    logic.inherit_team_ai_defaults(id);
    assert_eq!(
        logic.objects[&id].ai_attitude, 2,
        "named team proto Aggressive must win over faction Sleep"
    );

    logic.set_unit_attitude(id, -1);
    logic.inherit_team_ai_defaults(id);
    assert_eq!(
        logic.objects[&id].ai_attitude, -1,
        "re-inherit must not clobber scripted attitude"
    );

    if let Some(obj) = logic.objects.get_mut(&id) {
        obj.set_team_with_factory(Team::USA, &logic.team_factory, &mut logic.ownership_events);
    }
    assert_eq!(
        logic.objects[&id].ai_attitude, 2,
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
    o.team_instance_name = "AmericaTeamPrioInherit".into();
    logic.objects.insert(id, o);

    logic.inherit_team_ai_defaults(id);
    assert_eq!(
        logic.objects[&id].attack_priority_set.as_deref(),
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
    assert_eq!(logic.objects[&id].ai_attitude, 2);
}

#[test]
fn apply_attack_priority_set_to_team_members() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut info = AttackPriorityInfo::named("TeamHunt");
    logic.register_attack_priority_set(info);
    for i in 0..3u32 {
        let name = format!("Mem{i}");
        let mut t = ThingTemplate::new(&name);
        t.add_kind_of(KindOf::Infantry);
        let id = ObjectId(2910 + i);
        logic.objects.insert(id, Object::new(t, id, Team::GLA));
    }
    // USA unit should not be touched.
    let mut t = ThingTemplate::new("UsaX");
    t.add_kind_of(KindOf::Infantry);
    logic
        .objects
        .insert(ObjectId(2999), Object::new(t, ObjectId(2999), Team::USA));
    let n = logic.apply_attack_priority_set_to_team(Team::GLA, Some("TeamHunt"));
    assert_eq!(n, 3);
    assert_eq!(
        logic.objects[&ObjectId(2910)]
            .attack_priority_set
            .as_deref(),
        Some("TeamHunt")
    );
    assert!(logic.objects[&ObjectId(2999)].attack_priority_set.is_none());
}

#[test]
fn parse_attitude_token_covers_cpp_names() {
    assert_eq!(GameLogic::parse_attitude_token("sleep"), -2);
    assert_eq!(GameLogic::parse_attitude_token("Passive"), -1);
    assert_eq!(GameLogic::parse_attitude_token("normal"), 0);
    assert_eq!(GameLogic::parse_attitude_token("ALERT"), 1);
    assert_eq!(GameLogic::parse_attitude_token("defensive"), 1);
    assert_eq!(GameLogic::parse_attitude_token("aggressive"), 2);
}

#[test]
fn script_priority_set_applies_to_unit_via_host_api() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut info = AttackPriorityInfo::named("ScriptHunt");
    info.default_priority = 1;
    info.set_priority("PriorityTarget", 80);
    logic.register_attack_priority_set(info);

    let mut at = ThingTemplate::new("ScriptHunter");
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(2801);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::China);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 300.0,
                can_target_ground: true,
                damage: 5.0,
                ..Default::default()
            },
        );
        o
    });
    // C++ NamedApplyAttackPrioritySet residual via host setter.
    logic.set_unit_attack_priority_set(aid, Some("ScriptHunt"));
    assert_eq!(
        logic.objects[&aid].attack_priority_set.as_deref(),
        Some("ScriptHunt")
    );

    let mut lt = ThingTemplate::new("Filler");
    lt.add_kind_of(KindOf::Infantry);
    lt.add_kind_of(KindOf::Attackable);
    let lid = ObjectId(2802);
    logic.objects.insert(lid, {
        let mut o = Object::new(lt, lid, Team::GLA);
        o.set_position(Vec3::new(30.0, 0.0, 0.0));
        o
    });
    let mut ht = ThingTemplate::new("PriorityTarget");
    ht.add_kind_of(KindOf::Infantry);
    ht.add_kind_of(KindOf::Attackable);
    let hid = ObjectId(2803);
    logic.objects.insert(hid, {
        let mut o = Object::new(ht, hid, Team::GLA);
        o.set_position(Vec3::new(100.0, 0.0, 0.0));
        o
    });
    assert_eq!(
        logic.find_closest_enemy(aid, 400.0, find_enemy_flags::CAN_ATTACK),
        Some(hid)
    );
    // Clear set → closest wins.
    logic.set_unit_attack_priority_set(aid, None);
    assert_eq!(
        logic.find_closest_enemy(aid, 400.0, find_enemy_flags::CAN_ATTACK),
        Some(lid)
    );
}

#[test]
fn set_default_and_kind_priority() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use game_engine::common::thing::thing_factory::get_thing_factory;

    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "attack_priority_fixture.ini".to_owned(),
        "Object TankX\n KindOf = VEHICLE\nEnd\nObject SpecInf\n KindOf = INFANTRY\nEnd\n"
            .to_owned(),
    )])
    .unwrap();
    let factory = content.module_content().compatibility_template_view();
    let mut logic = GameLogic::new();
    logic.with_own_services_mut(|world| {
        *get_thing_factory().unwrap() = Some(factory);
        world
            .with_owned_script_engine(|engine, world| {
                assert!(engine.set_priority_default("KindSet", 2));
                assert!(engine.set_priority_thing("KindSet", "SpecInf", 10));
                assert!(engine.set_priority_kind(
                    "KindSet",
                    generals_sim::kind_of::classic::KindOf::Vehicle,
                    40,
                ));
                let row = engine.shared_attack_info("KindSet").unwrap();
                assert_eq!(row.get_priority_for_template("Unknown"), 2);
                assert_eq!(row.get_priority_for_template("SpecInf"), 10);
                world.publish_attack_priority(row);
            })
            .unwrap();
    });
    let mut vt = ThingTemplate::new("TankX");
    vt.add_kind_of(KindOf::Vehicle);
    vt.add_kind_of(KindOf::Attackable);
    let vid = ObjectId(2810);
    let v = Object::new(vt, vid, Team::GLA);
    let pinfo = logic.combat_priorities.get("kindset").unwrap();
    assert_eq!(logic.attack_priority_for_target(pinfo, &v), 40);
}

#[test]
fn attack_priority_info_template_lookup() {
    let mut info = AttackPriorityInfo::named("TestSet");
    info.default_priority = 1;
    info.set_priority("AmericaRanger", 50);
    assert_eq!(info.get_priority_for_template("AmericaRanger"), 50);
    assert_eq!(info.get_priority_for_template("Other"), 1);
    assert_eq!(info.get_priority_for_template("americaranger"), 50);

    info.set_priority("americaranger", -8);
    assert_eq!(info.get_priority_for_template("AmericaRanger"), 50);
    assert_eq!(info.get_priority_for_template("americaranger"), -8);
    assert_eq!(info.get_priority_for_template("AMERICARANGER"), 50);
}

#[test]
fn find_closest_enemy_uses_attack_priority() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut info = AttackPriorityInfo::named("Hunt");
    info.default_priority = 1;
    info.set_priority("HighValue", 100);
    info.set_priority("LowValue", 5);
    logic.register_attack_priority_set(info);

    let mut at = ThingTemplate::new("Hunter");
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(2701);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::China);
        o.set_position(Vec3::ZERO);
        o.attack_priority_set = Some("Hunt".into());
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 500.0,
                can_target_ground: true,
                damage: 5.0,
                ..Default::default()
            },
        );
        o
    });
    // Low value close
    let mut lt = ThingTemplate::new("LowValue");
    lt.add_kind_of(KindOf::Infantry);
    lt.add_kind_of(KindOf::Attackable);
    let lid = ObjectId(2702);
    logic.objects.insert(lid, {
        let mut o = Object::new(lt, lid, Team::GLA);
        o.set_position(Vec3::new(40.0, 0.0, 0.0));
        o
    });
    // High value farther
    let mut ht = ThingTemplate::new("HighValue");
    ht.add_kind_of(KindOf::Infantry);
    ht.add_kind_of(KindOf::Attackable);
    let hid = ObjectId(2703);
    logic.objects.insert(hid, {
        let mut o = Object::new(ht, hid, Team::GLA);
        o.set_position(Vec3::new(120.0, 0.0, 0.0));
        o
    });
    let found = logic.find_closest_enemy(aid, 400.0, find_enemy_flags::CAN_ATTACK);
    assert_eq!(
        found,
        Some(hid),
        "higher priority should win despite distance"
    );
}

#[test]
fn find_closest_enemy_skips_zero_priority() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut info = AttackPriorityInfo::named("Zero");
    info.default_priority = 0; // never attack default
    info.set_priority("Allowed", 10);
    logic.register_attack_priority_set(info);

    let mut at = ThingTemplate::new("Hunter2");
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(2704);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::China);
        o.set_position(Vec3::ZERO);
        o.attack_priority_set = Some("Zero".into());
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 200.0,
                can_target_ground: true,
                damage: 5.0,
                ..Default::default()
            },
        );
        o
    });
    let mut zt = ThingTemplate::new("Forbidden");
    zt.add_kind_of(KindOf::Infantry);
    zt.add_kind_of(KindOf::Attackable);
    let zid = ObjectId(2705);
    logic.objects.insert(zid, {
        let mut o = Object::new(zt, zid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o
    });
    let mut ok_t = ThingTemplate::new("Allowed");
    ok_t.add_kind_of(KindOf::Infantry);
    ok_t.add_kind_of(KindOf::Attackable);
    let okid = ObjectId(2706);
    logic.objects.insert(okid, {
        let mut o = Object::new(ok_t, okid, Team::GLA);
        o.set_position(Vec3::new(80.0, 0.0, 0.0));
        o
    });
    assert_eq!(
        logic.find_closest_enemy(aid, 200.0, find_enemy_flags::CAN_ATTACK),
        Some(okid)
    );
}

#[test]
fn find_closest_enemy_skips_pure_buildings_by_default() {
    use crate::game_logic::{KindOf, Object, ObjectId, ObjectType, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("FceA");
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(2601);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::China);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 200.0,
                can_target_ground: true,
                damage: 5.0,
                ..Default::default()
            },
        );
        o
    });
    // Pure building (no weapon) nearby.
    let mut bt = ThingTemplate::new("FceB");
    bt.add_kind_of(KindOf::Structure);
    bt.add_kind_of(KindOf::Attackable);
    let bid = ObjectId(2602);
    logic.objects.insert(bid, {
        let mut o = Object::new(bt, bid, Team::GLA);
        o.object_type = ObjectType::Building;
        o.set_position(Vec3::new(30.0, 0.0, 0.0));
        o
    });
    // Infantry farther.
    let mut it = ThingTemplate::new("FceI");
    it.add_kind_of(KindOf::Infantry);
    it.add_kind_of(KindOf::Attackable);
    let iid = ObjectId(2603);
    logic.objects.insert(iid, {
        let mut o = Object::new(it, iid, Team::GLA);
        o.set_position(Vec3::new(80.0, 0.0, 0.0));
        o
    });
    let found = logic.find_closest_enemy(aid, 200.0, find_enemy_flags::CAN_ATTACK);
    assert_eq!(found, Some(iid));
    // With ATTACK_BUILDINGS, building wins as closer.
    let found_b = logic.find_closest_enemy(
        aid,
        200.0,
        find_enemy_flags::CAN_ATTACK | find_enemy_flags::ATTACK_BUILDINGS,
    );
    assert_eq!(found_b, Some(bid));
}

#[test]
fn find_closest_enemy_within_attack_range_flag() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("FceA2");
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(2604);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::China);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 40.0,
                can_target_ground: true,
                damage: 5.0,
                ..Default::default()
            },
        );
        o
    });
    let mut et = ThingTemplate::new("FceE2");
    et.add_kind_of(KindOf::Infantry);
    et.add_kind_of(KindOf::Attackable);
    let eid = ObjectId(2605);
    logic.objects.insert(eid, {
        let mut o = Object::new(et, eid, Team::GLA);
        o.set_position(Vec3::new(100.0, 0.0, 0.0)); // outside weapon range
        o
    });
    assert!(
        logic
            .find_closest_enemy(
                aid,
                200.0,
                find_enemy_flags::CAN_ATTACK | find_enemy_flags::WITHIN_ATTACK_RANGE,
            )
            .is_none()
    );
    // Without WITHIN_ATTACK_RANGE, still found (PossibleAfterMoving).
    assert_eq!(
        logic.find_closest_enemy(aid, 200.0, find_enemy_flags::CAN_ATTACK),
        Some(eid)
    );
}

#[test]
fn find_closest_enemy_rejects_unable_attacker() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("FceA3");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(2606);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::China);
        o.set_position(Vec3::ZERO);
        // no weapon → cannot attack
        o
    });
    let mut et = ThingTemplate::new("FceE3");
    et.add_kind_of(KindOf::Infantry);
    et.add_kind_of(KindOf::Attackable);
    let eid = ObjectId(2607);
    logic.objects.insert(eid, {
        let mut o = Object::new(et, eid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o
    });
    assert!(
        logic
            .find_closest_enemy(aid, 100.0, find_enemy_flags::CAN_ATTACK)
            .is_none()
    );
}

#[test]
fn get_next_mood_target_finds_nearby_enemy() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    // C++ TAiData defaults these factors to zero until AIData is loaded;
    // retail AIData authors 1.333 outer range and 1.5 aggressive range.
    logic.set_ai_definition_base(game_engine::common::ini::AIData {
        guard_inner_modifier_ai: 1.1,
        guard_outer_modifier_ai: 1.333,
        aggressive_range_modifier: 1.5,
        ..Default::default()
    });
    // AIUpdate.cpp:4287-4325 requires an AI controlling player for mood bits.
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::China,
        "MoodAI",
        false,
    ));
    logic.frame = 100;
    let mut at = ThingTemplate::new("MoodT1");
    // C++ AI.cpp:780-790: adjusted vision requires an authored AI interface.
    at.set_authored_ai_update_interface(Some(true));
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(2501);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::China);
        o.owner_player_id = Some(1);
        o.set_position(Vec3::ZERO);
        // C++ AIUpdate.cpp:4484-4490 — calledDuringIdle acquisition requires
        // AIUpdateModuleData::m_autoAcquireEnemiesWhenIdle & AAS_Idle; the C++
        // module default is 0 (AIUpdate.cpp:64), so the fixture opts in.
        o.auto_acquire_idle_bits =
            game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE;
        o.ai_attitude = 0; // Normal
        o.vision_range = 200.0;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 80.0,
                damage: 10.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("MoodT2");
    vt.add_kind_of(KindOf::Infantry);
    vt.add_kind_of(KindOf::Attackable);
    let vid = ObjectId(2502);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(50.0, 0.0, 0.0));
        o
    });
    assert!(logic.adjusted_vision_range_for_mood(aid) > 0.0);
    let t = logic.get_next_mood_target(aid, true, true);
    assert_eq!(t, Some(vid));
    // Rate limit: immediate second call should be None.
    assert!(logic.get_next_mood_target(aid, true, true).is_none());
}

#[test]
fn get_next_mood_target_sleep_returns_none() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    // C++ TAiData defaults these factors to zero until AIData is loaded;
    // retail AIData authors 1.333 outer range and 1.5 aggressive range.
    logic.set_ai_definition_base(game_engine::common::ini::AIData {
        guard_inner_modifier_ai: 1.1,
        guard_outer_modifier_ai: 1.333,
        aggressive_range_modifier: 1.5,
        ..Default::default()
    });
    // AIUpdate.cpp:4287-4325 requires an AI controlling player for mood bits.
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::China,
        "MoodAI",
        false,
    ));
    let mut at = ThingTemplate::new("MoodS");
    // C++ AI.cpp:780-790: adjusted vision requires an authored AI interface.
    at.set_authored_ai_update_interface(Some(true));
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(2503);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::China);
        o.owner_player_id = Some(1);
        o.set_position(Vec3::ZERO);
        o.set_ai_attitude_i8(-2);
        o.auto_acquire_idle_bits =
            game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE;
        o.vision_range = 200.0;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 80.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("MoodSE");
    vt.add_kind_of(KindOf::Infantry);
    vt.add_kind_of(KindOf::Attackable);
    let vid = ObjectId(2504);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o
    });
    assert_eq!(logic.objects[&aid].owner_player_id, Some(1));
    assert_eq!(logic.adjusted_vision_range_for_mood(aid), 0.0);
    assert!(logic.get_next_mood_target(aid, true, true).is_none());
}

#[test]
fn get_next_mood_target_passive_uses_last_damage_source() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    // C++ TAiData defaults these factors to zero until AIData is loaded;
    // retail AIData authors 1.333 outer range and 1.5 aggressive range.
    logic.set_ai_definition_base(game_engine::common::ini::AIData {
        guard_inner_modifier_ai: 1.1,
        guard_outer_modifier_ai: 1.333,
        aggressive_range_modifier: 1.5,
        ..Default::default()
    });
    // AIUpdate.cpp:4287-4325 requires an AI controlling player for mood bits.
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::China,
        "MoodAI",
        false,
    ));
    logic.frame = 50;
    let mut at = ThingTemplate::new("MoodP");
    // C++ AI.cpp:780-790: adjusted vision requires an authored AI interface.
    at.set_authored_ai_update_interface(Some(true));
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(2505);
    let enemy = ObjectId(2506);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::China);
        o.owner_player_id = Some(1);
        o.set_position(Vec3::ZERO);
        o.ai_attitude = -1; // Passive
        o.last_damage_source = Some(enemy);
        o.vision_range = 200.0;
        // C++ AIUpdate.cpp:4484-4490 — calledDuringIdle requires AAS_Idle
        // (module default 0, AIUpdate.cpp:64); passive mood still passes
        // through this gate before the last-damage-source branch.
        o.auto_acquire_idle_bits =
            game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                damage: 5.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("MoodPE");
    vt.add_kind_of(KindOf::Infantry);
    vt.add_kind_of(KindOf::Attackable);
    logic.objects.insert(enemy, {
        let mut o = Object::new(vt, enemy, Team::GLA);
        o.set_position(Vec3::new(30.0, 0.0, 0.0));
        o
    });
    assert!(logic.adjusted_vision_range_for_mood(aid) > 0.0);
    assert_eq!(logic.get_next_mood_target(aid, true, true), Some(enemy));
}

#[test]
fn try_mood_auto_acquire_enters_attack() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    // C++ TAiData defaults these factors to zero until AIData is loaded;
    // retail AIData authors 1.333 outer range and 1.5 aggressive range.
    logic.set_ai_definition_base(game_engine::common::ini::AIData {
        guard_inner_modifier_ai: 1.1,
        guard_outer_modifier_ai: 1.333,
        aggressive_range_modifier: 1.5,
        ..Default::default()
    });
    // AIUpdate.cpp:4287-4325 requires an AI controlling player for mood bits.
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::China,
        "MoodAI",
        false,
    ));
    logic.frame = 10;
    let mut at = ThingTemplate::new("MoodAc");
    // C++ AI.cpp:780-790: adjusted vision requires an authored AI interface.
    at.set_authored_ai_update_interface(Some(true));
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(2507);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::China);
        o.owner_player_id = Some(1);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        o.set_ai_state(
            AIState::Idle,
            10,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.ai_attitude = 2; // Aggressive
        o.vision_range = 200.0;
        o.next_mood_check_time = 0;
        // C++ AIIdleState::update → getNextMoodTarget(TRUE, TRUE) is gated on
        // AAS_Idle (AIUpdate.cpp:4484-4490; module default 0, AIUpdate.cpp:64).
        o.auto_acquire_idle_bits =
            game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                damage: 10.0,
                can_target_ground: true,
                reload_time: 1.0,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o
    });
    let mut vt = ThingTemplate::new("MoodAcE");
    vt.add_kind_of(KindOf::Infantry);
    vt.add_kind_of(KindOf::Attackable);
    let vid = ObjectId(2508);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(40.0, 0.0, 0.0));
        o
    });
    assert!(logic.adjusted_vision_range_for_mood(aid) > 0.0);
    let got = logic.try_mood_auto_acquire(aid);
    assert_eq!(got, Some(vid));
    assert_eq!(logic.objects[&aid].target, Some(vid));
    assert!(logic.objects[&aid].status.attacking);
}

#[test]
fn transfer_attack_retargets_attackers() {
    use crate::game_logic::object::TurretSubState;
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut mk = |id: u32, team| {
        let name = format!("T{id}");
        let mut t = ThingTemplate::new(&name);
        t.add_kind_of(KindOf::Infantry);
        let mut o = Object::new(t, ObjectId(id), team);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 50.0,
                ..Default::default()
            },
        );
        o
    };
    let from = ObjectId(2401);
    let to = ObjectId(2402);
    let atk = ObjectId(2403);
    logic.objects.insert(from, mk(2401, Team::GLA));
    logic.objects.insert(to, mk(2402, Team::GLA));
    logic.objects.insert(atk, {
        let mut o = mk(2403, Team::USA);
        o.target = Some(from);
        o.set_ai_state(
            AIState::Attacking,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.turret_ai.turret_enabled = true;
        o.turret_ai.turret_target_id = Some(from);
        o.turret_ai.turret_substate = TurretSubState::Aim;
        o
    });
    let n = logic.transfer_attack(from, to);
    assert!(n >= 1);
    assert_eq!(logic.objects[&atk].target, Some(to));
    assert_eq!(logic.objects[&atk].turret_ai.turret_target_id, Some(to));
}

#[test]
fn mood_matrix_sleep_blocks_attack() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(1, Team::USA, "AI", false));
    let mut t = ThingTemplate::new("MoodA");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(2410);
    logic.objects.insert(id, {
        let mut o = Object::new(t, id, Team::USA);
        o.owner_player_id = Some(1);
        o.ai_attitude = -2; // Sleep
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 50.0,
                ..Default::default()
            },
        );
        o
    });
    let adj = logic.get_mood_matrix_action_adjustment(id, MoodMatrixAction::Attack);
    assert_eq!(
        adj & mood_action_adjust::ACTION_TO_IDLE,
        mood_action_adjust::ACTION_TO_IDLE
    );
    assert!(!logic.mood_allows_attack(id));
    // A human controlling player is exempt from mood restrictions.
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Human", true));
    logic.objects.get_mut(&id).unwrap().owner_player_id = Some(0);
    assert!(logic.mood_allows_attack(id));
}

#[test]
fn mood_matrix_aggressive_move_to_attack_move() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(1, Team::GLA, "AI", false));
    let mut t = ThingTemplate::new("MoodB");
    t.add_kind_of(KindOf::Vehicle);
    let id = ObjectId(2411);
    logic.objects.insert(id, {
        let mut o = Object::new(t, id, Team::GLA);
        o.owner_player_id = Some(1);
        o.ai_attitude = 2; // Aggressive
        o
    });
    let adj = logic.get_mood_matrix_action_adjustment(id, MoodMatrixAction::Move);
    assert_eq!(
        adj & mood_action_adjust::ACTION_TO_ATTACK_MOVE,
        mood_action_adjust::ACTION_TO_ATTACK_MOVE
    );
    assert_eq!(
        adj & mood_action_adjust::AFFECT_RANGE_AGGRESSIVE,
        mood_action_adjust::AFFECT_RANGE_AGGRESSIVE
    );
}

/// C++ AIAttackState::onEnter (AIStates.cpp:5477-5479): sleep mood returns
/// STATE_SUCCESS without attacking, not failure.
#[test]
fn attack_state_enter_succeeds_without_attacking_when_sleep_mood() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    // AIUpdate.cpp:4287-4325: only an AI controlling player carries mood bits.
    logic.add_player(crate::game_logic::Player::new(1, Team::USA, "SleepAI", false));
    let mut at = ThingTemplate::new("SleepA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(2412);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.owner_player_id = Some(1);
        o.set_ai_attitude_i8(-2);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 50.0,
                damage: 10.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("SleepV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2413);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o
    });
    assert_eq!(
        logic.attack_state_enter(aid, vid),
        AttackMachineResult::Success
    );
    assert_eq!(logic.objects[&aid].target, None, "sleep mood never targets");
}

#[test]
fn able_to_attack_possible_in_range_enemy() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AtaA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(2301);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                damage: 10.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("AtaV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2302);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o
    });
    let r = logic.get_able_to_attack_specific_object(aid, vid, AbleToAttackType::NewTarget, false);
    assert_eq!(r, CanAttackResult::Possible);
}

#[test]
fn jarmen_rifle_mode_has_no_vehicle_attack_cursor() {
    use crate::game_logic::{
        AbleToAttackType, CanAttackResult, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon,
    };
    use crate::fixture_content::FixtureWeapon;
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut jt = ThingTemplate::new("GLAInfantryJarmenKell");
    jt.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Hero)
        .add_kind_of(KindOf::Attackable)
        .set_primary_weapon_name("GLAJarmenKellRifle")
        .set_secondary_weapon_name("GLAJarmenKellVehiclePilotSniperRifle");
    let jid = ObjectId(2321);
    logic.objects.insert(jid, {
        let mut o = Object::new(jt, jid, Team::GLA);
        o.set_position(Vec3::ZERO);
        // Retail Jarmen Kell: SNIPER rifle PRIMARY, KILL_PILOT SECONDARY.
        crate::fixture_content::arm(
            &mut o,
            &[
                FixtureWeapon::new("GLAJarmenKellRifle")
                    .damage(180.0)
                    .range(225.0)
                    .damage_type("SNIPER"),
                FixtureWeapon::new("GLAJarmenKellVehiclePilotSniperRifle")
                    .damage(1.0)
                    .range(225.0)
                    .damage_type("KILL_PILOT"),
            ],
        );
        o.active_weapon_slot = 0;
        o
    });
    let mut tank_t = ThingTemplate::new("GLATankScorpion");
    tank_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable)
        .set_health(400.0);
    let tid = ObjectId(2322);
    logic.objects.insert(tid, {
        let mut o = Object::new(tank_t, tid, Team::USA);
        o.set_position(Vec3::new(40.0, 0.0, 0.0));
        o
    });
    let r = logic.get_able_to_use_weapon_against_target(
        jid,
        Some(tid),
        None,
        AbleToAttackType::NewTarget,
    );
    assert_eq!(
        r,
        CanAttackResult::InvalidShot,
        "rifle-mode Jarmen must not get a tank cursor via KILLPILOT"
    );

    logic.objects.get_mut(&jid).unwrap().weapon_lock_type =
        crate::game_logic::WeaponLockType::LockedPermanently;
    logic.objects.get_mut(&jid).unwrap().weapon_lock_slot = 1;
    let r_snipe = logic.get_able_to_use_weapon_against_target(
        jid,
        Some(tid),
        None,
        AbleToAttackType::NewTarget,
    );
    assert!(
        matches!(
            r_snipe,
            CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
        ),
        "snipe-mode lock must still allow the vehicle cursor, got {r_snipe:?}"
    );
}

#[test]
fn player_attack_command_uses_weaponset_target_legality_before_stamping_target() {
    use crate::game_logic::{
        KindOf, Object, ObjectId, Team, ThingTemplate, Weapon, WeaponLockType,
    };
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let attacker_id = ObjectId(2310);
    let mut attacker_template = ThingTemplate::new("PlayerAttackMaskSource");
    attacker_template.add_kind_of(KindOf::Infantry);
    logic.objects.insert(attacker_id, {
        let mut attacker = Object::new(attacker_template, attacker_id, Team::USA);
        attacker.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut attacker,
            crate::game_logic::Weapon {
                range: 100.0,
                damage: 10.0,
                can_target_ground: true,
                can_target_air: false,
                ..Default::default()
            },
        );
        attacker
    });

    let target_id = ObjectId(2311);
    let mut target_template = ThingTemplate::new("PlayerAttackMaskTarget");
    target_template
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Unattackable);
    logic.objects.insert(target_id, {
        let mut target = Object::new(target_template, target_id, Team::GLA);
        target.set_position(Vec3::new(10.0, 0.0, 0.0));
        target
    });

    // The command boundary, not just AI target acquisition, must reject a
    // target C++ marks UNATTACKABLE. Force attack cannot override it either.
    assert!(
        !logic
            .unit_command_attack(attacker_id, target_id)
            .expect("valid attack command fixture")
    );
    assert!(
        !logic
            .unit_command_force_attack(attacker_id, target_id)
            .unwrap()
    );
    assert_eq!(logic.objects[&attacker_id].target, None);

    let target = logic.objects.get_mut(&target_id).unwrap();
    target.template_mut().kind_of.remove(&KindOf::Unattackable);
    target.template_mut().add_kind_of(KindOf::Projectile);

    // A hand-authored ground-only weapon is not silently promoted to
    // AntiProjectile by the command route.
    assert!(
        !logic
            .unit_command_attack(attacker_id, target_id)
            .expect("valid attack command fixture")
    );
    assert_eq!(logic.objects[&attacker_id].target, None);

    let target = logic.objects.get_mut(&target_id).unwrap();
    target.template_mut().kind_of.remove(&KindOf::Projectile);
    assert!(
        logic
            .unit_command_attack(attacker_id, target_id)
            .expect("valid attack command fixture")
    );
    assert_eq!(logic.objects[&attacker_id].target, Some(target_id));

    // Literal C++ chain for a locked mismatched slot: admission aggregates
    // the set-wide anti-mask (m_totalAntiMask, WeaponSet.cpp:670) and
    // estimates damage with no per-slot anti-mask gate (:698-712), so even a
    // locked air-only PRIMARY is admitted against a ground target. The
    // per-slot gate exists only in chooseBestWeaponForTarget (:839), which
    // returns TRUE by fiat when a weapon is locked (:782-783). No firing-path
    // anti-mask check exists anywhere in C++: weapon locks trust INI authors
    // not to author mismatched configurations.
    let attacker = logic.objects.get_mut(&attacker_id).unwrap();
    attacker.clear_target(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
    // Re-author the set: air-only PRIMARY, ground SECONDARY.
    crate::fixture_content::arm_with_slot_stats(
        attacker,
        [
            Some(Weapon {
                range: 100.0,
                damage: 10.0,
                can_target_ground: false,
                can_target_air: true,
                ..Default::default()
            }),
            Some(Weapon {
                range: 100.0,
                damage: 10.0,
                can_target_ground: true,
                can_target_air: false,
                ..Default::default()
            }),
            None,
        ],
    );
    assert!(attacker.set_weapon_lock(0, WeaponLockType::LockedPermanently));
    let _ = attacker;
    // Per the literal C++ chain documented above, the locked mismatched
    // attack is ADMITTED at the command boundary and the target is stamped.
    assert!(
        logic
            .unit_command_attack(attacker_id, target_id)
            .expect("valid attack command fixture")
    );
    assert_eq!(logic.objects[&attacker_id].target, Some(target_id));
    logic
        .objects
        .get_mut(&attacker_id)
        .unwrap()
        .clear_target(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
    logic
        .objects
        .get_mut(&attacker_id)
        .unwrap()
        .release_weapon_lock(WeaponLockType::LockedPermanently);
    assert!(
        logic
            .unit_command_attack(attacker_id, target_id)
            .expect("valid attack command fixture")
    );
}

#[test]
fn host_direct_attack_authority_does_not_bypass_weaponset_target_legality() {
    use crate::game_logic::{KindOf, Object, ObjectId, Player, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));

    let attacker_id = ObjectId(2330);
    let mut attacker_template = ThingTemplate::new("HostAttackMaskSource");
    attacker_template.add_kind_of(KindOf::Infantry);
    logic.objects.insert(attacker_id, {
        let mut object = Object::new(attacker_template, attacker_id, Team::USA);
        object.set_position(Vec3::ZERO);
        // C++ commands only reach units whose controlling player issued them
        // (command_attack filters selection by owner_player_id).
        object.owner_player_id = Some(0);
        crate::fixture_content::arm_with_stats(
            &mut object,
            crate::game_logic::Weapon {
                range: 100.0,
                damage: 10.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        object
    });

    let target_id = ObjectId(2331);
    let mut target_template = ThingTemplate::new("HostAttackMaskTarget");
    target_template
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Unattackable);
    logic.objects.insert(target_id, {
        let mut object = Object::new(target_template, target_id, Team::GLA);
        object.set_position(Vec3::new(10.0, 0.0, 0.0));
        object
    });
    logic
        .players
        .get_mut(&0)
        .expect("local player")
        .selected_objects
        .push(attacker_id);

    // `host_command_attack` reaches this `command_attack` authority, rather
    // than the unit-command helper.  It must still reject the C++ victim
    // override before setting any target/path state.
    logic.command_attack(0, target_id);
    assert_eq!(logic.objects[&attacker_id].target, None);

    logic
        .objects
        .get_mut(&target_id)
        .expect("target")
        .template_mut()
        .kind_of
        .remove(&KindOf::Unattackable);
    logic.command_attack(0, target_id);
    assert_eq!(logic.objects[&attacker_id].target, Some(target_id));
}

#[test]
fn able_to_attack_after_moving_when_oor() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AtaA2");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(2303);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.movement.max_speed = 10.0;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 30.0,
                damage: 10.0,
                can_target_ground: true,
                can_target_air: true,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("AtaV2");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2304);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(200.0, 0.0, 0.0));
        o
    });
    let r = logic.get_able_to_attack_specific_object(aid, vid, AbleToAttackType::NewTarget, false);
    assert_eq!(r, CanAttackResult::PossibleAfterMoving);
}

#[test]
fn able_to_attack_rejects_self() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AtaA3");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(2305);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 50.0,
                ..Default::default()
            },
        );
        o
    });
    let r = logic.get_able_to_attack_specific_object(aid, aid, AbleToAttackType::NewTarget, false);
    assert_eq!(r, CanAttackResult::NotPossible);
}

#[test]
fn able_to_attack_stealth_blocks_unless_force() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AtaA4");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(2306);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(glam::Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 50.0,
                damage: 10.0,
                can_target_ground: true,
                can_target_air: true,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("AtaV4");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2307);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(glam::Vec3::new(10.0, 0.0, 0.0));
        o.set_status_stealthed(true);
        o.set_status_detected(false);
        o
    });
    assert_eq!(
        logic.get_able_to_attack_specific_object(aid, vid, AbleToAttackType::NewTarget, false),
        CanAttackResult::NotPossible
    );
    // Force + same owner not required — force still blocked by stealth unless
    // IGNORING_STEALTH or disguised. C++ force alone does not ignore stealth
    // for normal units.
    assert_eq!(
        logic.get_able_to_attack_specific_object(aid, vid, AbleToAttackType::NewTargetForced, true),
        CanAttackResult::NotPossible
    );
    logic.objects.get_mut(&aid).unwrap().status.ignoring_stealth = true;
    assert_eq!(
        logic.get_able_to_attack_specific_object(aid, vid, AbleToAttackType::NewTarget, false),
        CanAttackResult::Possible
    );
}

#[test]
fn able_to_attack_uses_disguised_target_apparent_team_before_real_owner() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let attacker_id = ObjectId(2314);
    let mut attacker_template = ThingTemplate::new("DisguiseTargetAttacker");
    attacker_template.add_kind_of(KindOf::Infantry);
    logic.objects.insert(attacker_id, {
        let mut attacker = Object::new(attacker_template, attacker_id, Team::USA);
        attacker.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut attacker,
            crate::game_logic::Weapon {
                range: 100.0,
                damage: 10.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        attacker
    });

    let victim_id = ObjectId(2315);
    let mut victim_template = ThingTemplate::new("DisguisedBombTruck");
    victim_template
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Disguiser);
    logic.objects.insert(victim_id, {
        let mut victim = Object::new(victim_template, victim_id, Team::GLA);
        victim.set_position(Vec3::new(10.0, 0.0, 0.0));
        victim.set_status_stealthed(true);
        victim.set_status_detected(false);
        victim.set_status_disguised(true);
        victim.disguise.shown_team = Some(Team::USA);
        victim
    });

    // C++ WeaponSet uses the disguised controller while the truck is hidden.
    // An ordinary USA order must not target something presented as USA merely
    // because its underlying owner remains GLA.
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            attacker_id,
            victim_id,
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::NotPossible
    );

    // The explicit C++ force-attack disguise exception still permits the
    // order, just as force fire can reveal a bomb truck.
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            attacker_id,
            victim_id,
            AbleToAttackType::NewTargetForced,
            true,
        ),
        CanAttackResult::Possible
    );
}

#[test]
fn cannot_possibly_attack_same_team() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("CpA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(2203);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 50.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("CpV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2204);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o
    });
    // C++ WeaponSet.cpp getAbleToAttackSpecificObject: the non-enemy
    // rejection is explicitly player-command-only — "If scripts or AI order
    // attacks, they don't care about relationships (and fixes broken
    // scripts)". A player-ordered attack on an ally is NOT_POSSIBLE...
    assert!(matches!(
        logic.get_able_to_attack_specific_object(
            aid,
            vid,
            crate::game_logic::AbleToAttackType::NewTarget,
            true,
        ),
        crate::game_logic::CanAttackResult::NotPossible
    ));
    // ...but the AI-command admission of the same ally victim is deliberate
    // C++ leniency. Enemy-only filtering lives in target selection
    // (PartitionFilterLiveMapEnemies / find_closest_enemy), not admission.
    assert!(matches!(
        logic.get_able_to_attack_specific_object(
            aid,
            vid,
            crate::game_logic::AbleToAttackType::NewTarget,
            false,
        ),
        crate::game_logic::CanAttackResult::Possible
            | crate::game_logic::CanAttackResult::PossibleAfterMoving
    ));
    // Forced attacks are admitted for both command sources.
    assert!(!logic.cannot_possibly_attack_object(aid, vid, true)); // force
}

#[test]
fn cannot_possibly_attack_stealthed_undetected() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("StA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(2205);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 50.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("StV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2206);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_status_stealthed(true);
        o.set_status_detected(false);
        o
    });
    assert!(logic.cannot_possibly_attack_object(aid, vid, false));
    logic
        .objects
        .get_mut(&vid)
        .unwrap()
        .set_status_detected(true);
    assert!(!logic.cannot_possibly_attack_object(aid, vid, false));
}

#[test]
fn attack_state_enter_fails_without_legal_weapon() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("NwA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(2207);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        // no weapon
        o
    });
    let mut vt = ThingTemplate::new("NwV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2208);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o
    });
    assert_eq!(
        logic.attack_state_enter(aid, vid),
        AttackMachineResult::Failure
    );
}

#[test]
fn attack_state_machine_aim_to_fire_when_facing() {
    use crate::game_logic::{
        AttackSubState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon,
    };
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AsmA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1601);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 1.0,
                projectile_speed: 200.0,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o
    });
    let mut vt = ThingTemplate::new("AsmV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1602);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o
    });
    assert_eq!(
        logic.attack_state_enter(aid, vid),
        AttackMachineResult::Continue
    );
    assert_eq!(
        logic.objects[&aid].attack_substate(),
        AttackSubState::AimAtTarget
    );
    // Facing target: one tick should promote Aim → Fire.
    let r = logic.tick_attack_state_machine(aid, vid, 10.0, 1, 1.0);
    assert_eq!(r, AttackMachineResult::Continue);
    assert_eq!(
        logic.objects[&aid].attack_substate(),
        AttackSubState::FireWeapon
    );
}

#[test]
fn attack_state_machine_out_of_range_approaches() {
    use crate::game_logic::{
        AttackSubState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon,
    };
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AsmA2");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1603);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 30.0,
                reload_time: 1.0,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o
    });
    let mut vt = ThingTemplate::new("AsmV2");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1604);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(400.0, 0.0, 0.0));
        o
    });
    assert_eq!(
        logic.attack_state_enter(aid, vid),
        AttackMachineResult::Continue
    );
    let r = logic.tick_attack_state_machine(aid, vid, 10.0, 1, 1.0);
    assert_eq!(r, AttackMachineResult::Continue);
    assert_eq!(
        logic.objects[&aid].attack_substate(),
        AttackSubState::ApproachTarget
    );
}

#[test]
fn attack_state_machine_success_when_victim_dies() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AsmA3");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1605);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("AsmV3");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1606);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o
    });
    assert_eq!(
        logic.attack_state_enter(aid, vid),
        AttackMachineResult::Continue
    );
    logic.objects.get_mut(&vid).unwrap().status.destroyed = true;
    let r = logic.tick_attack_state_machine(aid, vid, 10.0, 1, 1.0);
    assert_eq!(r, AttackMachineResult::Success);
}

#[test]
fn attack_state_machine_fire_returns_to_aim() {
    use crate::game_logic::{
        AttackSubState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon,
    };
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AsmA4");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1607);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 1.0,
                projectile_speed: 200.0,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o.set_attack_substate(AttackSubState::FireWeapon);
        o.set_status_firing_weapon(true);
        o
    });
    let mut vt = ThingTemplate::new("AsmV4");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1608);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(15.0, 0.0, 0.0));
        o
    });
    let r = logic.tick_attack_state_machine(aid, vid, 10.0, 1, 1.0);
    assert_eq!(r, AttackMachineResult::Continue);
    assert_eq!(
        logic.objects[&aid].attack_substate(),
        AttackSubState::AimAtTarget
    );
}

#[test]
fn attack_aim_enter_exit_flags() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("AimA");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(1501);
    logic.objects.insert(id, {
        let mut o = Object::new(t, id, Team::USA);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                ..Default::default()
            },
        );
        o
    });
    assert!(logic.attack_aim_at_target_enter(id));
    assert!(logic.objects[&id].status.is_aiming_weapon);
    logic.attack_aim_at_target_exit(id);
    assert!(!logic.objects[&id].status.is_aiming_weapon);
}

#[test]
fn attack_aim_update_success_when_facing() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AimAtk");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1502);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0); // +X
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("AimVic");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1503);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(40.0, 0.0, 0.0)); // along +X
        o
    });
    let r = logic.attack_aim_at_target_update(aid, vid, 1.0);
    assert_eq!(r, AttackAimResult::Success);
}

#[test]
fn attack_aim_update_continues_while_turning() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AimAtk2");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1504);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0); // +X
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 200.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("AimVic2");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1505);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        // Behind shooter — need ~180° turn; small step keeps Continue.
        o.set_position(Vec3::new(-40.0, 0.0, 0.0));
        o
    });
    let r = logic.attack_aim_at_target_update(aid, vid, 0.05); // ~3°
    assert_eq!(r, AttackAimResult::Continue);
    assert!(logic.objects[&aid].status.is_aiming_weapon);
}

#[test]
fn attack_aim_update_uses_object_edge_only_for_held_shooters() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let fixture = || {
        let mut logic = GameLogic::new();
        let mut at = ThingTemplate::new("AimEdgeAtk");
        at.add_kind_of(KindOf::Infantry);
        let aid = ObjectId(1514);
        logic.objects.insert(aid, {
            let mut o = Object::new(at, aid, Team::USA);
            o.set_position(Vec3::ZERO);
            o.set_orientation(0.0);
            crate::fixture_content::arm_with_stats(
                &mut o,
                Weapon {
                    range: 200.0,
                    ..Default::default()
                },
            );
            o
        });
        let mut vt = ThingTemplate::new("AimEdgeVic");
        vt.add_kind_of(KindOf::Infantry);
        vt.geometry_info.major_radius = 10.0;
        vt.geometry_info.minor_radius = 10.0;
        let vid = ObjectId(1515);
        logic.objects.insert(vid, Object::new(vt, vid, Team::GLA));
        (logic, aid, vid)
    };

    let (mut logic, aid, vid) = fixture();
    logic.objects.get_mut(&vid).unwrap().set_position(Vec3::new(-500.0, 0.0, 0.0));
    assert_eq!(
        logic.attack_aim_at_target_update(aid, vid, 0.05),
        AttackAimResult::Continue,
        "mobile attackers keep turning and pursuing even when the victim is out of reach",
    );

    let (mut logic, aid, vid) = fixture();
    logic.objects.get_mut(&aid).unwrap().status.disabled_held = true;
    logic.objects.get_mut(&vid).unwrap().set_position(Vec3::new(-500.0, 0.0, 0.0));
    assert_eq!(
        logic.attack_aim_at_target_update(aid, vid, 0.05),
        AttackAimResult::Failure,
    );

    let (mut logic, aid, vid) = fixture();
    let shooter_radius = logic.objects[&aid].geometry_info().bounding_circle_radius();
    let victim_radius = logic.objects[&vid].geometry_info().bounding_circle_radius();
    assert!(victim_radius > 0.0);
    let edge_position = 200.0 + shooter_radius + victim_radius * 0.5;
    logic.objects.get_mut(&vid).unwrap().set_position(Vec3::new(-edge_position, 0.0, 0.0));
    logic.objects.get_mut(&aid).unwrap().status.disabled_held = true;
    let slot = logic.objects[&aid].selected_weapon_slot().unwrap();
    let victim_pos = logic.objects[&vid].get_position();
    assert!(
        logic.objects[&aid].is_within_attack_range_for_slot_with_solo_set(
            slot,
            &logic.objects[&vid],
            &logic.solo_weapon_bonus_set,
        ),
        "the victim edge is inside the weapon range",
    );
    assert!(
        !logic.objects[&aid].is_within_attack_range_pos_for_slot_with_solo_set(
            slot,
            victim_pos,
            &logic.solo_weapon_bonus_set,
        ),
        "the victim center is outside the weapon range",
    );
    assert_eq!(
        logic.attack_aim_at_target_update(aid, vid, 0.05),
        AttackAimResult::Continue,
    );
}

#[test]
fn attack_aim_update_fails_dead_victim() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AimAtk3");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1506);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("AimVic3");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1507);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.status.destroyed = true;
        o
    });
    let r = logic.attack_aim_at_target_update(aid, vid, 1.0);
    assert_eq!(r, AttackAimResult::Failure);
}

#[test]
fn attack_fire_weapon_enter_exit_flags() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("FireA");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(1401);
    logic.objects.insert(id, {
        let mut o = Object::new(t, id, Team::USA);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                reload_time: 1.0,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o
    });
    assert!(logic.attack_fire_weapon_enter(id));
    assert!(logic.objects[&id].status.is_firing_weapon);
    assert_eq!(logic.objects[&id].ai_state(), AIState::Attacking);
    logic.attack_fire_weapon_exit(id);
    assert!(!logic.objects[&id].status.is_firing_weapon);
}

#[test]
fn attack_fire_weapon_enter_reveals_defector_only_when_prefire_is_due() {
    let mut logic = GameLogic::new();
    let id = ObjectId(1401);
    let mut obj = Object::new(ThingTemplate::new("PreFireDefector"), id, Team::USA);
    obj.begin_undetected_defection(100, 50, true);
    logic.objects.insert(id, obj);

    logic.frame = 100;
    assert!(logic.attack_fire_weapon_enter(id));
    assert!(
        logic.objects[&id].is_undetected_defector(),
        "weaponless entry"
    );
    logic.attack_fire_weapon_exit(id);

    let unit = logic.objects.get_mut(&id).unwrap();
    crate::fixture_content::arm_with_stats(unit, crate::game_logic::Weapon::default());
    let weapon = unit.weapon.as_mut().unwrap();
    weapon.frame_clock_active = true;
    weapon.next_fire_frame = 102;
    assert!(logic.attack_fire_weapon_enter(id));
    assert!(
        logic.objects[&id].is_undetected_defector(),
        "shot is two frames away"
    );
    logic.attack_fire_weapon_exit(id);

    logic.frame = 101;
    assert!(logic.attack_fire_weapon_enter(id));
    assert!(
        !logic.objects[&id].is_undetected_defector(),
        "prefire at frame + 1"
    );
}

#[test]
fn attack_fire_weapon_update_fires_in_range() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("FireAtk");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1402);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 1.0,
                projectile_speed: 200.0,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o.set_weapons_jammed(true);
        o.begin_undetected_defection(0, 50, true);
        o
    });
    let mut vt = ThingTemplate::new("FireVic");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1403);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o
    });
    logic.frame = 10;
    let r = logic.attack_fire_weapon_update(aid, vid, 10.0 / 30.0);
    assert_eq!(r, AttackFireResult::Failure);
    assert!(logic.objects[&aid].is_undetected_defector());

    logic.frame = 11;
    logic
        .objects
        .get_mut(&aid)
        .unwrap()
        .set_weapons_jammed(false);
    let r = logic.attack_fire_weapon_update(aid, vid, 11.0 / 30.0);
    assert_eq!(r, AttackFireResult::Success);
    assert!(logic.objects[&aid].status.is_firing_weapon);
    assert!(!logic.objects[&aid].is_undetected_defector());
}

#[test]
fn attack_fire_weapon_update_fails_dead_victim() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("FireAtk2");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1404);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 1.0,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o
    });
    let mut vt = ThingTemplate::new("FireVic2");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1405);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.status.destroyed = true;
        o
    });
    let r = logic.attack_fire_weapon_update(aid, vid, 10.0);
    assert_eq!(r, AttackFireResult::Failure);
}

#[test]
fn attack_fire_weapon_update_fails_out_of_range() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("FireAtk3");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1406);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 30.0,
                reload_time: 1.0,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o
    });
    let mut vt = ThingTemplate::new("FireVic3");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1407);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(500.0, 0.0, 0.0));
        o
    });
    let r = logic.attack_fire_weapon_update(aid, vid, 10.0);
    assert_eq!(r, AttackFireResult::Failure);
}

#[test]
fn is_within_attack_range_object() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut at = ThingTemplate::new("RngA");
    at.add_kind_of(KindOf::Infantry);
    let mut a = Object::new(at, ObjectId(1301), Team::USA);
    a.set_position(Vec3::ZERO);
    crate::fixture_content::arm_with_stats(
        &mut a,
        crate::game_logic::Weapon {
            range: 50.0,
            min_range: 0.0,
            ..Default::default()
        },
    );
    let mut vt = ThingTemplate::new("RngV");
    vt.add_kind_of(KindOf::Infantry);
    let mut v = Object::new(vt, ObjectId(1302), Team::GLA);
    v.set_position(Vec3::new(40.0, 0.0, 0.0));
    assert!(a.is_within_attack_range(&v));
    v.set_position(Vec3::new(80.0, 0.0, 0.0));
    assert!(!a.is_within_attack_range(&v));
}

#[test]
fn private_idle_clears_state() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("Idl");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(1311);
    logic.objects.insert(id, {
        let mut o = Object::new(t, id, Team::USA);
        o.set_ai_state(
            AIState::Attacking,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_status_attacking(true);
        o.target = Some(ObjectId(1));
        o.movement.target_position = Some(Vec3::ONE);
        o
    });
    assert!(logic.private_idle(id));
    let o = logic.objects.get(&id).unwrap();
    assert_eq!(o.ai_state(), AIState::Idle);
    assert!(!o.status.attacking);
}

#[test]
fn private_face_turns_toward_target() {
    use crate::game_logic::{KindOf, LocoGoalType, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    // C++ movement and facing run only through an authored AI's Locomotor.
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[
            crate::fixture_content::FixtureObject::new("FcA")
                .kind_of("VEHICLE SELECTABLE")
                .health(100.0)
                .walker(),
            crate::fixture_content::FixtureObject::new("FcV")
                .kind_of("INFANTRY SELECTABLE")
                .health(100.0),
        ],
    );
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let aid = logic
        .create_object_for_player("FcA", 0, Vec3::ZERO)
        .expect("facing unit");
    let vid = logic
        .create_object_for_player("FcV", 2, Vec3::new(0.0, 0.0, 10.0))
        .expect("facing goal");
    let yaw0 = logic.objects.get(&aid).unwrap().get_orientation();
    // C++ AIFaceState::onEnter/update fail if the goal object does not exist.
    assert!(!logic.private_face_object(aid, ObjectId(u32::MAX)));
    let unchanged = logic.objects.get(&aid).unwrap();
    assert_eq!(unchanged.get_orientation(), yaw0);
    assert!(!unchanged.face_active());
    assert_eq!(unchanged.target, None);
    assert!(logic.private_face_object(aid, vid));
    let after_cmd = logic.objects.get(&aid).unwrap();
    assert_eq!(
        after_cmd.ai_state(),
        crate::game_logic::AIState::FacingObject
    );
    assert!(after_cmd.face_active());
    assert!(after_cmd.face_can_turn_in_place());
    assert_eq!(after_cmd.locomotor_goal_type, LocoGoalType::Angle);
    assert_eq!(after_cmd.get_orientation(), yaw0);
    // AI chooses the Angle goal; the Locomotor turns the body on the logic frame.
    // The AI state machine enters FacingObject on its first update and the
    // Locomotor turns on the frames after that.
    for _ in 0..4 {
        let _ = logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }
    let after_tick = logic.objects.get(&aid).unwrap();
    let yaw1 = after_tick.get_orientation();
    assert!(
        (yaw1 - yaw0).abs() > 1e-4,
        "yaw0={yaw0} yaw1={yaw1} loco={:?} state={:?} goal={:?}",
        after_tick.cur_locomotor_name,
        after_tick.ai_state(),
        after_tick.locomotor_goal_type
    );
}

#[test]
fn private_face_position_sets_angle_goal_without_yaw_snap() {
    use crate::game_logic::{KindOf, LocoGoalType, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("FcPos");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(1323);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        // C++ movement and facing run only through the AI's current Locomotor.
        crate::fixture_content::locomote(&mut o, &["Surfaces = GROUND", "Speed = 30", "Acceleration = 100", "TurnRate = 180"]);
        o.set_orientation(0.0);
        o.movement.turn_rate = std::f32::consts::PI * 30.0;
        o.min_speed = 0.0;
        o.set_position(Vec3::ZERO);
        o
    });
    let goal = Vec3::new(0.0, 0.0, 10.0);
    let yaw0 = logic.objects.get(&aid).unwrap().get_orientation();
    assert!(logic.private_face_position(aid, goal));
    {
        let o = logic.objects.get(&aid).unwrap();
        assert_eq!(o.ai_state(), crate::game_logic::AIState::FacingPosition);
        assert!(o.face_active());
        assert_eq!(o.locomotor_goal_type, LocoGoalType::Angle);
        assert_eq!(o.get_orientation(), yaw0);
    }
    let _ = logic.update_movement(&[aid], 1.0 / 30.0);
    let o = logic.objects.get(&aid).unwrap();
    assert!((o.get_orientation() - yaw0).abs() > 1e-4);
    assert_eq!(o.locomotor_goal_type, LocoGoalType::Angle);
}

#[test]
fn private_face_object_min_speed_uses_position_explicit() {
    use crate::game_logic::{KindOf, LocoGoalType, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("FcJet");
    at.add_kind_of(KindOf::Aircraft);
    let aid = ObjectId(1324);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_orientation(0.0);
        o.min_speed = 25.0;
        o.set_position(Vec3::ZERO);
        o
    });
    let mut vt = ThingTemplate::new("FcJetV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1325);
    let vpos = Vec3::new(0.0, 0.0, 40.0);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(vpos);
        o
    });
    assert!(logic.private_face_object(aid, vid));
    let o = logic.objects.get(&aid).unwrap();
    assert!(!o.face_can_turn_in_place());
    assert_eq!(o.locomotor_goal_type, LocoGoalType::PositionExplicit);
    assert_eq!(o.movement.target_position, Some(vpos));
    assert_eq!(o.get_orientation(), 0.0);
}

#[test]
fn attack_can_fire_at_requires_range() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("FireA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1331);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 30.0,
                reload_time: 0.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("FireV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1332);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o
    });
    assert!(logic.attack_can_fire_at(aid, vid, 0.0, false));
    logic.set_fixture_object_position(vid, Vec3::new(100.0, 0.0, 0.0));
    assert!(!logic.attack_can_fire_at(aid, vid, 0.0, false));
}

#[test]
fn can_pursue_requires_fleeing_speed() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut at = ThingTemplate::new("PrA");
    at.add_kind_of(KindOf::Vehicle);
    let mut a = Object::new(at, ObjectId(1341), Team::USA);
    a.set_position(Vec3::ZERO);
    a.movement.max_speed = 40.0;
    a.set_orientation(0.0);
    let mut vt = ThingTemplate::new("PrV");
    vt.add_kind_of(KindOf::Vehicle);
    let mut v = Object::new(vt, ObjectId(1342), Team::GLA);
    v.set_position(Vec3::new(30.0, 0.0, 0.0));
    v.set_orientation(0.0); // face +X away
    v.movement.velocity = Vec3::new(20.0, 0.0, 0.0); // fleeing at half speed
    assert!(a.can_pursue_target(&v));
    v.movement.velocity = Vec3::new(1.0, 0.0, 0.0); // too slow
    assert!(!a.can_pursue_target(&v));
}

#[test]
fn private_move_to_position_sets_path() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("Mv");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(1201);
    logic.objects.insert(id, {
        let mut o = Object::new(t, id, Team::USA);
        o.set_position(Vec3::ZERO);
        o
    });
    assert!(logic.private_move_to_position(id, Vec3::new(40.0, 0.0, 0.0)));
    let o = logic.objects.get(&id).unwrap();
    assert!(o.movement.target_position.is_some() || !o.movement.path.is_empty());
}

#[test]
fn private_stop_clears_attack() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("St");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(1202);
    logic.objects.insert(id, {
        let mut o = Object::new(t, id, Team::USA);
        o.set_ai_state(
            crate::game_logic::AIState::Attacking,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_status_attacking(true);
        o.target = Some(ObjectId(9));
        o.movement.target_position = Some(Vec3::ONE);
        o
    });
    assert!(logic.private_stop(id));
    let o = logic.objects.get(&id).unwrap();
    assert!(!o.status.attacking);
    assert!(o.target.is_none());
    assert!(o.movement.target_position.is_none());
    assert_eq!(o.ai_state(), crate::game_logic::AIState::Idle);
    assert!(!o.idle_mood_reset_pending);
    assert!(o.unit_ai_runtime.machine().idle_initialized);
}

#[test]
fn attack_approach_skips_when_victim_still() {
    use crate::game_logic::{
        KindOf, MIN_RECOMPUTE_TIME_RESIDUAL, Object, ObjectId, Team, ThingTemplate,
        is_same_position_residual,
    };
    use glam::Vec3;
    assert_eq!(MIN_RECOMPUTE_TIME_RESIDUAL, 10);
    let our = Vec3::ZERO;
    let prev = Vec3::new(50.0, 0.0, 0.0);
    assert!(is_same_position_residual(our, prev, prev));
    assert!(!is_same_position_residual(
        our,
        prev,
        Vec3::new(80.0, 0.0, 0.0)
    ));

    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AA");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(1211);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 50.0,
                ..Default::default()
            },
        );
        o.set_approach_timestamp(100);
        o.set_prev_victim_pos(Some(Vec3::new(40.0, 0.0, 0.0)));
        o
    });
    let mut vt = ThingTemplate::new("AV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1212);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(40.0, 0.0, 0.0));
        o
    });
    logic.frame = 105; // within MIN_RECOMPUTE of 100
    assert!(
        logic
            .attack_approach_compute_path(aid, Some(vid), None)
            .expect("valid attack approach fixture")
    );
}

#[test]
fn request_attack_path_sets_flags() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("Atk");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(1101);
    let mut a = Object::new(at, aid, Team::USA);
    a.set_position(Vec3::new(0.0, 0.0, 0.0));
    a.movement.max_speed = 30.0;
    logic.objects.insert(aid, a);

    let mut vt = ThingTemplate::new("Vic");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1102);
    let mut v = Object::new(vt, vid, Team::GLA);
    v.set_position(Vec3::new(80.0, 0.0, 0.0));
    logic.objects.insert(vid, v);

    logic.frame = 10;
    logic
        .request_attack_path(aid, Some(vid), Vec3::new(80.0, 0.0, 0.0))
        .expect("valid attack request fixture");
    let a = logic.objects.get(&aid).unwrap();
    assert!(a.is_attack_path || a.movement.target_position.is_some() || a.status.attacking);
    assert_eq!(a.requested_victim_id, Some(vid));
}

#[test]
fn request_attack_path_rate_limits() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("RL");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1111);
    let mut a = Object::new(at, aid, Team::USA);
    a.set_position(Vec3::ZERO);
    logic.objects.insert(aid, a);
    logic.frame = 100;
    logic
        .request_attack_path(aid, None, Vec3::new(10.0, 0.0, 0.0))
        .expect("valid attack request fixture");
    logic.frame = 101; // within 3 frames
    let deferred = !logic
        .request_attack_path(aid, None, Vec3::new(20.0, 0.0, 0.0))
        .expect("valid deferred attack fixture");
    let a = logic.objects.get(&aid).unwrap();
    assert!(deferred || a.queue_for_path_frame > 0);
}

#[test]
fn private_attack_object_sets_target_and_shots() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("PA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1121);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        // C++ AIUpdateInterface::privateAttackObject → Object::isAbleToAttack
        // (Object.cpp:3167) requires a live WeaponSet; a weaponless unit can
        // never enter the attack machine.
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                damage: 10.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("PV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1122);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(5.0, 0.0, 0.0));
        o
    });
    assert!(
        logic
            .private_attack_object(aid, vid, 3)
            .expect("valid private attack fixture")
    );
    let a = logic.objects.get(&aid).unwrap();
    assert_eq!(a.target, Some(vid));
    assert_eq!(a.max_shots_to_fire, 3);
    assert!(a.status.attacking);
}

#[test]
fn private_attack_object_installs_max_shots_after_attack_enter() {
    // AIUpdate.cpp:3412-3416 installs maxShotsToFire *after*
    // setState(AI_ATTACK_OBJECT) because AttackState::onEnter resets it.
    // An explicit 0 must survive entry instead of becoming unlimited.
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("PA0");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1131);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                damage: 10.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("PV0");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1132);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(5.0, 0.0, 0.0));
        o
    });
    assert!(
        logic
            .private_attack_object(aid, vid, 0)
            .expect("valid private attack fixture")
    );
    let a = logic.objects.get(&aid).unwrap();
    assert_eq!(a.target, Some(vid));
    assert_eq!(a.max_shots_to_fire, 0);
}

#[test]
fn request_object_path_sets_target() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("PathUnit");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(1001);
    let mut o = Object::new(t, id, Team::USA);
    o.set_position(Vec3::new(0.0, 0.0, 0.0));
    logic.objects.insert(id, o);
    assert!(logic.request_object_path(id, Vec3::new(50.0, 0.0, 0.0)));
    let o = logic.objects.get(&id).unwrap();
    assert!(o.movement.target_position.is_some());
    assert!(!o.movement.path.is_empty());
    assert!(!o.waiting_for_path);
}

#[test]
fn downhill_only_blocks_uphill() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Ski");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(1002), Team::USA);
    o.loco_appearance = crate::game_logic::LocomotorAppearance::LegsTwo;
    o.downhill_only = true;
    o.set_position(Vec3::new(0.0, 10.0, 0.0));
    o.movement.max_speed = 30.0;
    o.movement.acceleration = 100.0;
    o.movement.target_position = Some(Vec3::new(20.0, 20.0, 0.0)); // uphill
    let p0 = o.get_position();
    o.update_movement(
        1.0 / 30.0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        0,
    );
    // Should not advance toward uphill goal.
    assert!((o.get_position() - p0).length() < 1e-3);
}

#[test]
fn physics_keeps_upward_speed_when_downhill_only() {
    use crate::game_logic::{KindOf, LocomotorAppearance, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Truck");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(1003), Team::USA);
    o.loco_appearance = LocomotorAppearance::WheelsFour;
    o.downhill_only = true;
    o.physics_motion.stick_to_ground = false;
    o.physics_motion.allow_to_fall = true;
    o.set_position(Vec3::new(0.0, 5.0, 0.0));
    o.movement.velocity = Vec3::new(0.0, 10.0, 0.0);
    o.movement.target_position = None;
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let _ = o.tick_physics_motion_step(0, 0.0, &mut health_events);
    assert!(
        o.get_position().y > 5.0,
        "physics must not snap an uphill step, y={}",
        o.get_position().y
    );
    assert!(
        o.movement.velocity.y > 0.0,
        "physics must not clear upward speed, vy={}",
        o.movement.velocity.y
    );
}

#[test]
fn group_speed_factor_scales_desired() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Grp");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(1003), Team::USA);
    o.set_orientation(0.0);
    o.set_position(Vec3::ZERO);
    o.movement.max_speed = 40.0;
    o.movement.acceleration = 1000.0;
    o.group_speed_factor = 0.5;
    o.movement.target_position = Some(Vec3::new(100.0, 0.0, 0.0));
    o.update_movement(
        1.0 / 30.0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        0,
    );
    // With half group speed, shouldn't hit full 40 quickly.
    assert!(o.movement.velocity.length() < 35.0);
}

#[test]
fn calc_lift_positive_when_below_preferred() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut t = ThingTemplate::new("Lift");
    t.add_kind_of(KindOf::Aircraft);
    let mut o = Object::new(t, ObjectId(1004), Team::USA);
    let mut definition =
        game_engine::common::ini::ini_locomotor::LocomotorTemplate::new("TypedPositiveLift".into());
    definition
        .surfaces
        .add_surface(game_engine::common::ini::ini_locomotor::LocomotorSurfaceTypeMask::AIR);
    definition.lift = 5.;
    definition.lift_damaged = 5.;
    let binding =
        generals_sim::object::locomotor_definition::admit_locomotor_definition(&definition)
            .unwrap();
    crate::game_logic::locomotor_bootstrap::apply_host_locomotor_binding(&mut o, &binding);
    o.movement.velocity.y = 0.0;
    let lift = o.calc_lift_to_use_at_pt(10.0, 20.0);
    assert!(lift > 0.0, "lift={lift}");
}

#[test]
fn calc_slow_down_dist_fudge() {
    use crate::game_logic::calc_slow_down_dist;
    assert_eq!(calc_slow_down_dist(10.0, 20.0, 5.0), 0.0);
    let d = calc_slow_down_dist(20.0, 0.0, 10.0);
    assert!((d - 21.0).abs() < 1e-3, "d={d}");
}

#[test]
fn pivot_offset_moves_center() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Piv");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(991), Team::USA);
    o.set_position(Vec3::ZERO);
    o.set_orientation(0.0);
    o.selection_radius = 10.0;
    o.turn_pivot_offset = -1.0;
    let p0 = o.get_position();
    let _ = o.rotate_obj_around_loco_pivot(Vec3::new(0.0, 0.0, 100.0), 0.2);
    let p1 = o.get_position();
    assert!((p1 - p0).length() > 1e-4, "pivot turn should move center");
}

#[test]
fn move_towards_angle_with_min_speed() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Ang");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(992), Team::USA);
    // C++ movement and facing run only through the AI's current Locomotor.
    crate::fixture_content::locomote(&mut o, &["Surfaces = GROUND", "Speed = 30", "Acceleration = 100", "TurnRate = 180"]);
    o.set_position(Vec3::ZERO);
    o.min_speed = 10.0;
    o.movement.max_speed = 30.0;
    o.movement.acceleration = 100.0;
    o.set_locomotor_goal_orientation(0.0);
    let mut world = crate::game_logic::GameLogic::new();
    world.objects.insert(ObjectId(992), o);
    world.update_movement_for_test(&[ObjectId(992)], 1.0 / 30.0);
    let object = world.objects.get(&ObjectId(992)).unwrap();
    assert!(object.get_position().x > 0.0 || object.movement.velocity.x > 0.0);
    assert_eq!(
        object.locomotor_goal_type,
        crate::game_logic::LocoGoalType::Angle
    );
    assert!(object.movement.target_position.is_none());
}

#[test]
fn wander_offset_oscillates() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut t = ThingTemplate::new("Wan");
    t.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(t, ObjectId(993), Team::USA);
    o.wander_width_factor = 1.0;
    o.wander_offset_increment = 0.1;
    let mut saw_pos = false;
    let mut saw_neg = false;
    for _ in 0..200 {
        let w = o.tick_wander_angle_offset(1.0);
        if w > 0.05 {
            saw_pos = true;
        }
        if w < -0.05 {
            saw_neg = true;
        }
    }
    assert!(saw_pos && saw_neg, "wander should oscillate both ways");
}

#[test]
fn wings_maintain_circles() {
    use crate::game_logic::{KindOf, LocomotorAppearance, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Wing");
    t.add_kind_of(KindOf::Aircraft);
    let mut o = Object::new(t, ObjectId(981), Team::USA);
    o.loco_appearance = LocomotorAppearance::Wings;
    o.set_position(Vec3::new(100.0, 50.0, 0.0));
    o.movement.velocity = Vec3::new(10.0, 0.0, 0.0);
    o.motive_force_expires = 5;
    o.status.airborne_target = true;
    o.min_speed = 20.0;
    o.circling_radius = 40.0;
    o.maintain_pos = Some(Vec3::new(0.0, 50.0, 0.0));
    o.maintain_pos_valid = true;
    let p0 = o.get_position();
    o.maintain_position_wings(1.0 / 30.0, 0);
    let p1 = o.get_position();
    // Should have moved (circling), not stayed put.
    assert!(
        (p1 - p0).length() > 1e-3,
        "wings maintain should move along circle"
    );
}

#[test]
fn fix_invalid_position_pushes_off_cliff() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Fix");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(982), Team::USA);
    o.cell_is_cliff = true;
    o.movement.velocity = Vec3::new(5.0, 0.0, 0.0);
    o.set_orientation(0.0);
    assert!(o.fix_invalid_position(0));
    // Should have applied force (velocity changed or accel path ran).
    assert!(o.is_motive(0) || o.movement.velocity.x < 5.0);
}

/// C++ Locomotor::fixInvalidPosition is reached only from
/// locoUpdate_moveTowardsPosition (Locomotor.cpp:968-977); an idle object on
/// invalid terrain takes maintainCurrentPosition and is not nudged.
#[test]
fn idle_object_on_invalid_terrain_is_not_nudged_by_fix_invalid_position() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("IdleInvalid");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(984), Team::USA);
    o.on_invalid_movement_terrain = true;
    o.set_position(Vec3::new(10.0, 0.0, 10.0));
    o.set_orientation(0.0);
    assert!(o.movement.target_position.is_none());
    o.update_movement(
        1.0 / 30.0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        0,
    );
    assert!(!o.is_motive(0));
    assert!(o.movement.velocity.length() < 1e-6);
    assert_eq!(o.get_position(), Vec3::new(10.0, 0.0, 10.0));
}

#[test]
fn thrust_moves_toward_goal() {
    use crate::game_logic::{KindOf, LocomotorAppearance, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Thr");
    t.add_kind_of(KindOf::Aircraft);
    let mut o = Object::new(t, ObjectId(983), Team::USA);
    // C++ movement and facing run only through the AI's current Locomotor.
    crate::fixture_content::locomote(&mut o, &["Surfaces = AIR", "Speed = 50", "Acceleration = 100", "TurnRate = 180", "Appearance = THRUST"]);
    o.loco_appearance = LocomotorAppearance::Thrust;
    o.set_position(Vec3::ZERO);
    o.movement.max_speed = 50.0;
    o.movement.acceleration = 100.0;
    o.min_speed = 5.0;
    o.move_towards_thrust(Vec3::new(100.0, 20.0, 0.0), 100.0, 40.0, 1.0 / 30.0, 0);
    // C++ Locomotor::moveTowardsPosition (Thrust) only applyForce()s; the
    // PhysicsUpdate of the next frame integrates it into velocity/position.
    assert!(
        o.physics_accel.length() > 1e-3,
        "thrust must apply a motive force toward the goal, accel={:?}",
        o.physics_accel
    );
}

#[test]
fn wheels_cap_speed_while_turning() {
    use crate::game_logic::{KindOf, LocomotorAppearance, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Wheel");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(971), Team::USA);
    o.loco_appearance = LocomotorAppearance::WheelsFour;
    o.set_orientation(0.0);
    o.movement.max_speed = 60.0;
    o.movement.acceleration = 1000.0;
    o.movement.turn_rate = 0.5;
    o.min_turn_speed = 15.0;
    o.movement.target_position = Some(Vec3::new(0.0, 0.0, 100.0));
    o.update_movement(
        1.0 / 30.0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        0,
    );
    // Hard turn: wheels should not instantly reach 60.
    assert!(o.movement.velocity.length() < 40.0);
}

#[test]
fn calc_min_turn_radius_finite() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut t = ThingTemplate::new("R");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(972), Team::USA);
    o.min_speed = 30.0;
    o.movement.turn_rate = std::f32::consts::PI; // rad/sec
    let r = o.calc_min_turn_radius();
    assert!(r.is_finite() && r > 0.0 && r < 1000.0, "r={r}");
}

#[test]
fn ultra_accurate_adds_extra_friction() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut t = ThingTemplate::new("UA");
    t.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(t, ObjectId(973), Team::USA);
    crate::fixture_content::locomote(&mut o, &["Surfaces = GROUND", "Extra2DFriction = 0.1"]);
    o.ultra_accurate = true;
    o.set_locomotor_physics_options();
    assert!((o.physics_motion.extra_friction - 0.6).abs() < 1e-5);
}

#[test]
fn rotate_towards_position_sets_turning() {
    use crate::game_logic::{KindOf, Object, ObjectId, PhysicsTurningType, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Rot");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(961), Team::USA);
    o.set_orientation(0.0);
    o.movement.turn_rate = std::f32::consts::FRAC_PI_2; // 90 deg/sec
    let (turning, rel) = o.rotate_towards_position(Vec3::new(0.0, 0.0, 10.0), 1.0 / 30.0);
    assert!(rel.abs() > 0.1);
    assert_ne!(turning, PhysicsTurningType::TurnNone);
    assert_eq!(o.physics_turning, turning);
}

#[test]
fn maintain_position_scrubs_ground_velocity() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Maint");
    t.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(t, ObjectId(962), Team::USA);
    o.movement.velocity = Vec3::new(5.0, 0.0, 3.0);
    o.movement.target_position = None;
    o.update_movement(
        1.0 / 30.0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        0,
    );
    assert!(o.maintain_pos_valid);
    assert!(
        o.movement.velocity.x.abs() < 1e-3 && o.movement.velocity.z.abs() < 1e-3,
        "ground maintain should scrub 2D vel"
    );
}

#[test]
fn handle_behavior_z_sea_level_snaps() {
    use crate::game_logic::{KindOf, LocomotorBehaviorZ, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Sea");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(963), Team::USA);
    o.loco_behavior_z = LocomotorBehaviorZ::SeaLevel;
    o.set_position(Vec3::new(0.0, 12.0, 0.0));
    assert!(o.handle_behavior_z(3.0, None, 0));
    assert!((o.get_position().y - 3.0).abs() < 1e-4);
}

#[test]
fn physics_get_mass_adds_contained_riders() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut hull_t = ThingTemplate::new("ChinookHull");
    hull_t.add_kind_of(KindOf::Vehicle);
    let hid = ObjectId(7701);
    let mut hull = Object::new(hull_t, hid, Team::USA);
    hull.physics_mass = 50.0;
    hull.max_transport = 8;
    hull.set_position(Vec3::ZERO);
    logic.objects.insert(hid, hull);

    let mut rider_t = ThingTemplate::new("RangerRider");
    rider_t.add_kind_of(KindOf::Infantry);
    let rid = ObjectId(7702);
    let mut rider = Object::new(rider_t, rid, Team::USA);
    rider.physics_mass = 25.0;
    logic.objects.insert(rid, rider);

    {
        let h = logic.objects.get_mut(&hid).unwrap();
        assert!(h.add_occupant(rid));
        assert!(
            (h.physics_get_mass() - 50.0).abs() < 1e-3,
            "cache stale until sync"
        );
    }
    logic.sync_contained_items_mass(hid);
    let loaded = logic.objects.get(&hid).unwrap().physics_get_mass();
    assert!(
        (loaded - 75.0).abs() < 1e-3,
        "loaded hull must include rider mass, got {loaded}"
    );
    logic.tick_physics_collisions_all();
    let after_tick = logic.objects.get(&hid).unwrap().physics_get_mass();
    assert!((after_tick - 75.0).abs() < 1e-3);
}

#[test]
fn highest_layer_surface_falls_back_to_ground() {
    use crate::game_logic::{KindOf, LocomotorBehaviorZ, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut template =
        game_engine::common::ini::ini_locomotor::LocomotorTemplate::new("TypedEmptyLayer".into());
    template
        .surfaces
        .add_surface(game_engine::common::ini::ini_locomotor::LocomotorSurfaceTypeMask::AIR);
    template.appearance = game_engine::common::ini::ini_locomotor::LocomotorAppearance::Hover;
    template.behavior_z =
        game_engine::common::ini::ini_locomotor::LocomotorBehaviorZ::SmoothRelativeToHighestLayer;
    template.preferred_height = 10.;
    template.lift = 1.;
    template.lift_damaged = 1.;
    let binding =
        generals_sim::object::locomotor_definition::admit_locomotor_definition(&template)
            .unwrap();
    let mut world = GameLogic::new();
    let mut actor = ThingTemplate::new("FlyerLayer");
    actor.add_kind_of(KindOf::Aircraft);
    let id = ObjectId(7703);
    let mut object = Object::new(actor, id, Team::USA);
    crate::game_logic::locomotor_bootstrap::apply_host_locomotor_binding(&mut object, &binding);
    object.ground_height = 3.;
    object.set_position(Vec3::new(0., 4., 0.));
    world.objects.insert(id, object);
    let view = crate::game_logic::game_logic::FlightTerrainView {
        logical: None,
        grid: &world.pathfinding_system.grid,
        terrain: None,
    };
    let surface = view.highest_surface(world.objects.get(&id).unwrap());
    assert!(
        (surface - 3.).abs() < 0.001,
        "empty receiving layer view keeps explicit owned ground observation, got {surface}"
    );
    let frame = world.frame;
    let object = world.objects.get_mut(&id).unwrap();
    assert!(object.handle_behavior_z_with_highest_surface(3., None, surface, frame));
    assert_eq!(
        object.get_position().y,
        4.,
        "force admission cannot advance pose"
    );
    assert_eq!(
        object.loco_behavior_z,
        LocomotorBehaviorZ::SmoothRelativeToHighestLayer
    );
}

#[test]
fn group_speed_factor_caps_do_locomotor_speed() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut t = ThingTemplate::new("FastForm");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(7704), Team::USA);
    o.movement.max_speed = 40.0;
    o.group_speed_factor = 0.5;
    let capped = o.apply_do_locomotor_blocked_speed(40.0);
    assert!(
        (capped - 20.0).abs() < 1e-3,
        "formation desired speed must scale, got {capped}"
    );
}

#[test]
fn loco_turn_modulates_speed() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("LocoTank");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(951), Team::USA);
    o.set_position(Vec3::ZERO);
    o.set_orientation(0.0); // face +X
    o.movement.max_speed = 30.0;
    o.movement.acceleration = 1000.0;
    o.movement.turn_rate = 0.5; // slow turn
    // Goal behind / to the side → large rel angle → reduced goal speed.
    o.movement.target_position = Some(Vec3::new(0.0, 0.0, 100.0)); // +Z, 90 deg turn
    let yaw0 = o.get_orientation();
    o.update_movement(
        1.0 / 30.0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        0,
    );
    // 90° goal: treads residual clamps goal_speed via angleCoeff → near-zero thrust
    // while turning; orientation should advance toward +Z.
    let spd = o.movement.velocity.length();
    assert!(
        spd < 5.0,
        "hard turn should nearly zero goal_speed, spd={spd}"
    );
    assert!(
        (o.get_orientation() - yaw0).abs() > 1e-4,
        "should begin turning toward goal"
    );
}

#[test]
fn loco_set_physics_options_sticks_infantry() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut t = ThingTemplate::new("LocoInf");
    t.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(t, ObjectId(952), Team::USA);
    crate::fixture_content::locomote(
        &mut o,
        &[
            "Surfaces = GROUND",
            "Extra2DFriction = 0.2",
            "Apply2DFrictionWhenAirborne = Yes",
        ],
    );
    o.physics_motion.stick_to_ground = true;
    o.set_locomotor_physics_options();
    assert!(o.physics_motion.stick_to_ground);
    assert!((o.physics_motion.extra_friction - 0.2).abs() < 1e-6);
    assert!(o.physics_motion.apply_friction_2d_when_airborne);
    let mut loose = Object::new(ThingTemplate::new("LocoInfLoose"), ObjectId(953), Team::USA);
    loose.template_mut().add_kind_of(KindOf::Infantry);
    loose.physics_motion.stick_to_ground = false;
    loose.set_locomotor_physics_options();
    assert!(
        !loose.physics_motion.stick_to_ground,
        "StickToGround = No must survive setPhysicsOptions"
    );
}

#[test]
fn apply_motive_force_arms_lateral_window() {
    use crate::game_logic::{
        KindOf, MOTIVE_FRAMES_RESIDUAL, Object, ObjectId, Team, ThingTemplate,
    };
    use glam::Vec3;
    assert_eq!(MOTIVE_FRAMES_RESIDUAL, 10);
    let mut t = ThingTemplate::new("MotF");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(941), Team::USA);
    o.set_orientation(0.0);
    o.physics_mass = 1.0;
    // Motive force applies full forward push then arms motive.
    o.apply_motive_force(Vec3::new(10.0, 0.0, 0.0), 0);
    assert_eq!(o.motive_force_expires, MOTIVE_FRAMES_RESIDUAL);
    o.integrate_physics_accel();
    assert!(o.movement.velocity.x > 1.0);
    // While motive, lateral-only on subsequent apply_physics_force.
    let vx_before = o.movement.velocity.x;
    o.apply_physics_force(Vec3::new(5.0, 0.0, 0.0), 0); // forward stripped
    o.integrate_physics_accel();
    assert!(
        (o.movement.velocity.x - vx_before).abs() < 1e-3,
        "forward force while motive should be stripped"
    );
}

#[test]
fn reset_dynamic_physics_clears_motion_without_clearing_motive_deadline() {
    use crate::game_logic::{KindOf, Object, ObjectId, PhysicsTurningType, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Rst");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(942), Team::USA);
    o.movement.velocity = Vec3::new(1.0, 2.0, 3.0);
    o.physics_accel = Vec3::ONE;
    o.shock.yaw_rate = 0.5;
    o.physics_turning = PhysicsTurningType::TurnPositive;
    o.set_orientation(0.0);
    // PhysicsUpdate.cpp:389-399, 403-418: reset clears motion and
    // turning, but the existing motive deadline remains in force.
    o.apply_motive_force(Vec3::ZERO, 100);
    o.reset_dynamic_physics();
    assert_eq!(o.movement.velocity, Vec3::ZERO);
    assert_eq!(o.physics_accel, Vec3::ZERO);
    assert_eq!(o.shock.yaw_rate, 0.0);
    assert_eq!(o.physics_turning, PhysicsTurningType::TurnNone);
    o.apply_physics_force(Vec3::new(5.0, 0.0, 0.0), 101);
    assert_eq!(o.physics_accel, Vec3::ZERO, "active motive rejects forward force");
    o.apply_physics_force(Vec3::new(5.0, 0.0, 0.0), 110);
    assert!(o.physics_accel.x > 0.0, "forward force resumes at expiry");
}

#[test]
fn motion_step_kills_when_resting() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("RestKill");
    t.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(t, ObjectId(943), Team::USA);
    // Already settled on ground with near-zero velocity (C++ isVerySmall3D).
    o.set_position(Vec3::new(0.0, 0.0, 0.0));
    o.movement.velocity = Vec3::ZERO;
    o.status.airborne_target = false;
    o.physics_motion.was_airborne_last_frame = false;
    o.kill_when_resting_on_ground = true;
    o.immune_to_falling_damage = true;
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let _ = o.tick_physics_motion_step(0, 0.0, &mut health_events);
    assert!(
        o.status.destroyed || !o.is_alive(),
        "killWhenRestingOnGround should kill settled infantry"
    );
}

#[test]
fn tick_physics_motion_step_clamps_ground() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Mot");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(931), Team::USA);
    o.set_position(Vec3::new(0.0, 1.0, 0.0));
    o.movement.velocity = Vec3::new(0.0, -3.0, 0.0); // crosses ground in one frame
    o.shock.allow_bounce = true;
    o.physics_motion.original_allow_bounce = false;
    o.physics_motion.was_airborne_last_frame = true;
    o.immune_to_falling_damage = true; // isolate clamp
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let bounced = o.tick_physics_motion_step(0, 0.0, &mut health_events);
    assert!(
        (o.get_position().y - 0.0).abs() < 1e-4,
        "y={}",
        o.get_position().y
    );
    // Falling into ground with allow bounce should produce bounce force path.
    assert!(
        bounced,
        "expected bounce force when crossing ground with ALLOW_BOUNCE"
    );
    // C++ PhysicsBehavior::handleBounce applies an upward force; the next
    // PhysicsUpdate integrates it into velocity.
    assert!(
        o.physics_accel.y > 0.0,
        "ground bounce must push the body back up, accel={:?}",
        o.physics_accel
    );
}

#[test]
fn compute_ground_bounce_force_rights_tilted_unflipped_body() {
    // Leftover handle_bounce + update_simple zero pitch/roll on
    // every vz<0 bounce, not only when the body is already flipped.
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::{Mat4, Vec3};
    let mut t = ThingTemplate::new("TiltBounce");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(944), Team::USA);
    o.set_position(Vec3::new(0.0, 2.0, 0.0));
    o.movement.velocity = Vec3::new(0.0, -4.0, 0.0);
    o.shock.allow_bounce = true;
    o.physics_motion.original_allow_bounce = true;
    let pos = o.get_position();
    let yaw = o.get_orientation();
    o.set_transform_matrix(
        Mat4::from_translation(pos)
            * Mat4::from_rotation_y(yaw)
            * Mat4::from_rotation_z(std::f32::consts::FRAC_PI_4),
    );
    let up_before = o.physics_transform_up_y();
    assert!(
        up_before > 0.0 && up_before < 0.95,
        "precondition: tilted but not flipped, up_y={up_before}"
    );
    let force = o.compute_ground_bounce_force(2.0, -0.1, 0.0);
    assert!(force.is_some(), "hq-9r1qm: bounce force must fire");
    let up_after = o.physics_transform_up_y();
    assert!(
        (up_after - 1.0).abs() < 1e-4,
        "hq-9r1qm: tilted wreck must right to yaw-only, up_y={up_after}"
    );
}

#[test]
fn tick_physics_does_not_apply_per_second_velocity_while_marching() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("March");
    t.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(t, ObjectId(933), Team::USA);
    o.set_position(Vec3::new(0.0, 0.0, 0.0));
    o.movement.velocity = Vec3::new(30.0, 0.0, 0.0); // units/second
    o.movement.target_position = Some(Vec3::new(100.0, 0.0, 0.0));
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let _ = o.tick_physics_motion_step(0, 0.0, &mut health_events);
    assert!(
        o.get_position().x.abs() < 1e-3,
        "marching unit must not get pos+=v per-frame; x={}",
        o.get_position().x
    );
}

#[test]
fn tick_physics_motion_step_flying_aircraft_without_lift_falls() {
    use crate::game_logic::{KindOf, LocomotorBehaviorZ, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("RaptorFall");
    t.add_kind_of(KindOf::Aircraft);
    let mut o = Object::new(t, ObjectId(934), Team::USA);
    o.set_position(Vec3::new(0.0, 20.0, 0.0));
    o.movement.velocity = Vec3::ZERO;
    o.status.airborne_target = true;
    o.physics_motion.allow_to_fall = false;
    o.shock.was_airborne = false;
    o.max_lift = 0.0;
    o.loco_behavior_z = LocomotorBehaviorZ::SurfaceRelativeHeight;
    o.health.current = 0.0;
    assert!(o.host_skip_dead_locomotor());
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let _ = o.tick_physics_motion_step(0, 0.0, &mut health_events);
    assert!(
        o.movement.velocity.y < -0.01,
        "lose-lift aircraft must get leftover gravity; vel.y={}",
        o.movement.velocity.y
    );
    assert!(
        o.get_position().y < 20.0,
        "lose-lift aircraft must fall; y={}",
        o.get_position().y
    );
}

#[test]
fn stick_to_ground_snaps_when_not_falling() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Stick");
    t.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(t, ObjectId(932), Team::USA);
    o.set_position(Vec3::new(0.0, 1.5, 0.0));
    o.movement.velocity = Vec3::ZERO;
    o.physics_motion.stick_to_ground = true;
    o.physics_motion.allow_to_fall = false;
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let _ = o.tick_physics_motion_step(0, 0.0, &mut health_events);
    assert!((o.get_position().y - 0.0).abs() < 1e-4);
}

/// C++ PartitionFilterRepulsor::allow (PartitionManager.cpp:4985-5022):
/// Relationship (not team label) must be ENEMIES, KINDOF_INERT rejects,
/// structures only if able-to-attack. hq-2qedt.48.
#[test]
fn repulsor_filter_rejects_inert_and_uses_relationship_not_team_like_cpp() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use game_engine::common::game_common::Relationship;
    let mut logic = GameLogic::new();
    logic.set_enable_repulsors(true);
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "P0", true));
    logic.add_player(crate::game_logic::Player::new(1, Team::GLA, "P1", false));
    logic.get_player_mut(0).unwrap().set_map_relationship(1, Relationship::Enemies);
    logic.get_player_mut(1).unwrap().set_map_relationship(0, Relationship::Enemies);

    let mut ct = ThingTemplate::new("RepVictim");
    ct.add_kind_of(KindOf::Infantry);
    ct.add_kind_of(KindOf::CanBeRepulsed);
    let me = ObjectId(4801);
    let mut o = Object::new(ct, me, Team::USA);
    o.owner_player_id = Some(0);
    logic.objects.insert(me, o);

    let armed = |name: &str, id: ObjectId, team: Team, kinds: &[KindOf]| {
        let mut t = ThingTemplate::new(name);
        for k in kinds {
            t.add_kind_of(*k);
        }
        let mut o = Object::new(t, id, team);
        o.owner_player_id = Some(1);
        o.set_position(glam::Vec3::new(50.0, 0.0, 0.0));
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 40.0,
                ..Default::default()
            },
        );
        o
    };

    // Enemy INERT able-to-attack object must not repulse.
    let inert = ObjectId(4802);
    logic.objects.insert(
        inert,
        armed("RepInert", inert, Team::GLA, &[KindOf::Infantry, KindOf::Inert]),
    );
    assert!(logic.objects[&inert].can_attack());
    assert_eq!(
        logic.object_relationship(&logic.objects[&me], &logic.objects[&inert]),
        Relationship::Enemies
    );
    assert!(
        logic.find_closest_repulsor(me, 300.0).is_none(),
        "KINDOF_INERT enemy must not repulse (PartitionManager.cpp:5011)"
    );
    logic.objects.remove(&inert);

    // Enemy by relationship though sharing the Team label → repulses.
    let same_label = ObjectId(4803);
    logic.objects.insert(
        same_label,
        armed("RepSameLabel", same_label, Team::USA, &[KindOf::Infantry]),
    );
    assert_eq!(
        logic.find_closest_repulsor(me, 300.0).map(|(id, _)| id),
        Some(same_label),
        "relationship ENEMIES, not team label, gates repulse"
    );
    logic.objects.remove(&same_label);

    // Unarmed enemy structure does not repulse.
    let mut st = ThingTemplate::new("RepBldg");
    st.add_kind_of(KindOf::Structure);
    let bldg = ObjectId(4804);
    let mut b = Object::new(st, bldg, Team::GLA);
    b.owner_player_id = Some(1);
    b.set_position(glam::Vec3::new(50.0, 0.0, 0.0));
    logic.objects.insert(bldg, b);
    assert!(logic.find_closest_repulsor(me, 300.0).is_none());
}

#[test]
fn private_face_uses_cpp_is_mobile_gate_not_can_move() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectAudio, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut vt = ThingTemplate::new("FgV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1391);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(0.0, 0.0, 10.0));
        o
    });
    let mk = |id: u32, kind: KindOf| {
        let mut t = ThingTemplate::new("FgA");
        t.add_kind_of(kind);
        let mut o = Object::new(t, ObjectId(id), Team::USA);
        o.set_position(Vec3::ZERO);
        o
    };
    // Deployed infantry: can_move()==false, C++ isMobile()==true -> faces.
    let dep = ObjectId(1392);
    let mut o = mk(1392, KindOf::Infantry);
    o.set_status_deployed(true);
    assert!(!o.can_move() && o.is_mobile_for_ai_command());
    logic.objects.insert(dep, o);
    assert!(logic.private_face_object(dep, vid));
    assert_eq!(logic.objects[&dep].ai_state(), AIState::FacingObject);
    assert!(logic.private_face_position(dep, Vec3::new(5.0, 0.0, 0.0)));
    assert_eq!(logic.objects[&dep].ai_state(), AIState::FacingPosition);
    // Capturing: C++ privateFace* does not refuse.
    let cap = ObjectId(1393);
    logic.objects.insert(cap, mk(1393, KindOf::Infantry));
    {
        let GameLogic { objects, queued_audio_events, .. } = &mut logic;
        objects
            .get_mut(&cap)
            .unwrap()
            .set_ai_state(AIState::Capturing, 0, &mut ObjectAudio::queue(queued_audio_events));
    }
    assert!(logic.private_face_object(cap, vid));
    assert_eq!(logic.objects[&cap].ai_state(), AIState::FacingObject);
    // KINDOF_IMMOBILE still refused.
    let imm = ObjectId(1394);
    logic.objects.insert(imm, mk(1394, KindOf::Immobile));
    assert!(!logic.private_face_object(imm, vid));
    assert!(!logic.private_face_position(imm, Vec3::ONE));
}

/// cnc-ig7n: Thrust velocity is stored in units/sec (30x per-frame), so the 30x
/// lift scaling in apply_surface_relative_lift produces the exact same per-frame
/// altitude delta as non-Thrust appearances.
#[test]
fn thrust_and_non_thrust_surface_relative_lift_produce_same_altitude_delta() {
    use crate::game_logic::{
        KindOf, LocomotorAppearance, LocomotorBehaviorZ, Object, ObjectId, Team, ThingTemplate,
    };
    use glam::Vec3;

    let make = |id: u32, appearance: LocomotorAppearance| {
        let mut t = ThingTemplate::new("LiftParity");
        t.add_kind_of(KindOf::Vehicle);
        let mut o = Object::new(t, ObjectId(id), Team::USA);
        let mut binding = crate::game_logic::locomotor_bootstrap::fixture_locomotor_binding(
            "BasicHumanLocomotor",
        )
        .expect("fixture locomotor");
        binding.max_lift = 3.0;
        binding.max_lift_damaged = 3.0;
        o.selected_locomotor_definition = Some(binding);
        o.loco_appearance = appearance;
        o.loco_behavior_z = LocomotorBehaviorZ::SurfaceRelativeHeight;
        o.loco_preferred_height = 50.0;
        o.loco_preferred_height_damping = 1.0;
        o.max_lift = 3.0;
        o.speed_limit_z = 20.0;
        o.physics_mass = 2.0;
        o.set_position(Vec3::new(0.0, 10.0, 0.0));
        o.movement.velocity = Vec3::ZERO;
        o
    };

    let mut thrust = make(9901, LocomotorAppearance::Thrust);
    let mut hover = make(9902, LocomotorAppearance::Hover);

    assert!(thrust.handle_behavior_z(0.0, None, 0));
    assert!(hover.handle_behavior_z(0.0, None, 0));

    let mut events = crate::game_logic::HostHealthEvents::default();
    let _ = thrust.tick_physics_motion_step(0, 0.0, &mut events);
    let _ = hover.tick_physics_motion_step(0, 0.0, &mut events);

    assert!(
        thrust.get_position().y > 10.0 && hover.get_position().y > 10.0,
        "both appearances must gain altitude when below preferred height (thrust={}, hover={})",
        thrust.get_position().y,
        hover.get_position().y
    );
    assert!(
        (thrust.get_position().y - hover.get_position().y).abs() < 1e-4,
        "thrust y={} must equal hover y={} after one lift+physics frame",
        thrust.get_position().y,
        hover.get_position().y
    );
}

/// cnc-5id7: Ground appearances (Legs/Treads/Wheels/Other) must always scrub
/// horizontal velocity on maintain even when BehaviorZ is non-default.
#[test]
fn maintain_scrubs_ground_appearance_even_with_non_default_behavior_z() {
    use crate::game_logic::{
        KindOf, LocomotorAppearance, LocomotorBehaviorZ, Object, ObjectId, Team, ThingTemplate,
    };
    use glam::Vec3;
    let mut t = ThingTemplate::new("GroundSurfaceRel");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(9903), Team::USA);
    o.loco_appearance = LocomotorAppearance::Treads;
    o.loco_behavior_z = LocomotorBehaviorZ::SurfaceRelativeHeight;
    o.movement.velocity = Vec3::new(8.0, 0.0, -4.0);
    o.motive_force_expires = 10;
    let _ = o.loco_maintain_current_position(0.0, 1.0 / 30.0, 0);
    assert!(
        o.movement.velocity.x.abs() < 1e-5 && o.movement.velocity.z.abs() < 1e-5,
        "ground appearance with SurfaceRelativeHeight must still scrub 2D vel, got {:?}",
        o.movement.velocity
    );
}

/// cnc-s2dy: fixInvalidPosition uses C++ 3x3 vote, already-leaving veto (>0.25),
/// extra sqrt(-dot)*mass push, does not skip Aircraft, and leaves force pending.
#[test]
fn fix_invalid_position_matches_cpp_3x3_veto_and_pending_accel() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;

    // Aircraft is not exempt in C++ (only Dozer is).
    let mut t = ThingTemplate::new("AirUnstick");
    t.add_kind_of(KindOf::Aircraft);
    let mut o = Object::new(t, ObjectId(9904), Team::USA);
    o.physics_mass = 5.0;
    o.cell_is_cliff = true;
    o.set_orientation(0.0); // facing +X, so forward half-plane (+X) is invalid.

    // Already leaving (-X velocity => dot > 0.25) -> vetoed!
    o.movement.velocity = Vec3::new(-2.0, 0.0, 0.0);
    assert!(
        !o.fix_invalid_position(0),
        "already-leaving unit must be vetoed by dot > 0.25"
    );
    assert_eq!(o.physics_accel, Vec3::ZERO);

    // Moving into invalid (+X velocity => dot < 0) -> applies extra sqrt(-dot)*mass + correction
    // as pending acceleration (velocity unchanged until physics tick).
    o.movement.velocity = Vec3::new(4.0, 0.0, 0.0);
    assert!(o.fix_invalid_position(0));
    assert_eq!(
        o.movement.velocity,
        Vec3::new(4.0, 0.0, 0.0),
        "fixInvalidPosition must leave force pending on physics_accel, not integrate immediately"
    );
    // 3x3 vote on x>=0 invalid yields dx_acc = -3 => correction.x = -3*mass/5 = -3,
    // plus extra push -sqrt(4)*mass = -10 => total force.x = -13, accel.x = -13/5 = -2.6.
    assert!(
        (o.physics_accel.x - (-2.6)).abs() < 1e-4,
        "expected accel.x = -2.6, got {}",
        o.physics_accel.x
    );
}

#[test]
fn velocity_addition_and_blocking_report_current_speed() {
    use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut o = Object::new(ThingTemplate::new("Velocity"), ObjectId(9905), Team::USA);
    o.movement.velocity = Vec3::new(3., 0., 4.);
    assert_eq!(o.velocity_magnitude(), 5.);
    o.add_velocity(Vec3::new(3., 12., 4.));
    assert_eq!(o.velocity_magnitude(), 244.0_f32.sqrt());
    o.is_blocked = true;
    o.cur_max_blocked_speed = 5.;
    o.apply_blocked_speed_cap();
    assert_eq!(o.movement.velocity, Vec3::new(3., 12., 4.));
    assert_eq!(o.velocity_magnitude(), 13.);
    o.add_velocity(Vec3::splat(f32::MAX));
    assert_eq!(o.movement.velocity, Vec3::new(3., 12., 4.));
}

#[test]
fn invalid_forces_preserve_valid_motion_and_control() {
    use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut o = Object::new(ThingTemplate::new("Forces"), ObjectId(9906), Team::USA);
    o.physics_mass = 0.5;
    o.apply_physics_force(Vec3::Y, 0);
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, 1.0e19] {
        let force = Vec3::new(1., value, 1.);
        o.apply_physics_force(force, 0);
        o.apply_motive_force(force, 0);
        assert!(!o.apply_shock_wave_impulse(force));
        assert_eq!(o.physics_accel, Vec3::Y * 2.);
        assert!(!o.is_motive(0) && !o.is_shock_stunned());
    }
    o.integrate_physics_accel();
    assert_eq!(o.movement.velocity, Vec3::Y * 2.);
}

#[test]
fn forward_speed_ignores_diagonal_slip_and_vertical_motion() {
    use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut o = Object::new(ThingTemplate::new("Slip"), ObjectId(9907), Team::USA);
    o.set_orientation(std::f32::consts::FRAC_PI_4);
    let dir = o.unit_direction_vector_2d();
    let slip = Vec3::new(-dir.y, 9., dir.x);
    for speed in [-20., 0., 20.] {
        o.movement.velocity = Vec3::new(dir.x, 0., dir.y) * speed + slip * 12.;
        assert!((o.forward_speed_2d() - speed).abs() < 0.001);
    }
}
