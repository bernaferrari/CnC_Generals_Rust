use super::*;

#[test]
fn steal_cash_from_broke_victim_is_zero() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Victim", true));
    logic.add_player(Player::new(1, Team::China, "Lotus", false));
    // Player::new seeds DEFAULT_STARTING_MONEY (10000); pin both sides so a
    // zero steal is observable on the attacker too.
    if let Some(p) = logic.roster.players.get_mut(&0) {
        p.resources.supplies = 0;
    }
    if let Some(p) = logic.roster.players.get_mut(&1) {
        p.resources.supplies = 500;
    }
    let stolen = logic.steal_cash_between_players(0, 1, 1000);
    assert_eq!(stolen, 0);
    assert_eq!(
        logic.get_player(1).expect("china").resources.supplies,
        500,
        "broke victim must not mint attacker cash"
    );
    assert_eq!(
        logic.get_player(0).expect("victim").resources.supplies,
        0,
        "broke victim has nothing to debit"
    );
}

#[test]
fn anthrax_bomb_host_path_queues_damage_after_delay_and_toxin() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::special_power_strikes::{
        ANTHRAX_TOXIN_AUDIO, ANTHRAX_TOXIN_DAMAGE_PER_TICK, HostSuperweaponKind,
    };

    let mut game_logic = GameLogic::new();
    // Enhanced rules harm through the dose in the ground instead.
    game_logic.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    // Retail delivery needs a real map: C++ CREATE_AT_EDGE_NEAR_SOURCE spawns
    // the cargo plane at TerrainLogic::findClosestEdgePoint and it flies the
    // DeliverPayload approach to DeliveryDistance 140 before the drop.
    game_logic.override_world_size(3000.0, 3000.0);
    ensure_test_tank_template(&mut game_logic);
    arm_test_tank_special_power(
        &mut game_logic,
        SpecialPowerType::AnthraxBomb,
        "SuperweaponAnthraxBomb",
        360_000,
    );
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    if let Some(p) = game_logic.get_player_mut(2) {
        p.unlock_science("SCIENCE_AnthraxBomb");
    }

    // Mid-map caster so the plane launches from a real map edge (left edge,
    // -1500) and flies a genuine ~2000wu DeliverPayload approach instead of
    // dropping immediately. override_world_size centers the map on the origin.
    let caster_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    // Retail blast lands at the BOMB IMPACT: the plane drops at DeliveryDistance
    // 140 short of the click, so aim the click 140 past the enemy to land the
    // bomb on it (host residual bomb falls straight down, no forward physics).
    let enemy_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(500.0, 0.0, 0.0))
        .expect("enemy");
    // Survivor for toxin: outside blast radius (100) but inside toxin
    // radius (300). AnthraxBombPoisonFieldWeapon is 40 dmg / r300 / 500ms.
    let tox_victim_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(610.0, 0.0, 0.0))
        .expect("tox victim");
    let far_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(1200.0, 0.0, 0.0))
        .expect("far enemy");

    {
        let enemy = game_logic.host_object_mut(enemy_id).expect("enemy");
        // Blast = 200; keep HP so we can also observe toxin if still alive.
        enemy.active_body_ledger.health.current = 100.0;
        enemy.active_body_ledger.health.maximum = 100.0;
        enemy.template_mut().body.armor = 0.0;
    }
    {
        let v = game_logic
            .host_object_mut(tox_victim_id)
            .expect("tox victim");
        v.active_body_ledger.health.current = 500.0;
        v.active_body_ledger.health.maximum = 500.0;
        v.template_mut().body.armor = 0.0;
    }
    {
        let far = game_logic.host_object_mut(far_id).expect("far");
        far.active_body_ledger.health.current = 500.0;
        far.active_body_ledger.health.maximum = 500.0;
        far.template_mut().body.armor = 0.0;
    }
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.abilities.powers.special_power_cooldown_remaining = 0.0;
        // create_object pre-arms the module ReloadTime on the per-power
        // map; simulate a fully recharged caster like C++ isReady.
        caster
            .abilities.special_powers.cooldowns
            .remove(&SpecialPowerType::AnthraxBomb);
        caster.abilities.powers.special_power_cooldown = 10.0;
    }

    let target = Vec3::new(640.0, 0.0, 0.0);
    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::AnthraxBomb,
            target: PowerTarget::Location(target),
        },
        player_id: 2, // Team::GLA
        command_id: 51,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert!(
        !game_logic
            .special_power_strikes()
            .pending_of_kind(HostSuperweaponKind::AnthraxBomb)
            .is_empty(),
        "AnthraxBomb must queue a pending host strike"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "SuperweaponAnthraxBomb"),
        "activation must queue SuperweaponAnthraxBomb audio"
    );
    assert!(
        game_logic.special_power_strikes().toxin_fields().is_empty(),
        "toxin must not spawn before impact"
    );

    // Retail live delivery: OCL SUPERWEAPON_AnthraxBomb → DeliverPayload
    // GLAJetCargoPlane (ObjectCreationList.ini SUPERWEAPON_AnthraxBomb); the
    // dropped AnthraxBomb dies at HeightDieUpdate TargetHeight
    // (WeaponObjects.ini AnthraxBomb ModuleTag_06) and FireWeaponWhenDead
    // fires AnthraxBombWeapon — PrimaryDamage 200 / PrimaryDamageRadius 100
    // with FireOCL OCL_PoisonFieldAnthraxBomb (Weapon.ini
    // AnthraxBombWeapon). Blast + toxin therefore land at the BOMB IMPACT,
    // after the approach + fall delay — not at the special-power click.
    let health_before = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;
    let tox_before = game_logic
        .host_object(tox_victim_id)
        .unwrap()
        .active_body_ledger.health
        .current;

    // While the bomb is still in flight: no damage, strike still pending.
    // Tick like the world tick (step.rs): strikes drain first, then flights.
    game_logic.timing.frame = 2;
    let _ = game_logic.update_special_power_strikes();
    let _ = game_logic.update_anthrax_bomb_flights();
    assert_eq!(
        game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current,
        health_before,
        "no blast damage while the bomb is still in flight"
    );
    assert!(
        game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::AnthraxBomb)
            .is_empty()
    );

    // Advance to bomb detonation (bounded) — first toxin tick lands the frame
    // after the field spawns (retail FireWeaponUpdate residual).
    let mut detonation_frame = None;
    let mut tox_after_first_tick: Option<f32> = None;
    for f in 3..=400 {
        game_logic.timing.frame = f;
        let _ = game_logic.update_special_power_strikes();
        let _ = game_logic.update_anthrax_bomb_flights();
        if detonation_frame.is_none() && game_logic.special_ops.deliveries.anthrax_bomb.detonations >= 1 {
            detonation_frame = Some(f);
        }
        if let (Some(d), None) = (detonation_frame, tox_after_first_tick) {
            if f == d + 1 {
                // First toxin tick landed this frame (field next_tick_frame ==
                // spawn frame, retail FireWeaponUpdate residual).
                tox_after_first_tick = game_logic
                    .host_object(tox_victim_id)
                    .map(|o| o.active_body_ledger.health.current);
            }
        }
        if let Some(d) = detonation_frame {
            // Keep ticking past the strike's registry impact frame (90) and
            // the second toxin tick (d + 1 + 15) before asserting.
            if f >= 91 && f >= d + 16 {
                break;
            }
        }
    }
    let detonation_frame = detonation_frame.expect("live bomb must detonate");
    assert!(
        detonation_frame > 1,
        "DeliverPayload approach + HeightDie fall must delay the impact (frame {detonation_frame})"
    );
    assert!(
        game_logic.special_ops.deliveries.anthrax_bomb.bombs_dropped >= 1,
        "cargo plane must drop the AnthraxBomb payload"
    );

    // Registry impact-delay bookkeeping completes at impact frame 90; the
    // blast itself was dealt by the live AnthraxBombWeapon at detonation.
    assert!(
        !game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::AnthraxBomb)
            .is_empty(),
        "AnthraxBomb registry strike must complete on its impact frame"
    );
    assert!(
        game_logic
            .special_power_strikes()
            .toxin_fields_spawned_total()
            > 0,
        "AnthraxBomb must spawn residual toxin"
    );

    let enemy_after = game_logic.host_object(enemy_id).map(|o| o.active_body_ledger.health.current);
    let enemy_dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        enemy_id,
        health_before,
        enemy_after.unwrap_or(0.0),
    );
    assert!(
        enemy_dealt > 0.0
            || enemy_after.is_none()
            || enemy_after == Some(0.0)
            || game_logic
                .host_object(enemy_id)
                .map(|o| o.status.destroyed)
                .unwrap_or(true)
            || enemy_after.map(|h| h < health_before).unwrap_or(false),
        "enemy at bomb impact must take AnthraxBombWeapon blast damage (dealt={enemy_dealt})"
    );

    // Toxin victim outside blast radius took toxin tick only.
    let tox_after = game_logic
        .host_object(tox_victim_id)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    let tox_dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        tox_victim_id,
        tox_before,
        tox_after,
    );
    assert!(
        tox_dealt > 0.0 || tox_after < tox_before,
        "mid-radius victim must take toxin residual damage (before={tox_before}, after={tox_after}, dealt={tox_dealt})"
    );
    // Far unit untouched.
    assert!(
        game_logic
            .host_object(far_id)
            .map(|o| (o.active_body_ledger.health.current - 500.0).abs() < 0.1)
            .unwrap_or(false),
        "enemies outside blast/toxin radius must be untouched"
    );

    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "AnthraxBombImpact"),
        "impact must queue AnthraxBombImpact audio"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == ANTHRAX_TOXIN_AUDIO),
        "impact must queue anthrax ambient residual"
    );
    assert!(
        !game_logic
            .combat_particles()
            .systems_of_kind(CombatParticleKind::DeathExplosion)
            .is_empty(),
        "impact must register DeathExplosion particle residual"
    );

    // Second toxin tick after the 500ms (15 frame) interval: the loop above
    // already covered the second tick (frame d+16) — the victim must keep
    // taking residual poison damage (POISON-typed damage goes through Armor,
    // so the exact per-tick amount is armor-scaled; Weapon.ini
    // AnthraxBombPoisonFieldWeapon PrimaryDamage 40 every 500ms).
    if let Some(first_tick_hp) = tox_after_first_tick {
        let tox_later = game_logic
            .host_object(tox_victim_id)
            .map(|o| o.active_body_ledger.health.current)
            .unwrap_or(0.0);
        let second_tick_dealt = first_tick_hp - tox_later;
        assert!(
            second_tick_dealt > 0.0
                || tox_later == 0.0
                || game_logic.host_object(tox_victim_id).is_none(),
            "second toxin tick must apply residual damage (first={first_tick_hp}, later={tox_later}, dealt={second_tick_dealt})"
        );
        assert!(
            game_logic
                .special_power_strikes()
                .toxin_damage_applications_total()
                > 0,
            "toxin damage honesty after tick"
        );
    }

    // Live delivery dealt the damage via the weapon, not the registry blob —
    // C++ ties completion to the bomb (SpecialPowerCompletionDie ModuleTag_07).
    let completed = game_logic
        .special_power_strikes()
        .completed_of_kind(HostSuperweaponKind::AnthraxBomb);
    assert_eq!(completed.len(), 1);
    assert!(game_logic.special_ops.deliveries.anthrax_bomb.detonations >= 1);
    assert!(game_logic.special_ops.deliveries.anthrax_bomb.toxin_fields_spawned >= 1);

    game_logic.process_destroy_list();
}
