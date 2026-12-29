use super::*;
use crate::game_logic::{ObjectId, Team, ThingTemplate};

#[test]
fn typed_tracker_restores_continuation_without_idle_reload() {
    let mut source = Object::new(ThingTemplate::new("TrackerOwner"), ObjectId(1), Team::USA);
    source.firing.consecutive_shots_at_target = 5;
    source.firing.consecutive_shot_target = Some(ObjectId(9));
    source.discharge.continuous_fire_level = 1;
    source.discharge.continuous_fire_coast_until_frame = 200;
    source.discharge.frame_to_force_reload = 150;
    let bytes = generals_save::codec::encode(&source.capture_object_lifecycle().unwrap()).unwrap();
    let saved = generals_save::codec::decode_exact(&bytes).unwrap();
    let mut owner = Object::new(ThingTemplate::new("TrackerOwner"), ObjectId(1), Team::USA);
    owner.apply_object_lifecycle(&saved).unwrap();
    assert_eq!(owner.firing.consecutive_shots_at_target, 5);
    assert_eq!(owner.firing.consecutive_shot_target, Some(ObjectId(9)));
    assert_eq!(owner.discharge.continuous_fire_coast_until_frame, 200);
    assert_eq!(owner.discharge.continuous_fire_level, 1);
    assert_eq!(owner.discharge.frame_to_force_reload, 0);
}

#[test]
fn malformed_tracker_preflight_does_not_apply_earlier_modules() {
    use crate::game_logic::object::entity_lifecycle_inventory::PathFollow;
    let mut owner = Object::new(
        ThingTemplate::new("InvalidTrackerOwner"),
        ObjectId(1),
        Team::USA,
    );
    owner.navigation.path_extra_distance = 7.0;
    owner.firing.consecutive_shots_at_target = 2;
    for bad in [
        FiringTrackerPersist {
            consecutive_shots: u32::MAX,
            consecutive_target: None,
            continuous_fire_level: 0,
            coast_until_frame: 50,
        },
        FiringTrackerPersist {
            consecutive_shots: 1,
            consecutive_target: Some(ObjectId(0)),
            continuous_fire_level: 0,
            coast_until_frame: 50,
        },
        FiringTrackerPersist {
            consecutive_shots: 1,
            consecutive_target: None,
            continuous_fire_level: 3,
            coast_until_frame: 50,
        },
    ] {
        let mut envelope = owner.capture_object_lifecycle().unwrap();
        envelope.components.path_follow = Some(PathFollow {
            path_extra_distance: 99.0,
            is_exact_path: true,
            is_attack_path: false,
        });
        envelope.behaviors.firing_tracker = Some(bad);
        assert!(owner.apply_object_lifecycle(&envelope).is_err());
        assert_eq!(owner.navigation.path_extra_distance, 7.0);
        assert_eq!(owner.firing.consecutive_shots_at_target, 2);
    }
}
