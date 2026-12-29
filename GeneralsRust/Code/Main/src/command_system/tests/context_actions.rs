use super::*;

#[test]
fn legacy_weapon_command_without_shot_field_uses_cxx_no_max_default() {
    let original = CommandType::DoWeapon {
        weapon_slot: WeaponSlot::Primary,
        max_shots_to_fire: i32::MAX,
        target: WeaponTarget::Location(Vec3::ZERO),
    };
    let mut encoded = serde_json::to_value(&original).expect("serialize weapon command");
    encoded["DoWeapon"]
        .as_object_mut()
        .expect("DoWeapon payload")
        .remove("max_shots_to_fire");

    let decoded: CommandType = serde_json::from_value(encoded).expect("deserialize legacy command");
    assert_eq!(decoded, original);
}

#[test]
fn test_command_creation() {
    let mut system = CommandSystem::new();
    let context = MouseCommandContext {
        world_position: Vec3::new(100.0, 0.0, 100.0),
        target_object: None,
        target_presentation: None,
        selected_presentation: Vec::new(),
        presentation_box_select_units: Vec::new(),
        presentation_select_similar_units: Vec::new(),
        screen_position: Vec2::new(400.0, 300.0),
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

    let mut game_logic = GameLogic::new();
    let selected_units = vec![ObjectId(1)];

    if let Some(command) =
        system.process_mouse_input(&context, &selected_units, 0, Some(&game_logic))
    {
        match command.command_type {
            CommandType::MoveTo { destination, .. } => {
                assert_eq!(destination, Vec3::new(100.0, 0.0, 100.0));
            }
            _ => panic!("Expected MoveTo command"),
        }
    } else {
        panic!("Expected command to be created");
    }
}

#[test]
fn boot_gather_classification_requires_authored_supply_source_not_basename() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let system = CommandSystem::new();
    let mut game_logic = GameLogic::new();

    let mut harvester_template = ThingTemplate::new("RetailSupplyTruck");
    harvester_template
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Harvester)
        .set_health(100.0);
    game_logic.add_object(Object::new(harvester_template, ObjectId(1), Team::USA));

    let mut supply_template = ThingTemplate::new("ArbitraryRetailSupplyIdentity");
    supply_template
        .add_kind_of(KindOf::SupplySource)
        .add_kind_of(KindOf::Resource)
        .add_kind_of(KindOf::Harvestable)
        .set_health(1.0);
    game_logic.add_object(Object::new(supply_template, ObjectId(2), Team::Neutral));

    let mut lookalike_template = ThingTemplate::new("SupplyPileNamedButNotAuthored");
    lookalike_template
        .add_kind_of(KindOf::Structure)
        .set_health(1.0);
    game_logic.add_object(Object::new(lookalike_template, ObjectId(3), Team::Neutral));

    assert!(
        system.can_gather_from_target(&[ObjectId(1)], ObjectId(2), &game_logic),
        "a player-owned HARVESTER must be able to target an authored neutral supply source"
    );
    assert!(
        !system.can_gather_from_target(&[ObjectId(1)], ObjectId(3), &game_logic),
        "a supply-looking template name must not manufacture Gather authority"
    );
}

#[test]
fn test_command_execution() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let system = CommandSystem::new();
    let mut game_logic = GameLogic::new();

    // Create test object using a minimal thing template
    let mut template = ThingTemplate::new("TestUnit");
    template.add_kind_of(KindOf::Vehicle);
    template.set_health(100.0);

    let mut obj = Object::new(template, ObjectId(1), Team::USA);
    obj.set_position(Vec3::new(0.0, 0.0, 0.0));
    game_logic.add_object(obj);

    let command = GameCommand {
        command_type: CommandType::MoveTo {
            destination: Vec3::new(50.0, 0.0, 50.0),
            waypoints: Vec::new(),
        },
        player_id: 0,
        command_id: 1,
        timestamp: SystemTime::now(),
        selected_units: vec![ObjectId(1)],
        modifier_keys: ModifierKeys::default(),
    };

    let result = system.execute_command(&command, &mut game_logic);
    assert!(result == CommandResult::Success);
}

#[test]
fn right_click_heal_pad_issues_get_healed() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut system = CommandSystem::new();
    let mut game_logic = GameLogic::new();

    let mut infantry_template = ThingTemplate::new("TestInfantry");
    infantry_template
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    let mut infantry = Object::new(infantry_template, ObjectId(1), Team::USA);
    // Damage authority freezes mid-frame HP on take_damage; set current directly
    // so is_damaged() is observable without a shadow writeback session.
    infantry.active_body_ledger.health.current = (infantry.active_body_ledger.health.maximum - 25.0).max(1.0);
    game_logic.add_object(infantry);

    let mut heal_pad_template = ThingTemplate::new("TestHealPad");
    heal_pad_template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::HealPad)
        .add_kind_of(KindOf::Selectable)
        .set_health(900.0);
    let heal_pad = Object::new(heal_pad_template, ObjectId(2), Team::USA);
    game_logic.add_object(heal_pad);

    let context = MouseCommandContext {
        world_position: Vec3::new(0.0, 0.0, 0.0),
        target_object: Some(ObjectId(2)),
        target_presentation: None,
        selected_presentation: Vec::new(),
        presentation_box_select_units: Vec::new(),
        presentation_select_similar_units: Vec::new(),
        screen_position: Vec2::new(0.0, 0.0),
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

    let command = system
        .process_mouse_input(&context, &[ObjectId(1)], 0, Some(&game_logic))
        .expect("right click should generate a command");
    assert!(
        matches!(
            command.command_type,
            CommandType::GetHealed {
                target_id: ObjectId(2)
            }
        ),
        "heal pad target should issue GetHealed"
    );
}

#[test]
fn right_click_repair_pad_issues_get_repaired() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut system = CommandSystem::new();
    let mut game_logic = GameLogic::new();

    let mut vehicle_template = ThingTemplate::new("TestTank");
    vehicle_template
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(250.0);
    let mut vehicle = Object::new(vehicle_template, ObjectId(10), Team::USA);
    // Damage authority freezes mid-frame HP on take_damage; set current directly
    // so is_damaged() is observable without a shadow writeback session.
    vehicle.active_body_ledger.health.current = (vehicle.active_body_ledger.health.maximum - 30.0).max(1.0);
    game_logic.add_object(vehicle);

    let mut repair_pad_template = ThingTemplate::new("TestRepairPad");
    repair_pad_template.docking.repair_dock_frames_for_full_heal = Some(150.0);
    repair_pad_template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::RepairPad)
        .add_kind_of(KindOf::Selectable)
        .set_health(1000.0);
    let repair_pad = Object::new(repair_pad_template, ObjectId(11), Team::USA);
    game_logic.add_object(repair_pad);

    let context = MouseCommandContext {
        world_position: Vec3::new(0.0, 0.0, 0.0),
        target_object: Some(ObjectId(11)),
        target_presentation: None,
        selected_presentation: Vec::new(),
        presentation_box_select_units: Vec::new(),
        presentation_select_similar_units: Vec::new(),
        screen_position: Vec2::new(0.0, 0.0),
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

    let command = system
        .process_mouse_input(&context, &[ObjectId(10)], 0, Some(&game_logic))
        .expect("right click should generate a command");
    assert!(
        matches!(
            command.command_type,
            CommandType::GetRepaired {
                target_id: ObjectId(11)
            }
        ),
        "repair pad target should issue GetRepaired"
    );
}

#[test]
fn right_click_service_uses_authored_kindof_not_service_shaped_names() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut system = CommandSystem::new();
    let mut game_logic = GameLogic::new();

    let mut vehicle_template = ThingTemplate::new("RetailGroundVehicle");
    vehicle_template
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(250.0);
    let mut vehicle = Object::new(vehicle_template, ObjectId(40), Team::USA);
    vehicle.active_body_ledger.health.current = 100.0;
    game_logic.add_object(vehicle);

    let mut infantry_template = ThingTemplate::new("RetailInfantry");
    infantry_template
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    let mut infantry = Object::new(infantry_template, ObjectId(41), Team::USA);
    infantry.active_body_ledger.health.current = 50.0;
    game_logic.add_object(infantry);

    // These names intentionally deny every legacy string heuristic.  The
    // parsed-equivalent KindOf is the only service authority.
    let mut repair_pad_template = ThingTemplate::new("SourceTaggedGroundService");
    repair_pad_template.docking.repair_dock_frames_for_full_heal = Some(150.0);
    repair_pad_template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::RepairPad)
        .set_health(1_000.0);
    game_logic.add_object(Object::new(repair_pad_template, ObjectId(42), Team::USA));
    let mut heal_pad_template = ThingTemplate::new("SourceTaggedMedicalService");
    heal_pad_template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::HealPad)
        .set_health(1_000.0);
    game_logic.add_object(Object::new(heal_pad_template, ObjectId(43), Team::USA));

    // These names would previously fabricate a BuildingType/provider even
    // though the retail KindOf source says nothing about a service role.
    let mut fake_repair_template = ThingTemplate::new("RepairHospitalAirfieldWithoutTag");
    fake_repair_template
        .add_kind_of(KindOf::Structure)
        .set_health(1_000.0);
    game_logic.add_object(Object::new(fake_repair_template, ObjectId(44), Team::USA));
    let mut fake_heal_template = ThingTemplate::new("HospitalMedicWithoutTag");
    fake_heal_template
        .add_kind_of(KindOf::Structure)
        .set_health(1_000.0);
    game_logic.add_object(Object::new(fake_heal_template, ObjectId(45), Team::USA));

    let context_for = |target_object| MouseCommandContext {
        world_position: Vec3::ZERO,
        target_object: Some(target_object),
        target_presentation: None,
        selected_presentation: Vec::new(),
        presentation_box_select_units: Vec::new(),
        presentation_select_similar_units: Vec::new(),
        screen_position: Vec2::ZERO,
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

    let repair = system
        .process_mouse_input(
            &context_for(ObjectId(42)),
            &[ObjectId(40)],
            0,
            Some(&game_logic),
        )
        .expect("RMB command at authored repair pad");
    assert!(matches!(
        repair.command_type,
        CommandType::GetRepaired { .. }
    ));
    let reject_repair = system
        .process_mouse_input(
            &context_for(ObjectId(44)),
            &[ObjectId(40)],
            0,
            Some(&game_logic),
        )
        .expect("RMB command at untagged name-only target");
    assert!(matches!(
        reject_repair.command_type,
        CommandType::MoveTo { .. }
    ));

    let heal = system
        .process_mouse_input(
            &context_for(ObjectId(43)),
            &[ObjectId(41)],
            0,
            Some(&game_logic),
        )
        .expect("RMB command at authored heal pad");
    assert!(matches!(heal.command_type, CommandType::GetHealed { .. }));
    let reject_heal = system
        .process_mouse_input(
            &context_for(ObjectId(45)),
            &[ObjectId(41)],
            0,
            Some(&game_logic),
        )
        .expect("RMB command at untagged medical-looking target");
    assert!(matches!(
        reject_heal.command_type,
        CommandType::MoveTo { .. }
    ));
}

#[test]
fn construct_and_structure_repair_require_authored_dozer_kindof() {
    use crate::command_system::CommandableObject;
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut name_only = ThingTemplate::new("DozerWorkerConstructionNamedOnly");
    name_only.add_kind_of(KindOf::Vehicle).set_health(100.0);
    let name_only = Object::new(name_only, ObjectId(50), Team::USA);
    assert!(
        !CommandableObject::can_construct(&name_only) && !CommandableObject::can_repair(&name_only),
        "name-only worker/dozer spelling must not grant C++ DOZER authority"
    );

    let mut authored = ThingTemplate::new("SourceTaggedBuilder");
    authored
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Dozer)
        .set_health(100.0);
    let authored = Object::new(authored, ObjectId(51), Team::USA);
    assert!(
        CommandableObject::can_construct(&authored) && CommandableObject::can_repair(&authored),
        "an arbitrary basename with authored DOZER must retain C++ authority"
    );
}

#[test]
fn drag_selection_prefers_world_drag_bounds_when_provided() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    let mut system = CommandSystem::new();
    let mut game_logic = GameLogic::new();
    game_logic.add_player(Player::new(0, Team::USA, "TestPlayer", true));

    let mut template = ThingTemplate::new("TestUnit");
    template
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);

    let mut near = Object::new(template.clone(), ObjectId(31), Team::USA);
    near.set_position(Vec3::new(10.0, 0.0, 10.0));
    // C++ drag select is owner-scoped (InGameUI picks the local player's
    // objects); the exact-owner bounds probe needs the fixture stamped.
    near.owner_player_id = Some(0);
    game_logic.add_object(near);

    let mut far = Object::new(template, ObjectId(32), Team::USA);
    far.set_position(Vec3::new(120.0, 0.0, 120.0));
    far.owner_player_id = Some(0);
    game_logic.add_object(far);

    let context = MouseCommandContext {
        world_position: Vec3::new(0.0, 0.0, 0.0),
        target_object: None,
        target_presentation: None,
        selected_presentation: Vec::new(),
        presentation_box_select_units: Vec::new(),
        presentation_select_similar_units: Vec::new(),
        screen_position: Vec2::new(0.0, 0.0),
        viewport_size: Some(Vec2::new(1024.0, 768.0)),
        world_min: Some(Vec3::new(-256.0, 0.0, -256.0)),
        world_max: Some(Vec3::new(256.0, 0.0, 256.0)),
        mouse_button: MouseButton::Left,
        modifier_keys: ModifierKeys::default(),
        is_drag: true,
        drag_start: Some(Vec2::new(999.0, 999.0)),
        drag_end: Some(Vec2::new(1000.0, 1000.0)),
        drag_start_world: Some(Vec3::new(0.0, 0.0, 0.0)),
        drag_end_world: Some(Vec3::new(50.0, 0.0, 50.0)),
    };

    let command = system
        .process_mouse_input(&context, &[], 0, Some(&game_logic))
        .expect("drag selection should produce command");

    match command.command_type {
        CommandType::CreateSelectedGroup { units, .. } => {
            assert!(units.contains(&ObjectId(31)));
            assert!(!units.contains(&ObjectId(32)));
        }
        other => panic!("expected drag CreateSelectedGroup command, got {other:?}"),
    }
}

#[test]
fn right_click_ctrl_force_attacks_object() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));

    let mut ranger_t = ThingTemplate::new("AmericaInfantryRanger");
    ranger_t
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger_t);
    let mut rebel_t = ThingTemplate::new("GLAInfantryRebel");
    rebel_t
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic.definitions.templates.insert("GLAInfantryRebel".into(), rebel_t);

    let attacker = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("attacker");
    let target = logic
        .create_object(
            "GLAInfantryRebel",
            Team::GLA,
            glam::Vec3::new(50.0, 0.0, 0.0),
        )
        .expect("target");

    let ctx = MouseCommandContext {
        world_position: glam::Vec3::new(50.0, 0.0, 0.0),
        target_object: Some(target),
        target_presentation: None,
        selected_presentation: Vec::new(),
        presentation_box_select_units: Vec::new(),
        presentation_select_similar_units: Vec::new(),
        screen_position: glam::Vec2::ZERO,
        viewport_size: None,
        world_min: None,
        world_max: None,
        mouse_button: MouseButton::Right,
        modifier_keys: ModifierKeys {
            ctrl: true,
            shift: false,
            alt: false,
        },
        is_drag: false,
        drag_start: None,
        drag_end: None,
        drag_start_world: None,
        drag_end_world: None,
    };
    let mut sys = CommandSystem::new();
    let cmd = sys
        .process_mouse_input(&ctx, &[attacker], 0, Some(&logic))
        .expect("ctrl RMB should produce command");
    match cmd.command_type {
        CommandType::ForceAttackObject { target_id } => assert_eq!(target_id, target),
        other => panic!("expected ForceAttackObject, got {other:?}"),
    }
}

#[test]
fn right_click_ctrl_force_attacks_ground() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));

    let mut ranger_t = ThingTemplate::new("AmericaInfantryRanger");
    ranger_t
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger_t);

    let attacker = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("attacker");

    let loc = glam::Vec3::new(80.0, 0.0, 40.0);
    let ctx = MouseCommandContext {
        world_position: loc,
        target_object: None,
        target_presentation: None,
        selected_presentation: Vec::new(),
        presentation_box_select_units: Vec::new(),
        presentation_select_similar_units: Vec::new(),
        screen_position: glam::Vec2::ZERO,
        viewport_size: None,
        world_min: None,
        world_max: None,
        mouse_button: MouseButton::Right,
        modifier_keys: ModifierKeys {
            ctrl: true,
            shift: false,
            alt: false,
        },
        is_drag: false,
        drag_start: None,
        drag_end: None,
        drag_start_world: None,
        drag_end_world: None,
    };
    let mut sys = CommandSystem::new();
    let cmd = sys
        .process_mouse_input(&ctx, &[attacker], 0, Some(&logic))
        .expect("ctrl RMB ground should produce command");
    match cmd.command_type {
        CommandType::ForceAttackGround { location } => {
            assert!((location - loc).length() < 0.1);
        }
        other => panic!("expected ForceAttackGround, got {other:?}"),
    }
}

#[test]
fn right_click_waypoint_mode_outranks_ctrl_force_attack() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));

    let mut ranger_t = ThingTemplate::new("AmericaInfantryRanger");
    ranger_t
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger_t);
    let mut rebel_t = ThingTemplate::new("GLAInfantryRebel");
    rebel_t
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic.definitions.templates.insert("GLAInfantryRebel".into(), rebel_t);

    let attacker = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("attacker");
    let target = logic
        .create_object(
            "GLAInfantryRebel",
            Team::GLA,
            glam::Vec3::new(50.0, 0.0, 0.0),
        )
        .expect("target");

    let loc = glam::Vec3::new(50.0, 0.0, 0.0);
    let ctx = MouseCommandContext {
        world_position: loc,
        target_object: Some(target),
        target_presentation: None,
        selected_presentation: Vec::new(),
        presentation_box_select_units: Vec::new(),
        presentation_select_similar_units: Vec::new(),
        screen_position: glam::Vec2::ZERO,
        viewport_size: None,
        world_min: None,
        world_max: None,
        mouse_button: MouseButton::Right,
        modifier_keys: ModifierKeys {
            ctrl: true,
            shift: false,
            alt: true,
        },
        is_drag: false,
        drag_start: None,
        drag_end: None,
        drag_start_world: None,
        drag_end_world: None,
    };
    let mut sys = CommandSystem::new();
    let cmd = sys
        .process_mouse_input(&ctx, &[attacker], 0, Some(&logic))
        .expect("waypoint+ctrl RMB should produce command");
    match cmd.command_type {
        CommandType::AddWaypoint { destination } => {
            assert!((destination - loc).length() < 0.1);
        }
        other => panic!("expected AddWaypoint over ForceAttack, got {other:?}"),
    }

    let ctx_sticky = MouseCommandContext {
        modifier_keys: ModifierKeys {
            ctrl: true,
            shift: false,
            alt: false,
        },
        ..ctx
    };
    sys.set_waypoint_mode_for_player(0, true);
    let cmd = sys
        .process_mouse_input(&ctx_sticky, &[attacker], 0, Some(&logic))
        .expect("sticky waypoint+ctrl should produce command");
    match cmd.command_type {
        CommandType::AddWaypoint { .. } => {}
        other => panic!("sticky waypoint must outrank Ctrl, got {other:?}"),
    }
}

#[test]
fn right_click_damaged_vehicle_get_repaired_context() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));

    let mut tank_t = ThingTemplate::new("AmericaTankCrusader");
    tank_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(500.0);
    logic.definitions.templates.insert(tank_t.name.clone(), tank_t);
    let mut wf_t = ThingTemplate::new("AmericaWarFactory");
    wf_t.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::RepairPad)
        .set_health(2000.0);
    wf_t.docking.repair_dock_frames_for_full_heal = Some(150.0);
    logic.definitions.templates.insert(wf_t.name.clone(), wf_t);

    let tank = logic
        .create_object_for_player("AmericaTankCrusader", 0, glam::Vec3::ZERO)
        .expect("tank");
    let wf = logic
        .create_object_for_player("AmericaWarFactory", 0, glam::Vec3::new(40.0, 0.0, 0.0))
        .expect("war factory with a repair pad");
    logic.host_object_mut(tank).unwrap().active_body_ledger.health.current = 100.0;

    let ctx = MouseCommandContext {
        world_position: glam::Vec3::new(40.0, 0.0, 0.0),
        target_object: Some(wf),
        target_presentation: None,
        selected_presentation: Vec::new(),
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
        .process_mouse_input(&ctx, &[tank], 0, Some(&logic))
        .expect("context command");
    match cmd.command_type {
        CommandType::GetRepaired { target_id } => assert_eq!(target_id, wf),
        other => panic!("expected GetRepaired, got {other:?}"),
    }
}

#[test]
fn return_to_base_named_command_reaches_existing_aircraft_executor_route() {
    for name in [
        "Command_ReturnToBase",
        "returntobase",
        "  COMMAND_return_to_base  ",
    ] {
        assert!(
            matches!(
                command_type_from_button_name(name),
                Some(CommandType::ReturnToBase)
            ),
            "existing UI command {name} must reach the executor"
        );
    }
    assert!(command_type_from_button_name("Command_ReturnToBaseUnknown").is_none());
}

#[test]
fn command_type_from_button_name_view_and_formation() {
    use crate::command_system::{CommandType, command_type_from_button_name};
    assert!(matches!(
        command_type_from_button_name("Command_CreateFormation"),
        Some(CommandType::CreateFormation)
    ));
    assert!(matches!(
        command_type_from_button_name("Command_ViewCommandCenter"),
        Some(CommandType::ViewCommandCenter)
    ));
    assert!(matches!(
        command_type_from_button_name("Command_ViewLastRadarEvent"),
        Some(CommandType::ViewLastRadarEvent)
    ));
    assert!(matches!(
        command_type_from_button_name("Command_PlaceBeacon"),
        Some(CommandType::PlaceBeacon { .. })
    ));
    assert!(matches!(
        command_type_from_button_name("Command_RemoveBeacon"),
        Some(CommandType::RemoveBeacon)
    ));
    assert!(matches!(
        command_type_from_button_name("Command_Cheer"),
        Some(CommandType::Cheer)
    ));
    assert!(matches!(
        command_type_from_button_name("Command_Deploy"),
        Some(CommandType::Deploy)
    ));
}
