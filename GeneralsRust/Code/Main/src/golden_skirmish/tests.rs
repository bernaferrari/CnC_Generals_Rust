use super::*;

#[test]
fn mine_disarming_worker_does_not_pull_focus_from_ground_defenders() {
    use crate::game_logic::{Player, ThingTemplate, Weapon};
    use game_engine::common::game_common::Relationship;

    let mut logic = GameLogic::new();
    let mut human = Player::new(0, Team::USA, "Human", true);
    human.set_map_relationship(1, Relationship::Enemies);
    logic.add_player(human);
    logic.add_player(Player::new(1, Team::GLA, "Defender", false));

    let mut template = ThingTemplate::new("GroundThreatFixture");
    template.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.definitions.templates.insert(template.name.clone(), template);
    let spawn = |world: &mut GameLogic, player, position| {
        world
            .create_object_for_player("GroundThreatFixture", player, position)
            .unwrap()
    };
    let ranger = spawn(&mut logic, 0, Vec3::ZERO);
    let worker = spawn(&mut logic, 1, Vec3::X * 10.0);
    let defender = spawn(&mut logic, 1, Vec3::X * 80.0);
    logic.host_object_mut(worker).unwrap().armament.weapon = Some(Weapon {
        damage: 1.0,
        range: 5.0,
        can_target_ground: false,
        ..Weapon::default()
    });
    logic.host_object_mut(defender).unwrap().armament.weapon = Some(Weapon {
        damage: 10.0,
        range: 100.0,
        can_target_ground: true,
        ..Weapon::default()
    });
    assert!(logic.host_object(worker).unwrap().can_attack());
    assert_eq!(
        nearest_assault_threat(&logic, &[ranger], DEFENDER_SCAN_RADIUS, None),
        Some(defender)
    );
    let objective = spawn(&mut logic, 1, Vec3::X * 120.0);
    logic
        .host_object_mut(worker)
        .unwrap()
        .set_dozer_task_repair_target(Some(objective));
    assert_eq!(
        nearest_assault_threat(&logic, &[ranger], DEFENDER_SCAN_RADIUS, Some(objective)),
        Some(worker)
    );
    assert_eq!(
        nearest_assault_threat(&logic, &[ranger], DEFENDER_SCAN_RADIUS, Some(defender)),
        Some(defender)
    );
}

/// take_damage already committed the delta (C++
/// ActiveBody::internalChangeHealth); draining the log must not subtract it again.
#[test]
fn materialize_host_damage_log_does_not_replay_committed_damage() {
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Owner", true));
    let mut template = crate::game_logic::ThingTemplate::new("HqNnkcVehicle");
    template
        .add_kind_of(crate::game_logic::KindOf::Vehicle)
        .set_health(100.0);
    logic.definitions.templates.insert(template.name.clone(), template);
    let id = logic
        .create_object("HqNnkcVehicle", Team::USA, Vec3::ZERO)
        .expect("object");
    logic.feedback.health_events.clear_damage();
    {
        let (object, health_events) = logic.host_object_and_health_events_mut(id).unwrap();
        object.take_damage(10.0, 0, health_events);
    }
    assert_eq!(logic.host_object(id).unwrap().active_body_ledger.health.current, 90.0);
    materialize_host_damage_log(&mut logic, &mut CombatTally::default());
    let object = logic.host_object(id).unwrap();
    assert_eq!(object.active_body_ledger.health.current, 90.0, "committed damage replayed");
    assert!(!object.status.destroyed);
}

#[test]

fn host_construct_after_load_map() {
    let (map_identity, map_exists) = resolve_map(None);
    if !map_exists {
        return;
    }
    let config = golden_skirmish_config(&map_identity);
    let mut logic = boot_golden_world();
    let _ = apply_skirmish_config(&mut logic, &config);
    assert!(logic.load_map(&map_identity));
    let base = logic
        .host_objects()
        .registered_values()
        .find(|o| o.team == Team::USA && o.is_kind_of(KindOf::CommandCenter))
        .map(|o| o.get_position())
        .unwrap_or(Vec3::ZERO);
    let dozer = find_human_dozer(&logic).expect("starting dozer");
    logic.update();
    logic.headless_camera_view_offer(33).unwrap();
    let bname = first_present_template(&logic, &["AmericaBarracks", "USA_Barracks"])
        .expect("retail barracks template admitted");
    // Reveal FOW then pick an LBC_OK pad (edge margin + shroud).
    for _ in 0..5 {
        logic.update();
        logic.headless_camera_view_offer(33).unwrap();
    }
    let site = find_legal_build_site_near(&logic, base, &bname, Some(dozer));
    let _ = march_unit_near(&mut logic, dozer, site + Vec3::new(-5.0, 0.0, 0.0), 240).unwrap();
    logic.update();
    logic.headless_camera_view_offer(33).unwrap();
    // Simulate host construct: create under construction via legal path.
    let id = logic.create_object_under_construction(&bname, Team::USA, site);
    assert!(
        id.is_ok(),
        "host construct residual must place {bname} at {site:?} lbc={}",
        logic.legal_build_code_at_for_builder(Team::USA, site, &bname, Some(dozer))
    );
}

#[test]
fn load_map_start_vision_allows_build() {
    let (map_identity, map_exists) = resolve_map(None);
    if !map_exists {
        eprintln!("retail map absent — skip start vision residual");
        return;
    }
    let config = golden_skirmish_config(&map_identity);
    let mut logic = boot_golden_world();
    let _ = apply_skirmish_config(&mut logic, &config);
    assert!(logic.load_map(&map_identity), "map load");
    let base = logic
        .host_objects()
        .registered_values()
        .find(|o| o.team == Team::USA && o.is_kind_of(KindOf::CommandCenter))
        .map(|o| o.get_position())
        .unwrap_or(Vec3::ZERO);
    let dozer = find_human_dozer(&logic).expect("starting dozer");
    // Dozer spawn after load needs one vision push for its new position.
    let frame = logic.get_frame();
    if let Some((d, partition, triggers)) = logic.host_object_partition_and_trigger_mut(dozer) {
        let p = d.get_position();
        d.set_position_with_partition_owner(
            p,
            frame,
            &mut crate::game_logic::ScriptPresentationEffects {
                pose_triggers: Some(triggers),
                ..Default::default()
            },
            partition,
        );
    }
    logic.update();
    logic.headless_camera_view_offer(33).unwrap(); // apply vision for post-load spawned dozer
    let bname = first_present_template(&logic, &["AmericaBarracks", "USA_Barracks"])
        .expect("retail barracks template admitted");
    for _ in 0..5 {
        logic.update();
        logic.headless_camera_view_offer(33).unwrap();
    }
    let site = find_legal_build_site_near(&logic, base, &bname, Some(dozer));
    let _ = march_unit_near(&mut logic, dozer, site + Vec3::new(-5.0, 0.0, 0.0), 240).unwrap();
    logic.update();
    logic.headless_camera_view_offer(33).unwrap();
    let legal = logic.is_location_legal_to_build_for_builder(Team::USA, site, &bname, Some(dozer));
    assert!(
        legal,
        "start FOW after load_map must allow build near base (got illegal at {:?})",
        site
    );
}

fn assert_retail_economy_and_combat(result: &GoldenSkirmishResult) {
    assert!(
        result.retail_production_chain_ok && result.retail_gather_ok && result.gathered,
        "expected retail production and supply delivery: {}",
        format_golden_report(result)
    );
    assert!(
        result.combat_no_teleport_ok
            && result.combat_realistic_speed_ok
            && result.combat_store_damage_ok,
        "expected unaided movement and damage from the retail definitions: {}",
        format_golden_report(result)
    );
}

#[test]
fn golden_skirmish_full_vertical_slice() {
    // Resolve only after boot has mounted MapsZH.big. Run on the
    // harness stack like every other full skirmish: a debug build of the
    // whole boot plus eight logic frames does not fit the 2 MB test thread.
    let result = std::thread::Builder::new()
        .stack_size(crate::parallel_harness::HARNESS_THREAD_STACK)
        .spawn(|| run_golden_skirmish(None, 8))
        .unwrap()
        .join()
        .unwrap()
        .unwrap();
    assert!(
        result.map_loaded,
        "Lone Eagle must load from the retail installation"
    );
    assert!(result.config_applied, "skirmish config must apply");
    assert_eq!(result.slots_active, 2);
    assert_eq!(result.ai_difficulty, "Easy");
    assert!(result.frames_advanced > 0);
    assert!(result.moved_units, "Move command path");
    assert!(result.gathered, "Gather command path");
    assert!(result.constructed, "DozerConstruct path");
    assert!(result.produced, "QueueUnitCreate path");
    assert!(result.upgraded, "QueueUpgrade path");
    assert!(result.fought, "AttackObject path");
    assert!(result.victory && result.same_world_victory_ok);
    assert!(result.save_load_ok, "save/load round-trip");
    assert_eq!(
        result.status,
        "success",
        "{}",
        format_golden_report(&result)
    );
    assert!(
        result.combat_no_mopup_ok,
        "default path must not use mop-up destroy: {}",
        format_golden_report(&result)
    );
    assert!(
        !result.ai_disabled_for_slice,
        "opponent AI stays active for this slice"
    );
    assert!(
        result.ai_structure_templates_retained,
        "AI structure templates must remain in catalog (no mid-scenario strip)"
    );
    if result.map_loaded {
        assert!(
            !result.synthetic_combat,
            "map-loaded main path must fight map armies: {}",
            format_golden_report(&result)
        );
        assert!(
            !result.playable_claim,
            "playable_claim must stay false (not retail playthrough): {}",
            format_golden_report(&result)
        );
        assert!(
            result.map_host_playable_ok,
            "map-loaded proven victory must set map_host_playable_ok: {}",
            format_golden_report(&result)
        );
        // Same proof as the retail-map run: a kill, or a two-sided
        // exchange of fire when the Medium AI outlasts the squad.
        assert!(
            result.map_combat_ok || result.map_engaged,
            "map-loaded path must prove AttackObject damage on map army: {}",
            format_golden_report(&result)
        );
        assert!(
            result.players_preserved_on_load,
            "skirmish players/AI/cash must survive load_map: {}",
            format_golden_report(&result)
        );
        assert!(
            result.same_world_production_ok,
            "map-loaded path must DozerConstruct→produce on same world: {}",
            format_golden_report(&result)
        );
        assert_retail_economy_and_combat(&result);
    }
    assert_eq!(
        result.checkpoint_hashes[0], result.checkpoint_hashes[1],
        "identical config must yield identical start probes"
    );
}

#[test]
fn golden_skirmish_with_retail_map_when_present() {
    let candidates = [
        "windows_game/extracted_big_files/MapsZH/Maps/Lone Eagle/Lone Eagle.map",
        "../windows_game/extracted_big_files/MapsZH/Maps/Lone Eagle/Lone Eagle.map",
        "/Users/bernardoferrari/Downloads/CnC_Generals_Zero_Hour-main/windows_game/extracted_big_files/MapsZH/Maps/Lone Eagle/Lone Eagle.map",
    ];
    let Some(map) = candidates
        .iter()
        .find(|p| std::path::Path::new(p).is_file())
    else {
        eprintln!("retail map absent — skipping map-loaded golden assertion");
        return;
    };
    let result = run_golden_skirmish(Some(map), 30).unwrap();
    eprintln!("golden report: {}", format_golden_report(&result));
    assert!(
        result.map_loaded,
        "retail map must load on main logic: {}",
        result.map_identity
    );
    assert!(
        result.map_host_playable_ok
            && result.fought
            && (result.map_combat_ok || result.map_engaged)
            && result.combat_no_mopup_ok
            && !result.playable_claim
            && !result.synthetic_combat,
        "map-world combat honesty without mop-up / synthetic soup: {}",
        format_golden_report(&result)
    );
    // The skirmish AI fights back: its units or base defenses land hits.
    assert!(
        result.tally.hits_on_us > 0,
        "the AI must fight back (hits_on_us > 0): {}",
        format_golden_report(&result)
    );
    assert!(
        result.victory && result.same_world_victory_ok && result.same_world_production_ok,
        "expected production and victory in the loaded map world: {}",
        format_golden_report(&result)
    );
    assert_retail_economy_and_combat(&result);
    assert!(result.save_load_ok, "save/load round-trip");
    assert_eq!(
        result.status,
        "success",
        "{}",
        format_golden_report(&result)
    );
}

#[test]
fn map_sides_list_army_spawn() {
    let (map_identity, map_exists) = resolve_map(None);
    if !map_exists {
        return;
    }
    let config = golden_skirmish_config(&map_identity);
    let mut logic = boot_golden_world();
    let _ = apply_skirmish_config(&mut logic, &config);
    assert!(logic.load_map(&map_identity));
    let mut by_team = std::collections::BTreeMap::<String, u32>::new();
    let mut faction_structures = 0u32;
    for o in logic.host_objects().registered_values() {
        if !o.is_alive() {
            continue;
        }
        *by_team.entry(format!("{:?}", o.team)).or_default() += 1;
        if o.team != Team::Neutral
            && (o.is_kind_of(KindOf::Structure)
                || o.is_kind_of(KindOf::CommandCenter)
                || o.identity.template_name.to_ascii_lowercase().contains("command"))
        {
            faction_structures += 1;
        }
    }
    assert!(
        faction_structures >= 2
            && by_team.get("USA").copied().unwrap_or(0) > 0
            && by_team.get("GLA").copied().unwrap_or(0) > 0,
        "Wave 831: expected skirmish start armies after load_map, teams={by_team:?} structures={faction_structures}"
    );
}
