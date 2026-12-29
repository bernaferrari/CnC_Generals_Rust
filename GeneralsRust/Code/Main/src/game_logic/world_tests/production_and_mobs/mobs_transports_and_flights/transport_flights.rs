use super::*;

#[test]
fn combat_chinook_capacity_and_flags_installed() {
    let mut game_logic = GameLogic::new();
    let chinook_id = create_test_combat_chinook(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    let chinook = game_logic.host_object(chinook_id).expect("chinook");
    assert!(chinook.is_combat_chinook_style_container());
    assert!(chinook.can_contain());
    assert_eq!(
        chinook.transport_capacity(),
        crate::game_logic::host_combat_chinook::COMBAT_CHINOOK_TRANSPORT_SLOTS
    );
    assert!(chinook.transit.passengers.passengers_allowed_to_fire);
    assert!(chinook.transit.passengers.armed_riders_upgrade_weapon_set);
    assert!(!chinook.test_weapon_condition(3));
    assert!(
        chinook.is_kind_of(KindOf::Attackable),
        "Combat Chinook KindOf residual includes CAN_ATTACK"
    );
}

#[test]
fn combat_chinook_enter_sets_docked_and_upgrades_weapon_set() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    // C++ TransportContain.cpp:105 "only OUR OWN units can be transported":
    // the exact-controller gate needs a registered controlling player.
    game_logic.add_player(crate::game_logic::Player::new(0, crate::game_logic::Team::USA, "USA", true));
    ensure_test_infantry_template(&mut game_logic);
    let chinook_id = create_test_combat_chinook(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");
    // Armed rider (rifle) so ArmedRidersUpgradeMyWeaponSet applies.
    {
        let unit = game_logic.host_object_mut(infantry_id).unwrap();
        crate::fixture_content::arm_with_stats(
            unit,
            crate::game_logic::Weapon {
                damage: 25.0,
                range: 100.0,
                reload_time: 0.5,
                ..Default::default()
            },
        );
        unit.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: chinook_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![infantry_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    game_logic
        .update_ai(&[infantry_id, chinook_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");

    let chinook = game_logic.host_object(chinook_id).expect("chinook after");
    assert!(chinook.contained_units().contains(&infantry_id));
    assert_eq!(chinook.transport_count(), 1);
    assert!(
        chinook.test_weapon_condition(3),
        "armed riders must upgrade Combat Chinook weapon set"
    );
    assert!(
        chinook.armament.weapon.is_some(),
        "PLAYER_UPGRADE residual binds ListeningOutpost dummy weapon"
    );
    let dummy = chinook.armament.weapon.as_ref().unwrap();
    assert!(
        crate::game_logic::host_combat_chinook::is_passenger_dummy_weapon(dummy),
        "Combat Chinook dummy must be ListeningOutpost residual (damage ~0.1)"
    );
    assert!(
        (dummy.damage - crate::game_logic::host_combat_chinook::LISTENING_OUTPOST_DUMMY_DAMAGE)
            .abs()
            < f32::EPSILON
    );

    let infantry = game_logic.host_object(infantry_id).expect("infantry after");
    assert_eq!(infantry.ai_state(), AIState::Docked);
    assert_eq!(infantry.transit.contained_by, Some(chinook_id));
    assert_eq!(game_logic.combat_chinook_loads(), 1);
    assert_eq!(
        game_logic.transport_loads(),
        0,
        "Combat Chinook load must not count as generic transport load"
    );
    assert_eq!(
        game_logic.battle_bus_loads(),
        0,
        "Combat Chinook load must not count as Battle Bus load"
    );
    assert!(
        game_logic.combat_chinook_weapon_set_upgrades() >= 1,
        "weapon-set upgrade residual counter must advance"
    );
}

#[test]
fn a10_transport_pose_uses_the_receiving_world_after_id_collision() {
    use crate::game_logic::special_power_strikes::A10StrikeScienceTier;
    use game_engine::common::ascii_string::AsciiString;
    use glam::IVec3 as ICoord3D;
    use game_engine::polygon_trigger::PolygonTrigger;

    fn make_world(
        trigger_id: i32,
        min_x: i32,
    ) -> (GameLogic, crate::game_logic::ObjectId, PolygonTrigger) {
        let mut logic = GameLogic::new();
        logic.override_world_size(4000.0, 4000.0);
        ensure_test_player_for_team(&mut logic, Team::USA);
        let trigger = PolygonTrigger::new(
            trigger_id,
            AsciiString::from(format!("A10PoseArea{trigger_id}").as_str()),
            vec![
                ICoord3D::new(min_x, -10, 0),
                ICoord3D::new(min_x + 20, -10, 0),
                ICoord3D::new(min_x + 20, 10, 0),
                ICoord3D::new(min_x, 10, 0),
            ],
        );
        logic
            .host_trigger_world
            .lock()
            .expect("trigger owner")
            .set_trigger_areas(&[trigger.clone()]);
        let mut command_center = ThingTemplate::new("AmericaCommandCenter");
        command_center
            .add_kind_of(crate::game_logic::KindOf::Structure)
            .set_health(5000.0);
        logic
            .definitions.templates
            .insert("AmericaCommandCenter".into(), command_center);
        let source = logic
            .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
            .expect("command center");
        let jet = logic
            .spawn_a10_strike_flight(
                source,
                Vec3::new(1200.0, 0.0, 0.0),
                A10StrikeScienceTier::Level1,
            )
            .expect("A10 transport");
        (logic, jet, trigger)
    }

    // The A10 launches from the closest map edge (world_min.x = -2000) and
    // advances 22.0/frame toward the target, so its first pose lands near
    // x = -1978; the receiving trigger area covers that cell.
    let (mut receiving, receiving_jet, receiving_area) = make_world(19101, -1990);
    let (mut peer, peer_jet, peer_area) = make_world(19102, 500);
    assert_eq!(
        receiving_jet, peer_jet,
        "world-local actor IDs intentionally collide"
    );

    let launch = receiving
        .host_object(receiving_jet)
        .expect("receiving transport")
        .get_position();
    receiving.timing.frame = 1;
    let _ = receiving.update_a10_strike_flights();
    let moved = receiving
        .host_object(receiving_jet)
        .expect("transport survives first movement")
        .get_position();
    // DeliverPayloadAIUpdate transports advance at a fixed 22.0/frame toward
    // the target; the spawn edge is the closest world bound, so assert the
    // step, not an absolute coordinate.
    assert!(
        (moved.x - launch.x - 22.0).abs() < 0.01,
        "unexpected first A10 step: {launch:?} -> {moved:?}"
    );
    assert!(receiving
        .host_trigger_world
        .lock()
        .expect("receiving trigger owner")
        .did_enter(receiving_jet.0, &receiving_area, receiving.timing.frame));
    assert!(!peer
        .host_trigger_world
        .lock()
        .expect("peer trigger owner")
        .did_enter(peer_jet.0, &peer_area, receiving.timing.frame));
}
