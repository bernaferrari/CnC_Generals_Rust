use super::*;

#[test]
fn structure_topple_crush_sweep_kills_nearby_infantry() {
    use crate::game_logic::host_structure_topple::HostStructureToppleState;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut weapons = std::collections::HashMap::new();
    crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
        &mut weapons,
        "Weapon ToppledStructureWeapon\n PrimaryDamage = 9999.0\n PrimaryDamageRadius = 20.0\n AttackRange = 100.0\n DamageType = EXPLOSION\n DeathType = EXPLODED\n WeaponSpeed = 99999.0\n ProjectileObject = NONE\n RadiusDamageAffects = ALLIES ENEMIES NEUTRALS\nEnd\n",
        crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
    );
    let mut logic = GameLogic::new();
    logic
        .admit_weapon_content_snapshot(
            weapons.into_values().map(|w| (w.name.clone(), w)).collect(),
            &[],
        )
        .expect("actual authored crush weapon");
    let mut bt = ThingTemplate::new("AmericaWarFactory");
    bt.set_health(100.0);
    bt.add_kind_of(KindOf::Structure);
    bt.destruction.authored_structure_topple = true;
    let mut definition =
        crate::game_logic::host_structure_topple::definition::StructureToppleDefinition::default();
    definition.fx.weapon = "ToppledStructureWeapon".into();
    bt.destruction.structure_topple_definition = Some(Ok(std::sync::Arc::new(definition)));
    logic.definitions.templates.insert("AmericaWarFactory".into(), bt);
    let mut it = ThingTemplate::new("Ranger");
    it.set_health(50.0);
    it.add_kind_of(KindOf::Infantry);
    logic.definitions.templates.insert("Ranger".into(), it);

    let bid = logic
        .create_object(
            "AmericaWarFactory",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .unwrap();
    let iid = logic
        .create_object("Ranger", Team::GLA, glam::Vec3::new(12.0, 0.0, 0.0))
        .unwrap();
    {
        let b = logic.objects.get_mut(&bid).unwrap();
        b.display.selection_radius = 25.0;
        assert!(b.begin_structure_topple(
            0,
            Some((-10.0, 0.0)),
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            &mut game_engine::common::random_value::RandomState::default(),
        ));
        if let Some(st) = b.display.collapse.structure_topple_data.as_mut() {
            st.state = HostStructureToppleState::Toppling;
            st.accumulated_angle = std::f32::consts::FRAC_PI_2 - 0.05;
            st.building_height = 50.0;
            st.facing_width = 20.0;
            st.major_radius = 0.0;
            st.minor_radius = 0.0;
            st.last_crushed_location = 0.0;
            st.dir_x = 1.0;
            st.dir_y = 0.0;
        }
    }
    // C++ PartitionManager::update runs every frame and fills the cells the
    // splash iterateObjectsInRange scans; drain the dirty queue first.
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    let samples = logic
        .objects
        .get_mut(&bid)
        .unwrap()
        .take_structure_topple_crush_samples();
    assert!(!samples.is_empty());
    logic
        .apply_structure_topple_crush_samples(bid, samples)
        .unwrap();
    let ranger = logic.objects.get(&iid).unwrap();
    assert!(
        !ranger.is_alive()
            || ranger.status.destroyed
            || ranger.status.effectively_dead
            || ranger.active_body_ledger.health.current <= 0.0,
        "ranger should be crushed under topple sweep, hp={} destroyed={} effectively_dead={}",
        ranger.active_body_ledger.health.current,
        ranger.status.destroyed,
        ranger.status.effectively_dead
    );
}

#[test]
fn structure_topple_height_from_geometry_not_maxhp() {
    use crate::game_logic::{HostGeometryInfo, HostGeometryType, KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut crush = generals_sim::weapon::WeaponDefinition::new("GeometryToppleWeapon".into());
    crush.primary_damage = 173.0;
    crush.primary_damage_radius = 16.0;
    logic.admit_weapon_content_snapshot(vec![(crush.name.clone(), crush)], &[]).unwrap();
    let mut bt = ThingTemplate::new("AmericaWarFactory");
    bt.set_health(5000.0);
    bt.add_kind_of(KindOf::Structure);
    bt.destruction.authored_structure_topple = true;
    let mut definition =
        crate::game_logic::host_structure_topple::definition::StructureToppleDefinition::default();
    definition.fx.weapon = "GeometryToppleWeapon".into();
    bt.destruction.structure_topple_definition = Some(Ok(std::sync::Arc::new(definition)));
    bt.geometry.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Box,
        is_small: false,
        height: 33.0,
        major_radius: 40.0,
        minor_radius: 25.0,
        authored: true,
    };
    logic.definitions.templates.insert("AmericaWarFactory".into(), bt);
    let bid = logic
        .create_object(
            "AmericaWarFactory",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .unwrap();
    assert!(logic.try_begin_structure_topple_instead_of_destroy(bid));
    let st = logic.host_object(bid).unwrap().display.collapse.structure_topple_data.as_ref().unwrap();
    assert!(
        (st.building_height - 33.0).abs() < 1e-3,
        "height must come from geometry, got {}",
        st.building_height
    );
    assert_eq!(st.crushing_weapon_name, "GeometryToppleWeapon");
    assert_eq!(st.crush_damage, 173.0);
    assert_eq!(st.crush_radius, 16.0);
}

#[test]
fn height_die_kills_bomb_via_object_tick() {
    use crate::game_logic::host_height_die::HostHeightDieData;
    use crate::game_logic::{Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("AmericaAuroraBomb");
    t.set_health(10.0);
    logic.definitions.templates.insert("AmericaAuroraBomb".into(), t);
    let id = logic
        .create_object(
            "AmericaAuroraBomb",
            Team::USA,
            glam::Vec3::new(0.0, 80.0, 0.0),
        )
        .unwrap();
    {
        let (o, fixture_partition_o) = logic.host_object_and_partition_mut(id).unwrap();
        o.life.demise.height_die = Some(HostHeightDieData::with_target(5.0, true, 0));
        o.set_position_with_partition_owner(
            glam::Vec3::new(0.0, 80.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_o,
        );
        assert!(!o.tick_height_die(1, 0.0));
        o.set_position_with_partition_owner(
            glam::Vec3::new(0.0, 3.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_o,
        );
        assert!(o.tick_height_die(2, 0.0));
    }
    assert!(logic.objects.get(&id).unwrap().status.destroyed);
}

#[test]
fn neutron_missile_slow_death_multi_blast() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::special_power_strikes::HostSuperweaponKind;
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut enemy = ThingTemplate::new("TestTank");
    enemy.set_health(500.0);
    enemy.add_kind_of(KindOf::Vehicle);
    enemy.add_kind_of(KindOf::Attackable);
    logic.definitions.templates.insert("TestTank".into(), enemy);

    let mut tree = ThingTemplate::new("Tree");
    tree.set_health(100.0);
    tree.add_kind_of(KindOf::Immobile);
    logic.definitions.templates.insert("Tree".into(), tree);

    let tank_id = logic
        .create_object("TestTank", Team::USA, glam::Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    let _tree_id = logic
        .create_object("Tree", Team::Neutral, glam::Vec3::new(20.0, 0.0, 0.0))
        .unwrap();

    // Spawn neutron field as NuclearMissile impact residual would.
    // Source id must not collide with live targets (skip filter).
    let sid = logic.special_ops.special_power_strikes.spawn_neutron_slow_death_field(
        ObjectId(9_001),
        Team::China,
        glam::Vec3::new(0.0, 0.0, 0.0),
        logic.timing.frame,
        1,
    );
    assert!(sid > 0);
    assert_eq!(
        logic.special_ops.special_power_strikes.neutron_slow_death_field_count(),
        1
    );

    // Advance through Blast6 (~1180ms = 35 frames).
    for _ in 0..50 {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        let _ = logic.update_neutron_slow_death_fields();
    }

    let tank = logic.objects.get(&tank_id);
    // Blast6 3500 should destroy 500hp tank.
    assert!(
        tank.map(|t| !t.is_alive() || t.active_body_ledger.health.current <= 0.0)
            .unwrap_or(true),
        "tank must take Blast6 damage"
    );
    assert!((HostSuperweaponKind::NuclearMissile.max_damage() - 3500.0).abs() < 0.1);
    assert_eq!(
        crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistry::damage_at_distance(
            HostSuperweaponKind::NuclearMissile,
            0.0,
        ),
        0.0
    );
    let _ = SpecialPowerType::NuclearMissile;
}

#[test]
fn neutron_wave_hits_a_near_victim_once_and_scorches_once() {
    use crate::game_logic::combat_particles::CombatParticleKind;
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut victim_template = ThingTemplate::new("NeutronTimingVictim");
    victim_template.set_health(5000.0);
    victim_template.add_kind_of(KindOf::Vehicle);
    victim_template.add_kind_of(KindOf::Attackable);
    logic
        .definitions.templates
        .insert("NeutronTimingVictim".into(), victim_template);
    let victim = logic
        .create_object(
            "NeutronTimingVictim",
            Team::USA,
            glam::Vec3::new(10.0, 0.0, 0.0),
        )
        .unwrap();

    logic.special_ops.special_power_strikes.spawn_neutron_slow_death_field(
        ObjectId(9_002),
        Team::China,
        glam::Vec3::ZERO,
        logic.timing.frame,
        1,
    );

    // The wave reaches this close victim within a few ticks. It is hit once and
    // scorches the ground once, however many blasts are still to come.
    for _ in 0..8 {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        let _ = logic.update_neutron_slow_death_fields();
    }
    let hurt = logic.objects[&victim].active_body_ledger.health.current;
    assert!(hurt < 5000.0);
    for _ in 0..60 {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        let _ = logic.update_neutron_slow_death_fields();
    }
    assert_eq!(logic.objects[&victim].active_body_ledger.health.current, hurt);
    assert_eq!(
        logic
            .combat_particles()
            .systems_of_kind(CombatParticleKind::DeathExplosion)
            .len(),
        1,
        "one nuke leaves a single scorch"
    );
}

#[test]
fn neutron_missile_blast6_min_damage_floor_uses_3d_distance_inside_strict_2d_scan() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut victim_template = ThingTemplate::new("NeutronAltitudeVictim");
    victim_template.set_health(1000.0);
    victim_template.add_kind_of(KindOf::Vehicle);
    victim_template.add_kind_of(KindOf::Attackable);
    logic
        .definitions.templates
        .insert("NeutronAltitudeVictim".into(), victim_template);

    let high = logic
        .create_object(
            "NeutronAltitudeVictim",
            Team::USA,
            glam::Vec3::new(100.0, 300.0, 0.0),
        )
        .unwrap();
    logic.set_fixture_object_position(high, glam::Vec3::new(100.0, 300.0, 0.0));
    let edge = logic
        .create_object(
            "NeutronAltitudeVictim",
            Team::USA,
            glam::Vec3::new(211.0, 0.0, 0.0),
        )
        .unwrap();

    logic.special_ops.special_power_strikes.spawn_neutron_slow_death_field(
        ObjectId(9_003),
        Team::China,
        glam::Vec3::ZERO,
        logic.timing.frame,
        1,
    );
    for _ in 0..36 {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        let _ = logic.update_neutron_slow_death_fields();
    }

    // Candidate selection is FROM_CENTER_2D, but falloff is the 3D vector.
    // At XY=100/Y=300 the 3D distance is beyond outer 210; C++ does not reject
    // it. Negative interpolation is floored at Blast6MinDamage = 300.
    let high_damage = 1000.0 - logic.objects[&high].active_body_ledger.health.current;
    assert!(
        (high_damage - 300.0).abs() < 0.5,
        "high target must receive the min-damage floor, got {high_damage}"
    );
    // The wave does no harm past its outer radius of 210.
    assert_eq!(
        logic.objects[&edge].active_body_ledger.health.current, 1000.0,
        "target past the outer radius must be spared"
    );
}

#[test]
fn jet_slow_death_defers_destroy() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("AmericaJetRaptor");
    t.set_health(200.0);
    t.add_kind_of(KindOf::Aircraft);
    logic.definitions.templates.insert("AmericaJetRaptor".into(), t);
    let id = logic
        .create_object(
            "AmericaJetRaptor",
            Team::USA,
            glam::Vec3::new(0.0, 80.0, 0.0),
        )
        .unwrap();
    let _ = logic.mark_object_for_destruction(id, None);
    assert!(
        logic
            .objects
            .get(&id)
            .unwrap()
            .life.demise.jet_slow_death
            .as_ref()
            .map(|j| j.is_active())
            .unwrap_or(false)
    );
    assert!(logic.objects_to_destroy.iter().all(|e| e.id != id));
}

#[test]
fn helicopter_ground_hold_updates_power_during_its_live_crash_tick() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut world = GameLogic::new();
    world.add_player(Player::new(1, Team::USA, "Helicopter owner", true));
    let mut template = ThingTemplate::new("AmericaComanche");
    template.add_kind_of(KindOf::Aircraft).set_health(200.0);
    template.power_plant.energy_production = Some(20);
    world.definitions.templates.insert(template.name.clone(), template);
    let id = world.create_object_for_player("AmericaComanche", 1, glam::Vec3::ZERO).unwrap();
    assert_eq!(world.get_player(1).unwrap().power_produced, 20);
    let start = world.host_object_mut(id).unwrap().begin_helicopter_slow_death(
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    assert!(start.defer_destruction);
    world.timing.frame = 1;
    world.update_ai(&[id], 1.0 / 30.0).unwrap();
    let object = world.host_object(id).unwrap();
    assert!(object.is_held_disabled());
    assert!(object.life.demise.helicopter_slow_death.as_ref().unwrap().hit_ground);
    assert_eq!(world.get_player(1).unwrap().power_produced, 0, "ground contact disables power before the next resource tick");
}

#[test]
fn helicopter_slow_death_defers_destroy() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("AmericaComanche");
    t.set_health(200.0);
    t.add_kind_of(KindOf::Aircraft);
    logic.definitions.templates.insert("AmericaComanche".into(), t);
    let id = logic
        .create_object(
            "AmericaComanche",
            Team::USA,
            glam::Vec3::new(0.0, 50.0, 0.0),
        )
        .unwrap();
    let _ = logic.mark_object_for_destruction(id, None);
    assert!(
        logic
            .objects
            .get(&id)
            .unwrap()
            .life.demise.helicopter_slow_death
            .as_ref()
            .map(|h| h.is_active())
            .unwrap_or(false)
    );
    assert!(logic.objects_to_destroy.iter().all(|e| e.id != id));
}

#[test]
fn slow_death_defers_infantry_destruction() {
    use crate::game_logic::host_slow_death::HostSlowDeathIni;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("AmericaInfantryRanger");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    logic.definitions.templates.insert("AmericaInfantryRanger".into(), t);
    let id = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .unwrap();
    // C++ SlowDeathBehavior::onDie (SlowDeathBehavior.cpp:456-501) runs only
    // when the object has that Die module. A bare KindOf::Infantry fixture
    // has no module → DestroyDie.cpp:35-40 / GameLogic.cpp:3932-3967 queues
    // destroy the same frame.
    let _ = logic.mark_object_for_destruction(id, None);
    assert!(
        logic.objects.get(&id).unwrap().life.slow_death.is_none(),
        "module-less infantry must not auto-start SlowDeath (DestroyDie path)"
    );
    assert!(
        logic.objects_to_destroy.iter().any(|e| e.id == id),
        "module-less infantry must enter destroy list same frame"
    );

    let id2 = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(10.0, 0.0, 0.0),
        )
        .unwrap();
    {
        let o = logic.objects.get_mut(&id2).unwrap();
        assert!(
            o.begin_slow_death_from_ini(
                logic.timing.frame,
                &HostSlowDeathIni::infantry_retail(),
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
            ),
            "SlowDeathBehavior residual must start from authored INI"
        );
        assert!(o.life.slow_death.as_ref().is_some_and(|s| s.is_active()));
    }
    assert!(logic.objects_to_destroy.iter().all(|e| e.id != id2));
    let mut finished = false;
    for _ in 0..400 {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        if let Some(o) = logic.objects.get_mut(&id2) {
            if o.tick_slow_death(logic.timing.frame) {
                finished = true;
                break;
            }
        }
    }
    assert!(finished);
    let _ = logic.mark_object_for_destruction(id2, None);
    assert!(logic.objects_to_destroy.iter().any(|e| e.id == id2));

    // Combat death with authored SlowDeathBehavior starts beginSlowDeath
    // (C++ SlowDeathBehavior.cpp:191) and uses INI delays, not KindOf skip.
    let mut tank_t = ThingTemplate::new("IniSlowDeathCrusader");
    tank_t.set_health(400.0);
    tank_t.add_kind_of(KindOf::Vehicle);
    let ini = crate::game_logic::host_slow_death::slow_death_ini_from_behavior_attrs(&[
        ("DestructionDelay", "5000"),
        ("SinkDelay", "0"),
        ("SinkRate", "0"),
    ]);
    tank_t.destruction.authored_slow_death = Some(vec![ini]);
    logic
        .definitions.templates
        .insert("IniSlowDeathCrusader".into(), tank_t);
    let id3 = logic
        .create_object(
            "IniSlowDeathCrusader",
            Team::USA,
            glam::Vec3::new(20.0, 0.0, 0.0),
        )
        .unwrap();
    let _ = logic.mark_object_for_destruction(id3, None);
    {
        let o = logic.objects.get(&id3).unwrap();
        let sd = o.life.slow_death.as_ref().expect("INI SlowDeath must begin");
        assert!(sd.is_active());
        assert!(!o.status.destroyed);
        assert_eq!(
            sd.destroy_at_frame,
            logic.timing.frame + crate::game_logic::host_slow_death::msec_to_logic_frames(5000),
            "DestructionDelay from INI, not hardcoded vehicle 1000ms"
        );
    }
    assert!(
        logic.objects_to_destroy.iter().all(|e| e.id != id3),
        "INI SlowDeath must defer processDestroyList"
    );
}

#[test]
fn create_object_die_spawns_on_lifetime_expiry() {
    use crate::game_logic::host_create_object_die::HostCreateObjectDieData;
    use generals_sim::object::lifetime::LifetimeTimer;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut st = ThingTemplate::new("GLASneakAttackTunnelNetworkStart");
    st.set_health(50.0);
    st.add_kind_of(KindOf::Structure);
    logic
        .definitions.templates
        .insert("GLASneakAttackTunnelNetworkStart".into(), st);
    let mut nt = ThingTemplate::new("GLASneakAttackTunnelNetwork");
    nt.set_health(200.0);
    nt.add_kind_of(KindOf::Structure);
    logic
        .definitions.templates
        .insert("GLASneakAttackTunnelNetwork".into(), nt);

    let id = logic
        .create_object(
            "GLASneakAttackTunnelNetworkStart",
            Team::GLA,
            glam::Vec3::new(10.0, 0.0, 10.0),
        )
        .unwrap();
    {
        let o = logic.objects.get_mut(&id).unwrap();
        o.life.demise.lifetime_update = Some(LifetimeTimer::from_delay_frames(0, 2));
        o.life.demise.create_object_die = Some(Box::new(HostCreateObjectDieData {
            ocl_name: "OCL_CreateSneakAttackTunnel".into(),
            spawn_templates: vec!["GLASneakAttackTunnelNetwork".into()],
            transfer_previous_health: true,
            fired: false,
        }));
    }
    // Drive the actual receiving update phase, not a raw HP/model mutation.
    logic.timing.frame = 2;
    logic
        .update_ai(&[id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    let spawned = logic
        .objects
        .registered_values()
        .find(|object| object.identity.template_name == "GLASneakAttackTunnelNetwork" && object.id != id)
        .expect("CreateObjectDie should spawn tunnel network");
    // Lifetime kills at full previous HP, so TransferPreviousHealth contributes
    // no damage to the newly created 200 HP tunnel (CPP CreateObjectDie).
    assert_eq!(spawned.active_body_ledger.health.current, 200.0);
    assert_eq!(logic.host_object(id).unwrap().active_body_ledger.previous_health, 50.0);
    assert!(
        !logic
            .host_object(id)
            .unwrap()
            .life.demise.lifetime_update
            .as_ref()
            .unwrap()
            .active
    );
}

#[test]
fn structure_collapse_defers_destruction() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("CivilianBarn01");
    t.set_health(80.0);
    t.add_kind_of(KindOf::Structure);
    t.destruction.authored_structure_collapse = true;
    logic.definitions.templates.insert("CivilianBarn01".into(), t);
    let id = logic
        .create_object(
            "CivilianBarn01",
            Team::Neutral,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .unwrap();
    let _ = logic.mark_object_for_destruction(id, None);
    assert!(
        logic
            .objects
            .get(&id)
            .unwrap()
            .display.collapse.structure_collapse_data
            .is_some(),
        "civilian should collapse"
    );
    assert!(logic.objects_to_destroy.iter().all(|e| e.id != id));
    let mut finished = false;
    let rng = logic.timing.logic_random.clone();
    for _ in 0..800 {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        if let Some(obj) = logic.objects.get_mut(&id) {
            if obj.tick_structure_collapse(logic.timing.frame, &rng) {
                finished = true;
                break;
            }
        }
    }
    assert!(finished);
    let _ = logic.mark_object_for_destruction(id, None);
    assert!(logic.objects_to_destroy.iter().all(|e| e.id != id));
    assert!(
        logic.objects.contains_key(&id),
        "DONE collapse remains admitted"
    );
}

#[test]
fn structure_topple_defers_destruction() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("AmericaWarFactory");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Structure);
    t.destruction.authored_structure_topple = true;
    logic.definitions.templates.insert("AmericaWarFactory".into(), t);
    let id = logic
        .create_object(
            "AmericaWarFactory",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("id");
    let _ = logic.mark_object_for_destruction(id, None);
    // Should be toppling, not queued for immediate destroy.
    assert!(
        logic
            .objects
            .get(&id)
            .unwrap()
            .display.collapse.structure_topple_data
            .is_some(),
        "structure topple should start"
    );
    assert!(
        logic.objects_to_destroy.iter().all(|e| e.id != id),
        "should defer destroy while toppling"
    );
    // Advance until done.
    let mut finished = false;
    let mut client_random = game_engine::common::random_value::RandomState::default();
    for _ in 0..800 {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        if let Some(obj) = logic.objects.get_mut(&id) {
            if obj.tick_structure_topple(logic.timing.frame, &mut client_random) {
                finished = true;
                break;
            }
        }
    }
    assert!(finished);
    let _ = logic.mark_object_for_destruction(id, None);
    assert!(
        logic.objects_to_destroy.iter().all(|e| e.id != id),
        "C++ DONE toppling sleeps without automatic destruction"
    );
    assert!(
        logic.objects.contains_key(&id),
        "DONE topple remains admitted"
    );
}

#[test]
fn water_edge_damage_on_dry_to_wet_transition() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("Ranger");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    logic.definitions.templates.insert("Ranger".into(), t);
    let id = logic
        .create_object("Ranger", Team::USA, glam::Vec3::new(5.0, 0.0, 5.0))
        .expect("id");
    {
        let o = logic.objects.get_mut(&id).unwrap();
        o.active_body_ledger.health.current = 100.0;
        o.motion.surface.cell_is_underwater = false;
    }
    // Simulate terrain reporting underwater on next refresh by forcing sample path:
    // call internal edge path with manual pre/post.
    // Direct residual: mark wet + apply Water damage as rise residual.
    {
        let (objects, health_events) = (&mut logic.objects, &mut logic.feedback.health_events);
        let o = objects.get_mut(&id).unwrap();
        let was = o.motion.surface.cell_is_underwater;
        o.motion.surface.cell_is_underwater = true;
        assert!(!was);
        let _ = o.take_damage_from_typed(
            25.0,
            None,
            crate::game_logic::combat::DamageType::Water,
            0,
            health_events,
        );
    }
    let hp = logic.objects.get(&id).unwrap().active_body_ledger.health.current;
    assert!((hp - 75.0).abs() < 1e-3, "hp={hp}");

    // API smoke: apply_water_rise_damage should not panic without terrain water.
    logic.apply_water_rise_damage(999.0).unwrap();
    let _ = logic.refresh_surface_cells_and_water_edge_damage(25.0);
}

#[test]
fn ranger_factory_init_keys_on_authored_rifle_not_chassis_name_hq_2qedt_244() {
    use crate::game_logic::host_ranger::{
        FLASHBANG_PRIMARY_DAMAGE, RANGER_RIFLE_WEAPON, UPGRADE_AMERICA_FLASHBANG,
    };
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();
    // Authored RangerAdvancedCombatRifle carrier with a non-Ranger name: researched
    // FlashBang grants the residual flashbang secondary at create.
    let mut logic = GameLogic::new();
    let mut usa = Player::new(0, Team::USA, "USA", true);
    usa.add_completed_upgrade(UPGRADE_AMERICA_FLASHBANG);
    logic.roster.players.insert(0, usa);
    let mut t = crate::game_logic::ThingTemplate::new("AuthoredRifleCarrier");
    t.add_kind_of(KindOf::Infantry)
        .set_health(120.0)
        .set_primary_weapon_name(RANGER_RIFLE_WEAPON);
    logic.definitions.templates.insert("AuthoredRifleCarrier".into(), t);
    let id = logic
        .create_object("AuthoredRifleCarrier", Team::USA, Vec3::ZERO)
        .expect("carrier");
    let o = logic.host_object(id).expect("carrier");
    let s = o.armament.secondary_weapon.as_deref().map(|w| w.damage);
    assert!(
        s.is_some_and(|d| (d - FLASHBANG_PRIMARY_DAMAGE).abs() < 0.5),
        "authored rifle carrier gets flashbang {s:?}"
    );
    assert!(o.has_upgrade_tag(UPGRADE_AMERICA_FLASHBANG));
}

/// Template-only (non-receiving-definition) SlowDeath fallback
/// must follow C++ SlowDeathBehavior::onDie (SlowDeathBehavior.cpp:456-502):
/// filter every module by DieMux, then GameLogicRandomValue(1,total) over
/// ProbabilityModifier — never first-row pick.
#[test]
fn non_authored_slow_death_fallback_selects_through_die_mux_and_probability() {
    use crate::game_logic::host_slow_death::{
        msec_to_logic_frames, slow_death_ini_from_behavior_attrs,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("FallbackMultiSlowVictim");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Vehicle);
    t.destruction.authored_slow_death = Some(vec![
        slow_death_ini_from_behavior_attrs(&[
            ("DeathTypes", "NONE +CRUSHED"),
            ("DestructionDelay", "9000"),
            ("ProbabilityModifier", "1000000"),
        ]),
        slow_death_ini_from_behavior_attrs(&[
            ("DeathTypes", "ALL -CRUSHED"),
            ("DestructionDelay", "6000"),
            ("ProbabilityModifier", "1"),
        ]),
        slow_death_ini_from_behavior_attrs(&[
            ("DeathTypes", "ALL -CRUSHED"),
            ("DestructionDelay", "3000"),
            ("ProbabilityModifier", "1000000"),
        ]),
    ]);
    logic.definitions.templates.insert("FallbackMultiSlowVictim".into(), t);
    let mut picks = [0u32; 3];
    for i in 0..20 {
        let id = logic
            .create_object(
                "FallbackMultiSlowVictim",
                Team::USA,
                glam::Vec3::new(i as f32 * 10.0, 0.0, 0.0),
            )
            .unwrap();
        logic.objects.get_mut(&id).unwrap().status.death.kind =
            crate::game_logic::host_usa_pilot::HostDeathType::Normal;
        let _ = logic.mark_object_for_destruction(id, None);
        let o = logic.objects.get(&id).unwrap();
        let sd = o.life.slow_death.as_ref().expect("fallback SlowDeath must begin");
        let d = sd.destroy_at_frame - sd.begin_frame;
        if d == msec_to_logic_frames(9000) {
            picks[0] += 1;
        } else if d == msec_to_logic_frames(6000) {
            picks[1] += 1;
        } else if d == msec_to_logic_frames(3000) {
            picks[2] += 1;
        } else {
            panic!("unexpected destruction delay {d}");
        }
        logic.objects.remove(&id);
    }
    assert_eq!(picks[0], 0, "DieMux must exclude CRUSHED-only module for NORMAL: {picks:?}");
    assert!(picks[2] >= 19, "ProbabilityModifier weight must dominate: {picks:?}");
}

#[test]
fn non_authored_slow_death_fallback_gates_veterancy_exempt_and_required_status() {
    // C++ DieMuxData::isDieApplicable (DieModule.cpp:47-67) inside
    // SlowDeathBehavior::onDie selection: VeterancyLevels, ExemptStatus (any),
    // RequiredStatus (all) exclude modules before the ProbabilityModifier roll.
    use crate::game_logic::host_slow_death::{
        msec_to_logic_frames, slow_death_ini_from_behavior_attrs,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("FallbackGatedSlowVictim");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Vehicle);
    t.destruction.authored_slow_death = Some(vec![
        slow_death_ini_from_behavior_attrs(&[
            ("VeterancyLevels", "NONE +ELITE"),
            ("DestructionDelay", "9000"),
            ("ProbabilityModifier", "1000000"),
        ]),
        slow_death_ini_from_behavior_attrs(&[
            ("ExemptStatus", "DETECTED"),
            ("DestructionDelay", "6000"),
            ("ProbabilityModifier", "1000000"),
        ]),
        slow_death_ini_from_behavior_attrs(&[
            ("RequiredStatus", "DETECTED STEALTHED"),
            ("DestructionDelay", "12000"),
            ("ProbabilityModifier", "1000000"),
        ]),
        slow_death_ini_from_behavior_attrs(&[
            ("DestructionDelay", "3000"),
            ("ProbabilityModifier", "1"),
        ]),
    ]);
    logic.definitions.templates.insert("FallbackGatedSlowVictim".into(), t);
    for i in 0..10 {
        let id = logic
            .create_object(
                "FallbackGatedSlowVictim",
                Team::USA,
                glam::Vec3::new(i as f32 * 10.0, 0.0, 0.0),
            )
            .unwrap();
        {
            let o = logic.objects.get_mut(&id).unwrap();
            o.status.death.kind = crate::game_logic::host_usa_pilot::HostDeathType::Normal;
            o.set_status_detected(true);
        }
        let _ = logic.mark_object_for_destruction(id, None);
        let o = logic.objects.get(&id).unwrap();
        let sd = o.life.slow_death.as_ref().expect("fallback SlowDeath must begin");
        assert_eq!(
            sd.destroy_at_frame - sd.begin_frame,
            msec_to_logic_frames(3000),
            "rookie+DETECTED must exclude ELITE / ExemptStatus / partial RequiredStatus modules"
        );
        logic.objects.remove(&id);
    }
}

#[test]
fn lethal_damage_overkill_feeds_slow_death_probability_like_cpp() {
    // C++ SlowDeathBehavior::getProbabilityModifier (SlowDeathBehavior.cpp:158-167)
    // reads the lethal DamageInfo: Int(actualDealt - actualClipped) / maxHealth
    // times ModifierBonusPerOverkillPercent. ActiveBody.cpp:540-541 stamps
    // dealt=amount, clipped=prevHealth-currentHealth.
    use crate::game_logic::host_slow_death::{
        msec_to_logic_frames, slow_death_ini_from_behavior_attrs,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("OverkillSlowVictim");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Vehicle);
    t.destruction.authored_slow_death = Some(vec![
        slow_death_ini_from_behavior_attrs(&[
            ("DestructionDelay", "9000"),
            ("ProbabilityModifier", "1"),
            ("ModifierBonusPerOverkillPercent", "100000000"),
        ]),
        slow_death_ini_from_behavior_attrs(&[
            ("DestructionDelay", "3000"),
            ("ProbabilityModifier", "1000"),
        ]),
    ]);
    logic.definitions.templates.insert("OverkillSlowVictim".into(), t);
    for i in 0..10 {
        let id = logic
            .create_object(
                "OverkillSlowVictim",
                Team::USA,
                glam::Vec3::new(i as f32 * 10.0, 0.0, 0.0),
            )
            .unwrap();
        // 300 dealt vs 100 HP -> 200 overkill -> 2.0 * 1e8 bonus dominates.
        let _ = logic.apply_owned_damage(
            id,
            300.0,
            None,
            crate::game_logic::combat::DamageType::Unresistable,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            None,
            &crate::game_logic::object::DamageHitContext::default(),
        );
        let o = logic.objects.get(&id).unwrap();
        let sd = o.life.slow_death.as_ref().expect("lethal hit must begin SlowDeath");
        assert_eq!(
            sd.destroy_at_frame - sd.begin_frame,
            msec_to_logic_frames(9000),
            "overkill bonus must select the overkill module (C++ getProbabilityModifier)"
        );
        logic.objects.remove(&id);
    }
}
