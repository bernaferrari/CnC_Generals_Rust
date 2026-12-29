use super::*;

#[test]
fn combat_kill_retains_death_particle_registry_without_inventing_weapon_fx() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    // CPP Weapon.cpp904 selects ProjectileDetonationFX only for an actual
    // projectile-detonation call. Ordinary fire with null FireFX stays silent.
    const IMPACT_WEAPON: &str = "CombatRegistryFixtureArtilleryDamage";
    let mut definitions = HashMap::new();
    assert_eq!(
        crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
            &mut definitions,
            r#"
Weapon CombatRegistryFixtureArtilleryDamage
  PrimaryDamage = 105.0
  PrimaryDamageRadius = 50.0
  AttackRange = 100.0
  DamageType = EXPLOSION
  DeathType = EXPLODED
  WeaponSpeed = 99999.0
  ProjectileObject = NONE
  FireFX = None
  ProjectileDetonationFX = FX_ArtilleryBarrage
  RadiusDamageAffects = ENEMIES NEUTRALS ALLIES
  DelayBetweenShots = 0
  ClipSize = 1
  ClipReloadTime = 0
  AutoReloadsClip = No
End
"#,
            crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal
        ),
        1
    );
    let rule = definitions
        .get(&IMPACT_WEAPON.to_ascii_lowercase())
        .unwrap();
    assert!(rule.fire_fx.iter().all(Option::is_none));
    assert_eq!(
        rule.projectile_detonate_fx[0].as_ref().unwrap().name(),
        "FX_ArtilleryBarrage"
    );
    game_logic
        .definitions.templates
        .get_mut("TestTank")
        .unwrap()
        .set_primary_weapon_name(IMPACT_WEAPON);
    game_logic
        .admit_weapon_content_snapshot(
            definitions
                .into_values()
                .map(|rule| (rule.name.clone(), rule))
                .collect(),
            &[],
        )
        .unwrap();

    let attacker_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("attacker");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("target");

    {
        let attacker = game_logic
            .host_object_mut(attacker_id)
            .expect("attacker exists");
        arm_attacker_then_attack(attacker, target_id, 9999.0);
    }
    {
        let target = game_logic
            .host_object_mut(target_id)
            .expect("target exists");
        target.active_body_ledger.health.current = 10.0;
        target.active_body_ledger.health.maximum = 10.0;
        target.template_mut().body.armor = 0.0;
    }

    game_logic.timing.frame = 60;
    let _ = game_logic.update_combat(&[attacker_id, target_id], LOGIC_FRAME_TIMESTEP);

    assert!(
        game_logic
            .combat_particles()
            .systems_of_kind(CombatParticleKind::WeaponMuzzleFlash)
            .is_empty(),
        "known null FireFX cannot invent a generic muzzle"
    );
    assert!(
        game_logic
            .combat_particles()
            .systems_of_kind(CombatParticleKind::WeaponImpact)
            .is_empty(),
        "ordinary instant fire does not play projectile-detonation FX"
    );

    // Process destroy list (same end-of-step path as step_simulation).
    game_logic.process_destroy_list();

    assert!(
        game_logic.host_object(target_id).is_none(),
        "target must be removed after kill"
    );
    assert!(
        !game_logic
            .combat_particles()
            .systems_of_kind(CombatParticleKind::DeathExplosion)
            .is_empty(),
        "kill must register DeathExplosion particle system entry"
    );
    assert!(
        !game_logic
            .combat_particles()
            .systems_of_kind(CombatParticleKind::DeathSmoke)
            .is_empty(),
        "kill must register DeathSmoke particle system entry"
    );
    assert!(
        game_logic.combat_particles().active_count() >= 2,
        "real death systems must remain registered (not log-only); count={}",
        game_logic.combat_particles().active_count()
    );

    // Every entry has a non-empty template name and stable id.
    for entry in game_logic.combat_particles().active_systems() {
        assert!(!entry.template_name.is_empty(), "template name required");
        assert!(entry.id > 0, "stable host system id required");
        assert!(entry.active);
    }

    let presentation =
        crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut game_logic, 0).unwrap();
    for entry in game_logic.combat_particles().active_systems() {
        let snapshot = presentation
            .effects.particle_systems
            .iter()
            .find(|system| system.id == entry.id)
            .expect("owned presentation retains each stable particle identity");
        assert_eq!(snapshot.template_name, entry.template_name);
        assert_eq!(snapshot.position, entry.position);
        assert_eq!(snapshot.kind, entry.kind);
        assert_eq!(snapshot.target_object, entry.target_object);
    }
}

#[test]
fn cash_bounty_increases_cash_on_enemy_kill() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);

    // GLA SCIENCE_CashBounty3 residual = 20% of build cost.
    // C++ skirmish lobby seeds opposing team relations; getRelationship
    // defaults NEUTRAL (Player.cpp:541-572) — pin the Enemies pairing.
    game_logic.get_player_mut(0).unwrap().alliance_team = 7;
    game_logic.get_player_mut(2).unwrap().alliance_team = 9;
    assert!(
        game_logic.force_set_player_cash_bounty(0, 0.20),
        "must configure killer cash bounty"
    );
    assert!(
        (game_logic
            .get_player(0)
            .expect("usa player")
            .cash_bounty_percent
            - 0.20)
            .abs()
            < 1e-6
    );

    let cash_before = game_logic
        .get_player(0)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);

    let attacker_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("attacker");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("target");

    // Player.cpp applies REAL_TO_INT_CEIL to 600 * 0.20 = 120.
    let expected_bounty = 121;

    {
        let attacker = game_logic
            .host_object_mut(attacker_id)
            .expect("attacker exists");
        arm_attacker_then_attack(attacker, target_id, 9999.0);
    }
    {
        let target = game_logic
            .host_object_mut(target_id)
            .expect("target exists");
        target.active_body_ledger.health.current = 10.0;
        target.active_body_ledger.health.maximum = 10.0;
        target.template_mut().body.armor = 0.0;
    }

    game_logic.timing.frame = 60;
    let _ = game_logic.update_combat(&[attacker_id, target_id], LOGIC_FRAME_TIMESTEP);
    game_logic.process_destroy_list();

    assert!(
        game_logic.host_object(target_id).is_none(),
        "target must be removed after kill"
    );

    let cash_after = game_logic
        .get_player(0)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert!(
        cash_after > cash_before,
        "killer cash must increase on bounty kill (before={cash_before}, after={cash_after})"
    );
    assert_eq!(
        cash_after,
        cash_before.saturating_add(expected_bounty),
        "bounty must be ceil(build_cost * percent)"
    );
    let bounty_registry = game_logic.cash_bounty_registry();
    assert!(
        (bounty_registry.max_bounty_percent - 0.20).abs() < 1e-6,
        "registry must record configured cash bounty percent"
    );
    assert_eq!(
        bounty_registry.bounty_kills, 1,
        "registry must count the bounty kill"
    );
    assert_eq!(
        game_logic.cash_bounty_earned_total(),
        expected_bounty,
        "registry must track earned bounty total"
    );
    // last_damage_source residual: killer ObjectId from combat fire path.
    assert_eq!(
        bounty_registry.last_damage_source_kills, 1,
        "bounty floating text must prefer last_damage_source killer residual"
    );
    let ft = bounty_registry
        .floating_texts
        .last()
        .expect("bounty floating text");
    assert_eq!(
        ft.killer_id, attacker_id,
        "killer id must be attacker residual"
    );
    assert_eq!(ft.amount, expected_bounty);
    assert_eq!(ft.color_rgba, (255, 255, 0, 255));
    assert_eq!(
        game_logic
            .get_player(0)
            .map(|p| p.statistics.money_earned())
            .unwrap_or(0),
        expected_bounty,
        "C++ ScoreKeeper::addMoneyEarned must count bounty dollars"
    );
}

#[test]
fn cash_bounty_zero_percent_does_not_award() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);

    let cash_before = game_logic
        .get_player(0)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);

    let attacker_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("attacker");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("target");

    {
        let (attacker, attack_events) = game_logic
            .host_object_and_attack_events_mut(attacker_id)
            .expect("attacker exists");
        attacker.attack_target(
            target_id,
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        crate::fixture_content::arm_with_stats(
            attacker,
            crate::game_logic::Weapon {
                damage: 9999.0,
                range: 200.0,
                reload_time: 0.0,
                ..Default::default()
            },
        );
    }
    {
        let target = game_logic
            .host_object_mut(target_id)
            .expect("target exists");
        target.active_body_ledger.health.current = 10.0;
        target.active_body_ledger.health.maximum = 10.0;
        target.template_mut().body.armor = 0.0;
    }

    game_logic.timing.frame = 60;
    let _ = game_logic.update_combat(&[attacker_id, target_id], LOGIC_FRAME_TIMESTEP);
    game_logic.process_destroy_list();

    let cash_after = game_logic
        .get_player(0)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        cash_after, cash_before,
        "no bounty when cash_bounty_percent is 0"
    );
    let bounty_registry = game_logic.cash_bounty_registry();
    assert_eq!(
        bounty_registry.bounty_kills, 0,
        "no bounty kill counter when bounty disabled"
    );
    assert_eq!(
        bounty_registry.bounty_earned_total, 0,
        "no bounty cash total when bounty disabled"
    );
}

#[test]
fn cash_bounty_science_unlock_sets_percent() {
    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::GLA);

    let player = game_logic.get_player_mut(2).expect("gla player");
    assert!((player.cash_bounty_percent - 0.0).abs() < 1e-6);
    assert!(player.unlock_science("SCIENCE_CashBounty1"));
    assert!((player.cash_bounty_percent - 0.0).abs() < 1e-6);
    assert!(player.unlock_science("SCIENCE_CashBounty2"));
    assert!((player.cash_bounty_percent - 0.0).abs() < 1e-6);
    assert!(player.unlock_science("SCIENCE_CashBounty3"));
    assert!((player.cash_bounty_percent - 0.0).abs() < 1e-6);
    // Already unlocked — no change / false.
    assert!(!player.unlock_science("SCIENCE_CashBounty3"));
    assert!((player.cash_bounty_percent - 0.0).abs() < 1e-6);
}

#[test]
fn cash_bounty_science_unlock_requires_palace_module() {
    use crate::game_logic::{SpecialPowerModuleKind, SpecialPowerModuleMetadata, ThingTemplate};
    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    let player = game_logic.get_player_mut(2).expect("gla player");
    assert!(player.unlock_science("SCIENCE_CashBounty1"));
    assert!((player.cash_bounty_percent - 0.0).abs() < 1e-6);

    let mut palace = ThingTemplate::new("GLAPalace");
    palace
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .set_health(3000.0);
    palace
        .powers.special_power_modules
        .push(SpecialPowerModuleMetadata {
            source_index: 0,
            module_tag: Some("ModuleTag_15".into()),
            module_kind: SpecialPowerModuleKind::CashBountyPower,
            special_power_template: "SpecialAbilityCashBounty1".into(),
            special_power_template_id: 1,
            command_power: None,
            reload_time_frames: 0,
            required_science: Some("SCIENCE_CashBounty1".into()),
            public_timer: false,
            shared_n_sync: false,
            shortcut_power: false,
            update_module_starts_attack: false,
            starts_paused: false,
            scripted_special_power_only: false,
            // Authored Bounty, deliberately not a retail tier percent.
            cash_bounty: Some(0.07),
            reference_object: None,
});
    game_logic.definitions.templates.insert("GLAPalace".into(), palace);
    let _ = game_logic
        .create_object_for_player("GLAPalace", 2, Vec3::new(0.0, 0.0, 0.0))
        .expect("palace");
    assert!(
        (game_logic.get_player(2).unwrap().cash_bounty_percent - 0.07).abs() < 1e-6,
        "onObjectCreated must apply bounty when palace exists and science is owned"
    );
}

/// C++ Player::addScience (Player.cpp:2513-2540) wakes only modules whose
/// RequiredScience is the added science; CashBountyPower::onObjectCreated
/// (CashBountyPower.cpp:111-120) applies only already-owned sciences.
#[test]
fn cash_bounty_add_science_applies_only_matching_required_science_module() {
    use crate::game_logic::{SpecialPowerModuleKind, SpecialPowerModuleMetadata, ThingTemplate};
    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    let module = |index: u32, science: &str, bounty: f32| SpecialPowerModuleMetadata {
        source_index: index,
        module_tag: None,
        module_kind: SpecialPowerModuleKind::CashBountyPower,
        special_power_template: format!("AuthoredBounty{index}"),
        special_power_template_id: index + 1,
        command_power: None,
        reload_time_frames: 0,
        required_science: Some(science.into()),
        public_timer: false,
        shared_n_sync: false,
        shortcut_power: false,
        update_module_starts_attack: false,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: Some(bounty),
        reference_object: None,
};
    let mut palace = ThingTemplate::new("ArbitraryBountyHall");
    palace
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .set_health(3000.0);
    palace.powers.special_power_modules = vec![
        module(0, "SCIENCE_BountyLow", 0.03),
        module(1, "SCIENCE_BountyHigh", 0.30),
    ];
    game_logic
        .definitions.templates
        .insert("ArbitraryBountyHall".into(), palace);
    game_logic
        .create_object_for_player("ArbitraryBountyHall", 2, Vec3::ZERO)
        .expect("hall");
    let bounty = |logic: &GameLogic| logic.get_player(2).unwrap().cash_bounty_percent;
    assert_eq!(bounty(&game_logic), 0.0, "no owned science at creation");
    game_logic
        .get_player_mut(2)
        .unwrap()
        .unlock_science("SCIENCE_BountyLow");
    game_logic.on_special_power_science_creation(2, "SCIENCE_BountyLow");
    assert!((bounty(&game_logic) - 0.03).abs() < 1e-6, "only the low module");
    game_logic
        .get_player_mut(2)
        .unwrap()
        .unlock_science("SCIENCE_BountyHigh");
    game_logic.on_special_power_science_creation(2, "SCIENCE_BountyHigh");
    assert!((bounty(&game_logic) - 0.30).abs() < 1e-6);
    game_logic.on_special_power_science_creation(2, "SCIENCE_BountyLow");
    assert!(
        (bounty(&game_logic) - 0.30).abs() < 1e-6,
        "setCashBounty only raises"
    );
}
