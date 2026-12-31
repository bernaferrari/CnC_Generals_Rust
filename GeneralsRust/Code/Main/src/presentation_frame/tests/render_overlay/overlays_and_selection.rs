use super::*;

#[test]
fn presentation_freezes_can_make_cameos() {
    use crate::game_logic::host_production_buildable_command_residual::{
        CANMAKE_MAXED_OUT_FOR_PLAYER, CANMAKE_OK,
    };
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;

    let mut logic = GameLogic::new();
    let mut p = Player::new(0, Team::USA, "USA", true);
    p.resources.supplies = 100_000;
    p.selected_objects.clear();
    logic.add_player(p);
    // Barracks + Burton residual templates.
    let mut bar = ThingTemplate::new("TestBarracks");
    bar.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.definitions.templates.insert("TestBarracks".into(), bar);
    // ensure building type barracks
    let mut burton = ThingTemplate::new("AmericaInfantryColonelBurton");
    // C++ Player::canBuildMoreOfType reads the authored template cap, not
    // the unit name. Bare ThingTemplate defaults to 0 (unlimited).
    burton.construction.max_simultaneous_of_type = 1;
    burton
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Hero)
        .set_health(200.0)
        .set_cost(1500, 0);
    logic
        .definitions.templates
        .insert("AmericaInfantryColonelBurton".into(), burton);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger
        .add_kind_of(KindOf::Infantry)
        .set_health(100.0)
        .set_cost(100, 0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);

    let bid = logic
        .create_object("TestBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("barracks");
    if let Some(o) = logic.host_object_mut(bid) {
        o.work.building_data = Some(Box::new(crate::game_logic::BuildingData::new(
            crate::game_logic::BuildingType::Barracks,
        )));
    }
    if let Some(pl) = logic.get_player_mut(0) {
        pl.selected_objects = vec![bid];
    }

    // Direct residual probe before presentation freeze.
    assert_eq!(
        logic.can_make_unit(bid, "AmericaInfantryColonelBurton"),
        CANMAKE_OK,
        "direct can_make Burton"
    );
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(
        frame.commands.can_make_producer_id,
        Some(bid.0),
        "producer id; cameos={:?}",
        frame.commands.can_make_cameos
    );
    assert!(
        !frame.commands.can_make_cameos.is_empty(),
        "cameos empty; producer={:?}",
        frame.commands.can_make_producer_id
    );
    let burton_c = frame
        .commands.can_make_cameos
        .iter()
        .find(|c| c.template_name.contains("Burton"))
        .unwrap_or_else(|| panic!("Burton cameo missing in {:?}", frame.commands.can_make_cameos));
    assert!(burton_c.available, "burton={burton_c:?}");
    assert_eq!(burton_c.can_make, CANMAKE_OK);
    assert_eq!(burton_c.build_cost, Some(1500));

    // Max out Burton.
    assert!(logic.enqueue_production(bid, "AmericaInfantryColonelBurton".into()));
    assert_eq!(
        logic.can_make_unit(bid, "AmericaInfantryColonelBurton"),
        CANMAKE_MAXED_OUT_FOR_PLAYER,
        "direct maxed after enqueue"
    );
    assert_eq!(
        logic.can_make_unit(bid, "AmericaInfantryRanger"),
        CANMAKE_OK,
        "an uncapped unit remains available when the capped unit is queued"
    );
    assert!(
        logic.get_player(0).is_some(),
        "player0 missing after enqueue"
    );
    assert!(
        logic
            .host_object(bid)
            .is_some_and(|o| o.work.building_data.is_some()),
        "barracks lost building_data"
    );
    // Keep selection residual for freeze.
    if let Some(pl) = logic.get_player_mut(0) {
        pl.selected_objects = vec![bid];
    }
    let frame2 = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap(); // same local id residual
    assert_eq!(
        frame2.commands.can_make_producer_id,
        Some(bid.0),
        "frame2 producer; local_sel={:?} objs={}",
        logic.get_player(0).map(|p| p.selected_objects.clone()),
        logic.host_objects().registered_len()
    );
    let burton2 = frame2
        .commands.can_make_cameos
        .iter()
        .find(|c| c.template_name.contains("Burton"))
        .unwrap_or_else(|| panic!("Burton cameo2 missing in {:?}", frame2.commands.can_make_cameos));
    assert!(!burton2.available, "burton2={burton2:?}");
    assert_eq!(burton2.can_make, CANMAKE_MAXED_OUT_FOR_PLAYER);
    assert!(
        burton2
            .help_status
            .as_deref()
            .is_some_and(|s| s.contains("maximum"))
    );

    // apply_to_ui_state residual feed.
    let mut ui = crate::ui::GameUIState::default();
    frame2.apply_to_ui_state(&mut ui);
    assert_eq!(ui.can_make_producer_id, Some(bid.0));
    assert!(
        ui.can_make_cameos
            .iter()
            .any(|c| !c.available && c.template_name.contains("Burton"))
    );
}

#[test]
fn presentation_freezes_dozer_construct_can_make_cameos() {
    use crate::game_logic::host_production_buildable_command_residual::{
        CANMAKE_NO_MONEY, CANMAKE_OK,
    };
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;

    let mut logic = GameLogic::new();
    let mut p = Player::new(0, Team::USA, "USA", true);
    p.resources.supplies = 100_000;
    p.selected_objects.clear();
    logic.add_player(p);
    let mut dozer_t = ThingTemplate::new("AmericaVehicleDozer");
    dozer_t
        .add_kind_of(KindOf::Dozer)
        .add_kind_of(KindOf::Vehicle)
        .set_health(200.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleDozer".into(), dozer_t);
    let mut plant = ThingTemplate::new("AmericaPowerPlant");
    plant
        .add_kind_of(KindOf::Structure)
        .set_health(1000.0)
        .set_cost(800, 0);
    logic.definitions.templates.insert("AmericaPowerPlant".into(), plant);
    // BuildableStatus/Prereq residual: the shared sample prereq table couples
    // AmericaPowerPlant to a constructed AmericaCommandCenter
    // (host_production_buildable_command_residual PrereqSampleRow). C++
    // Player::canBuild (Player.cpp canBuild) runs the same ProductionPrerequisite
    // scan; a satisfied scan is oracle-equivalent to the retail plant whose
    // FactionBuilding.ini authors no Prerequisites line.
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(4000.0);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    logic
        .create_object_for_player("AmericaCommandCenter", 0, glam::Vec3::ZERO)
        .expect("cc");

    let did = logic
        .create_object_for_player("AmericaVehicleDozer", 0, glam::Vec3::ZERO)
        .expect("dozer");
    if let Some(pl) = logic.get_player_mut(0) {
        pl.selected_objects = vec![did];
        pl.resources.supplies = 100_000;
    }
    assert_eq!(
        logic.can_make_unit(did, "AmericaPowerPlant"),
        CANMAKE_OK,
        "dozer can_make PowerPlant with cash"
    );
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.commands.can_make_producer_id, Some(did.0));
    let plant_c = frame
        .commands.can_make_cameos
        .iter()
        .find(|c| c.template_name.contains("PowerPlant"))
        .unwrap_or_else(|| panic!("PowerPlant cameo missing in {:?}", frame.commands.can_make_cameos));
    assert!(plant_c.available, "plant={plant_c:?}");
    assert_eq!(plant_c.can_make, CANMAKE_OK);

    if let Some(pl) = logic.get_player_mut(0) {
        pl.resources.supplies = 0;
        pl.selected_objects = vec![did];
    }
    assert_eq!(
        logic.can_make_unit(did, "AmericaPowerPlant"),
        CANMAKE_NO_MONEY
    );
    let frame2 = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let plant2 = frame2
        .commands.can_make_cameos
        .iter()
        .find(|c| c.template_name.contains("PowerPlant"))
        .expect("PowerPlant cameo2");
    assert!(!plant2.available);
    assert_eq!(plant2.can_make, CANMAKE_NO_MONEY);

    #[cfg(feature = "game_client")]
    {
        let owner = game_client::gui::window_manager::WindowManagerOwner::new();
        game_client::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            owner.with_manager(|manager| {
                let mut bar = game_client::gui::control_bar::ControlBar::new();
                frame2.apply_to_control_bar(&mut bar, manager, effects);
                assert!(
                    bar.presentation_can_make()
                        .iter()
                        .any(|(n, s)| n.contains("PowerPlant") && *s == CANMAKE_NO_MONEY),
                    "ControlBar must receive dozer CanMake gray residual: {:?}",
                    bar.presentation_can_make()
                );
            });
        });
    }
}

#[test]
fn presentation_freezes_public_timer_superweapons() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::host_superweapon_kindof::AMERICA_PARTICLE_CANNON_UPLINK;
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut p = Player::new(0, Team::USA, "USA", true);
    p.apply_faction_intrinsic_sciences();
    // The non-shared module controls the timer even if the player also has a cooldown.
    p.authored_special_power_timers.insert("particlecannon".into(), 999.0);
    p.shared_special_power_cooldowns
        .insert(SpecialPowerType::ParticleCannon, 999.0);
    logic.add_player(p);
    // Without SW structure: no PublicTimer PUC row residual.
    let frame0 = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame0
            .indicators.superweapon_timers
            .iter()
            .find(|t| t.name.contains("Particle"))
            .is_none(),
        "PUC timer requires structure residual"
    );
    // A particle cannon scaffold requires a completed Strategy Center.
    let mut strategy = ThingTemplate::new("AmericaStrategyCenter");
    strategy.add_kind_of(KindOf::Structure).set_health(2000.0);
    logic.definitions.templates.insert(strategy.name.clone(), strategy);
    logic.create_object_for_player("AmericaStrategyCenter", 0, glam::Vec3::X * 100.)
        .expect("strategy center");

    let mut puc = ThingTemplate::new(AMERICA_PARTICLE_CANNON_UPLINK);
    puc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSSuperweapon)
        .set_health(4000.0);
    use crate::game_logic::{SpecialPowerModuleKind, SpecialPowerModuleMetadata};
    puc.modules.has_special_power_create = true;
    puc.powers.special_power_modules.push(SpecialPowerModuleMetadata {
        source_index: 0,
        module_tag: None,
        module_kind: SpecialPowerModuleKind::OclSpecialPower,
        special_power_template: "ParticleCannon".into(),
        special_power_template_id: 1,
        command_power: Some(SpecialPowerType::ParticleCannon),
        reload_time_frames: 3_600,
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
    logic.definitions.templates.insert(puc.name.clone(), puc);
    let id = logic
        .create_object_under_construction_for_player(
            AMERICA_PARTICLE_CANNON_UPLINK, 0, glam::Vec3::X * 200., 0.0,
        )
        .unwrap()
        .expect("particle cannon scaffold");
    let scaffold = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(scaffold.indicators.superweapon_timers.is_empty());
    // Construction completion starts the module's own 120-second countdown.
    logic.notify_structure_construction_complete(id).unwrap();
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let puc_t = frame
        .indicators.superweapon_timers
        .iter()
        .find(|t| t.name.contains("Particle"))
        .expect("PUC");
    assert!(puc_t.unlocked);
    assert!(
        (puc_t.remaining - 120.0).abs() < 0.5,
        "remaining {} from structure module residual",
        puc_t.remaining
    );
    assert!(!puc_t.ready);
    // Apply to construction panel.
    let mut panel = crate::ui::construction_panel::ConstructionPanel::new(0, 0);
    frame.apply_superweapon_timers_to_panel(&mut panel);
    assert!(!panel.superweapon_timers().is_empty());
}

#[test]
fn presentation_freezes_local_rank_skill() {
    use crate::game_logic::{GameLogic, Player, Team};
    let mut logic = GameLogic::new();
    let mut p = Player::new(0, Team::USA, "USA", true);
    p.apply_faction_intrinsic_sciences();
    p.skill_points = 850; // rank 2 threshold 800
    p.rank_level = 1;
    // Recompute rank via add_skill_points path.
    let _ = p.add_skill_points(0, &logic.authored_ranks(), logic.rank_level_limit()); // no-op if 0
    // Force rank apply by setting skill then calling add with 0 won't promote;
    // set rank manually for freeze honesty.
    p.rank_level = 2;
    p.science_purchase_points = 3;
    logic.add_player(p);
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.local.rank_level, 2);
    assert_eq!(frame.local.skill_points, 850);
    assert_eq!(frame.local.science_purchase_points, 3);
    assert!(frame.local.rank_progress_percent >= 0 && frame.local.rank_progress_percent <= 100);
    assert!(
        frame.local_has_science("SCIENCE_AMERICA")
            || frame
                .local.unlocked_sciences
                .iter()
                .any(|s| s.contains("AMERICA"))
    );
}

#[test]
fn presentation_applies_superweapon_timers_to_game_hud() {
    use crate::game_logic::GameLogic;
    let mut logic = GameLogic::new();
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    frame.indicators.superweapon_timers.clear();
    frame.indicators.superweapon_timers.push(PresentationSuperweaponTimer {
        name: "Particle Uplink Cannon".into(),
        template_name: "SPECIAL_PARTICLE_UPLINK_CANNON".into(),
        icon: "PUC".into(),
        recharge_time: 300.0,
        remaining: 12.5,
        unlocked: true,
        ready: false,
        power_key: "ParticleCannon".into(),
    });
    frame.indicators.superweapon_timers.push(PresentationSuperweaponTimer {
        name: "Locked".into(),
        template_name: "SPECIAL_SCUD_STORM".into(),
        icon: "SCUD".into(),
        recharge_time: 360.0,
        remaining: 360.0,
        unlocked: false,
        ready: false,
        power_key: "ScudStorm".into(),
    });
    let mut hud = crate::ui::GameHUD::new();
    frame.apply_to_game_hud(&mut hud);
    let timers = hud.presentation_superweapon_timers();
    assert_eq!(
        timers.len(),
        1,
        "locked PublicTimer must not freeze onto HUD"
    );
    assert_eq!(timers[0].name, "Particle Uplink Cannon");
    assert!((timers[0].remaining - 12.5).abs() < 0.01);
    assert!(!timers[0].ready);
    assert!(timers[0].unlocked);
}

#[test]
fn restored_command_center_quotes_the_dozer_price_charged_by_production() {
    use crate::game_logic::{BuildingData, BuildingType, GameLogic, KindOf, Player, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;
    use crate::save_load::snapshot::SnapshotBuilder;

    let mut source = GameLogic::new();
    let mut owner = Player::new(0, Team::USA, "USA", true);
    owner.resources.supplies = 10_000;
    owner.add_kind_of_production_cost_change("VEHICLE", -0.25);
    source.add_player(owner);
    let builder = SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&source).unwrap();
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    builder.restore_from_snapshot(&saved, &mut logic).unwrap();

    let mut center = ThingTemplate::new("AmericaCommandCenter");
    center.add_kind_of(KindOf::Structure).set_health(1000.);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), center);
    let mut dozer = ThingTemplate::new("AmericaVehicleDozer");
    dozer.add_kind_of(KindOf::Vehicle).add_kind_of(KindOf::Dozer)
        .set_health(100.).set_cost(1000, 0);
    logic.definitions.templates.insert("AmericaVehicleDozer".into(), dozer);
    let id = logic.create_object_for_player("AmericaCommandCenter", 0, glam::Vec3::ZERO).unwrap();
    logic.host_object_mut(id).unwrap().work.building_data = Some(Box::new(BuildingData::new(BuildingType::CommandCenter)));
    logic.get_player_mut(0).unwrap().selected_objects = vec![id];

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let price = frame.commands.can_make_cameos.iter()
        .find(|entry| entry.template_name == "AmericaVehicleDozer")
        .and_then(|entry| entry.build_cost).unwrap();
    assert_eq!(price, 750);
    let before = logic.get_player(0).unwrap().effective_supplies();
    assert!(logic.enqueue_production(id, "AmericaVehicleDozer".into()));
    assert_eq!(before - logic.get_player(0).unwrap().effective_supplies(), price);
}

#[test]
fn radar_messages_do_not_chirp_before_the_first_visible_draw() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    frame.events = ["RADAR:UnitUnderAttack", "Incoming", "Alerte"]
        .into_iter()
        .enumerate()
        .map(|(kind, text)| PresentationEvent::RadarMessage {
            team: crate::game_logic::Team::Neutral,
            text: text.into(),
            args: Vec::new(),
            position: glam::Vec3::X,
            kind: kind as _,
        })
        .collect();
    assert!(frame.collect_audio_events().is_empty());
    let mut hud = crate::ui::GameHUD::new();
    frame.apply_events_to_game_hud(&mut hud);
    assert_eq!(hud.message_count_for_test(), 3);
}

#[test]
fn smoke_particles_do_not_invent_a_sound_event() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    frame.events = vec![PresentationEvent::ParticleSystemSpawned {
        id: 1,
        kind: crate::game_logic::combat_particles::CombatParticleKind::DeathSmoke,
        template_name: "SmokeSmallContinuous01".into(),
        position: glam::Vec3::X,
    }];
    assert!(frame.collect_audio_events().is_empty());
}
