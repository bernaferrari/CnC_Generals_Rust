use super::*;

#[test]
fn ocl_special_power_daisy_and_moab_upgrade() {
    use crate::game_logic::KindOf;
    use crate::game_logic::host_ocl_special_power::OclCreateLocType;

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .definitions.templates
        .insert("AmericaCommandCenter".to_string(), cc);
    let id = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            Vec3::new(100.0, 0.0, 100.0),
        )
        .expect("cc");

    let plan = logic
        .plan_ocl_special_power("SuperweaponDaisyCutter", id, Vec3::new(300.0, 0.0, 300.0))
        .expect("daisy plan");
    assert_eq!(plan.ocl_name, "SUPERWEAPON_DaisyCutter");
    assert_eq!(plan.create_loc, OclCreateLocType::EdgeNearSource);

    // Unlock MOAB science → UpgradeOCL residual.
    if let Some(p) = logic.get_player_mut(0) {
        let _ = p.unlock_science("SCIENCE_MOAB");
    }
    let plan2 = logic
        .plan_ocl_special_power("SuperweaponDaisyCutter", id, Vec3::new(300.0, 0.0, 300.0))
        .expect("moab plan");
    assert_eq!(plan2.ocl_name, "SUPERWEAPON_MOAB");
    assert!(logic.weapons.warheads.ocl_special_power_reg.science_upgrades >= 1);

    let transport = logic
        .execute_ocl_special_power("SuperweaponDaisyCutter", id, Vec3::new(300.0, 0.0, 300.0))
        .expect("transport");
    let t = logic.host_object(transport).expect("t");
    assert!(
        t.identity.template_name.contains("B3") || t.identity.template_name.contains("B52"),
        "MOAB/Daisy transport residual got {}",
        t.identity.template_name
    );
    assert!(logic.weapons.warheads.ocl_special_power_reg.transports_spawned >= 1);
    assert_eq!(
        logic.weapons.warheads.ocl_special_power_reg.payloads_spawned, 0,
        "payload delayed until DeliverPayload approach completes"
    );
    // Advance through SuperweaponOclBomb approach + door (Daisy 90f).
    for _ in 0..95 {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        logic.update_deliver_payloads();
    }
    assert!(
        logic.weapons.warheads.ocl_special_power_reg.payloads_spawned >= 1,
        "payload should spawn after OCL DeliverPayload approach residual"
    );
}

#[test]
fn ocl_special_power_leaflet_transport_only() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .definitions.templates
        .insert("AmericaCommandCenter".to_string(), cc);
    let id = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("cc");
    let before_payload = logic.weapons.warheads.ocl_special_power_reg.payloads_spawned;
    let transport = logic
        .execute_ocl_special_power("SuperweaponLeafletDrop", id, Vec3::new(250.0, 0.0, 250.0))
        .expect("leaflet transport");
    let t = logic.host_object(transport).unwrap();
    assert!(t.identity.template_name.contains("B52"));
    assert_eq!(
        logic.weapons.warheads.ocl_special_power_reg.payloads_spawned, before_payload,
        "Leaflet is TransportOnly — host owns LeafletContainer disable residual"
    );
}

#[test]
fn ocl_special_power_spy_drone_create_object() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .definitions.templates
        .insert("AmericaCommandCenter".to_string(), cc);
    let id = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("cc");
    let drone = logic
        .execute_ocl_special_power("SpecialPowerSpyDrone", id, Vec3::new(80.0, 0.0, 80.0))
        .expect("drone");
    let d = logic.host_object(drone).unwrap();
    assert!(d.identity.template_name.contains("SpyDrone"));
    assert!(logic.weapons.warheads.ocl_special_power_reg.create_objects_spawned >= 1);
}

#[test]
fn smart_bomb_homing_steers_toward_target() {
    let mut logic = GameLogic::new();
    let mut tpl = crate::game_logic::ThingTemplate::new("MOAB");
    tpl.set_health(100.0);
    logic.definitions.templates.insert("MOAB".to_string(), tpl);
    let id = logic
        .create_object("MOAB", Team::USA, Vec3::new(0.0, 80.0, 0.0))
        .expect("moab");
    assert!(
        logic
            .host_object(id)
            .unwrap()
            .aircraft.flights.smart_bomb_target_homing
            .is_some()
    );
    assert!(logic.set_smart_bomb_target(id, Vec3::new(100.0, 0.0, 0.0)));
    logic.update_smart_bomb_target_homing();
    let p = logic.host_object(id).unwrap().get_position();
    assert!(p.x > 0.5 && p.x < 2.0, "1% course fudge got x={}", p.x);
    assert!((p.y - 80.0).abs() < 0.1, "altitude preserved");
    assert!(logic.weapons.warheads.smart_bomb_target_homing_reg.steers >= 1);
}

#[test]
fn spectre_gunship_deployment_spawns_at_far_edge() {
    use crate::game_logic::KindOf;
    use crate::game_logic::host_spectre_gunship_deployment::{
        SPECTRE_GUNSHIP_TEMPLATE, SPECTRE_PREFERRED_ELEVATION,
    };
    let mut logic = GameLogic::new();
    let mut cc_tpl = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(5000.0);
    logic
        .definitions.templates
        .insert("AmericaCommandCenter".to_string(), cc_tpl);

    let cc = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            Vec3::new(100.0, 0.0, 100.0),
        )
        .expect("cc");
    assert!(
        logic
            .host_object(cc)
            .unwrap()
            .abilities.powers.spectre_gunship_deployment
            .is_some()
    );
    assert!(logic.weapons.warheads.spectre_gunship_deployment_reg.installed >= 1);

    let target = Vec3::new(250.0, 0.0, 250.0);
    let ship = logic
        .initiate_spectre_gunship_deployment(cc, target)
        .expect("gunship spawn");
    let g = logic.host_object(ship).expect("ship obj");
    assert!(g.identity.template_name.contains("Spectre") || g.identity.template_name == SPECTRE_GUNSHIP_TEMPLATE);
    assert!((g.get_position().y - SPECTRE_PREFERRED_ELEVATION).abs() < 0.1);
    assert_eq!(g.work.producer_id, Some(cc));
    assert_eq!(
        logic.host_object(cc).and_then(|o| o
            .abilities.powers.spectre_gunship_deployment
            .as_ref()
            .and_then(|d| d.gunship_id)),
        Some(ship)
    );
    assert!(logic.weapons.warheads.spectre_gunship_deployment_reg.spawns >= 1);
}

#[test]
fn checkpoint_opens_for_ally_closes_for_enemy() {
    let mut logic = GameLogic::new();
    let mut tpl = crate::game_logic::ThingTemplate::new("AmericaCheckpoint");
    tpl.set_health(1000.0);
    logic.definitions.templates.insert("AmericaCheckpoint".to_string(), tpl);
    ensure_test_infantry_template(&mut logic);

    let gate = logic
        .create_object("AmericaCheckpoint", Team::USA, Vec3::ZERO)
        .expect("gate");
    {
        let g = logic.host_object_mut(gate).unwrap();
        g.sensors.vision.vision_range = 150.0;
        if let Some(cp) = logic.host_objects_mut().proximity_updates_mut(gate).and_then(|state| state.checkpoint.as_mut()) {
            cp.vision_range = 150.0;
            cp.scan_delay = 0;
        }
    }
    assert!(logic.host_objects().proximity_updates(gate).unwrap().checkpoint.is_some());

    let ally = logic
        .create_object("TestInfantry", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .expect("ally");
    let _ = ally;
    logic.update_checkpoint_update();
    assert!(
        logic
            .host_objects().proximity_updates(gate)
            .and_then(|state| state.checkpoint.as_ref().map(|c| c.open && c.ally_near))
            .unwrap_or(false),
        "ally near must open checkpoint"
    );
    assert!(logic.host_objects().proximity_updates(gate).unwrap().checkpoint.as_ref().unwrap().path_radius < 10.0);
    let opening = crate::game_logic::host_enum_table_residual::model_condition_bit_name_index("DOOR_1_OPENING").unwrap();
    assert_ne!(logic.host_object(gate).unwrap().model_condition_bits & (1u128 << opening), 0);

    let enemy = logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(30.0, 0.0, 0.0))
        .expect("enemy");
    let _ = enemy;
    {
        if let Some(cp) = logic.host_objects_mut().proximity_updates_mut(gate).and_then(|state| state.checkpoint.as_mut()) {
            cp.scan_delay = 0;
        }
    }
    logic.update_checkpoint_update();
    assert!(
        logic
            .host_objects().proximity_updates(gate)
            .and_then(|state| state
                .checkpoint
                .as_ref()
                .map(|c| !c.open && c.enemy_near))
            .unwrap_or(false),
        "enemy near must close checkpoint"
    );
    let closing = crate::game_logic::host_enum_table_residual::model_condition_bit_name_index("DOOR_1_CLOSING").unwrap();
    let bits = logic.host_object(gate).unwrap().model_condition_bits;
    assert_eq!(bits & (1u128 << opening), 0);
    assert_ne!(bits & (1u128 << closing), 0);
}

#[test]
fn radius_decal_scud_storm_create_and_kill_on_idle() {
    use crate::game_logic::host_radius_decal_update::{
        SCUD_STORM_DECAL_TEXTURE, SCUD_STORM_DELIVERY_DECAL_RADIUS,
    };

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let mut tpl = crate::game_logic::ThingTemplate::new("GLAScudStorm");
    tpl.set_health(4000.0);
    logic.definitions.templates.insert("GLAScudStorm".to_string(), tpl);
    let id = logic
        .create_object("GLAScudStorm", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("storm");
    assert!(logic.host_object(id).unwrap().display.appearance.radius_decal_update.is_some());
    assert!(logic.behavior.behavior_modules.radius_decal_update_reg.installed >= 1);

    let target = Vec3::new(400.0, 0.0, 200.0);
    assert!(logic.create_delivery_radius_decal(id, target));
    {
        let o = logic.host_object(id).unwrap();
        let rd = o.display.appearance.radius_decal_update.as_ref().unwrap();
        assert!(!rd.delivery_decal.is_empty());
        assert!((rd.delivery_decal.radius - SCUD_STORM_DELIVERY_DECAL_RADIUS).abs() < 0.1);
        assert_eq!(
            rd.delivery_decal
                .template
                .as_ref()
                .map(|t| t.texture.as_str()),
            Some(SCUD_STORM_DECAL_TEXTURE)
        );
        assert!(rd.kill_when_no_longer_attacking);
        assert!(o.status.attacking);
    }
    assert!(logic.behavior.behavior_modules.radius_decal_update_reg.creates >= 1);

    // Still attacking: decal stays.
    logic.set_current_frame(10);
    logic.update_radius_decal_update();
    assert!(
        logic
            .host_object(id)
            .and_then(|o| o
                .display.appearance.radius_decal_update
                .as_ref()
                .map(|r| !r.delivery_decal.is_empty()))
            .unwrap_or(false)
    );

    // Attack ends → killWhenNoLongerAttacking clears decal.
    {
        let o = logic.host_object_mut(id).unwrap();
        o.status.attacking = false;
        o.restore_ai_state(crate::game_logic::AIState::Idle);
    }
    logic.set_current_frame(20);
    logic.update_radius_decal_update();
    assert!(
        logic
            .host_object(id)
            .and_then(|o| o
                .display.appearance.radius_decal_update
                .as_ref()
                .map(|r| r.delivery_decal.is_empty()))
            .unwrap_or(false)
    );
    assert!(logic.behavior.behavior_modules.radius_decal_update_reg.attack_kills >= 1);
}

#[test]
fn float_update_ferry_sways() {
    let mut logic = GameLogic::new();
    logic.admit_object_ini_sources([(
        "float-ferry.ini".into(),
        "Object CivilianVehicleFerry\n KindOf = VEHICLE\n Behavior = FloatUpdate ModuleTag_Float\n End\nEnd\n".into(),
    )]).unwrap();
    let id = logic
        .create_object("CivilianVehicleFerry", Team::Neutral, Vec3::ZERO)
        .expect("ferry");
    assert!(logic.host_object(id).unwrap().display.collapse.float_update.is_some());
    logic.set_current_frame(50);
    logic.update_float_update();
    let yaw = logic
        .host_object(id)
        .and_then(|o| o.display.collapse.float_update.as_ref().map(|f| f.yaw))
        .unwrap_or(0.0);
    assert!(yaw.abs() > 0.0);
    assert_eq!(logic.host_object(id).unwrap().get_position(), Vec3::ZERO);
}

#[test]
fn float_update_and_completed_frame_read_the_receiving_pond() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "float_update_and_completed_frame_read_the_receiving_pond",
        || {
            let boat_world = |height| {
                let mut world = GameLogic::new();
                world.admit_object_ini_sources([(
                    "floating-pond.ini".into(),
                    "Object PondFerry\n KindOf = VEHICLE\n Behavior = FloatUpdate ModuleTag_Float\n Enabled = Yes\n End\nEnd\n".into(),
                )]).unwrap();
                let id = world
                    .create_object("PondFerry", Team::Neutral, Vec3::new(10.0, 0.0, 10.0))
                    .unwrap();
                assert!(world.host_object(id).unwrap().display.collapse.float_update.as_ref().unwrap().enabled);

                let mut mapless = crate::game_logic::terrain::TerrainData::flat(
                    Vec3::ZERO,
                    Vec3::new(30.0, 0.0, 30.0),
                );
                mapless.water_plane_y = Some(99.0);
                world.battle.terrain = Some(mapless);
                let mut pond = game_engine::polygon_trigger::PolygonTrigger::new(
                    7,
                    "ReceivingPond".into(),
                    [(0, 0), (30, 0), (30, 30), (0, 30)]
                        .map(|(x, y)| glam::IVec3::new(x, y, height))
                        .to_vec(),
                );
                pond.set_water_area(true);
                {
                    let mut terrain = world.services.world_services.terrain().write().unwrap();
                    terrain.height_map_mut().admit(4, 4, 0, vec![0; 16]).unwrap();
                    terrain.regions_mut().add_trigger(pond);
                }
                (world, id)
            };

            let (mut first, id) = boat_world(12);
            let (mut peer, peer_id) = boat_world(26);
            assert_eq!(id, peer_id);
            first.update_float_update();
            peer.update_float_update();
            assert_eq!(first.host_object(id).unwrap().get_position().y, 12.0);
            assert_eq!(peer.host_object(peer_id).unwrap().get_position().y, 26.0);

            let before = crate::presentation_frame::PresentationFrame::try_build_from_logic(
                &mut first, 1,
            ).unwrap();
            first.services.world_services.terrain().write().unwrap().regions_mut()
                .mutate_named_water_height(&"ReceivingPond".into(), 18.0, 0.0, false)
                .unwrap();
            first.update_float_update();
            assert_eq!(first.host_object(id).unwrap().get_position().y, 18.0);
            let after = crate::presentation_frame::PresentationFrame::try_build_from_logic(
                &mut first, 2,
            ).unwrap();
            let other = crate::presentation_frame::PresentationFrame::try_build_from_logic(
                &mut peer, 2,
            ).unwrap();
            assert_eq!(before.world_env.water_areas[0].points[0][2], 12.0);
            assert_eq!(after.world_env.water_areas[0].points[0][2], 18.0);
            assert_eq!(other.world_env.water_areas[0].points[0][2], 26.0);
            assert_eq!(peer.host_object(peer_id).unwrap().get_position().y, 26.0);
        },
    );
}

#[test]
fn ocl_create_debris_disposition_spawn() {
    use crate::game_logic::KindOf;
    use generals_sim::debris::DebrisPlan;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let ids = logic.spawn_ocl_create_debris(
        &DebrisPlan::generic_tank_debris(),
        Team::USA,
        Vec3::new(10.0, 5.0, 10.0),
        Vec3::new(2.0, 0.0, 0.0),
        None,
    );
    assert_eq!(ids.len(), 3);
    let o = logic.host_object(ids[0]).unwrap();
    assert!(
        o.movement.velocity.length() > 0.5,
        "debris should receive disposition force"
    );
    assert!(
        o.motion.shock.allow_bounce,
        "C++ setAllowBouncing(true) on flying CreateDebris"
    );
}

#[test]
fn ocl_fire_weapon_neutron_projectile() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut silo = crate::game_logic::ThingTemplate::new("ChinaNuclearMissileLauncher");
    silo.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .definitions.templates
        .insert("ChinaNuclearMissileLauncher".into(), silo);
    let id = logic
        .create_object(
            "ChinaNuclearMissileLauncher",
            Team::USA,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("silo");
    let proj = logic
        .execute_ocl_fire_weapon(
            "SUPERWEAPON_NeutronMissile",
            id,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(400.0, 0.0, 400.0),
        )
        .expect("neutron proj");
    let p = logic.host_object(proj).unwrap();
    assert!(p.identity.template_name.contains("NeutronMissile"));
    assert!(logic.weapons.warheads.ocl_fire_weapon_attack_reg.projectiles_spawned >= 1);
}

#[test]
fn ocl_attack_scud_storm_shots() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let mut storm = crate::game_logic::ThingTemplate::new("GLAScudStorm");
    storm.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("GLAScudStorm".into(), storm);
    let id = logic
        .create_object("GLAScudStorm", Team::GLA, Vec3::new(10.0, 0.0, 10.0))
        .expect("storm");
    assert!(logic.execute_ocl_attack("SUPERWEAPON_ScudStorm", id, Vec3::new(300.0, 0.0, 300.0)));
    assert_eq!(logic.weapons.warheads.ocl_fire_weapon_attack_reg.last_attack_shots, 9);
    let o = logic.host_object(id).unwrap();
    assert!(
        o.abilities.powers.fire_weapon_power
            .as_ref()
            .map(|r| r.shots_remaining >= 9)
            .unwrap_or(false)
    );
}

#[test]
fn authored_prone_update_uses_slaver_damage_and_recovers_on_the_exact_frame() {
    use crate::fixture_content::FixtureObject;
    use crate::game_logic::combat::DamageType;
    use crate::game_logic::host_enum_table_residual::model_condition_bit_name_index;
    use crate::game_logic::host_status_bits_upgrade::status_bits_has;
    use crate::game_logic::host_usa_pilot::HostDeathType;
    use crate::game_logic::object::DamageHitContext;

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let site = FixtureObject::new("ProneTestSite")
        .kind_of("STRUCTURE IMMOBILE SPAWNS_ARE_THE_WEAPONS")
        .health(100.0)
        .module("Behavior = DefaultProductionExitUpdate ModuleTag_Exit\nEnd")
        .module(concat!(
            "Behavior = SpawnBehavior ModuleTag_Spawn\n",
            " OneShot = Yes\n SpawnNumber = 1\n SpawnTemplateName = ProneTestChild\nEnd",
        ));
    let child = FixtureObject::new("ProneTestChild")
        .kind_of("INFANTRY")
        .health(100.0)
        .module("Behavior = AIUpdateInterface ModuleTag_AI\nEnd")
        .module("Behavior = SlavedUpdate ModuleTag_Slave\nEnd")
        .module("Behavior = ProneUpdate ModuleTag_Prone\n DamageToFramesRatio = 2.5\nEnd");
    let worker = FixtureObject::new("ProneTestInfantryWorker")
        .kind_of("INFANTRY")
        .health(100.0);
    logic
        .admit_object_ini_sources([(
            "prone-update.ini".into(),
            [site.ini(), child.ini(), worker.ini()].join("\n"),
        )])
        .unwrap();

    let site = logic.create_object("ProneTestSite", Team::GLA, Vec3::ZERO).unwrap();
    let worker = logic
        .create_object("ProneTestInfantryWorker", Team::GLA, Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    assert!(logic.host_object(worker).unwrap().display.collapse.prone_update.is_none());
    logic.set_current_frame(1);
    logic
        .update_spawn_behavior_with_effects(&mut Default::default())
        .unwrap();
    let births = logic.host_object(site).unwrap().life.spawn_behavior.child_births();
    assert_eq!(births.len(), 1);
    let child = births[0].0;
    assert!(logic.host_object(child).unwrap().squad.slaved_update.is_some());

    let prone_mask = 1u128 << model_condition_bit_name_index("PRONE").unwrap();
    let check = |logic: &GameLogic, frames| {
        let object = logic.host_object(child).unwrap();
        assert_eq!(object.display.collapse.prone_update.as_ref().unwrap().prone_frames, frames);
        assert_eq!(object.model_condition_bits & prone_mask != 0, frames > 0);
        assert_eq!(
            status_bits_has(object.object_status_mask_for_queries(), "NO_ATTACK"),
            frames > 0
        );
    };
    let deal_damage = |logic: &mut GameLogic, id, damage| {
        let result = logic
            .apply_owned_damage(
                id,
                damage,
                None,
                DamageType::Unresistable,
                HostDeathType::Normal,
                None,
                &DamageHitContext::default(),
            )
            .unwrap()
            .unwrap();
        assert!((result.hp_lost - damage).abs() < 0.001);
    };
    deal_damage(&mut logic, child, 20.0);
    check(&logic, 0);
    deal_damage(&mut logic, site, 2.9);
    check(&logic, 5);
    deal_damage(&mut logic, site, 1.99);
    check(&logic, 7);
    for frames in (0..7).rev() {
        logic.update_prone_update();
        check(&logic, frames);
    }
    assert_eq!(logic.behavior.behavior_modules.prone_update_reg.recoveries, 1);
}
