//! Admission-first runtime witness for WeaponTemplate's EXPLOSION default.
//! The target armor coefficients are the current Rust residuals, not retail
//! Armor.ini or full original-game shot parity. Frame CRCs are diagnostic only.

use generals_sim::damage::{DamageType as NativeDamageType, DeathType as NativeDeathType};
use generals_sim::weapon::{WeaponCatalog, WeaponDefinitionLoadType};
use generals_main::command_system::{CommandType, GameCommand, ModifierKeys};
use generals_main::deterministic_trace::FrameTrace;
use generals_main::game_logic::{
    DamageType, GameLogic, KindOf, Player, Team, Weapon,
};
use generals_main::save_load::SnapshotBuilder;
use glam::Vec3;
use std::time::{Duration, UNIX_EPOCH};

// Weapon.cpp initializes WeaponSpeed independently of the damage/death types.
const DEFAULT_SPEED: f32 = 999_999.0;
// Ten units at two units/frame is exactly five frames before REAL_TO_INT_CEIL.
// BaseType.h adds the largest f32 below one before truncation.
const FINITE_ARRIVAL_DELAY: u32 = 6;
// x87 FISTP's integer-indefinite result for a positive distance divided by zero.
const ZERO_SPEED_DELAY: u32 = 0x8000_0000;

#[derive(Clone, Copy)]
enum Binding {
    Unnamed,
    Named(Option<(&'static str, NativeDamageType)>),
    Missing,
}

#[derive(Debug)]
struct Observation {
    frame: u32,
    shots: u32,
    health: f32,
    damage_type: Option<DamageType>,
}

fn run_case(
    label: &str,
    binding: Binding,
    authored_speed: Option<f32>,
    radius: f32,
    vehicle: bool,
    frames: u32,
    arrival_delay: u32,
    armor_coefficient: f32,
) {
    let speed = authored_speed.unwrap_or(DEFAULT_SPEED);
    let mut world = GameLogic::new();
    // Declare opposing skirmish alliances before admission. Distinct faction
    // enums alone do not make two owner-admitted players enemies.
    let mut source_player = Player::new(0, Team::USA, "USA", true);
    let mut target_player = Player::new(1, Team::GLA, "GLA", false);
    source_player.alliance_team = 0;
    target_player.alliance_team = 1;
    world.add_player(source_player);
    world.add_player(target_player);
    let attacker_name = format!("WeaponDefaultAttacker_{label}");
    let target_name = format!("WeaponDefaultTarget_{label}");
    // Unique fresh names avoid inheriting DamageType through a partial override.
    let rule_name = format!("WeaponDefaultRule_{label}");
    // A saved active AI continuation must come from a real admitted module.
    // The hand-built templates below still provide this fixture's weapon and
    // armor inputs; the receiving catalog supplies their source identities.
    world
        .admit_object_ini_sources([(
            "WeaponDefaultFixture.ini".into(),
            format!(
                "Object {attacker_name}\n Behavior = AIUpdateInterface Brain\n End\nEnd\nObject {target_name}\nEnd\n"
            ),
        )])
        .unwrap();
    // Overlay the fixture combat inputs on the admitted template itself.
    // Replacing the catalog entry with a fresh ThingTemplate would strip its
    // receiving Object identity; creation would then correctly reconstruct the
    // authored INI row and discard these programmatic inputs.
    let attacker = world.templates.get_mut(&attacker_name).unwrap();
    attacker
        .set_health(360.0)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::Vehicle);
    let mut admitted_named_weapon = None;
    let reload_time = match binding {
        Binding::Named(authored_type) => {
            let damage_field = authored_type
                .map(|(token, _)| format!("  DamageType = {token}\n"))
                .unwrap_or_default();
            let speed_field = authored_speed
                .map(|speed| format!("  WeaponSpeed = {}\n", speed * 30.0))
                .unwrap_or_default();
            let source = format!(
                "Weapon {rule_name}\n  PrimaryDamage = 25\n  AttackRange = 100\n  DelayBetweenShots = 100\n{speed_field}  PrimaryDamageRadius = {radius}\n  AntiGround = Yes\n  ProjectileObject = NONE\n{damage_field}End\n"
            );
            let catalog = WeaponCatalog::from_ini_sources([
                (source.as_str(), WeaponDefinitionLoadType::Normal),
            ])
            .unwrap();
            let parsed = catalog.get_by_name(&rule_name).expect("authored weapon parsed");
            assert_eq!(
                parsed.damage_type,
                authored_type
                    .map(|(_, ty)| ty)
                    .unwrap_or(NativeDamageType::Explosion)
            );
            // C++ WeaponTemplate initializes DamageType and DeathType
            // independently; omitting DeathType retains DEATH_NORMAL.
            assert_eq!(parsed.death_type, NativeDeathType::Normal);
            assert_eq!(parsed.min_delay_between_shots, 3);
            assert_eq!(parsed.max_delay_between_shots, 3);
            attacker.set_primary_weapon_name(&rule_name);
            admitted_named_weapon = Some(parsed.clone());
            3.0 / 30.0
        }
        Binding::Unnamed | Binding::Missing => {
            attacker.set_primary_weapon(Weapon {
                damage: 25.0,
                range: 100.0,
                reload_time: 0.0,
                projectile_speed: speed,
                splash_radius: radius,
                ..Weapon::default()
            });
            if matches!(binding, Binding::Missing) {
                attacker.set_primary_weapon_name(&rule_name);
            }
            0.0
        }
    };
    let target = world.templates.get_mut(&target_name).unwrap();
    target
        .set_health(240.0)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_primary_weapon_none();
    if vehicle {
        target.add_kind_of(KindOf::Vehicle);
    }
    if let Some(definition) = admitted_named_weapon {
        // Bind the parsed definition to the receiving world's Object catalog.
        world
            .admit_receiving_weapon_snapshot(vec![(rule_name.clone(), definition)])
            .unwrap();
    }
    let attacker_id = world
        .create_object(&attacker_name, Team::USA, Vec3::ZERO)
        .unwrap();
    // Within the existing close-range LOS bypass; no terrain fixture repairs.
    let target_id = world
        .create_object(&target_name, Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();

    let admitted = world.get_objects().lookup(&attacker_id).unwrap();
    let expected_name = (!matches!(binding, Binding::Unnamed)).then_some(rule_name.as_str());
    assert_eq!(admitted.weapon_name_for_slot(0), expected_name);
    let weapon = admitted.weapon.as_ref().unwrap();
    assert_eq!(weapon.damage, 25.0);
    assert_eq!(weapon.range, 100.0);
    assert_eq!(weapon.reload_time, reload_time);
    assert_eq!(weapon.projectile_speed, speed);
    assert_eq!(weapon.splash_radius, radius);
    assert_eq!(weapon.last_fire_time, 0.0);
    assert_eq!(admitted.fire_intent_count, 0);
    assert_eq!(admitted.weapon_discharge_marker().sequence, 0);
    assert!(
        world
            .get_objects()
            .lookup(&target_id)
            .unwrap()
            .weapon
            .is_none()
    );
    println!(
        "admitted {label}: name={expected_name:?} damage=25 range=100 reload={reload_time} speed={speed} radius={radius} vehicle={vehicle}"
    );

    let command = GameCommand {
        command_type: CommandType::AttackObject { target_id },
        player_id: 0,
        command_id: 1,
        timestamp: UNIX_EPOCH + Duration::from_secs(1),
        selected_units: vec![attacker_id],
        modifier_keys: ModifierKeys::default(),
    };
    println!(
        "eligibility {label}: can_attack={} can_fire={} cannot_attack={} specific={:?} owner={:?}",
        admitted.can_attack(),
        admitted.can_fire(0.033333334),
        world.cannot_possibly_attack_object(attacker_id, target_id, false),
        world.get_able_to_attack_specific_object(
            attacker_id,
            target_id,
            generals_main::game_logic::AbleToAttackType::ContinuedTarget,
            false
        ),
        admitted.owner_player_id
    );
    assert_eq!(
        world.player_relationship(0, 1),
        game_engine::common::game_common::Relationship::Enemies
    );
    assert_eq!(
        world.get_able_to_attack_specific_object(
            attacker_id,
            target_id,
            generals_main::game_logic::AbleToAttackType::NewTarget,
            true
        ),
        generals_main::game_logic::CanAttackResult::Possible
    );
    world.queue_command(command.clone());
    let mut observations = vec![Observation {
        frame: 0,
        shots: 0,
        health: 240.0,
        damage_type: None,
    }];
    let mut discharge_frames = Vec::new();
    let mut pending_pair = None;
    for frame in 1..=frames {
        let processed_frame = world.get_frame();
        world.update();
        let trace = FrameTrace::from_game_logic(
            &world,
            if frame == 1 {
                vec![command.clone()]
            } else {
                Vec::new()
            },
            None,
        );
        let shooter = world.get_objects().lookup(&attacker_id).unwrap();
        let victim = world.get_objects().lookup(&target_id).unwrap();
        let traced = trace
            .objects
            .iter()
            .find(|object| object.id == target_id)
            .unwrap();
        assert_eq!(trace.frame, frame);
        assert_eq!(traced.health, victim.health.current);
        assert_eq!(shooter.weapon_name_for_slot(0), expected_name);
        assert_eq!(victim.get_position(), Vec3::new(10.0, 0.0, 0.0));
        println!(
            "state {label}: frame={frame} ai={:?} target={:?} substate={:?} can_fire={} can_attack={} cannot_attack={} orientation={} rel={:?} aim={:?} turret={}",
            shooter.ai_state(),
            shooter.target,
            shooter.attack_substate(),
            shooter.can_fire(frame as f32 / 30.0),
            shooter.can_attack(),
            world.cannot_possibly_attack_object(attacker_id, target_id, false),
            shooter.get_orientation(),
            shooter.selected_weapon_slot().map(|_slot| shooter.relative_angle_2d_to(victim.get_position())),
            shooter.selected_weapon_slot().map(|slot| shooter.aim_delta_for_slot(slot)),
            shooter.selected_weapon_slot().is_some_and(|slot| shooter.is_weapon_slot_on_turret(slot))
        );
        let previous_shots = observations.last().unwrap().shots;
        let shots = shooter.fire_intent_count;
        let marker = shooter.weapon_discharge_marker();
        assert_eq!(marker.sequence, u64::from(shots));
        assert!(shots == previous_shots || shots == previous_shots + 1);
        if shots > previous_shots {
            assert_eq!(shooter.last_fire_victim_host, target_id.0);
            assert_eq!(shooter.last_fire_slot, 0);
            assert_eq!(shooter.last_fire_damage, 25.0);
            assert_eq!(shooter.last_fire_frame, processed_frame);
            assert_eq!(marker.logic_frame, processed_frame);
            assert_eq!(marker.weapon_slot, 0);
            discharge_frames.push(frame);
        }
        println!(
            "trace {label}: frame={frame} shots={shots} marker={marker:?} last_fire_frame={} last_fire_time={} target_health={} damage_type={:?} crc={:08x}",
            shooter.last_fire_frame,
            shooter.weapon.as_ref().unwrap().last_fire_time,
            traced.health,
            victim.last_damage_info_type,
            trace.crc
        );
        if discharge_frames.len() == 1 && shots > previous_shots && arrival_delay > 0 {
            // Public read-only snapshot exposes the actual queued shot without
            // direct fire, post-admission repair, restoration, or a lethal probe.
            let snapshot = SnapshotBuilder::new()
                .create_world_snapshot(&world)
                .unwrap();
            let pending = serde_json::to_value(&snapshot.pending_combat).unwrap();
            let rows = pending["delayed"].as_array().unwrap();
            assert_eq!(rows.len(), 1);
            let row = &rows[0];
            assert_eq!(row["when"], processed_frame + arrival_delay);
            assert_eq!(row["damage_id"], target_id.0);
            assert_eq!(row["pending"]["shooter_id"], attacker_id.0);
            assert_eq!(row["pending"]["target_id"], target_id.0);
            println!("pending {label}: {row}");
            pending_pair = Some((
                row["pending"]["damage_type"].as_str().unwrap().to_owned(),
                row["pending"]["death_type"].as_str().unwrap().to_owned(),
            ));
        }
        observations.push(Observation {
            frame,
            shots,
            health: traced.health,
            damage_type: victim.last_damage_info_type,
        });
    }
    assert!(
        !discharge_frames.is_empty(),
        "{label}: no accepted discharge"
    );
    if matches!(binding, Binding::Named(_)) {
        // C++ frame-order evidence: processCommandList runs before object
        // updates inside the same logic frame (GameLogic.cpp:3669), the nested
        // attack machine advances one state per frame (StateMachine.cpp:395),
        // AIM succeeds immediately for an already-aligned shooter, and
        // AIAttackFireWeaponState::update fires on its first update when the
        // weapon is READY_TO_FIRE (AIStates.cpp:5194). The first clip is
        // loaded instantly (Weapon.cpp loadAmmoNow). AIM therefore runs in
        // logic frame 0 and the discharge lands in logic frame 1, visible in
        // post-update trace frame 2. The earlier frame-4 pin froze the timing
        // artifact of the replacement-template fixture, which never admitted
        // the parsed AIUpdateInterface binding this corrected fixture uses.
        assert_eq!(
            discharge_frames[0], 2,
            "logic frame 1 is visible in post-update trace frame 2"
        );
        assert!(
            discharge_frames
                .windows(2)
                .all(|pair| pair[1] - pair[0] >= 3)
        );
    } else {
        assert!(
            discharge_frames[0] <= 2,
            "primary two-frame witness must actually fire"
        );
    }
    if let Some((damage_type, death_type)) = pending_pair.as_ref() {
        let expected = match binding {
            Binding::Unnamed => ("Explosive", "Normal"),
            // An unresolved name contributes no template, so the shot keeps
            // the same uniform defaults as the already-green radius guard;
            // the earlier Bullet/Normal pin froze the pre-nested-machine
            // combat-path fallback this architecture no longer uses.
            Binding::Missing => ("Explosive", "Exploded"),
            Binding::Named(None) => ("Explosive", "Normal"),
            Binding::Named(Some(("LASER", _))) => ("Laser", "Normal"),
            Binding::Named(Some(("SMALL_ARMS", _))) => ("Bullet", "Normal"),
            Binding::Named(Some(("GATTLING", _))) => ("Gattling", "Normal"),
            _ => panic!("unexpected fixture"),
        };
        assert_eq!(
            (damage_type.as_str(), death_type.as_str()),
            expected,
            "{label}: actual delayed shot retains its independent damage/death defaults"
        );
    }
    for observation in &observations {
        let arrived = discharge_frames
            .iter()
            .filter(|&&f| f + arrival_delay <= observation.frame)
            .count();
        let expected_type = if arrived == 0 || armor_coefficient == 0.0 {
            None
        } else {
            Some(match binding {
                Binding::Unnamed | Binding::Named(None) => DamageType::Explosive,
                Binding::Missing if radius > 0.0 => DamageType::Explosive,
                Binding::Missing => DamageType::Explosive,
                Binding::Named(Some(("SMALL_ARMS", _))) => DamageType::Bullet,
                Binding::Named(Some(("GATTLING", _))) => DamageType::Gattling,
                Binding::Named(Some(("LASER", _))) => DamageType::Laser,
                _ => panic!("unexpected fixture"),
            })
        };
        assert_eq!(
            observation.damage_type, expected_type,
            "{label}: frame={} accepted damage type",
            observation.frame
        );
        let expected = 240.0 - 25.0 * armor_coefficient * arrived as f32;
        assert_eq!(
            observation.health, expected,
            "{label}: frame={} shots={} arrived={arrived}",
            observation.frame, observation.shots
        );
    }
    if arrival_delay == ZERO_SPEED_DELAY {
        assert!(pending_pair.is_some(), "a zero-speed shot must remain queued");
        assert!(discharge_frames[0] + arrival_delay > frames);
    } else {
        assert!(
            discharge_frames[0] + arrival_delay <= frames,
            "must observe real arrival"
        );
    }
}

#[test]
fn unnamed_constructor_speed_defaults_to_explosion_after_admission() {
    run_case("unnamed_default_speed", Binding::Unnamed, None, 0.0, true, 2, 0, 1.0);
}
#[test]
fn unnamed_instant_speed_defaults_to_explosion() {
    run_case(
        "unnamed_instant",
        Binding::Unnamed,
        Some(DEFAULT_SPEED),
        0.0,
        true,
        2,
        0,
        1.0,
    );
}
#[test]
fn unnamed_finite_speed_defaults_to_explosion_with_real_arrival() {
    run_case(
        "unnamed_finite",
        Binding::Unnamed,
        Some(2.0),
        0.0,
        true,
        8,
        FINITE_ARRIVAL_DELAY,
        1.0,
    );
}
#[test]
fn unnamed_constructor_speed_radius_keeps_explosion_default() {
    run_case(
        "unnamed_default_speed_radius",
        Binding::Unnamed,
        None,
        4.0,
        true,
        2,
        0,
        1.0,
    );
}
#[test]
fn unnamed_finite_speed_radius_keeps_delivery_delay() {
    run_case(
        "unnamed_finite_radius",
        Binding::Unnamed,
        Some(2.0),
        4.0,
        true,
        8,
        FINITE_ARRIVAL_DELAY,
        1.0,
    );
}
#[test]
fn unnamed_constructor_speed_neutral_armor_control() {
    run_case(
        "unnamed_neutral",
        Binding::Unnamed,
        None,
        0.0,
        false,
        2,
        0,
        1.0,
    );
}
#[test]
fn authored_zero_speed_stays_queued_without_immediate_damage() {
    run_case(
        "named_zero_speed",
        Binding::Named(None),
        Some(0.0),
        0.0,
        true,
        3,
        ZERO_SPEED_DELAY,
        1.0,
    );
}

#[test]
fn fresh_named_omitted_damage_type_defaults_to_explosion() {
    run_case(
        "named_default",
        Binding::Named(None),
        None,
        0.0,
        true,
        8,
        0,
        1.0,
    );
}
#[test]
fn fresh_named_laser_remains_laser() {
    run_case(
        "named_laser",
        Binding::Named(Some(("LASER", NativeDamageType::Laser))),
        None,
        0.0,
        false,
        8,
        0,
        1.0,
    );
}
#[test]
fn fresh_named_small_arms_remains_small_arms() {
    run_case(
        "named_small_arms",
        Binding::Named(Some(("SMALL_ARMS", NativeDamageType::SmallArms))),
        None,
        0.0,
        true,
        8,
        0,
        1.0,
    );
}
#[test]
fn fresh_named_gattling_remains_gattling() {
    run_case(
        "named_gattling",
        Binding::Named(Some(("GATTLING", NativeDamageType::Gattling))),
        None,
        0.0,
        true,
        8,
        0,
        1.0,
    );
}
#[test]
fn unresolved_named_weapon_uses_instantiated_immediate_damage() {
    run_case("missing_default_speed", Binding::Missing, None, 0.0, true, 2, 0, 1.0);
}
#[test]
fn unresolved_named_weapon_uses_instantiated_delayed_damage() {
    run_case(
        "missing_finite",
        Binding::Missing,
        Some(2.0),
        0.0,
        true,
        8,
        FINITE_ARRIVAL_DELAY,
        1.0,
    );
}
#[test]
fn named_unresolved_radius_keeps_existing_explosion_policy() {
    run_case(
        "missing_radius",
        Binding::Missing,
        Some(2.0),
        4.0,
        true,
        8,
        FINITE_ARRIVAL_DELAY,
        1.0,
    );
}

#[test]
fn fresh_named_default_keeps_existing_deferred_death_policy() {
    run_case(
        "named_default_finite",
        Binding::Named(None),
        Some(2.0),
        0.0,
        true,
        10,
        FINITE_ARRIVAL_DELAY,
        1.0,
    );
}
#[test]
fn fresh_named_laser_keeps_existing_deferred_death_policy() {
    run_case(
        "named_laser_finite",
        Binding::Named(Some(("LASER", NativeDamageType::Laser))),
        Some(2.0),
        0.0,
        false,
        10,
        FINITE_ARRIVAL_DELAY,
        1.0,
    );
}
