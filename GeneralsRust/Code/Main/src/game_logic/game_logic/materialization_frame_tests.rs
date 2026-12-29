//! Clock ownership at the actual host materialization boundary. The global
//! coupled shadow log remains separate migration debt; accepted and materialized delayed
//! damage belongs to the accepting CombatSystem.
//! C++ JetAIUpdate.cpp:2057-2074 and Weapon.cpp:804-817,998-1063.

use super::*;
use crate::game_logic::combat::tests::{combat_test_guard, lifecycle_test_pending_projectile};
use crate::game_logic::combat::*;
use crate::game_logic::{AIState, KindOf, Team, ThingTemplate};

struct RestoreCombatInputs {
    weapon_store: Option<gamelogic::weapon::WeaponStore>,
}

impl RestoreCombatInputs {
    fn install() -> Self {
        let saved = Self {
            // Finite projectileless fire also appends a canonical delayed
            // entry. Preserve the real store rather than leaking that entry
            // into another test, including when the RED assertion panics.
            weapon_store: gamelogic::weapon::with_weapon_store_mut(std::mem::take).ok(),
        };
        saved
    }
}

impl Drop for RestoreCombatInputs {
    fn drop(&mut self) {
        // Never panic from Drop: an earlier failure may leave WorldServices
        // unbound, and a second panic aborts the whole test process (SIGABRT).
        if let Some(previous) = self.weapon_store.take() {
            let _ = gamelogic::weapon::with_weapon_store_mut(|store| *store = previous);
        } else {
            let _ = gamelogic::weapon::shutdown_weapon_store();
        }
    }
}

fn admit(world: &mut GameLogic, name: &str, team: Team, pos: Vec3, kind: KindOf) -> ObjectId {
    let mut template = ThingTemplate::new(name);
    template.set_health(100.0);
    template.add_kind_of(kind);
    template.add_kind_of(KindOf::Attackable);
    world.definitions.templates.insert(template.name.clone(), template);
    world
        .create_object(name, team, pos)
        .expect("admit into driving game")
}

fn aurora_world(frame: u32) -> (GameLogic, ObjectId, ObjectId) {
    let mut world = GameLogic::new();
    world.timing.frame = frame;
    // Weapon.cpp:804-817 reads the victim's authored JetAIUpdate sneaky data
    // (SneakyOffsetWhenAttacking, AttackersMissPersistTime); author the module.
    world
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "materialization-aurora.ini".into(),
                "Object HqVcv4eShooter
KindOf = INFANTRY SELECTABLE CAN_ATTACK
Body = ActiveBody Body
MaxHealth = 100
InitialHealth = 100
End
End
Object AmericaJetAurora
KindOf = AIRCRAFT SELECTABLE CAN_ATTACK
Body = ActiveBody Body
MaxHealth = 100
InitialHealth = 100
End
Behavior = JetAIUpdate JetAI
    SneakyOffsetWhenAttacking = -20.0
    AttackersMissPersistTime = 2000
End
Locomotor = SET_NORMAL RaptorJetLocomotor
End
"
                .into(),
            )])
            .unwrap(),
        )
        .unwrap();
    assert!(world.ensure_host_spawn_template("HqVcv4eShooter"));
    assert!(world.ensure_host_spawn_template("AmericaJetAurora"));
    let source = world
        .create_object("HqVcv4eShooter", Team::China, Vec3::ZERO)
        .expect("admit into driving game");
    let target = world
        .create_object("AmericaJetAurora", Team::USA, Vec3::new(120.0, 50.0, 0.0))
        .expect("admit into driving game");
    let aurora = world.objects.get_mut(&target).unwrap();
    aurora.set_ai_state(
        AIState::Idle,
        frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    aurora.status.airborne_target = true;
    aurora.status.attacking = true;
    // Drive the named retail Aurora residual, not a manually assigned expiry.
    aurora.tick_jet_ai_update(frame);
    aurora.status.attacking = false;
    (world, source, target)
}

fn queue_shot(
    world: &mut GameLogic,
    source: ObjectId,
    target: ObjectId,
    projectile: &str,
    speed: f32,
) {
    let mut pending = lifecycle_test_pending_projectile(
        projectile,
        Some(target),
        world.objects[&target].get_position(),
    );
    pending.shooter_id = source;
    pending.shooter_pos = world.objects[&source].get_position();
    pending.source_context = None;
    pending.speed = speed;
    pending.speed_unit = ProjectileSpeedUnit::DistancePerLogicFrame;
    pending.splash_radius = 0.0;
    pending.damage = 40.0;
    pending.damage_type = DamageType::Bullet;
    pending.detonation_fx_name.clear();
    queue_projectile(&mut world.weapons.combat_system, pending);
}

/// Exercise the actual materialization boundary without publishing the clock.
fn materialize(world: &mut GameLogic, frame: u32) {
    drain_pending_projectiles(
        &mut world.weapons.combat_system,
        world.objects.read(),
        frame,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
}

#[test]
fn active_aurora_materializes_using_driving_frame_not_other_world_clock() {
    let _serial = combat_test_guard();
    let _restore = RestoreCombatInputs::install();
    let (mut first, source, target) = aurora_world(100);
    let (second, other_source, other_target) = aurora_world(300);
    assert_eq!(source, other_source);
    assert_eq!(target, other_target);
    let aurora = &first.objects[&target];
    let offset = aurora
        .get_sneaky_targeting_offset(first.timing.frame)
        .expect("active Aurora");
    assert!((offset.length() - 20.0).abs() < 0.001);
    let expected = aurora.get_position() + offset;

    queue_shot(&mut first, source, target, "PatriotMissile", 10.0);
    let frame = first.timing.frame;
    materialize(&mut first, frame);
    let shots = first.weapons.combat_system.projectiles_snapshot();
    assert_eq!(shots.len(), 1);
    assert_eq!(
        shots[0].target_position, expected,
        "aim uses this game's active offset"
    );
    assert_eq!(
        shots[0].target_id, None,
        "C++ converts sneaky victim into coordinate target"
    );
    assert_eq!(second.weapons.combat_system.projectile_count(), 0);
}

#[test]
fn expired_aurora_materializes_using_driving_frame_not_other_world_clock() {
    let _serial = combat_test_guard();
    let _restore = RestoreCombatInputs::install();
    let (mut first, source, target) = aurora_world(100);
    let (second, other_source, other_target) = aurora_world(100);
    assert_eq!(source, other_source);
    assert_eq!(target, other_target);
    // Query at the exact expiry before another AI update. C++ uses strict <,
    // so the old expiry value must not revive immunity under a foreign clock.
    first.timing.frame = 160;
    assert!(
        first.objects[&target]
            .get_sneaky_targeting_offset(first.timing.frame)
            .is_none()
    );
    assert!(
        first.objects[&target]
            .get_sneaky_targeting_offset(second.timing.frame)
            .is_some()
    );
    let raw_expected = first.objects[&target].get_position();
    // AIStates.cpp:2022-2030 installs a height-lifted MoveTo machine goal,
    // while Weapon.cpp:952 consumes the raw projectileDestination. Distinguish
    // the two instead of treating the machine goal as the original victim aim.
    let machine_goal = generals_sim::combat::missile_goal::missile_goal_object_on_enter(
        raw_expected,
        first.objects[&target]
            .geometry_info()
            .max_height_above_position(),
    );

    queue_shot(&mut first, source, target, "PatriotMissile", 10.0);
    let frame = first.timing.frame;
    materialize(&mut first, frame);
    let shots = first.weapons.combat_system.projectiles_snapshot();
    assert_eq!(shots.len(), 1);
    assert_eq!(
        shots[0].flight_runtime.original_target_pos, raw_expected,
        "expired offset leaves the original projectile destination unchanged"
    );
    assert_eq!(
        shots[0].target_position, machine_goal,
        "projectile machine goal follows the C++ MoveTo height lift"
    );
    assert_eq!(shots[0].target_id, Some(target));
    assert_eq!(second.weapons.combat_system.projectile_count(), 0);
}

fn projectileless_world(frame: u32) -> (GameLogic, ObjectId, ObjectId) {
    let mut world = GameLogic::new();
    world.timing.frame = frame;
    let source = admit(
        &mut world,
        "HqVcv4eShooter",
        Team::China,
        Vec3::ZERO,
        KindOf::Infantry,
    );
    let target = admit(
        &mut world,
        "HqVcv4eVictim",
        Team::GLA,
        Vec3::new(30.0, 0.0, 0.0),
        KindOf::Infantry,
    );
    (world, source, target)
}

fn apply(world: &mut GameLogic, frame: u32) {
    apply_ready_projectileless_delayed_damage(
        &mut world.weapons.combat_system,
        &mut world.objects,
        frame,
        Some(&world.roster.players),
        &mut world.feedback.health_events,
        &mut world.events.ownership_events,
    );
}

#[test]
fn delayed_projectileless_due_frame_belongs_to_materializing_world() {
    let _serial = combat_test_guard();
    let _restore = RestoreCombatInputs::install();
    let (mut first, source, target) = projectileless_world(100);
    let (second, other_source, other_target) = projectileless_world(300);
    assert_eq!(source, other_source);
    assert_eq!(target, other_target);
    let hp = first.objects[&target].active_body_ledger.health.current;
    let other_hp = second.objects[&other_target].active_body_ledger.health.current;

    queue_shot(&mut first, source, target, "", 10.0);
    let frame = first.timing.frame;
    materialize(&mut first, frame);
    assert_eq!(first.weapons.combat_system.projectile_count(), 0);
    assert_eq!(
        live_projectileless_delayed_count_for_test(&first.weapons.combat_system),
        1
    );
    apply(&mut first, 103);
    assert_eq!(
        first.objects[&target].active_body_ledger.health.current, hp,
        "REAL_TO_INT_CEIL keeps exact three-frame travel pending at owner frame 103"
    );
    apply(&mut first, 104);
    assert!(
        first.objects[&target].active_body_ledger.health.current < hp,
        "damage is due at receiving frame 100 plus the four-frame converted delay"
    );
    assert_eq!(
        live_projectileless_delayed_count_for_test(&first.weapons.combat_system),
        0
    );
    assert_eq!(second.objects[&other_target].active_body_ledger.health.current, other_hp);
}

#[test]
fn immediate_projectileless_damage_belongs_to_materializing_world_frame() {
    let _serial = combat_test_guard();
    let _restore = RestoreCombatInputs::install();
    let (mut first, source, target) = projectileless_world(100);
    let (second, other_source, other_target) = projectileless_world(300);
    assert_eq!(source, other_source);
    assert_eq!(target, other_target);
    let hp = first.objects[&target].active_body_ledger.health.current;
    let other_hp = second.objects[&other_target].active_body_ledger.health.current;

    // Thirty units / one hundred units per frame is sub-frame travel.
    queue_shot(&mut first, source, target, "", 100.0);
    let frame = first.timing.frame;
    materialize(&mut first, frame);
    assert_eq!(first.weapons.combat_system.projectile_count(), 0);
    assert_eq!(
        live_projectileless_delayed_count_for_test(&first.weapons.combat_system),
        1
    );
    apply(&mut first, frame);
    assert!(
        first.objects[&target].active_body_ledger.health.current < hp,
        "sub-frame shot applies this logic frame"
    );
    assert_eq!(
        live_projectileless_delayed_count_for_test(&first.weapons.combat_system),
        0
    );
    assert_eq!(second.objects[&other_target].active_body_ledger.health.current, other_hp);
}

#[path = "delayed_queue_owner_tests.rs"]
mod delayed_queue_owner_tests;
