//! Behavior tests extracted from the original hero/weapons/airfields suite.
use super::*;

fn admit_test_sticky_bomb_charge(game: &mut GameLogic) {
    game.admit_receiving_module_content(
        crate::assets::ReceivingObjectContent::from_sources([(
            "booby-trap-charge.ini".into(),
            "Object BoobyTrap\nKindOf = IMMOBILE BOOBY_TRAP\nBody = ActiveBody BodyTag\nMaxHealth = 1\nInitialHealth = 1\nEnd\nBehavior = StickyBombUpdate Sticky\nEnd\nEnd\n".into(),
        )])
        .expect("typed StickyBombUpdate charge content"),
    )
    .expect("admit typed StickyBombUpdate charge content");
}

#[test]
fn hero_spawn_waits_stealth_delay() {
    use crate::game_logic::host_colonel_burton::BURTON_STEALTH_DELAY_FRAMES;

    let mut game_logic = GameLogic::new();
    let mut burton_tpl = crate::game_logic::ThingTemplate::new("AmericaInfantryColonelBurton");
    burton_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    burton_tpl.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        stealth_delay_frames: BURTON_STEALTH_DELAY_FRAMES,
        ..Default::default()
    });
    game_logic
        .templates
        .insert("AmericaInfantryColonelBurton".to_string(), burton_tpl);

    let burton_id = game_logic
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("burton");
    {
        let b = game_logic.host_object(burton_id).expect("burton");
        assert!(b.innate_stealth);
        assert!(
            !b.status.stealthed,
            "C++ ctor sets CAN_STEALTH only; STEALTHED waits StealthDelay"
        );
        assert_eq!(
            b.stealth_update_data().map(|d| d.stealth_delay_frames),
            Some(BURTON_STEALTH_DELAY_FRAMES)
        );
        assert_eq!(b.stealth_update.allowed_frame, BURTON_STEALTH_DELAY_FRAMES);
    }
    game_logic.update_stealth_and_detection().unwrap();
    assert!(
        !game_logic.host_object(burton_id).unwrap().status.stealthed,
        "must stay visible during StealthDelay"
    );
    game_logic.frame = BURTON_STEALTH_DELAY_FRAMES;
    game_logic.update_stealth_and_detection().unwrap();
    assert!(
        game_logic.host_object(burton_id).unwrap().status.stealthed,
        "hero cloaks after StealthDelay"
    );
}

#[test]
fn supw_patriot_emp_residual_dual_slot_and_disable() {
    use crate::game_logic::game_logic::accepted_projectile_owner_tests::
        patriot_retail_battery_tests::superweapon_world;
    use crate::game_logic::host_base_defense::{
        SUPW_PATRIOT_AIR_DAMAGE, SUPW_PATRIOT_GROUND_DAMAGE, SUPW_PATRIOT_GROUND_RANGE,
        is_supw_patriot_template,
    };

    for airborne in [false, true] {
        let (mut world, battery, target) = superweapon_world(airborne);
        let patriot = world.host_object(battery).unwrap();
        assert!(is_supw_patriot_template(&patriot.template_name));
        let ground = patriot.weapon.as_ref().expect("authored ground weapon");
        assert_eq!(ground.damage, SUPW_PATRIOT_GROUND_DAMAGE);
        assert_eq!(ground.range, SUPW_PATRIOT_GROUND_RANGE);
        // The second slot is the assisting weapon. Aircraft use the third.
        let aa = patriot.tertiary_weapon.as_ref().expect("authored AA weapon");
        assert_eq!(aa.damage, SUPW_PATRIOT_AIR_DAMAGE);
        assert!(aa.can_target_air && !aa.can_target_ground);

        let assets = world.application_assets().expect("retail W3D owner");
        world.objects.get_mut(&battery).unwrap().set_max_shots_to_fire(1);
        let initial_health = world.host_object(target).unwrap().health.current;
        let expected_damage = if airborne {
            SUPW_PATRIOT_AIR_DAMAGE
        } else {
            SUPW_PATRIOT_GROUND_DAMAGE
        };
        let tick = |world: &mut GameLogic| {
            world.tick_logic_frame_with_script_effects(
                LOGIC_FRAME_TIMESTEP,
                None,
                None,
                crate::game_logic::ScriptPresentationEffects {
                    pristine_bones: Some(assets.as_ref()),
                    ..Default::default()
                },
                |_| {},
                |_| {},
            );
        };
        let mut observed_owned_flight = false;
        for _ in 0..90 {
            tick(&mut world);
            observed_owned_flight |= world.combat_system.projectiles_snapshot().iter().any(|shot| {
                shot.target_id == Some(target)
                    && shot.projectile_object_name == "PatriotMissileEMP"
                    && shot.missile_motion.is_some()
                    && shot.damage == expected_damage
                    && shot.detonation_ocl_name == "SupW_OCL_PatriotEMPEffectSpheroid"
            });
            if world.host_object(target).is_none_or(|object| object.health.current < initial_health) {
                break;
            }
        }
        assert!(observed_owned_flight, "retail EMP round must fly before impact");
        let victim_at_impact = world.host_object(target).expect("direct damage alone is nonlethal");
        assert_eq!(victim_at_impact.health.current, initial_health - expected_damage);
        let effect = {
            let mut spheroids = world
                .objects
                .registered_values()
                .filter(|object| object.template_name == "EMPPatriotEffectSpheroid");
            let effect = spheroids.next().expect("authored detonation effect").id;
            assert!(spheroids.next().is_none(), "one detonation creates one effect");
            effect
        };
        assert!(world.objects[&effect].producer_id.is_some(), "spheroid keeps its projectile producer");
        assert_eq!(
            world.objects[&effect].target,
            Some(target),
            "the EMP spheroid captures the producer missile's current victim before that actor retires"
        );
        // A completed tick exposes the next frame to execute.
        let spawn_frame = world.frame - 1;
        let position = world.objects[&effect].get_position();
        assert!(!world.objects[&effect].status.off_map);
        assert!(!world.objects[&target].status.off_map);
        let hardened = if airborne {
            let id = world.create_object_for_player("EmpTestHardened", 1, position).unwrap();
            let airframe = world.objects.get_mut(&id).unwrap();
            airframe.stamp_airborne_target_from_locomotor();
            assert!(airframe.status.airborne_target && airframe.is_kind_of(KindOf::EmpHardened));
            Some(id)
        } else {
            None
        };
        // Positive control in both aim modes: this non-airborne victim is inside
        // the same radius. Ground aim must disable it; airborne aim must skip it.
        let ground_bystander = world.create_object_for_player("RetailPatriotTarget", 1, position).unwrap();
        assert!(!world.objects[&ground_bystander].status.airborne_target);
        let builder = crate::save_load::SnapshotBuilder::new();
        let mut restored = None;

        // EMPUpdate.cpp applies the disable when the authored 100 ms fade starts.
        for elapsed in 0..3 {
            let victim = world.host_object(target).expect("the EMP fade has not started");
            assert!(victim.is_alive() && !victim.is_emp_disabled() && !victim.status.disabled_emp);
            assert_eq!(victim.status.airborne_target, airborne);
            if elapsed == 1 {
                let saved = builder.create_world_snapshot(&world).unwrap();
                let bytes = generals_save::codec::encode(&saved).unwrap();
                let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes)
                    .unwrap();
                let (mut receiving, _, _) = superweapon_world(airborne);
                builder.restore_from_snapshot(&decoded, &mut receiving).unwrap();
                restored = Some(receiving);
            }
            if let Some(receiving) = &mut restored {
                assert_eq!(
                    receiving.objects[&effect].native_lifecycle,
                    world.objects[&effect].native_lifecycle,
                );
                assert_eq!(
                    receiving.objects[&effect].drawable_instance_scale.to_bits(),
                    world.objects[&effect].drawable_instance_scale.to_bits(),
                );
                tick(receiving);
            }
            tick(&mut world);
        }
        let mut restored = restored.expect("mid-pulse receiving world");
        let pulse_outcome = |world: &GameLogic| {
            world.host_object(target).map(|object| {
                (object.is_alive(), object.status.disabled_emp_until_frame)
            })
        };
        assert_eq!(pulse_outcome(&world), pulse_outcome(&restored));
        if airborne {
            assert!(
                world.host_object(target).is_none_or(|aircraft| !aircraft.is_alive()),
                "the pulse at {position:?} destroys the airborne target at fade start, got {:?}",
                world.host_object(target).map(|aircraft| (
                    aircraft.get_position(),
                    aircraft.health.current,
                    aircraft.status.disabled_emp_until_frame,
                )),
            );
        } else {
            let vehicle = world.host_object(target).expect("EMP leaves the ground vehicle alive");
            assert!(vehicle.is_emp_disabled() || vehicle.status.disabled_emp,
                "the authored pulse disables the ground vehicle at fade start");
            assert_eq!(vehicle.status.disabled_emp_until_frame, spawn_frame + 3 + 300);
        }
        for _ in 3..15 {
            let pulse = world.host_object(effect).expect("the authored pulse is still alive");
            assert!(pulse.is_alive());
            assert_eq!(
                pulse.native_lifecycle,
                restored.objects[&effect].native_lifecycle,
            );
            tick(&mut world);
            tick(&mut restored);
        }
        for receiving in [&world, &restored] {
            if let Some(hardened) = hardened {
                let immune = receiving.host_object(hardened).expect("hardened airframe survives");
                assert!(immune.is_alive() && !immune.is_emp_disabled() && immune.status.airborne_target);
            }
            let bystander = receiving.host_object(ground_bystander).expect("ground-mode bystander survives");
            if airborne {
                assert!(
                    !bystander.is_emp_disabled() && !bystander.status.disabled_emp,
                    "EMPUpdate.cpp:198-201 skips non-airborne victims when the intended victim is airborne"
                );
            } else {
                assert!(
                    bystander.is_emp_disabled() || bystander.status.disabled_emp,
                    "positive control: the same non-airborne victim is disabled when the intended victim is not airborne"
                );
                assert_eq!(bystander.status.disabled_emp_until_frame, spawn_frame + 3 + 300);
            }
            assert!(
                receiving.host_object(effect).is_none_or(|pulse| !pulse.is_alive()),
                "the authored pulse dies at its 15-frame deadline",
            );
        }
    }
}
