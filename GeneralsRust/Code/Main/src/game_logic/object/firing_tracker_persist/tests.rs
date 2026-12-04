use super::*;
use crate::game_logic::{ObjectId, Team, ThingTemplate};

#[test]
fn typed_tracker_restores_continuation_without_idle_reload() {
    let mut source = Object::new(ThingTemplate::new("TrackerOwner"), ObjectId(1), Team::USA);
    source.consecutive_shots_at_target = 5;
    source.consecutive_shot_target = Some(ObjectId(9));
    source.continuous_fire_level = 1;
    source.continuous_fire_coast_until_frame = 200;
    source.frame_to_force_reload = 150;
    let bytes = bincode_legacy::serialize(&source.entity_lifecycle_envelope().unwrap()).unwrap();
    let saved = bincode_legacy::deserialize(&bytes).unwrap();
    let mut owner = Object::new(ThingTemplate::new("TrackerOwner"), ObjectId(1), Team::USA);
    owner.entity_apply_lifecycle_envelope(&saved).unwrap();
    assert_eq!(owner.consecutive_shots_at_target, 5);
    assert_eq!(owner.consecutive_shot_target, Some(ObjectId(9)));
    assert_eq!(owner.continuous_fire_coast_until_frame, 200);
    assert_eq!(owner.continuous_fire_level, 1);
    assert_eq!(owner.frame_to_force_reload, 0);
}

#[test]
fn malformed_tracker_preflight_does_not_apply_earlier_modules() {
    use crate::game_logic::object::entity_lifecycle_inventory::PathFollowResidual;
    let mut owner = Object::new(
        ThingTemplate::new("InvalidTrackerOwner"),
        ObjectId(1),
        Team::USA,
    );
    owner.path_extra_distance = 7.0;
    owner.consecutive_shots_at_target = 2;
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
        let mut envelope = owner.entity_lifecycle_envelope().unwrap();
        envelope.components.path_follow = Some(PathFollowResidual {
            path_extra_distance: 99.0,
            is_exact_path: true,
            is_attack_path: false,
        });
        envelope.behaviors.firing_tracker = Some(bad);
        assert!(owner.entity_apply_lifecycle_envelope(&envelope).is_err());
        assert_eq!(owner.path_extra_distance, 7.0);
        assert_eq!(owner.consecutive_shots_at_target, 2);
    }
}
