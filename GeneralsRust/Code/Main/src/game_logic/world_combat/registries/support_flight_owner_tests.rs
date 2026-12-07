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
    world.templates.insert(name.to_string(), template);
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
        .spawn_leaflet_b52_flight(cc_id, Vec3::new(100.0, 0.0, 0.0))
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
        transport.team_instance_name, "teamPlayerBravo",
        "transport joins the controlling player's DEFAULT team"
    );

    let mut container_id = None;
    for f in 0..200 {
        world.frame = f;
        world.update_leaflet_b52_flights();
        if container_id.is_none() {
            container_id = world
                .host_objects()
                .registered()
                .find(|(_, o)| o.leaflet_container)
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
        container.team_instance_name, "teamPlayerBravo",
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
    assert_eq!(transport.team_instance_name, "teamPlayerBravo");

    let mut bomb_id = None;
    for f in 0..500 {
        world.frame = f;
        world.update_daisy_cutter_flights().unwrap();
        bomb_id = world
            .host_objects()
            .registered()
            .find(|(_, o)| o.daisy_cutter_bomb)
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
    assert_eq!(bomb.team_instance_name, "teamPlayerBravo");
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
    assert_eq!(transport.team_instance_name, "teamPlayerBravo");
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
        transport.team_instance_name, "teamPlayerBravo",
        "transport joins the controlling player's DEFAULT team"
    );

    let mut bomb_id = None;
    for f in 0..400 {
        world.frame = f;
        world.update_cluster_mines_flights().unwrap();
        bomb_id = world
            .host_objects()
            .registered()
            .find(|(_, o)| o.cluster_mines_bomb)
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
        bomb.team_instance_name, "teamPlayerBravo",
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
        .spawn_emp_pulse_flight(cc_id, Vec3::new(140.0, 0.0, 0.0), 1)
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
        transport.team_instance_name, "teamPlayerBravo",
        "transport joins the controlling player's DEFAULT team"
    );

    let mut bomb_id = None;
    for f in 0..400 {
        world.frame = f;
        world.update_emp_pulse_flights().unwrap();
        bomb_id = world
            .host_objects()
            .registered()
            .find(|(_, o)| o.emp_pulse_bomb)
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
        bomb.team_instance_name, "teamPlayerBravo",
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
        transport.team_instance_name, "teamPlayerBravo",
        "transport joins the controlling player's DEFAULT team"
    );

    let mut bomb_id = None;
    for f in 0..400 {
        world.frame = f;
        world.update_carpet_bomb_flights().unwrap();
        bomb_id = world
            .host_objects()
            .registered()
            .find(|(_, o)| o.carpet_bomb_payload)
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
        bomb.team_instance_name, "teamPlayerBravo",
        "payload joins the controlling player's DEFAULT team"
    );
}
