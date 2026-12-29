use super::*;

#[test]
fn fire_sound_loop_extends_and_stops() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "fire_sound_loop_extends_and_stops",
        || {
            use crate::game_logic::{KindOf, Team, ThingTemplate, Weapon};
            // CPP FiringTracker.cpp:138 reads the fired template's authored timer.
            assert_eq!(
                crate::assets::ini_template_loader::register_weapons_from_ini_text(
                    r#"
Weapon FixtureDragonLoopWeapon
  FireSound = DragonTankWeaponLoop
  FireSoundLoopTime = 80
End
"#
                ),
                1
            );
            assert_eq!(
                crate::game_logic::weapon_bootstrap::host_fire_sound_loop_frames_for_weapon_name(
                    "FixtureDragonLoopWeapon"
                ),
                3
            );
            let mut tmpl = ThingTemplate::new("FlameLoop");
            tmpl.weapons.primary_weapon_name = Some("FixtureDragonLoopWeapon".into());
            tmpl.set_health(100.0);
            tmpl.add_kind_of(KindOf::Vehicle);
            tmpl.add_kind_of(KindOf::Attackable);
            let mut o = Object::new(tmpl, ObjectId(7), Team::China);
            o.armament.weapon = Some(Weapon {
                damage: 5.0,
                range: 50.0,
                reload_time: 0.1,
                last_fire_time: -100.0,
                ..Weapon::default()
            });
            let mut combat = crate::game_logic::CombatSystem::new();
            let loop_events = &mut combat.fire_sound_loop_events;
            o.stamp_fire_sound_loop_after_shot(10, Some("FixtureDragonLoopWeapon"), loop_events);
            assert!(o.display.sounds.fire_sound_loop_until_frame > 10);
            loop_events.complete_boundary();
            let start = loop_events.take_completed();
            assert_eq!(start.len(), 1);
            assert!(start[0].start);
            // refresh should not re-emit start while still active
            o.stamp_fire_sound_loop_after_shot(11, Some("FixtureDragonLoopWeapon"), loop_events);
            assert!(loop_events.pending().is_empty());
            let stop_at = o.display.sounds.fire_sound_loop_until_frame;
            o.tick_fire_sound_loop(stop_at, loop_events);
            loop_events.complete_boundary();
            let stop = loop_events.take_completed();
            assert_eq!(stop.len(), 1);
            assert!(!stop[0].start);
            assert_eq!(o.display.sounds.fire_sound_loop_until_frame, 0);

            // Real same-ID objects use different receiving match output owners.
            // A peer's admission, restore, reset, construction and destruction
            // must not drain or reset A's already admitted transitions.
            let mut peer = Object::new(ThingTemplate::new("PeerLoop"), ObjectId(7), Team::China);
            let mut peer_combat = crate::game_logic::CombatSystem::new();
            o.stamp_fire_sound_loop_after_shot(20, Some("FixtureDragonLoopWeapon"), loop_events);
            loop_events.complete_boundary();
            o.tick_fire_sound_loop(23, loop_events);
            loop_events.complete_boundary();
            peer.stamp_fire_sound_loop_after_shot(
                30,
                Some("FixtureDragonLoopWeapon"),
                &mut peer_combat.fire_sound_loop_events,
            );
            peer_combat.fire_sound_loop_events.complete_boundary();
            let peer_start = peer_combat.fire_sound_loop_events.take_completed();
            assert_eq!(peer_start.len(), 1);
            assert_eq!(peer_start[0].unit, ObjectId(7));
            peer_combat.restore_pending_combat(&Default::default());
            peer_combat.reset_pending_projectiles();
            drop(peer_combat);
            let cold_peer = crate::game_logic::CombatSystem::new();
            assert!(cold_peer.fire_sound_loop_events.completed().is_empty());
            let fifo = loop_events.take_completed();
            assert_eq!(fifo.len(), 2);
            assert_eq!(
                fifo.iter().map(|event| event.start).collect::<Vec<_>>(),
                vec![true, false]
            );
            assert!(fifo.iter().all(|event| event.unit == ObjectId(7) && event.sound == "DragonTankWeaponLoop"));
            assert!(loop_events.take_completed().is_empty());

            // CPP UnsignedInt now + authored delay wraps, not saturates.
            o.stamp_fire_sound_loop_after_shot(
                u32::MAX - 1,
                Some("FixtureDragonLoopWeapon"),
                loop_events,
            );
            assert_eq!(o.display.sounds.fire_sound_loop_until_frame, 1);
            o.tick_fire_sound_loop(1, loop_events);
            assert_eq!(o.display.sounds.fire_sound_loop_until_frame, 0);
            loop_events.complete_boundary();
            assert_eq!(loop_events.take_completed().len(), 2);
            o.stamp_fire_sound_loop_after_shot(40, Some("FixtureDragonLoopWeapon"), loop_events);
            loop_events.complete_boundary();
            combat.restore_pending_combat(&Default::default());
            assert!(combat.fire_sound_loop_events.pending().is_empty());
            assert!(combat.fire_sound_loop_events.take_completed().is_empty());
            o.tick_fire_sound_loop(43, &mut combat.fire_sound_loop_events);
            combat.reset_pending_projectiles();
            assert!(combat.fire_sound_loop_events.pending().is_empty());
        },
    );
}

#[test]
fn height_die_kills_when_low() {
    use crate::game_logic::host_height_die::HostHeightDieData;
    use crate::game_logic::{Team, ThingTemplate};
    let mut t = ThingTemplate::new("AmericaAuroraBomb");
    t.set_health(10.0);
    let mut o = Object::new(t, ObjectId(1), Team::USA);
    o.life.demise.height_die = Some(HostHeightDieData::with_target(5.0, true, 0));
    o.set_position(glam::Vec3::new(0.0, 100.0, 0.0));
    assert!(!o.tick_height_die(1, 0.0));
    o.set_position(glam::Vec3::new(0.0, 50.0, 0.0));
    assert!(!o.tick_height_die(2, 0.0));
    o.set_position(glam::Vec3::new(0.0, 3.0, 0.0));
    assert!(o.tick_height_die(3, 0.0));
    assert!(o.status.destroyed);
}

#[test]
fn squish_requires_velocity_toward_victim() {
    use crate::game_logic::host_squish_collide::velocity_toward_victim;
    assert!(velocity_toward_victim((0.0, 0.0), (5.0, 0.0), (2.0, 0.0)));
    assert!(!velocity_toward_victim((0.0, 0.0), (5.0, 0.0), (-2.0, 0.0)));

    // C++ SquishCollide is victim-owned: the crusher-directed physics overlap
    // routine never delivers it. Drive the victim-side onCollide module walk.
    let build = |velocity: glam::Vec3| {
        let mut vt = ThingTemplate::new("CrusherTank");
        vt.add_kind_of(KindOf::Vehicle);
        vt.set_health(100.0);
        let mut tank = Object::new(vt, ObjectId(101), Team::USA);
        tank.motion.collision.crusher_level = 1;
        tank.set_orientation(0.0);
        tank.movement.velocity = velocity;
        tank.set_position(glam::Vec3::new(0.0, 0.0, 0.0));
        tank.display.selection_radius = 8.0;

        let mut it = ThingTemplate::new("CrushableInf");
        it.add_kind_of(KindOf::Infantry);
        it.set_health(100.0);
        let mut inf = Object::new(it, ObjectId(102), Team::GLA);
        inf.motion.collision.crushable_level = 255;
        inf.motion.collision.has_squish_collide = true;
        inf.display.selection_radius = 5.0;
        inf.set_position(glam::Vec3::new(1.0, 0.0, 0.0));

        let mut logic = crate::game_logic::GameLogic::new();
        // The original crush modules. Enhanced has run_over.rs instead.
        logic.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
        logic.objects.insert(ObjectId(101), tank);
        logic.objects.insert(ObjectId(102), inf);
        logic
    };
    let mut toward = build(glam::Vec3::new(5.0, 0.0, 0.0));
    toward
        .dispatch_host_collide_modules(ObjectId(102), ObjectId(101))
        .unwrap();
    let inf = toward.objects.get(&ObjectId(102)).unwrap();
    assert!(
        inf.status.destroyed || inf.active_body_ledger.health.current <= 0.0,
        "squish must kill when moving toward infantry in tight radius"
    );
    let mut away = build(glam::Vec3::new(-5.0, 0.0, 0.0));
    away.dispatch_host_collide_modules(ObjectId(102), ObjectId(101))
        .unwrap();
    assert!(
        away.objects.get(&ObjectId(102)).unwrap().active_body_ledger.health.current > 0.0,
        "no squish when the crusher moves away"
    );
}

#[test]
fn defection_timer_expires_and_blows_on_fire() {
    use crate::game_logic::host_defection_helper::DEFAULT_DEFECTION_PROTECTION_FRAMES;
    let mut t = ThingTemplate::new("AmericaInfantryPilot");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(t, ObjectId(301), Team::USA);
    o.begin_undetected_defection(0, 30, true);
    assert!(o.is_undetected_defector());
    for f in 0..29 {
        let _ = o.tick_defection_helper(f, true);
    }
    assert!(o.is_undetected_defector());
    let _ = o.tick_defection_helper(30, true);
    assert!(!o.is_undetected_defector());

    o.begin_undetected_defection(0, DEFAULT_DEFECTION_PROTECTION_FRAMES, true);
    assert!(o.is_undetected_defector());
    o.status.weapon.firing = true;
    let _ = o.tick_defection_helper(5, true);
    assert!(!o.is_undetected_defector());
}

#[test]
fn fire_weapon_power_queues_shots() {
    let mut t = ThingTemplate::new("SpectreHowitzerMarker");
    t.set_health(100.0);
    let mut o = Object::new(t, ObjectId(302), Team::USA);
    assert!(o.activate_fire_weapon_power(Some((100.0, 200.0)), 0));
    let req = o.abilities.powers.fire_weapon_power.as_ref().unwrap();
    assert_eq!(req.shots_remaining, 3);
    assert!(req.has_location);
}

#[test]
fn poisoned_behavior_dots_after_toxin() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    use crate::game_logic::combat::DamageType;
    let mut t = ThingTemplate::new("TestInfantry");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(t, ObjectId(201), Team::USA);
    o.active_body_ledger.health.current = 100.0;
    o.active_body_ledger.health.maximum = 100.0;
    // Synthetic Object fixtures have no receiving definition, so install the
    // module continuation a real PoisonedBehavior owner would already have.
    o.condition.damage.poisoned_behavior = Some(crate::game_logic::host_poisoned_behavior::HostPoisonedBehaviorData::default());

    let _ = o.take_damage_from_typed(20.0, None, DamageType::Toxin, 10, &mut health_events);
    // HP reduced by initial hit
    let after_hit = o.active_body_ledger.health.current;
    assert!(after_hit < 100.0);
    assert!(
        o.condition.damage.poisoned_behavior
            .as_ref()
            .map(|p| p.is_active())
            .unwrap_or(false)
    );
    assert!(o.is_poison_tinted());
    // Advance DoT ticks

    let mut total_dot = 0.0;
    for f in 11..100 {
        if let Some((d, _)) = o.tick_poisoned_behavior(f) {
            total_dot += d;
            let _ = o.take_damage_from_typed_death(
                d,
                None,
                DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Poisoned,
                f,
                &mut health_events,
            );
        }
    }
    assert!(total_dot > 0.0, "poison DoT must tick");
    assert!(o.active_body_ledger.health.current < after_hit || !o.is_alive());
}

#[test]
fn healing_clears_poison() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    use crate::game_logic::combat::DamageType;
    let mut t = ThingTemplate::new("TestInfantry");
    t.set_health(100.0);
    let mut o = Object::new(t, ObjectId(202), Team::USA);
    o.active_body_ledger.health.current = 80.0;
    o.active_body_ledger.health.maximum = 100.0;
    o.condition.damage.poisoned_behavior = Some(crate::game_logic::host_poisoned_behavior::HostPoisonedBehaviorData::default());

    let _ = o.take_damage_from_typed(10.0, None, DamageType::Toxin, 5, &mut health_events);
    assert!(o.is_poison_tinted());
    o.heal(5.0, &mut health_events, 5);
    assert!(!o.is_poison_tinted());
}

#[test]
fn bone_fx_fires_on_body_damage_worsen() {
    use crate::game_logic::host_bone_fx_damage::{
        HostBoneFxAuthored, HostBoneFxDamageData, HostBoneFxSlot,
    };
    use generals_sim::object::BodyDamageType;
    let mut t = ThingTemplate::new("GLAVehicleScudLauncher");
    t.set_health(1000.0);
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(103), Team::GLA);
    let mut authored = HostBoneFxAuthored::default();
    authored.fx[BodyDamageType::Damaged.ordinal() as usize][0] = Some(HostBoneFxSlot {
        bone: "FXBone01".into(),
        only_once: true,
        delay_min: 0.0,
        delay_max: 0.0,
        name: "FX_ScudLauncherDamageTransition".into(),
    });
    o.condition.damage.bone_fx_damage = Some(Box::new(HostBoneFxDamageData::from_authored(authored)));
    o.active_body_ledger.health.current = 1000.0;
    o.active_body_ledger.health.maximum = 1000.0;
    o.refresh_model_condition_bits();
    // Actual Body damage owns the transition and its operation-local clock.
    o.take_damage_from_typed_death_at_frame(
        600.0,
        None,
        crate::game_logic::combat::DamageType::Unresistable,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        41,
        &mut crate::game_logic::HostHealthEvents::default(),
    );
    assert!(
        o.condition.damage.bone_fx_damage
            .as_ref()
            .map(|b| b.transitions > 0)
            .unwrap_or(false),
        "BoneFX must fire on damage transition"
    );
    assert_eq!(
        o.condition.damage.bone_fx_damage.as_ref().and_then(|b| b.last_fx.as_deref()),
        Some("FX_ScudLauncherDamageTransition")
    );
}

#[test]
fn bone_fx_pristine_slots_fire_without_state_change() {
    use crate::game_logic::host_bone_fx_damage::{
        HostBoneFxAuthored, HostBoneFxDamageData, HostBoneFxSlot,
    };
    use generals_sim::object::BodyDamageType;
    let mut t = ThingTemplate::new("GLAVehicleScudLauncher");
    t.set_health(1000.0);
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(104), Team::GLA);
    let mut authored = HostBoneFxAuthored::default();
    authored.fx[BodyDamageType::Pristine.ordinal() as usize][0] = Some(HostBoneFxSlot {
        bone: "FXBone01".into(),
        only_once: true,
        delay_min: 0.0,
        delay_max: 0.0,
        name: "FX_ScudLauncherPristine".into(),
    });
    o.condition.damage.bone_fx_damage = Some(Box::new(HostBoneFxDamageData::from_authored(authored)));
    o.active_body_ledger.health.current = 1000.0;
    o.active_body_ledger.health.maximum = 1000.0;
    o.active_body_ledger.body_damage_state = BodyDamageType::Pristine;
    if let Some(bfx) = o.condition.damage.bone_fx_damage.as_mut() {
        bfx.tick(10);
    }
    assert_eq!(
        o.condition.damage.bone_fx_damage.as_ref().and_then(|b| b.last_fx.as_deref()),
        Some("FX_ScudLauncherPristine"),
        "C++ BoneFXUpdate ctor BODY_PRISTINE; first update fires authored pristine slots"
    );
}

#[test]
fn crush_die_sets_model_condition_bits() {
    use crate::game_logic::host_neutron_missile_slow_death::{
        MC_BIT_BACKCRUSHED, MC_BIT_FRONTCRUSHED,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut t = ThingTemplate::new("TestInfantry");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(t, ObjectId(4), Team::USA);
    o.active_body_ledger.front_crushed = true;
    o.apply_crush_die_model_conditions();
    assert_ne!(o.model_condition_bits & (1u128 << MC_BIT_FRONTCRUSHED), 0);
    assert_eq!(o.model_condition_bits & (1u128 << MC_BIT_BACKCRUSHED), 0);
    o.active_body_ledger.back_crushed = true;
    o.apply_crush_die_model_conditions();
    assert_ne!(o.model_condition_bits & (1u128 << MC_BIT_BACKCRUSHED), 0);
}

#[test]
fn keep_object_die_leaves_rubble() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(
            "Object TechHospital\n  KindOf = STRUCTURE\n  Behavior = KeepObjectDie ModuleTag_Keep\n  End\nEnd\n",
            "keep-object-fixture.ini",
        )
        .unwrap();
    let definition = parser.get_definition("TechHospital").unwrap().clone();
    let mut t = crate::game_logic::GameLogic::build_template_from_object_definition(
        "TechHospital",
        &definition,
        None,
    );
    t.set_health(500.0);
    t.add_kind_of(KindOf::Structure);
    let mut o = Object::new(t, ObjectId(9), Team::Neutral);
    o.active_body_ledger.health.current = 0.0;
    assert!(o.begin_keep_object_die(
        10,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
    ));
    assert!(o.status.death.keep_as_rubble);
    assert!(o.status.effectively_dead);
    assert!(!o.status.destroyed);
    assert!(!o.is_alive());
    assert!(
        o.status.no_collisions,
        "C++ ActiveBody rubble stamps OBJECT_STATUS_NO_COLLISIONS"
    );
}

#[test]
fn structure_rubble_collapses_geometry_z_and_stamps_no_collisions() {
    // C++ ActiveBody.cpp:189-208 setGeometryInfoZ + OBJECT_STATUS_NO_COLLISIONS.
    use crate::game_logic::{HostGeometryInfo, HostGeometryType, KindOf, Team, ThingTemplate};
    let mut t = ThingTemplate::new("AmericaCommandCenter");
    t.set_health(400.0);
    t.add_kind_of(KindOf::Structure);
    t.destruction.structure_rubble_height = 8;
    t.geometry.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Box,
        is_small: false,
        height: 40.0,
        major_radius: 30.0,
        minor_radius: 25.0,
        authored: true,
    };
    let mut o = Object::new(t, ObjectId(11), Team::USA);
    assert!(((*o.geometry_info()).height - 40.0).abs() < 1e-4);
    assert!(!o.status.no_collisions);
    o.internal_change_health(-o.active_body_ledger.health.current);
    assert_eq!(
        o.active_body_ledger.body_damage_state,
        generals_sim::object::BodyDamageType::Rubble
    );
    assert!(o.status.no_collisions);
    assert!(
        ((*o.geometry_info()).height - 8.0).abs() < 1e-4,
        "rubble must collapse authored box Z to StructureRubbleHeight"
    );
    assert!((o.thing.geometry.bounds_max.y - o.thing.geometry.bounds_min.y - 8.0).abs() < 1e-4);
}

#[test]
fn structure_rubble_uses_the_objects_own_physics_rules() {
    use crate::game_logic::{HostGeometryInfo, HostGeometryType, KindOf, Team, ThingTemplate};

    let mut template = ThingTemplate::new("SameStructure");
    template.add_kind_of(KindOf::Structure);
    template.geometry.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Box,
        is_small: false,
        height: 40.0,
        major_radius: 30.0,
        minor_radius: 25.0,
        authored: true,
    };
    let mut first = Object::new(template.clone(), ObjectId(11), Team::USA);
    let mut second = Object::new(template, ObjectId(11), Team::USA);
    let mut first_rules = crate::game_logic::physics_rules::default_host_physics_rules();
    first_rules.default_structure_rubble_height = 4.0;
    let mut second_rules = first_rules;
    second_rules.default_structure_rubble_height = 9.0;
    first.bind_physics_rules(first_rules, first_rules.gravity);
    second.bind_physics_rules(second_rules, second_rules.gravity);

    first.apply_structure_rubble_collision_effects();
    assert_eq!(first.geometry_info().height, 4.0);
    assert_eq!(second.geometry_info().height, 40.0);
    second.apply_structure_rubble_collision_effects();
    assert_eq!(second.geometry_info().height, 9.0);
    assert_eq!(first.geometry_info().height, 4.0);
}

#[test]
fn ground_or_structure_height_uses_bounding_circle_not_major() {
    // C++ PartitionManager.cpp:4686-4687 FROM_BOUNDINGSPHERE_2D subtracts
    // bounding-circle (sqrt(major^2+minor^2)), so rooftop corners stay in range.
    use crate::game_logic::{HostGeometryInfo, HostGeometryType, KindOf, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("TestWideFactory");
    tmpl.add_kind_of(KindOf::Structure);
    tmpl.geometry.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Box,
        is_small: false,
        height: 25.0,
        major_radius: 20.0,
        minor_radius: 10.0,
        authored: true,
    };
    logic.definitions.templates.insert("TestWideFactory".into(), tmpl);
    logic
        .create_object("TestWideFactory", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("spawn factory");
    // Corner of the box is ~22.36wu from center. major_radius=20 would miss
    // RANGE=1; bounding circle includes it.
    let corner = Vec3::new(20.5, 0.0, 10.5);
    let h = logic.ground_or_structure_height_at(corner, 0.0);
    assert!(
        (h - 25.0).abs() < 0.01,
        "rooftop corner must ride structure height, got {h}"
    );
}

#[test]
fn jet_slow_death_begins_for_raptor() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut t = ThingTemplate::new("AmericaJetRaptor");
    t.set_health(200.0);
    t.add_kind_of(KindOf::Aircraft);
    let mut o = Object::new(t, ObjectId(3), Team::USA);
    o.active_body_ledger.health.current = 0.0;
    o.set_position(glam::Vec3::new(0.0, 80.0, 0.0));
    let start =
        o.begin_jet_slow_death(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
    assert!(start.defer_destruction);
    assert!(start.enter_idle, "the owning World performs the Idle entry");
    assert!(o.life.demise.jet_slow_death.as_ref().unwrap().is_active());
}

#[test]
fn jet_grounded_and_deck_death_destroys_same_frame_without_delay() {
    // C++ JetSlowDeathBehavior::onDie: ground/deck -> FXOnGroundDeath, OCL,
    // destroyObject immediately (no slow-death timer), then clear deck offset.
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    for (y, deck) in [(0.0_f32, false), (80.0, true)] {
        let mut t = ThingTemplate::new("AmericaJetRaptor");
        t.set_health(200.0);
        t.add_kind_of(KindOf::Aircraft);
        let mut o = Object::new(t, ObjectId(3), Team::USA);
        o.active_body_ledger.health.current = 0.0;
        o.set_position(glam::Vec3::new(0.0, y, 0.0));
        o.status.deck_height_offset = deck;
        let start =
            o.begin_jet_slow_death(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
        assert!(
            !start.defer_destruction,
            "deck={deck}: destroy is not deferred"
        );
        assert!(!start.enter_idle);
        let j = o.life.demise.jet_slow_death.as_mut().unwrap();
        assert!(j.started_on_ground && j.done && !j.is_active());
        assert!(j.tick(0, 0.0).2, "any later tick reports destroy at once");
        assert!(
            !o.status.deck_height_offset,
            "onDie clears DECK_HEIGHT_OFFSET"
        );
    }
}

#[test]
fn helicopter_slow_death_begins() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut t = ThingTemplate::new("AmericaComanche");
    t.set_health(200.0);
    t.add_kind_of(KindOf::Aircraft);
    let mut o = Object::new(t, ObjectId(2), Team::USA);
    o.active_body_ledger.health.current = 0.0;
    let start =
        o.begin_helicopter_slow_death(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
    assert!(start.defer_destruction);
    assert!(start.enter_idle, "the owning World performs the Idle entry");
    assert!(o.life.demise.helicopter_slow_death.as_ref().unwrap().is_active());
}

#[test]
fn slow_death_infantry_defers_and_sinks() {
    use crate::game_logic::host_slow_death::HostSlowDeathIni;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut t = ThingTemplate::new("AmericaInfantryRanger");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(t, ObjectId(1), Team::USA);
    o.active_body_ledger.health.current = 0.0;
    // C++ SlowDeathBehavior.cpp:191 beginSlowDeath uses authored module data,
    // not KindOf::Infantry. Bare fixtures must pass INI SinkDelay/SinkRate/DestructionDelay.
    assert!(o.begin_slow_death_from_ini(
        0,
        &HostSlowDeathIni::infantry_retail(),
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
    ));
    assert!(!o.status.destroyed);
    assert!(o.life.slow_death.as_ref().unwrap().is_active());
    let body_before_completion = o.active_body_ledger.health.current;
    let mut done = false;
    for f in 0..400 {
        if o.tick_slow_death(f) {
            done = true;
            break;
        }
    }
    assert!(done);
    assert!(!o.status.destroyed, "timer reports deletion to its owner");
    assert_eq!(o.active_body_ledger.health.current, body_before_completion);
    assert!(o.presentation_slow_death_sink_offset() <= 0.0);
}

#[test]
fn create_object_die_queues_spawns() {
    use crate::game_logic::host_create_object_die::HostCreateObjectDieData;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut t = ThingTemplate::new("GLASneakAttackTunnelNetworkStart");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Structure);
    let mut o = Object::new(t, ObjectId(1), Team::GLA);
    o.life.demise.create_object_die = Some(Box::new(HostCreateObjectDieData {
        ocl_name: "OCL_CreateSneakAttackTunnel".into(),
        spawn_templates: vec!["GLASneakAttackTunnelNetwork".into()],
        transfer_previous_health: true,
        fired: false,
    }));
    o.take_damage_from_typed_death_at_frame(
        100.0,
        None,
        crate::game_logic::combat::DamageType::Unresistable,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        41,
        &mut crate::game_logic::HostHealthEvents::default(),
    );
    let (spawns, dmg, transfer, _sub, _src) = o.take_pending_create_object_die_spawns();
    assert_eq!(spawns, vec!["GLASneakAttackTunnelNetwork".to_string()]);
    assert!(transfer);
    assert!(dmg >= 0.0);
}

#[test]
fn create_object_die_uses_previous_health_not_current() {
    use crate::game_logic::host_create_object_die::HostCreateObjectDieData;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut t = ThingTemplate::new("GLASneakAttackTunnelNetworkStart");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Structure);
    let mut o = Object::new(t, ObjectId(3), Team::GLA);
    o.life.demise.create_object_die = Some(Box::new(HostCreateObjectDieData {
        ocl_name: "OCL_CreateSneakAttackTunnel".into(),
        spawn_templates: vec!["GLASneakAttackTunnelNetwork".into()],
        transfer_previous_health: true,
        fired: false,
    }));
    o.active_body_ledger.health.current = 0.0;
    o.active_body_ledger.previous_health = 100.0;
    o.active_body_ledger.subdual_damage = 25.0;
    o.condition.damage.last_damage_source = Some(ObjectId(9));
    o.fire_create_object_die();
    let (_spawns, dmg, transfer, sub, src) = o.take_pending_create_object_die_spawns();
    assert!(transfer);
    assert!(
        dmg.abs() < 1e-3,
        "lifetime kill at full previous health transfers 0, got {dmg}"
    );
    assert!((sub - 25.0).abs() < 1e-3);
    assert_eq!(src, Some(ObjectId(9)));
}

#[test]
fn crush_die_queues_sound_on_crushed_death() {
    use crate::game_logic::host_usa_pilot::HostDeathType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut t = ThingTemplate::new("AmericaRanger");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(t, ObjectId(4), Team::USA);
    o.status.death.kind = HostDeathType::Crushed;
    o.active_body_ledger.front_crushed = true;
    o.active_body_ledger.back_crushed = true;
    o.fire_crush_die();
    let (_, audio) = o.take_pending_death_fx_audio();
    assert_eq!(audio.as_deref(), Some("InfantryCrush"));
}

#[test]
fn crush_die_zero_flags_defaults_to_total() {
    use crate::game_logic::host_neutron_missile_slow_death::{
        MC_BIT_BACKCRUSHED, MC_BIT_FRONTCRUSHED,
    };
    use crate::game_logic::host_usa_pilot::HostDeathType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut t = ThingTemplate::new("AmericaRanger");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(t, ObjectId(5), Team::USA);
    o.status.death.kind = HostDeathType::Crushed;
    assert!(!o.active_body_ledger.front_crushed && !o.active_body_ledger.back_crushed);
    o.fire_crush_die();
    assert!(o.active_body_ledger.front_crushed && o.active_body_ledger.back_crushed);
    assert_ne!(o.model_condition_bits & (1u128 << MC_BIT_FRONTCRUSHED), 0);
    assert_ne!(o.model_condition_bits & (1u128 << MC_BIT_BACKCRUSHED), 0);
    let (_, audio) = o.take_pending_death_fx_audio();
    assert_eq!(audio.as_deref(), Some("InfantryCrush"));
}

#[test]
fn crush_die_recomputes_front_from_crusher_pose() {
    use crate::game_logic::host_neutron_missile_slow_death::{
        MC_BIT_BACKCRUSHED, MC_BIT_FRONTCRUSHED,
    };
    use crate::game_logic::host_usa_pilot::HostDeathType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut t = ThingTemplate::new("AmericaRanger");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(t, ObjectId(6), Team::USA);
    o.status.death.kind = HostDeathType::Crushed;
    o.set_position(glam::Vec3::new(0.0, 0.0, 0.0));
    o.set_orientation(0.0);
    let mut geometry = *o.geometry_info();
    geometry.authored = true;
    geometry.major_radius = 10.0;
    o.set_geometry_shape(geometry);
    o.fire_crush_die_from_crusher(Some((5.0, 0.0)));
    assert!(o.active_body_ledger.front_crushed);
    assert!(!o.active_body_ledger.back_crushed);
    assert_ne!(o.model_condition_bits & (1u128 << MC_BIT_FRONTCRUSHED), 0);
    assert_eq!(o.model_condition_bits & (1u128 << MC_BIT_BACKCRUSHED), 0);
}

#[test]
fn instant_death_under_construction_building() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut t = ThingTemplate::new("AmericaParticleUplinkCannon");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Structure);
    let mut o = Object::new(t, ObjectId(5), Team::USA);
    o.status.under_construction = true;
    assert!(o.fire_instant_death(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new())));
    let (fx, _) = o.take_pending_death_fx_audio();
    assert_eq!(fx.as_deref(), Some("FX_StructureMediumDeath"));
}

#[test]
fn lifetime_update_expires() {
    use generals_sim::object::lifetime::LifetimeTimer;
    use crate::game_logic::{Team, ThingTemplate};
    let mut t = ThingTemplate::new("PoisonFieldMedium");
    t.set_health(10.0);
    let mut o = Object::new(t, ObjectId(2), Team::Neutral);
    o.life.demise.lifetime_update = Some(LifetimeTimer::from_delay_frames(0, 3));
    assert!(!o.tick_lifetime_update_with_hulk_override(2, -1));
    assert!(o.tick_lifetime_update_with_hulk_override(3, -1));
}

#[test]
fn transition_damage_fx_queues_on_worse_state() {
    use generals_sim::object::BodyDamageType;
    use crate::game_logic::host_transition_damage_fx::HostTransitionDamageFxData;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut t = ThingTemplate::new("AmericaWarFactory");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Structure);
    let mut o = Object::new(t, ObjectId(1), Team::USA);
    o.active_body_ledger.health.current = 100.0;
    o.active_body_ledger.health.maximum = 100.0;
    o.condition.damage.transition_damage_fx = Some(Box::new(HostTransitionDamageFxData::generic_structure()));
    o.active_body_ledger.body_damage_state = BodyDamageType::Pristine;
    o.take_damage_from_typed_death_at_frame(
        60.0,
        None,
        crate::game_logic::combat::DamageType::Unresistable,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        41,
        &mut crate::game_logic::HostHealthEvents::default(),
    );
    assert_eq!(o.active_body_ledger.body_damage_state, BodyDamageType::Damaged);
    let ev = o.take_pending_transition_damage_fx();
    assert!(!ev.is_empty());
    assert_eq!(ev[0].new_state, BodyDamageType::Damaged.ordinal());
}

#[test]
fn fx_list_die_queues_on_rubble() {
    use crate::game_logic::host_fx_list_die::HostFxListDieData;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut t = ThingTemplate::new("AmericaTankCrusader");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(2), Team::USA);
    o.life.demise.fx_list_die = Some(Box::new(HostFxListDieData {
        death_fx: Some("FX_VehicleDie".into()),
        death_audio: Some("VehicleDestroyed".into()),
        ..Default::default()
    }));
    o.take_damage_from_typed_death_at_frame(
        100.0,
        None,
        crate::game_logic::combat::DamageType::Unresistable,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        41,
        &mut crate::game_logic::HostHealthEvents::default(),
    );
    let (fx, audio) = o.take_pending_death_fx_audio();
    assert_eq!(fx.as_deref(), Some("FX_VehicleDie"));
    assert_eq!(audio.as_deref(), Some("VehicleDestroyed"));
}

#[test]
fn fx_list_die_extra_module_uses_last_damage_source() {
    use crate::game_logic::host_fx_list_die::HostFxListDieData;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut t = ThingTemplate::new("AmericaTankCrusader");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(2), Team::USA);
    o.life.demise.fx_list_die = Some(Box::new(HostFxListDieData {
        death_fx: Some("FX_VehicleDie".into()),
        more: vec![HostFxListDieData::with_fx("FX_RicochetDie")],
        ..Default::default()
    }));
    o.condition.damage.last_damage_source = Some(ObjectId(99));
    o.fire_fx_list_die();
    let (fx, _) = o.take_pending_death_fx_audio();
    assert_eq!(fx.as_deref(), Some("FX_VehicleDie"));
    assert_eq!(o.condition.damage.last_damage_source, Some(ObjectId(99)));
}

#[test]
fn fx_list_die_exempt_status_skips_burned_object() {
    use crate::game_logic::host_status_bits_upgrade::object_status_mask_from_names;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut t = ThingTemplate::new("AmericaTankCrusader");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(3), Team::USA);
    o.life.demise.fx_list_die = Some(Box::new(fx_list_die_from_behavior_attrs_for_test()));
    o.core.object_status_bits = object_status_mask_from_names(&["BURNED"]);
    o.fire_fx_list_die();
    let (fx, _) = o.take_pending_death_fx_audio();
    assert!(fx.is_none(), "ExemptStatus BURNED must skip FXListDie");
}

#[test]
fn structure_collapse_on_lethal() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut t = ThingTemplate::new("CivilianBarn01");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Structure);
    t.destruction.authored_structure_collapse = true;
    t.geometry.geometry_info.authored = true;
    t.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Box;
    t.geometry.geometry_info.height = 20.0;
    let mut b = Object::new(t, ObjectId(1), Team::Neutral);
    b.active_body_ledger.health.current = 100.0;
    let rng = game_engine::common::random_value::SessionRandom::default();
    assert!(b.begin_structure_collapse(
        5,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        &rng,
    ));
    assert!(b.display.collapse.structure_collapse_data.as_ref().unwrap().is_active());
    let mut done = false;
    for f in 5..800 {
        if b.tick_structure_collapse(f, &rng) {
            done = true;
            break;
        }
    }
    assert!(done);
    assert!(
        !b.status.destroyed,
        "animation DONE must not manufacture destruction"
    );
    // StructureCollapseUpdate.cpp:229-247 completion: the instance translation
    // resets to zero so the flattened POST_COLLAPSE mesh sits at ground level,
    // while the serialized machine height remains clamped at the tower depth.
    assert_eq!(b.presentation_collapse_height_offset(), 0.0);
    assert!(
        b.display.collapse.structure_collapse_data
            .as_ref()
            .unwrap()
            .collapse_height_offset()
            <= -20.0 + 1e-3
    );
    let post = crate::game_logic::host_enum_table_residual::post_collapse_model_bit();
    let rubble = crate::game_logic::host_enum_table_residual::rubble_model_bit();
    assert!(
        b.model_condition_bits & (1u128 << post) != 0,
        "completion raises POST_COLLAPSE on the object bank"
    );
    assert!(
        b.model_condition_bits & (1u128 << rubble) == 0,
        "completion clears RUBBLE on the object bank"
    );
}

#[test]
fn structure_collapse_height_comes_from_template_geometry() {
    use crate::game_logic::{HostGeometryType, KindOf, Team, ThingTemplate};
    let mut template = ThingTemplate::new("CivilianBarn01");
    template.set_health(5000.0);
    template.add_kind_of(KindOf::Structure);
    template.destruction.authored_structure_collapse = true;
    template.geometry.geometry_info.authored = true;
    template.geometry.geometry_info.geom_type = HostGeometryType::Box;
    template.geometry.geometry_info.height = 37.0;
    template.geometry.geometry_info.major_radius = 9.0;
    template.geometry.geometry_info.minor_radius = 8.0;
    let mut object = Object::new(template, ObjectId(1), Team::Neutral);
    object.active_body_ledger.health.maximum = 5000.0;
    let rng = game_engine::common::random_value::SessionRandom::default();

    let (started, _) = object.prepare_structure_collapse(0, &rng).unwrap();
    assert!(started);
    assert_eq!(
        object
            .display.collapse.structure_collapse_data
            .as_ref()
            .unwrap()
            .building_height,
        37.0,
        "StructureCollapseUpdate.cpp:228 uses template geometry height"
    );
}

#[test]
fn structure_collapse_uses_retail_gravity_timing() {
    use crate::game_logic::{HostGeometryType, KindOf, Team, ThingTemplate};
    let mut template = ThingTemplate::new("CivilianBarn01");
    template.set_health(100.0);
    template.add_kind_of(KindOf::Structure);
    template.destruction.authored_structure_collapse = true;
    template.geometry.geometry_info.authored = true;
    template.geometry.geometry_info.geom_type = HostGeometryType::Box;
    template.geometry.geometry_info.height = 20.0;
    let mut object = Object::new(template, ObjectId(1), Team::Neutral);
    let rng = game_engine::common::random_value::SessionRandom::default();
    assert!(object.begin_structure_collapse(
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        &rng,
    ));
    assert!(
        (object.gravity_per_tick_squared() - (-64.0 / 900.0)).abs() < 1e-6,
        "the fixture must use retail GameData gravity in logic-frame units"
    );

    let mut done_at = None;
    for frame in 0..60 {
        if object.tick_structure_collapse(frame, &rng) {
            done_at = Some(frame);
            break;
        }
    }
    assert_eq!(done_at, Some(25));
}

#[test]
fn structure_collapse_binds_and_plays_phase_fx() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let definition = |delay: u32, phase_fx: &str| {
        let mut parser = crate::assets::IniParser::new();
        parser
            .parse_ini_content(
                &format!(
                    "Object CivilianBarn01\n  KindOf = STRUCTURE\n  Behavior = StructureCollapseUpdate ModuleTag_Sink\n    MinBurstDelay = {delay}\n    MaxBurstDelay = {delay}\n    FXList = {phase_fx}\n  End\nEnd\n"
                ),
                "collapse-owner.ini",
            )
            .unwrap();
        parser.get_definition("CivilianBarn01").unwrap().clone()
    };
    let make_object = |definition| {
        let mut template = ThingTemplate::new("CivilianBarn01");
        template.set_health(100.0);
        template.add_kind_of(KindOf::Structure);
        template.destruction.authored_structure_collapse = true;
        template.geometry.geometry_info.authored = true;
        template.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Box;
        template.geometry.geometry_info.height = 20.0;
        template.modules.receiving_object_definition = Some(std::sync::Arc::new(definition));
        Object::new(template, ObjectId(1), Team::Neutral)
    };
    // C++ StructureCollapseUpdate parseFX: one `FXList = <PHASE> <fx...>` field per
    // phase. MinBurstDelay/MaxBurstDelay are INI msec (parseDurationUnsignedInt): 2200ms
    // and 4400ms are 66 and 132 logic frames.
    let mut b = make_object(definition(
        2200,
        "INITIAL FX_DieInitial\n  FXList = DELAY FX_DieDelay\n  FXList = BURST FX_DieBurst\n  FXList = FINAL FX_DieFinal",
    ));
    let mut other = make_object(definition(
        4400,
        "INITIAL FX_OtherInitial\n  FXList = DELAY FX_OtherDelay\n  FXList = BURST FX_OtherBurst\n  FXList = FINAL FX_OtherFinal",
    ));
    let rng = game_engine::common::random_value::SessionRandom::default();
    assert!(b.begin_structure_collapse(
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        &rng,
    ));
    assert!(other.begin_structure_collapse(
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        &rng,
    ));
    {
        let sc = b.display.collapse.structure_collapse_data.as_ref().unwrap();
        assert!(sc.initial_played);
        assert_eq!(sc.min_burst_delay, 66);
        assert_eq!(sc.fx.initial, ["FX_DieInitial"]);
        assert_eq!(sc.fx.burst, ["FX_DieBurst"]);
        assert_eq!(sc.fx.delay, ["FX_DieDelay"]);
        assert_eq!(sc.fx.final_phase, ["FX_DieFinal"]);
        assert!(
            sc.pending_phase_fx.is_empty(),
            "INITIAL dispatched at begin"
        );
    }
    {
        let sc = other.display.collapse.structure_collapse_data.as_ref().unwrap();
        assert_eq!(sc.min_burst_delay, 132);
        assert_eq!(sc.fx.initial, ["FX_OtherInitial"]);
        assert_eq!(sc.fx.burst, ["FX_OtherBurst"]);
    }
    let mut saw_start_burst = false;
    let mut done = false;
    for f in 0..800 {
        if b.tick_structure_collapse(f, &rng) {
            done = true;
            break;
        }
        if b.display.collapse.structure_collapse_data
            .as_ref()
            .map(|d| d.start_burst_played)
            .unwrap_or(false)
        {
            saw_start_burst = true;
        }
    }
    assert!(saw_start_burst);
    assert!(done);
    assert!(
        b.display.collapse.structure_collapse_data
            .as_ref()
            .map(|d| d.final_played)
            .unwrap_or(false)
    );
}

#[test]
fn structure_collapse_begin_draws_delay_then_fx_then_ocl() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(
            "Object CivilianBarn01
  KindOf = STRUCTURE
  Behavior = StructureCollapseUpdate ModuleTag_Sink
    MinCollapseDelay = 0
    MaxCollapseDelay = 100
    FXList = INITIAL FX_InitialA FX_InitialB
    OCL = INITIAL OCL_InitialA OCL_InitialB
  End
End
",
            "collapse-rng-owner.ini",
        )
        .unwrap();
    let definition = parser.get_definition("CivilianBarn01").unwrap().clone();
    let mut template = ThingTemplate::new("CivilianBarn01");
    template.set_health(100.0);
    template.add_kind_of(KindOf::Structure);
    template.destruction.authored_structure_collapse = true;
    template.modules.receiving_object_definition = Some(std::sync::Arc::new(definition));
    let mut object = Object::new(template, ObjectId(1), Team::Neutral);
    let rng = game_engine::common::random_value::SessionRandom::default();
    // C++ beginStructureCollapse consumes the collapse delay first. Its
    // doPhaseStuff(SCPHASE_INITIAL) then consumes the FX candidate draw before
    // the OCL candidate draw.
    rng.script_int(0, 3, 2);
    rng.script_int(0, 1, 1);
    rng.script_int(0, 1, 1);
    let (started, _) = object.prepare_structure_collapse(7, &rng).unwrap();
    assert!(started);
    let collapse = object.display.collapse.structure_collapse_data.as_ref().unwrap();
    assert_eq!(collapse.collapse_start_frame, 9);
    assert_eq!(collapse.pending_phase_fx, vec!["FX_InitialB".to_string()]);
    assert_eq!(collapse.pending_phase_ocl, vec!["OCL_InitialB".to_string()]);
    assert_eq!(rng.script_remaining(), 0);
}

#[test]
fn structure_topple_on_lethal_damage() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut t = ThingTemplate::new("AmericaWarFactory");
    t.set_health(200.0);
    t.add_kind_of(KindOf::Structure);
    t.destruction.authored_structure_topple = true;
    let mut b = Object::new(t, ObjectId(1), Team::USA);
    b.active_body_ledger.health.current = 200.0;
    let mut client_random = game_engine::common::random_value::RandomState::default();
    assert!(b.begin_structure_topple(
        10,
        Some((0.0, 0.0)),
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        &mut client_random,
    ));
    assert!(
        b.display.collapse.structure_topple_data.as_ref().unwrap().is_active()
            || !b.display.collapse.structure_topple_data.as_ref().unwrap().is_standing()
    );
    assert!(!b.status.destroyed);
    let mut done = false;
    for f in 10..800 {
        if b.tick_structure_topple(f, &mut client_random) {
            done = true;
            break;
        }
    }
    assert!(done);
    assert!(
        !b.status.destroyed,
        "animation DONE must not manufacture destruction"
    );
    assert_eq!(
        b.display.collapse.structure_topple_data.as_ref().unwrap().state,
        crate::game_logic::host_structure_topple::HostStructureToppleState::Done
    );
    assert!(b.presentation_topple_lean_radians() > 1.0);
}

#[test]
fn topple_falls_and_dies() {
    use crate::game_logic::host_topple::{HostToppleData, TOPPLE_OPTIONS_NO_BOUNCE};
    use crate::game_logic::{Team, ThingTemplate};
    let mut t = ThingTemplate::new("TreeOak");
    t.set_health(50.0);
    let mut tree = Object::new(t, ObjectId(1), Team::Neutral);
    tree.active_body_ledger.health.current = 50.0;
    tree.display.collapse.topple_data = Some(Box::new(HostToppleData::default()));
    assert!(!tree.apply_topple(1.0, 0.0, 2.0, TOPPLE_OPTIONS_NO_BOUNCE));
    assert!(tree.is_alive());
    let mut died = false;
    for _ in 0..600 {
        if tree.tick_topple() {
            died = true;
            break;
        }
    }
    assert!(died);
    assert!(tree.status.destroyed);
    assert_eq!(
        tree.status.death.kind,
        crate::game_logic::host_usa_pilot::HostDeathType::Toppled
    );
}

#[test]
fn crate_and_chemsuit_set_terrain_decal_types() {
    use crate::game_logic::host_battlemaster::{
        TERRAIN_DECAL_CHEMSUIT, TERRAIN_DECAL_CRATE, TERRAIN_DECAL_SHADOW_TEXTURE,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut ct = ThingTemplate::new("SalvageCrate");
    ct.add_kind_of(KindOf::Crate);
    let mut crate_obj = Object::new(ct, ObjectId(1), Team::Neutral);
    crate_obj.apply_crate_terrain_decal();
    assert_eq!(crate_obj.display.appearance.terrain_decal.decal_type, TERRAIN_DECAL_CRATE);
    assert!(crate_obj.display.appearance.terrain_decal.size > 0.0);
    assert!(crate_obj.display.appearance.terrain_decal.fade_rate > 0.0);
    crate_obj.tick_terrain_decal_fade();
    assert!(crate_obj.display.appearance.terrain_decal.opacity > 0.0);

    let mut it = ThingTemplate::new("AmericaInfantryRanger");
    it.add_kind_of(KindOf::Infantry);
    let mut ranger = Object::new(it, ObjectId(2), Team::USA);
    ranger.apply_chemical_suit_decal();
    assert_eq!(ranger.display.appearance.terrain_decal.decal_type, TERRAIN_DECAL_CHEMSUIT);

    let mut ft = ThingTemplate::new("GLAFakeBarracks");
    ft.add_kind_of(KindOf::Structure);
    ft.add_kind_of(KindOf::FSFake);
    let fake = Object::new(ft, ObjectId(3), Team::GLA);
    assert_eq!(fake.display.appearance.terrain_decal.decal_type, TERRAIN_DECAL_SHADOW_TEXTURE);
}

#[test]
fn tree_topple_queues_stump_and_crush_direction() {
    use crate::game_logic::host_topple::TOPPLE_OPTIONS_NONE;
    use crate::game_logic::{Team, ThingTemplate};
    let mut t = ThingTemplate::new("TreeOak");
    t.set_health(50.0);
    let mut tree = Object::new(t, ObjectId(4), Team::Neutral);
    tree.active_body_ledger.health.current = 50.0;
    assert!(!tree.apply_topple(0.0, 1.0, 2.0, TOPPLE_OPTIONS_NONE));
    let td = tree.display.collapse.topple_data.as_ref().expect("topple");
    assert!(!td.shadows_enabled);
    assert!((td.dir_y - 1.0).abs() < 1e-5);
    assert_eq!(td.pending_stump_name, "TreeOakStump");
    assert_eq!(td.pending_topple_fx, "");
    // FX already dispatched (pending cleared).
}
