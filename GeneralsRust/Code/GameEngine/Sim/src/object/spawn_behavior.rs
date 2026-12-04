//! Per-producer continuation for the SpawnBehavior module.

/// Scheduler state transferred by SpawnBehavior::xfer (SpawnBehavior.cpp:1071–1125).
/// The host persists child and door identities alongside this record.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SpawnBehaviorContinuation {
    pub initial_times_inited: bool,
    pub spawn_template_name: String,
    pub oneshot_countdown: i32,
    pub frames_to_wait: i32,
    pub first_batch_count: i32,
    pub replacement_times: Vec<u32>,
    pub active: bool,
    pub aggregate_health: bool,
    pub spawn_count: i32,
    pub self_tasking_spawn_count: u32,
}

/// Simulation and scheduler state owned by a single producer. The host retains the
/// ordered child roster and resolves template names against its own catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnBehaviorState {
    pub template_name: String,
    pub first_batch_count: i32,
    pub aggregate_health: bool,
    pub self_tasking_spawn_count: u32,
    /// `-1` until the first spawn. Zero represents an emptied roster.
    pub spawn_count: i32,
    /// C++ SpawnBehavior::m_framesToWait.
    pub frames_to_wait: i32,
    /// C++ SpawnBehavior::m_replacementTimes in insertion order.
    replacement_times: Vec<u32>,
    pub initial_times_inited: bool,
    pub active: bool,
    /// C++ SpawnBehavior::m_oneShotCountdown. Non-one-shot modules start at -1.
    pub oneshot_remaining: i32,
    pub template_index: u32,
    pub initial_burst_remaining: u32,
}

impl Default for SpawnBehaviorState {
    fn default() -> Self {
        Self {
            template_name: String::new(),
            first_batch_count: 0,
            aggregate_health: false,
            self_tasking_spawn_count: 0,
            spawn_count: -1,
            frames_to_wait: 0,
            replacement_times: Vec::new(),
            initial_times_inited: false,
            active: true,
            oneshot_remaining: -1,
            template_index: 0,
            initial_burst_remaining: 0,
        }
    }
}

impl SpawnBehaviorState {
    pub fn new(
        template_name: String,
        aggregate_health: bool,
        oneshot_remaining: i32,
        initial_burst_remaining: u32,
    ) -> Self {
        Self {
            template_name,
            aggregate_health,
            oneshot_remaining,
            initial_burst_remaining,
            ..Self::default()
        }
    }

    pub fn enqueue_replacement(&mut self, due_frame: u32) {
        self.replacement_times.push(due_frame);
    }

    pub fn replacement_times(&self) -> &[u32] {
        &self.replacement_times
    }

    pub fn capture_continuation(&self) -> SpawnBehaviorContinuation {
        SpawnBehaviorContinuation {
            initial_times_inited: self.initial_times_inited,
            spawn_template_name: self.template_name.clone(),
            oneshot_countdown: self.oneshot_remaining,
            frames_to_wait: self.frames_to_wait,
            first_batch_count: self.first_batch_count,
            replacement_times: self.replacement_times.clone(),
            active: self.active,
            aggregate_health: self.aggregate_health,
            spawn_count: self.spawn_count,
            self_tasking_spawn_count: self.self_tasking_spawn_count,
        }
    }

    pub fn from_continuation(
        saved: SpawnBehaviorContinuation,
        authored_initial_burst: u32,
    ) -> Self {
        Self {
            template_name: saved.spawn_template_name,
            first_batch_count: saved.first_batch_count,
            aggregate_health: saved.aggregate_health,
            self_tasking_spawn_count: saved.self_tasking_spawn_count,
            spawn_count: saved.spawn_count,
            frames_to_wait: saved.frames_to_wait,
            replacement_times: saved.replacement_times,
            initial_times_inited: saved.initial_times_inited,
            active: saved.active,
            oneshot_remaining: saved.oneshot_countdown,
            // C++ omits the template iterator and initial-burst countdown.
            template_index: 0,
            initial_burst_remaining: authored_initial_burst,
        }
    }

    pub fn consume_replacement_time(&mut self, due_frame: u32) -> bool {
        let Some(index) = self
            .replacement_times
            .iter()
            .position(|&queued| queued == due_frame)
        else {
            return false;
        };
        self.replacement_times.remove(index);
        true
    }

    /// The update pre-decrements the signed counter and skips only while positive.
    pub fn advance_cadence(&mut self) -> bool {
        self.frames_to_wait -= 1;
        if self.frames_to_wait > 0 {
            return false;
        }
        self.frames_to_wait = 15;
        true
    }
}

/// C++ SpawnBehavior::update first-pass burst queue (SpawnBehavior.cpp:187-208).
/// `birthFrame` is computed and discarded. The list stores `runtimeProduced` (0 or 1)
/// when InitialBurst is set, otherwise the slot index.
pub fn initial_burst_replacement_times(
    _now: u32,
    spawn_number: i32,
    initial_burst: i32,
    runtime_produced: bool,
) -> Vec<i32> {
    let mut times = Vec::with_capacity(spawn_number.max(0) as usize);
    for list_index in 0..spawn_number {
        if initial_burst > 0 {
            times.push(if runtime_produced { 1 } else { 0 });
        } else {
            times.push(list_index);
        }
    }
    times
}

/// Written C++ `if (prevName.compare(*tempName)) continue` is strcmp-as-bool:
/// unlike the adjacent comment, it skips every *different* name. Because
/// `continue` also bypasses the trailing `prevName = *tempName` assignment,
/// the initial empty previous name is never replaced by an ordinary nonempty
/// first template. This helper is the exact scan predicate, not the intended
/// de-duplication logic.
pub fn orphan_template_scan_is_skipped(prev_name: &str, template_name: &str) -> bool {
    prev_name != template_name
}

/// Exact written `reclaimOrphanSpawn` template-loop scan mask. A name is
/// scanned only when the current `prevName` strcmp-matches it; `prevName` is
/// assigned only after a scan. Consequently ordinary nonempty authored spawn
/// templates never scan at all, including consecutive duplicates.
pub fn orphan_template_scan_mask<S: AsRef<str>>(template_names: &[S]) -> Vec<bool> {
    let mut prev_name = String::new();
    let mut scanned = Vec::with_capacity(template_names.len());
    for template_name in template_names {
        let scan = !orphan_template_scan_is_skipped(&prev_name, template_name.as_ref());
        scanned.push(scan);
        if scan {
            prev_name = template_name.as_ref().to_owned();
        }
    }
    scanned
}
