//! DeliverPayload residual support-flight ownership regression tests.
//!
//! C++ citations — GeneralsMD/Code/GameEngine/Source/GameLogic/Object/ObjectCreationList.cpp,
//! `DeliverPayloadNugget::create` (the shared nugget behind SUPERWEAPON_LeafletDrop,
//! SUPERWEAPON_DaisyCutter/MOAB, SUPERWEAPON_AnthraxBomb and the other cargo-plane
//! deliveries):
//! - line 264: `Team* owner = primaryObj ? primaryObj->getControllingPlayer()->getDefaultTeam() : NULL;`
//! - line 360: `transport = TheThingFactory->newObject( ttn, owner );`
//! - line 437: `Object* payload = TheThingFactory->newObject( payloadTmpl, owner );`
//! - line 453: `Object* container = TheThingFactory->newObject( putInContainerTmpl, owner );`
//!
//! Every creation shares the invoker's EXACT controlling player and that player's
//! default Team. A faction-label lookup (`unique_player_id_for_team`) cannot
//! resolve it once two same-faction players share a skirmish.

use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
use glam::Vec3;

/// Two alive same-faction players make faction-only ownership resolution
/// ambiguous (`unique_player_id_for_team` returns None for the faction).
/// The non-first player "PlayerBravo" owns the invoker in every fixture.
fn add_two_usa_players(world: &mut GameLogic) {
    world.add_player(Player::new(0, Team::USA, "Alpha", true).with_script_identity("PlayerAlpha"));
    world.add_player(Player::new(1, Team::USA, "Bravo", false).with_script_identity("PlayerBravo"));
}

fn add_command_center_template(world: &mut GameLogic, name: &str) {
    let mut template = ThingTemplate::new(name);
    template.add_kind_of(KindOf::Structure).set_health(5000.0);
    world.definitions.templates.insert(name.to_string(), template);
}

#[test]
fn leaflet_transport_and_container_join_the_invokers_exact_controlling_player() {
    let mut world = GameLogic::new();
    add_two_usa_players(&mut world);
    add_command_center_template(&mut world, "AmericaCommandCenter");
    assert!(
        world.unique_player_id_for_team(Team::USA).is_none(),
        "fixture premise: two same-faction players defeat faction-label ownership"
    );
    // The invoker belongs to the NON-FIRST same-faction player.
    let cc_id = world
        .create_object_for_player("AmericaCommandCenter", 1, Vec3::new(0.0, 0.0, 0.0))
        .expect("command center");
    assert_eq!(world.objects[&cc_id].owner_player_id, Some(1));

    let jet = world
        .spawn_leaflet_b52_flight_with_effects(
            cc_id,
            Vec3::new(100.0, 0.0, 0.0),
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("leaflet B52 transport");
    let transport = world.host_object(jet).expect("transport object");
    // C++ ObjectCreationList.cpp:264/360 — transport owner is the invoker's
    // controlling player (player 1), never player 0 and never ownerless.
    assert_eq!(
        transport.owner_player_id,
        Some(1),
        "B52 must be controlled by the invoker's exact player, not the first same-faction player"
    );
    assert_eq!(transport.team, Team::USA, "faction label is unchanged");
    // C++ Player::getDefaultTeam — `team<playerName>` for that exact player.
    assert_eq!(
        transport.identity.team_instance_name, "teamPlayerBravo",
        "transport joins the controlling player's DEFAULT team"
    );

    let mut container_id = None;
    for f in 0..200 {
        world.timing.frame = f;
        world.update_leaflet_b52_flights();
        if container_id.is_none() {
            container_id = world
                .host_objects()
                .registered()
                .find(|(_, o)| o.effects.payload.leaflet_container)
                .map(|(id, _)| *id);
        }
        if container_id.is_some() {
            break;
        }
    }
    let container_id = container_id.expect("LeafletContainer must drop within 200 frames");
    let container = world.host_object(container_id).expect("container object");
    // C++ ObjectCreationList.cpp:453 — the container is created with the same
    // owner as the transport.
    assert_eq!(
        container.owner_player_id,
        Some(1),
        "LeafletContainer must be controlled by the invoker's exact player"
    );
    assert_eq!(
        container.identity.team_instance_name, "teamPlayerBravo",
        "container joins the controlling player's DEFAULT team"
    );
}

#[test]
fn daisy_cutter_transport_and_bomb_join_the_invokers_exact_controlling_player() {
    let mut world = GameLogic::new();
    add_two_usa_players(&mut world);
    add_command_center_template(&mut world, "AmericaCommandCenter");
    let cc_id = world
        .create_object_for_player("AmericaCommandCenter", 1, Vec3::new(0.0, 0.0, 0.0))
        .expect("command center");

    let jet = world
        .spawn_daisy_cutter_flight(
            cc_id,
            Vec3::new(180.0, 0.0, 0.0),
            crate::game_logic::host_daisy_cutter_flight::DaisyFlightPayloadTier::DaisyCutter,
        )
        .expect("daisy cutter transport");
    let transport = world.host_object(jet).expect("transport object");
    // C++ ObjectCreationList.cpp:264/360.
    assert_eq!(transport.owner_player_id, Some(1));
    assert_eq!(transport.identity.team_instance_name, "teamPlayerBravo");

    let mut bomb_id = None;
    for f in 0..500 {
        world.timing.frame = f;
        world.update_daisy_cutter_flights().unwrap();
        bomb_id = world
            .host_objects()
            .registered()
            .find(|(_, o)| o.effects.payload.daisy_cutter_bomb)
            .map(|(id, _)| *id);
        if bomb_id.is_some() {
            break;
        }
    }
    let bomb_id = bomb_id.expect("daisy cutter bomb must drop within 500 frames");
    let bomb = world.host_object(bomb_id).expect("bomb object");
    // C++ ObjectCreationList.cpp:437 — payload created with the transport's owner.
    assert_eq!(
        bomb.owner_player_id,
        Some(1),
        "daisy cutter bomb must be controlled by the invoker's exact player"
    );
    assert_eq!(bomb.identity.team_instance_name, "teamPlayerBravo");
}

#[test]
fn anthrax_transport_joins_the_invokers_exact_controlling_player() {
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::GLA, "Alpha", true).with_script_identity("PlayerAlpha"));
    world.add_player(Player::new(1, Team::GLA, "Bravo", false).with_script_identity("PlayerBravo"));
    add_command_center_template(&mut world, "GLACommandCenter");
    assert!(world.unique_player_id_for_team(Team::GLA).is_none());
    let cc_id = world
        .create_object_for_player("GLACommandCenter", 1, Vec3::new(0.0, 0.0, 0.0))
        .expect("command center");

    let jet = world
        .spawn_anthrax_bomb_flight(cc_id, Vec3::new(150.0, 0.0, 0.0))
        .expect("anthrax cargo plane");
    let transport = world.host_object(jet).expect("transport object");
    // C++ ObjectCreationList.cpp:264/360 — identical nugget, exact player.
    assert_eq!(
        transport.owner_player_id,
        Some(1),
        "anthrax transport must be controlled by the invoker's exact player"
    );
    assert_eq!(transport.identity.team_instance_name, "teamPlayerBravo");
}

/// Two alive same-faction China players make faction-only ownership resolution
/// ambiguous for the China cargo-plane powers (ClusterMines / EMPPulse).
fn add_two_china_players(world: &mut GameLogic) {
    world.add_player(Player::new(0, Team::China, "Alpha", true).with_script_identity("PlayerAlpha"));
    world.add_player(Player::new(1, Team::China, "Bravo", false).with_script_identity("PlayerBravo"));
}

#[test]
fn cluster_mines_transport_and_bomb_join_the_invokers_exact_controlling_player() {
    let mut world = GameLogic::new();
    add_two_china_players(&mut world);
    add_command_center_template(&mut world, "ChinaCommandCenter");
    assert!(
        world.unique_player_id_for_team(Team::China).is_none(),
        "fixture premise: two same-faction players defeat faction-label ownership"
    );
    // The invoker belongs to the NON-FIRST same-faction player.
    let cc_id = world
        .create_object_for_player("ChinaCommandCenter", 1, Vec3::new(0.0, 0.0, 0.0))
        .expect("command center");
    assert_eq!(world.objects[&cc_id].owner_player_id, Some(1));

    let jet = world
        .spawn_cluster_mines_flight(cc_id, Vec3::new(150.0, 0.0, 0.0))
        .expect("cluster mines cargo plane");
    let transport = world.host_object(jet).expect("transport object");
    // C++ ObjectCreationList.cpp:264/360 — SUPERWEAPON_ClusterMines is a
    // DeliverPayload nugget; the transport owner is the invoker's controlling
    // player (player 1), never player 0 and never ownerless.
    assert_eq!(
        transport.owner_player_id,
        Some(1),
        "cluster mines transport must be controlled by the invoker's exact player"
    );
    assert_eq!(transport.team, Team::China, "faction label is unchanged");
    // C++ Player::getDefaultTeam — `team<playerName>` for that exact player.
    assert_eq!(
        transport.identity.team_instance_name, "teamPlayerBravo",
        "transport joins the controlling player's DEFAULT team"
    );

    let mut bomb_id = None;
    for f in 0..400 {
        world.timing.frame = f;
        world.update_cluster_mines_flights().unwrap();
        bomb_id = world
            .host_objects()
            .registered()
            .find(|(_, o)| o.effects.payload.cluster_mines_bomb)
            .map(|(id, _)| *id);
        if bomb_id.is_some() {
            break;
        }
    }
    let bomb_id = bomb_id.expect("ClusterMinesBomb must drop within 400 frames");
    let bomb = world.host_object(bomb_id).expect("bomb object");
    // C++ ObjectCreationList.cpp:437 — payload created with the same owner as
    // the transport.
    assert_eq!(
        bomb.owner_player_id,
        Some(1),
        "ClusterMinesBomb must be controlled by the invoker's exact player"
    );
    assert_eq!(
        bomb.identity.team_instance_name, "teamPlayerBravo",
        "bomb joins the controlling player's DEFAULT team"
    );
}

#[test]
fn emp_pulse_transport_and_bomb_join_the_invokers_exact_controlling_player() {
    let mut world = GameLogic::new();
    add_two_china_players(&mut world);
    add_command_center_template(&mut world, "ChinaCommandCenter");
    assert!(
        world.unique_player_id_for_team(Team::China).is_none(),
        "fixture premise: two same-faction players defeat faction-label ownership"
    );
    // The invoker belongs to the NON-FIRST same-faction player.
    let cc_id = world
        .create_object_for_player("ChinaCommandCenter", 1, Vec3::new(0.0, 0.0, 0.0))
        .expect("command center");
    assert_eq!(world.objects[&cc_id].owner_player_id, Some(1));

    let jet = world
        .spawn_emp_pulse_flight_with_effects(
            cc_id,
            Vec3::new(140.0, 0.0, 0.0),
            1,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("emp pulse cargo plane");
    let transport = world.host_object(jet).expect("transport object");
    // C++ ObjectCreationList.cpp:264/360 — SUPERWEAPON_EMPPulse is a
    // DeliverPayload nugget; the transport owner is the invoker's controlling
    // player (player 1), never player 0 and never ownerless.
    assert_eq!(
        transport.owner_player_id,
        Some(1),
        "emp pulse transport must be controlled by the invoker's exact player"
    );
    assert_eq!(transport.team, Team::China, "faction label is unchanged");
    // C++ Player::getDefaultTeam — `team<playerName>` for that exact player.
    assert_eq!(
        transport.identity.team_instance_name, "teamPlayerBravo",
        "transport joins the controlling player's DEFAULT team"
    );

    let mut bomb_id = None;
    for f in 0..400 {
        world.timing.frame = f;
        world.update_emp_pulse_flights().unwrap();
        bomb_id = world
            .host_objects()
            .registered()
            .find(|(_, o)| o.effects.payload.emp_pulse_bomb)
            .map(|(id, _)| *id);
        if bomb_id.is_some() {
            break;
        }
    }
    let bomb_id = bomb_id.expect("EMPPulseBomb must drop within 400 frames");
    let bomb = world.host_object(bomb_id).expect("bomb object");
    // C++ ObjectCreationList.cpp:437 — payload created with the same owner as
    // the transport.
    assert_eq!(
        bomb.owner_player_id,
        Some(1),
        "EMPPulseBomb must be controlled by the invoker's exact player"
    );
    assert_eq!(
        bomb.identity.team_instance_name, "teamPlayerBravo",
        "bomb joins the controlling player's DEFAULT team"
    );
}

#[test]
fn carpet_bomb_transport_and_payload_join_the_invokers_exact_controlling_player() {
    let mut world = GameLogic::new();
    add_two_usa_players(&mut world);
    add_command_center_template(&mut world, "AmericaCommandCenter");
    assert!(
        world.unique_player_id_for_team(Team::USA).is_none(),
        "fixture premise: two same-faction players defeat faction-label ownership"
    );
    // The invoker belongs to the NON-FIRST same-faction player.
    let cc_id = world
        .create_object_for_player("AmericaCommandCenter", 1, Vec3::new(0.0, 0.0, 0.0))
        .expect("command center");
    assert_eq!(world.objects[&cc_id].owner_player_id, Some(1));

    let jet = world
        .spawn_carpet_bomb_flight(
            cc_id,
            Vec3::new(200.0, 0.0, 0.0),
            crate::game_logic::special_power_strikes::CarpetBombFactionTier::America,
        )
        .expect("carpet bomb B52");
    let transport = world.host_object(jet).expect("transport object");
    // C++ ObjectCreationList.cpp:264/360 — SUPERWEAPON_CarpetBomb is a
    // DeliverPayload nugget; the transport owner is the invoker's controlling
    // player (player 1), never player 0 and never ownerless.
    assert_eq!(
        transport.owner_player_id,
        Some(1),
        "carpet bomb transport must be controlled by the invoker's exact player"
    );
    assert_eq!(transport.team, Team::USA, "faction label is unchanged");
    // C++ Player::getDefaultTeam — `team<playerName>` for that exact player.
    assert_eq!(
        transport.identity.team_instance_name, "teamPlayerBravo",
        "transport joins the controlling player's DEFAULT team"
    );

    let mut bomb_id = None;
    for f in 0..400 {
        world.timing.frame = f;
        world.update_carpet_bomb_flights().unwrap();
        bomb_id = world
            .host_objects()
            .registered()
            .find(|(_, o)| o.effects.payload.carpet_bomb_payload)
            .map(|(id, _)| *id);
        if bomb_id.is_some() {
            break;
        }
    }
    let bomb_id = bomb_id.expect("CarpetBomb payload must drop within 400 frames");
    let bomb = world.host_object(bomb_id).expect("bomb object");
    // C++ ObjectCreationList.cpp:437 — payload created with the same owner as
    // the transport; the transport is alive at drop time, so its exact
    // controller is the owner residual.
    assert_eq!(
        bomb.owner_player_id,
        Some(1),
        "CarpetBomb payload must be controlled by the invoker's exact player"
    );
    assert_eq!(
        bomb.identity.team_instance_name, "teamPlayerBravo",
        "payload joins the controlling player's DEFAULT team"
    );
}

// ---------------------------------------------------------------------------
// CreateObject-nugget residual ownership regression tests.
//
// C++ citations — GeneralsMD/Code/GameEngine/Source/GameLogic/Object/ObjectCreationList.cpp,
// `GenericObjectCreationNugget::reallyCreate` (the CreateObject nugget behind
// SUPERWEAPON_Frenzy*, SUPERWEAPON_GPSScrambler, SUPERWEAPON_EmergencyRepair*
// and OCL_EMPPulseEffectSpheroids):
// - lines 1302-1305: `if( sourceObj && sourceObj->getControllingPlayer() )
//   debrisOwner = sourceObj->getControllingPlayer()->getDefaultTeam();`
// - line 1345: `TheThingFactory->newObject( objectININame, debrisOwner );`
// OCLSpecialPower.cpp:163-185 fires those OCLs with the invoker as primary, so
// the created object joins the invoker's EXACT controlling player's default
// Team — never a faction-label lookup once two same-faction players share a
// skirmish.
// ---------------------------------------------------------------------------

#[test]
fn emp_pulse_spheroid_joins_the_producers_exact_controlling_player() {
    let mut world = GameLogic::new();
    add_two_china_players(&mut world);
    add_command_center_template(&mut world, "ChinaCommandCenter");
    assert!(
        world.unique_player_id_for_team(Team::China).is_none(),
        "fixture premise: two same-faction players defeat faction-label ownership"
    );
    // The producer (invoker) belongs to the NON-FIRST same-faction player.
    let cc_id = world
        .create_object_for_player("ChinaCommandCenter", 1, Vec3::new(0.0, 0.0, 0.0))
        .expect("command center");
    assert_eq!(world.objects[&cc_id].owner_player_id, Some(1));

    let spheroid_id = world
        .spawn_emp_pulse_spheroid_with_effects(
            Vec3::new(100.0, 0.0, 100.0),
            cc_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("EMP pulse spheroid");
    let spheroid = world.host_object(spheroid_id).expect("spheroid object");
    // C++ ObjectCreationList.cpp:1302-1305/1345 — the spheroid owner is the
    // source object's exact controlling player (player 1), never player 0 and
    // never ownerless.
    assert_eq!(
        spheroid.owner_player_id,
        Some(1),
        "EMP spheroid must be controlled by the producer's exact player"
    );
    assert_eq!(spheroid.team, Team::China, "faction label is unchanged");
    assert_eq!(
        spheroid.identity.team_instance_name, "teamPlayerBravo",
        "spheroid joins the controlling player's DEFAULT team"
    );
}

#[test]
fn frenzy_marker_joins_the_invokers_exact_controlling_player() {
    let mut world = GameLogic::new();
    add_two_china_players(&mut world);
    add_command_center_template(&mut world, "ChinaCommandCenter");
    assert!(world.unique_player_id_for_team(Team::China).is_none());
    let cc_id = world
        .create_object_for_player("ChinaCommandCenter", 1, Vec3::new(0.0, 0.0, 0.0))
        .expect("command center");

    let marker_id = world
        .spawn_frenzy_invisible_marker(
            Team::China,
            Vec3::new(100.0, 0.0, 100.0),
            crate::game_logic::host_frenzy::HostFrenzyLevel::One,
            Some(cc_id),
        )
        .expect("frenzy invisible marker");
    let marker = world.host_object(marker_id).expect("marker object");
    // C++ ObjectCreationList.cpp:1302-1305/1345 with OCLSpecialPower.cpp:163-185 —
    // the invoker is the nugget primary, so the marker owner is the invoker's
    // exact controlling player (player 1), never player 0 and never ownerless.
    assert_eq!(
        marker.owner_player_id,
        Some(1),
        "frenzy marker must be controlled by the invoker's exact player"
    );
    assert_eq!(marker.team, Team::China, "faction label is unchanged");
    assert_eq!(
        marker.identity.team_instance_name, "teamPlayerBravo",
        "marker joins the controlling player's DEFAULT team"
    );
}

#[test]
fn frenzy_marker_with_no_invoker_object_keeps_legacy_team_only_fallback() {
    let mut world = GameLogic::new();
    add_two_china_players(&mut world);
    // Script/test convenience path with no C++ analog: caster_id None must not
    // fail closed — byte-identical legacy creation (the faction-label lookup
    // finds no unique player with two same-faction players, so the marker is
    // ownerless exactly as before the fix).
    let marker_id = world
        .spawn_frenzy_invisible_marker(
            Team::China,
            Vec3::new(100.0, 0.0, 100.0),
            crate::game_logic::host_frenzy::HostFrenzyLevel::One,
            None,
        )
        .expect("legacy fallback still creates the marker");
    let marker = world.host_object(marker_id).expect("marker object");
    assert_eq!(
        marker.owner_player_id, None,
        "no invoker means no exact owner"
    );
    assert_eq!(marker.team, Team::China, "faction label is unchanged");
}

#[test]
fn frenzy_marker_with_missing_invoker_object_creates_nothing() {
    let mut world = GameLogic::new();
    add_two_china_players(&mut world);
    add_command_center_template(&mut world, "ChinaCommandCenter");
    let cc_id = world
        .create_object_for_player("ChinaCommandCenter", 1, Vec3::new(0.0, 0.0, 0.0))
        .expect("command center");
    // Remove the invoker object entirely: a present-but-missing source matches
    // the landed deliver-payload rule (C++ ObjectCreationList.cpp:258-262 —
    // no primary object means nothing is created).
    world.destroy_object(cc_id).unwrap();
    world.process_destroy_list();
    assert!(world.host_object(cc_id).is_none());
    assert!(
        world
            .spawn_frenzy_invisible_marker(
                Team::China,
                Vec3::new(100.0, 0.0, 100.0),
                crate::game_logic::host_frenzy::HostFrenzyLevel::One,
                Some(cc_id),
            )
            .is_none(),
        "missing invoker object must create no marker"
    );
}

#[test]
fn gps_scrambler_marker_joins_the_invokers_exact_controlling_player() {
    let mut world = GameLogic::new();
    add_two_china_players(&mut world);
    add_command_center_template(&mut world, "ChinaCommandCenter");
    assert!(world.unique_player_id_for_team(Team::China).is_none());
    let cc_id = world
        .create_object_for_player("ChinaCommandCenter", 1, Vec3::new(0.0, 0.0, 0.0))
        .expect("command center");

    let marker_id = world
        .spawn_gps_scrambler_marker_with_effects(
            Team::China,
            Vec3::new(100.0, 0.0, 100.0),
            Some(cc_id),
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("gps scrambler invisible marker");
    let marker = world.host_object(marker_id).expect("marker object");
    // C++ ObjectCreationList.cpp:1302-1305/1345 with OCLSpecialPower.cpp:163-185.
    assert_eq!(
        marker.owner_player_id,
        Some(1),
        "gps scrambler marker must be controlled by the invoker's exact player"
    );
    assert_eq!(marker.team, Team::China, "faction label is unchanged");
    assert_eq!(
        marker.identity.team_instance_name, "teamPlayerBravo",
        "marker joins the controlling player's DEFAULT team"
    );
}

#[test]
fn emergency_repair_marker_joins_the_invokers_exact_controlling_player() {
    let mut world = GameLogic::new();
    add_two_china_players(&mut world);
    add_command_center_template(&mut world, "ChinaCommandCenter");
    assert!(world.unique_player_id_for_team(Team::China).is_none());
    let cc_id = world
        .create_object_for_player("ChinaCommandCenter", 1, Vec3::new(0.0, 0.0, 0.0))
        .expect("command center");

    let marker_id = world
        .spawn_emergency_repair_marker_with_effects(
            Team::China,
            Vec3::new(100.0, 0.0, 100.0),
            crate::game_logic::host_emergency_repair::HostEmergencyRepairLevel::One,
            Some(cc_id),
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("emergency repair invisible marker");
    let marker = world.host_object(marker_id).expect("marker object");
    // C++ ObjectCreationList.cpp:1302-1305/1345 with OCLSpecialPower.cpp:163-185.
    assert_eq!(
        marker.owner_player_id,
        Some(1),
        "emergency repair marker must be controlled by the invoker's exact player"
    );
    assert_eq!(marker.team, Team::China, "faction label is unchanged");
    assert_eq!(
        marker.identity.team_instance_name, "teamPlayerBravo",
        "marker joins the controlling player's DEFAULT team"
    );
}

// C++ GenerateMinefieldBehavior.cpp:229/291/319/384 — placeMines joins each
// mine to `obj->getControllingPlayer()->getDefaultTeam()`; with two
// same-faction players that is the exact controlling player, not the first
// faction match.
#[test]
fn land_mine_joins_the_producers_exact_controlling_player() {
    let mut world = GameLogic::new();
    add_two_china_players(&mut world);
    add_command_center_template(&mut world, "ChinaCommandCenter");
    assert!(world.unique_player_id_for_team(Team::China).is_none());
    // The producer (generating object) belongs to the NON-FIRST same-faction player.
    let cc_id = world
        .create_object_for_player("ChinaCommandCenter", 1, Vec3::new(0.0, 0.0, 0.0))
        .expect("command center");
    assert_eq!(world.objects[&cc_id].owner_player_id, Some(1));

    let mine_id = world
        .place_land_mine(Team::China, Vec3::new(50.0, 0.0, 50.0), Some(cc_id))
        .expect("land mine");
    let mine = world.host_object(mine_id).expect("mine object");
    assert_eq!(
        mine.owner_player_id,
        Some(1),
        "land mine must be controlled by the producer's exact player"
    );
    assert_eq!(mine.team, Team::China, "faction label is unchanged");
    assert_eq!(
        mine.identity.team_instance_name, "teamPlayerBravo",
        "mine joins the controlling player's DEFAULT team"
    );
}
