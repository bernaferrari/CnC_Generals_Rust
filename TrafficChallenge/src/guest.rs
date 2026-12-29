//! One allocation per instance. The judge discards the instance after one course.
#[cfg(all(not(feature = "hybrid"), any(feature = "flow", feature = "direct")))]
use crate::baselines::Solver;
#[cfg(feature = "hybrid")]
use crate::hybrid::Solver;
#[cfg(not(any(feature = "flow", feature = "direct", feature = "hybrid")))]
use crate::solver::Solver;
use crate::{Agent, Command, Grid, wire};

// Capability marker for ABI 4 solvers that understand tracked classes 3 and 4.
#[unsafe(no_mangle)]
pub extern "C" fn armor_v1() {}

struct Guest {
    io: Vec<u8>,
    grid: Grid,
    agents: Vec<Agent>,
    commands: Vec<Command>,
    solver: Solver,
}

#[unsafe(no_mangle)]
pub extern "C" fn create(n: usize, width: usize, height: usize, cell: f32) -> usize {
    Box::into_raw(Box::new(Guest {
        io: vec![0; (width * height + wire::METADATA).max(n * wire::RECORD)],
        grid: Grid::new(width, height, cell),
        agents: Vec::with_capacity(n),
        commands: vec![Command::default(); n],
        solver: Solver::default(),
    })) as usize
}

// The only caller is the judge, which passes the handle returned by create
// back to a single live instance and never invokes two exports concurrently.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn buffer(handle: usize) -> usize {
    // SAFETY: see the instance contract above.
    unsafe { &mut *(handle as *mut Guest) }.io.as_mut_ptr() as usize
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn terrain(handle: usize) {
    // SAFETY: see the instance contract above.
    let state = unsafe { &mut *(handle as *mut Guest) };
    wire::read_terrain(&mut state.grid, &state.io);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn plan_v4(handle: usize, tick: u32) {
    // SAFETY: see the instance contract above.
    let state = unsafe { &mut *(handle as *mut Guest) };
    state.agents.clear();
    state.agents.extend(
        state
            .io
            .as_chunks::<{ wire::RECORD }>()
            .0
            .iter()
            .take(state.commands.len())
            .map(wire::decode),
    );
    state.commands.fill(Command::default());
    state
        .solver
        .plan(tick, &state.grid, &state.agents, &mut state.commands);
    for (chunk, c) in state
        .io
        .as_chunks_mut::<{ wire::COMMAND }>()
        .0
        .iter_mut()
        .zip(&state.commands)
    {
        chunk[..4].copy_from_slice(&c.velocity.x.to_le_bytes());
        chunk[4..8].copy_from_slice(&c.velocity.y.to_le_bytes());
        chunk[8..].copy_from_slice(&u32::from(c.reverse).to_le_bytes());
    }
}
