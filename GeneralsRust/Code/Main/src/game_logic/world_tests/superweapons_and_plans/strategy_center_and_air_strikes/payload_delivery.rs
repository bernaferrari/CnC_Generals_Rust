use super::*;

#[test]
fn emp_pulse_flight_disables_on_impact() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    ensure_test_player_for_team(&mut logic, Team::USA);
    if let Some(p) = logic.get_player_mut(1) {
        p.unlock_science("SCIENCE_EMPPulse");
    }
    let mut cc = crate::game_logic::ThingTemplate::new("ChinaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("ChinaCommandCenter".into(), cc);
    let mut foe_t = crate::game_logic::ThingTemplate::new("AmericaTankCrusader");
    foe_t.add_kind_of(KindOf::Vehicle).set_health(500.0);
    logic.definitions.templates.insert("AmericaTankCrusader".into(), foe_t);
    let cc_id = logic
        .create_object("ChinaCommandCenter", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let foe = logic
        .create_object("AmericaTankCrusader", Team::USA, Vec3::new(140.0, 0.0, 0.0))
        .unwrap();
    assert!(!logic.host_object(foe).unwrap().is_disabled());
    assert!(logic.activate_emp_pulse(1, Vec3::new(140.0, 0.0, 0.0), Some(cc_id)));
    assert!(logic.special_ops.deliveries.emp_pulse.transports_spawned >= 1);
    // Not yet disabled until bomb impact.
    assert!(
        !logic.host_object(foe).unwrap().is_disabled()
            || logic.emp_pulses().activation_count() == 0
    );
    for f in 0..400 {
        logic.timing.frame = f;
        let _ = logic.update_emp_pulse_flights();
        // C++ EMPUpdate fires doDisableAttack StartFadeTime (9 frames) after
        // the spheroid spawns, so the disable trails the bomb detonation.
        if logic.special_ops.deliveries.emp_pulse.detonations >= 1
            && (logic
                .host_object(foe)
                .map(|o| o.is_disabled())
                .unwrap_or(false)
                || logic.emp_pulses().disable_count() > 0)
        {
            break;
        }
    }
    assert!(logic.special_ops.deliveries.emp_pulse.bombs_dropped >= 1);
    assert!(logic.special_ops.deliveries.emp_pulse.detonations >= 1);
    assert!(
        logic
            .host_object(foe)
            .map(|o| o.is_disabled())
            .unwrap_or(false)
            || logic.emp_pulses().disable_count() > 0
    );
}

#[test]
fn cluster_mines_flight_places_field() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let mut cc = crate::game_logic::ThingTemplate::new("ChinaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("ChinaCommandCenter".into(), cc);
    let cc_id = logic
        .create_object("ChinaCommandCenter", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let jet = logic
        .spawn_cluster_mines_flight(cc_id, Vec3::new(180.0, 0.0, 0.0))
        .expect("cargo");
    assert!(
        matches!(
            logic.host_object(jet).unwrap().cargo_payload(),
            Some(crate::game_logic::host_deliver_payload::CargoPayload::ClusterMines)
        )
    );
    {
        let o = logic.host_object(jet).unwrap();
        let p = o.get_position();
        let (min, max) = logic.world_bounds();
        let on_edge = (p.x - min.x).abs() < 1.0
            || (p.x - max.x).abs() < 1.0
            || (p.z - min.z).abs() < 1.0
            || (p.z - max.z).abs() < 1.0;
        assert!(on_edge, "cluster cargo must spawn at map edge, pos={p:?}");
        assert!(
            o.display.appearance.radius_decal_update
                .as_ref()
                .is_some_and(|rd| !rd.delivery_decal.is_empty()),
            "inbound cluster DeliveryDecal ring missing"
        );
    }
    assert!(logic.special_ops.deliveries.cluster_mines.transports_spawned >= 1);
    assert!(
        logic.special_power_strikes().view_object_count() >= 1,
        "Cluster Mines must spawn SpecialPowerViewObject at the drop"
    );
    let vo = &logic.special_power_strikes().view_objects()[0];
    assert!((vo.range - 250.0).abs() < 0.1);
    assert_eq!(vo.duration_frames(), 900);
    assert_eq!(vo.source_object, cc_id);
    let mines_before = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.identity.template_name.contains("Mine") || o.identity.template_name.contains("mine"))
        .count();
    for f in 0..400 {
        logic.timing.frame = f;
        let _ = logic.update_cluster_mines_flights();
        if logic.special_ops.deliveries.cluster_mines.minefields_placed >= 1 {
            break;
        }
    }
    assert!(logic.special_ops.deliveries.cluster_mines.bombs_dropped >= 1);
    assert!(logic.special_ops.deliveries.cluster_mines.minefields_placed >= 1);
    assert!(logic.special_ops.deliveries.cluster_mines.mines_spawned >= 1);
    let mines_after = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.identity.template_name.contains("Mine") || o.identity.template_name.contains("mine"))
        .count();
    assert!(
        mines_after > mines_before,
        "mines should be placed after bomb impact"
    );
}

#[test]
fn anthrax_bomb_flight_drops_payload() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::GLA);
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = crate::game_logic::ThingTemplate::new("GLACommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("GLACommandCenter".into(), cc);
    let mut foe_t = crate::game_logic::ThingTemplate::new("AmericaTankCrusader");
    foe_t.add_kind_of(KindOf::Vehicle).set_health(500.0);
    logic.definitions.templates.insert("AmericaTankCrusader".into(), foe_t);
    let cc_id = logic
        .create_object("GLACommandCenter", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let foe = logic
        .create_object("AmericaTankCrusader", Team::USA, Vec3::new(150.0, 0.0, 0.0))
        .unwrap();
    let hp0 = logic.host_object(foe).unwrap().active_body_ledger.health.current;
    let jet = logic
        .spawn_anthrax_bomb_flight(cc_id, Vec3::new(150.0, 0.0, 0.0))
        .expect("cargo");
    {
        let o = logic.host_object(jet).unwrap();
        let p = o.get_position();
        let (min, max) = logic.world_bounds();
        let on_edge = (p.x - min.x).abs() < 1.0
            || (p.x - max.x).abs() < 1.0
            || (p.z - min.z).abs() < 1.0
            || (p.z - max.z).abs() < 1.0;
        assert!(on_edge, "anthrax cargo must spawn at map edge, pos={p:?}");
        assert!(
            o.display.appearance.radius_decal_update
                .as_ref()
                .is_some_and(|rd| !rd.delivery_decal.is_empty()),
            "inbound anthrax DeliveryDecal ring missing"
        );
    }
    assert!(
        matches!(
            logic.host_object(jet).unwrap().cargo_payload(),
            Some(crate::game_logic::host_deliver_payload::CargoPayload::Anthrax(_))
        )
    );
    assert!(logic.special_ops.deliveries.anthrax_bomb.transports_spawned >= 1);
    for f in 0..400 {
        logic.timing.frame = f;
        let _ = logic.update_anthrax_bomb_flights();
        // The residual payload lands at the release pose (DeliveryDistance
        // band), not at the target; hold the victim under the falling bomb so
        // the C++ impact blast is observable.
        if logic.special_ops.deliveries.anthrax_bomb.bombs_dropped >= 1 {
            let bomb_pos = logic
                .host_objects()
                .registered_values()
                .find(|o| o.effects.payload.anthrax_bomb_payload)
                .map(|o| o.get_position());
            if let Some(bp) = bomb_pos {
                if let Some((victim, fixture_partition_victim)) =
                    logic.host_object_and_partition_mut(foe)
                {
                    victim.set_position_with_partition_owner(
                        Vec3::new(bp.x, 0.0, bp.z),
                        0,
                        &mut Default::default(),
                        fixture_partition_victim,
                    );
                }
            }
        }
        if logic.special_ops.deliveries.anthrax_bomb.detonations >= 1 {
            break;
        }
    }
    assert!(logic.special_ops.deliveries.anthrax_bomb.bombs_dropped >= 1);
    assert!(logic.special_ops.deliveries.anthrax_bomb.detonations >= 1);
    assert!(logic.special_ops.deliveries.anthrax_bomb.toxin_fields_spawned >= 1);
    let hp1 = logic
        .host_object(foe)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(
        hp1 < hp0
            || logic
                .host_object(foe)
                .map(|o| !o.is_alive())
                .unwrap_or(true),
        "anthrax bomb should damage nearby units"
    );
}

#[test]
fn anthrax_bomb_queue_spawns_one_cargo_plane() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let mut cc = crate::game_logic::ThingTemplate::new("GLACommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("GLACommandCenter".into(), cc);
    let cc_id = logic
        .create_object("GLACommandCenter", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    assert!(
        logic
            .queue_special_power_strike(
                &SpecialPowerType::AnthraxBomb,
                cc_id,
                Vec3::new(150.0, 0.0, 0.0),
            )
            .is_some()
    );
    let planes = logic
        .host_objects()
        .registered_values()
        .filter(|o| matches!(o.cargo_payload(), Some(crate::game_logic::host_deliver_payload::CargoPayload::Anthrax(_))) || o.identity.template_name == "GLAJetCargoPlane")
        .count();
    assert_eq!(
        planes, 1,
        "Anthrax must not also run generic execute_ocl (got {planes} cargo planes)"
    );
    assert!(logic.special_ops.deliveries.anthrax_bomb.transports_spawned >= 1);
}
