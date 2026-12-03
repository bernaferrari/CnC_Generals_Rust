//! Authored polygon queries used by the simulation.

/// A polygon descriptor with a stable identity in its receiving world.
pub trait TriggerArea: Clone {
    fn trigger_id(&self) -> i32;
    fn trigger_name(&self) -> &str;
    /// Inclusive integer bounds for a conservative broad-phase query.
    fn trigger_bounds(&self) -> Option<([i32; 2], [i32; 2])> {
        None
    }

    fn contains_trigger_point(&self, x: i32, y: i32) -> bool;
}
