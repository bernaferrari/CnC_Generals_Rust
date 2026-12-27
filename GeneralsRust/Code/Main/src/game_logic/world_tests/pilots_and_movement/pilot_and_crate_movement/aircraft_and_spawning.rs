use super::*;

#[test]
fn helix_napalm_bomb_projectile_falls_and_height_dies() {
    use crate::game_logic::host_helix_napalm::{
        NAPALM_BOMB_HEIGHT_DIE_TARGET, NAPALM_BOMB_PROJECTILE,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut helix = ThingTemplate::new("ChinaVehicleHelix");
    helix
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Vehicle)
        .set_health(400.0);
    logic.templates.insert("ChinaVehicleHelix".into(), helix);
    let mut tank = ThingTemplate::new("TestTank");
    tank.add_kind_of(KindOf::Vehicle).set_health(200.0);
    logic.templates.insert("TestTank".into(), tank);

    let helix_id = logic
        .create_object("ChinaVehicleHelix", Team::China, Vec3::new(0.0, 50.0, 0.0))
        .unwrap();
    {
        let h = logic.host_object_mut(helix_id).unwrap();
        h.applied_upgrades
            .insert("Upgrade_HelixNapalmBomb".to_string());
    }
    let enemy = logic
        .create_object("TestTank", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .unwrap();
    let enemy_hp = logic.host_object(enemy).unwrap().health.current;

    let zone = logic
        .activate_helix_napalm_bomb(helix_id, Vec3::new(5.0, 0.0, 0.0))
        .expect("helix napalm activation")
        .expect("drop");
    let _ = zone;
    assert!(logic.helix_napalm.projectile_spawns >= 1);
    let bomb_id = logic
        .objects
        .registered()
        .find(|(_, o)| o.payload.helix_napalm_bomb_projectile)
        .map(|(id, _)| *id)
        .expect("bomb");
    {
        let b = logic.host_object(bomb_id).unwrap();
        assert!(
            b.template_name == NAPALM_BOMB_PROJECTILE
                || b.template_name.to_ascii_lowercase().contains("napalm")
        );
        assert!(b.height_die.is_some());
        assert!(b.get_position().y > NAPALM_BOMB_HEIGHT_DIE_TARGET + 5.0);
    }

    // Fall until HeightDie residual kills the bomb.
    for _ in 0..80 {
        logic.frame = logic.frame.saturating_add(1);
        logic.update_helix_napalm_bomb_projectiles();
        // Drive height-die tick residual used by host update.
        if let Some(o) = logic.objects.get_mut(&bomb_id) {
            if o.tick_height_die(logic.frame, 0.0) {
                let _ = logic.mark_object_for_destruction(bomb_id, None);
                break;
            }
        } else {
            break;
        }
    }
    // Process destruction → FireWeaponWhenDead residual.
    logic.process_destroy_list();
    let bomb_alive = logic
        .host_object(bomb_id)
        .map(|o| o.is_alive())
        .unwrap_or(false);
    assert!(!bomb_alive, "NapalmBomb should HeightDie");
    let enemy_hp_after = logic
        .host_object(enemy)
        .map(|o| o.health.current)
        .unwrap_or(0.0);
    assert!(
        enemy_hp_after < enemy_hp || logic.helix_napalm.blast_hits > 0,
        "death weapon residual should damage nearby or record blast"
    );
}

#[test]
fn avenger_air_laser_spawns_laser_beam_object() {
    use crate::game_logic::host_avenger::{
        AVENGER_AIR_LASER, AVENGER_LASER_BEAM_LIFETIME_FRAMES, AVENGER_LASER_NAME,
    };
    use crate::game_logic::host_weapon_laser::laser_beam_lifetime_frames;
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    assert_eq!(laser_beam_lifetime_frames(AVENGER_LASER_NAME), 7);
    assert_eq!(AVENGER_LASER_BEAM_LIFETIME_FRAMES, 7);

    let mut logic = GameLogic::new();
    let mut av = ThingTemplate::new("AmericaTankAvenger");
    av.add_kind_of(KindOf::Vehicle).set_health(300.0);
    logic.templates.insert("AmericaTankAvenger".into(), av);
    let mut jet = ThingTemplate::new("ChinaJetMIG");
    jet.add_kind_of(KindOf::Aircraft).set_health(100.0);
    logic.templates.insert("ChinaJetMIG".into(), jet);

    let shooter = logic
        .create_object("AmericaTankAvenger", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let target = logic
        .create_object("ChinaJetMIG", Team::China, Vec3::new(100.0, 40.0, 0.0))
        .unwrap();
    let from = Vec3::new(0.0, 10.0, 0.0);
    let to = Vec3::new(100.0, 40.0, 0.0);
    let bid = logic
        .spawn_weapon_laser_beam_object(AVENGER_LASER_NAME, shooter, Some(target), from, to)
        .expect("AvengerLaserBeam");
    assert!(logic.weapon_laser_beams_spawned > 0);
    let beam = logic.host_object(bid).unwrap();
    assert_eq!(beam.template_name, AVENGER_LASER_NAME);
    assert_eq!(
        logic.objects.laser_beam(bid).unwrap().kind,
        generals_sim::combat::laser_beam::LaserBeamKind::Weapon
    );
    assert_eq!(beam.producer_id, Some(shooter));
    let _ = AVENGER_AIR_LASER;
    logic.frame = logic
        .frame
        .saturating_add(AVENGER_LASER_BEAM_LIFETIME_FRAMES + 2);
    logic.update_weapon_laser_beam_objects();
    assert!(
        logic
            .host_object(bid)
            .map(|o| !o.is_alive() || o.status.destroyed)
            .unwrap_or(true)
    );
}

/// One original frame of the nexus' authored module order: SpawnBehavior and
/// QueueProductionExitUpdate each count update visits, so both must be driven
/// every frame (C++ visits them in module order).
fn tick_nexus_spawn_modules(logic: &mut GameLogic, nid: ObjectId) {
    let parent = logic.host_object(nid).unwrap();
    let metadata = parent.get_template().production_exit_metadata.unwrap();
    let before_spawn = parent.get_template().queue_exit_precedes_spawn_behavior();
    if before_spawn {
        logic.objects.get_mut(&nid).unwrap().tick_queue_exit(&metadata);
    }
    logic
        .update_spawn_behavior_with_effects(&mut Default::default())
        .unwrap();
    if !before_spawn {
        logic.objects.get_mut(&nid).unwrap().tick_queue_exit(&metadata);
    }
}

#[test]
fn angry_mob_spawns_member_objects_on_nexus() {
    use crate::game_logic::host_angry_mob::{
        ANGRY_MOB_INITIAL_MEMBERS, ANGRY_MOB_MAX_MEMBERS,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    logic.admit_default_locomotors_if_unadmitted();
    // Retail WeaponObjects.ini nexus: SpawnBehavior (SpawnNumber 10,
    // InitialBurst 5, ExitDelay 5000ms). Members exist only through that
    // authored module; a hand-built template has none to spawn from.
    let source = "Object GLAInfantryAngryMobNexus\nKindOf = INFANTRY SELECTABLE\nBody = ImmortalBody NexusBody\nMaxHealth = 99999\nInitialHealth = 99999\nEnd\nBehavior = AIUpdateInterface NexusAI\nEnd\nBehavior = SpawnBehavior Spawn\nSpawnNumber = 10\nSpawnReplaceDelay = 30000\nSpawnTemplateName = CombatMobMember\nInitialBurst = 5\nAggregateHealth = Yes\nExitByBudding = Yes\nEnd\nBehavior = QueueProductionExitUpdate Exit\nUnitCreatePoint = X:0 Y:0 Z:0\nNaturalRallyPoint = X:0 Y:0 Z:0\nExitDelay = 5000\nInitialBurst = 5\nEnd\nEnd\nObject CombatMobMember\nKindOf = INFANTRY SELECTABLE IGNORED_IN_GUI\nBody = ActiveBody Body\nMaxHealth = 50\nInitialHealth = 50\nEnd\nLocomotor = SET_NORMAL BasicHumanLocomotor\nBehavior = AIUpdateInterface MemberAI\nEnd\nBehavior = MobMemberSlavedUpdate Slave\nEnd\nEnd\n";
    logic
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "angry-mob-nexus.ini".into(),
                source.into(),
            )])
            .unwrap(),
        )
        .unwrap();
    assert!(logic.ensure_host_spawn_template("GLAInfantryAngryMobNexus"));
    let nid = logic
        .create_object(
            "GLAInfantryAngryMobNexus",
            Team::GLA,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .unwrap();
    // complete construction residual
    if let Some(o) = logic.objects.get_mut(&nid) {
        o.construction_percent = 1.0;
        o.status.under_construction = false;
    }
    logic.set_current_frame(1);
    tick_nexus_spawn_modules(&mut logic, nid);
    let _ = logic.update_angry_mobs();
    assert!(logic.angry_mobs().members_spawned >= 1);
    // C++ SpawnBehavior.cpp:221-243 replacement-times drain: the first
    // ANGRY_MOB_INITIAL_MEMBERS slots are due at sync, the rest stream in on
    // exit-delay dues. Advance through the replacement window to SpawnNumber.
    let members: Vec<_> = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.angry_mob_member && o.angry_mob_nexus_id == Some(nid))
        .collect();
    assert_eq!(
        members.len() as u32,
        ANGRY_MOB_INITIAL_MEMBERS,
        "initial fill spawns the immediate-due members"
    );
    assert!(
        members.iter().all(|m| m.template_name == "CombatMobMember"),
        "members are the authored SpawnTemplateName objects"
    );
    // ExitDelay 5000ms = 150 frames per replacement; all SpawnNumber members
    // are out by frame 900 (same cadence as the combat Angry Mob fixture).
    // SpawnBehavior is sparsely solved: one update call per frame.
    for frame in 2..=900 {
        logic.frame = frame;
        tick_nexus_spawn_modules(&mut logic, nid);
    }
    let _ = logic.update_angry_mobs();
    let members: Vec<_> = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.angry_mob_member && o.angry_mob_nexus_id == Some(nid))
        .collect();
    assert_eq!(
        members.len() as u32,
        ANGRY_MOB_MAX_MEMBERS,
        "replacement dues complete the SpawnNumber fill"
    );
    assert!(
        members.iter().all(|m| m.template_name == "CombatMobMember"),
        "members are the authored SpawnTemplateName objects"
    );

    // Rapid spawn already at SpawnNumber; replace-delay does not add more.
    logic.frame = 901;
    tick_nexus_spawn_modules(&mut logic, nid);
    let _ = logic.update_angry_mobs();
    let members2 = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.angry_mob_member && o.angry_mob_nexus_id == Some(nid))
        .count();
    assert_eq!(members2 as u32, ANGRY_MOB_MAX_MEMBERS);
    let _ = ANGRY_MOB_INITIAL_MEMBERS;

    // Follow nexus movement through the exact autonomous scan, not the former
    // orbit residual. MobMemberSlavedUpdate.cpp:51 desynchronizes construction
    // with GameLogicRandomValue(0,20); lines 163-166 preincrement that counter
    // and scan only when it reaches 16. There is no first-follow exemption:
    // only a scan can issue the catch-up aiMoveToPosition (lines 193-226), so
    // sixteen update frames are the worst-case scan window.
    if let Some((n, fixture_partition_n)) = logic.host_object_and_partition_mut(nid) {
        n.set_position_with_partition_owner(
            Vec3::new(50.0, 0.0, 20.0),
            0,
            &mut Default::default(),
            fixture_partition_n,
        );
    }
    for _ in 0..16 {
        logic.update_angry_mob_member_follow();
    }
    let mid = logic
        .host_objects()
        .registered_values()
        .find(|o| o.angry_mob_member)
        .unwrap()
        .id;
    let dest = logic
        .host_object(mid)
        .and_then(|o| o.movement.target_position)
        .expect("member must path-follow the nexus");
    assert!((dest.x - 50.0).abs() < 20.0 && (dest.z - 20.0).abs() < 20.0);

    // Master removal suicide is also pre-throttle: MobMemberSlavedUpdate.cpp
    // checks for a missing master and calls Object::kill before the 16-frame
    // scan gate (lines 121-128). Directly removing the master is therefore
    // enough; a dead-but-present ImmortalBody nexus is not the trigger.
    logic.destroy_object(nid).unwrap();
    logic.process_destroy_list();
    logic.update_angry_mob_member_follow();
    assert!(
        logic
            .host_object(mid)
            .is_some_and(|o| o.status.on_die_started),
        "missing master must start Object::kill semantics on the member"
    );
}

#[test]
fn countermeasures_divert_spawns_flare_objects() {
    use generals_sim::combat::countermeasures::{
        FLARE_LIFETIME_FRAMES, FLARE_TEMPLATE_NAME, VOLLEY_SIZE, try_divert_missile,
    };
    use crate::game_logic::host_upgrades::UPGRADE_AMERICA_COUNTERMEASURES;
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut jet = ThingTemplate::new("AmericaJetRaptor");
    jet.add_kind_of(KindOf::Aircraft).set_health(120.0);
    logic.templates.insert("AmericaJetRaptor".into(), jet);
    let air = logic
        .create_object("AmericaJetRaptor", Team::USA, Vec3::new(0.0, 40.0, 0.0))
        .unwrap();
    {
        let (o, fixture_partition_o) = logic.host_object_and_partition_mut(air).unwrap();
        o.applied_upgrades
            .insert(UPGRADE_AMERICA_COUNTERMEASURES.to_string());
        o.status.airborne_target = true;
        o.movement.velocity = Vec3::new(20.0, 0.0, 0.0);
        o.set_orientation_with_partition_owner(0.0, fixture_partition_o);
    }
    logic.countermeasures.ensure(air);

    // Force many rolls until a divert succeeds (deterministic seed space).
    let mut diverted = false;
    let mut diverted_frame = 0u32;
    for f in 0..64u32 {
        if try_divert_missile(
            &mut logic.countermeasures,
            air,
            ObjectId(900 + f),
            f,
            true,
            &logic.logic_random,
        ) {
            diverted = true;
            diverted_frame = f;
            break;
        }
    }
    assert!(diverted, "evasion residual must succeed within seed window");
    logic.frame = diverted_frame;
    logic.flush_countermeasure_flare_spawns();
    assert!(logic.countermeasures.flares_spawned > 0);
    let flares: Vec<_> = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.payload.countermeasure_flare)
        .collect();
    assert!(
        !flares.is_empty() && flares.len() as u32 <= VOLLEY_SIZE,
        "volley must spawn CountermeasureFlare objects, got {}",
        flares.len()
    );
    assert!(
        flares
            .iter()
            .all(|o| o.template_name == FLARE_TEMPLATE_NAME)
    );
    assert!(
        flares.iter().all(|o| {
            let p = o.get_position();
            (p.x).abs() < 0.01 && (p.z).abs() < 0.01 && (p.y - 40.0).abs() < 0.01
        }),
        "C++ launchVolley spawns at aircraft position, not a static ring"
    );
    assert!(
        flares.iter().any(|o| o.movement.velocity.length() > 1.0),
        "flares must inherit jet velocity plus volley motive"
    );
    let fid = flares[0].id;
    logic.frame = logic.frame.saturating_add(FLARE_LIFETIME_FRAMES + 2);
    logic.update_countermeasure_flare_objects();
    assert!(
        logic
            .host_object(fid)
            .map(|o| !o.is_alive() || o.status.destroyed)
            .unwrap_or(true)
    );
}

#[test]
fn aurora_fuel_air_impact_spawns_gas_object() {
    use crate::game_logic::host_aurora_bomb::{
        AURORA_FUEL_AIR_DIVE_IMPACT_FRAMES, HostAuroraBombKind,
    };
    use crate::game_logic::host_fuel_air_gas_slow_death::{
        AIRF_AURORA_BOMB_GAS_OBJECT, FUEL_AIR_GAS_DESTRUCTION_DELAY_FRAMES,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut jet = ThingTemplate::new("AirF_AmericaJetAurora");
    jet.add_kind_of(KindOf::Aircraft).set_health(80.0);
    logic.templates.insert("AirF_AmericaJetAurora".into(), jet);
    let mut tgt = ThingTemplate::new("GLATunnelNetwork");
    // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.
    tgt.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    tgt.add_kind_of(KindOf::Structure).set_health(2000.0);
    logic.templates.insert("GLATunnelNetwork".into(), tgt);

    let src = logic
        .create_object(
            "AirF_AmericaJetAurora",
            Team::USA,
            Vec3::new(0.0, 50.0, 0.0),
        )
        .unwrap();
    let building = logic
        .create_object("GLATunnelNetwork", Team::GLA, Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    let hp_before = logic.host_object(building).unwrap().health.current;

    let mid = logic.aurora_bombs.queue(
        HostAuroraBombKind::FuelAir,
        src,
        Team::USA,
        Vec3::new(30.0, 0.0, 0.0),
        logic.frame,
    );
    assert!(mid > 0);
    logic.frame = logic
        .frame
        .saturating_add(AURORA_FUEL_AIR_DIVE_IMPACT_FRAMES);
    let _ = logic.update_aurora_bombs();

    assert!(logic.aurora_fuel_air_gas_spawned >= 1);
    let gas = logic
        .host_objects()
        .registered_values()
        .find(|o| o.template_name == AIRF_AURORA_BOMB_GAS_OBJECT)
        .expect("AirF_AuroraBombGas");
    assert!(gas.fuel_air_gas_slow_death.is_some());
    let gid = gas.id;
    // Immediate blast should not have nuked the building before gas SlowDeath FINAL.
    let hp_mid = logic.host_object(building).unwrap().health.current;
    assert_eq!(
        hp_mid, hp_before,
        "gas path defers primary blast to SlowDeath"
    );

    // Advance gas SlowDeath phase-by-phase (one event per update residual).
    for _ in 0..(FUEL_AIR_GAS_DESTRUCTION_DELAY_FRAMES + 4) {
        logic.frame = logic.frame.saturating_add(1);
        logic.update_fuel_air_gas_slow_death().unwrap();
    }
    assert!(
        logic.fuel_air_gas_reg.final_detonations > 0 || logic.fuel_air_gas_reg.midpoint_flames > 0,
        "gas SlowDeath must tick midpoint/final residual"
    );
    assert!(
        logic
            .host_object(gid)
            .map(|o| {
                !o.is_alive()
                    || o.status.destroyed
                    || o.fuel_air_gas_slow_death
                        .as_ref()
                        .map(|d| d.is_complete())
                        .unwrap_or(false)
            })
            .unwrap_or(true),
        "gas object completes SlowDeath residual"
    );
    let _ = (building, hp_before);
}
