//! Native scoreTheKill must complete once before onDie, including SlowDeath.
use super::*;
use crate::game_logic::object::DamageHitContext;
use crate::game_logic::{KindOf, Player, ThingTemplate};

#[test]
fn authored_removal_keeps_enemy_credit_bounty_and_once_only_stats() {
    for class in ["DestroyDie", "InstantDeathBehavior", "JetSlowDeathBehavior"] {
        let content = crate::assets::ReceivingObjectContent::from_sources([(
            "authored-death-credit.ini".to_owned(),
            format!("Object AuthoredCreditedVictim\nKindOf = VEHICLE SCORE\nBuildCost = 500\nExperienceValue = 25 25 25 25\nSkillPointValue = 25 25 25 25\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = {class} DeathTag\nEnd\nEnd\nObject CreditedSource\nKindOf = VEHICLE SCORE\nIsTrainable = Yes\nBody = ActiveBody SourceBody\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n"),
        )]).expect("paired authored death-credit Body and Die modules");
        let mut world = GameLogic::new();
        world
            .admit_receiving_module_content(content)
            .expect("receiving death-credit owner");
        let victim_template = &world.definitions.templates["AuthoredCreditedVictim"];
        assert_eq!(victim_template.construction.build_cost.supplies, 500);
        assert_eq!(victim_template.veterancy.experience_values, [25.0; 4]);
        assert_eq!(victim_template.veterancy.skill_point_values, [25; 4]);
        let mut source_player = Player::new(0, Team::USA, "Source", true);
        source_player.alliance_team = 1;
        source_player.cash_bounty_percent = 0.2;
        source_player.resources.supplies = 1000;
        world.add_player(source_player);
        let mut victim_player = Player::new(2, Team::GLA, "Victim", false);
        victim_player.alliance_team = 2;
        world.add_player(victim_player);
        let source = world
            .create_object_for_player("CreditedSource", 0, Vec3::ZERO)
            .unwrap();
        let victim = world
            .create_object_for_player("AuthoredCreditedVictim", 2, Vec3::new(10.0, 0.0, 0.0))
            .unwrap();
        assert_eq!(world.get_player(0).unwrap().skill_points, 0);
        world
            .apply_owned_damage(
                victim,
                1000.0,
                Some(source),
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                None,
                &DamageHitContext::default(),
            )
            .unwrap();
        assert!(
            world.objects.contains_key(&victim),
            "{class}: callback queues, not physical removal"
        );
        let receipts: Vec<_> = world
            .objects_to_destroy
            .iter()
            .filter(|event| event.id == victim)
            .collect();
        assert_eq!(receipts.len(), 1, "{class}");
        assert_eq!(
            receipts[0].killer,
            Some(Team::USA),
            "{class}: incoming credit must survive authored deletion"
        );
        assert_eq!(
            world.objects[&source].veterancy.experience.current, 25.0,
            "{class}: XP occurs before removal"
        );
        assert_eq!(
            world.get_player(0).unwrap().skill_points,
            26,
            "{class}: CPP scoreTheKill awards Player skill exactly once before onDie"
        );
        world.destroy_object(victim).unwrap(); // repeated public request must not overwrite credit.
        world.process_destroy_list();
        assert!(
            !world.objects.contains_key(&victim),
            "{class}: physical removal completed"
        );
        let source_player = world.get_player(0).unwrap();
        assert_eq!(source_player.statistics.units_destroyed(), 1, "{class}");
        assert_eq!(source_player.statistics.money_earned(), 101, "{class}");
        assert_eq!(source_player.resources.supplies, 1101, "{class}");
        assert_eq!(source_player.skill_points, 26, "{class}");
        assert_eq!(
            world.get_player(2).unwrap().statistics.units_lost(),
            1,
            "{class}"
        );
        assert_eq!(
            world.objects[&source].veterancy.experience.current, 25.0,
            "{class}: removal cannot award XP again"
        );
        world.process_destroy_list();
        assert_eq!(
            world.get_player(0).unwrap().statistics.units_destroyed(),
            1,
            "{class}: repeated drain is inert"
        );
        assert_eq!(
            world.get_player(0).unwrap().resources.supplies,
            1101,
            "{class}: bounty is once only"
        );
    }
}

#[test]
fn manual_mark_never_infers_score_the_kill_from_old_damage_history() {
    let mut world = GameLogic::new();
    let mut attacker = Player::new(0, Team::USA, "LegacySource", true);
    attacker.alliance_team = 1;
    world.add_player(attacker);
    let mut defender = Player::new(2, Team::GLA, "LegacyVictim", false);
    defender.alliance_team = 2;
    world.add_player(defender);
    let mut template = ThingTemplate::new("LegacyManualCreditUnit");
    template
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Score)
        .set_health(100.0);
    template.veterancy.skill_point_values = [25; 4];
    world.definitions.templates.insert(template.name.clone(), template);
    let source = world
        .create_object_for_player("LegacyManualCreditUnit", 0, Vec3::ZERO)
        .unwrap();
    let victim = world
        .create_object_for_player("LegacyManualCreditUnit", 2, Vec3::X * 10.0)
        .unwrap();
    let object = world.objects.get_mut(&victim).unwrap();
    object.internal_change_health(-100.0);
    object.condition.damage.last_damage_source = Some(source);
    assert!(
        !object.active_body_ledger.kill_experience_awarded,
        "manual path never admitted owned scoreTheKill"
    );
    let _ = world.mark_object_for_destruction(victim, Some(Team::USA));
    assert_eq!(world.get_player(0).unwrap().skill_points, 0);
    world.process_destroy_list();
    assert!(!world.objects.contains_key(&victim));
    assert_eq!(
        world.get_player(0).unwrap().skill_points,
        0,
        "manual onDie/removal without scoreTheKill must not fabricate skill credit"
    );
    world.process_destroy_list();
    assert_eq!(
        world.get_player(0).unwrap().skill_points,
        0,
        "physical removal cannot discover a killer from retained hit history"
    );
}

#[test]
fn slow_death_final_destroy_keeps_admitted_team_after_source_dies() {
    // C++ SlowDeath finishes with destroyObject (no killer arg). Main's
    // DestructionEvent must retain the team stamped at lethal onDie so
    // destroy_list fallback credit survives when the damager is already gone.
    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "slow-death-credit.ini".to_owned(),
        format!(
            "Object SlowDeathCreditedVictim\nKindOf = VEHICLE SCORE\nBuildCost = 500\nExperienceValue = 25 25 25 25\nSkillPointValue = 25 25 25 25\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = SlowDeathBehavior DeathTag\nSinkDelay = 0\nSinkRate = 0\nDestructionDelay = 100\nDestructionDelayVariance = 0\nEnd\nEnd\nObject CreditedSource\nKindOf = VEHICLE SCORE\nIsTrainable = Yes\nBody = ActiveBody SourceBody\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n"
        ),
    )])
    .expect("SlowDeath credit modules");
    let mut world = GameLogic::new();
    world
        .admit_receiving_module_content(content)
        .expect("receiving SlowDeath credit owner");
    let mut source_player = Player::new(0, Team::USA, "Source", true);
    source_player.alliance_team = 1;
    source_player.cash_bounty_percent = 0.2;
    source_player.resources.supplies = 1000;
    world.add_player(source_player);
    let mut victim_player = Player::new(2, Team::GLA, "Victim", false);
    victim_player.alliance_team = 2;
    world.add_player(victim_player);
    let source = world
        .create_object_for_player("CreditedSource", 0, Vec3::ZERO)
        .unwrap();
    let victim = world
        .create_object_for_player("SlowDeathCreditedVictim", 2, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    assert_eq!(world.get_player(0).unwrap().skill_points, 0);
    world.timing.frame = 10;
    world
        .apply_owned_damage(
            victim,
            1000.0,
            Some(source),
            crate::game_logic::combat::DamageType::Unresistable,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            None,
            &DamageHitContext::default(),
        )
        .unwrap();
    assert!(
        world.objects.contains_key(&victim),
        "SlowDeath retains the body"
    );
    assert!(
        world.objects[&victim]
            .life.slow_death
            .as_ref()
            .is_some_and(|s| s.is_active()),
        "SlowDeath must be active"
    );
    assert_eq!(
        world.objects[&victim].life.demise.deferred_destruction_credit,
        Some(Team::USA),
        "lethal onDie stamps deferred DestructionEvent credit"
    );
    assert!(
        world.objects[&victim].active_body_ledger.kill_experience_awarded,
        "scoreTheKill runs before SlowDeath deferral"
    );
    assert_eq!(world.objects[&source].veterancy.experience.current, 25.0);
    // Player.cpp:2439 and :2410 use REAL_TO_INT_CEIL, whose BaseType.h
    // 24-bit fast_float_ceil adds the largest f32 below one before truncation.
    // Thus exact 25 skill points become 26, and a 100-credit bounty becomes 101.
    assert_eq!(world.get_player(0).unwrap().skill_points, 26);
    // Damager dies before the sink finishes — credit must not depend on live lookup.
    world.destroy_object(source).unwrap();
    world.process_destroy_list();
    assert!(!world.objects.contains_key(&source));
    let due = world.objects[&victim]
        .life.slow_death
        .as_ref()
        .unwrap()
        .destroy_at_frame;
    while world.timing.frame < due {
        world.timing.frame += 1;
        let _ = world.update_with_dt(1.0 / 30.0);
    }
    // One more tick to fire the final destroyObject with stamped credit.
    world.timing.frame += 1;
    let _ = world.update_with_dt(1.0 / 30.0);
    world.process_destroy_list();
    assert!(
        !world.objects.contains_key(&victim),
        "SlowDeath final frame must remove the body"
    );
    let source_player = world.get_player(0).unwrap();
    assert_eq!(source_player.statistics.units_destroyed(), 1);
    assert_eq!(source_player.statistics.money_earned(), 101);
    assert_eq!(source_player.resources.supplies, 1101);
    assert_eq!(source_player.skill_points, 26);
    assert_eq!(world.get_player(2).unwrap().statistics.units_lost(), 1);
}

/// C++ Object::onDie routes every SlowDeathBehavior through its
/// DieMux (isDieApplicable) and then picks one by ProbabilityModifier weight.
#[test]
fn multiple_authored_slow_deaths_select_through_die_mux_and_probability() {
    let ini = "Object MultiSlowVictim\nKindOf = VEHICLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\n\
Behavior = SlowDeathBehavior CrushOnly\nDeathTypes = NONE +CRUSHED\nDestructionDelay = 9000\nProbabilityModifier = 1000000\nEnd\n\
Behavior = SlowDeathBehavior RareNormal\nDeathTypes = ALL -CRUSHED\nDestructionDelay = 6000\nProbabilityModifier = 1\nEnd\n\
Behavior = SlowDeathBehavior CommonNormal\nDeathTypes = ALL -CRUSHED\nDestructionDelay = 3000\nProbabilityModifier = 1000000\nEnd\nEnd\n";
    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "multi-slow-death.ini".to_owned(),
        ini.to_owned(),
    )])
    .expect("multi slow-death content");
    let mut world = GameLogic::new();
    world.admit_receiving_module_content(content).unwrap();
    world.add_player(Player::new(2, Team::GLA, "Victim", false));
    let mut picks = [0u32; 3];
    for _ in 0..20 {
        let victim = world
            .create_object_for_player("MultiSlowVictim", 2, Vec3::ZERO)
            .unwrap();
        let frame = world.timing.frame;
        world
            .apply_owned_damage(
                victim,
                1000.0,
                None,
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                None,
                &DamageHitContext::default(),
            )
            .unwrap();
        let sd = world.objects[&victim]
            .life.slow_death
            .as_ref()
            .expect("one authored SlowDeath admitted");
        match sd.destroy_at_frame - sd.begin_frame.max(frame) {
            d if d == 270 => picks[0] += 1,
            d if d == 180 => picks[1] += 1,
            d if d == 90 => picks[2] += 1,
            d => panic!("unexpected destruction delay {d}"),
        }
        world.objects.remove(&victim);
    }
    assert_eq!(picks[0], 0, "DieMux must exclude CRUSHED-only module for NORMAL");
    assert!(picks[2] >= 19, "ProbabilityModifier weight must dominate: {picks:?}");
}

#[test]
fn fallback_slow_death_uses_the_driving_worlds_weighted_roll() {
    use crate::game_logic::host_slow_death::HostSlowDeathIni;
    use game_engine::common::random_value::with_session_random;

    fn fixture(seed: u32, eligible: bool) -> (GameLogic, ObjectId) {
        let mut world = GameLogic::new();
        let mut template = ThingTemplate::new("FallbackSlowDeathVictim");
        template.set_health(100.0).add_kind_of(KindOf::Vehicle);
        let eligible_flags = if eligible { u32::MAX } else { 0 };
        template.destruction.authored_slow_death = Some(vec![
            HostSlowDeathIni {
                destruction_delay_ms: 9000,
                probability_modifier: 100,
                death_types: 0,
                ..Default::default()
            },
            HostSlowDeathIni {
                destruction_delay_ms: 1000,
                probability_modifier: 3,
                death_types: eligible_flags,
                ..Default::default()
            },
            HostSlowDeathIni {
                destruction_delay_ms: 2000,
                probability_modifier: 7,
                death_types: eligible_flags,
                ..Default::default()
            },
        ]);
        world.definitions.templates.insert(template.name.clone(), template);
        let id = world
            .create_object("FallbackSlowDeathVictim", Team::USA, Vec3::ZERO)
            .unwrap();
        world.set_logic_random_seed(seed);
        (world, id)
    }

    let (mut owner, id) = fixture(17, true);
    let (peer, peer_id) = fixture(93, true);
    assert_eq!(id, peer_id);
    let mut expected_rng = owner.timing.logic_random.snapshot();
    let roll = expected_rng.next_int(1, 10);
    let peer_seed = peer.timing.logic_random.seed_words();
    let started = with_session_random(&peer.timing.logic_random, || {
        owner.try_begin_slow_death_instead_of_destroy(id, None, &mut Default::default())
    })
    .unwrap();
    assert!(started);
    assert_eq!(owner.timing.logic_random.seed_words(), expected_rng.seed_words(), "driving RNG");
    assert_eq!(peer.timing.logic_random.seed_words(), peer_seed, "enclosing RNG");
    let clock = owner.objects[&id].life.slow_death.as_ref().unwrap();
    let expected_delay = if roll <= 3 { 30 } else { 60 };
    assert_eq!(clock.destroy_at_frame - clock.begin_frame, expected_delay);

    let (mut excluded, id) = fixture(41, false);
    let unchanged = excluded.timing.logic_random.seed_words();
    let started = with_session_random(&peer.timing.logic_random, || {
        excluded.try_begin_slow_death_instead_of_destroy(id, None, &mut Default::default())
    })
    .unwrap();
    assert!(!started);
    assert_eq!(excluded.timing.logic_random.seed_words(), unchanged);
    assert_eq!(peer.timing.logic_random.seed_words(), peer_seed);
}
