//! Source-derived retail wire: AIStates.cpp:733-795 and StateMachine.cpp:799-869.
//! This exercises the actual machine, not an original game binary or Object restore.
use super::*;
use crate::common::Coord3D;
use std::io::Cursor;
use std::sync::Weak;

fn original_v1_fixture(points: &[Coord3D]) -> Vec<u8> {
    let mut bytes = vec![1, 1]; // AIStateMachine then inherited StateMachine versions.
    bytes.extend_from_slice(&23u32.to_le_bytes()); // sleepTill
    bytes.extend_from_slice(&0u32.to_le_bytes()); // default AI_IDLE
    bytes.extend_from_slice(&0u32.to_le_bytes()); // current AI_IDLE
    bytes.push(0); // snapshotAllStates
    bytes.push(1); // AIIdleState version
    bytes.extend_from_slice(&7u16.to_le_bytes()); // initialSleepOffset
    bytes.extend_from_slice(&[1, 0]); // lookForTargets, inited; onEnter would change inited
    bytes.extend_from_slice(&91u32.to_le_bytes()); // goalObjectID
    for value in [5f32, 6f32, 7f32] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(&[1, 1]); // locked, defaultStateInited
    bytes.extend_from_slice(&(points.len() as i32).to_le_bytes());
    for point in points {
        for value in [point.x, point.y, point.z] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    bytes.push(0); // empty waypoint ASCII string
    bytes.push(0); // no goal squad
    bytes.extend_from_slice(&999_999u32.to_le_bytes()); // Common/StateMachine.h INVALID_STATE_ID
    bytes.extend_from_slice(&29u32.to_le_bytes()); // temporaryStateFrameEnd
    bytes
}



