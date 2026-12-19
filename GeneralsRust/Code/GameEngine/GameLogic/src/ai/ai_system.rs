//! Main per-world `AI` subsystem coordinator.
//!
//! C++ authority: `GeneralsMD/Code/GameEngine/Source/GameLogic/AI/AI.cpp` (`TheAI`).

use std::sync::{Arc, RwLock};

use game_engine::common::ini::{AIData as IniAIData, get_ai_data_store};

use super::config::{self, AiData};
use super::{
    AiError, AiGroup, FormationId, NO_FORMATION_ID, ObjectId, Pathfinder, Real,
    dual_world_registry_unavailable, elevated_eye, search_qualifiers, to_collide_coord,
};
use crate::common::{FROM_BOUNDING_SPHERE_2D, KindOf, ObjectStatusTypes, Relationship};
use crate::helpers::ThePartitionManager;
use crate::object::Object;
use crate::object::registry::OBJECT_REGISTRY;
use crate::player::ThePlayerList;

/// Matches C++ AI.cpp TheAI singleton
#[derive(Debug)]
pub struct AI {
    pathfinder: Option<Arc<RwLock<Pathfinder>>>,
    group_list: Vec<Arc<RwLock<AiGroup>>>,
    /// C++ `AI::aiData` — plain owned member state, exactly like the C++
    /// original: written only by `init()` (AIData.ini parse) and by explicit
    /// `&mut self` maintenance, read freely through the AI's shared lock.
    pub(super) ai_data: AiData,
    next_group_id: u32,
    next_formation_id: FormationId,
}

impl AI {
    /// Constructor - matches C++ AI::AI() at AI.cpp:286
    pub fn new() -> Self {
        let pathfinder = Arc::new(RwLock::new(Pathfinder::new()));
        Self {
            pathfinder: Some(pathfinder),
            group_list: Vec::new(),
            ai_data: AiData::default(),
            next_group_id: 0,
            next_formation_id: NO_FORMATION_ID,
        }
    }

    /// Initialize the AI system
    /// Matches C++ AI::init() at AI.cpp:296
    pub fn init(&mut self) {
        let store = get_ai_data_store();
        let store = store.read().ok();
        self.init_with_authored_data(store.as_deref().and_then(|store| store.get_active()));
    }

    /// Install authored rules on this AI instance without discovering an active store.
    pub fn init_from_authored_data(&mut self, data: &IniAIData) {
        self.init_with_authored_data(Some(data));
    }

    pub(crate) fn init_with_authored_data(&mut self, data: Option<&IniAIData>) {
        self.next_group_id = 0;
        if let Some(data) = data {
            self.ai_data = config::convert_ai_data(data);
        }
    }

    /// Reset the AI system in preparation for a new map
    /// Matches C++ AI::reset() at AI.cpp:304
    pub fn reset(&mut self) {
        if let Some(pathfinder) = &self.pathfinder
            && let Ok(mut pf) = pathfinder.write()
        {
            pf.reset();
        }

        self.group_list.clear();
        self.next_group_id = 0;
        self.next_formation_id = NO_FORMATION_ID;
        self.get_next_formation_id(); // Increment past NO_FORMATION_ID
    }

    /// Update the AI system
    /// Matches C++ AI::update() at AI.cpp:332
    pub fn update(&mut self, _current_frame: u32) -> Result<(), AiError> {
        // Process legacy pathfinding (matches C++ pathfinder->processPathfindQueue())
        if let Some(pathfinder) = &self.pathfinder
            && let Ok(mut pf) = pathfinder.write()
        {
            pf.process_pathfind_queue()?;
        }

        // C++ AI::update — ThePlayerList->UPDATE() after pathfind queue.
        let __player_list_arc = ThePlayerList();
        if let Ok(list) = __player_list_arc.read() {
            let players: Vec<_> = list.iter().cloned().collect();
            drop(list);
            for player in players {
                if let Ok(mut player_guard) = player.write() {
                    player_guard.update();
                }
            }
        }
        Ok(())
    }

    pub fn pathfinder(&self) -> Option<Arc<RwLock<Pathfinder>>> {
        self.pathfinder.clone()
    }

    pub fn get_ai_data(&self) -> &AiData {
        &self.ai_data
    }

    /// Mutate `ai_data`. Only tests and INI (re)load need this — gameplay
    /// reads through the AI's shared lock, exactly like C++ `TheAI->getAiData()`.
    pub fn update_ai_data(&mut self, f: impl FnOnce(&mut AiData)) {
        f(&mut self.ai_data);
    }

    pub fn create_group(&mut self) -> Arc<RwLock<AiGroup>> {
        let group = Arc::new(RwLock::new(AiGroup::new(self.get_next_group_id())));
        self.group_list.push(group.clone());
        group
    }

    pub fn get_group_by_id(&self, group_id: u32) -> Option<Arc<RwLock<AiGroup>>> {
        self.find_group(group_id)
    }

    pub fn destroy_group(&mut self, group_id: u32) -> Result<(), AiError> {
        self.group_list.retain(|g| {
            if let Ok(group) = g.read() {
                group.get_id() != group_id
            } else {
                true // Keep groups we can't read
            }
        });
        Ok(())
    }

    pub fn groups(&self) -> &[Arc<RwLock<AiGroup>>] {
        &self.group_list
    }

    pub fn find_group(&self, id: u32) -> Option<Arc<RwLock<AiGroup>>> {
        self.group_list
            .iter()
            .find(|g| g.read().is_ok_and(|group| group.get_id() == id))
            .cloned()
    }

    pub fn get_next_formation_id(&mut self) -> FormationId {
        let next_val = self.next_formation_id;
        self.next_formation_id = self.next_formation_id.wrapping_add(1);
        next_val
    }

    fn get_next_group_id(&mut self) -> u32 {
        self.next_group_id += 1;
        self.next_group_id
    }

    fn find_closest_matching(
        &self,
        me: ObjectId,
        range: Real,
        mut accept: impl FnMut(&Object, &Object) -> bool,
    ) -> Result<Option<ObjectId>, AiError> {
        let Some(me_pos) = OBJECT_REGISTRY.with_object(me, |me_guard| *me_guard.get_position())
        else {
            return Err(AiError::InvalidObject);
        };

        let Some(partition) = ThePartitionManager::get() else {
            return Ok(None);
        };

        let candidates = partition.get_objects_in_range(&me_pos, range);
        let mut closest_id = None;
        let mut closest_dist_sqr = range * range + 1.0;

        for target_id in candidates {
            if target_id == me {
                continue;
            }
            let Some(dist_sqr) = OBJECT_REGISTRY
                .with_object(me, |me_guard| {
                    OBJECT_REGISTRY.with_object(target_id, |target| {
                        if !accept(me_guard, target) {
                            return None;
                        }
                        Some(ThePartitionManager::get_distance_squared(
                            me_guard,
                            target,
                            FROM_BOUNDING_SPHERE_2D,
                        ))
                    })
                })
                .flatten()
                .flatten()
            else {
                continue;
            };
            if dist_sqr < closest_dist_sqr {
                closest_dist_sqr = dist_sqr;
                closest_id = Some(target_id);
            }
        }

        Ok(closest_id)
    }

    pub fn find_closest_ally(
        &self,
        me: ObjectId,
        range: Real,
        qualifiers: u32,
    ) -> Result<Option<ObjectId>, AiError> {
        // Wave 263: empty dual-world → Ok(None).
        if dual_world_registry_unavailable() {
            return Ok(None);
        }

        self.find_closest_matching(me, range, |me_guard, target| {
            if target.is_effectively_dead()
                || me_guard.is_off_map() != target.is_off_map()
                || !matches!(me_guard.relationship_to(target), Relationship::Allies)
                || (target.is_kind_of(KindOf::Structure) && !target.is_able_to_attack())
            {
                return false;
            }
            if (qualifiers & search_qualifiers::CAN_SEE) != 0 {
                let me_pos = *me_guard.get_position();
                let target_pos = *target.get_position();
                let me_eye = elevated_eye(me_guard, &me_pos);
                let target_eye = elevated_eye(target, &target_pos);
                if !crate::object::collide::partition_manager::PartitionManager::is_clear_line_of_sight_terrain(
                    None,
                    &to_collide_coord(&me_eye),
                    None,
                    &to_collide_coord(&target_eye),
                ) {
                    return false;
                }
            }
            true
        })
    }

    pub fn find_closest_repulsor(
        &self,
        me: ObjectId,
        range: Real,
    ) -> Result<Option<ObjectId>, AiError> {
        // Wave 263: empty dual-world → Ok(None).
        if dual_world_registry_unavailable() {
            return Ok(None);
        }

        if !self.ai_data.enable_repulsors {
            return Ok(None);
        }

        self.find_closest_matching(me, range, |_me_guard, target| {
            !target.is_effectively_dead()
                && target.test_status(ObjectStatusTypes::Repulsor)
                && (!target.is_stealthed() || target.is_detected())
        })
    }
}

impl Default for AI {
    fn default() -> Self {
        Self::new()
    }
}
