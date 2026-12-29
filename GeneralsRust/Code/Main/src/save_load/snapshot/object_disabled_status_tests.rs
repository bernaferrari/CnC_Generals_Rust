use super::{SnapshotBuilder, WorldSnapshot};
use crate::game_logic::{GameLogic, ObjectId, Team, ThingTemplate};
use game_engine::common::game_common::FOREVER;

fn owner() -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    world
        .definitions.templates
        .insert("DisabledOwner".into(), ThingTemplate::new("DisabledOwner"));
    let id = world
        .create_object("DisabledOwner", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    (world, id)
}
#[test]
fn original_remaining_types_belong_to_owner_and_refresh_can_shorten() {
    let (mut a, id) = owner();
    let (b, same_id) = owner();
    assert_eq!(id, same_id);
    let object = a.objects.get_mut(&id).unwrap();
    object.set_awestruck_until(100, 10);
    object.set_brainwashed_until(80, 10);
    object.set_status_disabled_held(true);
    assert!(object.has_disabled_type());
    assert!(!object.can_move());
    object.set_awestruck_until(50, 10);
    object.tick_remaining_disabled(49);
    assert!(object.status.disabled_awestruck);
    object.tick_remaining_disabled(50);
    assert!(!object.status.disabled_awestruck);
    assert!(object.status.disabled_brainwashed);
    assert!(object.clear_brainwashed());
    assert!(!object.clear_brainwashed());
    assert!(object.has_disabled_type(), "HELD remains independent");
    object.set_status_disabled_held(false);
    assert!(!object.has_disabled_type());
    object.set_awestruck_until(50, 50);
    assert!(!object.status.disabled_awestruck);
    assert!(!b.objects[&id].has_disabled_type());
    object.set_brainwashed_until(u32::MAX, 50);
    let clone = object.clone();
    object.clear_brainwashed();
    assert!(clone.status.disabled_brainwashed);
    assert!(!object.status.disabled_brainwashed);
    object.set_brainwashed_until(90, 50);
    assert!(object.clear_brainwashed());
    assert_eq!(object.status.disabled_brainwashed_until_frame, 0);
    object.set_brainwashed_until(90, 50);
    assert!(
        object.status.disabled_brainwashed,
        "clear resets NEVER, so a new set of the former deadline re-enables"
    );
    object.set_brainwashed_until(90, 100);
    assert!(
        object.status.disabled_brainwashed,
        "identical deadline is a source no-op until expiry check"
    );
    object.tick_remaining_disabled(100);
    assert!(!object.status.disabled_brainwashed);
}
#[test]
fn disabled_masks_and_deadlines_round_trip_on_each_object() {
    let (mut source, id) = owner();
    let object = source.objects.get_mut(&id).unwrap();
    object.set_awestruck_until(100, 10);
    object.set_brainwashed_until(80, 10);
    object.status.disabled_default = true;
    object.status.disabled_freefall = true;
    object.status.disabled_underpowered_until_frame = FOREVER;
    object.status.disabled_held = true;
    object.status.disabled_held_until_frame = 60;

    // Script commands and inherited disable effects can disagree in both directions.
    object.status.script_status_disabled = true;
    object.status.disabled_script_disabled_until_frame = FOREVER;
    object.status.disabled_script_underpowered = true;
    object.status.disabled_script_underpowered_until_frame = 90;

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let bytes = snapshot.to_bytes().unwrap();
    let decoded = WorldSnapshot::from_bytes(&bytes).unwrap();
    for mut receiving in [GameLogic::new(), owner().0] {
        builder.restore_from_snapshot(&decoded, &mut receiving).unwrap();
        let restored = receiving.objects.get_mut(&id).unwrap();
        assert!(restored.status.disabled_default);
        assert!(restored.status.disabled_freefall);
        assert!(!restored.status.disabled_underpowered);
        assert_eq!(restored.status.disabled_underpowered_until_frame, FOREVER);
        assert!(restored.status.disabled_held);
        assert_eq!(restored.status.disabled_held_until_frame, 60);
        assert!(restored.status.script_status_disabled);
        assert!(!restored.status.disabled_script_disabled);
        assert_eq!(restored.status.disabled_script_disabled_until_frame, FOREVER);
        assert!(!restored.status.script_status_underpowered);
        assert!(restored.status.disabled_script_underpowered);
        assert_eq!(restored.status.disabled_script_underpowered_until_frame, 90);
        assert!(restored.status.disabled_awestruck);
        assert!(restored.status.disabled_brainwashed);
        assert_eq!(restored.status.disabled_awestruck_until_frame, 100);
        assert_eq!(restored.status.disabled_brainwashed_until_frame, 80);
        restored.tick_remaining_disabled(80);
        assert!(!restored.status.disabled_brainwashed);
        assert!(restored.status.disabled_awestruck);
        restored.tick_remaining_disabled(100);
        assert!(!restored.status.disabled_awestruck);
        assert!(restored.status.disabled_held);
    }
}

#[test]
fn both_original_types_defer_native_timer_and_stealth_except_held_override() {
    let mut parser = crate::assets::IniParser::new();
    let source_text = "Object DisabledTimer\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = LifetimeUpdate TimerTag\nMinLifetime = 100\nMaxLifetime = 100\nEnd\nEnd";
    parser
        .parse_ini_content(source_text, "disabled-timer.ini")
        .unwrap();
    for brainwashed in [false, true] {
        let mut world = GameLogic::new();
        world.definitions.templates.insert(
            "DisabledTimer".into(),
            GameLogic::build_template_from_object_definition(
                "DisabledTimer",
                parser.get_definition("DisabledTimer").unwrap(),
                None,
            ),
        );
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "disabled-timer.ini".into(),
                    source_text.to_owned(),
                )])
                .unwrap(),
            )
            .unwrap();
        let id = world
            .create_object("DisabledTimer", Team::USA, glam::Vec3::ZERO)
            .unwrap();
        // ActiveBody's original InitialHealth default is zero; this positive
        // expiry fixture must author a live body before applying any disable.
        assert!(world.objects[&id].is_alive());
        assert_eq!(world.objects[&id].active_body_ledger.health.current, 100.0);
        world.timing.frame = 10;
        let object = world.objects.get_mut(&id).unwrap();
        if brainwashed {
            object.set_brainwashed_until(20, 10);
        } else {
            object.set_awestruck_until(20, 10);
        }
        assert!(!object.stealth_or_detector_update_processes());
        object.set_status_disabled_held(true);
        assert!(
            object.stealth_or_detector_update_processes(),
            "source StealthUpdate mask processes HELD even mixed"
        );
        object.set_status_disabled_held(false);
        world.tick_native_lifetime_timers(id).unwrap();
        assert!(world.objects[&id].is_alive());
        assert!(
            world.objects[&id]
                .life.native_lifecycle
                .as_ref()
                .unwrap()
                .states
                .iter()
                .any(|state| matches!(
                    state,
                    crate::game_logic::native_lifecycle::NativeLifecycleState::Lifetime {
                        active: true,
                        ..
                    }
                ))
        );
        world
            .objects
            .get_mut(&id)
            .unwrap()
            .tick_remaining_disabled(20);
        assert!(world.objects[&id].stealth_or_detector_update_processes());
        world.tick_native_lifetime_timers(id).unwrap();
        assert!(!world.objects[&id].is_alive());
    }
}
