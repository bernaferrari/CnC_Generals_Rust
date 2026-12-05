//! Per-producer continuation for the SpawnBehavior module.

use crate::object_death::ObjectDeathDieMux;
use generals_game_domain::ObjectId;

/// Authored SpawnBehavior fields read by the simulation after template admission.
/// The definition is shared by producers of the same template; each producer
/// owns its scheduler, child roster, and door reservations separately.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnBehaviorDefinition {
    pub spawn_templates: Vec<String>,
    pub spawn_number: i32,
    pub replacement_delay: u32,
    pub initial_burst: i32,
    pub one_shot: bool,
    pub can_reclaim_orphans: bool,
    pub aggregate_health: bool,
    pub exit_by_budding: bool,
    pub spawned_require_spawner: bool,
    pub slaves_have_free_will: bool,
    pub die_mux: ObjectDeathDieMux,
}

impl SpawnBehaviorDefinition {
    pub fn first_template(&self) -> Option<&str> {
        self.spawn_templates.first().map(String::as_str)
    }

    pub fn supports_child_roster(&self) -> bool {
        self.spawn_number > 0 && self.first_template().is_some_and(|name| !name.is_empty())
    }

    /// C++ SpawnBehavior.cpp initializes these fields from the admitted module,
    /// even when the host cannot run its child roster.
    pub fn initial_state(&self) -> SpawnBehaviorState {
        SpawnBehaviorState::new(
            self.first_template().unwrap_or_default().to_owned(),
            self.aggregate_health,
            if self.one_shot { self.spawn_number } else { -1 },
            self.initial_burst as u32,
        )
    }
}

/// C++ `MAX_SPAWN_POINTS` (SpawnPointProductionExitUpdate.h).
pub const MAX_SPAWN_POINTS: usize = 10;

/// A child born into this producer's roster. Generation zero denotes a stale
/// saved ID and cannot match a newly admitted object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnBehaviorChild {
    pub id: ObjectId,
    pub birth: u64,
    pub slot: Option<u8>,
}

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

/// Scheduler state shared by the native and legacy SpawnBehavior modules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnBehaviorSchedule {
    pub first_batch_count: i32,
    pub aggregate_health: bool,
    pub self_tasking_spawn_count: u32,
    /// C++ uses -1 until the first spawn and zero for an empty roster.
    pub spawn_count: i32,
    /// C++ SpawnBehavior::m_framesToWait.
    pub frames_to_wait: i32,
    /// Original signed frame values kept as raw frame bits by the native archive.
    replacement_times: Vec<u32>,
    pub initial_times_inited: bool,
    pub active: bool,
    /// C++ SpawnBehavior::m_oneShotCountdown. Non-one-shot modules start at -1.
    pub oneshot_remaining: i32,
    pub template_index: usize,
    pub initial_burst_remaining: u32,
}

impl Default for SpawnBehaviorSchedule {
    fn default() -> Self {
        Self {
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

impl SpawnBehaviorSchedule {
    pub fn new(
        aggregate_health: bool,
        oneshot_remaining: i32,
        initial_burst_remaining: u32,
    ) -> Self {
        Self {
            aggregate_health,
            oneshot_remaining,
            initial_burst_remaining,
            ..Self::default()
        }
    }

    /// C++ SpawnBehavior::createSpawn replaces the initial sentinel on the first birth.
    pub fn record_spawn(&mut self) {
        self.spawn_count = if self.spawn_count == -1 {
            1
        } else {
            self.spawn_count.wrapping_add(1)
        };
    }

    pub fn restore_replacement_times(&mut self, times: Vec<u32>) {
        self.replacement_times = times;
    }

    /// Legacy ticking consumes the exact list entry it visited.
    pub fn remove_replacement_at(&mut self, index: usize) {
        if index < self.replacement_times.len() {
            self.replacement_times.remove(index);
        }
    }

    pub fn enqueue_replacement(&mut self, due_frame: u32) {
        self.replacement_times.push(due_frame);
    }

    pub fn replacement_times(&self) -> &[u32] {
        &self.replacement_times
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

/// Runtime state of one native producer. The receiving world resolves template
/// names and supplies the admission generations that identify its own children.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SpawnBehaviorState {
    pub template_name: String,
    pub schedule: SpawnBehaviorSchedule,
    children: Vec<SpawnBehaviorChild>,
    spawn_point_occupants: Vec<Option<(ObjectId, u64)>>,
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
            schedule: SpawnBehaviorSchedule::new(
                aggregate_health,
                oneshot_remaining,
                initial_burst_remaining,
            ),
            ..Self::default()
        }
    }

    pub fn remember_child(&mut self, child_id: ObjectId, birth: u64, slot: Option<u8>) -> bool {
        if self
            .children
            .iter()
            .any(|entry| entry.id == child_id && entry.birth == birth)
        {
            return false;
        }
        self.children.push(SpawnBehaviorChild {
            id: child_id,
            birth,
            slot,
        });
        true
    }

    pub fn forget_child(&mut self, id: ObjectId, birth: &u64) -> bool {
        let Some(index) = self
            .children
            .iter()
            .position(|entry| entry.id == id && entry.birth == *birth)
        else {
            return false;
        };
        self.children.remove(index);
        true
    }

    pub fn contains_child(&self, id: ObjectId, birth: &u64) -> bool {
        self.children
            .iter()
            .any(|entry| entry.id == id && entry.birth == *birth)
    }

    pub fn child_births(&self) -> Vec<(ObjectId, u64)> {
        self.children
            .iter()
            .map(|entry| (entry.id, entry.birth))
            .collect()
    }

    pub fn restore_children(&mut self, children: Vec<(ObjectId, Option<u64>, Option<u8>)>) {
        self.children = children
            .into_iter()
            .map(|(id, birth, slot)| SpawnBehaviorChild {
                id,
                birth: birth.unwrap_or_default(),
                slot,
            })
            .collect();
    }

    pub fn children(&self) -> &[SpawnBehaviorChild] {
        &self.children
    }

    pub fn spawn_point_occupants(&self) -> &[Option<(ObjectId, u64)>] {
        &self.spawn_point_occupants
    }

    pub fn occupy_spawn_point(&mut self, slot: usize, child: ObjectId, birth: u64) {
        self.spawn_point_occupants.resize(MAX_SPAWN_POINTS, None);
        self.spawn_point_occupants[slot] = Some((child, birth));
        if let Some(entry) = self
            .children
            .iter_mut()
            .find(|entry| entry.id == child && entry.birth == birth)
        {
            entry.slot = Some(slot as u8);
        }
    }

    pub fn clear_stale_spawn_points(&mut self, stale: [bool; MAX_SPAWN_POINTS]) {
        for (occupant, is_stale) in self.spawn_point_occupants.iter_mut().zip(stale) {
            if is_stale {
                *occupant = None;
            }
        }
    }

    pub fn restore_spawn_point_occupants(&mut self, occupants: Vec<Option<(ObjectId, u64)>>) {
        self.spawn_point_occupants = occupants;
    }

    /// A fresh admission cannot inherit another lifetime's child identities.
    pub fn clear_admission_identities(&mut self) {
        self.children.clear();
        self.spawn_point_occupants.clear();
    }

    pub fn capture_continuation(&self) -> SpawnBehaviorContinuation {
        SpawnBehaviorContinuation {
            initial_times_inited: self.schedule.initial_times_inited,
            spawn_template_name: self.template_name.clone(),
            oneshot_countdown: self.schedule.oneshot_remaining,
            frames_to_wait: self.schedule.frames_to_wait,
            first_batch_count: self.schedule.first_batch_count,
            replacement_times: self.schedule.replacement_times.clone(),
            active: self.schedule.active,
            aggregate_health: self.schedule.aggregate_health,
            spawn_count: self.schedule.spawn_count,
            self_tasking_spawn_count: self.schedule.self_tasking_spawn_count,
        }
    }

    pub fn from_continuation(
        saved: SpawnBehaviorContinuation,
        authored_initial_burst: u32,
    ) -> Self {
        Self {
            template_name: saved.spawn_template_name,
            schedule: SpawnBehaviorSchedule {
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
            },
            children: Vec::new(),
            spawn_point_occupants: Vec::new(),
        }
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
