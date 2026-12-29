use super::*;

#[test]
fn kind_of_freeze_from_host() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut tw = ThingTemplate::new("Dozer");
    tw.set_health(200.0);
    tw.add_kind_of(KindOf::Vehicle);
    tw.add_kind_of(KindOf::Worker);
    tw.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("Dozer".into(), tw);
    let mut tr = ThingTemplate::new("SupplyDock");
    tr.set_health(1.0);
    tr.add_kind_of(KindOf::Harvestable);
    tr.add_kind_of(KindOf::Resource);
    logic.definitions.templates.insert("SupplyDock".into(), tr);
    let did = logic
        .create_object("Dozer", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("d");
    let rid = logic
        .create_object("SupplyDock", Team::Neutral, glam::Vec3::new(10.0, 0.0, 0.0))
        .expect("r");
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let d = frame.objects.iter().find(|o| o.id == did).expect("dozer");
    assert!(PresentationFrame::object_has_kind(d, KindOf::Worker));
    assert!(PresentationFrame::object_has_kind(d, KindOf::Vehicle));
    assert!(PresentationFrame::object_has_kind(d, KindOf::Selectable));
    // declaration-order residual: Vehicle before Worker before Selectable
    assert!(d.kind_of.windows(2).all(|w| {
        use crate::game_logic::KindOf::*;
        let rank = |k: KindOf| match k {
            Structure => 0,
            Infantry => 1,
            Vehicle => 2,
            Aircraft => 3,
            Projectile => 4,
            Resource => 5,
            Selectable => 6,
            Attackable => 7,
            CommandCenter => 8,
            Worker => 9,
            _ => 99,
        };
        rank(w[0]) <= rank(w[1])
    }));
    let r = frame.objects.iter().find(|o| o.id == rid).expect("res");
    assert!(PresentationFrame::object_has_kind(r, KindOf::Harvestable));
    assert_eq!(frame.worker_objects().len(), 1);
    assert_eq!(frame.harvestable_objects().len(), 1);
}

#[test]
fn upgrades_object_type_freeze_from_host() {
    use crate::game_logic::{
        KindOf, Team, ThingTemplate, Weapon,
        host_mines::{HostMineData, HostMineKind},
    };
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = ThingTemplate::new("Overlord");
    t.set_health(1200.0);
    t.add_kind_of(KindOf::Vehicle);
    logic.definitions.templates.insert("Overlord".into(), t);
    let id = logic
        .create_object("Overlord", Team::China, glam::Vec3::new(1.0, 0.0, 2.0))
        .expect("id");
    if let Some(obj) = logic.host_object_mut(id) {
        obj.armament.upgrades.applied_upgrades.insert("Upgrade_ChinaChainGuns".into());
        obj.armament.upgrades.applied_upgrades.insert("Upgrade_Nationalism".into());
        obj.armament.secondary_weapon = Some(Box::new(Weapon {
            damage: 8.0,
            range: 150.0,
            min_range: 0.0,
            reload_time: 0.5,
            last_fire_time: 0.0,
            ammo: None,
            can_target_air: true,
            can_target_ground: true,
            ..Default::default()
        }));
        obj.effects.mine_data = Some(Box::new(HostMineData::new(HostMineKind::LandMine)));
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let o = frame.objects.iter().find(|r| r.id == id).expect("o");
    assert_eq!(o.commands.object_type, PresentationObjectType::Vehicle);
    assert!(PresentationFrame::object_has_upgrade(
        o,
        "Upgrade_ChinaChainGuns"
    ));
    assert!(o.applied_upgrades.contains(&"Upgrade_Nationalism".into()));
    assert!(o.applied_upgrades.windows(2).all(|w| w[0] <= w[1]));
    assert!(o.weapon.set.has_secondary_weapon);
    assert!((o.weapon.set.secondary_weapon_range - 150.0).abs() < 0.01);
    assert!((o.weapon.set.secondary_weapon_damage - 8.0).abs() < 0.01);
    assert!(o.explosives.has_mine);
    assert_eq!(frame.upgraded_objects().len(), 1);
    assert_eq!(frame.mine_objects().len(), 1);
}

#[test]
fn special_power_freeze_from_host() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = ThingTemplate::new("ParticleUplink");
    t.set_health(1000.0);
    t.add_kind_of(KindOf::Structure);
    logic.definitions.templates.insert("ParticleUplink".into(), t);
    let id = logic
        .create_object("ParticleUplink", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("id");
    if let Some(obj) = logic.host_object_mut(id) {
        obj.abilities.powers.special_power_ready = false;
        obj.abilities.powers.special_power_cooldown = 180.0;
        obj.abilities.powers.special_power_cooldown_remaining = 45.0;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let o = frame.objects.iter().find(|r| r.id == id).expect("o");
    assert!(!o.special_power.ready);
    assert!((o.special_power.cooldown - 180.0).abs() < 0.01);
    assert!((o.special_power.cooldown_remaining - 45.0).abs() < 0.01);
    let frac = PresentationFrame::special_power_cooldown_fraction(o);
    assert!((frac - 0.25).abs() < 0.01);
    assert!(frame.special_power_ready_objects().is_empty());
    if let Some(obj) = logic.host_object_mut(id) {
        obj.abilities.powers.special_power_ready = true;
        obj.abilities.powers.special_power_cooldown_remaining = 0.0;
    }
    let frame2 = PresentationFrame::try_build_from_logic(&mut logic, 1).unwrap();
    let o2 = frame2.objects.iter().find(|r| r.id == id).expect("o2");
    assert!(o2.special_power.ready);
    assert_eq!(frame2.special_power_ready_objects().len(), 1);
    assert_eq!(PresentationFrame::special_power_cooldown_fraction(o2), 0.0);
}

#[test]
fn local_player_freeze_from_host() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    let mut t = ThingTemplate::new("LocalUnit");
    t.set_health(50.0);
    t.add_kind_of(KindOf::Infantry);
    logic.definitions.templates.insert("LocalUnit".into(), t);
    let _uid = logic
        .create_object("LocalUnit", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("u");
    let pid = 0u32;
    if let Some(p) = logic.get_player_mut(pid) {
        p.is_alive = true;
        p.resources.supplies = 12345;
        p.power_produced = 100;
        p.power_consumed = 55;
        p.radar_count = 2;
        p.radar_disabled = false;
        p.cash_bounty_percent = 0.1;
        p.unlocked_sciences.insert("SCIENCE_RedGuards".into());
        p.unlocked_sciences.insert("SCIENCE_CashBounty1".into());
        p.queued_upgrades
            .insert("Upgrade_AmericaAdvancedTraining".into());
        p.color_rgb = (10, 20, 30);
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, pid).unwrap();
    assert_eq!(frame.local.player_id, pid);
    assert_eq!(frame.local.supplies, 12345);
    assert_eq!(frame.local.power, 100 - 55);
    assert_eq!(frame.local.power_produced, 100);
    assert_eq!(frame.local.power_consumed, 55);
    assert!(frame.local.is_alive);
    assert_eq!(frame.local.radar_count, 2);
    assert!(!frame.local.radar_disabled);
    assert!(frame.local_radar_active());
    assert!((frame.local.cash_bounty_percent - 0.1).abs() < 0.001);
    assert!(frame.local_has_science("SCIENCE_CashBounty1"));
    assert!(
        frame
            .local.unlocked_sciences
            .contains(&"SCIENCE_RedGuards".into())
    );
    assert!(
        frame
            .local.queued_upgrades
            .contains(&"Upgrade_AmericaAdvancedTraining".into())
    );
    assert_eq!(frame.local.color_rgb, (10, 20, 30));
    let ratio = frame.local_energy_ratio();
    assert!((ratio - (100.0 / 55.0)).abs() < 0.01);
}

#[test]
fn weapon_and_stealth_freeze_from_host() {
    use crate::game_logic::{KindOf, Team, ThingTemplate, Weapon};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = ThingTemplate::new("StealthScout");
    t.set_health(60.0);
    t.add_kind_of(KindOf::Infantry);
    logic.definitions.templates.insert("StealthScout".into(), t);
    let mut tb = ThingTemplate::new("Bunker");
    tb.set_health(300.0);
    tb.add_kind_of(KindOf::Structure);
    logic.definitions.templates.insert("Bunker".into(), tb);
    let uid = logic
        .create_object("StealthScout", Team::USA, glam::Vec3::new(2.0, 0.0, 0.0))
        .expect("u");
    let bid = logic
        .create_object("Bunker", Team::USA, glam::Vec3::new(8.0, 0.0, 0.0))
        .expect("b");
    if let Some(obj) = logic.host_object_mut(uid) {
        obj.armament.weapon = Some(Weapon {
            damage: 12.0,
            range: 150.0,
            min_range: 0.0,
            reload_time: 1.0,
            last_fire_time: 0.0,
            ammo: None,
            can_target_air: false,
            can_target_ground: true,
            ..Default::default()
        });
        obj.status.stealthed = true;
        obj.status.detected = false;
        obj.status.attacking = true;
        obj.status.moving = false;
        obj.targeting.force_attack = true;
        obj.transit.contained_by = Some(bid);
        obj.display.appearance.camo_stealth_look = 5;
        obj.sensors.detector.range = 300.0;
        obj.sensors.disguise.shown_template = Some("ChinaTroopCrawler".into());
        obj.sensors.disguise.shown_team = Some(Team::China);
        // Disguised clears effectively_stealthed
        obj.status.disguised = true;
    }
    // Enemy-view counterpart (C++ StealthUpdate.cpp:991-1007): a unit whose
    // controlling house is NOT allied with the local player draws the disguise
    // team color; the ally/self case above draws true colors.
    let eid = logic
        .create_object("StealthScout", Team::GLA, glam::Vec3::new(20.0, 0.0, 0.0))
        .expect("enemy");
    if let Some(obj) = logic.host_object_mut(eid) {
        obj.status.disguised = true;
        obj.sensors.disguise.shown_template = Some("ChinaTroopCrawler".into());
        obj.sensors.disguise.shown_team = Some(Team::China);
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let u = frame.objects.iter().find(|o| o.id == uid).expect("u");
    assert!(u.weapon.present);
    assert!((u.weapon.range - 150.0).abs() < 0.01);
    assert!((u.weapon.damage - 12.0).abs() < 0.01);
    assert!(u.stealth.stealthed);
    assert!(!u.stealth.detected);
    // disguised => not effectively stealthed
    assert!(!u.stealth.effectively_stealthed);
    assert!(u.weapon.attacking);
    assert!(u.orders.force_attack);
    assert_eq!(u.occupants.contained_by, Some(bid));
    assert_eq!(u.stealth.camo_stealth_look, 5);
    assert!((u.stealth.detection_range - 300.0).abs() < 0.01);
    assert_eq!(u.stealth.disguise_as_template.as_deref(), Some("ChinaTroopCrawler"));
    assert_eq!(u.stealth.disguise_as_team, Some(Team::China));
    assert!(u.stealth.disguised);
    assert!((u.stealth.disguise_transition_opacity - 1.0).abs() < 0.01);
    // DISGUISED model condition residual bit 116.
    use crate::game_logic::host_enum_table_residual::MC_BIT_DISGUISED;
    assert_ne!(u.visual.model_condition_bits & (1u128 << MC_BIT_DISGUISED), 0);
    // C++ StealthUpdate::changeVisualDisguise (StealthUpdate.cpp:991-1007):
    // controlling player is ALLIES with the local player → true colors;
    // neutrals and enemies see the disguise team color instead. The freeze
    // resolves the local house (player roster or default local house), so the
    // USA-owned disguised unit shows its true USA tint to the local viewer.
    assert_eq!(u.visual.team_color, Team::USA.get_color());
    let e = frame.objects.iter().find(|o| o.id == eid).expect("e");
    assert!(e.stealth.disguised);
    assert_eq!(
        e.visual.team_color,
        Team::China.get_color(),
        "enemy view uses disguise color"
    );
    assert_eq!(frame.attacking_units().len(), 1);
    assert_eq!(frame.contained_units().len(), 1);
    // pure stealth unit without disguise
    if let Some(obj) = logic.host_object_mut(uid) {
        obj.status.disguised = false;
        obj.sensors.disguise.shown_template = None;
        obj.sensors.disguise.shown_team = None;
    }
    let frame2 = PresentationFrame::try_build_from_logic(&mut logic, 1).unwrap();
    let u2 = frame2.objects.iter().find(|o| o.id == uid).expect("u2");
    assert!(u2.stealth.effectively_stealthed);
    assert_eq!(frame2.effectively_stealthed_units().len(), 1);
}

#[test]
fn construction_and_veterancy_freeze_from_host() {
    use crate::game_logic::{KindOf, Team, ThingTemplate, VeterancyLevel};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = ThingTemplate::new("VetUnit");
    t.set_health(80.0);
    t.add_kind_of(KindOf::Infantry);
    logic.definitions.templates.insert("VetUnit".into(), t);
    let mut tb = ThingTemplate::new("BuildMe");
    tb.set_health(200.0);
    tb.add_kind_of(KindOf::Structure);
    logic.definitions.templates.insert("BuildMe".into(), tb);
    let uid = logic
        .create_object("VetUnit", Team::USA, glam::Vec3::new(1.0, 0.0, 0.0))
        .expect("u");
    let bid = logic
        .create_object("BuildMe", Team::USA, glam::Vec3::new(5.0, 0.0, 0.0))
        .expect("b");
    if let Some(obj) = logic.host_object_mut(uid) {
        obj.set_dozer_task_build_target(Some(bid));
        obj.veterancy.experience.level = VeterancyLevel::Elite;
        obj.veterancy.experience.current = 420.0;
    }
    if let Some(obj) = logic.host_object_mut(bid) {
        obj.status.under_construction = true;
        obj.work.construction.percent = 0.55;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let u = frame.objects.iter().find(|o| o.id == uid).expect("u");
    logic.host_object_mut(uid).unwrap().set_dozer_task_build_target(None);
    assert_eq!(u.construction.dozer_build_target, Some(bid));
    assert_eq!(u.experience.veterancy, PresentationVeterancy::Elite);
    assert!((u.experience.points - 420.0).abs() < 0.01);
    let b = frame.objects.iter().find(|o| o.id == bid).expect("b");
    assert!(b.construction.under_construction);
    assert!((b.construction.construction_percent - 0.55).abs() < 0.01);
    assert_eq!(frame.under_construction_objects().len(), 1);
    assert_eq!(frame.veteran_or_higher_units().len(), 1);
    let next = PresentationFrame::try_build_from_logic(&mut logic, 1).unwrap();
    assert_eq!(next.objects.iter().find(|o| o.id == uid).unwrap().construction.dozer_build_target, None);
}

#[test]
fn garrison_and_power_freeze_from_host() {
    use crate::game_logic::buildings::{BuildingData, BuildingType};
    use crate::game_logic::{KindOf, ObjectId, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = ThingTemplate::new("GarrBldg");
    t.set_health(300.0);
    t.add_kind_of(KindOf::Structure);
    logic.definitions.templates.insert("GarrBldg".into(), t);
    let id = logic
        .create_object("GarrBldg", Team::USA, glam::Vec3::ZERO)
        .expect("b");
    if let Some(obj) = logic.host_object_mut(id) {
        let mut bd = BuildingData::new(BuildingType::Bunker);
        bd.garrisoned_units = vec![ObjectId(10), ObjectId(11)];
        bd.max_garrison = 5;
        obj.work.building_data = Some(Box::new(bd));
        obj.work.production.power_provided = 10;
        obj.work.production.power_consumed = 3;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert_eq!(ro.occupants.garrisoned_units, vec![ObjectId(10), ObjectId(11)]);
    assert_eq!(ro.occupants.max_garrison, 5);
    assert_eq!(ro.power.provided, 10);
    assert_eq!(ro.power.consumed, 3);
    assert_eq!(frame.garrisoned_structures().len(), 1);
    assert_eq!(frame.net_power_from_objects(), 7);
}

#[test]
fn production_upgrade_queue_freezes_is_upgrade_and_ratio() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::host_upgrades::UPGRADE_AMERICA_FLASHBANG;
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 5000;
    logic.add_player(player);
    let mut bar = ThingTemplate::new("TestBarracks");
    bar.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0);
    logic.definitions.templates.insert("TestBarracks".into(), bar);
    let bid = logic
        .create_object("TestBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("barracks");
    if let Some(o) = logic.host_object_mut(bid) {
        o.work.building_data = Some(Box::new(crate::game_logic::BuildingData::new(
            crate::game_logic::buildings::BuildingType::Barracks,
        )));
    }
    logic.queue_command(GameCommand {
        command_type: CommandType::QueueUpgrade {
            upgrade_name: UPGRADE_AMERICA_FLASHBANG.to_string(),
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![bid],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    logic.process_commands();
    // Partial research progress residual (half of residual 1-frame ≈ tiny).
    if let Some(o) = logic.host_object_mut(bid) {
        if let Some(bd) = o.work.building_data.as_mut() {
            if let Some(item) = bd.production_queue.first_mut() {
                item.progress = item.total_time * 0.5;
            }
        }
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let ro = frame
        .objects
        .iter()
        .find(|o| o.id == bid)
        .expect("barracks ro");
    assert_eq!(ro.production.queue.len(), 1);
    assert!(ro.production.queue[0].is_upgrade, "upgrade residual");
    assert!(
        ro.production.queue[0]
            .template_name
            .eq_ignore_ascii_case(UPGRADE_AMERICA_FLASHBANG)
    );
    assert!((ro.production.queue[0].progress_ratio - 0.5).abs() < 0.01);
    let mut ui = crate::ui::GameUIState::default();
    frame.apply_to_ui_state(&mut ui);
    assert!(
        ui.build_queue.iter().any(|e| {
            e.template_name
                .eq_ignore_ascii_case(UPGRADE_AMERICA_FLASHBANG)
                && (e.percent_complete - 0.5).abs() < 0.01
        }),
        "build queue strip freezes upgrade ratio"
    );
}

#[test]
fn production_queue_freezes_from_building_data() {
    use crate::game_logic::buildings::{BuildingData, BuildingType, ProductionItem};
    use crate::game_logic::{KindOf, Resources, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = ThingTemplate::new("ProdBldg");
    t.set_health(200.0);
    t.display_name = "Factory".into();
    t.power_plant.energy_production = Some(-10);
    t.construction.build_time = 22.;
    t.add_kind_of(KindOf::Structure);
    t.construction.production_exit_metadata = Some(crate::game_logic::ProductionExitMetadata {
        style: crate::game_logic::ProductionExitStyle::Default,
        unit_create_point: [0.0; 3],
        natural_rally_point: [0.0; 3],
        exit_delay_frames: 0,
        allow_airborne_creation: false,
        initial_burst: 0,
        use_spawn_rally_point: false,
        grant_temporary_stealth_frames: 0,
    });
    logic.definitions.templates.insert("ProdBldg".into(), t);
    let id = logic
        .create_object("ProdBldg", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("b");
    if let Some(obj) = logic.host_object_mut(id) {
        let mut bd = BuildingData::new(BuildingType::Barracks);
        bd.production_queue.push(ProductionItem {
            runtime_entry_identity: 0,
            template_name: "Ranger".into(),
            progress: 0.4,
            total_time: 10.0,
            construction_frames: 0,
            cost: Resources {
                supplies: 150,
                power: 0,
            },
            quantity_total: 1,
            quantity_produced: 0,
            kind: crate::game_logic::buildings::ProductionKind::Unit,
        });
        bd.rally_point = Some(glam::Vec3::new(12.0, 0.0, 3.0));
        obj.work.building_data = Some(Box::new(bd));
        obj.set_guard_position_data(Some(glam::Vec3::new(1.0, 0.0, 1.0)));
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert_eq!(ro.production.queue.len(), 1);
    assert_eq!(ro.production.queue[0].template_name, "Ranger");

    let publish = |logic: &mut GameLogic, prior: &PresentationFrame| {
        PresentationFrame::try_publish_into(logic, 0, None, false, Default::default(), Some(prior))
            .unwrap()
    };
    let idle = publish(&mut logic, &frame);
    assert!(idle.objects.by_id(id).unwrap().shares_payload_with(ro));

    // A later list change must keep the existing queue even when the row
    // needs to be rebuilt. Replacing just the order identity must invalidate it.
    logic.host_object_mut(id).unwrap().armament.upgrades.applied_upgrades.insert("Upgrade_X".into());
    let upgraded = publish(&mut logic, &idle);
    let changed = upgraded.objects.by_id(id).unwrap();
    assert!(!changed.shares_payload_with(ro));
    assert_eq!(changed.production.queue, ro.production.queue);
    let factory = logic.host_object_mut(id).unwrap().work.building_data.as_mut().unwrap();
    factory.production_queue[0].runtime_entry_identity = 77;
    let replaced = publish(&mut logic, &upgraded);
    let new_order = replaced.objects.by_id(id).unwrap();
    assert!(!new_order.shares_payload_with(changed));
    assert_eq!(new_order.production.queue[0].runtime_entry_identity, 77);
    assert_eq!(changed.production.queue[0].runtime_entry_identity, 0);
    #[cfg(gpui_menu_native)]
    {
        assert!(ro.production.can_repeat_production && ro.production.can_reorder_production);
        let next = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        assert!(std::sync::Arc::ptr_eq(&frame.hud.hud_templates, &next.hud.hud_templates));
        logic.definitions.templates.get_mut("ProdBldg").unwrap().display_name = "New factory".into();
        logic.invalidate_build_facility_template_names_cache();
        let updated = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        assert_eq!(updated.hud.hud_templates["ProdBldg"].label, "New factory");
        let old = &frame.hud.hud_templates["ProdBldg"];
        assert_eq!((old.label.as_str(), old.energy, old.seconds), ("Factory", Some(-10), 22.));
    }
    assert!((ro.production.queue[0].progress - 0.4).abs() < 0.01);
    assert_eq!(ro.production.queue[0].cost_supplies, 150);
    assert!(!ro.production.queue[0].is_upgrade);
    assert!((ro.production.queue[0].progress_ratio - 0.04).abs() < 0.001);
    assert_eq!(ro.production.rally_point, Some(glam::Vec3::new(12.0, 0.0, 3.0)));
    assert_eq!(ro.orders.guard_position, Some(glam::Vec3::new(1.0, 0.0, 1.0)));
    assert_eq!(frame.structures_with_production().len(), 1);

    let mut frame = frame;
    frame.objects.iter_mut().find(|object| object.id == id).unwrap().selected = true;
    assert!(frame.unit_render_inputs().iter().all(|input| input.template_name != "RallyPointMarker"));
    let markers = frame.rally_point_marker_inputs();
    assert_eq!(markers.len(), 1);
    let marker = &markers[0];
    assert_eq!(marker.id.0, 0xC000_0000 | id.0);
    assert_eq!(marker.template_name, "RallyPointMarker");
    assert!(!marker.selected);
    assert!(marker.contained_by.is_none());
    assert!(marker.receiving_draw_models.is_none());
    assert!(marker.draw_playback_identity.is_none());
    assert_eq!(marker.position, glam::Vec3::new(12.0, 0.0, 3.0));
    assert!(!marker.drawable_shroud.lifetime.is_direct_host_object());
}
