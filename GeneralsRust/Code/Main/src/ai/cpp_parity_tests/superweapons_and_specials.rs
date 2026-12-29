//! Superweapon targeting/firing, special powers, cluster mines, sneak attacks, and skillsets.

use super::*;

#[test]
fn superweapon_grid_uses_source_ceil_and_receiving_logic_random() {
    // AIPlayer.cpp:1147-1218 and BaseType.h:204-210: width/radius
    // is exactly 1, so fast_float_ceil gives 2 and the grid has 3 columns.
    use crate::game_logic::{GameLogic, KindOf, Player, ThingTemplate};

    let mut world = GameLogic::new();
    world.add_player(Player::new(1, Team::USA, "AI", false));
    world.add_player(Player::new(2, Team::GLA, "Enemy", true));
    let mut bounds = ThingTemplate::new("SwBounds");
    bounds.set_health(1000.0);
    bounds.set_cost(0, 0);
    bounds.add_kind_of(KindOf::Structure);
    world.definitions.templates.insert("SwBounds".into(), bounds);
    let mut target = ThingTemplate::new("SwTarget");
    target.set_health(1000.0);
    target.set_cost(1000, 0);
    world.definitions.templates.insert("SwTarget".into(), target);
    for x in [0.0, 150.0] {
        world.create_object_for_player("SwBounds", 2, glam::Vec3::new(x, 0.0, 20.0)).unwrap();
    }
    world.create_object_for_player("SwTarget", 2, glam::Vec3::new(80.0, 0.0, 20.0)).unwrap();
    let peer = GameLogic::new();
    // Scripted GameLogicRandomValue(1, 4) = 4: the fourth scan direction.
    world.timing.logic_random.script_int(1, 4, 4);
    peer.timing.logic_random.seed_random(0xBEEF);
    let peer_before = peer.timing.logic_random.seed_words();
    let untouched = world.timing.logic_random.seed_words();

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    let position = ai.compute_superweapon_target(&world, 2, 50.0, true).unwrap();
    // From the coarse winner at 83.33, one 5-unit step in X alone
    // gets closer to the target at 80 without moving away in Z.
    assert!((position.x - 78.333_336).abs() < 0.001, "{position:?}");
    assert!((position.z - 20.0).abs() < 0.001, "{position:?}");
    assert_eq!(world.timing.logic_random.script_remaining(), 0, "one receiving-world draw");
    assert_eq!(world.timing.logic_random.seed_words(), untouched);
    assert_eq!(peer.timing.logic_random.seed_words(), peer_before);
}

#[test]
fn superweapon_grid_ties_follow_each_source_scan_direction() {
    // AIPlayer.cpp:1176-1218 starts reverse scans at count, not count-1,
    // and keeps the first equal-scoring coarse sample.
    use crate::game_logic::{GameLogic, KindOf, Player, ThingTemplate};

    let mut world = GameLogic::new();
    world.add_player(Player::new(1, Team::USA, "AI", false));
    world.add_player(Player::new(2, Team::GLA, "Enemy", true));
    let mut bounds = ThingTemplate::new("SwTieBounds");
    bounds.set_health(1000.0);
    bounds.set_cost(0, 0);
    bounds.add_kind_of(KindOf::Structure);
    world.definitions.templates.insert("SwTieBounds".into(), bounds);
    for (x, z) in [(0.0, 20.0), (150.0, 120.0)] {
        world.create_object_for_player("SwTieBounds", 2, glam::Vec3::new(x, 0.0, z)).unwrap();
    }
    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    let untouched = world.timing.logic_random.seed_words();
    for direction in 1..=4 {
        world.timing.logic_random.script_int(1, 4, direction);
        let position = ai.compute_superweapon_target(&world, 2, 50.0, true).unwrap();
        let x = if direction == 1 || direction == 3 { 50.0 } else { 100.0 };
        let z = if direction <= 2 { 20.0 } else { 120.0 };
        assert!((position.x - x).abs() < 0.001, "direction {direction}: {position:?}");
        assert!((position.z - z).abs() < 0.001, "direction {direction}: {position:?}");
        assert_eq!(world.timing.logic_random.script_remaining(), 0, "direction {direction} draw consumed");
        assert_eq!(world.timing.logic_random.seed_words(), untouched);
    }
}

#[test]
fn live_ai_fires_ready_superweapon_at_enemy_cluster() {
    // C++ ScriptActions::doSkirmishFireSpecialPowerAtMostCost
    // (ScriptActions.cpp:4142) + AIPlayer::computeSuperweaponTarget
    // (AIPlayer.cpp:1120). Live host path queues DoSpecialPower.
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{
        GameLogic, KindOf, Player, SpecialPowerModuleKind, SpecialPowerModuleMetadata, Team,
        ThingTemplate,
    };

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));
    logic.add_player(Player::new(2, Team::GLA, "GLA", true));

    let mut puc = ThingTemplate::new("AiSwPuc");
    puc.set_health(4000.0);
    puc.add_kind_of(KindOf::Structure);
    puc.add_kind_of(KindOf::FSSuperweapon);
    puc.powers.special_power_modules.push(SpecialPowerModuleMetadata {
        source_index: 0,
        module_tag: Some("ModuleTag_SpecialPower".into()),
        module_kind: SpecialPowerModuleKind::OclSpecialPower,
        special_power_template: "SuperweaponParticleUplinkCannon".into(),
        special_power_template_id: 1,
        command_power: Some(SpecialPowerType::ParticleCannon),
        reload_time_frames: 0,
        required_science: None,
        public_timer: true,
        shared_n_sync: false,
        shortcut_power: false,
        update_module_starts_attack: false,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
});
    logic.definitions.templates.insert("AiSwPuc".into(), puc);

    let mut barracks = ThingTemplate::new("AiSwBarracks");
    barracks.set_health(1000.0);
    barracks.set_cost(500, 0);
    barracks.add_kind_of(KindOf::Structure);
    barracks.add_kind_of(KindOf::Attackable);
    logic.definitions.templates.insert("AiSwBarracks".into(), barracks);

    let caster = logic
        .create_object("AiSwPuc", Team::USA, glam::Vec3::new(-40.0, 0.0, 0.0))
        .expect("puc");
    let _ = logic.create_object("AiSwBarracks", Team::GLA, glam::Vec3::new(80.0, 0.0, 0.0));

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.enemy_player_id = Some(2);
    ai.is_active = true;

    ai.fire_named_special_power(&mut logic, "SuperweaponParticleUplinkCannon");
    logic.process_commands();

    assert!(
        !logic
            .special_power_strikes()
            .pending_of_kind(crate::game_logic::HostSuperweaponKind::ParticleCannon)
            .is_empty(),
        "live AI must queue a ParticleCannon strike via computeSuperweaponTarget"
    );
    assert!(
        !logic.is_special_power_ready_for(caster, &SpecialPowerType::ParticleCannon)
            || logic.special_power_strikes().strike_count() >= 1,
        "ready superweapon must be consumed or recorded as a strike"
    );
}

fn two_ready_particle_cannons() -> (
    crate::game_logic::GameLogic,
    crate::game_logic::ObjectId,
    crate::game_logic::ObjectId,
) {
    use crate::game_logic::{
        GameLogic, KindOf, Player, SpecialPowerModuleKind, SpecialPowerModuleMetadata, Team,
        ThingTemplate,
    };

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));
    logic.add_player(Player::new(2, Team::GLA, "GLA", true));

    let mut puc = ThingTemplate::new("AiSwPuc2");
    puc.set_health(4000.0);
    puc.add_kind_of(KindOf::Structure);
    puc.add_kind_of(KindOf::FSSuperweapon);
    puc.powers.special_power_modules.push(SpecialPowerModuleMetadata {
        source_index: 0,
        module_tag: Some("ModuleTag_SpecialPower".into()),
        module_kind: SpecialPowerModuleKind::OclSpecialPower,
        special_power_template: "SuperweaponParticleUplinkCannon".into(),
        special_power_template_id: 1,
        command_power: Some(crate::command_system::SpecialPowerType::ParticleCannon),
        reload_time_frames: 0,
        required_science: None,
        public_timer: true,
        shared_n_sync: false,
        shortcut_power: false,
        update_module_starts_attack: false,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
    });
    logic.definitions.templates.insert("AiSwPuc2".into(), puc);

    let mut barracks = ThingTemplate::new("AiSwBarracks2");
    barracks.set_health(1000.0);
    barracks.set_cost(500, 0);
    barracks.add_kind_of(KindOf::Structure);
    barracks.add_kind_of(KindOf::Attackable);
    logic.definitions.templates.insert("AiSwBarracks2".into(), barracks);

    let caster_a = logic
        .create_object("AiSwPuc2", Team::USA, glam::Vec3::new(-40.0, 0.0, 0.0))
        .expect("puc a");
    let caster_b = logic
        .create_object("AiSwPuc2", Team::USA, glam::Vec3::new(-80.0, 0.0, 0.0))
        .expect("puc b");
    let _ = logic.create_object("AiSwBarracks2", Team::GLA, glam::Vec3::new(80.0, 0.0, 0.0));
    (logic, caster_a, caster_b)
}

#[test]
fn live_ai_fires_one_superweapon_per_team_instance() {
    // C++ ScriptActions::doSkirmishFireSpecialPowerAtMostCost
    // (ScriptActions.cpp:4164-4211): the break at 4207 exits only the
    // innermost object loop, so every team instance fires its first ready
    // module. Two ready superweapons in DIFFERENT team instances must both
    // fire in one action evaluation.
    let (mut logic, caster_a, caster_b) = two_ready_particle_cannons();
    logic
        .host_object_mut(caster_a)
        .expect("caster a")
        .identity.team_instance_id = Some(101);
    logic
        .host_object_mut(caster_b)
        .expect("caster b")
        .identity.team_instance_id = Some(102);

    let mut ai = AIPlayer::new(1, crate::game_logic::Team::USA, AIDifficulty::Medium);
    ai.enemy_player_id = Some(2);
    ai.is_active = true;
    ai.fire_named_special_power(&mut logic, "SuperweaponParticleUplinkCannon");
    logic.process_commands();

    assert_eq!(
        logic
            .special_power_strikes()
            .pending_of_kind(crate::game_logic::HostSuperweaponKind::ParticleCannon)
            .len(),
        2,
        "each team instance must fire its own ready superweapon"
    );
}

#[test]
fn live_ai_fires_at_most_one_superweapon_per_team_instance() {
    // Same C++ loop structure: the break at 4207 ends the object loop of the
    // team instance after the first ready module, so two ready superweapons
    // in the SAME team instance fire only once per action evaluation.
    let (mut logic, caster_a, caster_b) = two_ready_particle_cannons();
    logic
        .host_object_mut(caster_a)
        .expect("caster a")
        .identity.team_instance_id = Some(101);
    logic
        .host_object_mut(caster_b)
        .expect("caster b")
        .identity.team_instance_id = Some(101);

    let mut ai = AIPlayer::new(1, crate::game_logic::Team::USA, AIDifficulty::Medium);
    ai.enemy_player_id = Some(2);
    ai.is_active = true;
    ai.fire_named_special_power(&mut logic, "SuperweaponParticleUplinkCannon");
    logic.process_commands();

    assert_eq!(
        logic
            .special_power_strikes()
            .pending_of_kind(crate::game_logic::HostSuperweaponKind::ParticleCannon)
            .len(),
        1,
        "one team instance must fire at most one ready superweapon"
    );
}

#[test]
fn update_does_not_auto_fire_first_ready_special() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{
        GameLogic, KindOf, Player, SpecialPowerModuleKind, SpecialPowerModuleMetadata, Team,
        ThingTemplate,
    };

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));
    logic.add_player(Player::new(2, Team::GLA, "GLA", true));

    let mut a10 = ThingTemplate::new("AiSwA10");
    a10.set_health(4000.0);
    a10.add_kind_of(KindOf::Structure);
    a10.powers.special_power_modules.push(SpecialPowerModuleMetadata {
        source_index: 0,
        module_tag: Some("ModuleTag_A10".into()),
        module_kind: SpecialPowerModuleKind::OclSpecialPower,
        special_power_template: "SuperweaponA10ThunderboltMissileStrike".into(),
        special_power_template_id: 2,
        command_power: Some(SpecialPowerType::Airstrike),
        reload_time_frames: 0,
        required_science: None,
        public_timer: true,
        shared_n_sync: false,
        shortcut_power: false,
        update_module_starts_attack: false,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
});
    logic.definitions.templates.insert("AiSwA10".into(), a10);
    let _ = logic.create_object("AiSwA10", Team::USA, glam::Vec3::new(-40.0, 0.0, 0.0));

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.enemy_player_id = Some(2);
    ai.is_active = true;
    logic.behavior.ai_manager.ai_players.insert(1, ai);
    AIManager::update_owned(&mut logic, 1.0);
    let mut ai = logic.behavior.ai_manager.ai_players.remove(&1).unwrap();
    logic.process_commands();
    assert_eq!(
        logic.special_power_strikes().strike_count(),
        0,
        "AIPlayer::update must not auto-fire the first ready special"
    );

    ai.fire_named_special_power(&mut logic, "SuperweaponParticleUplinkCannon");
    logic.process_commands();
    assert_eq!(
        logic.special_power_strikes().strike_count(),
        0,
        "wrong script name must not fire a different ready special"
    );
}

#[test]
fn named_ai_research_uses_matching_barracks_command() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 20_000;
    logic.add_player(player);
    logic.timing.frame = 2;
    let mut barracks = crate::game_logic::ThingTemplate::new("AmericaBarracks");
    barracks
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::FSBarracks)
        .set_health(1000.0);
    logic.definitions.templates.insert("AmericaBarracks".into(), barracks);
    let _ = logic.create_object("AmericaBarracks", Team::USA, Vec3::ZERO);

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    assert!(!ai.build_upgrade(&mut logic, "Upgrade_AmericaSupplyLines"));
    assert!(ai.build_upgrade(&mut logic, "Upgrade_AmericaRangerCaptureBuilding"));
    let player = logic.get_player(1).expect("AI player");
    assert!(
        !player.has_queued_upgrade("Upgrade_AmericaSupplyLines"),
        "C++ canProduceUpgrade refuses SupplyLines at Barracks"
    );
    assert!(
        player.has_queued_upgrade("Upgrade_AmericaRangerCaptureBuilding"),
        "Barracks CommandSet still researches Capture"
    );
}

#[test]
fn air_force_side_uses_a10_skillset_not_paladin() {
    let residual = AIPlayer::general_skillsets("AmericaAirForceGeneral")
        .expect("Air Force SideInfo residual");
    assert_eq!(residual[0][0], "AirF_SCIENCE_A10ThunderboltMissileStrike1");
    assert_ne!(residual[0][0], "SCIENCE_PaladinTank");

    let Ok(catalogs) = crate::parallel_harness::RetailWorldDefinitions::load() else {
        eprintln!("air_force_side_uses_a10_skillset_not_paladin: retail catalogs absent");
        return;
    };
    let mut logic = crate::game_logic::GameLogic::new();
    catalogs.admit_lobby_catalogs(&mut logic).unwrap();
    let identity = logic
        .player_template_identity_from_name("FactionAmericaAirForceGeneral")
        .expect("receiving Air Force faction");
    logic.add_player(crate::game_logic::Player::new(1, Team::USA, "AirF", false));
    let _ = logic.bind_player_template_identity(1, identity);
    let ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    let sets = ai.live_side_skillsets(&logic);
    let first = sets[0].first().map(String::as_str).unwrap_or("");
    assert_ne!(first, "SCIENCE_PaladinTank");
}

#[test]
fn cluster_mines_land_on_own_approach_not_enemy_centroid() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::China,
        "China AI",
        false,
    ));
    logic.add_player(crate::game_logic::Player::new(2, Team::USA, "USA", true));
    let mut barracks = crate::game_logic::ThingTemplate::new("AmericaBarracks");
    barracks
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .set_cost(500, 0)
        .set_health(1000.0);
    logic.definitions.templates.insert("AmericaBarracks".into(), barracks);
    let _ = logic.create_object_for_player("AmericaBarracks", 2, Vec3::new(400.0, 0.0, 0.0));

    let mut ai = AIPlayer::new(1, Team::China, AIDifficulty::Medium);
    ai.base_center = Vec3::ZERO;
    ai.base_radius = 100.0;
    let target = ai
        .compute_cluster_mines_target(&logic, 2)
        .expect("approach");
    let dist_from_base = (target.x * target.x + target.z * target.z).sqrt();
    assert!(
        (dist_from_base - 100.0).abs() < 1.0,
        "cluster mines must sit on the AI approach ring, got {target:?} dist={dist_from_base}"
    );
    assert!(
        target.x < 200.0,
        "mines must not drop on the enemy value centroid"
    );
}

#[test]
fn cluster_mines_draw_logic_stream_and_use_skirmish_waypoint() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut ai_owner = crate::game_logic::Player::new(1, Team::China, "China AI", false);
    ai_owner.start_position = 0;
    logic.add_player(ai_owner);
    logic.add_player(crate::game_logic::Player::new(2, Team::USA, "USA", true));

    let mut map = game_engine::map_data::MapData::new();
    map.width = 64;
    map.height = 64;
    map.heightmap = vec![0; 64 * 64];
    map.boundaries = vec![glam::IVec2::new(64, 64)];
    map.waypoints.push(game_engine::map_data::MapWaypoint {
        id: 9101,
        name: "FlankWaypoint".into(),
        // Terrain waypoints use C++ x/y ground coordinates; host z is terrain y.
        location: glam::Vec3::new(10.0, 50.0, 0.0),
        path_label1: "SkirmFlank1".into(),
        path_label2: String::new(),
        path_label3: String::new(),
        bi_directional: false,
    });
    logic
        .services.world_services
        .terrain()
        .write()
        .unwrap()
        .load_map_data(map);

    logic.timing.logic_random.script_int(0, 2, 1);
    let mut ai = AIPlayer::new(1, Team::China, AIDifficulty::Medium);
    ai.base_center = Vec3::new(10.0, 0.0, 10.0);
    ai.base_radius = 20.0;
    let target = ai
        .compute_cluster_mines_target(&logic, 2)
        .expect("waypoint target");
    assert!((target.x - 10.0).abs() < 0.001, "{target:?}");
    assert!((target.z - 30.0).abs() < 0.001, "{target:?}");
    assert_eq!(
        logic.timing.logic_random.script_remaining(),
        0,
        "cluster-mine mode must consume the receiving world's logic stream"
    );
}

#[test]
fn superweapon_value_aircraft_skip_uses_height_above_terrain_only() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(1, Team::USA, "USA AI", false));
    logic.add_player(crate::game_logic::Player::new(2, Team::GLA, "GLA", true));
    let mut aircraft = crate::game_logic::ThingTemplate::new("ValueAircraft");
    aircraft
        .add_kind_of(crate::game_logic::KindOf::Aircraft)
        .set_cost(1_000, 0)
        .set_health(1_000.0);
    logic.definitions.templates.insert("ValueAircraft".into(), aircraft);
    let id = logic
        .create_object_for_player("ValueAircraft", 2, Vec3::new(0.0, 1_000.0, 0.0))
        .expect("aircraft");

    {
        let object = logic.host_object_mut(id).expect("aircraft object");
        object.motion.surface.ground_height = 1_000.0;
        object.status.airborne_target = true;
    }
    let ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    assert_eq!(
        ai.player_superweapon_value(&logic, 2, Vec3::ZERO, 50.0, true),
        1_000,
        "absolute height and airborne_target must not skip an aircraft at terrain height"
    );

    {
        let object = logic.host_object_mut(id).expect("aircraft object");
        object.motion.surface.ground_height = 0.0;
        object.status.airborne_target = false;
    }
    assert_eq!(
        ai.player_superweapon_value(&logic, 2, Vec3::ZERO, 50.0, true),
        0,
        "an aircraft significantly above its terrain height is skipped"
    );
}

#[test]
fn superweapon_value_uses_owner_modified_build_cost() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(1, Team::USA, "USA AI", false));
    let mut enemy = crate::game_logic::Player::new(2, Team::GLA, "GLA", true);
    enemy.map_side.handicap_build_cost_buildings = 0.5;
    logic.add_player(enemy);
    let mut structure = crate::game_logic::ThingTemplate::new("ValueStructure");
    structure
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .set_cost(1_000, 0)
        .set_health(1_000.0);
    logic.definitions.templates.insert("ValueStructure".into(), structure);
    logic
        .create_object_for_player("ValueStructure", 2, Vec3::ZERO)
        .expect("structure");

    let ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    assert_eq!(
        ai.player_superweapon_value(&logic, 2, Vec3::ZERO, 50.0, true),
        500,
        "target value must use calcCostToBuild's player-modified price"
    );
}

#[test]
fn skillset_selector_uses_chosen_ai_side_info_set() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.timing.frame = 2;
    let mut player = crate::game_logic::Player::new(1, Team::China, "China AI", false);
    player.science_purchase_points = 1;
    logic.add_player(player);

    let mut ai = AIPlayer::new(1, Team::China, AIDifficulty::Medium);
    assert_eq!(ai.side_skillsets()[0][0], "SCIENCE_NukeLauncher");
    assert_eq!(ai.side_skillsets()[1][0], "SCIENCE_RedGuardTraining");
    ai.select_skillset(1);
    ai.spending_turn(&mut logic, 0.0);
    assert_eq!(ai.skillset_selector, 1);
    assert_ne!(
        ai.side_skillsets()[ai.skillset_selector as usize][0],
        "SCIENCE_NukeLauncher"
    );
}

#[test]
fn spending_points_skips_first_two_frames_like_cpp() {
    // C++ AIPlayer.cpp:2910-2912 — if (TheGameLogic->getFrame() < 2) return;
    // PlayerList is per-world; a fresh GameLogic starts empty — no process clear.
    let mut logic = crate::game_logic::GameLogic::new();
    logic.timing.frame = 0;
    let mut player = crate::game_logic::Player::new(1, Team::China, "China AI", false);
    player.science_purchase_points = 1;
    logic.add_player(player);
    let mut ai = AIPlayer::new(1, Team::China, AIDifficulty::Medium);
    ai.spending_turn(&mut logic, 0.0);
    assert_eq!(ai.skillset_selector, INVALID_SKILLSET_SELECTION);
    assert!(
        !logic
            .get_player(1)
            .unwrap()
            .has_unlocked_science("SCIENCE_NukeLauncher"),
        "frame 0 must not spend Rank1 SPP"
    );

    logic.timing.frame = 1;
    ai.spending_turn(&mut logic, 0.0);
    assert_eq!(ai.skillset_selector, INVALID_SKILLSET_SELECTION);

    logic.timing.frame = 2;
    ai.spending_turn(&mut logic, 0.0);
    assert_eq!(
        ai.skillset_selector, 0,
        "non-skirmish AI must pick SkillSet1 after the frame gate"
    );
}

#[test]
fn non_skirmish_ai_skillset_defaults_to_skillset1() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "non_skirmish_ai_skillset_defaults_to_skillset1",
        || {
            // C++ AIPlayer.cpp:2944-2948 — isSkirmishAI() false → selector 0.
            let mut logic = crate::game_logic::GameLogic::new();
            logic.timing.frame = 2;
            let mut player = crate::game_logic::Player::new(1, Team::China, "China AI", false);
            player.science_purchase_points = 1;
            logic.add_player(player);
            let mut ai = AIPlayer::new(1, Team::China, AIDifficulty::Medium);
            admit_receiving_computer_class(&mut logic, 1, false);
            assert!(!ai.receiving_is_skirmish_ai(&logic));
            ai.spending_turn(&mut logic, 0.0);
            assert_eq!(ai.skillset_selector, 0);
            assert_eq!(ai.side_skillsets()[0][0], "SCIENCE_NukeLauncher");
            clear_player_team_prototypes(&logic);
        },
    );
}

#[test]
fn skirmish_ai_skillset_randomizes_like_cpp() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "skirmish_ai_skillset_randomizes_like_cpp",
        || {
            // C++ AIPlayer.cpp:2944-2945 — isSkirmishAI() true → GameLogicRandomValue(0, limit).
            let mut logic = crate::game_logic::GameLogic::new();
            logic.timing.frame = 2;
            let mut player = crate::game_logic::Player::new(1, Team::China, "China AI", false);
            player.science_purchase_points = 1;
            logic.add_player(player);
            let mut ai = AIPlayer::new(1, Team::China, AIDifficulty::Medium);
            admit_receiving_computer_class(&mut logic, 1, true);
            assert!(ai.receiving_is_skirmish_ai(&logic));
            let sets = ai.live_side_skillsets(&logic);
            let mut limit = 0i32;
            if !sets[1].is_empty() {
                limit = 1;
                if !sets[2].is_empty() {
                    limit = 2;
                    if !sets[3].is_empty() {
                        limit = 3;
                        if !sets[4].is_empty() {
                            limit = 4;
                        }
                    }
                }
            }
            let mut probe = crate::game_logic::host_rng_residual::HostRandomState::seeded(
                1u32.wrapping_add(0xA17A_0001),
            );
            let expected = probe.next_int(0, limit);
            ai.spending_turn(&mut logic, 0.0);
            assert_eq!(ai.skillset_selector, expected);
            assert!((0..=limit).contains(&ai.skillset_selector));
            clear_player_team_prototypes(&logic);
        },
    );
}

#[test]
fn air_force_side_info_skillset_is_a10_not_paladin() {
    let residual = AIPlayer::general_skillsets("AmericaAirForceGeneral")
        .expect("Air Force residual SideInfo");
    assert_eq!(residual[0][0], "AirF_SCIENCE_A10ThunderboltMissileStrike1");
    assert_eq!(residual[1][0], "SCIENCE_SpectreGunship1");

    let Ok(catalogs) = crate::parallel_harness::RetailWorldDefinitions::load() else {
        eprintln!("air_force_side_info_skillset_is_a10_not_paladin: retail catalogs absent");
        return;
    };
    let mut logic = crate::game_logic::GameLogic::new();
    catalogs.admit_lobby_catalogs(&mut logic).unwrap();
    let identity = logic
        .player_template_identity_from_name("FactionAmericaAirForceGeneral")
        .expect("receiving Air Force faction");
    let mut player = crate::game_logic::Player::new(1, Team::USA, "Air Force AI", false);
    player.science_purchase_points = 5;
    logic.add_player(player);
    assert!(logic.bind_player_template_identity(1, identity));

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    assert_eq!(ai.side_skillsets()[0][0], "SCIENCE_PaladinTank");
    ai.select_skillset(0);
    let first = ai.live_side_skillsets(&logic)[0][0].clone();
    assert_eq!(first, "AirF_SCIENCE_A10ThunderboltMissileStrike1");
    assert_ne!(first, "SCIENCE_PaladinTank");
}

#[test]
fn skillset_purchase_does_not_wake_a_power_without_an_owned_module() {
    use crate::command_system::SpecialPowerType;
    let mut logic = crate::game_logic::GameLogic::new();
    logic.timing.frame = 2;
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.science_purchase_points = 10;
    assert!(player.unlock_science("SCIENCE_AMERICA"));
    player
        .shared_special_power_cooldowns
        .insert(SpecialPowerType::DaisyCutter, 99.0);
    logic.add_player(player);

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.select_skillset(0);
    ai.spending_turn(&mut logic, 0.0);
    let player = logic.get_player(1).expect("player");
    assert!(
        player.has_unlocked_science("SCIENCE_DaisyCutter"),
        "skillset 1 must buy DaisyCutter once AMERICA is owned"
    );
    assert_eq!(player.shared_special_power_cooldowns.get(&SpecialPowerType::DaisyCutter), Some(&99.0),
        "C++ addScience only visits modules on owned objects");
}

#[test]
fn sneak_attack_valuation_penalizes_tech_base_defense() {
    // C++ AIPlayer.cpp:1297: with includeMilitaryUnits=false both
    // KINDOF_FS_BASE_DEFENSE and KINDOF_TECH_BASE_DEFENSE count hostile and go
    // negative. The Main port checked only FSBaseDefense, so a tech defense
    // battery looked like a positive sneak-attack drop zone.
    use crate::game_logic::{GameLogic, KindOf, Player, ThingTemplate};

    let mut world = GameLogic::new();
    world.add_player(Player::new(1, Team::USA, "AI", false));
    world.add_player(Player::new(2, Team::GLA, "Enemy", true));
    let mut tech = ThingTemplate::new("TechDefenseGun");
    tech.set_health(1000.0);
    tech.set_cost(1000, 0);
    tech.add_kind_of(KindOf::Structure);
    tech.add_kind_of(KindOf::TechBaseDefense);
    world.definitions.templates.insert("TechDefenseGun".into(), tech);
    world
        .create_object_for_player("TechDefenseGun", 2, glam::Vec3::new(10.0, 0.0, 10.0))
        .unwrap();

    let ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    let center = glam::Vec3::new(10.0, 0.0, 10.0);
    let sneak_value = ai.player_superweapon_value(&world, 2, center, 50.0, false);
    assert!(
        sneak_value < 0,
        "tech base defense must repel sneak-attack targeting, got {sneak_value}"
    );
    let military_value = ai.player_superweapon_value(&world, 2, center, 50.0, true);
    assert!(
        military_value > 0,
        "with military units included the defense stays a positive target, got {military_value}"
    );
}

#[test]
fn sneak_attack_legalizes_against_module_reference_template() {
    // C++ ScriptActions.cpp:4194-4198: calcClosestConstructionZoneLocation
    // runs against the fired module's `getReferenceThingTemplate()`
    // (`ReferenceObject`), not a hardcoded GLASneakAttackTunnelNetwork.
    use crate::command_system::{CommandType, PowerTarget, SpecialPowerType};
    use crate::game_logic::{
        GameLogic, KindOf, Player, SpecialPowerModuleKind, SpecialPowerModuleMetadata, Team,
        ThingTemplate,
    };

    fn template_with_geometry(name: &str, radius: f32) -> ThingTemplate {
        let mut t = ThingTemplate::new(name);
        t.add_kind_of(KindOf::Structure).set_health(1000.0);
        t.geometry.geometry_info.authored = true;
        t.geometry.geometry_info.major_radius = radius;
        t.geometry.geometry_info.minor_radius = radius;
        t
    }

    // reference_template: footprint the legalization must use.
    // Returns the world plus caster id once fired.
    fn build_world(reference_template: Option<&str>, reference_radius: f32) -> (GameLogic, crate::game_logic::ObjectId) {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(1, Team::GLA, "GLA AI", false));
        logic.add_player(Player::new(2, Team::USA, "USA", true));

        let reference_name = reference_template.unwrap_or("SneakRefUnused");
        let mut cc = ThingTemplate::new("AiSneakSpawner");
        cc.set_health(4000.0);
        cc.add_kind_of(KindOf::Structure);
        cc.powers.special_power_modules.push(SpecialPowerModuleMetadata {
            source_index: 0,
            module_tag: Some("ModuleTag_Sneak".into()),
            module_kind: SpecialPowerModuleKind::OclSpecialPower,
            special_power_template: "SuperweaponSneakAttack".into(),
            special_power_template_id: 1,
            command_power: Some(SpecialPowerType::SneakAttack),
            reload_time_frames: 0,
            required_science: None,
            public_timer: true,
            shared_n_sync: false,
            shortcut_power: false,
            update_module_starts_attack: false,
            starts_paused: false,
            scripted_special_power_only: false,
            cash_bounty: None,
            reference_object: reference_template.map(str::to_string),
        });
        logic.definitions.templates.insert("AiSneakSpawner".into(), cc);

        // The reference object the module names.
        logic
            .definitions.templates
            .insert(reference_name.into(), template_with_geometry(reference_name, reference_radius));
        // The hardcoded GLA tunnel the buggy port legalized against: give it a
        // footprint so large that no location on the map can ever be legal for
        // it (every position collides with an existing object).
        logic.definitions.templates.insert(
            "GLASneakAttackTunnelNetwork".into(),
            template_with_geometry("GLASneakAttackTunnelNetwork", 100_000.0),
        );

        // Enemy cluster driving computeSuperweaponTarget.
        let mut target = ThingTemplate::new("SneakEnemyBarracks");
        target.set_health(1000.0);
        target.set_cost(800, 0);
        target.add_kind_of(KindOf::Structure);
        logic.definitions.templates.insert("SneakEnemyBarracks".into(), target);
        let mut bounds = ThingTemplate::new("SneakEnemyBounds");
        bounds.set_health(1000.0);
        bounds.set_cost(0, 0);
        bounds.add_kind_of(KindOf::Structure);
        logic.definitions.templates.insert("SneakEnemyBounds".into(), bounds);
        for x in [0.0, 150.0] {
            logic
                .create_object_for_player("SneakEnemyBounds", 2, glam::Vec3::new(x, 0.0, 20.0))
                .unwrap();
        }
        logic
            .create_object_for_player("SneakEnemyBarracks", 2, glam::Vec3::new(80.0, 0.0, 20.0))
            .unwrap();

        let caster = logic
            .create_object("AiSneakSpawner", Team::GLA, glam::Vec3::new(-500.0, 0.0, -500.0))
            .expect("sneak caster");
        (logic, caster)
    }

    fn fired_sneak_at(logic: &GameLogic) -> Option<glam::Vec3> {
        logic.command_queue.iter().find_map(|command| match &command.command_type {
            CommandType::DoSpecialPower {
                power_type: SpecialPowerType::SneakAttack,
                target: PowerTarget::Location(location),
            } => Some(*location),
            _ => None,
        })
    }

    // Tiny reference footprint: the legalization succeeds despite the huge
    // hardcoded GLA tunnel footprint — proof the reference template is used.
    let (mut logic, _caster) = build_world(Some("SneakRefTiny"), 1.0);
    let mut ai = AIPlayer::new(1, Team::GLA, AIDifficulty::Medium);
    ai.enemy_player_id = Some(2);
    ai.is_active = true;
    ai.fire_named_special_power(&mut logic, "SuperweaponSneakAttack");
    assert!(
        fired_sneak_at(&logic).is_some(),
        "sneak must fire when the module's tiny reference template fits"
    );

    // Huge reference footprint: legalization must fail even though the
    // (now irrelevant) GLA tunnel would fit nowhere anyway — the command is
    // dropped exactly like C++ when the reference object cannot be placed.
    let (mut logic2, _caster2) = build_world(Some("SneakRefHuge"), 100_000.0);
    let mut ai2 = AIPlayer::new(1, Team::GLA, AIDifficulty::Medium);
    ai2.enemy_player_id = Some(2);
    ai2.is_active = true;
    ai2.fire_named_special_power(&mut logic2, "SuperweaponSneakAttack");
    assert!(
        fired_sneak_at(&logic2).is_none(),
        "sneak must not fire when the module's own reference template fits nowhere"
    );
}

#[test]
fn skirmish_skillset_choice_draws_from_shared_logic_rng() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.science_purchase_points = 1;
    player.map_side.is_skirmish_ai = true;
    logic.add_player(player);
    logic.timing.logic_random.script_int(0, 4, 3);

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    let ai_data = AiDataView::from_world(&logic);
    let _sciences = ai.prepare_skillset_sciences(&logic, &ai_data);
    assert_eq!(ai.skillset_selector, 3, "must pick the scripted logic RNG skillset index");
    assert_eq!(
        logic.timing.logic_random.script_remaining(),
        0,
        "skillset selection must consume the world's shared logic RNG"
    );
}

#[test]
fn boss_ai_does_not_inherit_china_skillsets_or_base_defense() {
    let mut logic = crate::game_logic::GameLogic::new();
    let boss_player = crate::game_logic::Player::new(1, Team::China, "Boss AI", false);
    logic.add_player(boss_player);
    let boss_identity = logic
        .player_template_identity_from_name("FactionBossGeneral")
        .expect("Boss player template identity");
    assert!(logic.bind_player_template_identity(1, boss_identity));

    let china_player = crate::game_logic::Player::new(2, Team::China, "China AI", false);
    logic.add_player(china_player);

    let boss_ai = AIPlayer::new(1, Team::China, AIDifficulty::Medium);
    let china_ai = AIPlayer::new(2, Team::China, AIDifficulty::Medium);

    // Without loaded AIData, Boss has no SideInfo and must not inherit China's
    // hardcoded skillsets or base defense via the Team::China fallback.
    let boss_sets = boss_ai.live_side_skillsets(&logic);
    assert!(
        boss_sets.iter().all(|s| s.is_empty()),
        "Boss AI must not inherit China skillsets without Boss SideInfo, got {boss_sets:?}"
    );
    let view = AiWorldView::new(&logic);
    assert_eq!(
        boss_ai.live_base_defense_structure(Some(&view)),
        None,
        "Boss AI must not inherit China base defense without Boss SideInfo"
    );

    // Regular China AI still resolves China's skillsets and base defense.
    let china_sets = china_ai.live_side_skillsets(&logic);
    assert!(
        !china_sets[0].is_empty(),
        "China AI must still resolve China skillsets"
    );
    assert!(
        china_ai.live_base_defense_structure(Some(&view)).is_some(),
        "China AI must still resolve China base defense"
    );
}
