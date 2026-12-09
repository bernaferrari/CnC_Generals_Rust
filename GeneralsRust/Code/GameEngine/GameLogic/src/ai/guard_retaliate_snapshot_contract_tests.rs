//! Wire fixtures for C++ AIGuardRetaliate and its embedded pickup state.
use super::*;
use crate::ai::states::AIPickUpCrateState;
use std::io::Cursor;

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn append_i32(out: &mut Vec<u8>, value: i32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn append_coord(out: &mut Vec<u8>, value: Coord3D) {
    for component in [value.x, value.y, value.z] {
        out.extend_from_slice(&component.to_le_bytes());
    }
}



fn pickup_fixture() -> Vec<u8> {
    let mut expected = vec![1, 1]; // pickup wrapper v1, AIInternalMoveToState v1
    append_coord(&mut expected, Coord3D::new(1.25, -2.5, 3.75));
    append_u32(&mut expected, 4); // PathfindLayerEnum is sizeof(enum), four bytes
    expected.push(1); // waiting for path
    append_coord(&mut expected, Coord3D::new(-4.5, 5.25, -6.0));
    append_u32(&mut expected, 0x1122_3344); // path timestamp
    append_u32(&mut expected, 0x5566_7788); // blocked repath timestamp
    expected.push(0); // adjust destinations
    append_i32(&mut expected, -17); // pickup delay
    append_coord(&mut expected, Coord3D::new(7.5, -8.25, 9.0));
    expected
}

fn pickup_with_fixture() -> AIPickUpCrateState {
    let machine = StateMachine::new(None, "pickup snapshot fixture");
    let mut pickup = AIPickUpCrateState::new(&machine);
    pickup.base.goal_position = Coord3D::new(1.25, -2.5, 3.75);
    pickup.base.goal_layer = 0x04;
    pickup.base.waiting_for_path = true;
    pickup.base.path_goal_position = Coord3D::new(-4.5, 5.25, -6.0);
    pickup.base.path_timestamp = 0x1122_3344;
    pickup.base.blocked_repath_timestamp = 0x5566_7788;
    pickup.base.adjust_destinations = false;
    pickup.delay_counter = -17;
    pickup.goal_position = Coord3D::new(7.5, -8.25, 9.0);
    pickup
}






// Access-only fixture adapter: OLD wraps this assignment in Some; wire
// assertions and the serializer exercised by the test remain identical.
trait TestPickupInstall {
    fn install_test_pickup(&mut self, pickup: AIPickUpCrateState);
}
impl TestPickupInstall for AIGuardRetaliatePickUpCrateState {
    fn install_test_pickup(&mut self, pickup: AIPickUpCrateState) {
        self.pickup = pickup;
    }
}


fn retaliate_v2_fixture(all_states: bool, current: u32) -> Vec<u8> {
    let mut bytes = vec![2, 1]; // AIGuardRetaliateMachine v2, StateMachine v1
    append_u32(&mut bytes, 0); // sleep_till
    append_u32(&mut bytes, 5005); // default is first-defined AttackAggressor
    append_u32(&mut bytes, current);
    bytes.push(u8::from(all_states));
    if all_states {
        append_i32(&mut bytes, 6);
        for id in [5000, 5001, 5002, 5003, 5004, 5005] {
            append_u32(&mut bytes, id); // C++ std::map state ID ordering
            match id {
                5000 | 5002 | 5005 => bytes.push(1),
                5001 => {
                    bytes.push(1);
                    append_u32(&mut bytes, 0x1020_3040);
                }
                5003 => {
                    bytes.push(1);
                    append_u32(&mut bytes, 0xa1b2_c3d4);
                }
                5004 => {
                    // AIPickUpCrateState v1 + AIInternalMoveToState v1, defaults.
                    bytes.extend_from_slice(&[1, 1]);
                    append_coord(&mut bytes, Coord3D::new(0.0, 0.0, 0.0));
                    append_u32(&mut bytes, 0);
                    bytes.push(0);
                    append_coord(&mut bytes, Coord3D::new(0.0, 0.0, 0.0));
                    append_u32(&mut bytes, 0);
                    append_u32(&mut bytes, 0);
                    bytes.push(1); // AIMoveToState adjust_destinations default
                    append_i32(&mut bytes, 0);
                    append_coord(&mut bytes, Coord3D::new(0.0, 0.0, 0.0));
                }
                _ => unreachable!(),
            }
        }
    } else {
        // current-only: Idle's state payload follows immediately.
        assert_eq!(current, 5001);
        bytes.push(1);
        append_u32(&mut bytes, 0x1020_3040);
    }
    append_u32(&mut bytes, 0); // goal_object_id / INVALID_ID
    append_coord(&mut bytes, Coord3D::new(0.0, 0.0, 0.0));
    bytes.extend_from_slice(&[0, 0]); // locked, default_state_inited
    append_u32(&mut bytes, 0x1234_5678); // retaliation nemesis
    append_coord(&mut bytes, Coord3D::new(1.5, -2.25, 3.0));
    bytes
}



