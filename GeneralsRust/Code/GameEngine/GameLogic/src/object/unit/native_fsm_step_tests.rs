//! Exercise the ordinary update of the factory's installed native machine.
use super::*;
use crate::ai::states::AIStateType;
use crate::ai::{AiCommandParams, AiCommandType, CommandSourceType};


fn sleep_deadline(bytes: &[u8]) -> u32 {
    // Common/StateMachine.cpp:803-815: version byte, sleepTill, default ID,
    // current ID. No fixture-only getter or alternative machine is needed.
    assert_eq!(bytes[0], 1);
    assert_eq!(
        u32::from_le_bytes(bytes[9..13].try_into().unwrap()),
        AIStateType::Idle as u32
    );
    u32::from_le_bytes(bytes[1..5].try_into().unwrap())
}

