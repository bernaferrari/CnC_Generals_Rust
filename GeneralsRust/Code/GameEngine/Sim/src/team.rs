//! Team prototype state and production-condition evaluation.
//!
//! Simulation-owned core of C++ `TeamPrototype` / `TeamTemplateInfo` runtime
//! state (GeneralsMD `Common/RTS/Team.cpp`). Hosts supply the script/player
//! services explicitly; this module never selects an ambient game instance.

use crate::player_init::Difficulty;
use crate::scripting::program::Script;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::game_common::LOGICFRAMES_PER_SECOND;
use generals_game_domain::primitives::{Bool, Coord3D, Int, Real, UnsignedInt};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Team identifier type (matching C++ TeamID).
pub type TeamID = UnsignedInt;
pub const TEAM_ID_INVALID: TeamID = 0;

/// Team prototype identifier (matching C++ TeamPrototypeID).
pub type TeamPrototypeID = UnsignedInt;
pub const TEAM_PROTOTYPE_ID_INVALID: TeamPrototypeID = 0;

/// Attitude type for AI teams (matching C++ AttitudeType).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttitudeType {
    Sleep = -2,
    Passive = -1,
    Normal = 0,
    Alert = 1,
    Aggressive = 2,
    Invalid = 3,
}

impl AttitudeType {
    pub fn from_ini(value: Int) -> Self {
        match value {
            -2 => Self::Sleep,
            -1 => Self::Passive,
            1 => Self::Alert,
            2 => Self::Aggressive,
            3 => Self::Invalid,
            _ => Self::Normal,
        }
    }
}

/// Team behavior types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeamBehavior {
    Normal = 0,
    IgnoreDistractions = 1,
    DealAggressively = 2,
}

/// Maximum number of unit types in a team template.
pub const MAX_UNIT_TYPES: usize = 7;

/// Maximum generic scripts.
pub const MAX_GENERIC_SCRIPTS: usize = 16;

/// Unit creation info (matching C++ TCreateUnitsInfo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateUnitsInfo {
    pub min_units: Int,
    pub max_units: Int,
    /// Authored unit template name owned by this team prototype.
    pub unit_thing_name: String,
}

impl CreateUnitsInfo {
    pub const fn new() -> Self {
        Self {
            min_units: 0,
            max_units: 0,
            unit_thing_name: String::new(),
        }
    }
}

impl Default for CreateUnitsInfo {
    fn default() -> Self {
        Self::new()
    }
}

/// Team relation map type (matching C++ TeamRelationMapType).
pub type TeamRelationMapType = HashMap<TeamID, game_engine::common::game_common::Relationship>;

/// Team relation map (matching C++ TeamRelationMap).
#[derive(Debug, Clone)]
pub struct TeamRelationMap {
    pub map: TeamRelationMapType,
}

impl TeamRelationMap {
    pub fn new() -> Self {
        Self {
            map: HashMap::new(),
        }
    }
}

/// Explicit script/player services needed by C++ production-condition evaluation.
///
/// Implementations are thin host adapters. Passing the owning host explicitly keeps
/// script lookup, condition evaluation, frame selection, and player difficulty on the
/// same game instance instead of resolving `TheScriptEngine` / `ThePlayerList` ambiently.
pub trait TeamProductionConditionHost {
    fn find_script_clone_by_name(&mut self, name: &str) -> Option<Script>;
    fn evaluate_conditions(
        &mut self,
        script: &mut Script,
        player_name: Option<&str>,
        current_frame: u32,
    ) -> bool;
    fn controlling_player_difficulty(&mut self, player_name: Option<&str>) -> Difficulty;
}

/// Explicit read-only player-roster services needed by team-prototype Xfer.
///
/// The simulation owns the C++ fallback rules (empty or unknown owners use the
/// neutral player; missing roster data serializes as `-1`). Implementations
/// only answer lookups against the owning world's already-bound player list.
pub trait TeamOwnerXferHost {
    fn player_index_for_name(&mut self, player_name: &str) -> Option<Int>;
    fn neutral_player_index(&mut self) -> Option<Int>;
    fn player_name_for_index(&mut self, player_index: Int) -> Option<String>;
}

/// Team prototype (matching C++ TeamPrototype functionality)
/// Runtime state for C++ `TeamPrototype::evaluateProductionCondition`.
#[derive(Debug, Default)]
struct ProductionConditionRuntime {
    always_false: bool,
    script: Option<Script>,
}

/// A generic script runtime can be entered only once at a time. In-flight
/// state lives in the same slot as the runtime so a nested evaluation cannot
/// clone or replace mutable condition/action state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenericScriptRuntimeBusy {
    InFlight,
}

#[derive(Debug)]
pub(crate) enum GenericScriptRuntimeSlot {
    Empty,
    Ready(Script),
    InFlight,
}

/// Exclusive mutable borrow of one generic script cache entry. Drop restores
/// the runtime even when a synchronous action unwinds.
pub struct GenericScriptRuntimeLease {
    runtime: Arc<Mutex<Vec<GenericScriptRuntimeSlot>>>,
    index: usize,
    script: Option<Script>,
}

impl std::ops::Deref for GenericScriptRuntimeLease {
    type Target = Script;

    fn deref(&self) -> &Self::Target {
        self.script.as_ref().expect("generic script lease is empty")
    }
}

impl std::ops::DerefMut for GenericScriptRuntimeLease {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.script.as_mut().expect("generic script lease is empty")
    }
}

impl Drop for GenericScriptRuntimeLease {
    fn drop(&mut self) {
        let Some(script) = self.script.take() else {
            return;
        };
        let mut runtime = self
            .runtime
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(slot @ GenericScriptRuntimeSlot::InFlight) = runtime.get_mut(self.index) {
            *slot = GenericScriptRuntimeSlot::Ready(script);
        }
    }
}

#[derive(Debug, Clone)]
pub struct TeamPrototype {
    // Identity
    id: TeamPrototypeID,
    name: AsciiString,
    owner_name: AsciiString,
    is_singleton: Bool,

    // Base settings
    is_ai_recruitable: Bool,
    is_base_defense: Bool,
    is_perimeter_defense: Bool,
    automatically_reinforce: Bool,
    initial_team_attitude: AttitudeType,
    transports_return: Bool,
    avoid_threats: Bool,
    attack_common_target: Bool,
    max_instances: Int,
    script_on_create: AsciiString,
    script_on_idle: AsciiString,
    initial_idle_frames: Int,
    script_on_enemy_sighted: AsciiString,
    script_on_all_clear: AsciiString,
    script_on_destroyed: AsciiString,
    destroyed_threshold: Real,
    script_on_unit_destroyed: AsciiString,
    production_priority: Int,
    production_priority_success_increase: Int,
    production_priority_failure_decrease: Int,
    production_condition: AsciiString,
    /// C++ m_productionConditionAlwaysFalse + m_productionConditionScript (shared runtime).
    production_condition_runtime: Arc<Mutex<ProductionConditionRuntime>>,
    execute_actions_on_create: Bool,
    team_generic_scripts: [AsciiString; MAX_GENERIC_SCRIPTS],
    generic_script_runtime: Arc<Mutex<Vec<GenericScriptRuntimeSlot>>>,

    // Attack priority
    attack_priority_name: AsciiString,

    // Unit creation info (matches TeamTemplateInfo::m_unitsInfo)
    units_info: [CreateUnitsInfo; MAX_UNIT_TYPES],
    num_units_info: usize,

    // Reinforcement-specific settings (matches TeamTemplateInfo reinforcement fields)
    transport_unit_type: AsciiString,
    start_reinforce_waypoint: AsciiString,
    team_starts_full: Bool,
    transports_exit: Bool,

    // C++ TeamTemplateInfo::m_homeLocation / m_hasHomeLocation
    home_location: Coord3D,
    has_home_location: Bool,
}

impl TeamPrototype {
    /// Create new team prototype
    pub fn new(name: AsciiString) -> Self {
        Self {
            id: TEAM_PROTOTYPE_ID_INVALID,
            name,
            owner_name: String::new().into(),
            is_singleton: false,
            is_ai_recruitable: false,
            is_base_defense: false,
            is_perimeter_defense: false,
            automatically_reinforce: false,
            initial_team_attitude: AttitudeType::Normal,
            transports_return: false,
            avoid_threats: false,
            attack_common_target: false,
            max_instances: 1,
            script_on_create: String::new().into(),
            script_on_idle: String::new().into(),
            initial_idle_frames: 0,
            script_on_enemy_sighted: String::new().into(),
            script_on_all_clear: String::new().into(),
            script_on_destroyed: String::new().into(),
            destroyed_threshold: 0.0,
            script_on_unit_destroyed: String::new().into(),
            production_priority: 0,
            production_priority_success_increase: 0,
            production_priority_failure_decrease: 0,
            production_condition: String::new().into(),
            production_condition_runtime: Arc::new(Mutex::new(
                ProductionConditionRuntime::default(),
            )),
            execute_actions_on_create: false,
            team_generic_scripts: std::array::from_fn(|_| String::new().into()),
            generic_script_runtime: Arc::new(Mutex::new(
                (0..MAX_GENERIC_SCRIPTS)
                    .map(|_| GenericScriptRuntimeSlot::Empty)
                    .collect(),
            )),
            attack_priority_name: String::new().into(),
            units_info: std::array::from_fn(|_| CreateUnitsInfo::new()),
            num_units_info: 0,
            transport_unit_type: String::new().into(),
            start_reinforce_waypoint: String::new().into(),
            team_starts_full: false,
            transports_exit: false,
            home_location: Coord3D::new(0.0, 0.0, 0.0),
            has_home_location: false,
        }
    }

    /// Clone one immutable prototype definition for a detached candidate factory.
    ///
    /// Runtime script caches deliberately receive fresh owners. C++ factory copies
    /// duplicate authored template state, not an in-flight production/generic script
    /// execution; preserving the latched always-false bit alone matches the existing
    /// save-admission boundary.
    pub fn try_detached_clone(&self) -> Result<Self, &'static str> {
        let always_false = self
            .production_condition_runtime
            .lock()
            .map_err(|_| "team production-condition cache poisoned")?
            .always_false;
        let mut detached = self.clone();
        detached.production_condition_runtime = Arc::new(Mutex::new(ProductionConditionRuntime {
            always_false,
            script: None,
        }));
        detached.generic_script_runtime = Arc::new(Mutex::new(
            (0..MAX_GENERIC_SCRIPTS)
                .map(|_| GenericScriptRuntimeSlot::Empty)
                .collect(),
        ));
        Ok(detached)
    }

    /// C++ TeamTemplateInfo::m_hasHomeLocation
    pub fn has_home_location(&self) -> bool {
        self.has_home_location
    }

    /// C++ TeamTemplateInfo::m_homeLocation
    pub fn home_location(&self) -> Coord3D {
        self.home_location
    }

    pub fn set_home_location(&mut self, loc: Coord3D) {
        self.home_location = loc;
        self.has_home_location = true;
    }

    pub fn clear_home_location(&mut self) {
        self.has_home_location = false;
        self.home_location = Coord3D::new(0.0, 0.0, 0.0);
    }

    /// Get prototype ID
    pub fn get_id(&self) -> TeamPrototypeID {
        self.id
    }

    /// Set prototype ID
    pub fn set_id(&mut self, id: TeamPrototypeID) {
        self.id = id;
    }

    /// Get prototype name
    pub fn get_name(&self) -> &AsciiString {
        &self.name
    }

    /// Get controlling owner/player name from team definition.
    pub fn get_owner_name(&self) -> &AsciiString {
        &self.owner_name
    }

    /// Set controlling owner/player name from team definition.
    pub fn set_owner_name(&mut self, owner_name: AsciiString) {
        self.owner_name = owner_name;
    }

    /// Resolve the owner index written by C++ `TeamPrototype::xfer`.
    ///
    /// `TeamFactory::initTeam` binds an empty or unknown owner to the neutral
    /// player, so save-side resolution preserves that fallback here rather than
    /// in the host adapter. A missing roster still serializes as `-1`, which is
    /// the existing Rust representation of C++'s null `m_owningPlayer`.
    pub fn xfer_owning_player_index_with_host(&self, host: &mut dyn TeamOwnerXferHost) -> Int {
        let owner_name = self.owner_name.as_str();
        if owner_name.is_empty() {
            return host.neutral_player_index().unwrap_or(-1);
        }
        host.player_index_for_name(owner_name)
            .or_else(|| host.neutral_player_index())
            .unwrap_or(-1)
    }

    /// Resolve the owner name read by C++ `TeamPrototype::xfer` through the
    /// receiving roster. Negative or unknown indices have no C++ Player pointer;
    /// Rust represents that absence with the prototype's empty owner name.
    pub fn bind_owner_from_xfer_player_index_with_host(
        &mut self,
        player_index: Int,
        host: &mut dyn TeamOwnerXferHost,
    ) {
        if player_index < 0 {
            self.set_owner_name(String::new().into());
            return;
        }
        self.set_owner_name(
            host.player_name_for_index(player_index)
                .unwrap_or_default()
                .into(),
        );
    }

    /// Check if prototype is singleton
    pub fn is_singleton(&self) -> Bool {
        self.is_singleton
    }

    /// Set singleton flag
    pub fn set_singleton(&mut self, singleton: Bool) {
        self.is_singleton = singleton;
    }

    /// Check if AI recruitable
    pub fn is_ai_recruitable(&self) -> Bool {
        self.is_ai_recruitable
    }

    /// Set AI recruitable
    pub fn set_ai_recruitable(&mut self, recruitable: Bool) {
        self.is_ai_recruitable = recruitable;
    }

    /// Check if base defense
    pub fn is_base_defense(&self) -> Bool {
        self.is_base_defense
    }

    /// Set base defense
    pub fn set_base_defense(&mut self, base_defense: Bool) {
        self.is_base_defense = base_defense;
    }

    pub fn is_perimeter_defense(&self) -> Bool {
        self.is_perimeter_defense
    }

    pub fn set_perimeter_defense(&mut self, perimeter_defense: Bool) {
        self.is_perimeter_defense = perimeter_defense;
    }

    pub fn automatically_reinforce(&self) -> Bool {
        self.automatically_reinforce
    }

    pub fn set_automatically_reinforce(&mut self, automatically_reinforce: Bool) {
        self.automatically_reinforce = automatically_reinforce;
    }

    pub fn get_initial_team_attitude(&self) -> AttitudeType {
        self.initial_team_attitude
    }

    pub fn set_initial_team_attitude(&mut self, attitude: AttitudeType) {
        self.initial_team_attitude = attitude;
    }

    pub fn transports_return(&self) -> Bool {
        self.transports_return
    }

    pub fn set_transports_return(&mut self, transports_return: Bool) {
        self.transports_return = transports_return;
    }

    pub fn avoid_threats(&self) -> Bool {
        self.avoid_threats
    }

    pub fn set_avoid_threats(&mut self, avoid_threats: Bool) {
        self.avoid_threats = avoid_threats;
    }

    pub fn attack_common_target(&self) -> Bool {
        self.attack_common_target
    }

    pub fn set_attack_common_target(&mut self, attack_common_target: Bool) {
        self.attack_common_target = attack_common_target;
    }

    /// Get max instances
    pub fn get_max_instances(&self) -> Int {
        self.max_instances
    }

    /// Set max instances
    pub fn set_max_instances(&mut self, max_instances: Int) {
        self.max_instances = max_instances;
    }

    pub fn get_script_on_create(&self) -> &AsciiString {
        &self.script_on_create
    }

    pub fn set_script_on_create(&mut self, script_name: AsciiString) {
        self.script_on_create = script_name;
    }

    pub fn get_script_on_idle(&self) -> &AsciiString {
        &self.script_on_idle
    }

    pub fn set_script_on_idle(&mut self, script_name: AsciiString) {
        self.script_on_idle = script_name;
    }

    pub fn get_initial_idle_frames(&self) -> Int {
        self.initial_idle_frames
    }

    pub fn set_initial_idle_frames(&mut self, frames: Int) {
        self.initial_idle_frames = frames;
    }

    pub fn get_script_on_enemy_sighted(&self) -> &AsciiString {
        &self.script_on_enemy_sighted
    }

    pub fn set_script_on_enemy_sighted(&mut self, script_name: AsciiString) {
        self.script_on_enemy_sighted = script_name;
    }

    pub fn get_script_on_all_clear(&self) -> &AsciiString {
        &self.script_on_all_clear
    }

    pub fn set_script_on_all_clear(&mut self, script_name: AsciiString) {
        self.script_on_all_clear = script_name;
    }

    pub fn get_script_on_destroyed(&self) -> &AsciiString {
        &self.script_on_destroyed
    }

    pub fn set_script_on_destroyed(&mut self, script_name: AsciiString) {
        self.script_on_destroyed = script_name;
    }

    pub fn get_destroyed_threshold(&self) -> Real {
        self.destroyed_threshold
    }

    pub fn set_destroyed_threshold(&mut self, destroyed_threshold: Real) {
        self.destroyed_threshold = destroyed_threshold;
    }

    pub fn get_script_on_unit_destroyed(&self) -> &AsciiString {
        &self.script_on_unit_destroyed
    }

    pub fn set_script_on_unit_destroyed(&mut self, script_name: AsciiString) {
        self.script_on_unit_destroyed = script_name;
    }

    /// Get production priority
    pub fn get_production_priority(&self) -> Int {
        self.production_priority
    }

    /// Set production priority
    pub fn set_production_priority(&mut self, priority: Int) {
        self.production_priority = priority;
    }

    pub fn get_production_priority_success_increase(&self) -> Int {
        self.production_priority_success_increase
    }

    pub fn set_production_priority_success_increase(&mut self, increase: Int) {
        self.production_priority_success_increase = increase;
    }

    pub fn get_production_priority_failure_decrease(&self) -> Int {
        self.production_priority_failure_decrease
    }

    pub fn set_production_priority_failure_decrease(&mut self, decrease: Int) {
        self.production_priority_failure_decrease = decrease;
    }

    pub fn get_production_condition(&self) -> &AsciiString {
        &self.production_condition
    }

    pub fn set_production_condition(&mut self, production_condition: AsciiString) {
        self.production_condition = production_condition;
        // Changing the named condition invalidates any cached always-false / script copy.
        if let Ok(mut rt) = self.production_condition_runtime.lock() {
            rt.always_false = false;
            rt.script = None;
        }
    }

    /// C++ `TeamPrototype::evaluateProductionCondition` (Team.cpp:1104).
    ///
    /// Loads/caches the productionCondition script, gates on player difficulty flags,
    /// honors delay-eval frame, and evaluates conditions for the controlling player.
    /// The caller supplies both the observed logic frame and the owning host adapter.
    pub fn evaluate_production_condition_at_frame_with_host(
        &self,
        current_frame: u32,
        host: &mut dyn TeamProductionConditionHost,
    ) -> Bool {
        let Ok(mut rt) = self.production_condition_runtime.lock() else {
            return false;
        };
        if rt.always_false {
            return false;
        }

        // Already have a local script copy — periodic / immediate eval.
        if rt.script.is_some() {
            if let Some(script) = rt.script.as_mut() {
                if current_frame < script.frame_to_evaluate_at {
                    return false;
                }
                let delay_seconds = script.delay_evaluation_seconds;
                if delay_seconds > 0 {
                    script.frame_to_evaluate_at = current_frame.saturating_add(
                        (delay_seconds as u32).saturating_mul(LOGICFRAMES_PER_SECOND as u32),
                    );
                }
            }
            let player_name = self.controlling_player_name();
            if let Some(script) = rt.script.as_mut() {
                return host.evaluate_conditions(script, player_name.as_deref(), current_frame);
            }
            return false;
        }

        // No script yet — resolve from name.
        let cond_name = self.production_condition.to_string();
        if cond_name.is_empty() {
            rt.always_false = true;
            return false;
        }

        let Some(script) = host.find_script_clone_by_name(&cond_name) else {
            rt.always_false = true;
            return false;
        };

        // Difficulty gate (C++ isEasy/isNormal/isHard on script).
        let player_name = self.controlling_player_name();
        let difficulty = host.controlling_player_difficulty(player_name.as_deref());
        let ok_for_diff = match difficulty {
            Difficulty::Easy => script.easy,
            Difficulty::Normal => script.normal,
            Difficulty::Hard | Difficulty::Brutal => script.hard,
        };
        if !ok_for_diff {
            rt.always_false = true;
            return false;
        }

        let mut script = script;
        let result = host.evaluate_conditions(&mut script, player_name.as_deref(), current_frame);
        rt.script = Some(script);
        result
    }

    fn controlling_player_name(&self) -> Option<String> {
        let owner = self.owner_name.to_string();
        if owner.is_empty() {
            return None;
        }
        Some(owner)
    }

    pub fn get_execute_actions_on_create(&self) -> Bool {
        self.execute_actions_on_create
    }

    pub fn set_execute_actions_on_create(&mut self, execute_actions_on_create: Bool) {
        self.execute_actions_on_create = execute_actions_on_create;
    }

    pub fn get_generic_script(&self, index: usize) -> Option<&AsciiString> {
        self.team_generic_scripts.get(index)
    }

    pub fn set_generic_script(&mut self, index: usize, script_name: AsciiString) {
        if let Some(slot) = self.team_generic_scripts.get_mut(index) {
            *slot = script_name;
        }
    }

    pub fn take_generic_script_runtime_with_loader(
        &self,
        index: usize,
        load: impl FnOnce() -> Option<Script>,
    ) -> Result<Option<GenericScriptRuntimeLease>, GenericScriptRuntimeBusy> {
        let mut runtime = self
            .generic_script_runtime
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(slot) = runtime.get_mut(index) else {
            return Ok(None);
        };
        let script = match slot {
            GenericScriptRuntimeSlot::Empty => {
                let Some(script) = load() else {
                    return Ok(None);
                };
                *slot = GenericScriptRuntimeSlot::InFlight;
                script
            }
            GenericScriptRuntimeSlot::Ready(_) => {
                match std::mem::replace(slot, GenericScriptRuntimeSlot::InFlight) {
                    GenericScriptRuntimeSlot::Ready(script) => script,
                    _ => unreachable!("generic runtime slot changed while locked"),
                }
            }
            GenericScriptRuntimeSlot::InFlight => {
                return Err(GenericScriptRuntimeBusy::InFlight);
            }
        };
        Ok(Some(GenericScriptRuntimeLease {
            runtime: Arc::clone(&self.generic_script_runtime),
            index,
            script: Some(script),
        }))
    }

    pub fn set_units_info(&mut self, index: usize, info: CreateUnitsInfo) {
        if index >= MAX_UNIT_TYPES {
            return;
        }
        self.units_info[index] = info;
        if self.num_units_info <= index {
            self.num_units_info = index + 1;
        }
    }

    pub fn units_info(&self) -> &[CreateUnitsInfo] {
        &self.units_info[..self.num_units_info]
    }

    pub fn get_transport_unit_type(&self) -> &AsciiString {
        &self.transport_unit_type
    }

    pub fn set_transport_unit_type(&mut self, unit_type: AsciiString) {
        self.transport_unit_type = unit_type;
    }

    pub fn get_start_reinforce_waypoint(&self) -> &AsciiString {
        &self.start_reinforce_waypoint
    }

    pub fn set_start_reinforce_waypoint(&mut self, waypoint_name: AsciiString) {
        self.start_reinforce_waypoint = waypoint_name;
    }

    pub fn get_team_starts_full(&self) -> Bool {
        self.team_starts_full
    }

    pub fn set_team_starts_full(&mut self, starts_full: Bool) {
        self.team_starts_full = starts_full;
    }

    pub fn get_transports_exit(&self) -> Bool {
        self.transports_exit
    }

    pub fn set_transports_exit(&mut self, transports_exit: Bool) {
        self.transports_exit = transports_exit;
    }

    /// Set attack priority name
    pub fn set_attack_priority_name(&mut self, name: AsciiString) {
        self.attack_priority_name = name;
    }

    /// Get attack priority name
    pub fn get_attack_priority_name(&self) -> &AsciiString {
        &self.attack_priority_name
    }

    /// C++ `TeamPrototype::m_productionConditionAlwaysFalse`.
    pub fn production_condition_always_false(&self) -> Bool {
        self.production_condition_runtime
            .lock()
            .map(|rt| rt.always_false)
            .unwrap_or(false)
    }

    /// C++ `TeamPrototype::xfer` writes/restores `m_productionConditionAlwaysFalse`.
    pub fn set_production_condition_always_false(&self, always_false: Bool) {
        if let Ok(mut rt) = self.production_condition_runtime.lock() {
            rt.always_false = always_false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FixtureOwnerXferHost {
        by_name: HashMap<String, Int>,
        neutral: Option<Int>,
        by_index: HashMap<Int, String>,
    }

    impl TeamOwnerXferHost for FixtureOwnerXferHost {
        fn player_index_for_name(&mut self, player_name: &str) -> Option<Int> {
            self.by_name.get(player_name).copied()
        }

        fn neutral_player_index(&mut self) -> Option<Int> {
            self.neutral
        }

        fn player_name_for_index(&mut self, player_index: Int) -> Option<String> {
            self.by_index.get(&player_index).cloned()
        }
    }

    #[test]
    fn xfer_owner_index_resolution_keeps_neutral_fallback_in_sim() {
        let mut host = FixtureOwnerXferHost {
            by_name: HashMap::from([("OwningPlayer".to_string(), 3)]),
            neutral: Some(0),
            by_index: HashMap::new(),
        };
        let mut prototype = TeamPrototype::new("Owned".into());
        prototype.set_owner_name("OwningPlayer".into());
        assert_eq!(prototype.xfer_owning_player_index_with_host(&mut host), 3);

        prototype.set_owner_name("UnknownPlayer".into());
        assert_eq!(prototype.xfer_owning_player_index_with_host(&mut host), 0);

        prototype.set_owner_name(String::new().into());
        assert_eq!(prototype.xfer_owning_player_index_with_host(&mut host), 0);

        host.neutral = None;
        prototype.set_owner_name("UnknownPlayer".into());
        assert_eq!(prototype.xfer_owning_player_index_with_host(&mut host), -1);
    }

    #[test]
    fn xfer_owner_index_bind_uses_only_the_supplied_receiving_roster() {
        let mut host = FixtureOwnerXferHost {
            by_name: HashMap::new(),
            neutral: None,
            by_index: HashMap::from([(2, "ReceivingOwner".to_string())]),
        };
        let mut prototype = TeamPrototype::new("Owned".into());
        prototype.set_owner_name("PreviousOwner".into());

        prototype.bind_owner_from_xfer_player_index_with_host(2, &mut host);
        assert_eq!(prototype.get_owner_name().as_str(), "ReceivingOwner");

        prototype.bind_owner_from_xfer_player_index_with_host(-1, &mut host);
        assert_eq!(prototype.get_owner_name().as_str(), "");

        prototype.set_owner_name("PreviousOwner".into());
        prototype.bind_owner_from_xfer_player_index_with_host(99, &mut host);
        assert_eq!(prototype.get_owner_name().as_str(), "");
    }

    #[test]
    fn detached_clone_uses_independent_runtime_caches() {
        let mut definition = TeamPrototype::new("OwnedDefinition".into());
        definition.set_id(37);
        definition.set_owner_name("actual_owner".into());
        definition.set_production_condition_always_false(true);

        let detached = definition.try_detached_clone().unwrap();
        assert_eq!(detached.get_id(), definition.get_id());
        assert_eq!(detached.get_owner_name(), definition.get_owner_name());
        assert!(!Arc::ptr_eq(
            &definition.production_condition_runtime,
            &detached.production_condition_runtime
        ));
        assert!(!Arc::ptr_eq(
            &definition.generic_script_runtime,
            &detached.generic_script_runtime
        ));
        assert!(detached.production_condition_always_false());

        detached.set_production_condition_always_false(false);
        assert!(definition.production_condition_always_false());
        assert!(!detached.production_condition_always_false());
        assert_eq!(
            definition.generic_script_runtime.lock().unwrap().len(),
            MAX_GENERIC_SCRIPTS
        );
        assert_eq!(
            detached.generic_script_runtime.lock().unwrap().len(),
            MAX_GENERIC_SCRIPTS
        );
    }
}
