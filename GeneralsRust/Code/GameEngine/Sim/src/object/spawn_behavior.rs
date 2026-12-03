//! Per-producer continuation for the SpawnBehavior module.

/// Scalar continuation owned by a single producer. The host retains the
/// ordered child roster and resolves template names against its own catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnBehaviorState {
    pub template_name: String,
    pub first_batch_count: i32,
    pub aggregate_health: bool,
    pub self_tasking_spawn_count: u32,
    /// `-1` until the first spawn. Zero represents an emptied roster.
    pub spawn_count: i32,
}

impl Default for SpawnBehaviorState {
    fn default() -> Self {
        Self {
            template_name: String::new(),
            first_batch_count: 0,
            aggregate_health: false,
            self_tasking_spawn_count: 0,
            spawn_count: -1,
        }
    }
}
