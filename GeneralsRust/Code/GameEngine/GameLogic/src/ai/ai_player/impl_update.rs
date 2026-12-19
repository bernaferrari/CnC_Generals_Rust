//! Split from `ai/ai_player.rs` for module-size parity.
//! Observable AIPlayer behavior is unchanged.

#![allow(unused_imports)]

use super::*;
use generals_sim::ai_placement::{LocationSafetyCandidate, is_location_safe, location_safety_radius};

impl AIPlayer {
    pub(super) fn get_player_arc(&self) -> Option<Arc<RwLock<Player>>> {
        player_list()
            .read()
            .ok()
            .and_then(|list| list.get_player(self.player_id as i32).cloned())
    }

    /// Get the backing Player for this AI instance.
    pub fn get_player(&self) -> Option<Arc<RwLock<Player>>> {
        self.get_player_arc()
    }

    /// Create new AI player
    pub fn new(player_id: u32) -> Self {
        // C++ AIPlayer ctor: m_teamSeconds = TheAI->getAiData()->m_teamSeconds;
        // Structure interval is read live from AIData each arm (0.0 is valid = every tick).
        // Prefer live AIData; fall back to retail Default/AIData.ini constants when unloaded.
        let ai_store = the_ai();
        let (team_seconds, structure_seconds) = if let Ok(ai) = ai_store.read() {
            // C++ overwrites the 10 initializer with AIData, including 0.
            let data = ai.get_ai_data();
            (data.team_seconds, data.structure_seconds)
        } else {
            (DEFAULT_TEAM_SECONDS, DEFAULT_STRUCTURE_SECONDS)
        };

        let __player_list_arc = player_list();
        if let Ok(list) = __player_list_arc.read() {
            if let Some(player_arc) = list.get_player(player_id as i32).cloned() {
                if let Ok(mut player_guard) = player_arc.write() {
                    player_guard.set_can_build_units(false);
                }
            }
        }

        // C++ AIPlayer::AIPlayer: m_difficulty = TheScriptEngine->getGlobalDifficulty().
        let difficulty = get_script_engine()
            .read()
            .ok()
            .and_then(|eng| eng.as_ref().map(|e| e.get_global_difficulty()))
            .unwrap_or(GameDifficulty::Normal);

        Self {
            player_id,
            team_build_queue: VecDeque::new(),
            team_ready_queue: VecDeque::new(),
            ready_to_build_team: false,
            ready_to_build_structure: false,
            team_timer: 2,
            structure_timer: 2,
            team_seconds,
            structure_seconds,
            build_delay: 0,
            team_delay: 0,
            frame_last_building_built: TheGameLogic::get_frame(),
            difficulty,
            skillset_selector: INVALID_SKILLSET_SELECTION,
            base_center: Coord3D::new(0.0, 0.0, 0.0),
            base_center_set: false,
            base_radius: 0.0,
            structures_to_repair: [None; MAX_STRUCTURES_TO_REPAIR],
            repair_dozer: None,
            repair_dozer_origin: Coord3D::new(0.0, 0.0, 0.0),
            structures_in_queue: 0,
            dozer_queued_for_repair: false,
            dozer_is_repairing: false,
            bridge_timer: 0,
            supply_source_attack_check_frame: 0,
            attacked_supply_center: None,
            current_warehouse_id: None,
            strategy_state: AiStrategyState::default(),
            economic_state: AiEconomicState::default(),
            military_state: AiMilitaryState::default(),
            construction_priorities: Vec::new(),
            threat_assessment: ThreatAssessment::default(),
            strategic_decision_maker: StrategicDecisionMaker::new(),
        }
    }

    /// Get base center position
    pub fn get_base_center(&self) -> Option<Coord3D> {
        if self.base_center_set {
            Some(self.base_center)
        } else {
            None
        }
    }

    pub fn get_base_radius(&self) -> Real {
        self.base_radius
    }

    pub fn get_ai_difficulty(&self) -> GameDifficulty {
        self.difficulty
    }

    /// Public update entrypoint used by the integration layer.
    pub fn update(&mut self) -> Result<(), AiError> {
        <Self as AiPlayerTrait>::update(self)
    }

    /// Opt-in host residual attack after C++ update phases.
    pub(super) fn host_attack_enabled() -> bool {
        match std::env::var("GENERALS_AI_HOST_ATTACK") {
            Ok(v) => {
                let v = v.trim();
                v == "1"
                    || v.eq_ignore_ascii_case("true")
                    || v.eq_ignore_ascii_case("on")
                    || v.eq_ignore_ascii_case("yes")
            }
            Err(_) => false,
        }
    }

    /// Opt-in host residual analysis before C++ update phases.
    pub(super) fn host_analysis_enabled() -> bool {
        match std::env::var("GENERALS_AI_HOST_ANALYSIS") {
            Ok(v) => {
                let v = v.trim();
                v == "1"
                    || v.eq_ignore_ascii_case("true")
                    || v.eq_ignore_ascii_case("on")
                    || v.eq_ignore_ascii_case("yes")
            }
            Err(_) => false,
        }
    }

    pub fn get_build_delay(&self) -> u32 {
        self.build_delay
    }

    pub fn get_team_delay(&self) -> u32 {
        self.team_delay
    }

    pub fn get_team_timer(&self) -> u32 {
        self.team_timer
    }

    pub fn get_structure_timer(&self) -> u32 {
        self.structure_timer
    }

    pub fn set_build_delay_frames(&mut self, frames: u32) {
        self.build_delay = frames;
    }

    pub fn set_team_delay_frames(&mut self, frames: u32) {
        self.team_delay = frames;
    }

    pub fn set_team_timer_frames(&mut self, frames: u32) {
        self.team_timer = frames;
    }

    pub fn set_structure_timer_frames(&mut self, frames: u32) {
        self.structure_timer = frames;
    }

    pub fn can_build_structure_now(&self) -> bool {
        self.ready_to_build_structure && self.build_delay == 0
    }

    pub fn is_ready_to_build_structure(&self) -> bool {
        self.ready_to_build_structure
    }

    pub fn set_ready_to_build_structure(&mut self, ready: bool) {
        self.ready_to_build_structure = ready;
    }

    pub fn is_ready_to_build_team(&self) -> bool {
        self.ready_to_build_team
    }

    pub fn set_ready_to_build_team(&mut self, ready: bool) {
        self.ready_to_build_team = ready;
    }

    /// Check if location is safe for building.
    /// C++ `AIPlayer::isLocationSafe` (AIPlayer.cpp).
    ///
    /// Scan enemies (alive, non-stealthed, significant, non-harvester, non-dozer)
    /// within supply-center safe radius + template bounding radius.
    /// C++ `AIPlayer::isLocationSafe` (AIPlayer.cpp).
    ///
    /// Partition closest-object filters: enemies only, alive, not stealthed,
    /// reject harvesters/dozers. Any hit → unsafe.
    pub fn is_location_safe(&self, pos: &Coord3D, thing: &dyn ThingTemplate) -> bool {
        // Wave 255: empty dual-world → fail-closed.
        if dual_world_registry_unavailable() {
            return false;
        }

        let Some(player_arc) = self.get_player_arc() else {
            return true;
        };
        let Ok(player_guard) = player_arc.read() else {
            return true;
        };
        let Some(partition) = ThePartitionManager::get() else {
            return true;
        };

        let ai_store = the_ai();
        let aidata_r = ai_store
            .read()
            .ok()
            .map(|ai| ai.get_ai_data().supply_center_safe_radius);
        let radius = location_safety_radius(
            aidata_r,
            thing
                .get_template_geometry_info()
                .get_bounding_circle_radius(),
        );

        let mut candidates: Vec<LocationSafetyCandidate> = Vec::new();
        for obj_id in partition.get_objects_in_range(pos, radius) {
            if let Some(c) = OBJECT_REGISTRY.with_object(obj_id, |obj_guard| {
                // PartitionFilterAlive / harvester / dozer / stealth / enemies
                let is_enemy = obj_guard
                    .get_team()
                    .and_then(|team_arc| {
                        team_arc.read().ok().map(|team| {
                            player_guard.get_relationship_with_team(&team) == Relationship::Enemies
                        })
                    })
                    .unwrap_or(false);
                let p = obj_guard.get_position();
                LocationSafetyCandidate {
                    x: p.x,
                    y: p.y,
                    is_destroyed: obj_guard.is_destroyed(),
                    is_effectively_dead: obj_guard.is_effectively_dead(),
                    is_harvester: obj_guard.is_kind_of(KindOf::Harvester),
                    is_dozer: obj_guard.is_kind_of(KindOf::Dozer),
                    stealthed: obj_guard.test_status(ObjectStatusTypes::Stealthed),
                    detected: obj_guard.test_status(ObjectStatusTypes::Detected),
                    disguised: obj_guard.test_status(ObjectStatusTypes::Disguised),
                    is_enemy,
                    insignificant_building_rejected: obj_guard.is_structure()
                        && obj_guard.is_non_faction_structure()
                        && obj_guard.get_contain().is_some_and(|contain| {
                            contain
                                .lock()
                                .map(|contain| {
                                    !contain.is_garrisonable() || contain.get_contained_count() == 0
                                })
                                .unwrap_or(true)
                        }),
                }
            }) {
                candidates.push(c);
            }
        }
        is_location_safe(pos.x, pos.y, radius, candidates)
    }

    /// C++ `AIPlayer::newMap` (AIPlayer.cpp).
    ///
    /// 1. Snapshot pre-existing build-list entries (C++ saves head before prepends)
    /// 2. Prepend placed factories via addToBuildList
    /// 3. computeCenterAndRadiusOfBase (includes new factories)
    /// 4. Walk *original* entries only: initiallyBuilt → buildStructureNow else
    ///    incrementNumRebuilds
    pub fn new_map(&mut self) {
        // Wave 255: empty dual-world → no factory object walks.
        if dual_world_registry_unavailable() {
            return;
        }

        // C++ does not clear queues/timers here — only factory scan + initial builds.

        // Snapshot original build list BEFORE factory prepends (C++ keeps old head ptr).
        let mut original_entries: Vec<(String, Coord3D, Real, bool)> = Vec::new();
        let __player_list_arc = player_list();
        if let Ok(list) = __player_list_arc.read() {
            if let Some(player_arc) = list.get_player(self.player_id as i32) {
                if let Ok(pg) = player_arc.read() {
                    let mut cur = pg.get_build_list();
                    while let Some(node) = cur {
                        let name = node.get_template_name().to_string();
                        if !name.is_empty() {
                            original_entries.push((
                                name,
                                *node.get_location(),
                                node.get_angle(),
                                node.is_initially_built(),
                            ));
                        }
                        cur = node.get_next();
                    }
                }
            }
        }

        // Add any factories placed to the build list (C++ ProductionUpdateInterface).
        // C++ addToBuildList prepends — new entries are NOT in original_entries.
        let __player_list_arc = player_list();
        if let Ok(list) = __player_list_arc.read() {
            if let Some(player_arc) = list.get_player(self.player_id as i32) {
                let owned: Vec<ObjectID> = player_arc
                    .read()
                    .ok()
                    .map(|g| g.get_all_objects())
                    .unwrap_or_default();
                drop(list);
                for obj_id in owned {
                    let Some((template_name, pos, angle)) = OBJECT_REGISTRY
                        .with_object(obj_id, |obj_g| {
                            // Factory if any production interface.
                            let mut is_factory = false;
                            for mut behavior in obj_g.get_behavior_modules() {
                                if let Ok(mut bg) = behavior.access() {
                                    if bg.get_production_update_interface().is_some() {
                                        is_factory = true;
                                        break;
                                    }
                                }
                            }
                            if !is_factory {
                                for mh in obj_g.behavior_modules() {
                                    let matched = mh.with_module(|module| {
                                        module.get_production_control_interface().is_some()
                                    });
                                    if matched {
                                        is_factory = true;
                                        break;
                                    }
                                }
                            }
                            if !is_factory {
                                return None;
                            }
                            Some((
                                obj_g.get_template_name().to_string(),
                                *obj_g.get_position(),
                                obj_g.get_orientation(),
                            ))
                        })
                        .flatten()
                    else {
                        continue;
                    };
                    let __player_list_arc = player_list();
        if let Ok(list) = __player_list_arc.read() {
                        if let Some(player_arc) = list.get_player(self.player_id as i32) {
                            if let Ok(mut pg) = player_arc.write() {
                                pg.add_to_build_list(
                                    obj_id,
                                    AsciiString::from(template_name.as_str()),
                                    pos,
                                    angle,
                                );
                            }
                        }
                    }
                }
            }
        }

        let _ = self.compute_center_and_radius_of_base();

        // Walk original (pre-factory) entries only — matches C++ head pointer walk.
        let mut initial: Vec<(String, Coord3D, Real)> = Vec::new();
        for (name, loc, ang, initially) in original_entries {
            if TheThingFactory::find_template(&name).is_none() {
                log::debug!("*** ERROR - Build list building '{}' doesn't exist.", name);
                continue;
            }
            if initially {
                initial.push((name, loc, ang));
            } else {
                // C++ info->incrementNumRebuilds on the live node.
                let __player_list_arc = player_list();
        if let Ok(list) = __player_list_arc.read() {
                    if let Some(player_arc) = list.get_player(self.player_id as i32) {
                        if let Ok(mut pg) = player_arc.write() {
                            if let Some(info) = pg.get_build_list_mut() {
                                let mut cur = Some(&mut *info);
                                while let Some(node) = cur {
                                    if node.get_template_name() == name
                                        && (node.get_location().x - loc.x).abs() < 0.01
                                        && (node.get_location().y - loc.y).abs() < 0.01
                                    {
                                        node.increment_num_rebuilds();
                                        break;
                                    }
                                    cur = node.get_next_mut();
                                }
                            }
                        }
                    }
                }
            }
        }
        for (name, loc, ang) in initial {
            if let Err(err) = self.build_structure_now_at(&name, loc, ang, None) {
                log::debug!("newMap buildStructureNow('{}') failed: {err}", name);
            }
        }
    }

}
