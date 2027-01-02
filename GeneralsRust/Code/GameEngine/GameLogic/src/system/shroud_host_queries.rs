//! GameLogic-side world access for the sim-owned `ShroudManager` passes.
//!
//! The shroud domain lives in `generals_sim::shroud` and takes the world reads
//! it needs through [`ShroudWorldQueries`]. This
//! adapter supplies the same answers the original GameLogic copy produced —
//! same locks, taken in the same order — so the move changes where the code
//! lives, not when or how it observes the world.
//!
//! Lock/order parity notes:
//! - `ShroudManager::update` acquires the object scope at the original
//!   `ObjectManager` read-lock position (after per-player visible sets are
//!   cleared, before pending-reveal processing). The returned scoped view
//!   answers every remaining query while that one guard stays held, exactly
//!   like the original `&ObjectManager` borrow.




