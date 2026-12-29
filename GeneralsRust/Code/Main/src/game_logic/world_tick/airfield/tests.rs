//! Unit tests for airfield lift, dead-airfield circling, helipad exits, and flight-deck healing.

use super::*;

#[test]
fn blocked_airfield_lift_preserves_the_parked_aircraft() {
    let mut world = GameLogic::new();
    let jet_id = ObjectId(1);
    let pad = ObjectId(2);
    let pos = Vec3::new(100., 0., 100.);
    for (id, kind, y) in [(jet_id, KindOf::Aircraft, 0.), (pad, KindOf::Structure, 20.)] {
        let mut template = ThingTemplate::new("LiftProbe");
        template.add_kind_of(kind);
        template.geometry.geometry_info.authored = true;
        template.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Box;
        template.geometry.geometry_info.height = 5.;
        template.geometry.geometry_info.major_radius = 4.;
        template.geometry.geometry_info.minor_radius = 4.;
        let mut o = Object::new(template, id, Team::USA);
        o.set_position(pos.with_y(y));
        world.partition_manager.register_object_geometry(
            id.0, pos.x, pos.z, super::super::collide_dispatch::host_object_footprint(&o),
        );
        world.objects.insert(id, o);
    }
    let target = pos.with_y(50.);
    assert!(world.airfield_transfer_clear(jet_id, Some(pad), target));
    let other_pad = ObjectId(3);
    world.objects.get_mut(&jet_id).unwrap().transit.contained_by = Some(other_pad);
    assert!(!world.launch_jet_from_airfield_parking(jet_id));
    let jet = &world.objects[&jet_id];
    assert_eq!(jet.transit.contained_by, Some(other_pad));
    assert_eq!(jet.get_position(), pos);
    assert!(!jet.motion.locomotor.precise_z_pos);
}

mod owned_out_of_ammo_tests {
    use super::*;

    fn world(frame: u32, fuel_rate: Option<&str>) -> (GameLogic, ObjectId, ObjectId) {
        let mut world = GameLogic::new();
        world.set_current_frame(frame as u64);
        world.add_player(Player::new(0, Team::USA, "AircraftOwner", true));
        world.add_player(Player::new(1, Team::China, "DamageSource", false));
        let fuel_field = fuel_rate.map_or(String::new(), |rate| {
            format!("OutOfAmmoDamagePerSecond = {rate}\n")
        });
        world
            .admit_object_ini_sources([(
                "owned-empty-jet.ini".into(),
                format!(
                    r#"
Object OwnedEmptyJet
  KindOf = VEHICLE AIRCRAFT
  Body = ActiveBody Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = JetAIUpdate JetAI
    NeedsRunway = No
    {fuel_field}
  End
  WeaponSet
    Conditions = None
    Weapon = PRIMARY HostTestRaptorJetMissileWeapon
  End
End
Object OwnedAircraftDamageSource
  KindOf = VEHICLE
  Body = ActiveBody Body
    MaxHealth = 100
    InitialHealth = 100
  End
End
Object ReplacementAirfield
  KindOf = STRUCTURE FS_AIRFIELD
  Body = ActiveBody Body
    MaxHealth = 1000
    InitialHealth = 1000
  End
  Behavior = ParkingPlaceBehavior Parking
    NumRows = 1
    NumCols = 1
    ApproachHeight = 50
    HasRunways = No
    ParkInHangars = No
  End
End
"#
                ),
            )])
            .unwrap();
        let jet = world
            .create_object_for_player("OwnedEmptyJet", 0, Vec3::new(0.0, 50.0, 0.0))
            .unwrap();
        let source = world
            .create_object_for_player("OwnedAircraftDamageSource", 1, Vec3::new(100.0, 0.0, 0.0))
            .unwrap();
        let object = world.objects.get_mut(&jet).unwrap();
        object.status.airborne_target = true;
        crate::fixture_content::arm_with_stats_and_fields(
            object,
            Weapon {
                ammo: Some(0),
                clip_size: 2,
                reload_time: 0.0,
                can_target_air: true,
                can_target_ground: true,
                ..Weapon::default()
            },
            &["AutoReloadsClip = RETURN_TO_BASE"],
        );
        assert!(object.needs_return_to_base_rearm());
        // Circling damage belongs to JetAIUpdate's CIRCLING_DEAD_AIRFIELD,
        // entered when RETURN_TO_DEAD_AIRFIELD has finished its move. Put the
        // jet in that return state with no remaining path or goal.
        object.enter_jet_return_control(
            true,
            None,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        assert!(object.movement.path.is_empty() && object.movement.target_position.is_none());
        (world, jet, source)
    }

    fn replacement_airfield(world: &mut GameLogic) -> ObjectId {
        world
            .create_object_for_player("ReplacementAirfield", 0, Vec3::new(80.0, 0.0, 0.0))
            .unwrap()
    }

    #[test]
    fn circling_airfield_recovery_waits_for_the_next_search_after_fuel_damage() {
        let (mut owner, jet, _) = world(40, Some("30%"));
        let (mut peer, peer_jet, _) = world(900, None);
        assert_eq!(jet, peer_jet);
        owner.tick_return_or_circle_dead_airfield(jet).unwrap();
        peer.tick_return_or_circle_dead_airfield(peer_jet).unwrap();
        assert!(owner.host_object(jet).unwrap().jet_circling_dead_airfield());
        assert!(peer.host_object(jet).unwrap().jet_circling_dead_airfield());
        let field = replacement_airfield(&mut owner);
        assert_eq!(field, replacement_airfield(&mut peer));
        let off_map = replacement_airfield(&mut owner);
        owner.set_fixture_object_position(off_map, Vec3::ZERO);
        let jet_off_map = owner.host_object(jet).unwrap().status.off_map;
        owner.host_object_mut(off_map).unwrap().status.off_map = !jet_off_map;

        for frame in 41..69 {
            owner.set_current_frame(frame);
            owner.tick_out_of_ammo_jet_damage().unwrap();
            assert_eq!(
                owner.host_object(jet).unwrap().work.producer_id,
                None,
                "frame {frame}"
            );
        }
        let before_search = owner.host_object(jet).unwrap().active_body_ledger.health.current;
        owner.set_current_frame(69);
        owner.tick_out_of_ammo_jet_damage().unwrap();
        let aircraft = owner.host_object(jet).unwrap();
        assert_eq!(aircraft.work.producer_id, Some(field));
        assert!(
            aircraft.active_body_ledger.health.current < before_search,
            "fuel damage precedes the search"
        );
        assert!(!aircraft.jet_circling_dead_airfield());
        assert_eq!(peer.host_object(jet).unwrap().work.producer_id, None);
    }

    #[test]
    fn circling_airfield_search_restarts_immediately_after_loading() {
        super::super::heli_motion_tests::isolated_at(
            module_path!(),
            "circling_airfield_search_restarts_immediately_after_loading",
            || {
                use crate::save_load::{SnapshotBuilder, snapshot::WorldSnapshot};

                let (mut source, pad, aircraft) = super::super::heli_motion_tests::authored_match();
                source.logistics.airfields.helipad_motion.remove(aircraft);
                {
                    let jet = source.host_object_mut(aircraft).unwrap();
                    jet.aircraft.flights.return_to_base_requested = false;
                    jet.aircraft.jet_ai.landing_in_progress = false;
                    assert!(jet.enter_circling_dead_airfield(
                        0,
                        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
                    ));
                }
                source.tick_return_or_circle_dead_airfield(aircraft).unwrap();
                assert!(source.host_object(aircraft).unwrap().jet_circling_dead_airfield());

                let builder = SnapshotBuilder::new();
                let bytes = builder.create_world_snapshot(&source).unwrap().to_bytes().unwrap();
                let saved = WorldSnapshot::from_bytes(&bytes).unwrap();
                let (mut restored, restored_pad, restored_aircraft) =
                    super::super::heli_motion_tests::authored_match();
                assert_eq!((restored_pad, restored_aircraft), (pad, aircraft));
                builder.restore_from_snapshot(&saved, &mut restored).unwrap();
                assert!(restored.host_object(aircraft).unwrap().jet_circling_dead_airfield());

                source.tick_return_or_circle_dead_airfield(aircraft).unwrap();
                assert!(source.host_object(aircraft).unwrap().jet_circling_dead_airfield());
                restored.tick_return_or_circle_dead_airfield(aircraft).unwrap();
                let jet = restored.host_object(aircraft).unwrap();
                assert_eq!(jet.work.producer_id, Some(pad));
                assert!(!jet.jet_circling_dead_airfield());
            },
        );
    }

    #[test]
    fn authored_fuel_damage_continues_after_rearm_while_circling() {
        let (mut world, jet, _) = world(40, Some("30%"));
        world.tick_return_or_circle_dead_airfield(jet).unwrap();

        let aircraft = world.host_object_mut(jet).unwrap();
        assert!(aircraft.jet_circling_dead_airfield());
        aircraft.armament.weapon.as_mut().unwrap().ammo = Some(2);
        assert!(!aircraft.needs_return_to_base_rearm());
        let before = aircraft.active_body_ledger.health.current;

        world.set_current_frame(41);
        world.tick_out_of_ammo_jet_damage().unwrap();
        let aircraft = world.host_object(jet).unwrap();
        assert!(aircraft.jet_circling_dead_airfield());
        assert!((before - aircraft.active_body_ledger.health.current - 1.0).abs() < 0.0001);
    }

    #[test]
    fn actual_circling_damage_updates_receiving_player_at_body_callback() {
        let (mut owner, jet, source) = world(40, Some("30%"));
        let (mut peer, peer_jet, peer_source) = world(900, None);
        assert_eq!((jet, source), (peer_jet, peer_source));
        owner
            .apply_owned_damage(
                jet,
                1.0,
                Some(source),
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                None,
                &crate::game_logic::object::DamageHitContext::default(),
            )
            .unwrap();
        assert_eq!(owner.get_player(0).unwrap().get_attacked_frame(), 40);
        assert!(owner.get_player(0).unwrap().get_attacked_by(1));
        let before = owner.host_object(jet).unwrap().active_body_ledger.health.current;
        owner.set_current_frame(41);
        owner.tick_return_or_circle_dead_airfield(jet).unwrap();
        let aircraft = owner.host_object(jet).unwrap();
        assert!(aircraft.jet_circling_dead_airfield());
        let expected = 0.30 * (1.0 / 30.0) * 100.0;
        let loss = before - aircraft.active_body_ledger.health.current;
        assert!((loss - expected).abs() < 0.0001, "authored 30% loses {loss} HP");
        assert_eq!(aircraft.condition.damage.last_damage_source, Some(source));
        assert_eq!(
            owner.get_player(0).unwrap().get_attacked_frame(),
            41,
            "the invalid new source retains CPP same/next-frame last source before Player callback"
        );
        assert_eq!(peer.get_player(0).unwrap().get_attacked_frame(), 0);
        assert!(!peer.get_player(0).unwrap().get_attacked_by(1));
        peer.tick_return_or_circle_dead_airfield(peer_jet).unwrap();
        assert_eq!(
            peer.host_object(peer_jet).unwrap().active_body_ledger.health.current,
            100.0,
            "the original module defaults to zero damage"
        );
        assert_eq!(owner.get_player(0).unwrap().get_attacked_frame(), 41);
        assert_eq!(
            peer.get_player(0).unwrap().get_attacked_frame(),
            0,
            "no selected source must not fabricate a peer attacker"
        );
    }
}

mod produced_helipad_exit_tests {
    use super::*;

    fn world(pad_pos: glam::Vec3) -> (GameLogic, ObjectId, ObjectId) {
        let mut world = GameLogic::new();
        let mut pad_template = ThingTemplate::new("ProducedExitHelipad");
        pad_template
            .add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::FSAirfield)
            .set_health(1000.0);
        pad_template.docking.parking_place = Some(ParkingPlaceMetadata {
            num_rows: 1,
            num_cols: 1,
            approach_height: 37.0,
            landing_deck_height_offset: 4.0,
            has_runways: false,
            park_in_hangars: false,
            heal_amount_per_second: 10.0,
        });
        world
            .definitions.templates
            .insert("ProducedExitHelipad".into(), pad_template);

        let mut heli_template = ThingTemplate::new("ProducedExitHelicopter");
        heli_template
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Aircraft)
            .add_kind_of(KindOf::ProducedAtHelipad)
            .set_health(220.0);
        world
            .definitions.templates
            .insert("ProducedExitHelicopter".into(), heli_template);

        let pad = world
            .create_object("ProducedExitHelipad", Team::USA, pad_pos)
            .expect("helipad");
        let heli = world
            .create_object("ProducedExitHelicopter", Team::USA, glam::Vec3::ZERO)
            .expect("helicopter");
        (world, pad, heli)
    }

    #[test]
    fn pending_exit_is_owned_by_each_receiving_jet() {
        let owner_pad_pos = glam::Vec3::ZERO;
        let peer_pad_pos = glam::Vec3::new(100.0, 0.0, 0.0);
        let (mut owner, owner_pad, owner_heli) = world(owner_pad_pos);
        let (mut peer, peer_pad, peer_heli) = world(peer_pad_pos);
        assert_eq!((owner_pad, owner_heli), (peer_pad, peer_heli));

        assert!(owner.reserve_produced_aircraft_parking_space(owner_pad, owner_heli));
        assert!(peer.reserve_produced_aircraft_parking_space(peer_pad, peer_heli));
        let peer_before = peer.host_object(peer_heli).unwrap().get_position();

        owner.apply_pending_helipad_exits(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        );
        let owner_pos = owner.host_object(owner_heli).unwrap().get_position();
        assert!((owner_pos.x - owner_pad_pos.x).abs() < 0.001);
        assert!((owner_pos.z - owner_pad_pos.z).abs() < 0.001);
        assert!((owner_pos.y - 4.0).abs() < 0.001);
        assert_eq!(
            peer.host_object(peer_heli).unwrap().get_position(),
            peer_before,
            "draining the owner world's handoff cannot drive its peer"
        );

        peer.apply_pending_helipad_exits(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        );
        let peer_pos = peer.host_object(peer_heli).unwrap().get_position();
        assert!((peer_pos.x - peer_pad_pos.x).abs() < 0.001);
        assert!((peer_pos.z - peer_pad_pos.z).abs() < 0.001);
        assert!((peer_pos.y - 4.0).abs() < 0.001);
    }
}

mod flight_deck_healing_tests {
    use super::*;

    fn world() -> (GameLogic, ObjectId, ObjectId) {
        let ini = r#"
Object HealingDeck
 KindOf = STRUCTURE SELECTABLE
 Body = ActiveBody Body
  MaxHealth = 500
  InitialHealth = 500
 End
 Behavior = FlightDeckBehavior Deck
  NumRunways = 0
  NumSpacesPerRunway = 0
  HealAmountPerSecond = 10
 End
End
Object HealingDeckJet
 KindOf = AIRCRAFT SELECTABLE
 Body = ActiveBody Body
  MaxHealth = 100
  InitialHealth = 100
 End
 Behavior = JetAIUpdate JetAI
 End
End
Object HealingDeckChinook
 KindOf = AIRCRAFT SELECTABLE
 Body = ActiveBody Body
  MaxHealth = 100
  InitialHealth = 100
 End
 Behavior = ChinookAIUpdate ChinookAI
 End
End
"#;
        let mut world = GameLogic::new();
        world.admit_object_ini_sources([("deck-heal.ini".into(), ini.into())]).unwrap();
        let carrier = world.create_object("HealingDeck", Team::USA, glam::Vec3::ZERO).unwrap();
        let jet = world.create_object("HealingDeckJet", Team::USA, glam::Vec3::ZERO).unwrap();
        let object = world.host_object_mut(jet).unwrap();
        object.work.producer_id = Some(carrier);
        object.active_body_ledger.health.current = 50.0;
        (world, carrier, jet)
    }

    #[test]
    fn deck_heals_idle_grounded_jet_after_six_frames_and_stops_on_air_locomotion() {
        let (mut owner, carrier, jet) = world();
        let (mut peer, peer_carrier, peer_jet) = world();
        assert_eq!((carrier, jet), (peer_carrier, peer_jet));
        owner.timing.frame = 1;
        owner.tick_airfield_parking_heal().unwrap();
        owner.timing.frame = 6;
        owner.tick_airfield_parking_heal().unwrap();
        assert_eq!(owner.host_object(jet).unwrap().active_body_ledger.health.current, 50.0);
        owner.timing.frame = 7;
        owner.tick_airfield_parking_heal().unwrap();
        assert_eq!(owner.host_object(jet).unwrap().active_body_ledger.health.current, 52.0);
        owner.host_object_mut(jet).unwrap().aircraft.jet_ai.allow_air_loco = true;
        owner.timing.frame = 8;
        owner.tick_airfield_parking_heal().unwrap();
        owner.timing.frame = 14;
        owner.tick_airfield_parking_heal().unwrap();
        assert_eq!(owner.host_object(jet).unwrap().active_body_ledger.health.current, 52.0);
        assert_eq!(peer.host_object(peer_jet).unwrap().active_body_ledger.health.current, 50.0);
        peer.timing.frame = 1;
        peer.tick_airfield_parking_heal().unwrap();
        peer.timing.frame = 7;
        peer.tick_airfield_parking_heal().unwrap();
        assert_eq!(peer.host_object(peer_jet).unwrap().active_body_ledger.health.current, 52.0);
    }

    #[test]
    fn landed_chinook_heals_at_its_explicit_deck_and_stops_after_takeoff() {
        use generals_sim::chinook::{ChinookAi, ChinookFlightStatus};
        let (mut world, carrier, _) = world();
        let chinook = world.create_object("HealingDeckChinook", Team::USA, glam::Vec3::ZERO).unwrap();
        let mut ai = ChinookAi::new_vanilla([0.0; 3]);
        ai.airfield_id = Some(carrier.0);
        ai.flight_status = ChinookFlightStatus::Landed;
        let object = world.host_object_mut(chinook).unwrap();
        object.aircraft.chinook_ai = Some(Box::new(ai));
        object.active_body_ledger.health.current = 50.0;
        world.timing.frame = 1;
        world.tick_airfield_parking_heal().unwrap();
        world.timing.frame = 7;
        world.tick_airfield_parking_heal().unwrap();
        assert_eq!(world.host_object(chinook).unwrap().active_body_ledger.health.current, 52.0);
        world.host_object_mut(chinook).unwrap().aircraft.chinook_ai.as_mut().unwrap().airfield_id = Some(carrier.0);
        world.host_object_mut(chinook).unwrap().aircraft.chinook_ai.as_mut().unwrap().flight_status = ChinookFlightStatus::TakingOff;
        world.timing.frame = 8;
        world.tick_airfield_parking_heal().unwrap();
        world.timing.frame = 14;
        world.tick_airfield_parking_heal().unwrap();
        assert_eq!(world.host_object(chinook).unwrap().active_body_ledger.health.current, 52.0);
    }
}
