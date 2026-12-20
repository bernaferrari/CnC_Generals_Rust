//! Per-producer continuation for the SpawnBehavior module.

use super::spawn_point_production_exit::SpawnPointExitState;
use crate::damage::flag_parsing::{
    parse_death_type_flags_tokens, parse_veterancy_level_flags_tokens,
};
use crate::damage::{DamageType, DamageTypeFlags};
use crate::object::die_module_data::{DieMuxData, parse_object_status_mask_tokens};
use crate::object_death::ObjectDeathDieMux;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::ObjectId;
use generals_game_domain::primitives::{Bool, Int, UnsignedInt};
use glam::Vec3;
use std::any::Any;
use std::str::FromStr;

/// Module data for SpawnBehavior.
#[derive(Debug, Clone)]
pub struct SpawnBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    pub spawn_number_data: Int,
    pub spawn_start_number_data: Int,
    pub spawn_replace_delay_data: Int,
    pub initial_burst: Int,
    pub is_one_shot_data: Bool,
    pub can_reclaim_orphans: Bool,
    pub aggregate_health: Bool,
    pub exit_by_budding: Bool,
    pub spawned_require_spawner: Bool,
    pub slaves_have_free_will: Bool,
    pub damage_types_to_propagate_to_slaves: DamageTypeFlags,
    pub spawn_template_name_data: Vec<AsciiString>,
    pub die_mux_data: DieMuxData,
}

impl SpawnBehaviorModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
            spawn_number_data: 0,
            spawn_start_number_data: 0,
            spawn_replace_delay_data: 0,
            initial_burst: 0,
            is_one_shot_data: false,
            can_reclaim_orphans: false,
            aggregate_health: false,
            exit_by_budding: false,
            spawned_require_spawner: false,
            slaves_have_free_will: false,
            damage_types_to_propagate_to_slaves: DamageTypeFlags::empty(),
            spawn_template_name_data: Vec::new(),
            die_mux_data: DieMuxData::default(),
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SPAWN_BEHAVIOR_FIELDS)
    }
}

impl ModuleData for SpawnBehaviorModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

pub fn parse_duration_frames(tokens: &[&str]) -> Result<UnsignedInt, INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    INI::parse_duration_unsigned_int(token)
}

fn parse_spawn_number(
    _ini: &mut INI,
    data: &mut SpawnBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.spawn_number_data = INI::parse_int(token)?;
    Ok(())
}

fn parse_spawn_replace_delay(
    _ini: &mut INI,
    data: &mut SpawnBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.spawn_replace_delay_data = parse_duration_frames(tokens)? as Int;
    Ok(())
}

fn parse_one_shot(
    _ini: &mut INI,
    data: &mut SpawnBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.is_one_shot_data = INI::parse_bool(token)?;
    Ok(())
}

fn parse_can_reclaim_orphans(
    _ini: &mut INI,
    data: &mut SpawnBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.can_reclaim_orphans = INI::parse_bool(token)?;
    Ok(())
}

fn parse_aggregate_health(
    _ini: &mut INI,
    data: &mut SpawnBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.aggregate_health = INI::parse_bool(token)?;
    Ok(())
}

fn parse_exit_by_budding(
    _ini: &mut INI,
    data: &mut SpawnBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.exit_by_budding = INI::parse_bool(token)?;
    Ok(())
}

fn parse_spawn_template_name(
    _ini: &mut INI,
    data: &mut SpawnBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    for token in tokens.iter().copied().filter(|t| *t != "=") {
        for name in token.split(',').map(str::trim).filter(|t| !t.is_empty()) {
            data.spawn_template_name_data.push(AsciiString::from(name));
        }
    }
    Ok(())
}

fn parse_spawned_require_spawner(
    _ini: &mut INI,
    data: &mut SpawnBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.spawned_require_spawner = INI::parse_bool(token)?;
    Ok(())
}

fn parse_damage_types_to_slaves(
    _ini: &mut INI,
    data: &mut SpawnBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }

    let mut flags = DamageTypeFlags::empty();
    for token in tokens {
        for entry in token.split(',').map(str::trim).filter(|t| !t.is_empty()) {
            if entry.eq_ignore_ascii_case("ALL") {
                flags = DamageTypeFlags::all_flags();
                continue;
            }
            if entry.eq_ignore_ascii_case("NONE") {
                flags = DamageTypeFlags::empty();
                continue;
            }

            let (remove, name) = if let Some(stripped) = entry.strip_prefix('-') {
                (true, stripped.trim())
            } else if let Some(stripped) = entry.strip_prefix('+') {
                (false, stripped.trim())
            } else {
                (false, entry)
            };

            if let Ok(damage_type) = DamageType::from_str(name) {
                let flag = DamageTypeFlags::from_bits_truncate(1 << damage_type as u64);
                if remove {
                    flags.remove(flag);
                } else {
                    flags.insert(flag);
                }
            }
        }
    }

    data.damage_types_to_propagate_to_slaves = flags;
    Ok(())
}

fn parse_initial_burst(
    _ini: &mut INI,
    data: &mut SpawnBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.initial_burst = INI::parse_int(token)?;
    Ok(())
}

fn parse_slaves_have_free_will(
    _ini: &mut INI,
    data: &mut SpawnBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.slaves_have_free_will = INI::parse_bool(token)?;
    Ok(())
}

fn parse_death_types(
    _ini: &mut INI,
    data: &mut SpawnBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.die_mux_data.death_types = parse_death_type_flags_tokens(tokens)?;
    Ok(())
}

fn parse_veterancy_levels(
    _ini: &mut INI,
    data: &mut SpawnBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.die_mux_data.veterancy_levels = parse_veterancy_level_flags_tokens(tokens)?;
    Ok(())
}

fn parse_exempt_status(
    _ini: &mut INI,
    data: &mut SpawnBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.die_mux_data.exempt_status = parse_object_status_mask_tokens(tokens)?;
    Ok(())
}

fn parse_required_status(
    _ini: &mut INI,
    data: &mut SpawnBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.die_mux_data.required_status = parse_object_status_mask_tokens(tokens)?;
    Ok(())
}

const SPAWN_BEHAVIOR_FIELDS: &[FieldParse<SpawnBehaviorModuleData>] = &[
    FieldParse {
        token: "SpawnNumber",
        parse: parse_spawn_number,
    },
    FieldParse {
        token: "SpawnReplaceDelay",
        parse: parse_spawn_replace_delay,
    },
    FieldParse {
        token: "OneShot",
        parse: parse_one_shot,
    },
    FieldParse {
        token: "CanReclaimOrphans",
        parse: parse_can_reclaim_orphans,
    },
    FieldParse {
        token: "AggregateHealth",
        parse: parse_aggregate_health,
    },
    FieldParse {
        token: "ExitByBudding",
        parse: parse_exit_by_budding,
    },
    FieldParse {
        token: "SpawnTemplateName",
        parse: parse_spawn_template_name,
    },
    FieldParse {
        token: "SpawnedRequireSpawner",
        parse: parse_spawned_require_spawner,
    },
    FieldParse {
        token: "PropagateDamageTypesToSlavesWhenExisting",
        parse: parse_damage_types_to_slaves,
    },
    FieldParse {
        token: "InitialBurst",
        parse: parse_initial_burst,
    },
    FieldParse {
        token: "SlavesHaveFreeWill",
        parse: parse_slaves_have_free_will,
    },
    FieldParse {
        token: "DeathTypes",
        parse: parse_death_types,
    },
    FieldParse {
        token: "VeterancyLevels",
        parse: parse_veterancy_levels,
    },
    FieldParse {
        token: "ExemptStatus",
        parse: parse_exempt_status,
    },
    FieldParse {
        token: "RequiredStatus",
        parse: parse_required_status,
    },
];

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
#[derive(Debug, Default, Clone, PartialEq)]
pub struct SpawnBehaviorState {
    pub template_name: String,
    pub schedule: SpawnBehaviorSchedule,
    children: Vec<SpawnBehaviorChild>,
    pub spawn_point_exit: SpawnPointExitState<(Vec3, f32), (ObjectId, u64)>,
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

    pub fn occupy_spawn_point(&mut self, slot: usize, child: ObjectId, birth: u64) {
        self.spawn_point_exit
            .set_occupant(slot, Some((child, birth)));
        if let Some(entry) = self
            .children
            .iter_mut()
            .find(|entry| entry.id == child && entry.birth == birth)
        {
            entry.slot = Some(slot as u8);
        }
    }

    /// A fresh admission cannot inherit another lifetime's child identities or poses.
    pub fn clear_admission_identities(&mut self) {
        self.children.clear();
        self.spawn_point_exit = SpawnPointExitState::default();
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
            spawn_point_exit: SpawnPointExitState::default(),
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
