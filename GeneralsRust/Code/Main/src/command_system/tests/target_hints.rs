use super::*;

fn hint_target(id: ObjectId) -> PresentationTargetHint {
    PresentationTargetHint {
        id,
        is_alive: true,
        is_structure: false,
        is_resource: false,
        under_construction: false,
        sold: false,
        team: crate::game_logic::Team::Neutral,
        is_enemy_of_local: false,
        is_neutral: true,
        template_name: "HintTarget".into(),
        can_be_entered: false,
        enter_available_capacity: 0,
        enter_uses_transport_slots: false,
        enter_requires_infantry: false,
        enter_forbids_aircraft: false,
        pilot_promotion_target_owner: None,
        enter_disabled_subdued: false,
        enter_is_rider_change: false,
        rider_change_allowed_templates: Vec::new(),
        is_damaged: false,
        is_friendly_of_local: false,
        provides_vehicle_repair: false,
        provides_aircraft_repair: false,
        provides_heal: false,
        can_provide_service: true,
        dock_kind: crate::game_logic::DockKind::None,
        dock_controller_is_local: false,
        stored_supplies: 0,
        has_authored_supply: false,
        capturable: false,
        immune_to_capture: false,
        capture_garrisonable: false,
        capture_nonstealthed_garrison_count: 0,
        capture_friendly_garrison_count: 0,
        capture_target_effectively_stealthed: false,
        is_crate: false,
        is_salvage_crate: false,
        is_vehicle: false,
        is_aircraft: false,
        is_drone: false,
        is_carbomb: false,
        is_unmanned: false,
        is_mine: false,

        authors_carbomb_weapon_set: false,
    }
}

fn hint_selected(id: ObjectId, template: &str) -> PresentationSelectedUnitHint {
    PresentationSelectedUnitHint {
        id,
        is_alive: true,
        is_resource_collector: false,
        is_worker: false,
        can_attack: false,
        can_move: true,
        can_request_service: true,
        can_capture: false,
        template_name: template.into(),
        can_repair: false,
        is_damaged: false,
        is_vehicle: false,
        is_aircraft: false,
        is_above_terrain: false,
        is_infantry: false,
        transport_slot_count: 1,
        stored_supplies: 0,
        has_authored_supply: false,
        is_controlled_by_local: true,
        capture_power: crate::game_logic::CapturePowerKind::None,
        authors_hijacked_vehicle_crate_collide: false,
        capture_power_ready: false,
        is_salvager: false,
        can_override_special_power_destination: false,

        pilot_promotion_source_owner: None,
        reject_unmanned: false,
    }
}

fn rmb_ctx(
    target: PresentationTargetHint,
    selected: Vec<PresentationSelectedUnitHint>,
) -> MouseCommandContext {
    MouseCommandContext {
        world_position: glam::Vec3::new(20.0, 0.0, 0.0),
        target_object: Some(target.id),
        target_presentation: Some(target),
        selected_presentation: selected,
        presentation_box_select_units: Vec::new(),
        presentation_select_similar_units: Vec::new(),
        screen_position: glam::Vec2::ZERO,
        viewport_size: None,
        world_min: None,
        world_max: None,
        mouse_button: MouseButton::Right,
        modifier_keys: ModifierKeys::default(),
        is_drag: false,
        drag_start: None,
        drag_end: None,
        drag_start_world: None,
        drag_end_world: None,
    }
}

#[test]
fn resume_construction_rmb_requires_a_local_site_and_eligible_selected_builder() {
    let tank = hint_selected(ObjectId(11), "Tank");
    let mut builder = hint_selected(ObjectId(12), "Dozer");
    builder.is_worker = true;
    let mut target = hint_target(ObjectId(13));
    target.is_structure = true;
    target.under_construction = true;
    target.is_friendly_of_local = true;
    target.is_neutral = false;
    let offers = |site: &PresentationTargetHint, actor: &PresentationSelectedUnitHint| {
        let context = rmb_ctx(site.clone(), vec![tank.clone(), actor.clone()]);
        let command = CommandSystem::new().process_mouse_input(
            &context, &[tank.id, actor.id], 0, None,
        );
        matches!(command.map(|c| c.command_type), Some(CommandType::ResumeConstruction { target_id }) if target_id == site.id)
    };
    assert!(!offers(&target, &builder), "an allied site cannot accept our builder");
    target.dock_controller_is_local = true;
    assert!(offers(&target, &builder));
    builder.is_controlled_by_local = false;
    assert!(!offers(&target, &builder));
    builder.is_controlled_by_local = true;
    builder.can_move = false;
    assert!(!offers(&target, &builder));
    builder.can_move = true;
    builder.is_alive = false;
    assert!(!offers(&target, &builder));
}

#[test]
fn hijack_rmb_follows_frozen_module_fact_not_template_name() {
    let actor = ObjectId(91);
    let tank = ObjectId(92);
    let mut target = hint_target(tank);
    target.team = crate::game_logic::Team::USA;
    target.is_enemy_of_local = true;
    target.is_neutral = false;
    target.is_vehicle = true;

    let mut module_actor = hint_selected(actor, "PlainInfiltrator");
    module_actor.authors_hijacked_vehicle_crate_collide = true;
    let mut sys = CommandSystem::new();
    let cmd = sys
        .process_mouse_input(
            &rmb_ctx(target.clone(), vec![module_actor]),
            &[actor],
            0,
            None,
        )
        .expect("module-only actor context command");
    assert!(matches!(cmd.command_type, CommandType::Hijack { target_id } if target_id == tank));

    let name_only = hint_selected(actor, "GLAInfantryHijacker");
    let mut sys = CommandSystem::new();
    let cmd = sys.process_mouse_input(&rmb_ctx(target, vec![name_only]), &[actor], 0, None);
    assert!(
        !matches!(cmd.map(|c| c.command_type), Some(CommandType::Hijack { .. })),
        "a hijacker-like template name without the frozen module fact must not issue Hijack"
    );
}

#[test]
fn tank_rmb_attacks_neutral_tech_oil() {
    // C++ getCanAttackObject is weapon-legal; neutrals/tech are attacked.
    let tank = ObjectId(1);
    let oil = ObjectId(2);
    let mut selected = hint_selected(tank, "AmericaTankCrusader");
    selected.can_attack = true;
    selected.is_vehicle = true;
    let mut target = hint_target(oil);
    target.is_structure = true;
    target.capturable = true;
    target.template_name = "TechOilDerrick".into();
    let mut sys = CommandSystem::new();
    let cmd = sys
        .process_mouse_input(&rmb_ctx(target, vec![selected]), &[tank], 0, None)
        .expect("tank RMB on oil");
    match cmd.command_type {
        CommandType::AttackObject { target_id } => assert_eq!(target_id, oil),
        other => panic!("expected AttackObject on neutral oil, got {other:?}"),
    }
}

#[test]
fn dozer_rmb_does_not_attack_enemy_tank() {
    // Dozer DISARM vs non-mine is NOT_POSSIBLE.
    let dozer = ObjectId(1);
    let tank = ObjectId(2);
    let mut selected = hint_selected(dozer, "AmericaVehicleDozer");
    selected.can_attack = true;
    selected.is_worker = true;
    selected.can_repair = true;
    let mut target = hint_target(tank);
    target.is_neutral = false;
    target.is_enemy_of_local = true;
    target.is_vehicle = true;
    target.team = crate::game_logic::Team::GLA;
    target.template_name = "AmericaTankCrusader".into();
    let mut sys = CommandSystem::new();
    let cmd = sys.process_mouse_input(&rmb_ctx(target, vec![selected]), &[dozer], 0, None);
    assert!(
        !matches!(
            cmd.as_ref().map(|c| &c.command_type),
            Some(CommandType::AttackObject { .. })
        ),
        "dozer must not Attack a non-mine, got {cmd:?}"
    );
}

#[test]
fn infantry_rmb_enters_unmanned_husk() {
    // C++ canEnterObject unmanned before capacity.
    let ranger = ObjectId(1);
    let husk = ObjectId(2);
    let mut selected = hint_selected(ranger, "AmericaInfantryRanger");
    selected.is_infantry = true;
    let mut target = hint_target(husk);
    target.is_unmanned = true;
    target.is_vehicle = true;
    target.can_be_entered = false;
    target.enter_available_capacity = 0;
    target.template_name = "AmericaTankCrusader".into();
    let mut sys = CommandSystem::new();
    let cmd = sys
        .process_mouse_input(&rmb_ctx(target, vec![selected]), &[ranger], 0, None)
        .expect("ranger RMB on husk");
    match cmd.command_type {
        CommandType::Enter { target_id } => assert_eq!(target_id, husk),
        other => panic!("expected Enter on unmanned husk, got {other:?}"),
    }
}

#[test]
fn pilot_rmb_uses_frozen_controller_for_manned_veterancy_transfer() {
    let pilot = ObjectId(1);
    let vehicle = ObjectId(2);
    let mut selected = hint_selected(pilot, "RenamedPilot");
    selected.pilot_promotion_source_owner = Some(1);
    let mut target = hint_target(vehicle);
    target.is_vehicle = true;
    target.is_unmanned = false;
    target.can_be_entered = false;
    target.pilot_promotion_target_owner = Some(1);

    let mut system = CommandSystem::new();
    let own = system
        .process_mouse_input(
            &rmb_ctx(target.clone(), vec![selected.clone()]),
            &[pilot],
            1,
            None,
        )
        .unwrap();
    assert!(matches!(own.command_type, CommandType::Enter { target_id } if target_id == vehicle));

    target.pilot_promotion_target_owner = Some(2);
    let peer = system
        .process_mouse_input(&rmb_ctx(target, vec![selected]), &[pilot], 1, None)
        .unwrap();
    assert!(!matches!(peer.command_type, CommandType::Enter { .. }));
}

#[test]
fn mixed_dozer_group_repairs_before_enter() {
    // C++ Repair is before Enter; mixed dozer+ranger must Repair.
    let dozer = ObjectId(1);
    let ranger = ObjectId(2);
    let building = ObjectId(3);
    let mut dozer_h = hint_selected(dozer, "AmericaVehicleDozer");
    dozer_h.is_worker = true;
    dozer_h.can_repair = true;
    let mut ranger_h = hint_selected(ranger, "AmericaInfantryRanger");
    ranger_h.is_infantry = true;
    ranger_h.can_attack = true;
    let mut target = hint_target(building);
    target.is_structure = true;
    target.is_damaged = true;
    target.is_neutral = false;
    target.is_friendly_of_local = true;
    target.is_enemy_of_local = false;
    target.team = crate::game_logic::Team::USA;
    target.can_be_entered = true;
    target.enter_available_capacity = 5;
    target.enter_requires_infantry = true;
    target.template_name = "AmericaBarracks".into();
    let mut sys = CommandSystem::new();
    let cmd = sys
        .process_mouse_input(
            &rmb_ctx(target, vec![dozer_h, ranger_h]),
            &[dozer, ranger],
            0,
            None,
        )
        .expect("mixed dozer RMB");
    match cmd.command_type {
        CommandType::Repair { target_id } => assert_eq!(target_id, building),
        other => panic!("expected Repair before Enter, got {other:?}"),
    }
}

#[test]
fn mixed_dozer_colonel_repairs_damaged_civilian_before_capture() {
    // Dozer + colonel on damaged civilian/tech → Repair, not Capture.
    let dozer = ObjectId(1);
    let colonel = ObjectId(2);
    let civic = ObjectId(3);
    let mut dozer_h = hint_selected(dozer, "AmericaVehicleDozer");
    dozer_h.is_worker = true;
    dozer_h.can_repair = true;
    let mut colonel_h = hint_selected(colonel, "AmericaInfantryColonelBurton");
    colonel_h.is_infantry = true;
    colonel_h.can_attack = true;
    colonel_h.can_capture = true;
    colonel_h.capture_power = crate::game_logic::CapturePowerKind::Ranger;
    colonel_h.capture_power_ready = true;
    let mut target = hint_target(civic);
    target.is_structure = true;
    target.is_damaged = true;
    target.capturable = true;
    target.template_name = "TechOilDerrick".into();
    let mut sys = CommandSystem::new();
    let cmd = sys
        .process_mouse_input(
            &rmb_ctx(target, vec![dozer_h, colonel_h]),
            &[dozer, colonel],
            0,
            None,
        )
        .expect("dozer+colonel RMB");
    match cmd.command_type {
        CommandType::Repair { target_id } => assert_eq!(target_id, civic),
        other => panic!("expected Repair before Capture, got {other:?}"),
    }
}

#[test]
fn location_power_unit_click_issues_at_location_not_object() {
    let mut system = CommandSystem::new();
    system.current_mode = CommandMode::SpecialPower {
        power_type: SpecialPowerType::Airstrike,
    };
    let click = Vec3::new(100.0, 0.0, 50.0);
    let context = MouseCommandContext {
        world_position: click,
        target_object: Some(ObjectId(99)),
        target_presentation: None,
        selected_presentation: Vec::new(),
        presentation_box_select_units: Vec::new(),
        presentation_select_similar_units: Vec::new(),
        screen_position: Vec2::new(0.0, 0.0),
        viewport_size: None,
        world_min: None,
        world_max: None,
        mouse_button: MouseButton::Left,
        modifier_keys: ModifierKeys::default(),
        is_drag: false,
        drag_start: None,
        drag_end: None,
        drag_start_world: None,
        drag_end_world: None,
    };
    let command = system
        .process_mouse_input(&context, &[ObjectId(1)], 0, None)
        .expect("location-power click must issue a command");
    match command.command_type {
        CommandType::DoSpecialPower { power_type, target } => {
            assert_eq!(power_type, SpecialPowerType::Airstrike);
            assert_eq!(
                target,
                PowerTarget::Location(click),
                "C++ NEED_TARGET_POS unit click is AT_LOCATION"
            );
        }
        other => panic!("expected DoSpecialPower, got {other:?}"),
    }

    system.current_mode = CommandMode::SpecialPower {
        power_type: SpecialPowerType::MissileDefenderLaserGuided,
    };
    let command = system
        .process_mouse_input(&context, &[ObjectId(1)], 0, None)
        .expect("object-power click must issue a command");
    match command.command_type {
        CommandType::DoSpecialPower { power_type, target } => {
            assert_eq!(power_type, SpecialPowerType::MissileDefenderLaserGuided);
            assert_eq!(
                target,
                PowerTarget::Object(ObjectId(99)),
                "NEED_OBJECT_TARGET unit click stays AT_OBJECT"
            );
        }
        other => panic!("expected DoSpecialPower, got {other:?}"),
    }
}

#[test]
fn location_target_only_covers_need_target_pos_powers() {
    use SpecialPowerType as P;
    let location_only = [
        P::Airstrike,
        P::DaisyCutter,
        P::FuelAirBomb,
        P::Frenzy,
        P::EarlyFrenzy,
        P::Paradrop,
        P::InfantryParadrop,
        P::TankParadrop,
        P::CrateDrop,
        P::ParticleCannon,
        P::SuperweaponParticleCannon,
        P::LaserCannon,
        P::SpectreGunship,
        P::AirForceSpectreGunship,
        P::Artillery,
        P::NuclearMissile,
        P::NukeNeutronMissile,
        P::Ambush,
        P::LeafletDrop,
        P::GpsScrambler,
        P::StealthGpsScrambler,
        P::EmergencyRepair,
        P::SneakAttack,
        P::CleanupArea,
        P::CarpetBomb,
        P::ScudStorm,
        P::AnthraxBomb,
        P::EmpPulse,
        P::ClusterMines,
        P::SpySatellite,
        P::SpyDrone,
        P::RadarScan,
    ];
    for power in location_only {
        assert!(
            special_power_is_location_target_only(&power),
            "{power:?} must be leftover NEED_TARGET_POS"
        );
    }
    assert!(!special_power_is_location_target_only(
        &P::BattleshipBombardment
    ));
    assert!(!special_power_is_location_target_only(
        &P::MissileDefenderLaserGuided
    ));
    assert!(!special_power_is_location_target_only(
        &P::LaserGuidedHowitzer
    ));
    assert!(!special_power_is_location_target_only(
        &P::BaikonurRocket
    ));
    assert!(!special_power_is_location_target_only(
        &P::RangerCaptureBuilding
    ));
}

#[test]
fn no_target_covers_can_do_special_power_types() {
    use SpecialPowerType as P;
    let no_target = [
        P::CiaIntelligence,
        P::CommunicationsDownload,
        P::DetonateDirtyNuke,
        P::DemoKellRemoteCharges,
        P::BurtonRemoteCharges,
        P::BattlePlanBombardment,
        P::BattlePlanHoldTheLine,
        P::BattlePlanSearchAndDestroy,
        P::BaikonurRocket,
    ];
    for power in no_target {
        assert!(
            special_power_is_no_target(&power),
            "{power:?} must leftover-call can_do_special_power"
        );
        assert!(
            !special_power_is_location_target_only(&power),
            "{power:?} is not leftover NEED_TARGET_POS"
        );
    }
    assert!(!special_power_is_no_target(&P::SpySatellite));
    assert!(!special_power_is_no_target(&P::ParticleCannon));
    assert!(!special_power_is_no_target(&P::CashHack));
}
