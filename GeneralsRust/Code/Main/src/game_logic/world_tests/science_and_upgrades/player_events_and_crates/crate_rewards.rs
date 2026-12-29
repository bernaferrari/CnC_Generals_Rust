use super::*;

#[test]
fn shroud_crate_reveals_map_for_picker_player() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "U", true));
    let mut t = ThingTemplate::new("Scout");
    t.add_kind_of(KindOf::Infantry);
    let uid = ObjectId(5201);
    logic.objects.insert(uid, {
        let mut o = Object::new(t, uid, Team::USA);
        o.owner_player_id = Some(0);
        o.set_position(glam::Vec3::ZERO);
        o
    });
    // NON-permanent reveal parked in the FOW shroud manager, never the
    // permanent partition latch (partition_manager.rs internal test pins
    // that separation).
    let reveal_queued = |world: &GameLogic, player_id: u32| {
        world
            .services.world_services
            .shroud()
            .lock()
            .map(|mgr| {
                mgr.snapshot_state()
                    .pending_full_reveal_players
                    .contains(&player_id)
            })
            .unwrap_or(false)
    };
    assert!(!reveal_queued(&logic, 0));
    assert!(logic.execute_shroud_crate_behavior(uid));
    assert!(
        reveal_queued(&logic, 0),
        "shroud crate reveal must reach FOW"
    );
    // Idempotent
    assert!(logic.execute_shroud_crate_behavior(uid));
    assert!(reveal_queued(&logic, 0));
}

#[test]
fn shroud_crate_collide_path() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(2, Team::GLA, "G", true));
    let mut ut = ThingTemplate::new("GUnit");
    ut.add_kind_of(KindOf::Infantry);
    let uid = ObjectId(5210);
    logic.objects.insert(uid, {
        let mut o = Object::new(ut, uid, Team::GLA);
        o.owner_player_id = Some(2);
        o.set_position(glam::Vec3::ZERO);
        o
    });
    let cid = ObjectId(5211);
    let mut ct = ThingTemplate::new("ShroudCrate");
    ct.geometry.geometry_info = crate::game_logic::thing::HostGeometryInfo {
        geom_type: crate::game_logic::thing::HostGeometryType::Cylinder,
        is_small: true,
        height: 6.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic.definitions.templates.insert("ShroudCrate".into(), ct.clone());
    logic.objects.insert(cid, {
        let mut o = Object::new(ct, cid, Team::Neutral);
        o.set_position(glam::Vec3::new(4.0, 0.0, 0.0));
        o
    });
    logic.economy.income.host_money_crates.register_shroud_crate(cid);
    logic.update_money_crate_collides();
    // C++ revealMapForPlayer lands in the FOW shroud manager (GLA slot 2),
    // not in the permanent partition latch.
    let reveal_queued = logic
        .services.world_services
        .shroud()
        .lock()
        .map(|mgr| {
            mgr.snapshot_state()
                .pending_full_reveal_players
                .contains(&2)
        })
        .unwrap_or(false);
    assert!(reveal_queued, "shroud crate reveal must reach FOW for GLA");
    assert!(!logic.economy.income.host_money_crates.contains(cid));
}

#[test]
fn heal_crate_heals_all_team_objects() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    // C++ heal scope is the picker's controlling player; give USA one slot.
    logic.add_player(Player::new(0, Team::USA, "U", true));
    logic.add_player(Player::new(1, Team::GLA, "E", false));
    let mut t = ThingTemplate::new("H1");
    t.add_kind_of(KindOf::Infantry);
    let a = ObjectId(5101);
    logic.objects.insert(a, {
        let mut o = Object::new(t.clone(), a, Team::USA);
        o.owner_player_id = Some(0);
        o.active_body_ledger.health.current = 10.0;
        o.active_body_ledger.health.maximum = 100.0;
        o
    });
    let b = ObjectId(5102);
    logic.objects.insert(b, {
        let mut o = Object::new(t, b, Team::USA);
        o.owner_player_id = Some(0);
        o.active_body_ledger.health.current = 50.0;
        o.active_body_ledger.health.maximum = 100.0;
        o
    });
    // Enemy not healed
    let mut et = ThingTemplate::new("E");
    et.add_kind_of(KindOf::Infantry);
    let e = ObjectId(5103);
    logic.objects.insert(e, {
        let mut o = Object::new(et, e, Team::GLA);
        o.owner_player_id = Some(1);
        o.active_body_ledger.health.current = 5.0;
        o.active_body_ledger.health.maximum = 100.0;
        o
    });
    let n = logic.execute_heal_crate_behavior(a);
    assert_eq!(n, 2);
    assert_eq!(logic.objects[&a].active_body_ledger.health.current, 100.0);
    assert_eq!(logic.objects[&b].active_body_ledger.health.current, 100.0);
    assert_eq!(logic.objects[&e].active_body_ledger.health.current, 5.0);
}

#[test]
fn unit_crate_spawns_units_for_picker_team() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    // Retail UnitCrate spawns via the loaded ThingFactory; register the
    // spawned unit template like the other harness fixtures do.
    let mut crusader = ThingTemplate::new("AmericaTankCrusader");
    crusader.add_kind_of(KindOf::Vehicle);
    logic
        .definitions.templates
        .insert("AmericaTankCrusader".into(), crusader);
    let mut t = ThingTemplate::new("Picker");
    t.add_kind_of(KindOf::Infantry);
    let pid = ObjectId(5110);
    logic.objects.insert(pid, {
        let mut o = Object::new(t, pid, Team::USA);
        o.set_position(glam::Vec3::ZERO);
        o
    });
    let before = logic.objects.registered_len();
    let n = logic.execute_unit_crate_behavior(pid, "AmericaTankCrusader", 2);
    assert_eq!(n, 2);
    assert_eq!(logic.objects.registered_len(), before + 2);
    let spawned: Vec<_> = logic
        .objects
        .registered_values()
        .filter(|o| o.identity.template_name.contains("Crusader"))
        .collect();
    assert_eq!(spawned.len(), 2);
    assert!(spawned.iter().all(|o| o.team == Team::USA));
}

#[test]
fn heal_crate_collide_path() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "U", true));
    let mut ut = ThingTemplate::new("U");
    ut.add_kind_of(KindOf::Infantry);
    let uid = ObjectId(5120);
    logic.objects.insert(uid, {
        let mut o = Object::new(ut, uid, Team::USA);
        o.owner_player_id = Some(0);
        o.set_position(glam::Vec3::ZERO);
        o.active_body_ledger.health.current = 1.0;
        o.active_body_ledger.health.maximum = 80.0;
        o
    });
    let cid = ObjectId(5121);
    let mut ct = ThingTemplate::new("HealCrate");
    ct.geometry.geometry_info = crate::game_logic::thing::HostGeometryInfo {
        geom_type: crate::game_logic::thing::HostGeometryType::Cylinder,
        is_small: true,
        height: 6.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic.definitions.templates.insert("HealCrate".into(), ct.clone());
    logic.objects.insert(cid, {
        let mut o = Object::new(ct, cid, Team::Neutral);
        o.set_position(glam::Vec3::new(3.0, 0.0, 0.0));
        o
    });
    logic.economy.income.host_money_crates.register_heal_crate(cid);
    logic.update_money_crate_collides();
    assert_eq!(logic.objects[&uid].active_body_ledger.health.current, 80.0);
    assert!(!logic.economy.income.host_money_crates.contains(cid));
}

#[test]
fn veterancy_crate_levels_picker_and_ally_in_range() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "U", true));

    let mut t1 = ThingTemplate::new("R1");
    t1.add_kind_of(KindOf::Infantry);
    t1.veterancy.is_trainable = true;
    let a = ObjectId(5001);
    logic.objects.insert(a, {
        let mut o = Object::new(t1, a, Team::USA);
        o.set_position(glam::Vec3::ZERO);
        o
    });
    let mut t2 = ThingTemplate::new("R2");
    t2.add_kind_of(KindOf::Infantry);
    t2.veterancy.is_trainable = true;
    let b = ObjectId(5002);
    logic.objects.insert(b, {
        let mut o = Object::new(t2, b, Team::USA);
        o.set_position(glam::Vec3::new(50.0, 0.0, 0.0));
        o
    });
    // Far ally outside 100 range
    let mut t3 = ThingTemplate::new("R3");
    t3.add_kind_of(KindOf::Infantry);
    t3.veterancy.is_trainable = true;
    let c = ObjectId(5003);
    logic.objects.insert(c, {
        let mut o = Object::new(t3, c, Team::USA);
        o.set_position(glam::Vec3::new(300.0, 0.0, 0.0));
        o
    });
    let crate_id = ObjectId(5000);
    let ct = ThingTemplate::new("PilotCrate");
    logic.objects.insert(crate_id, {
        let mut o = Object::new(ct, crate_id, Team::USA);
        o.set_position(glam::Vec3::ZERO);
        o.targeting.target = Some(a);
        o
    });

    let n = logic.execute_veterancy_crate_behavior(crate_id, a, 100.0, 1);
    assert!(n >= 2, "picker + near ally, got {n}");
    use crate::game_logic::VeterancyLevel;
    assert_ne!(logic.objects[&a].veterancy.experience.level, VeterancyLevel::Rookie);
    assert_ne!(logic.objects[&b].veterancy.experience.level, VeterancyLevel::Rookie);
    assert_eq!(logic.objects[&c].veterancy.experience.level, VeterancyLevel::Rookie);
}

#[test]
fn veterancy_crate_range_uses_controller_not_team_and_has_no_kind_prefilter() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, VeterancyLevel};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "U", true));
    logic.add_player(Player::new(1, Team::USA, "Other", true));

    fn trainable_template(name: &str, kind: KindOf) -> ThingTemplate {
        let mut template = ThingTemplate::new(name);
        template.add_kind_of(kind);
        template.veterancy.is_trainable = true;
        template
    }

    let picker = ObjectId(5101);
    logic.objects.insert(picker, {
        let mut o = Object::new(trainable_template("CratePicker", KindOf::Infantry), picker, Team::USA);
        o.owner_player_id = Some(0);
        o.set_position(glam::Vec3::ZERO);
        o
    });
    let cross_team_same_player = ObjectId(5102);
    logic.objects.insert(cross_team_same_player, {
        // Team affiliation is not the C++ PartitionFilterSamePlayer test:
        // this object shares the picker's controlling Player despite another faction team.
        let mut o = Object::new(trainable_template("CrossTeamOwned", KindOf::Infantry), cross_team_same_player, Team::China);
        o.owner_player_id = Some(0);
        o.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
        o
    });
    let trainable_structure = ObjectId(5103);
    logic.objects.insert(trainable_structure, {
        // C++ does not prefilter structures or UNDER_CONSTRUCTION out of the
        // range scan. gainExpForLevel itself is the only admission gate.
        let mut o = Object::new(trainable_template("TrainableStructure", KindOf::Structure), trainable_structure, Team::USA);
        o.owner_player_id = Some(0);
        o.status.under_construction = true;
        o.set_position(glam::Vec3::new(30.0, 0.0, 0.0));
        o
    });
    let other_controller = ObjectId(5104);
    logic.objects.insert(other_controller, {
        let mut o = Object::new(trainable_template("OtherController", KindOf::Infantry), other_controller, Team::USA);
        o.owner_player_id = Some(1);
        o.set_position(glam::Vec3::new(40.0, 0.0, 0.0));
        o
    });
    let crate_id = ObjectId(5100);
    logic.objects.insert(crate_id, {
        let mut o = Object::new(ThingTemplate::new("LevelCrate"), crate_id, Team::Neutral);
        o.targeting.target = Some(picker);
        o
    });

    let n = logic.execute_veterancy_crate_behavior(crate_id, picker, 100.0, 1);
    assert_eq!(n, 3);
    assert_eq!(logic.objects[&picker].veterancy.experience.level, VeterancyLevel::Veteran);
    assert_eq!(logic.objects[&cross_team_same_player].veterancy.experience.level, VeterancyLevel::Veteran);
    assert_eq!(logic.objects[&trainable_structure].veterancy.experience.level, VeterancyLevel::Veteran);
    assert_eq!(logic.objects[&other_controller].veterancy.experience.level, VeterancyLevel::Rookie);
}

#[test]
fn veterancy_crate_range_requires_same_off_map_status() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, VeterancyLevel};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "U", true));

    let mut template = ThingTemplate::new("MapStatusInfantry");
    template.add_kind_of(KindOf::Infantry);
    template.veterancy.is_trainable = true;
    let picker = ObjectId(5111);
    logic.objects.insert(picker, {
        let mut o = Object::new(template.clone(), picker, Team::USA);
        o.owner_player_id = Some(0);
        o.set_position(glam::Vec3::ZERO);
        o
    });
    let off_map_peer = ObjectId(5112);
    logic.objects.insert(off_map_peer, {
        let mut o = Object::new(template, off_map_peer, Team::USA);
        o.owner_player_id = Some(0);
        o.status.off_map = true;
        o.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
        o
    });
    let crate_id = ObjectId(5110);
    logic.objects.insert(crate_id, {
        let mut o = Object::new(ThingTemplate::new("LevelCrate"), crate_id, Team::Neutral);
        o.targeting.target = Some(picker);
        o
    });

    let n = logic.execute_veterancy_crate_behavior(crate_id, picker, 100.0, 1);
    assert_eq!(n, 1);
    assert_eq!(logic.objects[&picker].veterancy.experience.level, VeterancyLevel::Veteran);
    assert_eq!(logic.objects[&off_map_peer].veterancy.experience.level, VeterancyLevel::Rookie);
}

#[test]
fn level_up_crate_collide_path() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, VeterancyLevel};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "U", true));
    let mut ut = ThingTemplate::new("Unit");
    ut.add_kind_of(KindOf::Infantry);
    ut.veterancy.is_trainable = true;
    let uid = ObjectId(5010);
    logic.objects.insert(uid, {
        let mut o = Object::new(ut, uid, Team::USA);
        o.set_position(glam::Vec3::ZERO);
        o
    });
    let cid = ObjectId(5011);
    let mut ct = ThingTemplate::new("SmallLevelUpCrate");
    ct.geometry.geometry_info = crate::game_logic::thing::HostGeometryInfo {
        geom_type: crate::game_logic::thing::HostGeometryType::Cylinder,
        is_small: true,
        height: 6.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic
        .definitions.templates
        .insert("SmallLevelUpCrate".into(), ct.clone());
    logic.objects.insert(cid, {
        let mut o = Object::new(ct, cid, Team::Neutral);
        o.set_position(glam::Vec3::new(5.0, 0.0, 0.0));
        o
    });
    logic.economy.income.host_money_crates.register_level_up_crate(cid, 0.0, 1);
    logic.update_money_crate_collides();
    assert_eq!(logic.objects[&uid].veterancy.experience.level, VeterancyLevel::Rookie);
    assert!(
        logic.economy.income.host_money_crates.contains(cid),
        "static map crate has no AI goal so C++ leaves it inert"
    );
}

#[test]
fn veterancy_crate_ai_goal_grants_and_consumes() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, VeterancyLevel};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "U", true));
    let mut ut = ThingTemplate::new("Unit");
    ut.add_kind_of(KindOf::Infantry);
    ut.veterancy.is_trainable = true;
    let uid = ObjectId(5012);
    logic.objects.insert(uid, {
        let mut o = Object::new(ut, uid, Team::USA);
        o.set_position(glam::Vec3::ZERO);
        o
    });
    let cid = ObjectId(5013);
    let mut ct = ThingTemplate::new("SmallLevelUpCrate");
    ct.geometry.geometry_info = crate::game_logic::thing::HostGeometryInfo {
        geom_type: crate::game_logic::thing::HostGeometryType::Cylinder,
        is_small: true,
        height: 6.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic
        .definitions.templates
        .insert("SmallLevelUpCrate".into(), ct.clone());
    logic.objects.insert(cid, {
        let mut o = Object::new(ct, cid, Team::Neutral);
        o.set_position(glam::Vec3::new(5.0, 0.0, 0.0));
        o.targeting.target = Some(uid);
        o
    });
    logic.economy.income.host_money_crates.register_level_up_crate(cid, 0.0, 1);
    logic.update_money_crate_collides();
    assert_ne!(logic.objects[&uid].veterancy.experience.level, VeterancyLevel::Rookie);
    assert!(!logic.economy.income.host_money_crates.contains(cid));
}

#[test]
fn slave_drone_attach_inherits_master_rank() {
    use crate::game_logic::host_slave_drones::SlaveDroneKind;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, VeterancyLevel};
    let mut logic = GameLogic::new();
    super::super::super::super::world_combat::slaved_update_tests::install_slave_fixture(
        &mut logic,
        crate::game_logic::host_slave_drones::SlaveDroneKind::Scout,
    );
    // C++ Object::createObject assigns every Object its spawn birth;
    // a hand-inserted master (visual_object_generation == 0) fails
    // spawn_identity_matches, so attach through a real create_object.
    let mid = logic
        .create_object("AmericaVehicleHumvee", Team::USA, glam::Vec3::ZERO)
        .expect("humvee master");
    let _ = logic
        .objects
        .get_mut(&mid)
        .expect("humvee")
        .set_min_veterancy_level(
            VeterancyLevel::Elite,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            &mut crate::game_logic::VeterancyFeedback::standalone(),
        );
    let drone = logic
        .attach_slave_drone(mid, SlaveDroneKind::Scout)
        .expect("scout attach");
    assert_eq!(
        logic.objects[&drone].veterancy.experience.level,
        VeterancyLevel::Elite,
        "drone must inherit Humvee rank"
    );
}

#[test]
fn heroic_unit_does_not_consume_promotion_crate() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, VeterancyLevel};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "U", true));
    let mut ut = ThingTemplate::new("Hero");
    ut.add_kind_of(KindOf::Infantry);
    ut.veterancy.is_trainable = true;
    let uid = ObjectId(5020);
    logic.objects.insert(uid, {
        let mut o = Object::new(ut, uid, Team::USA);
        o.set_position(glam::Vec3::ZERO);
        o.veterancy.experience.level = VeterancyLevel::Heroic;
        o
    });
    let cid = ObjectId(5021);
    let mut ct = ThingTemplate::new("SmallLevelUpCrate");
    ct.geometry.geometry_info = crate::game_logic::thing::HostGeometryInfo {
        geom_type: crate::game_logic::thing::HostGeometryType::Cylinder,
        is_small: true,
        height: 6.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic
        .definitions.templates
        .insert("SmallLevelUpCrate".into(), ct.clone());
    logic.objects.insert(cid, {
        let mut o = Object::new(ct, cid, Team::Neutral);
        o.set_position(glam::Vec3::new(5.0, 0.0, 0.0));
        o
    });
    logic.economy.income.host_money_crates.register_level_up_crate(cid, 0.0, 1);
    logic.update_money_crate_collides();
    assert_eq!(logic.objects[&uid].veterancy.experience.level, VeterancyLevel::Heroic);
    assert!(
        logic.economy.income.host_money_crates.contains(cid),
        "C++ isValidToExecute false must leave the crate"
    );
}

#[test]
fn flying_unit_does_not_consume_promotion_crate() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, VeterancyLevel};
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
    let mut ut = ThingTemplate::new("AmericaJetRaptor");
    ut.add_kind_of(KindOf::Aircraft);
    ut.add_kind_of(KindOf::Vehicle);
    ut.veterancy.is_trainable = true;
    let uid = ObjectId(5022);
    logic.objects.insert(uid, {
        let mut o = Object::new(ut, uid, Team::USA);
        o.set_position(glam::Vec3::new(0.0, 700.0, 0.0));
        o.motion.surface.ground_height = 0.0;
        o.veterancy.experience.level = VeterancyLevel::Rookie;
        o
    });
    let cid = ObjectId(5023);
    let mut ct = ThingTemplate::new("SmallLevelUpCrate");
    ct.geometry.geometry_info = crate::game_logic::thing::HostGeometryInfo {
        geom_type: crate::game_logic::thing::HostGeometryType::Cylinder,
        is_small: true,
        height: 6.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic
        .definitions.templates
        .insert("SmallLevelUpCrate".into(), ct.clone());
    logic.objects.insert(cid, {
        let mut o = Object::new(ct, cid, Team::Neutral);
        o.set_position(glam::Vec3::new(5.0, 0.0, 0.0));
        o
    });
    logic.economy.income.host_money_crates.register_level_up_crate(cid, 0.0, 1);
    logic.update_money_crate_collides();
    assert_eq!(logic.objects[&uid].veterancy.experience.level, VeterancyLevel::Rookie);
    assert!(
        logic.economy.income.host_money_crates.contains(cid),
        "airborne picker must leave the crate"
    );
}

#[test]
fn salvage_crate_only_salvager_picks_up() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::GLA, "G", true));
    // Retail SalvageCrate PickupScience = SCIENCE_GLA; GLA players hold it
    // intrinsically (PlayerTemplate intrinsic science, Player::init).
    logic
        .roster.players
        .get_mut(&0)
        .expect("gla player")
        .unlocked_sciences
        .insert("SCIENCE_GLA".into());

    let mut st = ThingTemplate::new("Scorp");
    st.add_kind_of(KindOf::Vehicle);
    st.add_kind_of(KindOf::Salvager);
    st.add_kind_of(KindOf::WeaponSalvager);
    let sid = ObjectId(4801);
    logic.objects.insert(sid, {
        let mut o = Object::new(st, sid, Team::GLA);
        o.owner_player_id = Some(0);
        o.set_position(glam::Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 50.0,
                ..Default::default()
            },
        );
        o
    });

    // Non-salvager nearby
    let mut it = ThingTemplate::new("Inf");
    it.add_kind_of(KindOf::Infantry);
    let iid = ObjectId(4802);
    logic.objects.insert(iid, {
        let mut o = Object::new(it, iid, Team::GLA);
        o.set_position(glam::Vec3::new(5.0, 0.0, 0.0));
        o
    });

    let cid = ObjectId(4803);
    let mut ct = ThingTemplate::new("SalvageCrate");
    logic.definitions.templates.insert("SalvageCrate".into(), ct.clone());
    logic.objects.insert(cid, {
        let mut o = Object::new(ct, cid, Team::Neutral);
        o.set_position(glam::Vec3::new(2.0, 0.0, 0.0));
        o
    });
    logic.economy.income.host_money_crates.register_salvage_crate(cid, 50);

    logic.update_money_crate_collides();
    // Crate consumed by salvager
    assert!(
        !logic.economy.income.host_money_crates.contains(cid) || logic.objects.get(&cid).is_none(),
        "salvage crate should be picked"
    );
    let scorp = &logic.objects[&sid];
    // Weapon chance is 100% retail → weapon upgrade
    assert!(
        scorp.weapon_crate_upgrade() >= 1
            || logic
                .roster.players
                .values()
                .any(|p| p.team == Team::GLA && p.resources.supplies > 10_000),
        "expected weapon upgrade or money residual"
    );
}

#[test]
fn salvage_money_floating_text_uses_player_color() {
    use crate::game_logic::{
        KindOf, Object, ObjectId, Player, Team, ThingTemplate, VeterancyLevel,
    };
    let mut logic = GameLogic::new();
    let mut player = Player::new(0, Team::GLA, "G", true);
    player.color_rgb = (255, 0, 0);
    player.unlocked_sciences.insert("SCIENCE_GLA".into());
    logic.roster.players.insert(0, player);

    let mut st = ThingTemplate::new("Tech");
    st.add_kind_of(KindOf::Vehicle);
    st.add_kind_of(KindOf::Salvager);
    let sid = ObjectId(4821);
    logic.objects.insert(sid, {
        let mut o = Object::new(st, sid, Team::GLA);
        o.set_position(glam::Vec3::ZERO);
        o.owner_player_id = Some(0);
        o.veterancy.experience.level = VeterancyLevel::Heroic;
        o
    });

    let cid = ObjectId(4822);
    let ct = ThingTemplate::new("SalvageCrate");
    logic.definitions.templates.insert("SalvageCrate".into(), ct.clone());
    logic.objects.insert(cid, {
        let mut o = Object::new(ct, cid, Team::Neutral);
        o.set_position(glam::Vec3::new(2.0, 0.0, 0.0));
        o
    });
    logic.economy.income.host_money_crates.register_salvage_crate(cid, 50);
    logic.update_money_crate_collides();

    let texts = &logic.host_money_crates().money_floating_texts;
    assert_eq!(texts.len(), 1, "salvage doMoney emits one GUI:AddCash");
    assert_eq!(texts[0].amount, 50);
    assert_eq!(texts[0].text_key, "GUI:AddCash");
    assert_eq!(texts[0].color_rgba, (255, 0, 0, 230));
    assert!((texts[0].position.y - 10.0).abs() < 0.01);
}

#[test]
fn execute_salvage_weapon_then_money() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("WS");
    t.add_kind_of(KindOf::WeaponSalvager);
    t.add_kind_of(KindOf::Salvager);
    let id = ObjectId(4810);
    logic.objects.insert(id, {
        let mut o = Object::new(t, id, Team::GLA);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 20.0,
                ..Default::default()
            },
        );
        o
    });
    let (kind, money) = logic.execute_salvage_crate_behavior(id, 40);
    assert_eq!(kind, "weapon");
    assert_eq!(money, 0);
    assert_eq!(logic.objects[&id].weapon_crate_upgrade(), 1);
    // Second upgrade
    let (kind, _) = logic.execute_salvage_crate_behavior(id, 40);
    assert_eq!(kind, "weapon");
    assert_eq!(logic.objects[&id].weapon_crate_upgrade(), 2);
    // Fully upgraded → money (weapon chance may still roll but upgrade maxed goes to level/money)
    let (kind, money) = logic.execute_salvage_crate_behavior(id, 40);
    assert!(kind == "level" || kind == "money", "got {kind}");
    if kind == "money" {
        assert_eq!(money, 40);
    }
}
