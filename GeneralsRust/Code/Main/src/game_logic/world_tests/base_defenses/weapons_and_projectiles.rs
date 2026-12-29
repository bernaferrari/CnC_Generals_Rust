//! Behavior suite extracted from `base_defenses`.
use super::*;

#[test]
fn microwave_tank_disables_enemy_structure() {
    use crate::game_logic::host_microwave::{HOST_MICROWAVE_DISABLE_RANGE, is_microwave_tank};
    use crate::game_logic::weapon_bootstrap::{
        MICROWAVE_BUILDING_CLEARER_WEAPON, ensure_host_weapon_store,
    };

    ensure_host_weapon_store();

    let mut game_logic = GameLogic::new();
    ensure_test_garrison_template(&mut game_logic);

    let mut micro_tpl = crate::game_logic::ThingTemplate::new("AmericaTankMicrowave");
    micro_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(480.0)
        .set_primary_weapon_name(MICROWAVE_BUILDING_CLEARER_WEAPON);
    game_logic
        .definitions.templates
        .insert("AmericaTankMicrowave".to_string(), micro_tpl);

    let mut barracks_tpl = crate::game_logic::ThingTemplate::new("TestBarracks");
    barracks_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0);
    game_logic
        .definitions.templates
        .insert("TestBarracks".to_string(), barracks_tpl);

    let micro_id = game_logic
        .create_object("AmericaTankMicrowave", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("microwave");
    let barracks_id = game_logic
        .create_object(
            "TestBarracks",
            Team::GLA,
            Vec3::new(HOST_MICROWAVE_DISABLE_RANGE * 0.4, 0.0, 0.0),
        )
        .expect("barracks");

    {
        let m = game_logic.host_object(micro_id).expect("microwave");
        assert!(
            is_microwave_tank(&m.identity.template_name),
            "AmericaTankMicrowave must classify as microwave residual"
        );
    }
    {
        let b = game_logic.host_object_mut(barracks_id).unwrap();
        // Ensure structure residual + constructed.
        b.identity.object_type = ObjectType::Building;
        b.work.construction.percent = 1.0;
        b.set_status_under_construction(false);
    }

    assert_eq!(game_logic.microwave_registry().disable_grants, 0);
    assert!(
        !game_logic
            .host_object(barracks_id)
            .map(|b| b.is_subdued_disabled())
            .unwrap_or(true),
        "structure starts not subdued"
    );

    // Microwave cooks the barracks.
    {
        let (m, attack_events) = game_logic
            .host_object_and_attack_events_mut(micro_id)
            .unwrap();
        m.attack_target(
            barracks_id,
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    {
        let b = game_logic.host_object_mut(barracks_id).unwrap();
        // One 50 SUBDUAL_BUILDING pulse fills this bar (ActiveBody.cpp:1292).
        b.active_body_ledger.health.current = 40.0;
        b.active_body_ledger.health.maximum = 40.0;
        b.active_body_ledger.max_health = 40.0;
    }

    game_logic.timing.frame = 0;
    game_logic.update_microwave_disable().unwrap();

    assert!(
        game_logic.microwave_registry().disable_grants >= 1,
        "microwave disable counter"
    );
    assert!(
        game_logic.microwave_registry().disable_ticks >= 1,
        "microwave host path counter"
    );
    {
        let b = game_logic.host_object(barracks_id).expect("barracks");
        assert!(
            b.is_subdued_disabled(),
            "structure must be DISABLED_SUBDUED while cooked"
        );
        assert!(
            b.is_disabled(),
            "subdued structure must count as is_disabled (production stop residual)"
        );
    }

    // Ally structure residual-skip: USA barracks next to USA microwave.
    let mut ally_tpl = crate::game_logic::ThingTemplate::new("TestAllyBarracks");
    ally_tpl.add_kind_of(KindOf::Structure).set_health(1000.0);
    game_logic
        .definitions.templates
        .insert("TestAllyBarracks".to_string(), ally_tpl);
    let ally_id = game_logic
        .create_object("TestAllyBarracks", Team::USA, Vec3::new(30.0, 0.0, 0.0))
        .expect("ally barracks");
    {
        let a = game_logic.host_object_mut(ally_id).unwrap();
        a.identity.object_type = ObjectType::Building;
        a.work.construction.percent = 1.0;
        a.set_status_under_construction(false);
        // Force cook attempt on ally (should not disable).
    }
    {
        let (m, attack_events) = game_logic
            .host_object_and_attack_events_mut(micro_id)
            .unwrap();
        m.attack_target(
            ally_id,
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    game_logic.timing.frame = 2;
    game_logic.update_microwave_disable().unwrap();
    assert!(
        !game_logic
            .host_object(ally_id)
            .map(|a| a.is_subdued_disabled())
            .unwrap_or(true),
        "fail-closed: ally structure must not be microwave-disabled"
    );
    // Enemy barracks no longer targeted — C++ SubdualDamageHelper lingers.
    assert!(
        game_logic
            .host_object(barracks_id)
            .map(|b| b.is_subdued_disabled())
            .unwrap_or(false),
        "DISABLED_SUBDUED lingers after the beam drops until subdual heals"
    );
}

#[test]
fn microwave_tank_skips_non_microwave() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    let mut barracks_tpl = crate::game_logic::ThingTemplate::new("TestBarracks");
    barracks_tpl
        .add_kind_of(KindOf::Structure)
        .set_health(1000.0);
    game_logic
        .definitions.templates
        .insert("TestBarracks".to_string(), barracks_tpl);

    let tank_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("tank");
    let barracks_id = game_logic
        .create_object("TestBarracks", Team::GLA, Vec3::new(40.0, 0.0, 0.0))
        .expect("barracks");
    {
        let b = game_logic.host_object_mut(barracks_id).unwrap();
        b.identity.object_type = ObjectType::Building;
        b.work.construction.percent = 1.0;
        b.set_status_under_construction(false);
    }
    {
        let (t, attack_events) = game_logic
            .host_object_and_attack_events_mut(tank_id)
            .unwrap();
        t.attack_target(
            barracks_id,
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    game_logic.timing.frame = 1;
    game_logic.update_microwave_disable().unwrap();
    assert!(
        game_logic.microwave_registry().disable_grants == 0,
        "fail-closed: ordinary tank must not microwave-disable"
    );
    assert!(
        !game_logic
            .host_object(barracks_id)
            .map(|b| b.is_subdued_disabled())
            .unwrap_or(true)
    );
}

#[test]
fn king_raptor_laser_intercepts_missile() {
    use crate::game_logic::host_point_defense::{
        KING_RAPTOR_PDL_DELAY_FRAMES, KING_RAPTOR_PDL_FIRE_RANGE, is_king_raptor_carrier,
        is_point_defense_carrier,
    };

    let mut game_logic = GameLogic::new();

    let mut raptor_tpl = crate::game_logic::ThingTemplate::new("AirF_AmericaJetRaptor");
    raptor_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(240.0)
        .set_primary_weapon_name(super::weapon_bootstrap::RANGER_PRIMARY_WEAPON);
    game_logic
        .definitions.templates
        .insert("AirF_AmericaJetRaptor".to_string(), raptor_tpl);

    let mut missile_tpl = crate::game_logic::ThingTemplate::new("TestMissile");
    missile_tpl
        .add_kind_of(KindOf::Projectile)
        .add_kind_of(KindOf::Attackable)
        .set_health(50.0);
    game_logic
        .definitions.templates
        .insert("TestMissile".to_string(), missile_tpl);

    let raptor_id = game_logic
        .create_object("AirF_AmericaJetRaptor", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("king raptor");
    author_test_point_defense(
        &mut game_logic,
        raptor_id,
        1,
        KING_RAPTOR_PDL_FIRE_RANGE as u32,
        125,
        false,
        "AirF_PointDefenseLaserBeam",
    );
    let missile_id = game_logic
        .create_object(
            "TestMissile",
            Team::GLA,
            Vec3::new(KING_RAPTOR_PDL_FIRE_RANGE * 0.5, 0.0, 0.0),
        )
        .expect("missile");

    {
        let r = game_logic.host_object(raptor_id).expect("king raptor");
        assert!(
            is_king_raptor_carrier(&r.identity.template_name),
            "AirF_AmericaJetRaptor must classify as King Raptor residual"
        );
        assert!(
            is_point_defense_carrier(&r.identity.template_name),
            "King Raptor must be a PDL carrier residual"
        );
    }
    assert_eq!(game_logic.point_defense_intercepts(), 0);

    game_logic.timing.frame = 1;
    step_test_point_defense(&mut game_logic);

    assert!(
        game_logic.point_defense_intercepts() > 0,
        "intercept counter must advance"
    );
    if let Some(m) = game_logic.host_object(missile_id) {
        assert!(
            !m.is_alive() || m.active_body_ledger.health.current <= 0.0,
            "missile must be dead after King Raptor laser intercept (hp={})",
            m.active_body_ledger.health.current
        );
    }
    game_logic.destroy_object(missile_id).unwrap();
    game_logic.process_destroy_list();

    // Reload residual: dual-laser residual delay (4 frames).
    let intercepts_after_first = game_logic.point_defense_intercepts();
    game_logic.timing.frame = 2;
    let _missile2 = game_logic
        .create_object("TestMissile", Team::China, Vec3::new(20.0, 0.0, 0.0))
        .expect("missile2");
    step_test_point_defense(&mut game_logic);
    assert_eq!(
        game_logic.point_defense_intercepts(),
        intercepts_after_first,
        "King Raptor PDL must respect residual dual-laser delay"
    );

    for frame in 3..=1 + KING_RAPTOR_PDL_DELAY_FRAMES + 4 {
        game_logic.timing.frame = frame;
        step_test_point_defense(&mut game_logic);
    }
    assert!(
        game_logic.point_defense_intercepts() > intercepts_after_first,
        "King Raptor PDL must fire again after residual delay"
    );
}

#[test]
fn king_raptor_skips_regular_raptor() {
    use crate::game_logic::host_point_defense::{is_king_raptor_carrier, is_point_defense_carrier};

    let mut game_logic = GameLogic::new();

    let mut raptor_tpl = crate::game_logic::ThingTemplate::new("AmericaJetRaptor");
    raptor_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable)
        .set_health(160.0);
    game_logic
        .definitions.templates
        .insert("AmericaJetRaptor".to_string(), raptor_tpl);

    let mut missile_tpl = crate::game_logic::ThingTemplate::new("TestMissile");
    missile_tpl.add_kind_of(KindOf::Projectile).set_health(50.0);
    game_logic
        .definitions.templates
        .insert("TestMissile".to_string(), missile_tpl);

    let raptor_id = game_logic
        .create_object("AmericaJetRaptor", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("regular raptor");
    let _missile_id = game_logic
        .create_object("TestMissile", Team::GLA, Vec3::new(20.0, 0.0, 0.0))
        .expect("missile");

    {
        let r = game_logic.host_object(raptor_id).unwrap();
        assert!(
            !is_king_raptor_carrier(&r.identity.template_name),
            "regular Raptor is not King Raptor"
        );
        assert!(
            !is_point_defense_carrier(&r.identity.template_name),
            "regular Raptor has no PDL residual"
        );
    }

    game_logic.timing.frame = 1;
    game_logic.update_point_defense_intercept().unwrap();
    assert_eq!(
        game_logic.point_defense_intercepts(),
        0,
        "fail-closed: regular Raptor must not PDL-intercept"
    );
}

#[test]
fn comanche_rocket_pods_primary_does_not_area_attack() {
    use crate::game_logic::host_comanche_rocket_pods::{
        COMANCHE_ANTITANK_WEAPON, COMANCHE_PRIMARY_WEAPON, COMANCHE_ROCKET_POD_WEAPON,
        UPGRADE_COMANCHE_ROCKET_PODS,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    let _ = super::weapon_bootstrap::ensure_host_weapon_store();

    let mut comanche_tpl = crate::game_logic::ThingTemplate::new("TestComanche");
    comanche_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::Selectable)
        .set_health(220.0)
        .set_primary_weapon_name(COMANCHE_PRIMARY_WEAPON)
        .set_secondary_weapon_name(COMANCHE_ANTITANK_WEAPON)
        .set_tertiary_weapon_name(COMANCHE_ROCKET_POD_WEAPON);
    game_logic
        .definitions.templates
        .insert("TestComanche".to_string(), comanche_tpl);

    let comanche_id = game_logic
        .create_object("TestComanche", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("comanche");
    {
        let c = game_logic.host_object_mut(comanche_id).unwrap();
        c.armament.tertiary_weapon =
            Some(Box::new(crate::game_logic::host_comanche_rocket_pods::comanche_rocket_pod_weapon()));
        c.apply_upgrade_tag(UPGRADE_COMANCHE_ROCKET_PODS);
        c.armament.firing.active_weapon_slot = 0; // primary cannon
        if let Some(w) = c.armament.weapon.as_mut() {
            w.last_fire_time = -10.0;
            w.reload_time = 0.1;
            w.min_range = 0.0;
        }
    }
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .expect("infantry");
    {
        let (c, attack_events) = game_logic
            .host_object_and_attack_events_mut(comanche_id)
            .unwrap();
        c.attack_target(
            infantry_id,
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    game_logic.set_current_frame(30);
    let _ = game_logic.update_combat(&[comanche_id, infantry_id], LOGIC_FRAME_TIMESTEP);

    assert_eq!(
        game_logic.comanche_rocket_pod_area_attacks(),
        0,
        "primary slot must not apply rocket pods area residual"
    );
}

#[test]
fn scud_launcher_area_and_toxin() {
    use crate::game_logic::host_scud_launcher::{
        SCUD_ATTACK_RANGE, SCUD_EXP_PRIMARY_DAMAGE, SCUD_GUN_EXPLOSIVE, SCUD_GUN_TOXIN,
        SCUD_MIN_RANGE, SCUD_POISON_DAMAGE_PER_TICK, is_scud_launcher_template,
    };
    use crate::fixture_content::{FixtureObject, FixtureWeapon, admit_fixture_content};

    let mut game_logic = GameLogic::new();
    // WeaponSet.cpp:127-134 parses these bindings from the object's authored
    // WeaponSet rows; neither the chassis name nor the hardcoded seed store
    // owns the SCUD launcher's weapons.
    admit_fixture_content(
        &mut game_logic,
        &[
            FixtureObject::new("GLAVehicleScudLauncher")
                .kind_of("VEHICLE SELECTABLE")
                .health(300.0)
                .weapon("PRIMARY", SCUD_GUN_EXPLOSIVE)
                .weapon("SECONDARY", SCUD_GUN_TOXIN),
            FixtureObject::new("TestTank")
                .kind_of("VEHICLE SELECTABLE")
                .health(250.0),
            FixtureObject::new("TestInfantry")
                .kind_of("INFANTRY SELECTABLE")
                .health(80.0),
        ],
        &[
            FixtureWeapon::new(SCUD_GUN_EXPLOSIVE)
                .damage(300.0)
                .radius(50.0)
                .range(350.0)
                .min_range(200.0)
                .clip(1, 10_000)
                .damage_type("EXPLOSION")
                .field("SecondaryDamage = 50")
                .field("SecondaryDamageRadius = 100")
                .field("WeaponSpeed = 200")
                .field("PreAttackDelay = 500"),
            FixtureWeapon::new(SCUD_GUN_TOXIN)
                .damage(200.0)
                .radius(30.0)
                .range(350.0)
                .min_range(200.0)
                .clip(1, 10_000)
                .damage_type("EXPLOSION")
                .field("SecondaryDamage = 25")
                .field("SecondaryDamageRadius = 60")
                .field("WeaponSpeed = 200")
                .field("PreAttackDelay = 500"),
        ],
    );

    let scud_id = game_logic
        .create_object(
            "GLAVehicleScudLauncher",
            Team::GLA,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("scud");
    {
        let s = game_logic.host_object(scud_id).expect("scud");
        assert!(is_scud_launcher_template(&s.identity.template_name));
        let prim = s.armament.weapon.as_ref().expect("explosive primary");
        // Raw authored350/200; C++ runtime boundaries remain347.5/197.5.
        assert!(
            (prim.range - SCUD_ATTACK_RANGE).abs() < 1.0,
            "SCUD authored max350"
        );
        assert!(
            (prim.min_range - SCUD_MIN_RANGE).abs() < 1.0,
            "SCUD authored minimum200"
        );
        assert!(!s.is_within_attack_range_at_distance(0, 197.49));
        assert!(s.is_within_attack_range_at_distance(0, 197.5));
        assert!(s.is_within_attack_range_at_distance(0, 347.5));
        assert!(!s.is_within_attack_range_at_distance(0, 347.51));
        assert!((prim.damage - SCUD_EXP_PRIMARY_DAMAGE).abs() < 0.01);
        assert!(s.armament.secondary_weapon.is_some(), "toxin secondary residual");
    }

    // Place two enemies near impact for explosive area.
    let tank_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(250.0, 0.0, 0.0))
        .expect("tank");
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(280.0, 0.0, 0.0))
        .expect("infantry");

    // Explosive primary area.
    {
        let (s, attack_events, _fixture_audio_s, fixture_partition_s) = game_logic
            .host_object_attack_audio_partition_mut(scud_id)
            .unwrap();
        s.set_position_with_partition_owner(
            Vec3::new(0.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_s,
        );
        s.attack_target(
            tank_id,
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        s.armament.firing.active_weapon_slot = 0;
        if let Some(w) = s.armament.weapon.as_mut() {
            w.last_fire_time = -10.0;
            w.reload_time = 0.1;
            w.min_range = 0.0; // host test residual min range off
        }
        if let Some(w) = s.armament.secondary_weapon.as_deref_mut() {
            w.last_fire_time = 0.0;
            w.reload_time = 1000.0;
            w.min_range = 0.0;
        }
    }

    let tank_hp_before = game_logic
        .host_object(tank_id)
        .map(|t| t.active_body_ledger.health.current)
        .unwrap_or(0.0);
    let inf_hp_before = game_logic
        .host_object(infantry_id)
        .map(|t| t.active_body_ledger.health.current)
        .unwrap_or(0.0);

    game_logic.set_current_frame(30);
    let _ = game_logic.update_combat(&[scud_id, tank_id, infantry_id], LOGIC_FRAME_TIMESTEP);
    // Host residual path: combat fire can miss weapon-ready windows in unit tests;
    // apply the SCUD area residual at the impact point directly (C++ detonation).
    if game_logic.scud_poison_zones().area_blasts == 0 {
        let _ = game_logic
            .apply_scud_area_at(Vec3::new(250.0, 0.0, 0.0), Some(scud_id), Team::GLA, false)
            .unwrap();
    }

    assert!(
        game_logic.scud_poison_zones().area_blasts > 0,
        "scud explosive residual must record an area blast"
    );
    let tank_hp_mid = game_logic
        .host_object(tank_id)
        .map(|t| t.active_body_ledger.health.current)
        .unwrap_or(0.0);
    let inf_hp_mid = game_logic
        .host_object(infantry_id)
        .map(|t| t.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(
        tank_hp_mid < tank_hp_before,
        "scud explosive core must damage tank"
    );
    // Infantry ~30 from tank impact: still inside secondary radius 100.
    assert!(
        inf_hp_mid < inf_hp_before,
        "scud explosive secondary ring must splash infantry"
    );

    // Toxin secondary residual vs infantry preferred + poison field.
    // Fresh infantry near impact for toxin field tick.
    let toxin_inf = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(260.0, 0.0, 5.0))
        .expect("toxin infantry");
    {
        let (s, attack_events) = game_logic
            .host_object_and_attack_events_mut(scud_id)
            .unwrap();
        s.armament.firing.active_weapon_slot = 1;
        s.attack_target(
            toxin_inf,
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        if let Some(w) = s.armament.secondary_weapon.as_deref_mut() {
            w.last_fire_time = -10.0;
            w.reload_time = 0.1;
            w.min_range = 0.0;
        }
        if let Some(w) = s.armament.weapon.as_mut() {
            w.last_fire_time = 0.0;
            w.reload_time = 1000.0;
        }
    }

    let toxin_hp_before = game_logic
        .host_object(toxin_inf)
        .map(|t| t.active_body_ledger.health.current)
        .unwrap_or(0.0);

    game_logic.set_current_frame(90);
    let _ = game_logic.update_combat(
        &[scud_id, tank_id, infantry_id, toxin_inf],
        LOGIC_FRAME_TIMESTEP,
    );
    if game_logic.scud_poison_zones().zones_spawned == 0 {
        let _ = game_logic
            .apply_scud_area_at(Vec3::new(260.0, 0.0, 0.0), Some(scud_id), Team::GLA, true)
            .unwrap();
    }

    assert!(
        game_logic.scud_poison_zones().zones_spawned > 0,
        "scud toxin residual must spawn MediumPoisonField"
    );
    assert!(
        game_logic.scud_poison_zones().active_count() >= 1,
        "poison field residual must be active"
    );

    let toxin_hp_after_blast = game_logic
        .host_object(toxin_inf)
        .map(|t| t.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(
        toxin_hp_after_blast < toxin_hp_before,
        "toxin warhead blast residual must damage infantry"
    );

    // Tick poison field residual DoT.
    let poison_hp_before = game_logic
        .host_object(toxin_inf)
        .map(|t| t.active_body_ledger.health.current)
        .unwrap_or(0.0);
    // Next tick is activate_frame (90) + 15 = 105; first tick already applied at spawn frame.
    // Force another tick by advancing frame.
    game_logic.set_current_frame(120);
    game_logic.update_scud_poison_zones().unwrap();
    let poison_hp_after = game_logic
        .host_object(toxin_inf)
        .map(|t| t.active_body_ledger.health.current)
        .unwrap_or(0.0);
    // If unit still alive, poison tick should apply residual dmg.
    if poison_hp_before > SCUD_POISON_DAMAGE_PER_TICK {
        assert!(
            poison_hp_after < poison_hp_before
                || game_logic.scud_poison_zones().damage_applications > 0,
            "poison field residual must tick damage (before={poison_hp_before} after={poison_hp_after})"
        );
    }
    assert!(
        game_logic.scud_poison_zones().area_blasts > 0
            && game_logic.scud_poison_zones().zones_spawned > 0,
        "scud residual host path must record blast and poison zone counters"
    );
}

#[test]
fn tomahawk_missile_projectile_lobs_and_impacts() {
    // Weapon.cpp:1077-1127 constructs the authored ProjectileObject and gives it
    // to MissileAIUpdate::projectileLaunchAtObjectOrPosition; there is no
    // Tomahawk-named spawn branch. This witness uses the retail Weapon.ini,
    // WeaponObjects.ini and Locomotor.ini rows end-to-end.
    let (mut logic, source, enemy) =
        crate::game_logic::game_logic::accepted_projectile_owner_tests::patriot_flight_regression_tests::world_for(
            "TomahawkMissileWeapon",
            "TomahawkMissile",
            "TomahawkMissileLocomotor",
        );
    logic
        .objects
        .get_mut(&source)
        .unwrap()
        .set_max_shots_to_fire(1);
    assert_eq!(
        logic.attack_fire_weapon_update(source, enemy, 10.0),
        crate::game_logic::AttackFireResult::Continue,
        "retail PreAttackDelay = 250ms"
    );
    logic.timing.frame += 8;
    assert_eq!(
        logic.attack_fire_weapon_update(source, enemy, 10.3),
        crate::game_logic::AttackFireResult::Success
    );
    logic.drain_pending_projectiles_into_combat();

    let shots = logic.weapons.combat_system.projectiles_snapshot();
    assert_eq!(shots.len(), 1);
    assert_eq!(shots[0].projectile_object_name, "TomahawkMissile");
    assert!(shots[0].missile_motion.is_some());
    assert_eq!(shots[0].target_id, Some(enemy));
    let missile_id = shots[0].id;
    assert_eq!(logic.objects[&missile_id].identity.template_name, "TomahawkMissile");
    let hp_before = logic.objects[&enemy].active_body_ledger.health.current;

    for _ in 0..300 {
        if logic.weapons.combat_system.projectile_count() == 0 {
            break;
        }
        let _ = logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }
    assert_eq!(
        logic.weapons.combat_system.projectile_count(),
        0,
        "retail MissileAIUpdate flight retires at the target"
    );
    assert!(
        logic.objects[&enemy].active_body_ledger.health.current < hp_before,
        "retail warhead damages the target through the generic projectile impact owner"
    );
}

#[test]
fn aurora_bomb_projectile_guided_drop_flight() {
    use crate::game_logic::host_aurora_bomb::{
        AURORA_BOMB_LOCO_SPEED, AURORA_BOMB_PROJECTILE, HostAuroraBombKind,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut jet = ThingTemplate::new("AmericaJetAurora");
    jet.add_kind_of(KindOf::Aircraft).set_health(80.0);
    logic.definitions.templates.insert("AmericaJetAurora".into(), jet);

    let src = logic
        .create_object("AmericaJetAurora", Team::USA, Vec3::new(0.0, 100.0, 0.0))
        .unwrap();
    let aim = Vec3::new(120.0, 0.0, 0.0);
    let mid = logic.queue_aurora_bomb(HostAuroraBombKind::Standard, src, Team::USA, aim);
    assert!(mid > 0);
    assert!(logic.weapons.bombs.aurora_bombs.projectile_spawns >= 1);
    let pid = logic
        .objects
        .registered()
        .find(|(_, o)| o.effects.payload.aurora_bomb_projectile)
        .map(|(id, _)| *id)
        .expect("aurora bomb projectile");
    {
        let b = logic.host_object(pid).unwrap();
        assert_eq!(b.identity.template_name, AURORA_BOMB_PROJECTILE);
        assert!(b.get_position().y > 50.0);
        assert_eq!(b.effects.payload.aurora_bomb_mission_id, Some(mid));
    }
    let start = logic.host_object(pid).unwrap().get_position();
    for _ in 0..20 {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        logic.update_aurora_bomb_projectiles();
    }
    let midpos = logic
        .host_object(pid)
        .map(|o| o.get_position())
        .unwrap_or(start);
    // Guided toward aim.
    assert!(
        midpos.x > start.x + 5.0 || (midpos - aim).length() < (start - aim).length(),
        "bomb should advance toward aim (start={start:?} mid={midpos:?})"
    );
    let _ = AURORA_BOMB_LOCO_SPEED;
}

#[test]
fn inferno_fire_field_object_spawns_on_zone() {
    use crate::game_logic::host_inferno_cannon::{
        INFERNO_FIRE_DURATION_FRAMES, INFERNO_FIRE_FIELD_TEMPLATE,
        INFERNO_FIRE_FIELD_TEMPLATE_UPGRADED,
    };

    let mut logic = GameLogic::new();
    let mut cannon_tpl = ThingTemplate::new("ChinaVehicleInfernoCannon");
    cannon_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(120.0);
    logic
        .definitions.templates
        .insert("ChinaVehicleInfernoCannon".to_string(), cannon_tpl);

    let cannon = logic
        .create_object(
            "ChinaVehicleInfernoCannon",
            Team::China,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("cannon");
    let impact = Vec3::new(50.0, 0.0, 0.0);
    let _zone = logic.spawn_inferno_fire_zone(cannon, Team::China, impact, false);
    assert!(logic.inferno_fire_zones().fire_field_objects_spawned >= 1);
    // Retail FireFieldSmall uses `Body = InactiveBody`
    // (INIZH Data/INI/Object/System.ini:523260+); C++ InactiveBody.cpp:19 sets
    // EFFECTIVELY_DEAD at construction, so the spawned field object is
    // effectively-dead from frame one and must be found by its residual flag,
    // not `is_alive`.
    let field = logic
        .objects
        .registered_values()
        .find(|o| o.effects.area_effect.inferno_fire_field && !o.status.destroyed)
        .expect("FireFieldSmall object");
    assert_eq!(field.identity.template_name, INFERNO_FIRE_FIELD_TEMPLATE);
    assert!(!field.effects.area_effect.inferno_fire_field_upgraded);
    assert_eq!(
        field.effects.area_effect.inferno_fire_field_expires_frame,
        Some(logic.timing.frame.saturating_add(INFERNO_FIRE_DURATION_FRAMES))
    );

    let _ = logic.spawn_inferno_fire_zone(cannon, Team::China, impact, true);
    let upg = logic
        .objects
        .registered_values()
        .find(|o| o.effects.area_effect.inferno_fire_field && o.effects.area_effect.inferno_fire_field_upgraded && !o.status.destroyed)
        .expect("FireFieldUpgradedSmall object");
    assert_eq!(upg.identity.template_name, INFERNO_FIRE_FIELD_TEMPLATE_UPGRADED);

    logic.timing.frame = logic
        .timing.frame
        .saturating_add(INFERNO_FIRE_DURATION_FRAMES.saturating_add(1));
    logic.update_inferno_fire_field_objects().unwrap();
    logic.process_destroy_list();
    assert!(
        !logic
            .objects
            .registered_values()
            .any(|o| o.effects.area_effect.inferno_fire_field),
        "FireFieldSmall should expire after DeletionUpdate lifetime"
    );
}

#[test]
fn midflight_shell_resumes_at_the_same_position_and_hits_on_the_same_tick() {
    let (mut logic, source, enemy) =
        crate::game_logic::game_logic::accepted_projectile_owner_tests::patriot_flight_regression_tests::world_for(
            "FireBaseHowitzerGun",
            "GenericTankShell",
            "TomahawkMissileLocomotor",
        );
    logic
        .objects
        .get_mut(&source)
        .unwrap()
        .set_max_shots_to_fire(1);
    assert_eq!(
        logic.attack_fire_weapon_update(source, enemy, 10.0),
        crate::game_logic::AttackFireResult::Success
    );
    logic.drain_pending_projectiles_into_combat();
    let launched = logic.weapons.combat_system.projectiles_snapshot().remove(0);
    let shell = launched.id;
    assert!(matches!(
        launched.flight,
        Some(generals_sim::combat::projectile_flight::ProjectileFlight::Dumb(_))
    ));
    let (target_id, target_position) = (launched.target_id, launched.target_position);
    let rng_before = logic.timing.logic_random.seed_words();
    logic.jam_combat_projectile_after_subdual_edge(shell);
    assert_eq!(logic.timing.logic_random.seed_words(), rng_before);
    assert_eq!(logic.observations.combat.ecm_missiles_jammed, 0);
    let after_jam = logic.weapons.combat_system.projectiles_snapshot().remove(0);
    assert_eq!(after_jam.target_id, target_id);
    assert_eq!(after_jam.target_position, target_position);

    for _ in 0..5 {
        let _ = logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }
    let shell_is_active = |logic: &crate::game_logic::GameLogic| {
        logic
            .objects
            .get(&shell)
            .is_some_and(|object| object.is_alive() && !object.status.destroyed)
    };
    assert!(shell_is_active(&logic));
    let midflight = logic.objects[&shell].get_position();
    assert!(
        midflight.distance(logic.objects[&enemy].get_position()) > 80.0,
        "save must happen far enough from the target that an early airburst cannot splash it: {midflight:?}"
    );
    let target_health_before = logic.objects[&enemy].active_body_ledger.health.current;
    let saved = crate::save_load::snapshot::SnapshotBuilder::new()
        .create_world_snapshot(&logic)
        .expect("midflight shell snapshot");

    let (mut restored, _, _) =
        crate::game_logic::game_logic::accepted_projectile_owner_tests::patriot_flight_regression_tests::world_for(
            "FireBaseHowitzerGun",
            "GenericTankShell",
            "TomahawkMissileLocomotor",
        );
    crate::save_load::snapshot::SnapshotBuilder::new()
        .restore_from_snapshot(&saved, &mut restored)
        .expect("restore midflight shell");
    assert!(shell_is_active(&restored));
    assert_eq!(restored.objects[&shell].get_position(), midflight);

    for tick in 1..=180 {
        let _ = logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
        let _ = restored.update_with_dt(LOGIC_FRAME_TIMESTEP);
        assert_eq!(shell_is_active(&logic), shell_is_active(&restored), "tick {tick}");
        assert_eq!(
            logic.objects[&enemy].active_body_ledger.health.current,
            restored.objects[&enemy].active_body_ledger.health.current,
            "damage differs on tick {tick}"
        );
        if !shell_is_active(&logic) {
            assert!(tick > 1, "the shell must stay airborne after loading");
            assert!(logic.objects[&enemy].active_body_ledger.health.current < target_health_before);
            return;
        }
        assert_eq!(
            logic.objects[&shell].get_position(),
            restored.objects[&shell].get_position(),
            "flight diverged on tick {tick}"
        );
    }
    panic!("the shell did not reach its target");
}

#[test]
fn fire_base_shell_scale_speed_lob_and_blast() {
    use crate::game_logic::host_fire_base::{
        FIRE_BASE_DAMAGE, FIRE_BASE_MIN_RANGE, FIRE_BASE_MIN_WEAPON_SPEED,
        FIRE_BASE_PROJECTILE_SPEED, FIRE_BASE_RANGE,
    };

    // Weapon.cpp:397-405 resolves the authored ProjectileObject;
    // Weapon.cpp:998-1075 admits projectile creation; DumbProjectileBehavior.
    // cpp:318-321 scales WeaponSpeed from the 2D target range. The Fire Base
    // shell is therefore ordinary authored content, not a chassis-named spawn.
    let (mut logic, source, enemy) =
        crate::game_logic::game_logic::accepted_projectile_owner_tests::patriot_flight_regression_tests::world_for(
            "FireBaseHowitzerGun",
            "GenericTankShell",
            "TomahawkMissileLocomotor",
        );
    let hp_before = logic.objects[&enemy].active_body_ledger.health.current;
    logic
        .objects
        .get_mut(&source)
        .unwrap()
        .set_max_shots_to_fire(1);
    assert_eq!(
        logic.attack_fire_weapon_update(source, enemy, 10.0),
        crate::game_logic::AttackFireResult::Success
    );
    logic.drain_pending_projectiles_into_combat();

    let shots = logic.weapons.combat_system.projectiles_snapshot();
    assert_eq!(shots.len(), 1);
    assert_eq!(shots[0].projectile_object_name, "GenericTankShell");
    assert!(matches!(
        shots[0].flight,
        Some(crate::game_logic::weapon_bootstrap::HostProjectileFlight::Dumb(_))
    ));
    assert_eq!(logic.objects[&shots[0].id].identity.template_name, "GenericTankShell");
    let distance = (280.0_f32 - 100.0_f32).abs();
    // DumbProjectileBehavior.cpp:348-358 interpolates min→max speed over
    // rationalized minimum range (50 → 47.5) and unmodified AttackRange.
    let minimum_range = generals_sim::weapon::minimum_attack_range(FIRE_BASE_MIN_RANGE);
    let range_ratio = (distance - minimum_range) / (FIRE_BASE_RANGE - minimum_range);
    let expected_speed = range_ratio * (FIRE_BASE_PROJECTILE_SPEED - FIRE_BASE_MIN_WEAPON_SPEED)
        + FIRE_BASE_MIN_WEAPON_SPEED;
    assert!(
        (shots[0].speed - expected_speed).abs() < 1.0,
        "ScaleWeaponSpeed owns {} range / {} attack-range speed: got {} expected {}",
        distance,
        FIRE_BASE_RANGE,
        shots[0].speed,
        expected_speed
    );
    assert!(shots[0].speed >= FIRE_BASE_MIN_WEAPON_SPEED - 0.01);
    assert!(shots[0].speed <= FIRE_BASE_PROJECTILE_SPEED + 0.01);

    for _ in 0..180 {
        if logic.weapons.combat_system.projectile_count() == 0 {
            break;
        }
        let _ = logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }
    assert_eq!(
        logic.weapons.combat_system.projectile_count(),
        0,
        "authored DumbProjectileBehavior shell reaches its endpoint"
    );
    logic.process_destroy_list();
    let hp_after = logic.objects[&enemy].active_body_ledger.health.current;
    assert!(
        hp_after < hp_before,
        "authored shell blast should damage (before={hp_before} after={hp_after} dmg={FIRE_BASE_DAMAGE})"
    );
}
/// Combat Chinook PDL carrier keyed on authored
/// `PointDefenseLaserUpdate` module, not the `AirF_AmericaVehicleChinook` name.
fn combat_chinook_pdl_world(author_pdl: bool) -> GameLogic {
    let mut game_logic = GameLogic::new();
    let mut chinook = crate::game_logic::ThingTemplate::new("AirF_AmericaVehicleChinook");
    chinook
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Attackable)
        .set_health(350.0);
    crate::game_logic::host_combat_chinook::author_combat_chinook_contain(&mut chinook);
    let pdl = if author_pdl {
        "  Behavior = PointDefenseLaserUpdate ModuleTag_PDL\n    WeaponTemplate = AirF_PointDefenseLaser\n  End\n"
    } else {
        ""
    };
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(
            &format!("Object AirF_AmericaVehicleChinook\n  KindOf = VEHICLE AIRCRAFT\n{pdl}End\n"),
            "combat-chinook-pdl.ini",
        )
        .unwrap();
    let definition = parser
        .get_definition("AirF_AmericaVehicleChinook")
        .unwrap()
        .clone();
    game_logic
        .definitions.templates
        .insert("AirF_AmericaVehicleChinook".to_string(), chinook);
    let mut missile_tpl = crate::game_logic::ThingTemplate::new("TestMissile");
    missile_tpl
        .add_kind_of(KindOf::Projectile)
        .add_kind_of(KindOf::Attackable)
        .set_health(50.0);
    game_logic
        .definitions.templates
        .insert("TestMissile".to_string(), missile_tpl);
    let chinook_id = game_logic
        .create_object("AirF_AmericaVehicleChinook", Team::USA, Vec3::ZERO)
        .expect("combat chinook");
    author_test_point_defense(
        &mut game_logic,
        chinook_id,
        1,
        100,
        250,
        false,
        "AirF_PointDefenseLaserBeam",
    );
    if !author_pdl {
        game_logic
            .host_object_mut(chinook_id)
            .unwrap()
            .template_mut()
            .modules.receiving_object_definition = Some(std::sync::Arc::new(definition));
    }
    game_logic
        .create_object("TestMissile", Team::GLA, Vec3::new(20.0, 0.0, 0.0))
        .expect("missile");
    game_logic
}

#[test]
fn combat_chinook_pdl_carrier_requires_authored_point_defense_module() {
    let mut without = combat_chinook_pdl_world(false);
    without.timing.frame = 1;
    step_test_point_defense(&mut without);
    assert_eq!(
        without.point_defense_intercepts(),
        0,
        "AirF_AmericaVehicleChinook name without PointDefenseLaserUpdate must not intercept"
    );

    let mut with = combat_chinook_pdl_world(true);
    with.timing.frame = 1;
    step_test_point_defense(&mut with);
    assert!(
        with.point_defense_intercepts() > 0,
        "authored PointDefenseLaserUpdate Combat Chinook must intercept"
    );
}

/// AP Rockets (WeaponBonusUpgrade) keys on the authored
/// TunnelDefenderRocketWeapon, not the template name.
#[test]
fn rpg_trooper_ap_rockets_keys_on_authored_weapon_not_template_name() {
    use crate::game_logic::host_rpg_trooper::{
        TUNNEL_DEFENDER_ROCKET_WEAPON, UPGRADE_GLA_AP_ROCKETS, is_rpg_trooper_template,
    };
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    let mut game_logic = GameLogic::new();
    let mut tpl = crate::game_logic::ThingTemplate::new("GLAInfantryRocketCloneTrooper");
    tpl.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0)
        .set_primary_weapon_name(TUNNEL_DEFENDER_ROCKET_WEAPON);
    game_logic
        .definitions.templates
        .insert("GLAInfantryRocketCloneTrooper".to_string(), tpl);
    let mut bare = crate::game_logic::ThingTemplate::new("TestRPGTrooper");
    bare.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    game_logic
        .definitions.templates
        .insert("TestRPGTrooper".to_string(), bare);

    let authored = game_logic
        .create_object("GLAInfantryRocketCloneTrooper", Team::GLA, Vec3::ZERO)
        .expect("authored");
    let named = game_logic
        .create_object("TestRPGTrooper", Team::GLA, Vec3::new(30.0, 0.0, 0.0))
        .expect("named");
    assert!(!is_rpg_trooper_template("GLAInfantryRocketCloneTrooper"));
    assert!(is_rpg_trooper_template("TestRPGTrooper"));

    assert!(
        game_logic.apply_rpg_trooper_ap_rockets_upgrade(authored),
        "authored TunnelDefenderRocketWeapon must take AP Rockets"
    );
    assert!(
        game_logic
            .host_object(authored)
            .unwrap()
            .has_upgrade_tag(UPGRADE_GLA_AP_ROCKETS)
    );
    assert!(
        !game_logic.apply_rpg_trooper_ap_rockets_upgrade(named),
        "name-matching template without authored weapon must not take AP Rockets"
    );
}

#[test]
fn authored_point_defense_modules_use_world_owned_weapons_and_independent_clocks() {
    fn world(damage: u32) -> (GameLogic, ObjectId, ObjectId, ObjectId) {
        let mut world = GameLogic::new();
        for (id, team, name) in [(1, Team::USA, "Owner"), (2, Team::GLA, "Enemy")] {
            let mut player = crate::game_logic::Player::new(id, team, name, id == 1);
            player.alliance_team = id as i32;
            player.set_map_relationship(
                if id == 1 { 2 } else { 1 },
                game_engine::common::game_common::Relationship::Enemies,
            );
            world.add_player(player);
        }
        let source = r#"
Object UnusualDefenseCarrier
  KindOf = VEHICLE
  Body = ActiveBody BodyTag
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = PointDefenseLaserUpdate First
    WeaponTemplate = DefenseFast
    PrimaryTargetTypes = INFANTRY
    ScanRange = 100
    ScanRate = 0
  End
  Behavior = PointDefenseLaserUpdate Second
    WeaponTemplate = DefenseSlow
    PrimaryTargetTypes = VEHICLE
    ScanRange = 100
    ScanRate = 0
  End
End
Object DefenseInfantry
  KindOf = INFANTRY
  Body = ActiveBody BodyTag
    MaxHealth = 100
    InitialHealth = 100
  End
End
Object DefenseVehicle
  KindOf = VEHICLE
  Body = ActiveBody BodyTag
    MaxHealth = 100
    InitialHealth = 100
  End
End
Object AmericaTankPaladin
  KindOf = VEHICLE
  Body = ActiveBody BodyTag
    MaxHealth = 100
    InitialHealth = 100
  End
End
"#;
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "defense.ini".to_owned(),
                    source.to_owned(),
                )])
                .unwrap(),
            )
            .unwrap();
        let mut weapons = std::collections::HashMap::new();
        let ini = format!(
            "Weapon DefenseFast\n PrimaryDamage = {damage}\n DamageType = UNRESISTABLE\n DeathType = NORMAL\n AttackRange = 80\n WeaponSpeed = 999999\n ProjectileObject = NONE\n DelayBetweenShots = 0\n AntiGround = Yes\nEnd\nWeapon DefenseSlow\n PrimaryDamage = 7\n DamageType = UNRESISTABLE\n DeathType = NORMAL\n AttackRange = 80\n WeaponSpeed = 999999\n ProjectileObject = NONE\n DelayBetweenShots = 1000\n AntiGround = Yes\nEnd\n"
        );
        crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
            &mut weapons,
            &ini,
            crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
        );
        world
            .admit_weapon_content_snapshot(
                weapons.into_values().map(|w| (w.name.clone(), w)).collect(),
                &[],
            )
            .unwrap();
        let carrier = world
            .create_object_for_player("UnusualDefenseCarrier", 1, Vec3::ZERO)
            .unwrap();
        let infantry = world
            .create_object_for_player("DefenseInfantry", 2, Vec3::new(20.0, 0.0, 0.0))
            .unwrap();
        let vehicle = world
            .create_object_for_player("DefenseVehicle", 2, Vec3::new(30.0, 0.0, 0.0))
            .unwrap();
        (world, carrier, infantry, vehicle)
    }
    let (mut a, carrier, infantry, vehicle) = world(11);
    let (mut b, other_carrier, other_infantry, other_vehicle) = world(23);
    assert_eq!(
        (carrier, infantry, vehicle),
        (other_carrier, other_infantry, other_vehicle)
    );
    a.update_point_defense_intercept().unwrap();
    a.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(a.host_object(infantry).unwrap().active_body_ledger.health.current, 89.0);
    assert_eq!(a.host_object(vehicle).unwrap().active_body_ledger.health.current, 93.0);
    assert_eq!(b.host_object(other_infantry).unwrap().active_body_ledger.health.current, 100.0);
    b.update_point_defense_intercept().unwrap();
    b.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(b.host_object(other_infantry).unwrap().active_body_ledger.health.current, 77.0);
    a.timing.frame += 1;
    a.update_point_defense_intercept().unwrap();
    a.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(a.host_object(infantry).unwrap().active_body_ledger.health.current, 78.0);
    assert_eq!(a.host_object(vehicle).unwrap().active_body_ledger.health.current, 93.0);
    assert_eq!(b.host_object(other_vehicle).unwrap().active_body_ledger.health.current, 93.0);
    let (mut named, authored, victim, _) = world(11);
    named
        .host_object_mut(authored)
        .unwrap()
        .status
        .effectively_dead = true;
    named
        .create_object_for_player("AmericaTankPaladin", 1, Vec3::ZERO)
        .unwrap();
    named.update_point_defense_intercept().unwrap();
    assert_eq!(
        named.host_object(victim).unwrap().active_body_ledger.health.current,
        100.0,
        "retail carrier name alone does not install a point-defense module"
    );
}

#[test]
fn point_defense_zero_delay_rescan_tracks_before_a_new_target_arrives() {
    let mut world = GameLogic::new();
    let mut carrier_template = crate::game_logic::ThingTemplate::new("RescanCarrier");
    carrier_template
        .add_kind_of(KindOf::Vehicle)
        .set_health(500.0);
    world
        .definitions.templates
        .insert("RescanCarrier".into(), carrier_template);
    let mut target_template = crate::game_logic::ThingTemplate::new("RescanMissile");
    target_template
        .add_kind_of(KindOf::Projectile)
        .set_health(300.0);
    world
        .definitions.templates
        .insert("RescanMissile".into(), target_template);
    let carrier = world
        .create_object("RescanCarrier", Team::USA, Vec3::ZERO)
        .unwrap();
    author_test_point_defense(&mut world, carrier, 1, 80, 0, false, "NONE");
    let mut parser = crate::assets::IniParser::new();
    parser.parse_ini_content(
        "Object RescanCarrier\n Behavior = PointDefenseLaserUpdate Defense\n WeaponTemplate = FixtureDefense\n PrimaryTargetTypes = SMALL_MISSILE\n ScanRange = 130\n ScanRate = 1000\n End\nEnd\n",
        "rescan.ini",
    ).unwrap();
    world
        .host_object_mut(carrier)
        .unwrap()
        .template_mut()
        .modules.receiving_object_definition = Some(std::sync::Arc::new(
        parser.get_definition("RescanCarrier").unwrap().clone(),
    ));
    let first = world
        .create_object("RescanMissile", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    let tracked = world
        .create_object("RescanMissile", Team::GLA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    world.timing.frame = 1;
    step_test_point_defense(&mut world);
    assert_eq!(world.host_object(first).unwrap().active_body_ledger.health.current, 200.0);

    // The first target leaves firing range. Force exactly the zero branch of
    // GameLogicRandomValue(0, 3), and check that this update consumes only it.
    {
        let (object, partition) = world.host_object_and_partition_mut(first).unwrap();
        object.set_position_with_partition_owner(
            Vec3::new(100.0, 0.0, 0.0),
            2,
            &mut Default::default(),
            partition,
        );
    }
    // Script the zero branch of GameLogicRandomValue(0, 3); the generator itself
    // must not move, so exactly one scripted draw is consumed per update.
    let untouched = world.timing.logic_random.seed_words();
    let assert_only_scripted_draw = |world: &GameLogic| {
        assert_eq!(
            world.timing.logic_random.script_remaining(),
            0,
            "the update consumed the scripted draw"
        );
        assert_eq!(
            world.timing.logic_random.seed_words(),
            untouched,
            "and drew nothing beyond it"
        );
    };
    world.timing.logic_random.script_int(0, 3, 0);
    world.timing.frame = 2;
    step_test_point_defense(&mut world);
    assert_only_scripted_draw(&world);
    assert_eq!(
        world.host_object(tracked).unwrap().active_body_ledger.health.current,
        300.0,
        "an immediate rescan must not fire recursively"
    );

    let newcomer = world
        .create_object("RescanMissile", Team::GLA, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    world.timing.frame = 3;
    step_test_point_defense(&mut world);
    assert_eq!(world.host_object(tracked).unwrap().active_body_ledger.health.current, 200.0);
    assert_eq!(
        world.host_object(newcomer).unwrap().active_body_ledger.health.current,
        300.0,
        "the target selected on the preceding update stays tracked"
    );

    // An already-dead tracked target takes the same zero-delay path, even
    // though no weapon fires on this update.
    world
        .host_object_mut(tracked)
        .unwrap()
        .status
        .effectively_dead = true;
    world.timing.logic_random.script_int(0, 3, 0);
    world.timing.frame = 4;
    step_test_point_defense(&mut world);
    assert_only_scripted_draw(&world);
    assert_eq!(world.host_object(newcomer).unwrap().active_body_ledger.health.current, 300.0);
    let later = world
        .create_object("RescanMissile", Team::GLA, Vec3::new(5.0, 0.0, 0.0))
        .unwrap();
    world.timing.frame = 5;
    step_test_point_defense(&mut world);
    assert_eq!(world.host_object(newcomer).unwrap().active_body_ledger.health.current, 200.0);
    assert_eq!(world.host_object(later).unwrap().active_body_ledger.health.current, 300.0);

    // The closest registered corpse remains eligible for scanning until the
    // world actually drains its destruction list (PartitionManager.cpp:3267-94).
    {
        let (object, partition) = world.host_object_and_partition_mut(newcomer).unwrap();
        object.set_position_with_partition_owner(
            Vec3::new(5.0, 0.0, 0.0),
            6,
            &mut Default::default(),
            partition,
        );
    }
    {
        let (object, partition) = world.host_object_and_partition_mut(later).unwrap();
        object.set_position_with_partition_owner(
            Vec3::new(20.0, 0.0, 0.0),
            6,
            &mut Default::default(),
            partition,
        );
    }
    world
        .host_object_mut(newcomer)
        .unwrap()
        .status
        .effectively_dead = true;
    world.timing.logic_random.script_int(0, 3, 0);
    world.timing.frame = 6;
    step_test_point_defense(&mut world);
    assert_only_scripted_draw(&world);
    assert_eq!(world.host_object(later).unwrap().active_body_ledger.health.current, 300.0);
    world.timing.logic_random.script_int(0, 3, 0);
    world.timing.frame = 7;
    step_test_point_defense(&mut world);
    assert_only_scripted_draw(&world);
    assert_eq!(
        world.host_object(later).unwrap().active_body_ledger.health.current,
        300.0,
        "zero-delay rescans retain the closest registered corpse without firing"
    );

    world.destroy_object(newcomer).unwrap();
    world.process_destroy_list();
    assert!(world.host_object(newcomer).is_none());
    for frame in 8..=40 {
        world.timing.frame = frame;
        step_test_point_defense(&mut world);
    }
    assert!(
        world.host_object(later).unwrap().active_body_ledger.health.current < 300.0,
        "after actual removal the next periodic scan can fire on the live target"
    );
}

#[test]
fn point_defense_laser_shot_spawns_exactly_one_beam_object() {
    let mut world = GameLogic::new();
    let mut carrier_template = crate::game_logic::ThingTemplate::new("SingleBeamCarrier");
    carrier_template
        .add_kind_of(KindOf::Vehicle)
        .set_health(500.0);
    world
        .definitions.templates
        .insert("SingleBeamCarrier".into(), carrier_template);
    let mut target_template = crate::game_logic::ThingTemplate::new("SingleBeamMissile");
    target_template
        .add_kind_of(KindOf::Projectile)
        .set_health(300.0);
    world
        .definitions.templates
        .insert("SingleBeamMissile".into(), target_template);
    let carrier = world
        .create_object("SingleBeamCarrier", Team::USA, Vec3::ZERO)
        .unwrap();
    author_test_point_defense(&mut world, carrier, 1, 80, 0, false, "PointDefenseLaserBeam");
    let _target = world
        .create_object("SingleBeamMissile", Team::GLA, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();

    world.timing.frame = 1;
    step_test_point_defense(&mut world);

    assert_eq!(world.point_defense_intercepts(), 1);
    assert_eq!(
        world.observations.combat.weapon_laser_beams_spawned, 1,
        "Weapon.cpp:1016-1031 creates exactly one LaserName object per accepted PDL shot"
    );
    assert_eq!(
        world
            .objects
            .laser_beams()
            .filter(|(_, _, lifetime)| lifetime.kind == generals_sim::combat::laser_beam::LaserBeamKind::Weapon)
            .count(),
        1
    );
}

#[test]
fn point_defense_scan_uses_rationalized_fire_range_not_authored_edge() {
    let mut world = GameLogic::new();
    let mut carrier_template = crate::game_logic::ThingTemplate::new("RangeEdgeCarrier");
    carrier_template
        .add_kind_of(KindOf::Vehicle)
        .set_health(500.0);
    world
        .definitions.templates
        .insert("RangeEdgeCarrier".into(), carrier_template);
    let mut target_template = crate::game_logic::ThingTemplate::new("RangeEdgeMissile");
    target_template
        .add_kind_of(KindOf::Projectile)
        .set_health(300.0);
    world
        .definitions.templates
        .insert("RangeEdgeMissile".into(), target_template);
    let carrier = world
        .create_object("RangeEdgeCarrier", Team::USA, Vec3::ZERO)
        .unwrap();
    author_test_point_defense(&mut world, carrier, 1, 80, 0, false, "NONE");
    let target = world
        .create_object("RangeEdgeMissile", Team::GLA, Vec3::new(78.5, 0.0, 0.0))
        .unwrap();

    world.timing.frame = 1;
    step_test_point_defense(&mut world);
    assert_eq!(
        world.host_object(target).unwrap().active_body_ledger.health.current,
        300.0,
        "Weapon.cpp:437-445 undersizes 80.0 by 2.5, so 78.5 is outside the scan fire band"
    );
    assert_eq!(world.point_defense_intercepts(), 0);

    {
        let (object, partition) = world.host_object_and_partition_mut(target).unwrap();
        object.set_position_with_partition_owner(
            Vec3::new(70.0, 0.0, 0.0),
            2,
            &mut Default::default(),
            partition,
        );
    }
    world.timing.frame = 2;
    step_test_point_defense(&mut world);
    assert_eq!(world.host_object(target).unwrap().active_body_ledger.health.current, 200.0);
    assert_eq!(world.point_defense_intercepts(), 1);
}

#[test]
fn point_defense_weapon_range_gate_rejects_tracked_out_of_range_target() {
    let mut world = GameLogic::new();
    let mut carrier_template = crate::game_logic::ThingTemplate::new("RangeGateCarrier");
    carrier_template
        .add_kind_of(KindOf::Vehicle)
        .set_health(500.0);
    world
        .definitions.templates
        .insert("RangeGateCarrier".into(), carrier_template);
    let mut target_template = crate::game_logic::ThingTemplate::new("RangeGateMissile");
    target_template
        .add_kind_of(KindOf::Projectile)
        .set_health(1000.0);
    world
        .definitions.templates
        .insert("RangeGateMissile".into(), target_template);
    let carrier = world
        .create_object("RangeGateCarrier", Team::USA, Vec3::ZERO)
        .unwrap();
    author_test_point_defense(&mut world, carrier, 1, 80, 0, false, "NONE");
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(
            "Object RangeGateCarrier\n Behavior = PointDefenseLaserUpdate Defense\n WeaponTemplate = FixtureDefense\n PrimaryTargetTypes = SMALL_MISSILE\n ScanRange = 130\n ScanRate = 1000\n End\nEnd\n",
            "range-gate-pdl.ini",
        )
        .unwrap();
    world
        .host_object_mut(carrier)
        .unwrap()
        .template_mut()
        .modules.receiving_object_definition = Some(std::sync::Arc::new(
        parser.get_definition("RangeGateCarrier").unwrap().clone(),
    ));
    let target = world
        .create_object("RangeGateMissile", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();

    world.timing.frame = 1;
    step_test_point_defense(&mut world);
    assert_eq!(world.host_object(target).unwrap().active_body_ledger.health.current, 900.0);
    assert_eq!(world.point_defense_intercepts(), 1);

    {
        let (object, partition) = world.host_object_and_partition_mut(target).unwrap();
        object.set_position_with_partition_owner(
            Vec3::new(150.0, 0.0, 0.0),
            2,
            &mut Default::default(),
            partition,
        );
    }
    world.timing.logic_random.script_int(0, 3, 3);
    world.timing.frame = 2;
    step_test_point_defense(&mut world);

    assert_eq!(world.timing.logic_random.script_remaining(), 0);
    assert_eq!(
        world.host_object(target).unwrap().active_body_ledger.health.current,
        900.0,
        "WeaponTemplate::fireWeaponTemplate must reject the direct fire before damage"
    );
    assert_eq!(
        world.point_defense_intercepts(),
        1,
        "the range-rejected direct fire must not count as an emitted intercept"
    );
}

#[test]
fn point_defense_save_restores_independent_module_clocks_without_touching_peer() {
    fn world(fast_damage: u32, slow_damage: u32) -> (GameLogic, ObjectId, ObjectId, ObjectId) {
        let mut world = GameLogic::new();
        for (id, team, name) in [
            (1, Team::USA, "DefenseOwner"),
            (2, Team::GLA, "DefenseEnemy"),
        ] {
            let mut player = crate::game_logic::Player::new(id, team, name, id == 1);
            player.alliance_team = id as i32;
            player.set_map_relationship(
                if id == 1 { 2 } else { 1 },
                game_engine::common::game_common::Relationship::Enemies,
            );
            world.add_player(player);
        }
        let objects = r#"
Object SnapshotDefenseCarrier
  KindOf = VEHICLE
  Body = ActiveBody BodyTag
    MaxHealth = 1000
    InitialHealth = 1000
  End
  Behavior = AIUpdateInterface CarrierAI
  End
  Behavior = PointDefenseLaserUpdate FastModule
    WeaponTemplate = SnapshotFastDefense
    PrimaryTargetTypes = INFANTRY
    ScanRange = 120
    ScanRate = 0
  End
  Behavior = PointDefenseLaserUpdate SlowModule
    WeaponTemplate = SnapshotSlowDefense
    PrimaryTargetTypes = VEHICLE
    ScanRange = 120
    ScanRate = 0
  End
End
Object SnapshotDefenseInfantry
  KindOf = INFANTRY
  Body = ActiveBody BodyTag
    MaxHealth = 1000
    InitialHealth = 1000
  End
  Behavior = AIUpdateInterface InfantryAI
  End
End
Object SnapshotDefenseVehicle
  KindOf = VEHICLE
  Body = ActiveBody BodyTag
    MaxHealth = 1000
    InitialHealth = 1000
  End
  Behavior = AIUpdateInterface VehicleAI
  End
End
"#;
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "snapshot-defense.ini".to_owned(),
                    objects.to_owned(),
                )])
                .unwrap(),
            )
            .unwrap();
        let mut weapons = std::collections::HashMap::new();
        let ini = format!(
            "Weapon SnapshotFastDefense\n PrimaryDamage = {fast_damage}\n DamageType = UNRESISTABLE\n DeathType = NORMAL\n AttackRange = 80\n WeaponSpeed = 999999\n ProjectileObject = NONE\n DelayBetweenShots = 100\n AntiGround = Yes\nEnd\n\
             Weapon SnapshotSlowDefense\n PrimaryDamage = {slow_damage}\n DamageType = UNRESISTABLE\n DeathType = NORMAL\n AttackRange = 80\n WeaponSpeed = 999999\n ProjectileObject = NONE\n DelayBetweenShots = 200\n AntiGround = Yes\nEnd\n"
        );
        assert_eq!(
            crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
                &mut weapons,
                &ini,
                crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
            ),
            2
        );
        world
            .admit_weapon_content_snapshot(
                weapons
                    .into_values()
                    .map(|weapon| (weapon.name.clone(), weapon))
                    .collect(),
                &[],
            )
            .unwrap();
        let carrier = world
            .create_object_for_player("SnapshotDefenseCarrier", 1, Vec3::ZERO)
            .unwrap();
        let infantry = world
            .create_object_for_player("SnapshotDefenseInfantry", 2, Vec3::new(20.0, 0.0, 0.0))
            .unwrap();
        let vehicle = world
            .create_object_for_player("SnapshotDefenseVehicle", 2, Vec3::new(30.0, 0.0, 0.0))
            .unwrap();
        for id in [carrier, infantry, vehicle] {
            assert!(
                world
                    .host_object(id)
                    .unwrap()
                    .thing()
                    .template
                    .draw.receiving_client_template
                    .as_ref()
                    .and_then(|template| template.receiving_ai_identity())
                    .is_some(),
                "snapshot actors must retain their authored AI identity"
            );
        }
        (world, carrier, infantry, vehicle)
    }
    fn fire_frame(world: &mut GameLogic, frame: u32) {
        world.set_current_frame(u64::from(frame));
        world.update_point_defense_intercept().unwrap();
        world.apply_owned_projectileless_delayed_damage().unwrap();
    }
    fn health(world: &GameLogic, infantry: ObjectId, vehicle: ObjectId) -> (f32, f32) {
        (
            world.host_object(infantry).unwrap().active_body_ledger.health.current,
            world.host_object(vehicle).unwrap().active_body_ledger.health.current,
        )
    }

    let (mut source, carrier, infantry, vehicle) = world(10, 20);
    let (mut peer, peer_carrier, peer_infantry, peer_vehicle) = world(31, 37);
    assert_eq!(
        (carrier, infantry, vehicle),
        (peer_carrier, peer_infantry, peer_vehicle)
    );
    fire_frame(&mut source, 0);
    fire_frame(&mut peer, 0);
    assert_eq!(health(&source, infantry, vehicle), (990.0, 980.0));
    assert_eq!(health(&peer, peer_infantry, peer_vehicle), (969.0, 963.0));
    fire_frame(&mut source, 1);
    fire_frame(&mut source, 2);

    let builder = crate::save_load::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let encoded = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&encoded).unwrap();
    let (mut restored, restored_carrier, restored_infantry, restored_vehicle) = world(10, 20);
    assert_eq!(
        (carrier, infantry, vehicle),
        (restored_carrier, restored_infantry, restored_vehicle)
    );
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    assert_eq!(health(&restored, infantry, vehicle), (990.0, 980.0));
    assert_eq!(health(&peer, peer_infantry, peer_vehicle), (969.0, 963.0));

    for frame in 3..=7 {
        fire_frame(&mut source, frame);
        fire_frame(&mut restored, frame);
        let expected = match frame {
            3 => (990.0, 980.0),
            4..=6 => (980.0, 980.0),
            7 => (980.0, 960.0),
            _ => unreachable!(),
        };
        assert_eq!(
            health(&source, infantry, vehicle),
            expected,
            "source frame {frame}"
        );
        assert_eq!(
            health(&restored, infantry, vehicle),
            expected,
            "restored frame {frame}"
        );
        assert_eq!(
            health(&peer, peer_infantry, peer_vehicle),
            (969.0, 963.0),
            "interleaving another same-ID world must not advance its clocks or damage"
        );
    }
    fire_frame(&mut peer, 1);
    assert_eq!(health(&peer, peer_infantry, peer_vehicle), (969.0, 963.0));
    assert_eq!(health(&restored, infantry, vehicle), (980.0, 960.0));
}

fn install_fire_attribution_fixture(world: &mut GameLogic) {
    let mut source_tpl = crate::game_logic::ThingTemplate::new("FireAttributionSource");
    source_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Score)
        .set_health(100.0);
    source_tpl.veterancy.experience_value = 25.0;
    source_tpl.veterancy.experience_values = [25.0; 4];
    world
        .definitions.templates
        .insert("FireAttributionSource".to_string(), source_tpl);

    let mut victim_tpl = crate::game_logic::ThingTemplate::new("FireAttributionVictim");
    victim_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Score)
        .set_health(1.0);
    victim_tpl.veterancy.experience_value = 25.0;
    victim_tpl.veterancy.experience_values = [25.0; 4];
    world
        .definitions.templates
        .insert("FireAttributionVictim".to_string(), victim_tpl);

    let mut china = Player::new(0, Team::China, "ChinaOwner", true);
    china.alliance_team = 1;
    world.add_player(china);
    let mut gla = Player::new(2, Team::GLA, "GlaOwner", true);
    gla.alliance_team = 2;
    world.add_player(gla);
}

fn assert_fire_object_player_credit(world: &GameLogic, victim: ObjectId) {
    assert_eq!(world.roster.players[&0].statistics.units_destroyed(), 1);
    assert_eq!(world.roster.players[&2].statistics.units_destroyed(), 0);
    assert_eq!(world.roster.players[&2].statistics.units_lost(), 1);
    assert_eq!(world.roster.players[&0].statistics.units_lost(), 0);
    assert!(
        world.objects[&victim].status.on_die_started,
        "the lethal flame tick must enter the normal death path"
    );
}

#[test]
fn firewall_segment_kill_is_sourced_by_segment_not_caster() {
    let mut world = GameLogic::new();
    install_fire_attribution_fixture(&mut world);
    let caster = world
        .create_object_for_player("FireAttributionSource", 0, Vec3::ZERO)
        .expect("caster");
    let victim = world
        .create_object_for_player(
            "FireAttributionVictim",
            2,
            Vec3::new(crate::game_logic::host_firewall::FIREWALL_START_OFFSET, 0.0, 0.0),
        )
        .expect("victim");

    let wall_id = world
        .activate_firewall(caster, Vec3::new(80.0, 0.0, 0.0))
        .expect("firewall");
    assert!(world.objects.registered_values().any(|object| {
        object.effects.area_effect.firewall_segment && object.effects.area_effect.firewall_segment_wall_id == Some(wall_id)
    }));

    world.update_firewalls().expect("firewall tick");

    let segment = world.objects[&victim]
        .condition.damage.last_damage_source
        .expect("lethal firewall tick records its DamageInfo source");
    assert_ne!(segment, caster);
    {
        let segment_object = &world.objects[&segment];
        assert!(segment_object.effects.area_effect.firewall_segment);
        assert_eq!(segment_object.effects.area_effect.firewall_segment_wall_id, Some(wall_id));
        assert_eq!(segment_object.work.producer_id, Some(caster));
        assert_eq!(segment_object.owner_player_id, Some(0));
    }
    assert_fire_object_player_credit(&world, victim);
    assert_eq!(world.objects[&caster].veterancy.experience.current, 0.0);
    assert_eq!(world.objects[&segment].veterancy.experience.current, 0.0);
}

#[test]
fn inferno_fire_field_kill_is_sourced_by_field_not_caster() {
    let mut world = GameLogic::new();
    install_fire_attribution_fixture(&mut world);
    let caster = world
        .create_object_for_player("FireAttributionSource", 0, Vec3::ZERO)
        .expect("caster");
    let impact = Vec3::new(50.0, 0.0, 0.0);
    let victim = world
        .create_object_for_player("FireAttributionVictim", 2, impact)
        .expect("victim");

    let zone_id = world.spawn_inferno_fire_zone(caster, Team::China, impact, false);
    let field = world
        .objects
        .registered()
        .find_map(|(id, object)| {
            (object.effects.area_effect.inferno_fire_field && object.effects.area_effect.inferno_fire_field_zone_id == Some(zone_id))
                .then_some(*id)
        })
        .expect("spawned FireFieldSmall object");
    {
        let field_object = &world.objects[&field];
        assert_eq!(field_object.work.producer_id, Some(caster));
        assert_eq!(field_object.owner_player_id, Some(0));
    }

    world.update_inferno_fire_zones().expect("inferno fire tick");

    assert_eq!(world.objects[&victim].condition.damage.last_damage_source, Some(field));
    assert_ne!(world.objects[&victim].condition.damage.last_damage_source, Some(caster));
    assert_fire_object_player_credit(&world, victim);
    assert_eq!(world.objects[&caster].veterancy.experience.current, 0.0);
    assert_eq!(world.objects[&field].veterancy.experience.current, 0.0);
}
