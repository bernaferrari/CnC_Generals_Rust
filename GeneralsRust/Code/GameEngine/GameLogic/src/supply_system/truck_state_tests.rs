//! Borrowed family dispatch and the pre-migration generic Xfer envelope.
use super::*;
use crate::common::Coord3D;
use std::io::Cursor;

#[derive(Debug)]
pub(super) struct DrivingAi {
    idle: bool,
    state: Option<u32>,
    command: Option<AiCommandType>,
    source: CommandSourceType,
    idle_reads: std::sync::atomic::AtomicUsize,
}
impl DrivingAi {
    pub(super) fn new(idle: bool) -> Self {
        Self {
            idle,
            state: None,
            command: None,
            source: CommandSourceType::FromAi,
            idle_reads: std::sync::atomic::AtomicUsize::new(0),
        }
    }
}
impl AIUpdateInterface for DrivingAi {
    fn update(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn is_moving(&self) -> bool {
        !self.idle
    }
    fn is_idle(&self) -> bool {
        self.idle_reads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.idle
    }
    fn set_movement_target(&mut self, _: &Coord3D) -> Result<(), String> {
        Ok(())
    }
    fn get_current_state_id(&self) -> Option<u32> {
        self.state
    }
    fn get_current_command(&self) -> Option<AiCommandType> {
        self.command
    }
    fn get_last_command_source(&self) -> CommandSourceType {
        self.source
    }
}

#[test]
fn supply_constructor_is_inert_and_same_id_drivers_borrow_distinct_trucks() {
    let mut a = SupplyTruckAIUpdate::new(SupplyTruckAIUpdateData::default(), 0x70AC_0001, 0);
    let mut b = SupplyTruckAIUpdate::new(SupplyTruckAIUpdateData::default(), 0x70AC_0001, 0);
    a.force_busy_state = true;
    b.force_busy_state = true;
    let mut ai_a = DrivingAi::new(true);
    let mut ai_b = DrivingAi::new(false);
    assert_eq!(
        ai_a.idle_reads.load(std::sync::atomic::Ordering::Relaxed),
        0
    );
    assert!(a.state_machine.is_none());
    assert_eq!(
        a.update_with_ai(&mut ai_a, false),
        StateReturnType::Continue
    );
    assert_eq!(a.get_state(), SupplyTruckState::Idle);
    assert!(
        !a.force_busy_state,
        "Busy entry clears only the current owner's latch"
    );
    assert!(b.force_busy_state);
    assert!(b.state_machine.is_none());
    assert_eq!(
        b.update_with_ai(&mut ai_b, false),
        StateReturnType::Continue
    );
    assert_eq!(b.get_state(), SupplyTruckState::Busy);
    assert!(!b.force_busy_state);
    assert_eq!(a.get_state(), SupplyTruckState::Idle);
}

#[test]
fn supply_docking_predicate_reads_actual_ai_state_instead_of_last_command() {
    let mut truck = SupplyTruckAIUpdate::new(SupplyTruckAIUpdateData::default(), 0x70AC_0002, 0);
    let mut ai = DrivingAi::new(false);
    ai.command = Some(AiCommandType::Dock);
    truck.update_with_ai(&mut ai, false);
    assert_eq!(
        truck.get_state(),
        SupplyTruckState::Busy,
        "a stale Dock command is not AI_DOCK (CPP706–724)"
    );
    ai.command = Some(AiCommandType::MoveToPosition);
    ai.state = Some(crate::ai::states::AIStateType::Dock as u32);
    truck.force_wanting_state = true;
    truck.update_with_ai(&mut ai, false);
    assert_eq!(truck.get_state(), SupplyTruckState::Docking);
    assert!(
        !truck.force_wanting_state,
        "Docking onEnter clears the live latch"
    );
}

#[test]
fn supply_ordered_forced_busy_precedes_wanting_and_idle_precedes_docking() {
    let mut truck = SupplyTruckAIUpdate::new(SupplyTruckAIUpdateData::default(), 0x70AC_0003, 0);
    let mut ai = DrivingAi::new(true);
    truck.update_with_ai(&mut ai, false);
    assert_eq!(truck.get_state(), SupplyTruckState::Idle);
    truck.force_busy_state = true;
    truck.force_wanting_state = true;
    truck.update_with_ai(&mut ai, false);
    // Idle -> Busy (clears busy) -> Idle -> Wanting (clears wanting), synchronously.
    assert_eq!(truck.get_state(), SupplyTruckState::Wanting);
    assert!(!truck.force_busy_state);
    assert!(!truck.force_wanting_state);
    let mut machine = SupplyTruckStateMachine::new(0x70AC_0004);
    ai.state = Some(crate::ai::states::AIStateType::Dock as u32);
    // Busy's idle predicate wins first, then Idle's docking predicate runs.
    machine.update(&mut truck, &mut ai, false);
    assert_eq!(machine.current_state_id(), Some(ST_DOCKING));
}

#[derive(Debug)]
struct EmptyState(u32);
impl crate::state_machine::StateImplementation for EmptyState {
    fn get_id(&self) -> u32 {
        self.0
    }
    fn set_id(&mut self, id: u32) {
        self.0 = id;
    }
    fn update(&mut self) -> StateReturnType {
        StateReturnType::Continue
    }
}


// C++ StateMachine.cpp799-868; SupplyTruckAIUpdate.h44,62,79 has v1
// payloads for Wanting/Regrouping/Docking. Busy/Idle .cpp278,322 are empty.
fn all_states_table() -> Vec<u8> {
    let mut table = 5i32.to_le_bytes().to_vec();
    for id in [ST_IDLE, ST_BUSY, ST_WANTING, ST_REGROUPING, ST_DOCKING] {
        table.extend(id.to_le_bytes());
        if matches!(id, ST_WANTING | ST_REGROUPING | ST_DOCKING) {
            table.push(1);
        }
    }
    table
}
fn all_states_packet() -> Vec<u8> {
    let mut bytes = vec![1];
    for value in [37u32, ST_BUSY, ST_WANTING] {
        bytes.extend(value.to_le_bytes());
    }
    bytes.push(1);
    bytes.extend(all_states_table());
    bytes.extend(0x1234ABCDu32.to_le_bytes());
    for value in [2.5f32, -3.5, 7.0] {
        bytes.extend(value.to_le_bytes());
    }
    bytes.extend([1, 1]);
    assert_eq!(bytes.len(), 59);
    bytes
}

