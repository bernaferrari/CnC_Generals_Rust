use super::*;

#[test]
fn capture_sets_private_captured_and_score() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(1, Team::GLA, "GLA", true));

    let mut b = ThingTemplate::new("AmericaBarracks");
    b.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0);
    logic.definitions.templates.insert("AmericaBarracks".into(), b);

    let id = logic
        .create_object_for_player("AmericaBarracks", 0, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("barracks");
    assert!(!logic.host_object(id).unwrap().is_private_captured());

    // Object::setTeam moves the Object to the capturing Player's own Team;
    // the capture callback credits that Player's score.
    logic.set_scoring_enabled(true);
    assert!(logic.transfer_object_to_player(id, 1).unwrap());
    logic
        .on_capture_object(id, Team::USA, Team::GLA)
        .expect("valid capture test fixture");

    assert!(logic.host_object(id).unwrap().is_private_captured());
    let captured = logic
        .roster.players
        .get(&1)
        .map(|p| p.statistics.objects_captured())
        .unwrap_or(0);
    assert!(captured >= 1, "new owner score must count object captured");
}

#[test]
fn car_bomb_detonates_when_pilot_sniped_unmanned() {
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(1, Team::GLA, "GLA", true));
    logic.admit_receiving_module_content(
        crate::assets::ReceivingObjectContent::from_sources([(
            "deadman-car.ini".into(),
            r#"
Object GLAVehicleTechnical
  KindOf = VEHICLE SELECTABLE
  WeaponSet
    Conditions = CARBOMB
    Weapon = PRIMARY SuicideCarBomb
  End
  Body = ActiveBody BodyTag
    MaxHealth = 200
    InitialHealth = 200
  End
  Behavior = FireWeaponWhenDeadBehavior DeadManBlast
    StartsActive = Yes
    DeathWeapon = DeadManDeathWeapon
  End
  Behavior = DestroyDie DestroyTag
  End
End
Object GLABarracks
  KindOf = STRUCTURE SELECTABLE
  Body = ActiveBody BodyTag
    MaxHealth = 500
    InitialHealth = 500
  End
End
"#.into(),
        )]).unwrap(),
    ).unwrap();
    let mut weapons = std::collections::HashMap::new();
    crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
        &mut weapons,
        r#"
Weapon SuicideCarBomb
  PrimaryDamage = 700
  AttackRange = 5
  DamageType = EXPLOSION
  ProjectileObject = NONE
End
Weapon DeadManDeathWeapon
  PrimaryDamage = 100
  PrimaryDamageRadius = 20
  DamageType = EXPLOSION
  DeathType = NORMAL
  RadiusDamageAffects = ALLIES ENEMIES NEUTRALS
  ProjectileObject = NONE
  WeaponSpeed = 99999
End
"#,
        crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
    );
    logic.admit_receiving_weapon_snapshot(weapons.into_iter().collect()).unwrap();

    let cid = logic
        .create_object(
            "GLAVehicleTechnical",
            Team::GLA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("car");
    let _ = logic.host_object_mut(cid);
    logic
        .with_object_veterancy_feedback_and_partition(cid, |c, audio, feedback, partition| {
            c.apply_convert_to_car_bomb_from_with_partition_owner(None, audio, feedback, partition, 0);
        })
        .expect("actual car-bomb owner");
    let sid = logic
        .create_object("GLABarracks", Team::USA, glam::Vec3::new(5.0, 0.0, 0.0))
        .expect("shack");
    let before_hp = logic.host_object(sid).unwrap().active_body_ledger.health.current;

    assert!(logic.maybe_detonate_carbomb_on_unmanned(cid).unwrap());
    assert!(logic.observations.construction.carbomb_unmanned_detonations > 0);
    // Car destroyed.
    assert!(
        logic.host_object(cid).is_none()
            || logic
                .host_object(cid)
                .map(|o| !o.is_alive() || o.status.destroyed)
                .unwrap_or(true)
    );
    // Object::kill invokes the authored death module rather than firing the
    // selected CARBOMB weapon or manufacturing a residual blast.
    logic.apply_owned_projectileless_delayed_damage().unwrap();
    assert!(logic.host_object(sid).unwrap().active_body_ledger.health.current < before_hp);
}

#[test]
fn infantry_collision_reclaims_unmanned_vehicle() {
    use crate::game_logic::{KindOf, Team, ThingTemplate, VeterancyLevel};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(1, Team::GLA, "GLA", true));

    let mut humvee = ThingTemplate::new("AmericaVehicleHumvee");
    humvee.add_kind_of(KindOf::Vehicle).set_health(300.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleHumvee".into(), humvee);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);

    let vid = logic
        .create_object(
            "AmericaVehicleHumvee",
            Team::GLA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("humvee");
    if let Some(v) = logic.objects.get_mut(&vid) {
        let ownership_events = &mut logic.events.ownership_events;
        v.apply_kill_pilot_unmanned(
            &mut logic.feedback.health_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        v.set_team_with_partition_owner(
            Team::Neutral,
            ownership_events,
            &mut logic.partition_manager,
        );
    }
    let iid = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(1.0, 0.0, 0.0),
        )
        .expect("ranger");
    if let Some(i) = logic.host_object_mut(iid) {
        i.veterancy.experience.level = VeterancyLevel::Veteran;
    }

    assert!(logic.try_infantry_unmanned_reclaim(iid, vid));
    assert!(logic.observations.construction.unmanned_reclaims > 0);
    assert!(
        logic.objects.contains_key(&iid),
        "recrew queues physical removal until the C++ end phase"
    );
    assert!(logic.objects.ordered_ids().contains(&iid));
    assert!(logic.host_object(iid).unwrap().status.destroyed);
    // destroy_object may defer removal to end-of-frame residual.
    let infantry_gone = logic
        .host_object(iid)
        .map(|o| !o.is_alive())
        .unwrap_or(true);
    assert!(
        infantry_gone,
        "pilot infantry must be destroyed/dead after reclaim"
    );
    let v = logic.host_object(vid).expect("vehicle survives");
    assert!(!v.status.disabled_unmanned);
    assert_eq!(v.team, Team::USA);
    // C++ plain-infantry reclaim (PhysicsUpdate.cpp:1187-1210) clears
    // DISABLED_UNMANNED, sets captured, defects the vehicle — it touches no
    // experience; veterancy transfer is the pilot-crate path only.
    assert_eq!(v.veterancy.experience.level, VeterancyLevel::Rookie);
    assert!(v.is_private_captured());
    logic
        .process_destroy_list_with_effects_checked(&mut Default::default())
        .unwrap();
    assert!(!logic.objects.contains_key(&iid));
    assert!(!logic.objects.ordered_ids().contains(&iid));
    assert!(logic.objects.contains_key(&vid));
}

#[test]
fn unmanned_recrew_transfers_script_name_and_captured_bit() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut humvee = ThingTemplate::new("AmericaVehicleHumvee");
    humvee.add_kind_of(KindOf::Vehicle).set_health(300.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleHumvee".into(), humvee);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);

    let vid = logic
        .create_object("AmericaVehicleHumvee", Team::GLA, glam::Vec3::ZERO)
        .expect("humvee");
    if let Some(v) = logic.objects.get_mut(&vid) {
        let ownership_events = &mut logic.events.ownership_events;
        v.apply_kill_pilot_unmanned(
            &mut logic.feedback.health_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        v.set_team_with_partition_owner(
            Team::Neutral,
            ownership_events,
            &mut logic.partition_manager,
        );
        v.identity.name.clear();
    }
    let iid = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(1.0, 0.0, 0.0),
        )
        .expect("ranger");
    if let Some(i) = logic.host_object_mut(iid) {
        i.identity.name = "NamedRanger".into();
    }

    assert!(logic.try_infantry_unmanned_reclaim(iid, vid));
    let v = logic.host_object(vid).expect("vehicle survives");
    assert!(v.is_private_captured());
    assert_eq!(v.identity.name, "NamedRanger");
}

#[test]
fn capture_tech_building_sets_captured_model_condition() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(1, Team::Neutral, "Neutral", false));

    let mut oil = ThingTemplate::new("TechOilDerrick");
    oil.add_kind_of(KindOf::Structure).set_health(2000.0);
    logic.definitions.templates.insert("TechOilDerrick".into(), oil);

    let id = logic
        .create_object(
            "TechOilDerrick",
            Team::Neutral,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("oil");
    assert!(
        !logic
            .host_object(id)
            .unwrap()
            .has_captured_model_condition()
    );

    if let Some((o, ownership_events, fixture_partition_o)) =
        logic.host_object_ownership_partition_mut(id)
    {
        o.set_team_with_partition_owner(Team::USA, ownership_events, fixture_partition_o);
    }
    logic
        .on_capture_object(id, Team::Neutral, Team::USA)
        .expect("valid capture test fixture");
    assert!(logic.observations.construction.capture_tech_model_updates > 0);
    assert!(
        logic
            .host_object(id)
            .unwrap()
            .has_captured_model_condition(),
        "playable owner must set CAPTURED model condition"
    );

    // Return to neutral clears.
    if let Some((o, ownership_events, fixture_partition_o)) =
        logic.host_object_ownership_partition_mut(id)
    {
        o.set_team_with_partition_owner(Team::Neutral, ownership_events, fixture_partition_o);
    }
    logic
        .on_capture_object(id, Team::USA, Team::Neutral)
        .expect("valid capture test fixture");
    assert!(
        !logic
            .host_object(id)
            .unwrap()
            .has_captured_model_condition(),
        "neutral owner must clear CAPTURED"
    );
}

#[test]
fn capture_last_tunnel_ejects_shared_pool_for_old_owner() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(1, Team::GLA, "GLA", true));

    let mut tn = ThingTemplate::new("GLATunnelNetwork");

    // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.

    tn.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    tn.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.definitions.templates.insert("GLATunnelNetwork".into(), tn);
    let mut rebel = ThingTemplate::new("GLARebel");
    rebel.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.definitions.templates.insert("GLARebel".into(), rebel);

    let tnl = logic
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("tn");
    let uid = logic
        .create_object("GLARebel", Team::GLA, glam::Vec3::new(1.0, 0.0, 0.0))
        .expect("rebel");
    let gla_key = logic
        .host_object(tnl)
        .map(|o| o.tunnel_system_key())
        .expect("tn key");
    logic.economy.infrastructure.tunnel_network.on_tunnel_created(gla_key, tnl);
    assert!(logic.economy.infrastructure.tunnel_network.record_enter(gla_key, uid, tnl));
    assert_eq!(logic.economy.infrastructure.tunnel_network.contain_count(gla_key), 1);

    // Flip ownership then onCapture.
    if let Some((o, ownership_events, fixture_partition_o)) =
        logic.host_object_ownership_partition_mut(tnl)
    {
        o.set_team_and_owner_with_partition_owner(
            Team::USA,
            Some(0),
            ownership_events,
            fixture_partition_o,
        );
    }
    logic
        .on_capture_object(tnl, Team::GLA, Team::USA)
        .expect("valid capture test fixture");

    assert!(logic.observations.construction.capture_tunnel_transfers > 0);
    assert!(logic.observations.construction.capture_tunnel_last_ejects > 0);
    assert_eq!(logic.economy.infrastructure.tunnel_network.contain_count(gla_key), 0);
    // C++ last-tunnel capture → TunnelTracker::destroyObject (cave-in).
    let unit = logic.host_object(uid).expect("rebel queued for destroy");
    assert!(unit.status.destroyed || unit.active_body_ledger.health.current <= 0.0);
    let usa_key = crate::game_logic::host_tunnel_network::tunnel_system_key(
        logic.unique_player_id_for_team(Team::USA),
        Team::USA,
    );
    assert_eq!(logic.economy.infrastructure.tunnel_network.tunnel_count(usa_key), 1);
}

#[test]
fn capture_non_last_tunnel_keeps_old_team_pool() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(1, Team::GLA, "GLA", true));

    let mut tn = ThingTemplate::new("GLATunnelNetwork");

    // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.

    tn.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    tn.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.definitions.templates.insert("GLATunnelNetwork".into(), tn);
    let mut rebel = ThingTemplate::new("GLARebel");
    rebel.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.definitions.templates.insert("GLARebel".into(), rebel);

    let t1 = logic
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("t1");
    let t2 = logic
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            glam::Vec3::new(40.0, 0.0, 0.0),
        )
        .expect("t2");
    let uid = logic
        .create_object("GLARebel", Team::GLA, glam::Vec3::new(1.0, 0.0, 0.0))
        .expect("rebel");
    let gla_key = logic
        .host_object(t1)
        .map(|o| o.tunnel_system_key())
        .expect("t1 key");
    logic.economy.infrastructure.tunnel_network.on_tunnel_created(gla_key, t1);
    logic.economy.infrastructure.tunnel_network.on_tunnel_created(gla_key, t2);
    assert!(logic.economy.infrastructure.tunnel_network.record_enter(gla_key, uid, t1));
    if let Some((u, fixture_partition_u)) = logic.host_object_and_partition_mut(uid) {
        u.set_contained_by_with_partition_owner(Some(t1), true, fixture_partition_u);
    }
    logic.economy.infrastructure.tunnel_network.stamp_contained_by_frame(uid, 0);
    logic.timing.frame = 25;

    if let Some((o, ownership_events, fixture_partition_o)) =
        logic.host_object_ownership_partition_mut(t1)
    {
        o.set_team_and_owner_with_partition_owner(
            Team::USA,
            Some(0),
            ownership_events,
            fixture_partition_o,
        );
    }
    logic
        .on_capture_object(t1, Team::GLA, Team::USA)
        .expect("valid capture test fixture");

    assert!(logic.observations.construction.capture_tunnel_transfers > 0);
    assert_eq!(logic.observations.construction.capture_tunnel_last_ejects, 0);
    // Pool stays with GLA (second entrance remains).
    assert_eq!(logic.economy.infrastructure.tunnel_network.contain_count(gla_key), 1);
    assert_eq!(
        logic.host_object(uid).and_then(|u| u.transit.contained_by),
        Some(t2)
    );
    assert_eq!(
        logic.economy.infrastructure.tunnel_network.contained_by_frame(uid),
        Some(25),
        "capture remap must restart TimeForFullHeal"
    );
    let _ = t2;
}

#[test]
fn capture_object_idle_deselect_ai_sell() {
    use crate::ai::AIDifficulty;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(1, Team::GLA, "GLA AI", false));
    logic.add_ai_opponent(1, Team::GLA, AIDifficulty::Medium);

    let mut barracks = ThingTemplate::new("AmericaBarracks");
    barracks
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .add_kind_of(KindOf::Selectable)
        .set_health(1000.0)
        .set_authored_ai_update_interface(Some(true));
    logic.definitions.templates.insert("AmericaBarracks".into(), barracks);

    let id = logic
        .create_object_for_player("AmericaBarracks", 0, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("barracks");
    if let Some(p) = logic.roster.players.get_mut(&0) {
        p.selected_objects.push(id);
    }
    logic.host_object_mut(id).expect("barracks").select();
    assert!(logic.host_object(id).unwrap().status.selected);
    {
        let obj = logic.host_object_mut(id).expect("barracks");
        obj.set_ai_state(
            AIState::Attacking,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        obj.set_status_attacking(true);
    }
    // Object::setTeam to the capturing (AI) Player's Team, then onCapture.
    assert!(logic.transfer_object_to_player(id, 1).unwrap());

    logic
        .on_capture_object(id, Team::USA, Team::GLA)
        .expect("valid capture test fixture");

    let obj = logic.host_object(id).expect("barracks");
    assert_eq!(obj.ai_state(), AIState::Idle);
    assert!(!obj.status.attacking);
    assert!(
        logic
            .roster.players
            .get(&0)
            .map(|p| !p.selected_objects.contains(&id))
            .unwrap_or(false),
        "must deselect from former owner"
    );
    assert!(!obj.status.selected, "native object selection must clear");
    assert!(
        logic.is_object_being_sold(id) && obj.status.sold,
        "skirmish AI must auto-sell captured faction structure"
    );
}

#[test]
fn create_stamps_threat_value_not_build_cost_and_capture_restamps_mask() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(1, Team::GLA, "GLA", false));

    let mut barracks = ThingTemplate::new("ThreatStampBarracks");
    barracks
        .add_kind_of(KindOf::Structure)
        .set_health(1000.0)
        .set_cost(2000, 0);
    barracks.construction.threat_value = 3;
    barracks.vision.sight_range = 150.0;
    logic
        .definitions.templates
        .insert("ThreatStampBarracks".into(), barracks);

    let id = logic
        .create_object(
            "ThreatStampBarracks",
            Team::USA,
            glam::Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("barracks");
    {
        let obj = logic.host_object(id).expect("obj");
        assert_eq!(obj.sensors.vision.partition_cash_value, 2000);
        assert_eq!(
            obj.sensors.vision.partition_threat_value, 3,
            "addThreat uses getThreatValue, not BuildCost"
        );
        let stamp = obj.sensors.vision.partition_last_affect.expect("stamped on create");
        assert_eq!(stamp.threat, 3);
        assert_eq!(stamp.value, 2000);
        assert_eq!(stamp.mask, 1u32 << 0);
    }

    if let Some((obj, ownership_events, fixture_partition_obj)) =
        logic.host_object_ownership_partition_mut(id)
    {
        obj.set_team_and_owner_with_partition_owner(
            Team::GLA,
            Some(1),
            ownership_events,
            fixture_partition_obj,
        );
    }
    logic
        .on_capture_object(id, Team::USA, Team::GLA)
        .expect("valid capture test fixture");
    let stamp = logic
        .host_object(id)
        .and_then(|o| o.sensors.vision.partition_last_affect)
        .expect("restamped after capture");
    assert_eq!(stamp.threat, 3);
    assert_eq!(
        stamp.mask,
        1u32 << 1,
        "handlePartitionCellMaintenance must restamp new owner mask"
    );
}

#[test]
fn capture_kicks_transport_passengers_but_not_tunnel_pool() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(1, Team::GLA, "GLA", true));
    let mut humvee = ThingTemplate::new("AmericaVehicleHumvee");
    humvee.add_kind_of(KindOf::Vehicle).set_health(300.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleHumvee".into(), humvee);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let mut tn = ThingTemplate::new("GLATunnelNetwork");
    // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.
    tn.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    tn.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.definitions.templates.insert("GLATunnelNetwork".into(), tn);
    let mut rebel = ThingTemplate::new("GLARebel");
    rebel.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.definitions.templates.insert("GLARebel".into(), rebel);

    // Transport capture kick.
    let tid = logic
        .create_object(
            "AmericaVehicleHumvee",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("humvee");
    let rid = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(1.0, 0.0, 0.0),
        )
        .expect("ranger");
    if let Some(t) = logic.host_object_mut(tid) {
        assert!(t.add_occupant(rid));
    }
    if let Some((r, fixture_partition_r)) = logic.host_object_and_partition_mut(rid) {
        r.set_contained_by_with_partition_owner(Some(tid), true, fixture_partition_r);
        r.set_ai_state(
            AIState::Docked,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    logic.on_capture_kick_passengers(tid, Team::USA, Team::GLA);
    assert!(logic.observations.construction.capture_kick_outs > 0);
    assert!(
        logic
            .host_object(tid)
            .is_some_and(|t| t.transport_movement().pending_evacuate),
        "manned transport capture walk-exits via pending evacuate"
    );
    let r = logic.host_object(rid).expect("ranger");
    assert_eq!(r.transit.contained_by, Some(tid));
    assert_eq!(r.team, Team::USA); // passenger keeps team

    // Tunnel does not kick shared pool.
    let tnl = logic
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            glam::Vec3::new(50.0, 0.0, 0.0),
        )
        .expect("tn");
    let uid = logic
        .create_object("GLARebel", Team::GLA, glam::Vec3::new(51.0, 0.0, 0.0))
        .expect("rebel");
    let gla_key = logic
        .host_object(tnl)
        .map(|o| o.tunnel_system_key())
        .expect("tn key");
    assert!(logic.economy.infrastructure.tunnel_network.record_enter(gla_key, uid, tnl));
    let before = logic.observations.construction.capture_kick_outs;
    logic.on_capture_kick_passengers(tnl, Team::GLA, Team::USA);
    assert_eq!(logic.observations.construction.capture_kick_outs, before);
    assert_eq!(logic.economy.infrastructure.tunnel_network.contain_count(gla_key), 1);
}

#[test]
fn capture_team_flips_overlord_helix_portable_addon() {
    // C++ OverlordContain.cpp:227-235 / HelixContain.cpp:217-222.
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::China, "China", true));
    logic.add_player(Player::new(1, Team::USA, "USA", true));

    let mut ov = ThingTemplate::new("ChinaTankOverlord");
    ov.add_kind_of(KindOf::Vehicle).set_health(1100.0);
    ov.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Transport;
    ov.transport.contain_module.is_overlord_contain = true;
    ov.transport.contain_module.slots = Some(1);
    let mut portable = ThingTemplate::new("CapturePortableRider");
    portable.add_kind_of(KindOf::PortableStructure).set_health(100.0);
    logic.definitions.templates.insert(portable.name.clone(), portable);
    logic.definitions.templates.insert("ChinaTankOverlord".into(), ov);
    let overlord = logic
        .create_object(
            "ChinaTankOverlord",
            Team::China,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("overlord");
    let addon = logic.create_object("CapturePortableRider", Team::China, Vec3::ZERO)
        .expect("portable rider");
    logic.attach_overlord_portable_occupant(overlord, addon);
    assert_eq!(logic.host_object(addon).unwrap().team, Team::China);

    // Capture already flipped host owner (on_capture_object).
    if let Some((o, ownership_events, fixture_partition_o)) =
        logic.host_object_ownership_partition_mut(overlord)
    {
        o.set_team_and_owner_with_partition_owner(
            Team::USA,
            Some(1),
            ownership_events,
            fixture_partition_o,
        );
    }
    logic.on_capture_kick_passengers(overlord, Team::China, Team::USA);
    let addon_obj = logic.host_object(addon).expect("addon stays live");
    assert_eq!(addon_obj.team, Team::USA, "C++ setTeam portable rider");
    assert_eq!(addon_obj.owner_player_id, Some(1));
    assert_eq!(addon_obj.transit.contained_by, Some(overlord));
    assert_eq!(
        logic
            .host_object(overlord)
            .and_then(|o| o.transit.passengers.overlord_portable_occupant),
        Some(addon)
    );
    assert!(
        logic
            .host_object(overlord)
            .is_some_and(|o| o.contained_units().contains(&addon)),
        "portable stays attached"
    );

    let mut hx = ThingTemplate::new("ChinaHelix");
    hx.add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Aircraft)
        .set_health(400.0);
    hx.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Transport;
    hx.transport.contain_module.is_helix_contain = true;
    hx.transport.contain_module.slots = Some(5);
    logic.definitions.templates.insert("ChinaHelix".into(), hx);
    let helix = logic
        .create_object("ChinaHelix", Team::China, glam::Vec3::new(40.0, 0.0, 0.0))
        .expect("helix");
    let helix_addon = logic.create_object("CapturePortableRider", Team::China, Vec3::new(40.0, 0.0, 0.0))
        .expect("helix portable");
    logic.attach_overlord_portable_occupant(helix, helix_addon);
    if let Some((o, ownership_events, fixture_partition_o)) =
        logic.host_object_ownership_partition_mut(helix)
    {
        o.set_team_and_owner_with_partition_owner(
            Team::USA,
            Some(1),
            ownership_events,
            fixture_partition_o,
        );
    }
    logic.on_capture_kick_passengers(helix, Team::China, Team::USA);
    let ha = logic.host_object(helix_addon).expect("helix addon");
    assert_eq!(ha.team, Team::USA);
    assert_eq!(ha.transit.contained_by, Some(helix));
}

#[test]
fn helix_named_host_without_authored_contain_does_not_create_payload() {
    // A hull name alone cannot create or contain an unauthored portable rider.
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::China, "China", true));
    let mut t = ThingTemplate::new("TestHelix");
    t.add_kind_of(KindOf::Vehicle).set_health(400.0);
    logic.definitions.templates.insert("TestHelix".into(), t);
    let host = logic
        .create_object("TestHelix", Team::China, glam::Vec3::ZERO)
        .expect("host");
    assert!(!logic.host_object(host).unwrap().transit.passengers.is_helix_transport);
    logic.apply_upgrade_to_object(host, "Upgrade_ChinaHelixGattlingCannon");
    assert!(logic.host_object(host).unwrap().transit.passengers.overlord_portable_occupant.is_none());
}

#[test]
fn helix_containment_is_authored_not_inferred_from_name_or_weapon() {
    let mut logic = GameLogic::new();
    for (name, contain) in [("CustomFlyingCarrier", true), ("ChinaVehicleHelix", false)] {
        let mut template = ThingTemplate::new(name);
        template.add_kind_of(KindOf::Vehicle).add_kind_of(KindOf::Aircraft)
            .set_health(400.0).set_primary_weapon_name("HelixMinigunWeapon");
        if contain {
            template.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Transport;
            template.transport.contain_module.is_helix_contain = true;
            template.transport.contain_module.slots = Some(1);
        }
        logic.definitions.templates.insert(name.into(), template);
    }
    let authored = logic.create_object("CustomFlyingCarrier", Team::China, Vec3::ZERO).unwrap();
    let named = logic.create_object("ChinaVehicleHelix", Team::China, Vec3::ZERO).unwrap();
    assert!(logic.host_object(authored).unwrap().transit.passengers.is_helix_transport);
    assert!(!logic.host_object(named).unwrap().transit.passengers.is_helix_transport);
}
