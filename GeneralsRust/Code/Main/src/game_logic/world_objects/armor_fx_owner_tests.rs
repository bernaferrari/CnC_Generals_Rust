//! ActiveBody309–315 and DamageFX61–93 through the real native damage owner.
//! These witnesses cover receiving FX and continuation, not full GPU loading.
use crate::game_logic::combat::DamageType;
use crate::game_logic::host_usa_pilot::HostDeathType;
use crate::game_logic::object::DamageHitContext;
use crate::game_logic::{
    GameLogic, HostArmorSet, Object, ObjectId, Player, Team, ThingTemplate, VeterancyLevel,
};
use game_engine::common::ini::{ini_damage_fx as rules, ini_fx_list as fx};
use generals_sim::object::ObjectShroudStatus;
use glam::Vec3 as Coord3D;
use glam::Mat4 as Matrix3D;
use generals_presentation::fx::HostFxObjectPose;
use glam::Vec3;
use std::sync::mpsc::{Receiver, Sender, channel};

const VICTIM: ObjectId = ObjectId(9811);
const SOURCE: ObjectId = ObjectId(9812);
const DEFINITION: &str = "DamageFX_ReceivingArmorOwner";
const MINOR: &str = "FX_ReceivingArmorMinor";
const MAJOR: &str = "FX_ReceivingArmorMajor";
const VETERAN: &str = "FX_ReceivingArmorVeteran";

#[derive(Debug)]
struct Observed(&'static str, HostFxObjectPose, Option<HostFxObjectPose>);
struct Observe(&'static str, Sender<Observed>);
impl game_client::fx_list::FXNugget for Observe {
    fn do_fx_pos(
        &self,
        _: Option<&Coord3D>,
        _: Option<&Matrix3D>,
        _: f32,
        _: Option<&Coord3D>,
        _: f32,
    ) {
        panic!("DamageFX must retain object primary/secondary dispatch");
    }
    fn do_fx_obj_host(&self, primary: &HostFxObjectPose, secondary: Option<&HostFxObjectPose>) {
        self.1
            .send(Observed(self.0, *primary, secondary.copied()))
            .unwrap();
    }
}
/// Session-owned FX content: C++ loads FXList.ini and DamageFX.ini into the
/// running game's stores, so each receiving world admits its own catalogs.
struct Content {
    fx: game_client::fx_list::FXListStore,
    damage_fx: rules::DamageFXStore,
}
impl Content {
    fn world(&self) -> GameLogic {
        world_admitting(Some(self), &[])
    }
}
fn install() -> (Receiver<Observed>, Content) {
    let (sender, receiver) = channel();
    let mut fx = game_client::fx_list::FXListStore::new();
    for name in [MINOR, MAJOR, VETERAN] {
        let mut definition = fx::FXList::new(name.into());
        definition.add_nugget(fx::FXNugget::ViewShake {
            shake_type: fx::CameraShakeType::Normal,
        });
        let mut list = game_client::fx_list::FXList::from_definition(&definition);
        list.add_fx_nugget(Box::new(Observe(name, sender.clone())));
        fx.add_fx_list(name.into(), list);
    }
    let mut definition = rules::DamageFX::new();
    for dt in [
        rules::DamageType::SmallArms,
        rules::DamageType::Explosion,
        rules::DamageType::Healing,
        rules::DamageType::Unresistable,
        rules::DamageType::Status,
        rules::DamageType::Falling,
    ] {
        definition.set_major_minor_fx(dt, Some(MAJOR.into()), Some(MINOR.into()), 25.);
        definition.set_major_minor_fx_at_level(
            dt,
            1,
            Some(VETERAN.into()),
            Some(VETERAN.into()),
            25.,
        );
    }
    let mut ini = game_engine::common::ini::INI::new();
    rules::parse_time(&mut ini, &mut definition, &["Default", "1000"]).unwrap();
    rules::parse_veterancy_time(&mut ini, &mut definition, &["VETERAN", "Default", "2000"])
        .unwrap();
    let mut damage_fx = rules::DamageFXStore::new();
    damage_fx.add_damage_fx(DEFINITION.into(), definition);
    (receiver, Content { fx, damage_fx })
}
fn world() -> GameLogic {
    world_admitting(None, &[])
}
fn world_admitting(content: Option<&Content>, sources: &[(&str, &str)]) -> GameLogic {
    let mut world = GameLogic::new();
    if !sources.is_empty() {
        world
            .admit_object_ini_sources(
                sources
                    .iter()
                    .map(|(name, ini)| (name.to_string().into(), ini.to_string())),
            )
            .unwrap();
    }
    if let Some(content) = content {
        world.admit_fx_catalog(content.fx.clone());
        world.rules.combat_rules.damage_fx_definitions = content.damage_fx.clone();
    }
    world.add_player(Player::new(0, Team::Neutral, "Neutral", false));
    world.add_player(Player::new(1, Team::USA, "Owner", true));
    world.add_player(Player::new(2, Team::China, "Attacker", false));
    let mut template = ThingTemplate::new("ArmorOwnerVictim");
    template.set_health(1000.);
    template.body.armor_sets.push(HostArmorSet {
        conditions: 0,
        armor: None,
        damage_fx: Some(DEFINITION.into()),
    });
    let mut victim = Object::new(template, VICTIM, Team::USA);
    victim.owner_player_id = Some(1);
    victim.set_position(Vec3::new(7., 0., 11.));
    world.objects.insert(VICTIM, victim);
    let mut source = Object::new(ThingTemplate::new("ArmorOwnerSource"), SOURCE, Team::China);
    source.owner_player_id = Some(2);
    source.set_position(Vec3::new(17., 0., 23.));
    world.objects.insert(SOURCE, source);
    reveal(&world);
    world
}

#[test]
fn same_name_damage_fx_uses_the_driving_worlds_definitions() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "same_name_damage_fx_uses_the_driving_worlds_definitions",
        || {
            let mut left = world();
            let mut right = world();
            for (world, time) in [(&mut left, 1000), (&mut right, 2000)] {
                let source =
                    format!("DamageFX {DEFINITION}\n ThrottleTime = SMALL_ARMS {time}\nEnd\n");
                world.rules.combat_rules.damage_fx_definitions = rules::DamageFXStore::new();
                world.rules.combat_rules.damage_fx_definitions.apply_source(&source).unwrap();
                world.timing.frame = 5;
            }
            hit(&mut left, 5.0, None, DamageType::Bullet);
            hit(&mut right, 5.0, None, DamageType::Bullet);
            assert_eq!(left.objects[&VICTIM].active_body_ledger.next_damage_fx_time, 35);
            assert_eq!(right.objects[&VICTIM].active_body_ledger.next_damage_fx_time, 65);
        },
    );
}
fn reveal(world: &GameLogic) {
    let mut shroud = world.services.world_services.shroud().lock().unwrap();
    shroud.init_shroud_grid(128., 128.);
    shroud.reveal_map_for_player_permanently(1).unwrap();
    shroud.set_host_object_shroud_status(1, VICTIM.0, ObjectShroudStatus::Clear);
    shroud.set_host_object_shroud_status(1, SOURCE.0, ObjectShroudStatus::Shrouded);
}
fn hit(world: &mut GameLogic, amount: f32, source: Option<ObjectId>, dt: DamageType) {
    world
        .apply_owned_damage(
            VICTIM,
            amount,
            source,
            dt,
            HostDeathType::Normal,
            None,
            &DamageHitContext::default(),
        )
        .unwrap();
}
fn one(events: &Receiver<Observed>, expected: &'static str, source: Option<ObjectId>) {
    let event = events
        .try_recv()
        .expect("actual authored Armor FX must execute inline");
    assert_eq!(event.0, expected);
    assert_eq!(event.1.id, VICTIM.0);
    assert_eq!(event.1.position, Coord3D::new(7., 11., 0.));
    assert_eq!(event.2.map(|p| ObjectId(p.id)), source);
    if source == Some(SOURCE) {
        assert_eq!(event.2.unwrap().position, Coord3D::new(17., 23., 0.));
    }
    assert!(
        events.try_recv().is_err(),
        "selected list must execute once"
    );
}
fn foreign_state() -> (u32, u32, u32, u32, u32, u32) {
    game_client::display::view::with_tactical_view_ref(|view| {
        let position = view.position();
        let offset = view.impulse_shake_offset();
        (
            position.x.to_bits(),
            position.y.to_bits(),
            position.z.to_bits(),
            view.camera_shake_intensity().to_bits(),
            offset.x.to_bits(),
            offset.y.to_bits(),
        )
    })
}

#[test]
fn native_armor_fx_uses_receiving_camera_source_rank_and_current_source_pose() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "native_armor_fx_uses_receiving_camera_source_rank_and_current_source_pose",
        || {
            let (events, content) = install();
            game_client::display::view::with_tactical_view(|view| {
                use game_client::display::view::{CameraShakeType, Point3};
                let at = Point3::new(-100000., -200000., 9.);
                view.set_position(&at);
                view.reset_camera_shake();
                let mut rules = game_engine::common::global_data::GlobalData::default();
                rules.shake.shake_normal_intensity = 1.25;
                rules.shake.max_shake_intensity = 10.;
                rules.shake.max_shake_range = 100.;
                view.shake_with_services(&at, CameraShakeType::Normal, &rules, &mut |_, _| 0.75);
                view.tick_impulse_shake();
            });
            let foreign = foreign_state();
            let mut owner = content.world();
            let mut peer = content.world();
            peer.view.session_view.target = Vec3::splat(100000.);
            owner.objects.get_mut(&SOURCE).unwrap().veterancy.experience.level = VeterancyLevel::Veteran;
            owner.timing.frame = 123;
            hit(&mut owner, 5., Some(SOURCE), DamageType::Bullet);
            one(&events, VETERAN, Some(SOURCE));
            assert_eq!(owner.objects[&VICTIM].active_body_ledger.next_damage_fx_time, 183);
            assert!(
                owner.view.session_view.impulse.intensity > 0.,
                "ambient ArmorFX leaves receiving owner untouched"
            );
            assert_eq!(peer.view.session_view.impulse.intensity, 0.);
            assert_eq!(foreign_state(), foreign);
            // Change the source rank, not the victim rank, after the throttle ends.
            owner.timing.frame = 183;
            owner.objects.get_mut(&SOURCE).unwrap().veterancy.experience.level = VeterancyLevel::Rookie;
            owner.objects.get_mut(&VICTIM).unwrap().veterancy.experience.level = VeterancyLevel::Veteran;
            hit(&mut owner, 5., Some(SOURCE), DamageType::Bullet);
            one(&events, MINOR, Some(SOURCE));
            owner.timing.frame = 213;
            hit(&mut owner, 30., Some(SOURCE), DamageType::Bullet);
            one(&events, MAJOR, Some(SOURCE));
            peer.reset();
            assert_eq!(foreign_state(), foreign);
        },
    );
}

#[test]
fn native_armor_zero_throttle_and_healing_continue_after_object_view_restore() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "native_armor_zero_throttle_and_healing_continue_after_object_view_restore",
        || {
            let (events, content) = install();
            let mut owner = content.world();
            owner.timing.frame = 10;
            hit(&mut owner, 0., None, DamageType::Bullet);
            assert!(events.try_recv().is_err());
            assert_eq!(owner.objects[&VICTIM].active_body_ledger.next_damage_fx_time, 40);
            hit(&mut owner, 5., None, DamageType::Bullet);
            assert!(
                events.try_recv().is_err(),
                "zero amount still commits throttle"
            );
            let before = owner.view.session_view.capture();
            let objects =
                [VICTIM, SOURCE].map(|id| (id, serde_json::to_vec(&owner.objects[&id]).unwrap()));
            let mut restored = content.world();
            restored.timing.frame = 10;
            restored.view.session_view.admit(before).unwrap();
            for (id, bytes) in objects {
                restored
                    .objects
                    .insert(id, serde_json::from_slice(&bytes).unwrap());
            }
            for world in [&mut owner, &mut restored] {
                world.timing.frame = 39;
                hit(world, 5., None, DamageType::Bullet);
                assert!(events.try_recv().is_err());
                world.timing.frame = 40;
                hit(world, 5., None, DamageType::Bullet);
                one(&events, MINOR, None);
                // A different type bypasses the previous type's deadline.
                hit(world, 30., None, DamageType::Explosive);
                one(&events, MAJOR, None);
                world
                    .apply_owned_healing(VICTIM, 10., Some(SOURCE))
                    .unwrap();
                one(&events, MINOR, Some(SOURCE));
                assert_eq!(world.objects[&VICTIM].active_body_ledger.next_damage_fx_time, 70);
            }
            assert_eq!(
                owner.objects[&VICTIM].active_body_ledger.health.current,
                restored.objects[&VICTIM].active_body_ledger.health.current
            );
            assert_eq!(
                owner.view.session_view.impulse.intensity,
                restored.view.session_view.impulse.intensity
            );
            let checkpoint = owner.view.session_view.capture();
            restored.view.session_view.admit(checkpoint).unwrap();
            for _ in 0..4 {
                owner.view.session_view.advance_impulse();
                restored.view.session_view.advance_impulse();
                assert_eq!(
                    owner.view.session_view.capture(),
                    restored.view.session_view.capture()
                );
            }
            assert!(
                events.try_recv().is_err(),
                "admission and visual continuation never replay Armor FX"
            );
        },
    );
}

#[test]
fn native_armor_early_status_missing_source_and_capped_healing_keep_original_amounts() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "native_armor_early_status_missing_source_and_capped_healing_keep_original_amounts",
        || {
            let (events, content) = install();
            let mut owner = content.world();
            owner.objects.get_mut(&VICTIM).unwrap().condition.damage.last_damage_source = Some(SOURCE);
            owner.timing.frame = 17;
            owner.objects.get_mut(&SOURCE).unwrap().veterancy.experience.level = VeterancyLevel::Veteran;
            hit(&mut owner, 5., Some(SOURCE), DamageType::Status);
            one(&events, VETERAN, Some(SOURCE));
            assert_eq!(owner.objects[&VICTIM].active_body_ledger.next_damage_fx_time, 77);
            assert_eq!(owner.objects[&VICTIM].active_body_ledger.health.current, 1000.);
            owner.timing.frame = 77;
            let frozen =
                DamageHitContext::new(owner.objects.get(&SOURCE), None, DamageType::Status);
            owner
                .apply_owned_damage(
                    VICTIM,
                    30.,
                    Some(ObjectId(99999)),
                    DamageType::Status,
                    HostDeathType::Normal,
                    None,
                    &frozen,
                )
                .unwrap();
            one(&events, MAJOR, None);
            assert_eq!(owner.objects[&VICTIM].active_body_ledger.health.current, 1000.);
            assert!(owner.view.session_view.impulse.intensity > 0.);
            // Healing FX uses the adjusted input, even when only 5HP can fit.
            owner.objects.get_mut(&VICTIM).unwrap().active_body_ledger.health.current = 995.;
            owner
                .apply_owned_healing(VICTIM, 30., Some(VICTIM))
                .unwrap();
            one(&events, MAJOR, Some(VICTIM));
            assert_eq!(owner.objects[&VICTIM].active_body_ledger.health.current, 1000.);
        },
    );
}

#[test]
fn native_armor_selection_observes_kill_credit_promotion_before_fx() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "native_armor_selection_observes_kill_credit_promotion_before_fx",
        || {
            let (events, content) = install();
            let mut owner = content.world();
            owner.roster.players.get_mut(&1).unwrap().alliance_team = 1;
            owner.roster.players.get_mut(&2).unwrap().alliance_team = 2;
            assert_eq!(
                owner.player_relationship(2, 1),
                game_engine::common::game_common::Relationship::Enemies
            );
            let source = owner.objects.get_mut(&SOURCE).unwrap();
            source.template_mut().veterancy.is_trainable = true;
            source.template_mut().veterancy.veterancy_xp_thresholds = [1., 100000., 200000.];
            let victim = owner.objects.get_mut(&VICTIM).unwrap();
            victim.template_mut().veterancy.experience_value = 100.;
            victim.template_mut().veterancy.experience_values = [100.; 4];
            assert_eq!(
                owner.objects[&SOURCE].veterancy.experience.level,
                VeterancyLevel::Rookie
            );
            owner.timing.frame = 77;
            hit(&mut owner, 2000., Some(SOURCE), DamageType::Bullet);
            one(&events, VETERAN, Some(SOURCE));
            assert_eq!(
                owner.objects[&SOURCE].veterancy.experience.level,
                VeterancyLevel::Veteran
            );
            assert!(owner.objects[&VICTIM].active_body_ledger.kill_experience_awarded);
            assert!(owner.objects[&VICTIM].status.on_die_started);
            assert_eq!(owner.objects[&VICTIM].active_body_ledger.next_damage_fx_time, 137);
            assert!(
                owner.objects.contains_key(&VICTIM),
                "onDie does not physically remove the receiver"
            );
        },
    );
}

#[test]
fn native_residual_and_physics_armor_tails_use_their_receiving_services() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "native_residual_and_physics_armor_tails_use_their_receiving_services",
        || {
            let (events, content) = install();
            let mut owner = content.world();
            owner.objects.get_mut(&SOURCE).unwrap().veterancy.experience.level = VeterancyLevel::Veteran;
            owner.timing.frame = 100;
            assert!(!owner.apply_damage_owned(
                VICTIM,
                5.,
                Some(SOURCE),
                DamageType::Bullet,
                HostDeathType::Normal,
                None,
            ).expect("residual damage completes"));
            one(&events, VETERAN, Some(SOURCE));
            assert!(owner.view.session_view.impulse.intensity > 0.);
            let mut falling = content.world();
            falling.timing.frame = 101;
            let victim = falling.objects.get_mut(&VICTIM).unwrap();
            victim.veterancy.experience.level = VeterancyLevel::Veteran;
            victim.set_position(Vec3::new(7., -1., 11.));
            victim.motion.physics_motion.was_airborne_last_frame = true;
            victim.motion.collision.immune_to_falling_damage = false;
            victim.set_velocity_per_tick(Vec3::new(0., -4., 0.));
            victim.motion.physics.physics_mass = 1.;
            victim.motion.collision.fall_height_damage_factor = 1.;
            victim.motion.physics_motion.stick_to_ground = false;
            victim.motion.physics_motion.allow_to_fall = true;
            falling.stamp_airborne_targets_from_locomotor(&[VICTIM]);
            one(&events, VETERAN, Some(VICTIM));
            assert!(falling.objects[&VICTIM].active_body_ledger.health.current < 1000.);
            assert!(falling.view.session_view.impulse.intensity > 0.);
        },
    );
}

#[test]
fn forwarded_hive_hit_runs_the_riders_own_armor_fx_and_kill_credit() {
    // C++ HiveStructureBody.cpp:79-100 forwards the same DamageInfo to the
    // closest rider's attemptDamage: the rider's ArmorFX (source rank,
    // throttle) and kill credit run on the child, never on the hull.
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "forwarded_hive_hit_runs_the_riders_own_armor_fx_and_kill_credit",
        || {
            let (_events, content) = install();
            // Admitted HiveStructureBody + Contain, no SpawnBehavior: the
            // forwarded target is the real world-owned rider (VICTIM).
            let ini = "Object HiveArmorBunker\n KindOf = STRUCTURE SELECTABLE\n Body = HiveStructureBody BunkerBody\n PropagateDamageTypesToSlavesWhenExisting = SMALL_ARMS\n SwallowDamageTypesIfSlavesNotExisting = SMALL_ARMS\n MaxHealth = 5000\n InitialHealth = 5000\n End\n Behavior = TransportContain BunkerContain\n Slots = 5\n End\nEnd\n";
            let mut owner = world_admitting(Some(&content), &[("HiveArmorBunker.ini", ini)]);
            owner.roster.players.get_mut(&1).unwrap().alliance_team = 1;
            owner.roster.players.get_mut(&2).unwrap().alliance_team = 2;
            let hive = owner
                .create_object_for_player("HiveArmorBunker", 1, Vec3::new(7., 0., 11.))
                .unwrap();
            assert!(owner.host_object_mut(hive).unwrap().add_occupant(VICTIM));
            let source = owner.objects.get_mut(&SOURCE).unwrap();
            source.template_mut().veterancy.is_trainable = true;
            source.template_mut().veterancy.veterancy_xp_thresholds = [1., 100000., 200000.];
            let victim = owner.objects.get_mut(&VICTIM).unwrap();
            victim.template_mut().veterancy.experience_value = 100.;
            victim.template_mut().veterancy.experience_values = [100.; 4];
            owner.timing.frame = 77;
            owner
                .apply_owned_damage(
                    hive,
                    2000.,
                    Some(SOURCE),
                    DamageType::Bullet,
                    HostDeathType::Normal,
                    None,
                    &DamageHitContext::default(),
                )
                .unwrap();
            // The Observe nugget is not reachable once object content is
            // admitted (FX list store rebuild), so the rider's ArmorFX is
            // proven by its own DamageFX throttle stamp. 77 + 60 frames is
            // the VETERAN-source 2000ms throttle: the rider's kill credit
            // promoted SOURCE (threshold 1) before the rider's ArmorFX
            // selected by source rank; Rookie would stamp 77 + 30.
            assert_eq!(owner.objects[&hive].active_body_ledger.health.current, 5000.);
            assert_eq!(owner.objects[&hive].active_body_ledger.next_damage_fx_time, 0);
            assert_eq!(
                owner.objects[&VICTIM].active_body_ledger.next_damage_fx_time, 137,
                "rider's own DamageFX throttle stamped from the forwarded hit"
            );
            assert!(owner.objects[&VICTIM].active_body_ledger.kill_experience_awarded);
            assert!(owner.objects[&VICTIM].status.on_die_started);
            assert_eq!(
                owner.objects[&SOURCE].veterancy.experience.current, 100.,
                "kill credit for the rider goes to the hive attacker"
            );
        },
    );
}
