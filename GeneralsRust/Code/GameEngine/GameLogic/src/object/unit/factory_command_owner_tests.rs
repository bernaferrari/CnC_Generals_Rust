//! Real factory command entry must use its admitted Object, with no Unit mirror.
use super::*;
use crate::ai::states::AIStateType;
use crate::ai::{AiCommandParams, AiCommandType, CommandSourceType};

#[test]
fn factory_busy_enters_actual_machine_and_preserves_owned_path_timer() {
    if !child(concat!(
        module_path!(),
        "::factory_busy_enters_actual_machine_and_preserves_owned_path_timer"
    )) {
        return;
    }
    let _serial = crate::test_sync::lock();
    definitions();
    let frame = 17_u32;
    let delay = 123;
    let _frame = RestoreAmbientFrame::set(frame.into());
    let actual = FactoryRuntime::new();
    let mut ai = actual.ai.lock().unwrap();
    ai.set_queue_for_path_time(delay);
    // CPP AIUpdate.cpp4002-4007: clear, set source, enter AI_BUSY.
    // CPP975 wakes the AI and leaves the stored path deadline alone.
    ai.execute_command(&AiCommandParams::new(
        AiCommandType::Busy,
        CommandSourceType::FromPlayer,
    ))
    .unwrap();
    assert_eq!(ai.get_current_state_id(), Some(AIStateType::Busy as u32));
    assert_eq!(ai.get_last_command_source(), CommandSourceType::FromPlayer);
    assert_eq!(ai.get_current_command(), Some(AiCommandType::Busy));
    assert!(super::super::registry::get_unit_arc(actual.id).is_none());
    assert!(Arc::ptr_eq(
        &actual.ai,
        &actual
            .owner
            .read()
            .unwrap()
            .get_ai_update_interface()
            .unwrap()
    ));
    let mut bytes = Cursor::new(Vec::new());
    assert!(
        ai.xfer_ai_update_state(&mut XferSave::new(&mut bytes, 1))
            .unwrap()
    );
    drop(ai);
    // Decode through the same production runtime topology; this only reads
    // the captured wire. It neither installs a substitute nor advances AI.
    let loaded = crate::object::object_factory::factory_ai::prepare_unit_ai(
        &actual.owner,
        &crate::common::DefaultThingTemplate::new("WireReader".into()),
        actual.id,
    );
    let mut loaded = loaded.lock().unwrap();
    assert!(
        loaded
            .xfer_ai_update_state(&mut XferLoad::new(Cursor::new(bytes.into_inner()), 1))
            .unwrap()
    );
    assert_eq!(loaded.runtime.data.queue_for_path_frame, frame + delay);
}

#[test]
fn factory_command_ignores_locked_foreign_same_id_unit() {
    if !child(concat!(
        module_path!(),
        "::factory_command_ignores_locked_foreign_same_id_unit"
    )) {
        return;
    }
    let _serial = crate::test_sync::lock();
    definitions();
    let actual = FactoryRuntime::new();
    let foreign_owner = Arc::new(RwLock::new(Object::new_test(actual.id, 200.0)));
    let foreign = Arc::new(RwLock::new(
        super::super::Unit::new(
            foreign_owner.clone(),
            &crate::common::DefaultThingTemplate::new("ForeignCommandOwner".into()),
        )
        .unwrap(),
    ));
    crate::object::registry::OBJECT_REGISTRY.register_object(actual.id, &foreign_owner);
    crate::ai::object_registry::register_legacy_object(&foreign_owner);
    super::super::register_unit(actual.id, &foreign);
    let _held_foreign = foreign.write().unwrap();
    let mut ai = actual.ai.lock().unwrap();
    ai.execute_command(&AiCommandParams::new(
        AiCommandType::Busy,
        CommandSourceType::FromPlayer,
    ))
    .unwrap();
    assert_eq!(ai.get_current_state_id(), Some(AIStateType::Busy as u32));
    assert_eq!(ai.get_last_command_source(), CommandSourceType::FromPlayer);
    assert_eq!(ai.get_current_command(), Some(AiCommandType::Busy));
    assert!(Arc::ptr_eq(
        &foreign_owner,
        &crate::object::registry::OBJECT_REGISTRY
            .get_object(actual.id)
            .unwrap(),
    ));
    assert!(Arc::ptr_eq(
        &actual.ai,
        &actual
            .owner
            .read()
            .unwrap()
            .get_ai_update_interface()
            .unwrap()
    ));
}

#[test]
fn factory_attack_sets_live_victim_position_and_weapon_limit_before_update() {
    if !child(concat!(
        module_path!(),
        "::factory_attack_sets_live_victim_position_and_weapon_limit_before_update"
    )) {
        return;
    }
    let _serial = crate::test_sync::lock();
    definitions();
    let actual = FactoryRuntime::new();
    let target_id = actual.id + 1000;
    let target = Arc::new(RwLock::new(Object::new_test(target_id, 100.0)));
    let target_pos = Coord3D::new(50.0, 60.0, 0.0);
    target.write().unwrap().set_position(&target_pos).unwrap();
    crate::ai::object_registry::register_legacy_object(&target);
    crate::object::registry::OBJECT_REGISTRY.register_object(target_id, &target);
    {
        let mut owner = actual.owner.write().unwrap();
        let mut template = crate::weapon::WeaponTemplate::new("FactoryCommandWeapon".into());
        template.attack_range = 100.0;
        template.primary_damage = 10.0;
        let mut weapons = crate::weapon::WeaponTemplateSet::new();
        weapons.set_weapon_template(crate::weapon::WeaponSlotType::Primary, Arc::new(template));
        owner.weapon_set.add_weapon_template_set(weapons);
        owner.refresh_weapon_set().unwrap();
        owner.reload_all_ammo(true).unwrap();
    }
    let mut command =
        AiCommandParams::new(AiCommandType::AttackObject, CommandSourceType::FromPlayer);
    command.obj = Some(target_id);
    command.int_value = 3;
    let mut ai = actual.ai.lock().unwrap();
    ai.execute_command(&command).unwrap();
    // CPP AIStates.cpp5516 and AIUpdate.cpp3418-3421: enter records the victim
    // directly on AI; command's limit applies after onEnter resets the weapon.
    assert_eq!(ai.get_original_victim_pos(), Some(target_pos));
    assert_eq!(ai.get_goal_object_id(), target_id);
    assert_eq!(
        ai.get_current_state_id(),
        Some(AIStateType::AttackObject as u32)
    );
    assert_eq!(
        actual
            .owner
            .read()
            .unwrap()
            .get_current_weapon()
            .unwrap()
            .0
            .max_shot_count,
        3
    );
    assert!(
        actual
            .owner
            .read()
            .unwrap()
            .ai_pending_original_victim_pos
            .is_none()
    );
}

#[test]
fn locomotorless_mobile_factory_move_to_object_enters_movement_state() {
    if !child(concat!(
        module_path!(),
        "::locomotorless_mobile_factory_move_to_object_enters_movement_state"
    )) {
        return;
    }
    let _serial = crate::test_sync::lock();
    definitions();
    let actual = FactoryRuntime::new();
    let target_id = actual.id + 1000;
    let target = Arc::new(RwLock::new(Object::new_test(target_id, 100.0)));
    crate::ai::object_registry::register_legacy_object(&target);
    crate::object::registry::OBJECT_REGISTRY.register_object(target_id, &target);
    let mut command =
        AiCommandParams::new(AiCommandType::MoveToObject, CommandSourceType::FromPlayer);
    command.obj = Some(target_id);
    let mut ai = actual.ai.lock().unwrap();
    // AIUpdate.cpp:2902-2923 gates privateMoveToObject on Object::isMobile,
    // not on an active locomotor. Object.cpp:2878-2888 makes this VEHICLE
    // fixture mobile unless it is KINDOF_IMMOBILE or disabled.
    // The set has valid surfaces, but no locomotor is currently active.
    ai.unit_ai_for_test()
        .expect("factory cached UnitAI")
        .runtime
        .data
        .locomotor_set = crate::locomotor::LocomotorSet::from_surfaces(
        crate::ai::pathfind_complete::SURFACE_GROUND,
    );
    let mut has_active = false;
    ai.with_cur_locomotor(&mut |_| has_active = true);
    assert!(!has_active);
    ai.execute_command(&command).unwrap();
    assert_eq!(
        ai.get_current_state_id(),
        Some(AIStateType::MoveTo as u32)
    );
    assert_eq!(ai.get_goal_object_id(), target_id);
}
