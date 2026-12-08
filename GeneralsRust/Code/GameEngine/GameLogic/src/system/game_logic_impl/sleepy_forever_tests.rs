//! Bound the packed Forever sentinel on pathological restored logic frames.
//! C++ compares the unpacked wake with `>` only, so the 30-bit maximum is due
//! when the logic frame reaches or passes it (GameLogic.cpp:3710-3713).
use super::sleepy_parity_tests::counting_ptr;
use super::*;

fn prepare_owner(
    logic: &mut GameLogic,
    factory: &mut crate::object::object_factory::ObjectFactory,
) -> ObjectID {
    factory
        .prepare_object(
            logic,
            Arc::new(crate::common::DefaultThingTemplate::new(
                "ForeverSchedulerOwner".into(),
            )),
            crate::common::Coord3D::ZERO,
            None,
            crate::object::object_factory::ObjectCreationFlags::NO_AI,
        )
        .unwrap()
}

#[test]
fn forever_is_due_at_or_after_packed_frame_limit() {
    let mut logic = GameLogic::new();
    let mut factory = crate::object::object_factory::ObjectFactory::new();
    let id = prepare_owner(&mut logic, &mut factory);
    let (module, _calls) = counting_ptr(DisabledMaskType::empty(), UpdateSleepTime::Forever);
    logic.register_sleepy_update_module(id, module.clone(), UPDATE_SLEEP_FOREVER_FRAMES);

    let before = UPDATE_SLEEP_FOREVER_FRAMES - 1;
    logic.frame = before;
    assert!(logic.next_owned_scheduled_update(before).unwrap().is_none());

    for frame in [
        UPDATE_SLEEP_FOREVER_FRAMES,
        UPDATE_SLEEP_FOREVER_FRAMES + 1,
        u32::MAX,
    ] {
        logic.frame = frame;
        let scheduled = logic
            .next_owned_scheduled_update(frame)
            .unwrap()
            .expect("Forever wake compares equal/before the logic frame");
        assert_eq!(scheduled.object_id, id);
        assert!(Arc::ptr_eq(&scheduled.module, &module));
        assert_eq!(
            logic.sleepy_entry_for(&module),
            Some((id, UPDATE_SLEEP_FOREVER_FRAMES))
        );
        assert_eq!(logic.sleepy_update_count(), 1);
    }
}
