use super::*;

#[test]
fn actual_definition_parser_retains_sparse_slots_without_asset_registry() {
    let module = crate::assets::ini_parser::BehaviorModuleDefinition {
        class_name: "TransitionDamageFX".into(),
        module_tag: None,
        attributes: [
            (
                "DamagedFXList3".into(),
                "Loc: X:3 Y:4 Z:5 FXList:FX_Third".into(),
            ),
            ("DamagedOCL1".into(), "OCL:OCL_First".into()),
            ("DamagedParticleSystem12".into(), "PSys:Smoke_Last".into()),
        ]
        .into_iter()
        .collect(),
    };
    let mut data = HostTransitionDamageFxData::vehicle_residual();
    overlay_authored_transition_module(&mut data, &module);
    assert_eq!(data.fx_lists_for_state[1], vec!["", "", "FX_Third"]);
    assert_eq!(data.fx_locs_for_state[1][2].loc, [3., 4., 5.]);
    assert_eq!(data.ocl_for_state[1], vec!["OCL_First"]);
    assert_eq!(data.particles_for_state[1].len(), 12);
    assert!(data.particles_for_state[1][0].name.is_empty());
    assert_eq!(data.particles_for_state[1][11].name, "Smoke_Last");
    let event = on_body_damage_state_change(
        &data,
        BodyDamageType::Pristine,
        BodyDamageType::Damaged,
    )
    .unwrap();
    assert!(event.fx_name.is_none());
    assert_eq!(event.extra_fx_names, vec!["", "FX_Third"]);
}
#[test]
fn actual_damage_transition_fires_owned_ocl_at_the_attacker_in_nugget_order() {
    use crate::game_logic::{GameLogic, KindOf, ObjectId, Player, Team, ThingTemplate};
    use crate::game_logic::combat::DamageType;
    use crate::game_logic::host_usa_pilot::HostDeathType;
    use crate::game_logic::object::DamageHitContext;
    use glam::Vec3;

    fn world(selected: &str) -> (GameLogic, ObjectId, ObjectId) {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::Neutral, "Neutral", false));
        world.add_player(Player::new(1, Team::USA, "Victim", true));
        world.add_player(Player::new(2, Team::China, "Attacker", false));
        world.admit_object_creation_list_sources([format!(r#"
ObjectCreationList TransitionRetaliation
  CreateObject
    ObjectNames = BeforeRetaliation
    Count = 1
    Offset = X:30 Y:0 Z:0
  End
  FireWeapon
    Weapon = {selected}
  End
  CreateObject
    ObjectNames = AfterRetaliation
    Count = 1
    Offset = X:30 Y:0 Z:0
  End
End
"#)]).unwrap();
        let weapons = [("TransitionRetaliationWeapon", 10.0), ("OtherRetaliationWeapon", 20.0)]
            .into_iter().map(|(name, damage)| {
                let mut weapon = generals_sim::weapon::WeaponDefinition::new(name.into());
                weapon.primary_damage = damage;
                weapon.primary_damage_radius = 5.0;
                weapon.damage_type = generals_sim::damage::DamageType::Unresistable;
                (name.to_ascii_lowercase(), std::sync::Arc::new(weapon))
            });
        world.rules.combat_rules.weapon_definitions = Some(generals_sim::weapon::WeaponCatalog::from_named_definitions(weapons).unwrap());
        for name in ["TransitionVictim", "TransitionAttacker", "BeforeRetaliation", "AfterRetaliation"] {
            let mut template = ThingTemplate::new(name);
            template.set_health(100.0);
            template.add_kind_of(KindOf::Attackable).add_kind_of(KindOf::Vehicle);
            world.definitions.templates.insert(name.into(), template);
        }
        let victim = world.create_object("TransitionVictim", Team::USA, Vec3::ZERO).unwrap();
        let attacker = world.create_object("TransitionAttacker", Team::China, Vec3::new(30.0, 0.0, 0.0)).unwrap();
        let mut transition = HostTransitionDamageFxData::default();
        transition.enabled = true;
        transition.ocl_for_state[1].push("TransitionRetaliation".into());
        world.objects.get_mut(&victim).unwrap().condition.damage.transition_damage_fx = Some(Box::new(transition));
        (world, victim, attacker)
    }
    fn hit(world: &mut GameLogic, victim: ObjectId, attacker: ObjectId, amount: f32) {
        world.apply_owned_damage(
            victim, amount, Some(attacker), DamageType::Unresistable,
            HostDeathType::Normal, None, &DamageHitContext::default(),
        ).unwrap();
    }
    fn health(world: &GameLogic, name: &str) -> f32 {
        world.objects.registered_values().find(|object| object.identity.template_name == name).unwrap().active_body_ledger.health.current
    }

    let (mut first, victim, attacker) = world("TransitionRetaliationWeapon");
    let (mut second, peer_victim, peer_attacker) = world("OtherRetaliationWeapon");
    assert_eq!((victim, attacker), (peer_victim, peer_attacker));
    hit(&mut first, victim, attacker, 1.0);
    hit(&mut second, victim, attacker, 1.0);
    assert_eq!(first.objects[&attacker].active_body_ledger.health.current, 100.0);
    assert_eq!(second.objects[&attacker].active_body_ledger.health.current, 100.0);
    hit(&mut first, victim, attacker, 39.0);
    hit(&mut second, victim, attacker, 39.0);
    assert_eq!(first.objects[&attacker].active_body_ledger.health.current, 90.0);
    assert_eq!(second.objects[&attacker].active_body_ledger.health.current, 80.0);
    assert_eq!(first.objects[&attacker].condition.damage.last_damage_source, Some(victim));
    assert_eq!(second.objects[&attacker].condition.damage.last_damage_source, Some(victim));
    assert_eq!(health(&first, "BeforeRetaliation"), 90.0);
    assert_eq!(health(&second, "BeforeRetaliation"), 80.0);
    assert_eq!(health(&first, "AfterRetaliation"), 100.0);
    assert_eq!(health(&second, "AfterRetaliation"), 100.0);
    hit(&mut first, victim, attacker, 1.0);
    hit(&mut second, victim, attacker, 1.0);
    assert_eq!(first.objects[&attacker].active_body_ledger.health.current, 90.0);
    assert_eq!(second.objects[&attacker].active_body_ledger.health.current, 80.0);
}

/// Weapon.cpp:1589-1604 — the delayed-damage walk keeps an insertion-order
/// cursor, so a Body callback that queues another due entry (the victim's
/// TransitionDamageFX firing a finite-speed retaliation weapon at the
/// attacker) is still visited before the update returns. Eagerly extracting
/// the due batch first would leave that callback's shot for the next frame.
#[test]
fn delayed_damage_runs_transition_retaliation_appended_for_same_frame() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use crate::game_logic::combat::DamageType;
    use crate::game_logic::combat::tests::{
        combat_test_guard, lifecycle_test_pending_projectile, queue_delayed_impact_for_test,
    };
    use crate::game_logic::combat::live_projectileless_delayed_count_for_test;
    use glam::Vec3;

    let _serial = combat_test_guard();
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::Neutral, "Neutral", false));
    world.add_player(Player::new(1, Team::USA, "Victim", true));
    world.add_player(Player::new(2, Team::China, "Attacker", false));
    world
        .admit_object_creation_list_sources([r#"
ObjectCreationList DelayedTransitionRetaliationOcl
  FireWeapon
    Weapon = DelayedTransitionRetaliation
  End
End
"#
        .to_string()])
        .unwrap();
    // 30 units of travel at weapon_speed 10 takes 3 logic frames; from the
    // u32::MAX-1 consumer frame below that deadline wraps to an already-due
    // value, so the appended entry is due inside the same walk.
    let mut weapon =
        generals_sim::weapon::WeaponDefinition::new("DelayedTransitionRetaliation".into());
    weapon.primary_damage = 10.0;
    weapon.primary_damage_radius = 5.0;
    weapon.damage_type = generals_sim::damage::DamageType::Unresistable;
    weapon.weapon_speed = 10.0;
    world.rules.combat_rules.weapon_definitions = Some(
        generals_sim::weapon::WeaponCatalog::from_named_definitions([
            ("delayedtransitionretaliation".to_string(), weapon),
        ])
        .unwrap(),
    );
    for name in ["DelayedTransitionVictim", "DelayedTransitionAttacker"] {
        let mut template = ThingTemplate::new(name);
        template.set_health(100.0);
        template.add_kind_of(KindOf::Attackable).add_kind_of(KindOf::Vehicle);
        world.definitions.templates.insert(name.into(), template);
    }
    let victim = world
        .create_object("DelayedTransitionVictim", Team::USA, Vec3::ZERO)
        .unwrap();
    let attacker = world
        .create_object(
            "DelayedTransitionAttacker",
            Team::China,
            Vec3::new(30.0, 0.0, 0.0),
        )
        .unwrap();
    let mut transition = HostTransitionDamageFxData::default();
    transition.enabled = true;
    transition.ocl_for_state[1].push("DelayedTransitionRetaliationOcl".into());
    world.objects.get_mut(&victim).unwrap().condition.damage.transition_damage_fx = Some(Box::new(transition));

    // Seed a still-future entry in front of the due one; the walk must skip
    // it without discarding it.
    let victim_pos = world.objects[&victim].get_position();
    let attacker_pos = world.objects[&attacker].get_position();
    world.timing.frame = u32::MAX - 1;
    let mut later = lifecycle_test_pending_projectile("NONE", Some(victim), victim_pos);
    later.shooter_id = attacker;
    later.shooter_pos = attacker_pos;
    later.damage = 10.0;
    later.damage_type = DamageType::Unresistable;
    later.splash_radius = 0.0;
    later.secondary_damage = 0.0;
    later.secondary_damage_radius = 0.0;
    later.detonation_fx_name.clear();
    later.detonation_ocl_name.clear();
    queue_delayed_impact_for_test(&mut world.weapons.combat_system, u32::MAX, later, victim_pos);
    let mut seed = lifecycle_test_pending_projectile("NONE", Some(victim), victim_pos);
    seed.shooter_id = attacker;
    seed.shooter_pos = attacker_pos;
    seed.damage = 40.0;
    seed.damage_type = DamageType::Unresistable;
    seed.splash_radius = 0.0;
    seed.secondary_damage = 0.0;
    seed.secondary_damage_radius = 0.0;
    seed.detonation_fx_name.clear();
    seed.detonation_ocl_name.clear();
    queue_delayed_impact_for_test(&mut world.weapons.combat_system, world.timing.frame, seed, victim_pos);

    world.apply_owned_projectileless_delayed_damage().unwrap();
    // The seed dealt 40 to the victim; its Pristine→Damaged transition ran
    // the OCL's FireWeapon, whose wrapped deadline was already due, so the
    // retaliation's 10 reached the attacker inside this same update.
    assert_eq!(world.objects[&victim].active_body_ledger.health.current, 60.0);
    assert_eq!(world.objects[&attacker].active_body_ledger.health.current, 90.0);
    assert_eq!(
        live_projectileless_delayed_count_for_test(&world.weapons.combat_system),
        1,
        "the future entry stays queued; only due entries ran"
    );
    world.timing.frame = u32::MAX;
    world.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(world.objects[&victim].active_body_ledger.health.current, 50.0);
    assert_eq!(world.objects[&attacker].active_body_ledger.health.current, 90.0);
    assert_eq!(
        live_projectileless_delayed_count_for_test(&world.weapons.combat_system),
        0
    );
    world.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(world.objects[&victim].active_body_ledger.health.current, 50.0);
    assert_eq!(world.objects[&attacker].active_body_ledger.health.current, 90.0);
}

#[test]
fn failed_retirement_retains_receipt_in_its_authored_slot() {
    let mut ids = [10, 0, 20];
    let mut attempts = Vec::new();
    retire_old_transition_ids(&mut ids, |id| {
        attempts.push(id);
        id != 20
    });
    assert_eq!(attempts, vec![10, 20]);
    assert_eq!(ids, [0, 0, 20]);
    retire_old_transition_ids(&mut ids, |_| true);
    assert_eq!(ids, [0, 0, 0]);
}

#[derive(serde::Deserialize)]
struct CppCase {
    name: String,
    arguments: Vec<u32>,
    trace: Vec<String>,
}

#[test]
fn original_cpp_callback_matches_slot_selection_cleanup_and_effect_order() {
    // Expected data is produced only by cpp_transition_slots_oracle.py's verbatim
    // original callback. This checks selection/order and successful cleanup, not
    // native allocation, bone sampling or full-game equivalence.
    let cases: Vec<CppCase> =
        serde_json::from_str(include_str!("cpp_transition_slots.json")).unwrap();
    assert_eq!(cases.len(), 8);
    for case in cases {
        let a = &case.arguments;
        let mut data = HostTransitionDamageFxData::vehicle_residual();
        let state = a[1] as usize;
        for (bits, names, prefix) in [
            (a[2], &mut data.fx_lists_for_state[state], "FX"),
            (a[3], &mut data.ocl_for_state[state], "OCL"),
        ] {
            names.resize(12, String::new());
            for slot in 0..12 {
                if bits & (1 << slot) != 0 {
                    names[slot] = format!("{prefix}_{slot}");
                }
            }
        }
        data.particles_for_state[state].resize(12, HostTransitionParticle::default());
        for slot in 0..12 {
            if a[4] & (1 << slot) != 0 {
                data.particles_for_state[state][slot].name = format!("PS_{slot}");
            }
        }
        data.damage_fx_types = if a[6] != 0 { u64::MAX } else { 0 };
        data.damage_ocl_types = if a[7] != 0 { u64::MAX } else { 0 };
        data.damage_particle_types = if a[8] != 0 { u64::MAX } else { 0 };
        let old = BodyDamageType::from_ordinal(a[0] as u8);
        let new = BodyDamageType::from_ordinal(a[1] as u8);
        let event = on_body_damage_state_change_for_damage(
            &data,
            old,
            new,
            (a[9] != 0).then_some(generals_sim::damage::DamageType::Flame),
        )
        .unwrap();
        let mut ids = [0; 12];
        for slot in 0..12 {
            if a[5] & (1 << slot) != 0 {
                ids[slot] = 100 + slot as u32;
            }
        }
        let mut actual = Vec::new();
        assert_eq!(event.clear_old_state, Some(old.ordinal()));
        retire_old_transition_ids(&mut ids, |id| {
            actual.push(format!("destroy:{id}"));
            true
        });
        for_each_transition_slot(&event, |effect| {
            actual.push(match effect {
                TransitionSlotEffect::Fx { slot, .. } => format!("fx:{slot}"),
                TransitionSlotEffect::Ocl { slot, .. } => format!("ocl:{slot}"),
                TransitionSlotEffect::Particle { slot, .. } => format!("create:{slot}"),
            })
        });
        actual.push(format!(
            "old_ids:{}",
            ids.iter().map(u32::to_string).collect::<Vec<_>>().join(",")
        ));
        let expected: Vec<_> = case
            .trace
            .into_iter()
            .filter(|line| {
                ["destroy:", "fx:", "ocl:", "create:", "old_ids:"]
                    .iter()
                    .any(|prefix| line.starts_with(prefix))
            })
            .collect();
        assert_eq!(actual, expected, "original C++ case {}", case.name);
    }
}

#[cfg(feature = "game_client")]
#[test]
fn native_transition_world_location_uses_canonical_yaw_and_full_affine_transform() {
    use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};
    let mut object = Object::new(
        ThingTemplate::new("AffineTransitionOwner"),
        ObjectId(9939),
        Team::USA,
    );
    let mut location = HostTransitionLoc {
        loc: [1., 0., 0.],
        ..Default::default()
    };
    object.set_transform_matrix(glam::Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2));
    let random = game_engine::common::random_value::SessionRandom::default();
    let world = |object: &Object, location: Option<&HostTransitionLoc>| {
        host_world_receiving(object, location, &random, None, &mut Default::default())
    };
    let yaw_world = world(&object, Some(&location));
    assert!(
        (yaw_world - glam::Vec3::NEG_Z).length() < 1.0e-6,
        "positive Main Y rotation sends local X toward negative world Z"
    );

    let transform = glam::Mat4::from_scale_rotation_translation(
        glam::Vec3::new(2., 3., 4.),
        glam::Quat::from_euler(glam::EulerRot::YXZ, 0.7, 0.4, -0.3),
        glam::Vec3::new(10., 20., 30.),
    );
    object.set_transform_matrix(transform);
    // INI/source XYZ is Z-up: local [2,3,4] becomes Main [2,4,3].
    location.loc = [2., 3., 4.];
    let expected = transform.transform_point3(glam::Vec3::new(2., 4., 3.));
    assert!(
        (world(&object, Some(&location)) - expected).length() < 1.0e-5,
        "FX and OCL share the actual owner's full affine conversion"
    );
    assert_eq!(world(&object, None), transform.w_axis.truncate());
}

#[test]
fn state_reentry_cannot_overwrite_a_failed_retirement_receipt() {
    let mut ids = vec![0, 77];
    let mut attempts = Vec::new();
    assert!(!prepare_transition_slot(&mut ids, 1, |id| {
        attempts.push(id);
        false
    }));
    assert_eq!(ids, vec![0, 77]);
    assert_eq!(attempts, vec![77]);
    assert!(prepare_transition_slot(&mut ids, 1, |id| id == 77));
    assert_eq!(ids, vec![0, 0]);
    assert!(prepare_transition_slot(&mut ids, 3, |_| panic!(
        "empty slot"
    )));
    assert_eq!(ids, vec![0, 0, 0, 0]);
}

#[test]
fn queued_transition_particle_keeps_the_receiving_pose_with_a_same_id_core_actor() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use gamelogic::object::registry::OBJECT_REGISTRY;
    use glam::Vec3;
    use std::sync::{Arc, RwLock};

    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "queued_transition_particle_keeps_the_receiving_pose_with_a_same_id_core_actor",
        || {
            let mut world = GameLogic::new();
            world.add_player(Player::new(0, Team::USA, "Owner", true));
            let mut template = ThingTemplate::new("TransitionOwner");
            template.add_kind_of(KindOf::Vehicle).set_health(100.0);
            world.definitions.templates.insert("TransitionOwner".into(), template);
            let mut debris = ThingTemplate::new("TransitionQueueDebris");
            debris.set_health(10.0);
            world
                .definitions.templates
                .insert("TransitionQueueDebris".into(), debris);
            world.admit_object_creation_list_sources([String::from(
                "ObjectCreationList OCL_TransitionQueueDebris\nCreateObject\nObjectNames = TransitionQueueDebris\nEnd\nEnd\n",
            )]).unwrap();
            let origin = Vec3::new(40.0, 12.0, 24.0);
            let id = world
                .create_object_for_player("TransitionOwner", 0, origin)
                .unwrap();
            let actor = world.objects.get_mut(&id).unwrap();
            actor.condition.damage.transition_damage_fx = Some(Box::new(HostTransitionDamageFxData::default()));
            actor
                .life.death_effects.pending_transition_damage_fx
                .push(HostTransitionDamageFxEvent {
                    new_state: 1,
                    ocl_names: vec!["OCL_TransitionQueueDebris".into()],
                    ocl_locs: vec![HostTransitionLoc {
                        loc: [5.0, 3.0, 2.0],
                        ..Default::default()
                    }],
                    particles: vec![HostTransitionParticle {
                        name: "TransitionOwnerSmoke".into(),
                        loc: [3.0, 0.0, 7.0],
                        ..Default::default()
                    }],
                    ..Default::default()
                });

            let core = gamelogic::system::engine_stores::new_for_world();
            gamelogic::system::engine_stores::with_active_stores(&core, || {
                let foreign = Arc::new(RwLock::new(gamelogic::object::Object::new_raw(
                    Arc::new(gamelogic::common::DefaultThingTemplate::new(
                        "CoreTransitionPeer".into(),
                    )),
                    id.0,
                    generals_sim::object::ObjectStatusMaskType::none(),
                    None,
                )));
                foreign
                    .write()
                    .unwrap()
                    .set_orientation(std::f32::consts::FRAC_PI_2)
                    .unwrap();
                world.with_own_services_mut(|world| {
                    OBJECT_REGISTRY.register_object(id.0, &foreign);
                    world
                        .update_ai_with_effects(&[id], 1.0 / 30.0, &mut Default::default())
                        .unwrap();
                    OBJECT_REGISTRY.unregister_object(id.0);
                });
            });
            let actor = &world.objects[&id];
            let particle = actor.condition.damage.transition_damage_fx.as_ref().unwrap().attached_ids[1][0];
            let entry = world.weapons.combat_particles.get(particle).unwrap();
            assert_eq!(entry.attach_offset, Vec3::new(3.0, 7.0, 0.0));
            assert_eq!(
                entry.position,
                origin + Vec3::new(3.0, 7.0, 0.0),
                "queued transition particles must use the receiving actor orientation"
            );
            let debris = world
                .objects
                .registered_values()
                .find(|object| object.identity.template_name == "TransitionQueueDebris")
                .expect("the queued OCL creates debris in the receiving world");
            assert_eq!(debris.get_position(), origin + Vec3::new(5.0, 2.0, 3.0));
        },
    );
}
