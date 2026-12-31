//! C++ StealthUpdate / StealthUpgrade are selected and parameterized by the
//! authored module data (StealthUpdate.cpp:107-401, 568-814;
//! StealthUpgrade.cpp:27-42), never by the template name. Real receiving
//! admission + object creation + the production frame update.
use crate::game_logic::{GameLogic, ObjectId, Player, Team};
use glam::Vec3;

fn object(name: &str, kind: &str, modules: &str) -> String {
    format!(
        "Object {name}\nKindOf = {kind} SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\n{modules}End\n"
    )
}

fn world(objects: &[String]) -> GameLogic {
    let mut world = GameLogic::new();
    world
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "receiving-stealth-update.ini".into(),
                objects.concat(),
            )])
            .unwrap(),
        )
        .unwrap();
    world
}

fn tick_to(world: &mut GameLogic, frame: u32) {
    while world.timing.frame < frame {
        world.timing.frame += 1;
        world.update_stealth_and_detection().unwrap();
    }
}

fn stealthed(world: &GameLogic, id: ObjectId) -> bool {
    world.host_object(id).unwrap().status.stealthed
}

fn stealth_module(body: &str) -> String {
    format!("Behavior = StealthUpdate StealthTag\n{body}End\n")
}

#[test]
fn stealth_constructor_consumes_one_receiving_client_random_draw() {
    let mut world = world(&[
        object("Cloaked", "INFANTRY", &stealth_module("InnateStealth = Yes\n")),
        object("Unarmed", "INFANTRY", ""),
    ]);
    world.view.session_view.client_random.seed_random(0x1234);
    let mut expected = world.view.session_view.client_random.clone();
    let first = expected.next_real(0.0, std::f32::consts::PI);
    let second = expected.next_real(0.0, std::f32::consts::PI);

    let a = world.create_object("Cloaked", Team::GLA, Vec3::ZERO).unwrap();
    world.create_object("Unarmed", Team::GLA, Vec3::ZERO).unwrap();
    let b = world.create_object("Cloaked", Team::GLA, Vec3::ZERO).unwrap();

    assert_eq!(world.host_object(a).unwrap().sensors.stealth_update.pulse_phase, first);
    assert_eq!(world.host_object(b).unwrap().sensors.stealth_update.pulse_phase, second);
    assert_eq!(world.view.session_view.client_random.seed_words(), expected.seed_words());
}

#[test]
fn stealth_constructor_random_streams_are_world_owned() {
    let definition = object("Cloaked", "INFANTRY", &stealth_module("InnateStealth = Yes\n"));
    let mut first = world(std::slice::from_ref(&definition));
    let mut second = world(&[definition]);
    first.view.session_view.client_random.seed_random(0x1234);
    second.view.session_view.client_random.seed_random(0x1234);
    let unchanged = second.view.session_view.client_random.seed_words();

    let first_id = first.create_object("Cloaked", Team::GLA, Vec3::ZERO).unwrap();
    first.create_object("Cloaked", Team::GLA, Vec3::ZERO).unwrap();
    assert_eq!(second.view.session_view.client_random.seed_words(), unchanged);

    let second_id = second.create_object("Cloaked", Team::GLA, Vec3::ZERO).unwrap();
    assert_eq!(first_id, second_id);
    assert_eq!(
        first.host_object(first_id).unwrap().sensors.stealth_update.pulse_phase,
        second.host_object(second_id).unwrap().sensors.stealth_update.pulse_phase
    );
    assert_ne!(first.view.session_view.client_random.seed_words(), second.view.session_view.client_random.seed_words());
}

#[test]
fn authored_stealth_delay_gates_the_first_cloak() {
    // 1000 ms -> 30 logic frames (parseDurationUnsignedInt).
    let mut world = world(&[
        object(
            "PlainSneaker",
            "INFANTRY",
            &stealth_module("StealthDelay = 1000\nStealthForbiddenConditions = ATTACKING\nInnateStealth = Yes\n"),
        ),
        object("GLAInfantryJarmenKell", "INFANTRY", ""),
    ]);
    let sneaker = world.create_object("PlainSneaker", Team::GLA, Vec3::ZERO).unwrap();
    let named = world
        .create_object("GLAInfantryJarmenKell", Team::GLA, Vec3::X)
        .unwrap();
    assert!(world.host_object(sneaker).unwrap().sensors.concealment.innate_stealth, "InnateStealth sets CAN_STEALTH");
    assert!(!stealthed(&world, sneaker), "the constructor only arms StealthDelay");
    tick_to(&mut world, 29);
    assert!(!stealthed(&world, sneaker));
    tick_to(&mut world, 30);
    assert!(stealthed(&world, sneaker), "cloaks once m_stealthAllowedFrame passes");
    tick_to(&mut world, 120);
    assert!(!stealthed(&world, named), "a hero name without a StealthUpdate never cloaks");
    assert!(!world.host_object(named).unwrap().sensors.concealment.innate_stealth);
}

#[test]
fn firing_primary_reveals_and_rearms_the_delay_but_secondary_does_not() {
    // 2000 ms -> 60 frames.
    let mut world = world(&[object(
        "PlainSentry",
        "VEHICLE",
        &stealth_module("StealthDelay = 2000\nStealthForbiddenConditions = FIRING_PRIMARY MOVING\nInnateStealth = Yes\n"),
    )]);
    let id = world.create_object("PlainSentry", Team::USA, Vec3::ZERO).unwrap();
    tick_to(&mut world, 60);
    assert!(stealthed(&world, id));
    let mut combat = crate::game_logic::combat::CombatSystem::new();
    let mut attacks = crate::game_logic::host_attack_log::AttackEvents::default();
    let mut sounds = Vec::new();
    {
        let obj = world.host_object_mut(id).unwrap();
        crate::fixture_content::arm_with_slot_stats(obj, [Some(crate::game_logic::Weapon {
            last_fire_time: -10.0,
            ..Default::default()
        }), Some(crate::game_logic::Weapon {
            last_fire_time: -10.0,
            ..Default::default()
        }), None]);
    }

    // A secondary shot while IS_FIRING_WEAPON keeps the cloak.
    {
        let obj = world.host_object_mut(id).unwrap();
        obj.set_active_weapon_slot(1);
        assert!(obj.fire_at(
            ObjectId(999), 61.0 / 30.0, 61, &mut combat, &mut attacks,
            &mut crate::game_logic::ObjectAudio::record(&mut sounds),
        ));
        assert_eq!(obj.armament.firing.last_fire_slot, 1);
        assert_eq!(obj.armament.secondary_weapon.as_deref().unwrap().last_fire_frame, 61);
        obj.set_status_firing_weapon(true);
    }
    tick_to(&mut world, 61);
    assert!(stealthed(&world, id), "FIRING_PRIMARY ignores the secondary slot");

    // A primary shot this frame reveals and re-arms StealthDelay.
    {
        let obj = world.host_object_mut(id).unwrap();
        obj.set_active_weapon_slot(0);
        assert!(obj.fire_at(
            ObjectId(999), 62.0 / 30.0, 62, &mut combat, &mut attacks,
            &mut crate::game_logic::ObjectAudio::record(&mut sounds),
        ));
        assert_eq!(obj.armament.firing.last_fire_slot, 0);
        assert_eq!(obj.armament.weapon.as_ref().unwrap().last_fire_frame, 62);
    }
    tick_to(&mut world, 62);
    assert!(!stealthed(&world, id));
    assert_eq!(world.host_object(id).unwrap().sensors.stealth_update.allowed_frame, 122);

    world.host_object_mut(id).unwrap().set_status_firing_weapon(false);
    tick_to(&mut world, 121);
    assert!(!stealthed(&world, id), "StealthDelay holds the re-cloak");
    tick_to(&mut world, 122);
    assert!(stealthed(&world, id));
}

#[test]
fn moving_above_the_authored_threshold_reveals() {
    // MoveThresholdSpeed is parseVelocityReal: 30 per second -> 1 per frame.
    let mut world = world(&[object(
        "PlainScout",
        "INFANTRY",
        &stealth_module(
            "StealthDelay = 0\nStealthForbiddenConditions = MOVING\nMoveThresholdSpeed = 30\nInnateStealth = Yes\n",
        ),
    )]);
    let id = world.create_object("PlainScout", Team::USA, Vec3::ZERO).unwrap();
    tick_to(&mut world, 1);
    assert!(stealthed(&world, id));
    // A diagonal at exactly 30 units/s is still permitted. Adding just
    // one unit/s of vertical motion takes the combined speed over the limit.
    for (frame, velocity, cloaked) in [
        (2, Vec3::X * 29., true),
        (3, Vec3::new(18., 0., 24.), true),
        (4, Vec3::new(18., 1., 24.), false),
        (5, Vec3::Z * 30., true),
    ] {
        world.host_object_mut(id).unwrap().set_physical_velocity(velocity);
        tick_to(&mut world, frame);
        assert_eq!(stealthed(&world, id), cloaked, "world velocity {velocity:?}");
    }
}

#[test]
fn authored_required_and_forbidden_status_gate_cloak() {
    let mut world = world(&[object(
        "StatusSneaker",
        "INFANTRY",
        &stealth_module(
            "StealthDelay = 0\nInnateStealth = Yes\nRequiredStatus = BOOBY_TRAPPED\nForbiddenStatus = DETECTED\n",
        ),
    )]);
    let id = world.create_object("StatusSneaker", Team::USA, Vec3::ZERO).unwrap();
    tick_to(&mut world, 1);
    assert!(!stealthed(&world, id));
    world.host_object_mut(id).unwrap().status.booby_trapped = true;
    tick_to(&mut world, 2);
    assert!(stealthed(&world, id));
    world.host_object_mut(id).unwrap().set_status_detected(true);
    tick_to(&mut world, 3);
    assert!(!stealthed(&world, id));
}

#[test]
fn detection_reveal_wakes_idle_enemies_only_for_authored_order_idle() {
    let mut world = world(&[
        object(
            "LoudSneaker",
            "INFANTRY",
            &stealth_module(
                "StealthDelay = 1000\nInnateStealth = Yes\nOrderIdleEnemiesToAttackMeUponReveal = Yes\n",
            ),
        ),
        object("QuietSneaker", "INFANTRY", &stealth_module("StealthDelay = 1000\nInnateStealth = Yes\n")),
        object("PlainGuard", "INFANTRY", ""),
    ]);
    let loud = world.create_object("LoudSneaker", Team::GLA, Vec3::ZERO).unwrap();
    let quiet = world.create_object("QuietSneaker", Team::GLA, Vec3::new(0.0, 0.0, 400.0)).unwrap();
    let guard = world.create_object("PlainGuard", Team::USA, Vec3::new(10.0, 0.0, 0.0)).unwrap();
    let quiet_guard = world
        .create_object("PlainGuard", Team::USA, Vec3::new(10.0, 0.0, 400.0))
        .unwrap();
    for id in [guard, quiet_guard] {
        let obj = world.host_object_mut(id).unwrap();
        obj.sensors.vision.vision_range = 100.0;
        obj.orders.next_mood_check_time = 999;
    }
    tick_to(&mut world, 30);
    assert!(stealthed(&world, loud) && stealthed(&world, quiet));

    // markAsDetected(): numFrames 0 -> now + StealthDelay.
    world.mark_stealth_detected(loud, 0);
    world.mark_stealth_detected(quiet, 0);
    let loud_obj = world.host_object(loud).unwrap();
    assert!(!loud_obj.status.detected, "marking only updates the timer");
    assert_eq!(loud_obj.sensors.stealth_update.detection_expires_frame, 60);
    assert_eq!(world.host_object(guard).unwrap().orders.next_mood_check_time, 30);
    assert_eq!(
        world.host_object(quiet_guard).unwrap().orders.next_mood_check_time,
        999,
        "no OrderIdleEnemiesToAttackMeUponReveal, no wake"
    );
    tick_to(&mut world, 31);
    assert!(world.host_object(loud).unwrap().status.detected);
    tick_to(&mut world, 60);
    assert!(!world.host_object(loud).unwrap().status.detected, "detection expires");
}

#[test]
fn reveal_distance_precedes_temporary_grant_countdown() {
    let mut world = world(&[
        object(
            "GrantSneaker",
            "INFANTRY",
            &stealth_module(
                "StealthDelay = 1000\nInnateStealth = No\nGrantedBySpecialPower = Yes\nRevealDistanceFromTarget = 100\n",
            ),
        ),
        object("GrantVictim", "INFANTRY", ""),
    ]);
    let sneaker = world.create_object("GrantSneaker", Team::GLA, Vec3::ZERO).unwrap();
    let victim = world
        .create_object("GrantVictim", Team::USA, Vec3::new(50.0, 0.0, 0.0))
        .unwrap();
    world.receive_stealth_grant(sneaker, true, 1);
    world.host_object_mut(sneaker).unwrap().targeting.target = Some(victim);

    tick_to(&mut world, 1);
    let object = world.host_object(sneaker).unwrap();
    assert_eq!(
        object.sensors.stealth_update.frames_granted, 1,
        "C++ StealthUpdate.cpp:674-715 reveals and returns before m_framesGranted--"
    );
    assert!(object.sensors.concealment.innate_stealth && object.status.stealthed);
    assert_eq!(object.sensors.stealth_update.detection_expires_frame, 31);
    assert!(
        !object.status.detected,
        "markAsDetected only arms the expiry frame before the early return"
    );

    world.host_object_mut(sneaker).unwrap().targeting.target = None;
    tick_to(&mut world, 2);
    let object = world.host_object(sneaker).unwrap();
    assert_eq!(object.sensors.stealth_update.frames_granted, 0);
    assert!(!object.sensors.concealment.innate_stealth && !object.status.stealthed);
    assert!(
        object.status.detected,
        "the armed expiry is reconciled after the grant countdown on the next update"
    );
}

#[test]
fn stealth_upgrade_grants_can_stealth_to_existing_and_late_built_units() {
    let modules = format!(
        "{}Behavior = StealthUpgrade CamoTag\nTriggeredBy = Upgrade_TestCamo\nEnd\n",
        stealth_module("StealthDelay = 0\nStealthForbiddenConditions = ATTACKING\nInnateStealth = No\n"),
    );
    let mut world = world(&[object("PlainRebel", "INFANTRY", &modules)]);
    world.add_player(Player::new(0, Team::GLA, "Owner", true));
    let early = world.create_object_for_player("PlainRebel", 0, Vec3::ZERO).unwrap();
    tick_to(&mut world, 5);
    assert!(!world.host_object(early).unwrap().sensors.concealment.innate_stealth);
    assert!(!stealthed(&world, early), "InnateStealth No waits for the upgrade");

    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        &mut world,
        "Upgrade_TestCamo",
        "PLAYER",
        0,
        1,
    );
    world.add_completed_player_upgrade(0, "Upgrade_TestCamo");
    assert!(world.host_object(early).unwrap().sensors.concealment.innate_stealth, "StealthUpgrade sets CAN_STEALTH");
    tick_to(&mut world, 6);
    assert!(stealthed(&world, early));

    // Object::initObject -> updateUpgradeModules replays the completed upgrade.
    let late = world.create_object_for_player("PlainRebel", 0, Vec3::X).unwrap();
    assert!(world.host_object(late).unwrap().sensors.concealment.innate_stealth);
    tick_to(&mut world, 7);
    assert!(stealthed(&world, late));
}

#[test]
fn detection_status_waits_for_awake_update_and_cloak_delay() {
    let mut world = world(&[object(
        "DelayedDetectorTarget",
        "INFANTRY",
        &stealth_module("StealthDelay = 1000\nInnateStealth = Yes\n"),
    )]);
    let id = world.create_object("DelayedDetectorTarget", Team::GLA, Vec3::ZERO).unwrap();
    world.mark_stealth_detected(id, 60);
    tick_to(&mut world, 1);
    assert!(!world.host_object(id).unwrap().status.detected, "cloak delay returns before detection");
    world.host_object_mut(id).unwrap().set_status_disabled_emp(true);
    tick_to(&mut world, 30);
    assert!(!world.host_object(id).unwrap().status.detected, "disabled update does not apply detection");
    world.host_object_mut(id).unwrap().set_status_disabled_emp(false);
    tick_to(&mut world, 31);
    assert!(world.host_object(id).unwrap().status.detected);
    world.host_object_mut(id).unwrap().set_status_disabled_emp(true);
    tick_to(&mut world, 60);
    assert!(world.host_object(id).unwrap().status.detected, "disabled update does not expire detection");
    world.host_object_mut(id).unwrap().set_status_disabled_emp(false);
    tick_to(&mut world, 61);
    assert!(!world.host_object(id).unwrap().status.detected);
}

#[test]
fn stealth_upgrade_grants_only_current_weapon_spawn_roster() {
    let modules = format!(
        "{}Behavior = DefaultProductionExitUpdate Exit\nEnd\nBehavior = SpawnBehavior Spawn\nOneShot = Yes\nSpawnNumber = 1\nSpawnTemplateName = UpgradeSlave\nEnd\nBehavior = StealthUpgrade Upgrade\nTriggeredBy = Upgrade_TestCamo\nEnd\n",
        stealth_module("StealthDelay = 0\nInnateStealth = No\n")
    );
    let mut world = world(&[
        object("UpgradeNest", "STRUCTURE SPAWNS_ARE_THE_WEAPONS", &modules),
        object("OrdinaryNest", "STRUCTURE", &modules),
        object("UpgradeSlave", "INFANTRY", &stealth_module("StealthDelay = 0\nInnateStealth = No\n")),
    ]);
    world.add_player(Player::new(0, Team::GLA, "Owner", true));
    let nest = world.create_object_for_player("UpgradeNest", 0, Vec3::ZERO).unwrap();
    let ordinary = world.create_object_for_player("OrdinaryNest", 0, Vec3::X).unwrap();
    // SpawnBehavior::update creates the batch on its first sparse pass through
    // the parent's ExitInterface (SpawnBehavior.cpp:186-247, createSpawn).
    fn spawn_pass(world: &mut GameLogic) {
        world.timing.frame += 1;
        world.update_spawn_behavior_with_effects(&mut Default::default()).unwrap();
    }
    spawn_pass(&mut world);
    let child = world.host_object(nest).unwrap().life.spawn_behavior.child_births()[0].0;
    let ordinary_child = world.host_object(ordinary).unwrap().life.spawn_behavior.child_births()[0].0;
    assert!(!world.host_object(child).unwrap().sensors.concealment.innate_stealth);

    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        &mut world,
        "Upgrade_TestCamo",
        "PLAYER",
        0,
        1,
    );
    world.add_completed_player_upgrade(0, "Upgrade_TestCamo");
    assert!(world.host_object(nest).unwrap().sensors.concealment.innate_stealth);
    assert!(world.host_object(child).unwrap().sensors.concealment.innate_stealth);
    assert!(!world.host_object(child).unwrap().status.stealthed, "the upgrade sets CAN_STEALTH only");
    assert!(!world.host_object(ordinary_child).unwrap().sensors.concealment.innate_stealth);

    // SpawnBehavior::createSpawn does not copy the parent's CAN_STEALTH:
    // the parent's already-completed upgrade ran before this child existed.
    let late = world.create_object_for_player("UpgradeNest", 0, Vec3::Z).unwrap();
    spawn_pass(&mut world);
    let late_child = world.host_object(late).unwrap().life.spawn_behavior.child_births()[0].0;
    assert!(world.host_object(late).unwrap().sensors.concealment.innate_stealth);
    assert!(!world.host_object(late_child).unwrap().sensors.concealment.innate_stealth);
}

fn spawn_behavior_and_stealth_pass(world: &mut GameLogic) {
    world.timing.frame += 1;
    world
        .update_spawn_behavior_with_effects(&mut Default::default())
        .unwrap();
    world.update_stealth_and_detection().unwrap();
}

fn pack_upgrade_world() -> GameLogic {
    let parent_modules = format!(
        "{}Behavior = DefaultProductionExitUpdate Exit\nEnd\nBehavior = SpawnBehavior Spawn\nOneShot = Yes\nSpawnNumber = 1\nSpawnTemplateName = PackUpgradeSlave\nEnd\nBehavior = StealthUpgrade Upgrade\nTriggeredBy = Upgrade_PackCamo\nEnd\n",
        stealth_module("StealthDelay = 0\nInnateStealth = No\n")
    );
    world(&[
        object(
            "PackUpgradeNest",
            "STRUCTURE SPAWNS_ARE_THE_WEAPONS",
            &parent_modules,
        ),
        object(
            "PackUpgradeSlave",
            "INFANTRY",
            &stealth_module("StealthDelay = 2000\nInnateStealth = No\n"),
        ),
    ])
}

fn spawn_pack_upgrade_world() -> (GameLogic, ObjectId, ObjectId) {
    let mut world = pack_upgrade_world();
    world.add_player(Player::new(0, Team::GLA, "Owner", true));
    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        &mut world,
        "Upgrade_PackCamo",
        "PLAYER",
        0,
        1,
    );
    let parent = world
        .create_object_for_player("PackUpgradeNest", 0, Vec3::ZERO)
        .unwrap();
    spawn_behavior_and_stealth_pass(&mut world);
    let child = world.host_object(parent).unwrap().life.spawn_behavior.child_births()[0].0;
    (world, parent, child)
}

#[test]
fn spawn_stealth_upgrade_propagates_capability_not_cloak_and_is_instance_scoped() {
    let (mut world_a, parent_a, child_a) = spawn_pack_upgrade_world();
    let (world_b, parent_b, child_b) = spawn_pack_upgrade_world();
    assert_eq!((parent_a, child_a), (parent_b, child_b));
    for world in [&world_a, &world_b] {
        assert!(!world.host_object(parent_a).unwrap().sensors.concealment.innate_stealth);
        assert!(!world.host_object(child_a).unwrap().sensors.concealment.innate_stealth);
    }

    world_a.add_completed_player_upgrade(0, "Upgrade_PackCamo");
    assert!(world_a.host_object(parent_a).unwrap().sensors.concealment.innate_stealth);
    assert!(world_a.host_object(child_a).unwrap().sensors.concealment.innate_stealth);
    assert!(
        !world_a.host_object(parent_a).unwrap().status.stealthed
            && !world_a.host_object(child_a).unwrap().status.stealthed,
        "giveSlavesStealthUpgrade writes CAN_STEALTH, not STEALTHED"
    );
    assert!(!world_b.host_object(parent_b).unwrap().sensors.concealment.innate_stealth);
    assert!(!world_b.host_object(child_b).unwrap().sensors.concealment.innate_stealth);

    let mut world_b = world_b;
    world_a.update_stealth_and_detection().unwrap();
    world_b.update_stealth_and_detection().unwrap();
    assert!(
        world_a.host_object(parent_a).unwrap().status.stealthed,
        "areAllSlavesStealthed asks allowedToStealth, not the child's current STEALTHED bit"
    );
    assert!(
        !world_a.host_object(child_a).unwrap().status.stealthed,
        "the child's own StealthDelay still gates its cloak"
    );
    assert!(!world_b.host_object(parent_b).unwrap().status.stealthed);
    assert!(!world_b.host_object(child_b).unwrap().status.stealthed);

    tick_to(&mut world_a, 60);
    tick_to(&mut world_b, 60);
    assert!(!world_a.host_object(child_a).unwrap().status.stealthed);
    assert!(!world_b.host_object(parent_b).unwrap().status.stealthed);
    tick_to(&mut world_a, 61);
    tick_to(&mut world_b, 61);
    assert!(world_a.host_object(child_a).unwrap().status.stealthed);
    assert!(!world_b.host_object(parent_b).unwrap().status.stealthed);
    assert!(!world_b.host_object(child_b).unwrap().status.stealthed);
}

fn pack_fire_world() -> GameLogic {
    let strict_parent_modules = format!(
        "Behavior = DefaultProductionExitUpdate Exit\nEnd\nBehavior = SpawnBehavior Spawn\nOneShot = Yes\nSpawnNumber = 2\nSpawnTemplateName = StrictPackSlave\nEnd\n{}",
        stealth_module("StealthDelay = 0\nInnateStealth = Yes\n")
    );
    let lenient_parent_modules = format!(
        "Behavior = DefaultProductionExitUpdate Exit\nEnd\nBehavior = SpawnBehavior Spawn\nOneShot = Yes\nSpawnNumber = 1\nSpawnTemplateName = LenientPackSlave\nEnd\n{}",
        stealth_module("StealthDelay = 0\nInnateStealth = Yes\n")
    );
    world(&[
        object(
            "StrictPackNest",
            "STRUCTURE SPAWNS_ARE_THE_WEAPONS",
            &strict_parent_modules,
        ),
        object(
            "LenientPackNest",
            "STRUCTURE SPAWNS_ARE_THE_WEAPONS",
            &lenient_parent_modules,
        ),
        object(
            "StrictPackSlave",
            "INFANTRY",
            &stealth_module(
                "StealthDelay = 1000\nStealthForbiddenConditions = ATTACKING\nInnateStealth = Yes\n",
            ),
        ),
        object(
            "LenientPackSlave",
            "INFANTRY",
            &stealth_module("StealthDelay = 1000\nInnateStealth = Yes\n"),
        ),
    ])
}

fn spawn_pack_fire_world() -> (GameLogic, ObjectId, Vec<ObjectId>, ObjectId, ObjectId) {
    let mut world = pack_fire_world();
    world.add_player(Player::new(0, Team::GLA, "Owner", true));
    let strict_parent = world
        .create_object_for_player("StrictPackNest", 0, Vec3::ZERO)
        .unwrap();
    let lenient_parent = world
        .create_object_for_player("LenientPackNest", 0, Vec3::new(100.0, 0.0, 0.0))
        .unwrap();
    // The second strict slave is produced by the next sparse spawn pass at
    // frame 16; frame 46 lets its 1000 ms re-cloak delay finish too.
    for _ in 0..46 {
        spawn_behavior_and_stealth_pass(&mut world);
    }
    let strict_children: Vec<ObjectId> = world
        .host_object(strict_parent)
        .unwrap()
        .life.spawn_behavior.child_births()
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(strict_children.len(), 2);
    let lenient_child = world
        .host_object(lenient_parent)
        .unwrap()
        .life.spawn_behavior.child_births()[0]
        .0;
    (
        world,
        strict_parent,
        strict_children,
        lenient_parent,
        lenient_child,
    )
}

#[test]
fn spawn_pack_fire_reveals_slaves_not_spawner_and_child_rules_decide_isolation() {
    let (mut world_a, strict_parent_a, strict_children_a, lenient_parent_a, lenient_child_a) =
        spawn_pack_fire_world();
    let (mut world_b, strict_parent_b, strict_children_b, lenient_parent_b, lenient_child_b) =
        spawn_pack_fire_world();
    assert_eq!(strict_parent_a, strict_parent_b);
    assert_eq!(strict_children_a, strict_children_b);
    assert_eq!(
        (lenient_parent_a, lenient_child_a),
        (lenient_parent_b, lenient_child_b)
    );
    for id in strict_children_a.iter().copied().chain([
        strict_parent_a,
        lenient_parent_a,
        lenient_child_a,
    ]) {
        assert!(
            world_a.host_object(id).unwrap().status.stealthed,
            "{id:?} initially cloaked"
        );
    }

    let firing_strict = strict_children_a[1];
    world_a
        .host_object_mut(firing_strict)
        .unwrap()
        .set_status_firing_weapon(true);
    world_a
        .host_object_mut(lenient_child_a)
        .unwrap()
        .set_status_firing_weapon(true);
    for _ in 0..2 {
        world_a.timing.frame += 1;
        world_a.update_stealth_and_detection().unwrap();
        world_b.timing.frame += 1;
        world_b.update_stealth_and_detection().unwrap();
    }

    let now = world_a.timing.frame;
    let strict_parent = world_a.host_object(strict_parent_a).unwrap();
    assert!(
        !strict_parent.status.stealthed,
        "a forbidden firing slave blocks the pack cloak"
    );
    assert!(
        !strict_parent.status.detected,
        "revealSlaves marks only the slaves, never the spawner"
    );
    let unfired = world_a.host_object(strict_children_a[0]).unwrap();
    assert!(
        unfired.status.stealthed,
        "markAsDetected does not itself clear STEALTHED"
    );
    assert!(unfired.status.detected);
    assert_eq!(unfired.sensors.stealth_update.detection_expires_frame, now + 30);
    let fired = world_a.host_object(firing_strict).unwrap();
    assert!(
        !fired.status.stealthed,
        "the slave's own ATTACKING rule clears its cloak"
    );
    assert!(fired.status.detected);
    assert_eq!(fired.sensors.stealth_update.detection_expires_frame, now + 30);

    let lenient_parent = world_a.host_object(lenient_parent_a).unwrap();
    assert!(
        lenient_parent.status.stealthed,
        "a firing slave with no forbidden fire condition remains allowedToStealth"
    );
    assert!(!lenient_parent.status.detected);
    let lenient_child = world_a.host_object(lenient_child_a).unwrap();
    assert!(lenient_child.status.stealthed);
    assert!(!lenient_child.status.detected);

    for id in strict_children_b.iter().copied().chain([
        strict_parent_b,
        lenient_parent_b,
        lenient_child_b,
    ]) {
        let object = world_b.host_object(id).unwrap();
        assert!(object.status.stealthed, "{id:?} peer world stays cloaked");
        assert!(!object.status.detected, "{id:?} peer world is not revealed");
    }
}

#[test]
fn spawn_pack_child_without_stealth_update_blocks_spawner_cloak() {
    let parent_modules = format!(
        "Behavior = DefaultProductionExitUpdate Exit\nEnd\nBehavior = SpawnBehavior Spawn\nOneShot = Yes\nSpawnNumber = 1\nSpawnTemplateName = NoStealthModuleSlave\nEnd\n{}",
        stealth_module("StealthDelay = 0\nInnateStealth = Yes\n")
    );
    let mut world = world(&[
        object(
            "NoModulePackNest",
            "STRUCTURE SPAWNS_ARE_THE_WEAPONS",
            &parent_modules,
        ),
        object("NoStealthModuleSlave", "INFANTRY", ""),
    ]);
    world.add_player(Player::new(0, Team::GLA, "Owner", true));
    let parent = world
        .create_object_for_player("NoModulePackNest", 0, Vec3::ZERO)
        .unwrap();
    spawn_behavior_and_stealth_pass(&mut world);
    let child = world.host_object(parent).unwrap().life.spawn_behavior.child_births()[0].0;
    assert!(
        world
            .host_object(child)
            .unwrap()
            .stealth_update_data()
            .is_none()
    );
    assert!(
        !world.host_object(parent).unwrap().status.stealthed,
        "a live slave without getStealth() makes areAllSlavesStealthed false"
    );
    assert!(!world.host_object(parent).unwrap().status.detected);
    assert!(!world.host_object(child).unwrap().status.detected);
}
