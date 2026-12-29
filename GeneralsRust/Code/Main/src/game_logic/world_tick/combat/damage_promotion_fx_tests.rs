//! CPP ActiveBody.cpp646-653 credits the actual killer BEFORE damage FX.
//! DamageFX.cpp61,83 selects the then-current SOURCE veterancy, not the XP sink.
//! Actual parsed Main rules/admission and normal combat; no fabricated XP/context.
use super::*;
use crate::game_logic::host_transition_damage_fx::take_dispatched_armor_damage_fx;

const ROWS: &str = "DamagePromotionOrderRows";
const REGULAR_FX: &str = "FX_DamagePromotionOrderRegular";
const VETERAN_FX: &str = "FX_DamagePromotionOrderVeteran";
const RULE: &str = "DamagePromotionOrderWeapon";

#[cfg(not(target_arch = "wasm32"))]
fn isolated(test: &str, run: impl FnOnce()) {
    use std::io::Read;
    use std::process::Stdio;
    const CHILD: &str = "GENERALS_DAMAGE_PROMOTION_FX_CHILD";
    let module = module_path!().split_once("::").expect("crate prefix").1;
    let exact = format!("{module}::{test}");
    if std::env::var(CHILD).ok().as_deref() == Some(exact.as_str()) {
        run();
        return;
    }
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &exact, "--nocapture", "--test-threads=1"])
        .env(CHILD, &exact)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn actual promotion-order witness");
    let pipes: [Box<dyn Read + Send>; 2] = [
        Box::new(child.stdout.take().unwrap()),
        Box::new(child.stderr.take().unwrap()),
    ];
    let readers = pipes.map(|mut pipe| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            pipe.read_to_end(&mut bytes).expect("drain witness output");
            bytes
        })
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if std::time::Instant::now() >= deadline {
            timed_out = true;
            child.kill().expect("kill stalled witness");
            break child.wait().expect("reap witness");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let output =
        readers.map(|reader| String::from_utf8_lossy(&reader.join().unwrap()).into_owned());
    assert!(
        !timed_out,
        "promotion-order witness exceeded deadline: {exact}: {output:?}"
    );
    assert!(
        status.success(),
        "promotion-order witness failed: {exact}: {output:?}"
    );
    assert!(
        output[0].contains("running 1 test") && output[0].contains("1 passed; 0 failed"),
        "exact witness must execute one test: {output:?}"
    );
}

#[cfg(target_arch = "wasm32")]
fn isolated(_: &str, run: impl FnOnce()) {
    run();
}

// Child isolation contains the process-level dispatched-FX output queue.
// DamageFX, Weapon and Object definitions belong to the receiving world.
const DAMAGE_FX_SOURCE: &str = r#"
DamageFX DamagePromotionOrderRows
  VeterancyMajorFX = REGULAR MELEE FX_DamagePromotionOrderRegular
  VeterancyMajorFX = VETERAN MELEE FX_DamagePromotionOrderVeteran
  VeterancyAmountForMajorFX = REGULAR MELEE 0
  VeterancyAmountForMajorFX = VETERAN MELEE 0
  VeterancyThrottleTime = REGULAR MELEE 100
  VeterancyThrottleTime = VETERAN MELEE 500
End
"#;

fn eligible_world(objects: &[(&str, u32, u32, bool)]) -> GameLogic {
    let mut world = GameLogic::new();
    // Actual DamageFX.ini admission, including milliseconds->logic frames.
    assert_eq!(
        world
            .admit_damage_fx_source(DAMAGE_FX_SOURCE)
            .expect("receiving DamageFX rows"),
        1
    );
    let source = objects
        .iter()
        .map(|&(name, health, xp, armed)| authored_source(name, health, xp, armed))
        .collect::<Vec<_>>()
        .join("\n");
    world
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "damage_promotion_order.ini".to_owned(),
                source,
            )])
            .expect("paired receiving Body and WeaponSet definitions"),
        )
        .expect("receiving promotion-order object content");
    let mut rows = HashMap::new();
    assert_eq!(
        crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
            &mut rows,
            r#"
Weapon DamagePromotionOrderWeapon
  PrimaryDamage = 100
  PrimaryDamageRadius = 0
  AttackRange = 200
  DamageType = MELEE
  ProjectileObject = NONE
  WeaponSpeed = 30000000
  DelayBetweenShots = 1000
  ClipSize = 8
  ClipReloadTime = 1000
  PreAttackDelay = 0
  AntiGround = Yes
End

Weapon DamagePromotionOrderBlast
  PrimaryDamage = 100
  PrimaryDamageRadius = 5
  AttackRange = 200
  DamageType = MELEE
  ProjectileObject = NONE
  WeaponSpeed = 30000000
  DelayBetweenShots = 1000
  ClipSize = 8
  ClipReloadTime = 1000
  PreAttackDelay = 0
  AntiGround = Yes
End
"#,
            crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
        ),
        2
    );
    let rule = &rows[&RULE.to_ascii_lowercase()];
    assert_eq!(rule.primary_damage, 100.0);
    assert_eq!(rule.weapon_speed.to_bits(), 0x4974_2401);
    assert_eq!(rule.clip_size, 8);
    assert_eq!(rule.min_delay_between_shots, 30);
    world
        .admit_weapon_content_snapshot(rows.into_iter().collect(), &[])
        .expect("receiving weapon definitions");
    let mut source_player = Player::new(0, Team::USA, "PromotionUSA", true);
    source_player.alliance_team = 0;
    source_player.is_alive = true;
    let mut victim_player = Player::new(1, Team::China, "PromotionChina", false);
    victim_player.alliance_team = 1;
    victim_player.is_alive = true;
    world.add_player(source_player);
    world.add_player(victim_player);
    assert!(world.player_is_playable_side(0) && world.player_is_playable_side(1));
    assert_eq!(
        world.player_relationship(0, 1),
        game_engine::common::game_common::Relationship::Enemies
    );
    world
}

fn authored_source(name: &str, health: u32, xp: u32, armed: bool) -> String {
    // A position shot only damages through the radius iterator: with no
    // radius, curVictim is the (absent) primary victim (Weapon.cpp:1281-1294).
    let weapon = match (armed, name.starts_with("Ground")) {
        (false, _) => "",
        (true, false) => {
            "WeaponSet\n  Conditions = None\n  Weapon = PRIMARY DamagePromotionOrderWeapon\nEnd"
        }
        (true, true) => {
            "WeaponSet\n  Conditions = None\n  Weapon = PRIMARY DamagePromotionOrderBlast\nEnd"
        }
    };
    format!(
        r#"
Object {name}
  KindOf = INFANTRY SELECTABLE
  IsTrainable = Yes
  ExperienceRequired = 0 10 100 1000
  ExperienceValue = {xp} {xp} {xp} {xp}
  Body = ActiveBody ModuleTag_Body
    MaxHealth = {health}
    InitialHealth = {health}
  End
  ArmorSet
    Conditions = None
    DamageFX = DamagePromotionOrderRows
  End
  {weapon}
End
"#
    )
}

fn authored(
    world: &mut GameLogic,
    name: &str,
    health: u32,
    xp: u32,
    armed: bool,
    team: Team,
    position: Vec3,
) -> ObjectId {
    let template = world
        .definitions.templates
        .get(name)
        .expect("paired receiving template");
    assert_eq!(template.body.max_health, health as f32);
    assert_eq!(template.veterancy.veterancy_xp_thresholds, [10.0, 100.0, 1000.0]);
    assert!(template.veterancy.is_trainable);
    assert_eq!(template.veterancy.experience_values, [xp as f32; 4]);
    assert_eq!(template.body.armor_sets.len(), 1);
    assert_eq!(template.body.armor_sets[0].damage_fx.as_deref(), Some(ROWS));
    let player_id = if team == Team::USA { 0 } else { 1 };
    let id = world
        .create_object_for_player(name, player_id, position)
        .expect("actual authored player admission");
    let owner = &world.objects[&id];
    assert_eq!(owner.owner_player_id, Some(player_id));
    assert_eq!(owner.team, team);
    assert_eq!(owner.veterancy.experience.current, 0.0);
    assert_eq!(owner.veterancy.experience.level, VeterancyLevel::Rookie);
    assert_eq!(owner.active_body_ledger.health.current, health as f32);
    assert!(owner.is_trainable());
    if armed {
        let expected = if name.starts_with("Ground") { "DamagePromotionOrderBlast" } else { RULE };
        let rule = owner
            .selected_native_weapon_rule(0)
            .expect("admitted receiving weapon rule");
        assert_eq!(rule.name, expected);
        assert_eq!(rule.primary_damage, 100.0);
        assert_eq!(rule.projectile_name, "NONE");
        assert_eq!(owner.armament.weapon.as_ref().unwrap().damage, 100.0);
        assert_eq!(owner.armament.weapon.as_ref().unwrap().ammo, Some(8));
        assert_eq!(owner.weapon_name_for_slot(0).as_deref(), Some(expected));
    }
    id
}

fn ordinary_hit(world: &mut GameLogic, source: ObjectId, victim: ObjectId) {
    world.timing.frame = 100;
    assert!(world.objects[&source].is_alive() && world.objects[&victim].is_alive());
    assert_ne!(world.objects[&source].team, world.objects[&victim].team);
    assert_eq!(world.objects[&source].owner_player_id, Some(0));
    assert_eq!(world.objects[&victim].owner_player_id, Some(1));
    assert!(world.score_the_kill_victim_counts(&world.objects[&victim]));
    assert!(!world.objects[&victim].status.under_construction);
    assert!(world.objects[&source].is_within_attack_range_for_slot(0, &world.objects[&victim]));
    world.objects.get_mut(&source).unwrap().set_target(
        Some(victim),
        world.timing.frame,
        &mut world.events.attack_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    assert_eq!(world.objects[&source].targeting.target, Some(victim));
    assert_eq!(world.objects[&source].ai_state(), AIState::Attacking);
    assert!(
        take_dispatched_armor_damage_fx().is_empty(),
        "no setup impact FX"
    );
    let _ = world.update_combat(&[source], 1.0 / 30.0);
    // Actual accepted normal-shot control, not a direct private damage call.
    let shooter = &world.objects[&source];
    assert_eq!(shooter.armament.weapon.as_ref().unwrap().ammo, Some(7));
    assert_eq!(shooter.weapon_discharge_marker().logic_frame, 100);
    assert_eq!(shooter.weapon_discharge_marker().weapon_slot, 0);
    assert!(shooter.weapon_discharge_marker().sequence > 0);
    let cues = world.take_weapon_discharges_for_presentation();
    assert_eq!(cues.len(), 1);
    assert_eq!(cues[0].source, source);
    assert_eq!(cues[0].logic_frame, 100);
    let target = &world.objects[&victim];
    assert_eq!(target.condition.damage.last_damage_source, Some(source));
    assert_eq!(target.active_body_ledger.last_damage_timestamp, Some(100));
    assert_eq!(
        target.active_body_ledger.last_damage_fx_done,
        Some(crate::game_logic::combat::DamageType::Melee)
    );
}

fn check_fx(world: &GameLogic, victim: ObjectId, expected: &str, throttle: u32) {
    assert_eq!(
        take_dispatched_armor_damage_fx(),
        [ROWS.to_string(), expected.to_string()],
        "CPP scoreTheKill precedes source-level DamageFX list selection"
    );
    assert_eq!(
        world.objects[&victim].active_body_ledger.next_damage_fx_time,
        100 + throttle,
        "CPP throttle uses the same then-current source row as its selected list"
    );
}

#[test]
fn normal_eligible_kill_promotion_is_visible_to_damage_fx() {
    isolated(
        "normal_eligible_kill_promotion_is_visible_to_damage_fx",
        || {
            let mut world = eligible_world(&[
                ("PromotionOrderShooter", 100, 0, true),
                ("PromotionOrderVictim", 100, 10, false),
            ]);
            let source = authored(
                &mut world,
                "PromotionOrderShooter",
                100,
                0,
                true,
                Team::USA,
                Vec3::ZERO,
            );
            let victim = authored(
                &mut world,
                "PromotionOrderVictim",
                100,
                10,
                false,
                Team::China,
                Vec3::new(30.0, 0.0, 0.0),
            );
            ordinary_hit(&mut world, source, victim);
            assert_eq!(world.objects[&victim].active_body_ledger.health.current, 0.0);
            assert!(world.objects[&victim].active_body_ledger.kill_experience_awarded);
            assert_eq!(world.objects[&source].veterancy.experience.current, 10.0);
            assert_eq!(
                world.objects[&source].veterancy.experience.level,
                VeterancyLevel::Veteran
            );
            check_fx(&world, victim, VETERAN_FX, 15);
        },
    );
}

#[test]
fn normal_eligible_kill_without_promotion_keeps_regular_damage_fx() {
    isolated(
        "normal_eligible_kill_without_promotion_keeps_regular_damage_fx",
        || {
            let mut world = eligible_world(&[
                ("NoPromotionOrderShooter", 100, 0, true),
                ("NoPromotionOrderVictim", 100, 5, false),
            ]);
            let source = authored(
                &mut world,
                "NoPromotionOrderShooter",
                100,
                0,
                true,
                Team::USA,
                Vec3::ZERO,
            );
            let victim = authored(
                &mut world,
                "NoPromotionOrderVictim",
                100,
                5,
                false,
                Team::China,
                Vec3::new(30.0, 0.0, 0.0),
            );
            ordinary_hit(&mut world, source, victim);
            assert_eq!(world.objects[&victim].active_body_ledger.health.current, 0.0);
            assert_eq!(world.objects[&source].veterancy.experience.current, 5.0);
            assert_eq!(
                world.objects[&source].veterancy.experience.level,
                VeterancyLevel::Rookie
            );
            check_fx(&world, victim, REGULAR_FX, 3);
        },
    );
}

#[test]
fn normal_nonlethal_hit_neither_awards_xp_nor_promotes_damage_fx() {
    isolated(
        "normal_nonlethal_hit_neither_awards_xp_nor_promotes_damage_fx",
        || {
            let mut world = eligible_world(&[
                ("NonlethalOrderShooter", 100, 0, true),
                ("NonlethalOrderVictim", 150, 10, false),
            ]);
            let source = authored(
                &mut world,
                "NonlethalOrderShooter",
                100,
                0,
                true,
                Team::USA,
                Vec3::ZERO,
            );
            let victim = authored(
                &mut world,
                "NonlethalOrderVictim",
                150,
                10,
                false,
                Team::China,
                Vec3::new(30.0, 0.0, 0.0),
            );
            ordinary_hit(&mut world, source, victim);
            assert_eq!(world.objects[&victim].active_body_ledger.health.current, 50.0);
            assert!(!world.objects[&victim].active_body_ledger.kill_experience_awarded);
            assert_eq!(world.objects[&source].veterancy.experience.current, 0.0);
            assert_eq!(
                world.objects[&source].veterancy.experience.level,
                VeterancyLevel::Rookie
            );
            check_fx(&world, victim, REGULAR_FX, 3);
        },
    );
}

#[test]
fn normal_kill_sink_promotion_does_not_change_actual_source_fx_row() {
    isolated(
        "normal_kill_sink_promotion_does_not_change_actual_source_fx_row",
        || {
            let mut world = eligible_world(&[
                ("SinkOrderShooter", 100, 0, true),
                ("SinkOrderVictim", 100, 10, false),
                ("SinkOrderRecipient", 100, 0, false),
            ]);
            let source = authored(
                &mut world,
                "SinkOrderShooter",
                100,
                0,
                true,
                Team::USA,
                Vec3::ZERO,
            );
            let victim = authored(
                &mut world,
                "SinkOrderVictim",
                100,
                10,
                false,
                Team::China,
                Vec3::new(30.0, 0.0, 0.0),
            );
            let sink = authored(
                &mut world,
                "SinkOrderRecipient",
                100,
                0,
                false,
                Team::USA,
                Vec3::new(-100.0, 0.0, 0.0),
            );
            world
                .objects
                .get_mut(&source)
                .unwrap()
                .set_experience_sink(Some(sink));
            assert_eq!(world.objects[&source].veterancy.experience_sink, Some(sink));
            ordinary_hit(&mut world, source, victim);
            assert_eq!(world.objects[&victim].active_body_ledger.health.current, 0.0);
            assert_eq!(world.objects[&source].veterancy.experience.current, 0.0);
            assert_eq!(
                world.objects[&source].veterancy.experience.level,
                VeterancyLevel::Rookie
            );
            assert_eq!(world.objects[&sink].veterancy.experience.current, 10.0);
            assert_eq!(
                world.objects[&sink].veterancy.experience.level,
                VeterancyLevel::Veteran
            );
            check_fx(&world, victim, REGULAR_FX, 3);
        },
    );
}

// Same original ActiveBody scoreTheKill -> onDie -> DamageFX ordering applies
// to a no-Object weapon target. The victim stands inside the shooter's blast
// radius (Weapon.cpp:1281-1285 iterateObjectsInRange); this is the real ground
// driver, not a direct hit.
#[test]
fn normal_ground_kill_promotion_is_visible_to_damage_fx() {
    isolated(
        "normal_ground_kill_promotion_is_visible_to_damage_fx",
        || {
            let mut world = eligible_world(&[
                ("GroundPromotionOrderShooter", 100, 0, true),
                ("GroundPromotionOrderVictim", 100, 10, false),
            ]);
            let source = authored(
                &mut world,
                "GroundPromotionOrderShooter",
                100,
                0,
                true,
                Team::USA,
                Vec3::ZERO,
            );
            let victim = authored(
                &mut world,
                "GroundPromotionOrderVictim",
                100,
                10,
                false,
                Team::China,
                Vec3::new(30.0, 0.0, 0.0),
            );
            world.timing.frame = 100;
            let impact = world.objects[&victim].get_position();
            {
                let shooter = world.objects.get_mut(&source).unwrap();
                shooter.set_target_location(
                    Some(impact),
                    world.timing.frame,
                    &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
                );
                shooter.set_force_attack(true);
                assert_eq!(shooter.targeting.target, None);
                assert_eq!(shooter.targeting.target_location, Some(impact));
                assert_eq!(shooter.ai_state(), AIState::Attacking);
                assert!(shooter.targeting.force_attack);
                assert!(shooter.is_within_attack_range_pos_for_slot(0, impact));
            }
            assert!(world.score_the_kill_victim_counts(&world.objects[&victim]));
            assert_eq!(world.objects[&source].owner_player_id, Some(0));
            assert_eq!(world.objects[&victim].owner_player_id, Some(1));
            assert!(
                take_dispatched_armor_damage_fx().is_empty(),
                "no setup impact FX"
            );
            let _ = world.update_combat(&[source], 1.0 / 30.0);
            let shooter = &world.objects[&source];
            assert_eq!(shooter.armament.weapon.as_ref().unwrap().ammo, Some(7));
            assert_eq!(shooter.weapon_discharge_marker().logic_frame, 100);
            assert_eq!(shooter.weapon_discharge_marker().weapon_slot, 0);
            assert!(shooter.weapon_discharge_marker().sequence > 0);
            assert_eq!(shooter.veterancy.experience.current, 10.0);
            assert_eq!(shooter.veterancy.experience.level, VeterancyLevel::Veteran);
            let cues = world.take_weapon_discharges_for_presentation();
            assert_eq!(cues.len(), 1);
            assert_eq!(cues[0].source, source);
            assert_eq!(cues[0].logic_frame, 100);
            let target = &world.objects[&victim];
            assert_eq!(target.active_body_ledger.health.current, 0.0);
            assert!(target.active_body_ledger.kill_experience_awarded);
            assert_eq!(target.condition.damage.last_damage_source, Some(source));
            assert_eq!(target.active_body_ledger.last_damage_timestamp, Some(100));
            assert_eq!(
                target.active_body_ledger.last_damage_fx_done,
                Some(crate::game_logic::combat::DamageType::Melee)
            );
            check_fx(&world, victim, VETERAN_FX, 15);
        },
    );
}

// CPP Object.cpp2914-2916 denies kill XP for ALLIES even when force fire
// physically hits them. A projected-veterancy shortcut must not promote FX.
#[test]
fn normal_forced_allied_kill_does_not_promote_damage_fx() {
    isolated(
        "normal_forced_allied_kill_does_not_promote_damage_fx",
        || {
            let mut world = eligible_world(&[
                ("AlliedPromotionOrderShooter", 100, 0, true),
                ("AlliedPromotionOrderVictim", 100, 10, false),
            ]);
            world.roster.players.get_mut(&1).unwrap().alliance_team = 0;
            assert_eq!(
                world.player_relationship(0, 1),
                game_engine::common::game_common::Relationship::Allies
            );
            let source = authored(
                &mut world,
                "AlliedPromotionOrderShooter",
                100,
                0,
                true,
                Team::USA,
                Vec3::ZERO,
            );
            let victim = authored(
                &mut world,
                "AlliedPromotionOrderVictim",
                100,
                10,
                false,
                Team::China,
                Vec3::new(30.0, 0.0, 0.0),
            );
            world
                .objects
                .get_mut(&source)
                .unwrap()
                .set_force_attack(true);
            assert!(world.objects[&source].targeting.force_attack);
            ordinary_hit(&mut world, source, victim);
            assert_eq!(world.objects[&victim].active_body_ledger.health.current, 0.0);
            assert!(world.objects[&victim].active_body_ledger.kill_experience_awarded);
            assert_eq!(world.objects[&source].veterancy.experience.current, 0.0);
            assert_eq!(
                world.objects[&source].veterancy.experience.level,
                VeterancyLevel::Rookie
            );
            check_fx(&world, victim, REGULAR_FX, 3);
        },
    );
}

// CPP Weapon.cpp2703 point fire shares privateFireWeapon with object fire;
// 2617-2623 consumes one clip round and advances one barrel per accepted shot.
// An empty impact point cannot gain XP, so this isolates discharge accounting
// from the promotion/typed damage continuation packet.
#[test]
fn normal_ground_without_victim_commits_exactly_one_discharge() {
    isolated(
        "normal_ground_without_victim_commits_exactly_one_discharge",
        || {
            let mut world = eligible_world(&[("EmptyGroundOrderShooter", 100, 0, true)]);
            let source = authored(
                &mut world,
                "EmptyGroundOrderShooter",
                100,
                0,
                true,
                Team::USA,
                Vec3::ZERO,
            );
            world.timing.frame = 100;
            let impact = Vec3::new(30.0, 0.0, 0.0);
            let expected_sequence = world.weapon_discharge_next_sequence_for_snapshot();
            {
                let shooter = world.objects.get_mut(&source).unwrap();
                shooter.set_target_location(
                    Some(impact),
                    world.timing.frame,
                    &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
                );
                shooter.set_force_attack(true);
                assert!(shooter.is_within_attack_range_pos_for_slot(0, impact));
                assert_eq!(shooter.armament.weapon.as_ref().unwrap().ammo, Some(8));
            }
            assert_eq!(
                world.objects.registered_len(),
                1,
                "actual ground impact has no victim"
            );
            assert!(take_dispatched_armor_damage_fx().is_empty());
            let _ = world.update_combat(&[source], 1.0 / 30.0);
            let shooter = &world.objects[&source];
            assert_eq!(
                shooter.armament.weapon.as_ref().unwrap().ammo,
                Some(7),
                "one accepted position-target shot consumes one round"
            );
            assert!(
                (shooter.armament.weapon.as_ref().unwrap().last_fire_time - 100.0 / 30.0).abs() < 1.0e-5
            );
            assert_eq!(
                shooter.weapon_discharge_marker().sequence,
                expected_sequence
            );
            assert_eq!(shooter.weapon_discharge_marker().logic_frame, 100);
            assert_eq!(shooter.weapon_discharge_marker().weapon_slot, 0);
            assert_eq!(shooter.veterancy.experience.current, 0.0);
            assert_eq!(shooter.veterancy.experience.level, VeterancyLevel::Rookie);
            assert_eq!(shooter.active_body_ledger.health.current, 100.0);
            assert_eq!(
                world.weapon_discharge_next_sequence_for_snapshot(),
                expected_sequence + 1
            );
            let cues = world.take_weapon_discharges_for_presentation();
            assert_eq!(
                cues.len(),
                1,
                "no duplicate position-target cue/barrel commit"
            );
            assert_eq!(cues[0].source, source);
            assert_eq!(cues[0].sequence, expected_sequence);
            assert_eq!(cues[0].logic_frame, 100);
            assert!(
                take_dispatched_armor_damage_fx().is_empty(),
                "no invented empty-ground damage FX"
            );
        },
    );
}
