use super::*;

#[test]
fn unit_ability_button_name_map() {
    use crate::command_system::{CommandType, command_type_from_button_name};
    assert!(matches!(
        command_type_from_button_name("Command_Hijack"),
        Some(CommandType::Hijack { .. })
    ));
    assert!(matches!(
        command_type_from_button_name("Command_SnipeVehicle"),
        Some(CommandType::SnipeVehicle { .. })
    ));
    assert!(matches!(
        command_type_from_button_name("Command_CaptureBuilding"),
        Some(CommandType::CaptureBuilding { .. })
    ));
    assert!(matches!(
        command_type_from_button_name("Command_PlantTimedDemoCharge"),
        Some(CommandType::PlantTimedDemoCharge { .. })
    ));
    assert!(matches!(
        command_type_from_button_name("Command_BlackLotusStealCash")
            .or_else(|| command_type_from_button_name("Command_StealCashHack")),
        Some(CommandType::StealCashHack { .. })
    ));
}

#[test]
fn retail_special_power_names_map_without_fuzzy_asset_or_id_fallbacks() {
    use crate::command_system::{SpecialPowerType as Power, special_power_type_from_template_name};

    let cases = [
        (
            "AirF_SuperweaponA10ThunderboltMissileStrike",
            Power::AirForceAirstrike,
        ),
        ("AirF_SuperweaponCarpetBomb", Power::AirForceCarpetBomb),
        (
            "AirF_SuperweaponSpectreGunship",
            Power::AirForceSpectreGunship,
        ),
        (
            "Demo_SpecialAbilityDemoKellTimedCharges",
            Power::DemoKellTimedCharges,
        ),
        (
            "Demo_SpecialAbilityDemoRebelTimedCharges",
            Power::DemoRebelTimedCharges,
        ),
        (
            "Demo_SpecialAbilityKellRemoteCharges",
            Power::DemoKellRemoteCharges,
        ),
        (
            "Early_SuperweaponChinaCarpetBomb",
            Power::EarlyChinaCarpetBomb,
        ),
        (
            "Early_SuperweaponEmergencyRepair",
            Power::EarlyEmergencyRepair,
        ),
        ("Early_SuperweaponFrenzy", Power::EarlyFrenzy),
        ("Early_SuperweaponLeafletDrop", Power::EarlyLeafletDrop),
        ("Infa_SuperweaponInfantryParadrop", Power::InfantryParadrop),
        ("Lazr_LaserCannon", Power::LaserCannon),
        (
            "Lazr_SpecialAbilityLaserGuidedHowitzer",
            Power::LaserGuidedHowitzer,
        ),
        ("Nuke_SpecialAbilityHelixNukeBomb", Power::HelixNukeBomb),
        (
            "Nuke_SuperweaponChinaCarpetBomb",
            Power::NukeChinaCarpetBomb,
        ),
        ("Nuke_SuperweaponNeutronMissile", Power::NukeNeutronMissile),
        ("Nuke_SuperweaponNukeDrop", Power::NukeDrop),
        ("Slth_SuperweaponGPSScrambler", Power::StealthGpsScrambler),
        ("SpecialAbilityAmbulanceCleanupArea", Power::CleanupArea),
        (
            "SpecialAbilityBlackLotusCaptureBuilding",
            Power::BlackLotusCaptureBuilding,
        ),
        (
            "SpecialAbilityBlackLotusDisableVehicleHack",
            Power::BlackLotusDisableVehicle,
        ),
        (
            "SpecialAbilityBlackLotusStealCashHack",
            Power::BlackLotusStealCash,
        ),
        (
            "SpecialAbilityColonelBurtonRemoteCharges",
            Power::BurtonRemoteCharges,
        ),
        (
            "SpecialAbilityColonelBurtonTimedCharges",
            Power::BurtonTimedCharges,
        ),
        (
            "SpecialAbilityDisguiseAsVehicle",
            Power::DisguiseAsVehiclePower,
        ),
        (
            "SpecialAbilityHackerDisableBuilding",
            Power::HackerDisableBuilding,
        ),
        ("SpecialAbilityHelixNapalmBomb", Power::HelixNapalmBomb),
        (
            "SpecialAbilityMicrowaveDisableBuilding",
            Power::MicrowaveDisableBuilding,
        ),
        (
            "SpecialAbilityMissileDefenderLaserGuidedMissiles",
            Power::MissileDefenderLaserGuided,
        ),
        (
            "SpecialAbilityRangerCaptureBuilding",
            Power::RangerCaptureBuilding,
        ),
        (
            "SpecialAbilityRebelCaptureBuilding",
            Power::RebelCaptureBuilding,
        ),
        (
            "SpecialAbilityRedGuardCaptureBuilding",
            Power::RedGuardCaptureBuilding,
        ),
        ("SpecialAbilityTankHunterTNTAttack", Power::TankHunterTnt),
        (
            "SpecialPowerBattleshipBombardment",
            Power::BattleshipBombardment,
        ),
        (
            "SpecialPowerCommunicationsDownload",
            Power::CommunicationsDownload,
        ),
        ("SpecialPowerRadarVanScan", Power::RadarScan),
        ("SpecialPowerSpyDrone", Power::SpyDrone),
        ("SpecialPowerSpySatellite", Power::SpySatellite),
        ("SuperweaponA10ThunderboltMissileStrike", Power::Airstrike),
        ("SuperweaponAnthraxBomb", Power::AnthraxBomb),
        ("SuperweaponArtilleryBarrage", Power::Artillery),
        ("SuperweaponCarpetBomb", Power::CarpetBomb),
        ("SuperweaponCashHack", Power::CashHack),
        ("SuperweaponCIAIntelligence", Power::CiaIntelligence),
        ("SuperweaponClusterMines", Power::ClusterMines),
        ("SuperweaponCrateDrop", Power::CrateDrop),
        ("SuperweaponDaisyCutter", Power::DaisyCutter),
        ("SuperweaponEmergencyRepair", Power::EmergencyRepair),
        ("SuperweaponEMPPulse", Power::EmpPulse),
        ("SuperweaponFrenzy", Power::Frenzy),
        ("SuperweaponGPSScrambler", Power::GpsScrambler),
        ("SuperweaponLaunchBaikonurRocket", Power::BaikonurRocket),
        ("SuperweaponLeafletDrop", Power::LeafletDrop),
        ("SuperweaponNapalmStrike", Power::NapalmStrike),
        ("SuperweaponNeutronMissile", Power::NuclearMissile),
        ("SuperweaponParadropAmerica", Power::Paradrop),
        ("SuperweaponParticleUplinkCannon", Power::ParticleCannon),
        ("SuperweaponRebelAmbush", Power::Ambush),
        ("SuperweaponScudStorm", Power::ScudStorm),
        ("SuperweaponSneakAttack", Power::SneakAttack),
        ("SuperweaponSpectreGunship", Power::SpectreGunship),
        ("SuperweaponTerrorCell", Power::TerrorCell),
        ("SupW_CruiseMissile", Power::CruiseMissile),
        (
            "SupW_SuperweaponParticleUplinkCannon",
            Power::SuperweaponParticleCannon,
        ),
        (
            "SupW_SuperweaponNeutronMissile",
            Power::SuperweaponNeutronMissile,
        ),
        ("Tank_SuperweaponTankParadrop", Power::TankParadrop),
    ];

    for (name, expected) in cases {
        assert_eq!(
            special_power_type_from_template_name(name),
            Some(expected),
            "retail CommandButton special power {name} must retain its exact identity"
        );
    }

    assert_eq!(
        special_power_type_from_template_name("SuperweaponCarpetBomb_FA"),
        None,
        "condition/faction suffixes must not silently resolve to a different retail power"
    );
    assert_eq!(
        special_power_type_from_template_name("SpecialAbilityBoobyTrap"),
        None,
        "Booby Trap is an object-target ability, not a nearby superweapon"
    );
}

#[test]
fn hijacker_context_click_issues_hijack_before_attack() {
    // C++ CommandXlat.cpp:1856-1962 — hijack before enter/attack.
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));

    let mut hijacker_t = ThingTemplate::new("GLAInfantryHijacker");
    hijacker_t
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("GLAInfantryHijacker".into(), hijacker_t);
    let mut tank_t = ThingTemplate::new("AmericaTankCrusader");
    tank_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(400.0);
    logic.definitions.templates.insert("AmericaTankCrusader".into(), tank_t);

    let hijacker = logic
        .create_object_for_player("GLAInfantryHijacker", 0, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("hijacker");
    let tank = logic
        .create_object(
            "AmericaTankCrusader",
            Team::USA,
            glam::Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("tank");

    let ctx = MouseCommandContext {
        world_position: glam::Vec3::new(20.0, 0.0, 0.0),
        target_object: Some(tank),
        target_presentation: Some(PresentationTargetHint {
            id: tank,
            is_alive: true,
            is_structure: false,
            is_resource: false,
            under_construction: false,
            sold: false,
            team: Team::USA,
            is_enemy_of_local: true,
            is_neutral: false,
            template_name: "AmericaTankCrusader".into(),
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
            is_vehicle: true,
            is_aircraft: false,
            is_drone: false,
            is_carbomb: false,
            is_unmanned: false,
            is_mine: false,

            authors_carbomb_weapon_set: false,
        }),
        selected_presentation: vec![PresentationSelectedUnitHint {
            id: hijacker,
            pilot_promotion_source_owner: None,
            reject_unmanned: false,
            is_alive: true,
            is_resource_collector: false,
            is_worker: false,
            can_attack: true,
            can_move: true,
            can_request_service: true,
            can_capture: false,
            template_name: "GLAInfantryHijacker".into(),
            can_repair: false,
            is_damaged: false,
            is_vehicle: false,
            is_aircraft: false,
            is_above_terrain: false,
            is_infantry: true,
            transport_slot_count: 1,
            stored_supplies: 0,
            has_authored_supply: false,
            is_controlled_by_local: true,
            capture_power: crate::game_logic::CapturePowerKind::None,
            authors_hijacked_vehicle_crate_collide: true,
            capture_power_ready: false,
            is_salvager: false,
            can_override_special_power_destination: false,
        }],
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
    };
    let mut sys = CommandSystem::new();
    let cmd = sys
        .process_mouse_input(&ctx, &[hijacker], 0, None)
        .expect("hijack context command");
    match cmd.command_type {
        CommandType::Hijack { target_id } => assert_eq!(target_id, tank),
        other => panic!("expected Hijack before Attack, got {other:?}"),
    }
}

#[test]
fn lotus_context_click_auto_hacks_enemy_vehicle() {
    // C++ CommandXlat.cpp:2050-2084 ACTIONTYPE_DISABLE_VEHICLE_VIA_HACKING.
    let lotus = crate::game_logic::ObjectId(1);
    let tank = crate::game_logic::ObjectId(2);
    let ctx = MouseCommandContext {
        world_position: glam::Vec3::new(20.0, 0.0, 0.0),
        target_object: Some(tank),
        target_presentation: Some(PresentationTargetHint {
            id: tank,
            is_alive: true,
            is_structure: false,
            is_resource: false,
            under_construction: false,
            sold: false,
            team: crate::game_logic::Team::USA,
            is_enemy_of_local: true,
            is_neutral: false,
            template_name: "AmericaTankCrusader".into(),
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
            is_vehicle: true,
            is_aircraft: false,
            is_drone: false,
            is_carbomb: false,
            is_unmanned: false,
            is_mine: false,

            authors_carbomb_weapon_set: false,
        }),
        selected_presentation: vec![PresentationSelectedUnitHint {
            id: lotus,
            pilot_promotion_source_owner: None,
            reject_unmanned: false,
            is_alive: true,
            is_resource_collector: false,
            is_worker: false,
            can_attack: false,
            can_move: true,
            can_request_service: true,
            can_capture: false,
            template_name: "ChinaInfantryBlackLotus".into(),
            can_repair: false,
            is_damaged: false,
            is_vehicle: false,
            is_aircraft: false,
            is_above_terrain: false,
            is_infantry: true,
            transport_slot_count: 1,
            stored_supplies: 0,
            has_authored_supply: false,
            is_controlled_by_local: true,
            capture_power: crate::game_logic::CapturePowerKind::None,
            authors_hijacked_vehicle_crate_collide: false,
            capture_power_ready: false,
            is_salvager: false,
            can_override_special_power_destination: false,
        }],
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
    };
    let mut sys = CommandSystem::new();
    let cmd = sys
        .process_mouse_input(&ctx, &[lotus], 0, None)
        .expect("lotus hack context command");
    match cmd.command_type {
        CommandType::DisableVehicleHack { target_id } => assert_eq!(target_id, tank),
        other => panic!("expected DisableVehicleHack, got {other:?}"),
    }
}

#[test]
fn active_special_power_destination_steers_world_click() {
    // C++ CommandXlat.cpp:1659-1684 override dest before resume/dock/move.
    let puc = crate::game_logic::ObjectId(9);
    let dest = glam::Vec3::new(80.0, 0.0, 40.0);
    let ctx = MouseCommandContext {
        world_position: dest,
        target_object: None,
        target_presentation: None,
        selected_presentation: vec![PresentationSelectedUnitHint {
            id: puc,
            pilot_promotion_source_owner: None,
            reject_unmanned: false,
            is_alive: true,
            is_resource_collector: false,
            is_worker: false,
            can_attack: false,
            can_move: false,
            can_request_service: true,
            can_capture: false,
            template_name: "AmericaParticleCannonUplink".into(),
            can_repair: false,
            is_damaged: false,
            is_vehicle: false,
            is_aircraft: false,
            is_above_terrain: false,
            is_infantry: false,
            transport_slot_count: 0,
            stored_supplies: 0,
            has_authored_supply: false,
            is_controlled_by_local: true,
            capture_power: crate::game_logic::CapturePowerKind::None,
            authors_hijacked_vehicle_crate_collide: false,
            capture_power_ready: false,
            is_salvager: false,
            can_override_special_power_destination: true,
        }],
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
    };
    let mut sys = CommandSystem::new();
    let cmd = sys
        .process_mouse_input(&ctx, &[puc], 0, None)
        .expect("override dest command");
    match cmd.command_type {
        CommandType::OverrideSpecialPowerDestination { location } => {
            assert!((location.x - dest.x).abs() < f32::EPSILON);
            assert!((location.z - dest.z).abs() < f32::EPSILON);
        }
        other => panic!("expected OverrideSpecialPowerDestination, got {other:?}"),
    }
}
