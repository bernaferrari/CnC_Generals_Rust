//! CPP PhysicsUpdate1475/1742 and SquishCollide: attemptDamage completes
//! score/onDie/Armor before collision processing resumes on installed objects.
use crate::game_logic::{GameLogic, ObjectId, Player, Team, VeterancyLevel};
use game_engine::common::ini::{ini_damage_fx as damage, ini_fx_list as fx};
use generals_sim::object::ObjectShroudStatus;
use glam::Vec3 as Coord3D;
use glam::Mat4 as Matrix3D;
use gamelogic::helpers::HostFxObjectPose;
use glam::Vec3;
use std::sync::mpsc::{Receiver, Sender, channel};

const ZERO: &str = "FX_CrushPhaseZero";
const DIE: &str = "FX_CrushPhaseDie";
const NORMAL: &str = "FX_CrushPhaseNormal";
const VETERAN: &str = "FX_CrushPhaseVeteran";
const CRUSHER: ObjectId = ObjectId(98001);

struct Observe(&'static str, Sender<(&'static str, Option<u32>)>);
impl game_client::fx_list::FXNugget for Observe {
    fn do_fx_pos(
        &self,
        _: Option<&Coord3D>,
        _: Option<&Matrix3D>,
        _: f32,
        _: Option<&Coord3D>,
        _: f32,
    ) {
        panic!("crush Die/Armor must retain object-form FX");
    }
    fn do_fx_obj_host(&self, _: &HostFxObjectPose, secondary: Option<&HostFxObjectPose>) {
        self.1
            .send((self.0, secondary.map(|pose| pose.id)))
            .unwrap();
    }
}
fn install() -> (Receiver<(&'static str, Option<u32>)>, game_client::fx_list::FXListStore) {
    let (send, receive) = channel();
    let mut catalog = game_client::fx_list::FXListStore::new();
    for name in [ZERO, DIE, NORMAL, VETERAN] {
        let mut definition = fx::FXList::new(name.into());
        definition.add_nugget(fx::FXNugget::ViewShake {
            shake_type: fx::CameraShakeType::Normal,
        });
        let mut owned = game_client::fx_list::FXList::from_definition(&definition);
        owned.add_fx_nugget(Box::new(Observe(name, send.clone())));
        catalog.add_fx_list(name.into(), owned);
    }
    let mut rules = damage::DamageFX::new();
    rules.set_major_minor_fx(
        damage::DamageType::Crush,
        Some(NORMAL.into()),
        Some(ZERO.into()),
        1.,
    );
    rules.set_major_minor_fx_at_level(
        damage::DamageType::Crush,
        1,
        Some(VETERAN.into()),
        Some(ZERO.into()),
        1.,
    );
    damage::init_global_damage_fx_store();
    damage::get_damage_fx_store_mut()
        .unwrap()
        .add_damage_fx("DamageFX_CrushPhase".into(), rules);
    (receive, catalog)
}
fn admit_fx(world: &mut GameLogic, catalog: &game_client::fx_list::FXListStore) {
    world.admit_fx_baseline(catalog.clone());
    if let Some(definitions) = damage::get_damage_fx_store() {
        world.rules.combat_rules.damage_fx_base = definitions.clone();
        world.rules.combat_rules.damage_fx_definitions = definitions.clone();
    }
}
fn world(squish: bool) -> (GameLogic, ObjectId) {
    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "physics_death_phase.ini".into(),
        format!(
            r#"
Object CrushPhaseSource
  KindOf = VEHICLE SCORE
  Geometry = CYLINDER
  GeometryIsSmall = Yes
  GeometryMajorRadius = 2
  GeometryMinorRadius = 2
  GeometryHeight = 4
  CrusherLevel = 2
  IsTrainable = Yes
  ExperienceRequired = 0 1 100000 200000
  Body = ActiveBody SourceBody
    MaxHealth = 100
    InitialHealth = 100
  End
End
Object CrushPhaseVictim
  KindOf = INFANTRY SCORE
  CrushableLevel = 0
  Geometry = CYLINDER
  GeometryMajorRadius = 4
  GeometryMinorRadius = 4
  GeometryHeight = 8
  ExperienceValue = 100 100 100 100
  Body = ActiveBody BodyTag
    MaxHealth = 100
    InitialHealth = 100
  End
  ArmorSet
    Conditions = None
    Armor = None
    DamageFX = DamageFX_CrushPhase
  End
  Behavior = FXListDie FxTag
    DeathFX = {DIE}
  End
  Behavior = CrushDie CrushTag
  End
  Behavior = KeepObjectDie KeepTag
  End
End
"#
        ),
    )])
    .unwrap();
    let mut world = GameLogic::new();
    // The original crush modules. Enhanced has run_over.rs instead.
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    world.add_player(Player::new(0, Team::Neutral, "Neutral", false));
    for (id, team) in [(1, Team::USA), (2, Team::China)] {
        let mut player = Player::new(id, team, "CrushPhase", id == 1);
        player.alliance_team = id as i32;
        world.add_player(player);
    }
    world.admit_receiving_module_content(content).unwrap();
    let victim = world
        .create_object_for_player("CrushPhaseVictim", 1, Vec3::ZERO)
        .unwrap();
    let object = world.objects.get_mut(&victim).unwrap();
    object.motion.collision.crushable_level = 0;
    object.display.selection_radius = 4.;
    object.motion.collision.has_squish_collide = squish;
    world.set_next_object_id_for_restore(CRUSHER);
    let crusher_id = world
        .create_object_for_player("CrushPhaseSource", 2, Vec3::new(-20., 0., 0.))
        .expect("actual receiving high-ID crush source");
    assert_eq!(crusher_id, CRUSHER);
    let (crusher, partition) = world.host_object_and_partition_mut(crusher_id).unwrap();
    assert!(crusher.thing().template.veterancy.is_trainable);
    assert_eq!(
        crusher.thing().template.veterancy.veterancy_xp_thresholds,
        [1., 100000., 200000.]
    );
    crusher.set_orientation_with_partition_owner(0., partition);
    crusher.movement.velocity = Vec3::X * 5.;
    let mut shroud = world.services.world_services.shroud().lock().unwrap();
    shroud.init_shroud_grid(128., 128.);
    shroud.reveal_map_for_player_permanently(1).unwrap();
    for id in [CRUSHER, victim] {
        shroud.set_host_object_shroud_status(1, id.0, ObjectShroudStatus::Clear);
    }
    drop(shroud);
    (world, victim)
}

#[test]
fn installed_overlap_completes_death_and_promotion_before_armor_in_both_crush_paths() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "installed_overlap_completes_death_and_promotion_before_armor_in_both_crush_paths",
        || {
            let (events, catalog) = install();
            for squish in [false, true] {
                let (mut owner, victim) = world(squish);
                admit_fx(&mut owner, &catalog);
                let (peer, peer_victim) = world(squish);
                assert_eq!(victim, peer_victim);
                assert!(owner.apply_overlap_crush_check(CRUSHER, victim, false).unwrap());
                assert_eq!(owner.objects[&victim].active_body_ledger.health.current, 100.);
                assert!(!owner.objects[&victim].is_undetected_defector());
                assert_eq!(
                    events.try_iter().collect::<Vec<_>>(),
                    vec![],
                    "CPP DamageFX::getDamageFXList suppresses zero-amount nuggets"
                );
                assert_eq!(
                    owner.objects[&victim].active_body_ledger.last_damage_fx_done,
                    Some(crate::game_logic::combat::DamageType::Crush),
                    "zero contact still commits Armor throttle bookkeeping before geometry"
                );
                owner.set_fixture_object_position(
                    CRUSHER,
                    Vec3::new(if squish { -0.5 } else { 2.2 }, 0., 0.),
                );
                if squish {
                    // SquishCollide is victim-owned (SquishCollide.cpp:71-101):
                    // the kill arrives through the victim's own onCollide module
                    // walk, never through PhysicsBehavior::checkForOverlapCollision.
                    owner.dispatch_host_collide_modules(victim, CRUSHER).unwrap();
                } else {
                    assert!(owner.apply_overlap_crush_check(CRUSHER, victim, false).unwrap());
                }
                assert_eq!(
                    events.try_iter().collect::<Vec<_>>(),
                    vec![(DIE, Some(CRUSHER.0)), (VETERAN, Some(CRUSHER.0))],
                    "actual world onDie and kill promotion must complete before outer Armor"
                );
                assert!(owner.objects[&victim].status.on_die_started);
                assert!(
                    owner.objects[&victim]
                        .life.native_die_runtime
                        .completed
                        .contains(&1)
                );
                assert_eq!(
                    owner.objects[&CRUSHER].veterancy.experience.level,
                    VeterancyLevel::Veteran
                );
                assert_eq!(owner.objects[&CRUSHER].veterancy.experience.current, 100.);
                assert_eq!(
                    owner.objects.registered_len(),
                    2,
                    "callbacks run with both identities installed"
                );
                assert!(owner.view.session_view.impulse.intensity > 0.);
                assert_eq!(peer.view.session_view.impulse.intensity, 0.);
                assert_eq!(peer.objects[&victim].active_body_ledger.health.current, 100.);
                assert!(!peer.objects[&victim].status.on_die_started);
                let builder = crate::save_load::snapshot::SnapshotBuilder::new();
                let saved = builder.create_world_snapshot(&owner).unwrap();
                let bytes = generals_save::codec::encode(&saved).unwrap();
                let decoded =
                    crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
                // C++ load admits the same map/player/team definitions before
                // applying a saved roster. A bare world has no prototypes.
                let (mut restored, restored_victim) = world(squish);
                assert_eq!(restored_victim, victim);
                builder
                    .restore_from_snapshot(&decoded, &mut restored)
                    .unwrap();
                assert!(restored.objects[&victim].status.on_die_started);
                assert_eq!(
                    restored.objects[&victim].life.native_die_runtime.completed,
                    owner.objects[&victim].life.native_die_runtime.completed
                );
                assert!(
                    events.try_recv().is_err(),
                    "restoring completed death never replays its FX"
                );
            }
        },
    );
}

#[test]
fn saved_physics_continues_through_world_collision_callbacks_in_order() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "saved_physics_continues_through_world_collision_callbacks_in_order",
        || {
            let (events, catalog) = install();
            let (mut owner, victim) = world(false);
            admit_fx(&mut owner, &catalog);
            let (peer, peer_victim) = world(false);
            assert_eq!(victim, peer_victim);
            // Begin just past the authored front crush point, as in the
            // direct source-order fixture; retain a real nonzero Euler step.
            owner.set_fixture_object_position(CRUSHER, Vec3::new(2.2, 0., 0.));
            {
                let crusher = owner.objects.get_mut(&CRUSHER).unwrap();
                crusher.movement.velocity = Vec3::new(0.25, 0., 0.);
                crusher.motion.physics.physics_mass = 2.;
                crusher.motion.physics.pending_velocity_change = Vec3::new(0.1, 0., 0.);
                crusher.motion.physics.last_velocity_change = Vec3::new(0.2, 0., 0.);
                crusher.motion.physics.motive_force_expires = 2;
                crusher.motion.physics_motion.extra_friction = 0.01;
            }
            {
                let target = owner.objects.get_mut(&victim).unwrap();
                target.motion.shock.stun_frames = 24;
                target.motion.shock.yaw_rate = 0.02;
                target.motion.shock.allow_bounce = true;
                target.motion.physics_motion.extra_bounciness = 0.4;
                target.motion.collision.immune_to_falling_damage = true;
            }
            let builder = crate::save_load::snapshot::SnapshotBuilder::new();
            let saved = builder.create_world_snapshot(&owner).unwrap();
            let bytes = generals_save::codec::encode(&saved).unwrap();
            let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
            let (mut restored, restored_victim) = world(false);
            admit_fx(&mut restored, &catalog);
            assert_eq!(victim, restored_victim);
            builder.restore_from_snapshot(&decoded, &mut restored).unwrap();
            // Saves always load with today's rules.
            restored.rules.motion_rules = owner.rules.motion_rules;
            assert!(events.try_iter().next().is_none(), "load must not dispatch collide FX");

            let source_contacts = owner.tick_physics_collisions_all();
            let source_effects: Vec<_> = events.try_iter().collect();
            let restored_contacts = restored.tick_physics_collisions_all();
            let restored_effects: Vec<_> = events.try_iter().collect();
            assert!(source_contacts > 0, "the world must dispatch a real contact");
            assert_eq!(restored_contacts, source_contacts);
            assert_eq!(source_effects, vec![(DIE, Some(CRUSHER.0)), (VETERAN, Some(CRUSHER.0))]);
            assert_eq!(restored_effects, source_effects, "onDie must precede outer Armor FX");
            for id in [CRUSHER, victim] {
                let a = &owner.objects[&id];
                let b = &restored.objects[&id];
                assert_eq!(a.get_position(), b.get_position());
                assert_eq!(a.movement.velocity, b.movement.velocity);
                assert_eq!(a.motion.physics.pending_velocity_change, b.motion.physics.pending_velocity_change);
                assert_eq!(a.previous_velocity_change(), b.previous_velocity_change());
                assert_eq!(a.motion.collision.collision_interaction.last_collidee, b.motion.collision.collision_interaction.last_collidee);
                assert_eq!(a.motion.collision.collision_interaction.current_overlap, b.motion.collision.collision_interaction.current_overlap);
                assert_eq!(a.motion.collision.collision_interaction.previous_overlap, b.motion.collision.collision_interaction.previous_overlap);
                assert_eq!(a.motion.shock.stun_frames, b.motion.shock.stun_frames);
                assert_eq!(a.motion.shock.allow_bounce, b.motion.shock.allow_bounce);
                assert_eq!(a.motion.physics_motion.was_airborne_last_frame, b.motion.physics_motion.was_airborne_last_frame);
                assert_eq!(a.status.on_die_started, b.status.on_die_started);
                assert_eq!(a.active_body_ledger.health.current, b.active_body_ledger.health.current);
            }
            assert_eq!(peer.objects[&victim].active_body_ledger.health.current, 100.);
            assert!(!peer.objects[&victim].status.on_die_started);
            assert_eq!(peer.objects[&CRUSHER].get_position(), Vec3::new(-20., 0., 0.));
            assert_eq!(peer.view.session_view.impulse.intensity, 0.);
        },
    );
}

#[test]
fn initial_contact_continuation_rereads_crush_flags_and_current_geometry() {
    use crate::game_logic::object::{OverlapCrushResume, OverlapCrushStep};
    for callback_crushed_both in [false, true] {
        let (mut world, victim) = world(false);
        let [Some(crusher), Some(crushee)] = world.objects.get_disjoint_mut([&CRUSHER, &victim])
        else {
            panic!("admitted pair")
        };
        let OverlapCrushStep::Damage { request, resume } =
            crusher.step_overlap_crush(crushee, false, false, OverlapCrushResume::Start)
        else {
            panic!("initial contact must yield its zero hit")
        };
        assert_eq!(request.amount, 0.);
        assert_eq!(request.source, Some(CRUSHER));
        assert!(matches!(resume, OverlapCrushResume::AfterInitialContact));
        // Model changes made during the completed synchronous zero-hit callback.
        // The continuation may carry phase identity, never these future reads.
        crusher.set_position_with_partition_owner(
            Vec3::new(2.2, 0., 0.),
            0,
            &mut Default::default(),
            &mut world.partition_manager,
        );
        crushee.active_body_ledger.front_crushed = callback_crushed_both;
        crushee.active_body_ledger.back_crushed = callback_crushed_both;
        let next = crusher.step_overlap_crush(crushee, false, false, resume);
        if callback_crushed_both {
            assert!(matches!(next, OverlapCrushStep::Complete(true)));
        } else {
            let OverlapCrushStep::Damage { request, .. } = next else {
                panic!("fresh position passes the crush point")
            };
            assert!(request.amount > 100.);
            assert_eq!(request.victim, victim);
        }
    }
    // The victim-side collide-module dispatch delivers the squish itself:
    // DAMAGE_CRUSH huge amount, then friend_setUndetectedDefector(FALSE)
    // (SquishCollide.cpp:88-94), with no physics isVerySmall3D gate.
    let (mut world, victim) = world(true);
    world.set_fixture_object_position(CRUSHER, Vec3::new(-0.5, 0., 0.));
    {
        let crusher = world.objects.get_mut(&CRUSHER).unwrap();
        // Creeping below the physics VERY_SMALL_VEL gate: C++ still squishes
        // because only the closing dot product is tested.
        crusher.movement.velocity = Vec3::new(0.005, 0., 0.);
    }
    world
        .dispatch_host_collide_modules(victim, CRUSHER)
        .unwrap();
    let crushee = world.objects.get(&victim).unwrap();
    assert!(
        crushee.status.destroyed || crushee.active_body_ledger.health.current <= 0.,
        "victim-side squish must kill without the physics velocity gate"
    );
}

#[test]
fn overlap_advances_for_mobile_wreck_and_hidden_stunned_objects() {
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut world = GameLogic::new();
    world.add_player(Player::new(1, Team::USA, "Physics", true));
    for (name, kind) in [("MobileOverlap", KindOf::Vehicle), ("StaticOverlap", KindOf::Immobile)] {
        let mut template = ThingTemplate::new(name);
        template.add_kind_of(kind).set_health(100.0);
        world.definitions.templates.insert(name.to_string(), template);
    }

    let overlap = ObjectId(99701);
    let mut cases = Vec::new();
    for (index, (template, hidden, destroyed, stun, advances)) in [
        ("MobileOverlap", false, false, 0, true),
        ("MobileOverlap", true, false, 0, false),
        ("StaticOverlap", false, true, 0, true),
        ("StaticOverlap", true, false, 20, true),
        ("StaticOverlap", false, false, 0, false),
    ]
    .into_iter()
    .enumerate()
    {
        let id = world
            .create_object_for_player(template, 1, Vec3::new(100.0 * index as f32, 0.0, 40.0))
            .unwrap();
        let object = world.objects.get_mut(&id).unwrap();
        object.display.appearance.drawable_hidden = hidden;
        object.status.destroyed = destroyed;
        object.motion.physics_motion.allow_to_fall = destroyed;
        object.motion.shock.stun_frames = stun;
        object.motion.collision.collision_interaction.current_overlap = Some(overlap);
        object.motion.physics_motion.landing_splat_done = true;
        cases.push((id, advances));
    }

    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    for (id, advances) in cases {
        let object = &world.objects[&id];
        assert_eq!(object.motion.collision.collision_interaction.previous_overlap, advances.then_some(overlap));
        assert_eq!(object.motion.collision.collision_interaction.current_overlap, (!advances).then_some(overlap));
        assert!(!object.motion.physics_motion.landing_splat_done);
    }
}

#[test]
fn own_troops_and_unmanned_vehicles_never_trigger_either_crush_path() {
    for own in [true, false] {
        let (mut w, victim) = world(true);
        let driver = w.objects.get_mut(&CRUSHER).unwrap();
        if own {
            driver.owner_player_id = Some(1);
        } else {
            driver.status.disabled_unmanned = true;
        }
        w.set_fixture_object_position(CRUSHER, Vec3::new(-0.5, 0., 0.));
        w.dispatch_host_collide_modules(victim, CRUSHER).unwrap();
        w.set_fixture_object_position(CRUSHER, Vec3::new(2.2, 0., 0.));
        // Even if a caller supplies stale diplomacy during a capture.
        assert!(!w.apply_overlap_crush_check(CRUSHER, victim, false).unwrap());
        let infantry = &w.objects[&victim];
        assert_eq!(infantry.active_body_ledger.health.current, 100.);
        assert!(!infantry.active_body_ledger.front_crushed && !infantry.active_body_ledger.back_crushed);
    }
}
