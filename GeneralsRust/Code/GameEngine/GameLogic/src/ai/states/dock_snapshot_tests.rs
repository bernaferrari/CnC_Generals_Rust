//! C++ AIStates.cpp:6024-6044 gates child bytes on the wire presence flag.
use super::*;
use std::io::Cursor;



fn parent_with_child(child: AIDockMachine) -> AIDockState {
    let machine = StateMachine::new_with_owner_id(INVALID_ID, "dock-parent-wire");
    let mut state = AIDockState::new(&machine);
    state.dock_machine = Some(child);
    state
}


