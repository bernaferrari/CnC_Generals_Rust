use super::*;

#[test]
fn usa_puc_tech_tree_prereq_chain() {
    use crate::game_logic::host_superweapon_kindof::AMERICA_PARTICLE_CANNON_UPLINK;
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic.override_world_size(2000.0, 2000.0); // LegalBuild edge residual room
    // Shroud manager is process-global; these residuals are independent of
    // shroud, so pin fog off for deterministic parallel runs.
    logic.set_skirmish_rules(false, true, false, true, 1.0);

    // Seed templates residual for climb: CC free → Supply → WF → Strategy → PUC.
    for name in [
        "AmericaCommandCenter",
        "AmericaSupplyCenter",
        "AmericaWarFactory",
        "AmericaAirfield",
        "AmericaStrategyCenter",
        AMERICA_PARTICLE_CANNON_UPLINK,
    ] {
        let mut t = ThingTemplate::new(name);
        t.add_kind_of(KindOf::Structure).set_health(2000.0);
        if name.contains("Particle") {
            t.add_kind_of(KindOf::FSSuperweapon);
        }
        if name.contains("Command") {
            t.add_kind_of(KindOf::CommandCenter);
        }
        logic.definitions.templates.insert(name.into(), t);
    }

    // Cannot start Supply without CC.
    assert!(
        logic
            .create_object_under_construction(
                "AmericaSupplyCenter",
                Team::USA,
                glam::Vec3::new(0.0, 0.0, 0.0),
            )
            .ok()
            .flatten()
            .is_none()
    );
    let _ = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            glam::Vec3::new(-10.0, 0.0, 0.0),
        )
        .expect("cc");
    // Prove under-construction gate opens, then place completed tech buildings far apart.
    assert!(
        logic
            .create_object_under_construction(
                "AmericaSupplyCenter",
                Team::USA,
                glam::Vec3::new(100.0, 0.0, 0.0),
            )
            .ok()
            .flatten()
            .is_some()
    );
    let _ = logic
        .create_object(
            "AmericaSupplyCenter",
            Team::USA,
            glam::Vec3::new(200.0, 0.0, 0.0),
        )
        .expect("supply");

    // WarFactory needs supply.
    assert!(
        logic
            .create_object_under_construction(
                "AmericaWarFactory",
                Team::USA,
                glam::Vec3::new(300.0, 0.0, 0.0),
            )
            .ok()
            .flatten()
            .is_some()
    );
    let _ = logic
        .create_object(
            "AmericaWarFactory",
            Team::USA,
            glam::Vec3::new(400.0, 0.0, 0.0),
        )
        .expect("wf");

    // Strategy needs WF OR Airfield (or_chain residual).
    assert!(
        logic
            .create_object_under_construction(
                "AmericaStrategyCenter",
                Team::USA,
                glam::Vec3::new(500.0, 0.0, 0.0),
            )
            .ok()
            .flatten()
            .is_some()
    );
    let _ = logic
        .create_object(
            "AmericaStrategyCenter",
            Team::USA,
            glam::Vec3::new(600.0, 0.0, 0.0),
        )
        .expect("sc");

    // PUC needs Strategy.
    assert!(
        logic
            .create_object_under_construction(
                AMERICA_PARTICLE_CANNON_UPLINK,
                Team::USA,
                glam::Vec3::new(700.0, 0.0, 0.0),
            )
            .ok()
            .flatten()
            .is_some(),
        "full USA SW tech climb residual"
    );
}

#[test]
fn superweapon_structure_requires_tech_building_prereq() {
    use crate::game_logic::host_superweapon_kindof::{
        AMERICA_PARTICLE_CANNON_UPLINK, GLA_SCUD_STORM,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic.override_world_size(2000.0, 2000.0); // LegalBuild edge residual room
    // Shroud manager is process-global; these residuals are independent of
    // shroud, so pin fog off for deterministic parallel runs.
    logic.set_skirmish_rules(false, true, false, true, 1.0);

    for name in [
        AMERICA_PARTICLE_CANNON_UPLINK,
        "AmericaStrategyCenter",
        GLA_SCUD_STORM,
        "GLAPalace",
    ] {
        let mut t = ThingTemplate::new(name);
        t.add_kind_of(KindOf::Structure).set_health(2000.0);
        if name.contains("Particle") || name.contains("Scud") {
            t.add_kind_of(KindOf::FSSuperweapon);
        }
        logic.definitions.templates.insert(name.into(), t);
    }

    // Without Strategy Center: PUC construction blocked.
    assert!(
        logic
            .create_object_under_construction(
                AMERICA_PARTICLE_CANNON_UPLINK,
                Team::USA,
                glam::Vec3::ZERO,
            )
            .ok()
            .flatten()
            .is_none(),
        "PUC needs AmericaStrategyCenter"
    );
    // Place Strategy Center (fully built residual).
    let sc = logic
        .create_object(
            "AmericaStrategyCenter",
            Team::USA,
            glam::Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("strategy");
    assert!(logic.host_object(sc).unwrap().is_constructed());
    assert!(
        logic
            .create_object_under_construction(
                AMERICA_PARTICLE_CANNON_UPLINK,
                Team::USA,
                glam::Vec3::new(200.0, 0.0, 0.0),
            )
            .ok()
            .flatten()
            .is_some(),
        "PUC allowed with Strategy Center"
    );

    // Scud needs Palace; USA without Palace blocked.
    assert!(
        logic
            .create_object_under_construction(
                GLA_SCUD_STORM,
                Team::USA,
                glam::Vec3::new(300.0, 0.0, 0.0),
            )
            .ok()
            .flatten()
            .is_none()
    );
    let palace = logic
        .create_object("GLAPalace", Team::USA, glam::Vec3::new(400.0, 0.0, 0.0))
        .expect("palace");
    let _ = palace;
    assert!(
        logic
            .create_object_under_construction(
                GLA_SCUD_STORM,
                Team::USA,
                glam::Vec3::new(500.0, 0.0, 0.0),
            )
            .ok()
            .flatten()
            .is_some()
    );
}

#[test]
fn disabled_freezes_structure_superweapon_countdown() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::host_superweapon_kindof::AMERICA_PARTICLE_CANNON_UPLINK;
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);

    let mut t = ThingTemplate::new(AMERICA_PARTICLE_CANNON_UPLINK);
    t.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSSuperweapon)
        .add_kind_of(KindOf::Powered)
        .set_health(4000.0);
    // Retail PUC authors a SpecialPowerModule for the ParticleCannon strike
    // (structure-bound PublicTimer, no RequiredScience). C++ dispatch is
    // per-module (SpecialAbilityUpdate.cpp:284-288).
    t.powers.special_power_modules.push(sw_module_fixture(
        "ModuleTag_ParticleUplinkCannonSpecialPower",
        "SpecialPowerParticleUplinkCannon",
        SpecialPowerType::ParticleCannon,
        1_800,
        None,
        false,
    ));
    logic
        .definitions.templates
        .insert(AMERICA_PARTICLE_CANNON_UPLINK.into(), t);

    let puc = logic
        .create_object(
            AMERICA_PARTICLE_CANNON_UPLINK,
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("puc");
    // Start mid-recharge.
    if let Some(o) = logic.host_object_mut(puc) {
        o.template_mut().add_kind_of(KindOf::Powered);
        o.abilities.special_powers.cooldowns
            .insert(SpecialPowerType::ParticleCannon, 100.0);
        o.abilities.powers.special_power_cooldown_remaining = 100.0;
        o.set_special_power_ready(false);
        o.set_status_disabled_underpowered(false);
    }
    // Tick while enabled: countdown advances.
    if let Some(o) = logic.host_object_mut(puc) {
        let _ = o.tick_timers(
            10.0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        let rem = o
            .abilities.special_powers.cooldowns
            .get(&SpecialPowerType::ParticleCannon)
            .copied()
            .unwrap_or(0.0);
        assert!((rem - 90.0).abs() < 0.01, "advanced to {rem}");
    }
    // Disable (underpowered residual) → freeze.
    if let Some(o) = logic.host_object_mut(puc) {
        o.set_status_disabled_underpowered(true);
        let _ = o.tick_timers(
            50.0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        let rem = o
            .abilities.special_powers.cooldowns
            .get(&SpecialPowerType::ParticleCannon)
            .copied()
            .unwrap_or(0.0);
        assert!(
            (rem - 90.0).abs() < 0.01,
            "frozen at {rem} while disabled (C++ getReadyFrame residual)"
        );
    }
    // Re-enable → resume.
    if let Some(o) = logic.host_object_mut(puc) {
        o.set_status_disabled_underpowered(false);
        let _ = o.tick_timers(
            5.0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        let rem = o
            .abilities.special_powers.cooldowns
            .get(&SpecialPowerType::ParticleCannon)
            .copied()
            .unwrap_or(0.0);
        assert!((rem - 85.0).abs() < 0.01, "resumed to {rem}");
    }
}

#[test]
fn disabled_underpowered_blocks_structure_superweapon_fire() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::host_superweapon_kindof::AMERICA_PARTICLE_CANNON_UPLINK;
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);

    let mut t = ThingTemplate::new(AMERICA_PARTICLE_CANNON_UPLINK);
    t.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSSuperweapon)
        .add_kind_of(KindOf::Powered)
        .set_health(4000.0);
    // Retail PUC authors one SpecialPowerModule (PublicTimer, not
    // SharedNSync); the ready gate requires that module evidence
    // (C++ SpecialPowerModule.cpp:88-94 ctor arms the authored reload).
    let secs = crate::game_logic::host_special_power_enum::special_power_reload_seconds(
        &SpecialPowerType::ParticleCannon,
    )
    .expect("puc reload");
    t.powers.special_power_modules.push(sw_module_fixture(
        "ModuleTag_SuperweaponSpecialPower",
        "SpecialPowerParticleUplinkCannon",
        SpecialPowerType::ParticleCannon,
        (secs * 30.0).round() as u32,
        None,
        false,
    ));
    logic
        .definitions.templates
        .insert(AMERICA_PARTICLE_CANNON_UPLINK.into(), t);

    let puc = logic
        .create_object(
            AMERICA_PARTICLE_CANNON_UPLINK,
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("puc");
    // Express ready (skip full recharge for fire gate residual).
    if let Some(o) = logic.host_object_mut(puc) {
        o.abilities.special_powers.cooldowns
            .remove(&SpecialPowerType::ParticleCannon);
        o.abilities.powers.special_power_cooldown_remaining = 0.0;
        o.set_special_power_ready(true);
        o.template_mut().add_kind_of(KindOf::Powered);
        assert!(!o.is_disabled());
    }
    assert!(
        logic.is_special_power_ready_for(puc, &SpecialPowerType::ParticleCannon),
        "ready when powered"
    );

    // No power plants + PUC drain → underpowered after update.
    logic.update();
    {
        let o = logic.host_object(puc).expect("puc");
        assert!(
            o.status.disabled.underpowered,
            "PUC underpowered without plants"
        );
        assert!(o.is_disabled());
    }
    assert!(
        !logic.is_special_power_ready_for(puc, &SpecialPowerType::ParticleCannon),
        "C++ isDisabled blocks doSpecialPower residual"
    );
    assert!(
        !logic.consume_special_power_charge_for(puc, &SpecialPowerType::ParticleCannon),
        "consume blocked while disabled"
    );

    // Restore power plant residual → SW can fire again.
    let mut plant = ThingTemplate::new("AmericaColdFusionReactor");
    plant
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Powered);
    logic
        .definitions.templates
        .insert("AmericaColdFusionReactor".into(), plant);
    let plant_id = logic
        .create_object(
            "AmericaColdFusionReactor",
            Team::USA,
            glam::Vec3::new(50.0, 0.0, 0.0),
        )
        .expect("plant");
    if let Some(o) = logic.host_object_mut(plant_id) {
        o.work.production.power_provided = 20; // cover PUC 10 + plant self residual
        o.work.production.power_consumed = 0;
    }
    // Clear SW drain residual for margin, or keep and use 20.
    logic.update();
    {
        let o = logic.host_object(puc).expect("puc");
        assert!(!o.status.disabled.underpowered, "powered again after plant");
    }
    assert!(logic.is_special_power_ready_for(puc, &SpecialPowerType::ParticleCannon));
}

#[test]
fn structure_superweapon_creation_starts_full_recharge() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::host_special_power_enum::special_power_reload_seconds;
    use crate::game_logic::host_superweapon_kindof::{
        AMERICA_PARTICLE_CANNON_UPLINK, CHINA_NUCLEAR_MISSILE_LAUNCHER, GLA_SCUD_STORM,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic.override_world_size(2000.0, 2000.0);
    // Shroud manager is process-global; pin fog off for deterministic runs.
    logic.set_skirmish_rules(false, true, false, true, 1.0);

    for name in [
        AMERICA_PARTICLE_CANNON_UPLINK,
        GLA_SCUD_STORM,
        CHINA_NUCLEAR_MISSILE_LAUNCHER,
        "GLAPalace",
        "AmericaStrategyCenter",
        "ChinaPropagandaCenter",
    ] {
        let mut t = ThingTemplate::new(name);
        t.add_kind_of(KindOf::Structure).set_health(4000.0);
        if name.contains("Particle") || name.contains("Scud") || name.contains("Nuclear") {
            t.add_kind_of(KindOf::FSSuperweapon);
        }
        logic.definitions.templates.insert(name.into(), t);
    }
    // Tech prereq residual buildings (fully built).
    let _ = logic.create_object("GLAPalace", Team::USA, glam::Vec3::new(-50.0, 0.0, 0.0));
    // Retail SW structures author one SpecialPowerModule each (PublicTimer,
    // not SharedNSync): the C++ SpecialPowerModule ctor (SpecialPowerModule.cpp:88-94)
    // arms authored ReloadTime at creation (pre-built) or at construction completion.
    let sw_modules = [
        (
            AMERICA_PARTICLE_CANNON_UPLINK,
            SpecialPowerType::ParticleCannon,
            "SpecialPowerParticleUplinkCannon",
        ),
        (
            GLA_SCUD_STORM,
            SpecialPowerType::ScudStorm,
            "SpecialPowerScudStorm",
        ),
        (
            CHINA_NUCLEAR_MISSILE_LAUNCHER,
            SpecialPowerType::NuclearMissile,
            "SpecialPowerNuclearMissile",
        ),
    ];
    for (name, power, template) in sw_modules {
        let secs = special_power_reload_seconds(&power).expect("sw reload");
        let t = logic.definitions.templates.get_mut(name).unwrap();
        t.powers.special_power_modules.push(sw_module_fixture(
            "ModuleTag_SuperweaponSpecialPower",
            template,
            power,
            (secs * 30.0).round() as u32,
            None,
            false,
        ));
    }

    let puc = logic
        .create_object(
            AMERICA_PARTICLE_CANNON_UPLINK,
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("puc");
    let expected =
        special_power_reload_seconds(&SpecialPowerType::ParticleCannon).expect("puc reload");
    {
        let o = logic.host_object(puc).expect("puc obj");
        assert!(
            !o.is_special_power_ready(&SpecialPowerType::ParticleCannon),
            "PUC must start recharging, not ready-now"
        );
        let rem = o.special_power_countdown_seconds(&SpecialPowerType::ParticleCannon);
        assert!(
            (rem - expected).abs() < 0.01,
            "PUC reload {rem} vs expected {expected}"
        );
    }

    // Construction-complete path (dozer residual).
    let scud_uc = logic
        .create_object_under_construction(
            GLA_SCUD_STORM,
            Team::USA,
            glam::Vec3::new(50.0, 0.0, 0.0),
        )
        .expect("scud uc").expect("ObjectId");
    {
        let o = logic.host_object(scud_uc).expect("scud");
        // Under construction: not yet recharging (or ready default).
        assert!(
            o.is_special_power_ready(&SpecialPowerType::ScudStorm)
                || o.special_power_countdown_seconds(&SpecialPowerType::ScudStorm)
                    <= 0.0
        );
    }
    // Finish construction.
    if let Some(o) = logic.host_object_mut(scud_uc) {
        o.work.construction.percent = 1.0;
        o.set_status_under_construction(false);
    }
    logic.notify_structure_construction_complete(scud_uc).unwrap();
    let scud_cd = special_power_reload_seconds(&SpecialPowerType::ScudStorm).unwrap();
    {
        let o = logic.host_object(scud_uc).expect("scud done");
        assert!(!o.is_special_power_ready(&SpecialPowerType::ScudStorm));
        let rem = o.special_power_countdown_seconds(&SpecialPowerType::ScudStorm);
        assert!((rem - scud_cd).abs() < 0.01, "scud {rem} vs {scud_cd}");
    }

    let nuke = logic
        .create_object(
            CHINA_NUCLEAR_MISSILE_LAUNCHER,
            Team::USA,
            glam::Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("nuke");
    let nuke_cd = special_power_reload_seconds(&SpecialPowerType::NuclearMissile).unwrap();
    {
        let o = logic.host_object(nuke).unwrap();
        assert!(!o.is_special_power_ready(&SpecialPowerType::NuclearMissile));
        let rem = o.special_power_countdown_seconds(&SpecialPowerType::NuclearMissile);
        assert!((rem - nuke_cd).abs() < 0.01);
    }
}

#[test]
fn superweapon_energy_production_drains_team_power() {
    use crate::game_logic::host_superweapon_kindof::{
        AMERICA_PARTICLE_CANNON_UPLINK, CHINA_NUCLEAR_MISSILE_LAUNCHER, GLA_SCUD_STORM,
        SUPERWEAPON_ENERGY_DRAIN,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    // Power plant residual so team has production.
    let mut plant = ThingTemplate::new("AmericaColdFusionReactor");
    plant
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Powered);
    logic
        .definitions.templates
        .insert("AmericaColdFusionReactor".into(), plant);
    let plant_id = logic
        .create_object(
            "AmericaColdFusionReactor",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("plant");
    if let Some(o) = logic.host_object_mut(plant_id) {
        // Explicit plant (BuildingType::PowerPlant default is also 10).
        o.work.production.power_provided = 10;
        o.work.production.power_consumed = 0;
    }

    for name in [
        AMERICA_PARTICLE_CANNON_UPLINK,
        CHINA_NUCLEAR_MISSILE_LAUNCHER,
        GLA_SCUD_STORM,
    ] {
        let mut t = ThingTemplate::new(name);
        t.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::FSSuperweapon);
        if name != GLA_SCUD_STORM {
            t.add_kind_of(KindOf::Powered);
        }
        logic.definitions.templates.insert(name.into(), t);
    }

    let puc = logic
        .create_object(
            AMERICA_PARTICLE_CANNON_UPLINK,
            Team::USA,
            glam::Vec3::new(50.0, 0.0, 0.0),
        )
        .expect("puc");
    {
        let o = logic.host_object(puc).expect("puc obj");
        assert_eq!(o.work.production.power_provided, 0, "PUC does not produce");
        assert_eq!(
            o.work.production.power_consumed,
            SUPERWEAPON_ENERGY_DRAIN.abs(),
            "PUC EnergyProduction -10 residual"
        );
    }
    let scud = logic
        .create_object(GLA_SCUD_STORM, Team::USA, glam::Vec3::new(100.0, 0.0, 0.0))
        .expect("scud");
    {
        let o = logic.host_object(scud).expect("scud obj");
        assert_eq!(o.work.production.power_provided, 0);
        assert_eq!(o.work.production.power_consumed, 0, "Scud Storm unpowered residual");
    }
    let nuke = logic
        .create_object(
            CHINA_NUCLEAR_MISSILE_LAUNCHER,
            Team::USA,
            glam::Vec3::new(150.0, 0.0, 0.0),
        )
        .expect("nuke");
    {
        let o = logic.host_object(nuke).expect("nuke obj");
        assert_eq!(o.work.production.power_consumed, SUPERWEAPON_ENERGY_DRAIN.abs());
    }

    // Tick resources to recompute team power.
    logic.update();
    let player = logic
        .get_players()
        .values()
        .find(|p| p.team == Team::USA)
        .expect("usa");
    // plant 10 - PUC 10 - Nuke 10 - Scud 0 = -10 available
    assert_eq!(player.power_produced, 10);
    assert_eq!(player.power_consumed, 20);
    assert_eq!(player.power_available, -10);
}

#[test]
fn superweapon_max_simultaneous_blocks_second_when_limited() {
    use crate::game_logic::host_superweapon_kindof::{
        AMERICA_PARTICLE_CANNON_UPLINK, GLA_SCUD_STORM,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic.override_world_size(2000.0, 2000.0); // LegalBuild edge residual room
    logic.set_skirmish_rules(false, true, true, true, 1.0); // fog off; limit_superweapons=true

    let mut puc = ThingTemplate::new(AMERICA_PARTICLE_CANNON_UPLINK);
    puc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSSuperweapon)
        .set_health(4000.0);
    logic
        .definitions.templates
        .insert(AMERICA_PARTICLE_CANNON_UPLINK.into(), puc);
    let mut scud = ThingTemplate::new(GLA_SCUD_STORM);
    scud.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSSuperweapon)
        .set_health(4000.0);
    logic.definitions.templates.insert(GLA_SCUD_STORM.into(), scud);
    // Tech prereqs residual for construction start gate.
    for tech in ["AmericaStrategyCenter", "GLAPalace"] {
        let mut t = ThingTemplate::new(tech);
        t.add_kind_of(KindOf::Structure).set_health(2000.0);
        logic.definitions.templates.insert(tech.into(), t);
    }
    let _ = logic.create_object(
        "AmericaStrategyCenter",
        Team::USA,
        glam::Vec3::new(-400.0, 0.0, 0.0),
    );
    let _ = logic.create_object("GLAPalace", Team::USA, glam::Vec3::new(-300.0, 0.0, 0.0));

    let first = logic
        .create_object_under_construction(
            AMERICA_PARTICLE_CANNON_UPLINK,
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("first SW").expect("ObjectId");
    assert!(logic.host_object(first).is_some());
    // Second SW of any Superweapon link key blocked.
    // C++ construct refuses by returning NULL, not an engine error.
    assert!(
        matches!(
            logic.create_object_under_construction(
                AMERICA_PARTICLE_CANNON_UPLINK,
                Team::USA,
                glam::Vec3::new(450.0, 0.0, 0.0),
            ),
            Ok(None)
        ),
        "second PUC blocked"
    );
    assert!(
        matches!(
            logic.create_object_under_construction(
                GLA_SCUD_STORM,
                Team::USA,
                glam::Vec3::new(300.0, 0.0, 0.0),
            ),
            Ok(None)
        ),
        "Scud also counts as Superweapon link key residual"
    );
    // Unlimited when rule off.
    logic.set_skirmish_rules(false, true, false, true, 1.0);
    assert!(matches!(
        logic.create_object_under_construction(
            AMERICA_PARTICLE_CANNON_UPLINK,
            Team::USA,
            glam::Vec3::new(150.0, 0.0, 0.0),
        ),
        Ok(Some(_))
    ));
    // Other team still free under limit.
    logic.set_skirmish_rules(false, true, true, true, 1.0);
    ensure_test_player_for_team(&mut logic, Team::China);
    let _ = logic.create_object(
        "AmericaStrategyCenter",
        Team::China,
        glam::Vec3::new(600.0, 0.0, 0.0),
    );
    assert!(
        logic
            .create_object_under_construction(
                AMERICA_PARTICLE_CANNON_UPLINK,
                Team::China,
                glam::Vec3::new(700.0, 0.0, 0.0),
            )
            .is_ok()
    );
}
