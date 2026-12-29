use super::*;

#[test]
fn crate_death_uses_receiving_world_definitions_after_reset() {
    use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};
    use game_engine::common::ini::{ParsedCrateCreationEntry, ParsedCrateTemplate};

    fn definition(name: &str, drop: &str) -> ParsedCrateTemplate {
        let mut template = ParsedCrateTemplate::new(name.into());
        template.creation_chance = 1.0;
        template.possible_crates.push(ParsedCrateCreationEntry {
            crate_name: drop.into(),
            crate_chance: 1.0,
        });
        template
    }

    fn die(world: &mut GameLogic, id: u32, name: &str) {
        world.with_own_services_mut(|world| {
            let id = ObjectId(id);
            let mut template = ThingTemplate::new("CrateVictim");
            template.add_create_crate_data(name);
            let mut victim = Object::new(template, id, Team::USA);
            victim.active_body_ledger.health.current = 0.0;
            victim.status.destroyed = true;
            world.objects.insert(id, victim);
            let _ = world.mark_object_for_destruction(id, None);
            world.process_destroy_list();
            assert!(!world.objects.contains_key(&id));
        });
    }

    fn count(world: &GameLogic, name: &str) -> usize {
        world.objects.registered_values().filter(|object| object.thing().template.name == name).count()
    }

    let mut a = GameLogic::new();
    let mut b = GameLogic::new();
    {
        let mut gameplay = a.services.world_services.common().ini.gameplay_defs.write();
        let defs = &mut gameplay.crate_system;
        defs.insert(definition("Shared", "A_Drop"));
        defs.insert(definition("OnlyA", "A_OnlyDrop"));
    }
    b.services.world_services.common().ini.gameplay_defs.write().crate_system.insert(definition("Shared", "B_Drop"));

    die(&mut a, 47101, "Shared");
    die(&mut b, 47102, "Shared");
    die(&mut b, 47103, "OnlyA");
    assert_eq!(count(&a, "A_Drop"), 1);
    assert_eq!(count(&b, "B_Drop"), 1);
    assert_eq!(count(&b, "A_Drop"), 0);
    assert_eq!(count(&b, "A_OnlyDrop"), 0);

    {
        let mut gameplay = b.services.world_services.common().ini.gameplay_defs.write();
        let defs = &mut gameplay.crate_system;
        defs.reset();
        defs.insert(definition("Shared", "B_Replacement"));
    }
    die(&mut b, 47104, "Shared");
    die(&mut a, 47105, "Shared");
    die(&mut a, 47106, "OnlyA");
    assert_eq!(count(&b, "B_Drop"), 1);
    assert_eq!(count(&b, "B_Replacement"), 1);
    assert_eq!(count(&a, "A_Drop"), 2);
    assert_eq!(count(&a, "A_OnlyDrop"), 1);
    assert_eq!(count(&a, "B_Replacement"), 0);
}

#[test]
fn create_crate_die_spawns_salvage_and_notifies_ai() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::China, "AI", false));

    // Killer AI unit — retail SalvageCrateData KilledByType = SALVAGER
    let mut kt = ThingTemplate::new("AiKiller");
    kt.add_kind_of(KindOf::Infantry);
    kt.add_kind_of(KindOf::Salvager);
    let kid = ObjectId(4701);

    logic.objects.insert(kid, {
        let mut o = Object::new(kt, kid, Team::China);
        o.set_position(glam::Vec3::new(10.0, 0.0, 0.0));
        o
    });

    // Victim with CreateCrateDie SalvageCrateData
    let mut vt = ThingTemplate::new("VicCrate");
    vt.add_kind_of(KindOf::Vehicle);
    vt.add_create_crate_data("SalvageCrateData");
    let vid = ObjectId(4702);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.set_position(glam::Vec3::new(0.0, 0.0, 0.0));
        o.condition.damage.last_damage_source = Some(kid);
        o.active_body_ledger.health.current = 0.0;
        o.status.destroyed = true;
        o
    });

    let _ = logic.mark_object_for_destruction(vid, Some(Team::China));
    logic.process_destroy_list();

    // Victim gone
    assert!(logic.objects.get(&vid).is_none());
    // At least one money crate registered
    assert!(
        logic.economy.income.host_money_crates.crate_count() >= 1,
        "expected salvage crate spawn"
    );
    // AI killer notified
    assert!(
        logic.objects[&kid].orders.crate_created.is_some(),
        "computer killer should be notified"
    );
}

#[test]
fn create_crate_die_skips_allied_players_not_same_faction() {
    // C++ CreateCrateDie.cpp:55-56 killer->getRelationship(me)==ALLIES.
    // 2v2 USA+China share alliance_team; faction Team equality is not required.
    use crate::game_logic::{KindOf, Object, ObjectId, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut usa = Player::new(0, Team::USA, "USA", true);
    let mut china = Player::new(1, Team::China, "China", false);
    usa.alliance_team = 1;
    china.alliance_team = 1;
    logic.add_player(usa);
    logic.add_player(china);

    let mut kt = ThingTemplate::new("AllyKiller");
    kt.add_kind_of(KindOf::Infantry);
    let kid = ObjectId(4710);
    logic.objects.insert(kid, {
        let mut o = Object::new(kt, kid, Team::China);
        o.owner_player_id = Some(1);
        o
    });

    let mut vt = ThingTemplate::new("VicAllyHeal");
    vt.add_create_crate_data("HealCrateData");
    let vid = ObjectId(4711);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.owner_player_id = Some(0);
        o.condition.damage.last_damage_source = Some(kid);
        o.status.destroyed = true;
        o
    });
    let _ = logic.mark_object_for_destruction(vid, Some(Team::China));
    logic.process_destroy_list();
    assert_eq!(
        logic.economy.income.host_money_crates.crate_count(),
        0,
        "ALLIES relationship must suppress crate, not Team equality"
    );
}

#[test]
fn create_crate_die_allows_ffa_same_faction_kill() {
    // Two USA players on different alliance_team are ENEMIES — crate may spawn.
    use crate::game_logic::{KindOf, Object, ObjectId, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut a = Player::new(0, Team::USA, "USA-A", true);
    let mut b = Player::new(1, Team::USA, "USA-B", false);
    a.alliance_team = 1;
    b.alliance_team = 2;
    logic.add_player(a);
    logic.add_player(b);

    let mut kt = ThingTemplate::new("FfaKiller");
    kt.add_kind_of(KindOf::Infantry);
    let kid = ObjectId(4728);
    logic.objects.insert(kid, {
        let mut o = Object::new(kt, kid, Team::USA);
        o.owner_player_id = Some(1);
        o
    });

    let mut vt = ThingTemplate::new("VicFfaHeal");
    vt.add_create_crate_data("HealCrateData");
    let vid = ObjectId(4729);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.owner_player_id = Some(0);
        o.condition.damage.last_damage_source = Some(kid);
        o.status.destroyed = true;
        o
    });
    let _ = logic.mark_object_for_destruction(vid, Some(Team::USA));
    logic.process_destroy_list();
    assert!(
        logic.economy.income.host_money_crates.crate_count() >= 1,
        "FFA same-faction kill is not ALLIES; crate must spawn"
    );
}

#[test]
fn create_crate_die_skips_non_salvager_for_salvage_crate() {
    // C++ CreateCrateDie.cpp:72-73 — SalvageCrateData KilledByType = SALVAGER.
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::China, "AI", false));
    let mut kt = ThingTemplate::new("RangerKiller");
    kt.add_kind_of(KindOf::Infantry);
    let kid = ObjectId(4720);
    logic.objects.insert(kid, Object::new(kt, kid, Team::China));

    let mut vt = ThingTemplate::new("VicNoSalvage");
    vt.add_create_crate_data("SalvageCrateData");
    let vid = ObjectId(4721);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.condition.damage.last_damage_source = Some(kid);
        o.status.destroyed = true;
        o
    });
    let _ = logic.mark_object_for_destruction(vid, Some(Team::China));
    logic.process_destroy_list();
    assert_eq!(
        logic.economy.income.host_money_crates.crate_count(),
        0,
        "infantry non-salvager must not spawn SalvageCrateData"
    );
}

#[test]
fn notify_crate_and_check_pickup_clears_marker() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("Killer");
    t.add_kind_of(KindOf::Infantry);
    let kid = ObjectId(4601);
    logic.objects.insert(kid, Object::new(t, kid, Team::China));
    let cid = ObjectId(4602);
    assert!(logic.notify_unit_crate(kid, cid));
    assert_eq!(logic.objects[&kid].orders.crate_created, Some(cid));
    let got = logic
        .objects
        .get_mut(&kid)
        .unwrap()
        .check_for_crate_to_pickup();
    assert_eq!(got, Some(cid));
    assert!(logic.objects[&kid].orders.crate_created.is_none());
    // Second check empty
    assert!(
        logic
            .objects
            .get_mut(&kid)
            .unwrap()
            .check_for_crate_to_pickup()
            .is_none()
    );
}

#[test]
fn try_idle_crate_pickup_moves_to_money_crate() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut ut = ThingTemplate::new("AIUnit");
    ut.add_kind_of(KindOf::Infantry);
    // C++ AIUpdate::isDoingGroundMovement requires a current locomotor.
    // Use the real create path to bind the infantry's authored ground set.
    ut.set_locomotor_set_names(&[
        crate::game_logic::locomotor_bootstrap::BASIC_HUMAN_LOCOMOTOR.to_string(),
    ]);
    logic.definitions.templates.insert("AIUnit".into(), ut);
    let uid = logic
        .create_object("AIUnit", Team::China, glam::Vec3::ZERO)
        .expect("infantry with a current ground locomotor");
    let unit = logic.objects.get_mut(&uid).unwrap();
    unit.set_ai_state(
        AIState::Idle,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    unit.movement.max_speed = 8.0;

    let mut ct = ThingTemplate::new("SupplyDropZoneCrate");
    let cid = ObjectId(4611);
    let mut crate_obj = Object::new(ct, cid, Team::Neutral);
    crate_obj.set_position(glam::Vec3::new(100.0, 0.0, 0.0));
    logic.objects.insert(cid, crate_obj);
    logic.economy.income.host_money_crates.register_supply_drop_crate(cid);

    assert!(logic.notify_unit_crate(uid, cid));
    assert!(logic.try_idle_crate_pickup(uid));
    let u = &logic.objects[&uid];
    assert_eq!(u.ai_state(), AIState::Moving);
    assert!(
        !u.movement.path.is_empty(),
        "AIMoveToState::onEnter computePath"
    );
    assert_ne!(u.motion.navigation.pathfind_goal_cell, (-1, -1));
    assert!(u.motion.navigation.is_final_goal);
    assert!(u.movement.target_position.is_some() || u.motion.navigation.requested_victim_id == Some(cid));
    // Marker consumed
    assert!(u.orders.crate_created.is_none());
}

#[test]
fn hunt_and_guard_pick_up_created_crates() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut ut = ThingTemplate::new("Hunter");
    ut.add_kind_of(KindOf::Infantry);
    let uid = ObjectId(4630);
    let mut unit = Object::new(ut, uid, Team::China);
    unit.set_ai_state(
        AIState::Patrolling,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    unit.set_hunting(true);
    unit.movement.max_speed = 8.0;
    unit.set_position(glam::Vec3::ZERO);
    logic.objects.insert(uid, unit);

    let mut ct = ThingTemplate::new("SupplyDropZoneCrate");
    let cid = ObjectId(4631);
    let mut crate_obj = Object::new(ct, cid, Team::Neutral);
    crate_obj.set_position(glam::Vec3::new(80.0, 0.0, 0.0));
    logic.objects.insert(cid, crate_obj);
    logic.economy.income.host_money_crates.register_supply_drop_crate(cid);

    assert!(logic.notify_unit_crate(uid, cid));
    assert!(logic.try_idle_crate_pickup(uid));
    let u = &logic.objects[&uid];
    assert_eq!(
        u.ai_state(),
        AIState::Patrolling,
        "Hunt crate pickup must stay in Hunt, not flip to Moving"
    );
    assert_eq!(u.motion.navigation.requested_victim_id, Some(cid));
}

#[test]
fn registered_crate_rejects_ineligible_contacts_then_pays_once() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(1, Team::USA, "Ally", true));
    logic.add_player(Player::new(2, Team::USA, "CPU", false));
    assert!(!logic.is_local_player(1));
    let crate_id = ObjectId(3000);
    let mut prize = ThingTemplate::new("Cash");
    prize.add_kind_of(KindOf::Crate);
    logic
        .objects
        .insert(crate_id, Object::new(prize, crate_id, Team::Neutral));
    logic
        .economy
        .income
        .host_money_crates
        .register(crate_id, 250, false, 0);
    logic.economy.income.host_money_crates.apply_crate_collide_gates(
        crate_id,
        generals_sim::money_crate::CrateCollisionGates {
            human_only: true,
            ..Default::default()
        },
    );
    let cash = logic.roster.players[&1].resources.supplies;
    for (index, (kind, team, owner)) in [
        (KindOf::Infantry, Team::Neutral, None),
        (KindOf::Structure, Team::USA, Some(0)),
        (KindOf::Parachute, Team::USA, Some(0)),
        (KindOf::Projectile, Team::USA, Some(0)),
        (KindOf::DemoTrap, Team::USA, Some(0)),
        (KindOf::Infantry, Team::USA, Some(2)),
        (KindOf::Infantry, Team::USA, Some(1)),
    ]
    .into_iter()
    .enumerate()
    {
        let id = ObjectId(3001 + index as u32);
        let mut template = ThingTemplate::new("Picker");
        template.add_kind_of(kind);
        let mut picker = Object::new(template, id, team);
        picker.owner_player_id = owner;
        logic.objects.insert(id, picker);
        let collected = logic
            .try_crate_contact_with_effects(crate_id, id, &mut Default::default())
            .unwrap();
        assert_eq!(
            collected,
            owner == Some(1),
            "{kind:?} {team:?} {owner:?}"
        );
    }
    assert_eq!(logic.roster.players[&1].resources.supplies, cash + 250);
    assert_eq!(logic.economy.income.host_money_crates.unit_pickups, 1);
    assert!(!logic.economy.income.host_money_crates.contains(crate_id));
}

#[test]
fn crate_pickup_uses_geometry_overlap_not_fixed_radius() {
    use crate::game_logic::thing::{HostGeometryInfo, HostGeometryType};
    use crate::game_logic::{KindOf, ObjectId, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));

    let mut bldg_tmpl = ThingTemplate::new("AmericaSmallBldg");
    bldg_tmpl.add_kind_of(KindOf::Structure);
    bldg_tmpl.geometry.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Cylinder,
        is_small: false,
        height: 20.0,
        major_radius: 10.0,
        minor_radius: 10.0,
        authored: true,
    };
    logic
        .definitions.templates
        .insert("AmericaSmallBldg".into(), bldg_tmpl);

    let mut crate_tmpl = ThingTemplate::new("SupplyCrateGeomTest");
    crate_tmpl.geometry.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Cylinder,
        is_small: true,
        height: 6.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic
        .definitions.templates
        .insert("SupplyCrateGeomTest".into(), crate_tmpl);

    // Building at (50, 0, 0) with radius 10 and crate at (0, 0, 0) with radius 6:
    // previously collected under the old fixed 80.0 building radius, but does NOT overlap.
    let _bldg = logic
        .create_object_for_player(
            "AmericaSmallBldg",
            0,
            glam::Vec3::new(50.0, 0.0, 0.0),
        )
        .expect("bldg");
    let cid = logic
        .create_object("SupplyCrateGeomTest", Team::Neutral, glam::Vec3::ZERO)
        .expect("crate");
    logic.economy.income.host_money_crates.register(cid, 500, true, 0);

    let supplies_before = logic.roster.players[&0].resources.supplies;
    logic.update_money_crate_collides();
    assert!(
        logic.economy.income.host_money_crates.contains(cid),
        "building 50 units away with radius 10 must not collect a radius-6 crate without overlap"
    );
    assert_eq!(logic.roster.players[&0].resources.supplies, supplies_before);

    // Moving an overlapping building within radius sum (10 + 6 = 16) collects it.
    let bldg2 = logic
        .create_object_for_player(
            "AmericaSmallBldg",
            0,
            glam::Vec3::new(14.0, 0.0, 0.0),
        )
        .expect("bldg2");
    assert_ne!(bldg2, ObjectId(0));
    logic.update_money_crate_collides();
    assert!(
        !logic.economy.income.host_money_crates.contains(cid),
        "overlapping building must collect the crate"
    );
    assert_eq!(logic.roster.players[&0].resources.supplies, supplies_before + 500);
}

#[test]
fn unit_crate_missing_template_does_not_consume_and_zero_count_consumes() {
    use crate::game_logic::thing::{HostGeometryInfo, HostGeometryType};
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));

    let mut unit_tmpl = ThingTemplate::new("AmericaTestRanger");
    unit_tmpl.add_kind_of(KindOf::Infantry);
    unit_tmpl.geometry.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Cylinder,
        is_small: true,
        height: 10.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic
        .definitions.templates
        .insert("AmericaTestRanger".into(), unit_tmpl);

    let mut crate_tmpl = ThingTemplate::new("UnitCrateTest");
    crate_tmpl.geometry.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Cylinder,
        is_small: true,
        height: 6.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic.definitions.templates.insert("UnitCrateTest".into(), crate_tmpl);

    let _picker = logic
        .create_object_for_player("AmericaTestRanger", 0, glam::Vec3::ZERO)
        .expect("picker");

    // 1) Missing unit template: C++ UnitCrateCollide::executeCrateBehavior returns FALSE
    //    and CrateCollide leaves the crate alive and unconsumed.
    let missing_cid = logic
        .create_object("UnitCrateTest", Team::Neutral, glam::Vec3::new(2.0, 0.0, 0.0))
        .expect("missing crate");
    logic
        .economy.income.host_money_crates
        .register_unit_crate(missing_cid, "NonExistentUnitTemplate", 2);
    logic.update_money_crate_collides();
    assert!(
        logic.economy.income.host_money_crates.contains(missing_cid),
        "unit crate with missing template must not be consumed"
    );
    assert!(logic.objects.contains_key(&missing_cid));

    // 2) Valid template with count == 0: C++ returns TRUE after spawning 0 units and consumes crate.
    let zero_cid = logic
        .create_object("UnitCrateTest", Team::Neutral, glam::Vec3::new(2.0, 0.0, 0.0))
        .expect("zero crate");
    logic
        .economy.income.host_money_crates
        .register_unit_crate(zero_cid, "AmericaTestRanger", 0);
    let before_count = logic.objects.registered_values().count();
    let registry = &logic.economy.income.host_money_crates;
    let (pickups, cash) = (registry.pickups, registry.cash_total);
    logic.update_money_crate_collides();
    let registry = &logic.economy.income.host_money_crates;
    assert_eq!(registry.pickups, pickups + 1);
    assert_eq!(registry.cash_total, cash, "unit rewards cannot mint cash");
    assert!(
        !logic.economy.income.host_money_crates.contains(zero_cid),
        "unit crate with valid template and count == 0 must still be consumed"
    );
    assert!(
        logic.objects.registered_values().count() <= before_count,
        "count == 0 must not spawn any units"
    );
}

#[test]
fn non_salvage_crate_enforces_pickup_science() {
    use crate::game_logic::thing::{HostGeometryInfo, HostGeometryType};
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));

    let mut unit_tmpl = ThingTemplate::new("AmericaSciPicker");
    unit_tmpl.add_kind_of(KindOf::Infantry);
    unit_tmpl.geometry.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Cylinder,
        is_small: true,
        height: 10.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic
        .definitions.templates
        .insert("AmericaSciPicker".into(), unit_tmpl);

    let mut crate_tmpl = ThingTemplate::new("ScienceGatedHealCrate");
    crate_tmpl.geometry.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Cylinder,
        is_small: true,
        height: 6.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic
        .definitions.templates
        .insert("ScienceGatedHealCrate".into(), crate_tmpl);

    let uid = logic
        .create_object_for_player("AmericaSciPicker", 0, glam::Vec3::ZERO)
        .expect("picker");
    if let Some(obj) = logic.objects.get_mut(&uid) {
        obj.active_body_ledger.health.current = 10.0;
        obj.active_body_ledger.health.maximum = 100.0;
    }

    let cid = logic
        .create_object(
            "ScienceGatedHealCrate",
            Team::Neutral,
            glam::Vec3::new(2.0, 0.0, 0.0),
        )
        .expect("crate");
    logic.economy.income.host_money_crates.register_heal_crate(cid);
    // A restored world can borrow assets without publishing them. Gate the
    // crate on that catalog at admission, then change the mounted catalog.
    let assets = |science: &str| {
        use crate::assets::{AssetManager, BehaviorModuleDefinition, ObjectDefinition};
        let mut definition = ObjectDefinition::new("ScienceGatedHealCrate".into());
        definition.behavior_modules.push(BehaviorModuleDefinition {
            class_name: "HealCrateCollide".into(),
            module_tag: None,
            attributes: [("PickupScience".into(), science.into())].into(),
        });
        let mut assets = AssetManager::new().unwrap();
        assets.admit_test_object_definition(definition);
        std::sync::Arc::new(std::sync::Mutex::new(assets))
    };
    logic.lend_application_assets_for_restore(assets("SCIENCE_RequiredForHeal"));
    logic.admit_crate_gates(cid);
    logic.lend_application_assets_for_restore(assets("SCIENCE_Replacement"));

    // Without the science, pickup must be rejected.
    logic.update_money_crate_collides();
    assert!(
        logic.economy.income.host_money_crates.contains(cid),
        "non-salvage crate must enforce pickup_science"
    );
    assert_eq!(logic.objects[&uid].active_body_ledger.health.current, 10.0);

    // Once the picker's player unlocks the science, pickup succeeds.
    logic
        .roster.players
        .get_mut(&0)
        .expect("player 0")
        .unlocked_sciences
        .insert("SCIENCE_RequiredForHeal".into());
    logic.update_money_crate_collides();
    assert!(!logic.economy.income.host_money_crates.contains(cid));
    assert_eq!(logic.objects[&uid].active_body_ledger.health.current, 100.0);
}
