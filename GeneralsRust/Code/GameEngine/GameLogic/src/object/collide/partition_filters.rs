//! PartitionFilter implementations matching C++ PartitionManager.cpp filter classes.
//!
//! Each filter struct implements the `PartitionFilter` trait from partition_manager.rs,
//! providing the `allow()` method used during spatial queries to accept or reject objects.

use super::{Coord3D, GameObject, ObjectId};
use crate::action_manager;
use crate::common::{
    CommandSourceType, KindOf, ObjectStatusMaskType, ObjectStatusTypes, PlayerId, Relationship,
};
use crate::player::ThePlayerList;
use crate::squad::Squad;
use std::sync::{Arc, Mutex};

/// Wave 266: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

// ---------------------------------------------------------------------------
// PartitionFilterSamePlayer
// ---------------------------------------------------------------------------

/// Reject any objects that are not controlled by the same player.
/// Matches C++ PartitionFilterSamePlayer.
pub struct PartitionFilterSamePlayer {
    player_id: PlayerId,
}

impl PartitionFilterSamePlayer {
    pub fn new(player_id: PlayerId) -> Self {
        Self { player_id }
    }
}

impl super::partition_manager::PartitionFilter for PartitionFilterSamePlayer {
    fn allow(&self, obj: &dyn GameObject) -> bool {
        obj.get_controlling_player() == self.player_id
    }

    fn debug_name(&self) -> &'static str {
        "PartitionFilterSamePlayer"
    }
}

// ---------------------------------------------------------------------------
// PartitionFilterAcceptOnSquad
// ---------------------------------------------------------------------------

/// Reject objects that are not on the specified squad (or are dead).
/// Matches C++ PartitionFilterAcceptOnSquad.
pub struct PartitionFilterAcceptOnSquad {
    squad: Option<Arc<Squad>>,
}

impl PartitionFilterAcceptOnSquad {
    pub fn new(squad: Option<Arc<Squad>>) -> Self {
        Self { squad }
    }
}

impl super::partition_manager::PartitionFilter for PartitionFilterAcceptOnSquad {
    fn allow(&self, obj: &dyn GameObject) -> bool {
        if obj.is_effectively_dead() {
            return false;
        }

        let Some(squad) = &self.squad else {
            return false;
        };

        squad.is_on_squad_by_id(obj.get_id())
    }

    fn debug_name(&self) -> &'static str {
        "PartitionFilterAcceptOnSquad"
    }
}

// ---------------------------------------------------------------------------
// PartitionFilterLineOfSight
// ---------------------------------------------------------------------------

/// Reject objects not within clear line-of-sight of the given object.
/// Matches C++ PartitionFilterLineOfSight.
#[allow(dead_code)]
pub struct PartitionFilterLineOfSight {
    obj_id: ObjectId,
}

impl PartitionFilterLineOfSight {
    #[allow(dead_code)]
    pub fn new(obj_id: ObjectId) -> Self {
        Self { obj_id }
    }
}

impl super::partition_manager::PartitionFilter for PartitionFilterLineOfSight {
    fn allow(&self, obj: &dyn GameObject) -> bool {
        // Wave 266: empty dual-world → reject object.
        if dual_world_registry_unavailable() {
            return false;
        }

        let Some(source_pos) =
            crate::object::registry::OBJECT_REGISTRY.with_object(self.obj_id, |source_guard| {
                let source_raw_pos = source_guard.get_position();
                Coord3D::new(source_raw_pos.x, source_raw_pos.y, source_raw_pos.z)
            })
        else {
            return false;
        };
        let target_pos = obj.get_position();
        let target_id = Some(obj.get_id()).filter(|id| *id != crate::common::INVALID_ID);

        super::partition_manager::PartitionManager::is_clear_line_of_sight_terrain(
            Some(self.obj_id),
            &source_pos,
            target_id,
            &target_pos,
        )
    }

    fn debug_name(&self) -> &'static str {
        "PartitionFilterLineOfSight"
    }
}

// ---------------------------------------------------------------------------
// PartitionFilterStealthedAndUndetected
// ---------------------------------------------------------------------------

/// C++ stealth filter with objects and lookups borrowed from the driving search.
pub(crate) fn partition_target_is_hidden(
    source: &crate::object::Object,
    target: &crate::object::Object,
    player_by_id: &dyn Fn(crate::common::Int) -> Option<Arc<std::sync::RwLock<crate::player::Player>>>,
    object_by_id: &dyn Fn(ObjectId) -> Option<Arc<std::sync::RwLock<crate::object::Object>>>,
) -> Result<bool, String> {
    generals_sim::object::stealth_update::partition_stealth_hides(
        target.is_stealthed(),
        target.test_status(ObjectStatusTypes::Detected),
        target.is_kind_of(KindOf::Disguiser),
        || {
            if !target.test_status(ObjectStatusTypes::Disguised) {
                return Ok(None);
            }
            let Some(disguise_player) = target.disguised_player_index().and_then(player_by_id) else {
                return Ok(None);
            };
            let Some(apparent_team) = disguise_player
                .try_read()
                .map_err(|_| "disguise player borrowed")?
                .get_default_team()
            else {
                return Ok(None);
            };
            let Some(observer) = source
                .get_controlling_player_id()
                .and_then(|id| player_by_id(id as i32))
            else {
                return Ok(None);
            };
            let observer = observer.try_read().map_err(|_| "stealth observer borrowed")?;
            let apparent_team = apparent_team.try_read().map_err(|_| "disguise team borrowed")?;
            Ok(Some(observer.get_relationship_with_team(&apparent_team) == Relationship::Enemies))
        },
        || {
            let Some(contain) = target.get_contain() else {
                return Ok(false);
            };
            let contain = contain.try_lock().map_err(|_| "stealth container borrowed")?;
            let count = contain.get_contain_count();
            if count == 0 || contain.get_stealth_units_contained() != count {
                return Ok(false);
            }

            let Some(first) = contain.get_contained_objects().first().copied() else {
                return Ok(false);
            };
            // The searching object can itself be the first passenger.
            let first_detected = if first == source.get_id() {
                source.test_status(ObjectStatusTypes::Detected)
            } else if let Some(first) = object_by_id(first) {
                first.try_read().map_err(|_| "stealth passenger borrowed")?
                    .test_status(ObjectStatusTypes::Detected)
            } else {
                return Ok(false);
            };
            if first_detected {
                return Ok(false);
            }

            let Some(observer) = source
                .get_controlling_player_id()
                .and_then(|id| player_by_id(id as i32))
            else {
                return Ok(false);
            };
            let observer_guard = observer.try_read().map_err(|_| "stealth observer borrowed")?;
            let Some(apparent) = contain.apparent_controlling_player_for_owner(
                target,
                Some(&observer_guard),
                player_by_id,
            ) else {
                return Ok(false);
            };
            let apparent_team = if Arc::ptr_eq(&apparent, &observer) {
                observer_guard.get_default_team()
            } else {
                apparent.try_read().map_err(|_| "apparent garrison player borrowed")?
                    .get_default_team()
            };
            let (Some(source_team), Some(apparent_team)) = (source.get_team(), apparent_team) else {
                return Ok(false);
            };
            let source_team = source_team.try_read().map_err(|_| "stealth source team borrowed")?;
            let apparent_team = apparent_team.try_read().map_err(|_| "apparent garrison team borrowed")?;
            let relation = source_team
                .override_relationship_with_team(&apparent_team)
                .unwrap_or_else(|| observer_guard.get_relationship_with_team(&apparent_team));
            Ok(relation == Relationship::Enemies)
        },
    )
}

// ---------------------------------------------------------------------------
// PartitionFilterRejectBehind
// ---------------------------------------------------------------------------

/// Reject objects that are "behind" the given object (3D dot-product check).
/// Matches C++ PartitionFilterRejectBehind.
pub struct PartitionFilterRejectBehind {
    obj_id: ObjectId,
}

impl PartitionFilterRejectBehind {
    pub fn new(obj_id: ObjectId) -> Self {
        Self { obj_id }
    }
}

impl super::partition_manager::PartitionFilter for PartitionFilterRejectBehind {
    fn allow(&self, obj: &dyn GameObject) -> bool {
        // Wave 266: empty dual-world → reject object.
        if dual_world_registry_unavailable() {
            return false;
        }

        crate::object::registry::OBJECT_REGISTRY
            .with_object(self.obj_id, |src_guard| {
                let src_pos = src_guard.get_position();
                let other_pos = obj.get_position();

                let dir = src_guard
                    .get_transform_matrix()
                    .x_axis
                    .truncate()
                    .normalize_or_zero();

                let v_x = other_pos.x - src_pos.x;
                let v_y = other_pos.y - src_pos.y;
                let v_z = other_pos.z - src_pos.z;

                let dot = dir.x * v_x + dir.y * v_y + dir.z * v_z;
                dot > 0.0
            })
            .unwrap_or(false)
    }

    fn debug_name(&self) -> &'static str {
        "PartitionFilterRejectBehind"
    }
}

// ---------------------------------------------------------------------------
// PartitionFilterSameMapStatus
// ---------------------------------------------------------------------------

/// If the source is on the map, reject off-map objects (and vice versa).
/// Matches C++ PartitionFilterSameMapStatus.
pub struct PartitionFilterSameMapStatus {
    obj_id: ObjectId,
}

impl PartitionFilterSameMapStatus {
    pub fn new(obj_id: ObjectId) -> Self {
        Self { obj_id }
    }
}

impl super::partition_manager::PartitionFilter for PartitionFilterSameMapStatus {
    fn allow(&self, obj: &dyn GameObject) -> bool {
        // Wave 266: empty dual-world → reject object.
        if dual_world_registry_unavailable() {
            return false;
        }

        crate::object::registry::OBJECT_REGISTRY
            .with_object(self.obj_id, |src_guard| {
                let src_off_map = src_guard.is_off_map();
                let Some(other_handle) = obj.as_object_handle() else {
                    return false;
                };
                let Ok(other_guard) = other_handle.read() else {
                    return false;
                };
                other_guard.is_off_map() == src_off_map
            })
            .unwrap_or(false)
    }

    fn debug_name(&self) -> &'static str {
        "PartitionFilterSameMapStatus"
    }
}

// ---------------------------------------------------------------------------
// PartitionFilterRejectBuildings
// ---------------------------------------------------------------------------

/// C++ `PartitionFilterRejectBuildings::m_acquireEnemies`: exactly computer
/// players auto-acquire enemy structures.
pub(crate) fn reject_buildings_source_acquires_enemies(source: &crate::object::Object) -> bool {
    source
        .with_controlling_player(|player| {
            player.get_player_type() == crate::player::PlayerType::Computer
        })
        .unwrap_or(false)
}

/// Exact object-level decision of C++ `PartitionFilterRejectBuildings::allow`.
///
/// Structures resolve their apparent controlling player through their contain
/// module before comparing the enemy relationship with the source player.
/// Computer-controlled sources acquire every enemy structure; other sources
/// acquire only faction base defenses and garrisoned structures that can
/// attack. Non-structures always pass.
pub(crate) fn reject_buildings_allows_object(
    source: &crate::object::Object,
    other: &crate::object::Object,
    acquire_enemies: bool,
) -> bool {
    if !other.is_kind_of(KindOf::Structure) {
        return true;
    }

    let Some(relationship) = source
        .with_controlling_player(|my_player| {
            let other_player = other
                .get_contain()
                .and_then(|contain| {
                    contain.lock().ok().and_then(|contain_guard| {
                        contain_guard.get_apparent_controlling_player(Some(my_player))
                    })
                })
                .or_else(|| other.get_controlling_player());

            let other_default_team = other_player.and_then(|player| {
                player
                    .read()
                    .ok()
                    .and_then(|player_guard| player_guard.get_default_team())
            })?;

            other_default_team
                .read()
                .ok()
                .map(|other_team_guard| my_player.get_relationship_with_team(&other_team_guard))
        })
        .flatten()
    else {
        return false;
    };

    if relationship != Relationship::Enemies {
        return false;
    }

    if acquire_enemies {
        return true;
    }

    if other.is_kind_of(KindOf::FSBaseDefense) {
        return true;
    }

    other.get_contain().is_some() && other.is_able_to_attack()
}

/// Reject buildings, unless they can attack or are owned by the enemy AI.
/// Matches C++ PartitionFilterRejectBuildings.
pub struct PartitionFilterRejectBuildings {
    obj_id: ObjectId,
    acquire_enemies: bool,
}

impl PartitionFilterRejectBuildings {
    pub fn new(obj_id: ObjectId) -> Self {
        let acquire_enemies = crate::object::registry::OBJECT_REGISTRY
            .with_object(obj_id, reject_buildings_source_acquires_enemies)
            .unwrap_or(false);

        Self {
            obj_id,
            acquire_enemies,
        }
    }
}

impl super::partition_manager::PartitionFilter for PartitionFilterRejectBuildings {
    fn allow(&self, obj: &dyn GameObject) -> bool {
        // Wave 266: empty dual-world → reject object.
        if dual_world_registry_unavailable() {
            return false;
        }

        if let Some(other_handle) = obj.as_object_handle() {
            if let Ok(other_guard) = other_handle.read() {
                // Non-structures pass before the source player is consulted,
                // exactly as in C++.
                if !other_guard.is_kind_of(KindOf::Structure) {
                    return true;
                }

                return crate::object::registry::OBJECT_REGISTRY
                    .with_object(self.obj_id, |src_guard| {
                        reject_buildings_allows_object(
                            src_guard,
                            &other_guard,
                            self.acquire_enemies,
                        )
                    })
                    .unwrap_or(false);
            }
        }
        true
    }

    fn debug_name(&self) -> &'static str {
        "PartitionFilterRejectBuildings"
    }
}

// ---------------------------------------------------------------------------
// PartitionFilterPlayerAffiliation
// ---------------------------------------------------------------------------

/// Accept/reject objects based on player affiliation (enemy/ally/neutral).
/// Matches C++ PartitionFilterPlayerAffiliation.
pub struct PartitionFilterPlayerAffiliation {
    player_id: PlayerId,
    match_flag: bool,
    /// Bitmask of allowed affiliations (ALLOW_ENEMIES, ALLOW_ALLIES, ALLOW_NEUTRAL).
    affiliation: u32,
}

/// Affiliation allow flags (matching C++ AllowPlayerRelationship).
pub const AFFILIATION_ALLOW_ENEMIES: u32 = 0x01;
pub const AFFILIATION_ALLOW_NEUTRAL: u32 = 0x02;
pub const AFFILIATION_ALLOW_ALLIES: u32 = 0x04;

impl PartitionFilterPlayerAffiliation {
    pub fn new(player_id: PlayerId, affiliation: u32, match_flag: bool) -> Self {
        Self {
            player_id,
            match_flag,
            affiliation,
        }
    }

    /// CPP PartitionManager.cpp:5058–5091 using the receiving roster and the
    /// actual target's team. No owner publication or registry lookup occurs.
    pub(crate) fn allow_with_players(
        &self,
        obj: &dyn GameObject,
        players: &crate::player::PlayerList,
    ) -> Result<bool, String> {
        let target = obj
            .as_object_handle()
            .ok_or("affiliation target has no actual object")?;
        let target = target.read().map_err(|_| "affiliation target poisoned")?;
        let player = players
            .get_player(self.player_id.0.into())
            .ok_or("affiliation player absent from receiving roster")?;
        let player = player.read().map_err(|_| "affiliation player poisoned")?;
        let relation = match target.get_team() {
            Some(team) => {
                let team = team
                    .read()
                    .map_err(|_| "affiliation target team poisoned")?;
                player.get_relationship_with_team(&team)
            }
            None => Relationship::Neutral,
        };
        Ok(self.allow_relationship(relation, target.get_player_id() == Some(self.player_id)))
    }

    fn allow_relationship(&self, relation: Relationship, same_player: bool) -> bool {
        let matches = match relation {
            Relationship::Enemies => self.affiliation & AFFILIATION_ALLOW_ENEMIES != 0,
            Relationship::Neutral => self.affiliation & AFFILIATION_ALLOW_NEUTRAL != 0,
            Relationship::Allies => self.affiliation & AFFILIATION_ALLOW_ALLIES != 0,
        };
        if matches || same_player {
            self.match_flag
        } else {
            !self.match_flag
        }
    }
}

impl super::partition_manager::PartitionFilter for PartitionFilterPlayerAffiliation {
    fn allow(&self, obj: &dyn GameObject) -> bool {
        let Some(other_handle) = obj.as_object_handle() else {
            return !self.match_flag;
        };
        let Ok(other_guard) = other_handle.read() else {
            return !self.match_flag;
        };

        let rel = compute_player_affiliation(self.player_id, &other_guard);
        self.allow_relationship(rel, other_guard.get_player_id() == Some(self.player_id))
    }

    fn debug_name(&self) -> &'static str {
        "PartitionFilterPlayerAffiliation"
    }
}

/// Compute the relationship of a player to an object.
/// Matches C++ Player::getRelationship(other->getTeam()).
fn compute_player_affiliation(player_id: PlayerId, obj: &crate::object::Object) -> Relationship {
    let Some(team_arc) = obj.get_team() else {
        return Relationship::Neutral;
    };
    let Ok(team_guard) = team_arc.read() else {
        return Relationship::Neutral;
    };
    let __player_list_arc = ThePlayerList();
        let Ok(player_list) = __player_list_arc.read() else {
        return Relationship::Neutral;
    };
    let Some(player_arc) = player_list.get_player(player_id.0.into()) else {
        return Relationship::Neutral;
    };
    let Ok(player_guard) = player_arc.read() else {
        return Relationship::Neutral;
    };

    player_guard.get_relationship_with_team(&team_guard)
}

// ---------------------------------------------------------------------------
// PartitionFilterGarrisonable
// ---------------------------------------------------------------------------

/// Accept/reject objects that can/cannot be garrisoned.
/// Matches C++ PartitionFilterGarrisonable.
pub struct PartitionFilterGarrisonable {
    match_flag: bool,
}

impl PartitionFilterGarrisonable {
    pub fn new(match_flag: bool) -> Self {
        Self { match_flag }
    }
}

fn object_has_garrisonable_contain(obj: &crate::object::Object) -> bool {
    let Some(contain) = obj.get_contain() else {
        return false;
    };
    let Ok(contain_guard) = contain.lock() else {
        return false;
    };
    contain_guard.is_garrisonable()
}

impl super::partition_manager::PartitionFilter for PartitionFilterGarrisonable {
    fn allow(&self, obj: &dyn GameObject) -> bool {
        if let Some(handle) = obj.as_object_handle() {
            if let Ok(guard) = handle.read() {
                let garrisonable = object_has_garrisonable_contain(&guard);
                return garrisonable == self.match_flag;
            }
        }
        !self.match_flag
    }

    fn debug_name(&self) -> &'static str {
        "PartitionFilterGarrisonable"
    }
}

// ---------------------------------------------------------------------------
// PartitionFilterGarrisonableByPlayer
// ---------------------------------------------------------------------------

/// Accept/reject objects that the specified player can/cannot garrison.
/// Matches C++ PartitionFilterGarrisonableByPlayer.
pub struct PartitionFilterGarrisonableByPlayer {
    player_id: PlayerId,
    match_flag: bool,
    command_source: CommandSourceType,
}

impl PartitionFilterGarrisonableByPlayer {
    pub fn new(player_id: PlayerId, match_flag: bool, command_source: CommandSourceType) -> Self {
        Self {
            player_id,
            match_flag,
            command_source,
        }
    }
}

impl super::partition_manager::PartitionFilter for PartitionFilterGarrisonableByPlayer {
    fn allow(&self, obj: &dyn GameObject) -> bool {
        let can_garrison = obj
            .as_object_handle()
            .and_then(|handle| {
                let target_guard = handle.read().ok()?;
                let player_arc = {
                    let __player_list_arc = ThePlayerList();
        let player_list = __player_list_arc.read().ok()?;
                    player_list.get_player(self.player_id.0.into()).cloned()?
                };
                let player_guard = player_arc.read().ok()?;
                Some(action_manager::TheActionManager::can_player_garrison(
                    &player_guard,
                    &target_guard,
                    self.command_source,
                ))
            })
            .unwrap_or(false);

        can_garrison == self.match_flag
    }

    fn debug_name(&self) -> &'static str {
        "PartitionFilterGarrisonableByPlayer"
    }
}

#[cfg(test)]
mod tests {
    use super::super::partition_manager::PartitionFilter;
    use super::*;
    use crate::common::AsciiString;
    use crate::common::types::DefaultThingTemplate;
    use crate::modules::ContainModuleInterface;
    use crate::object::Object;
    use crate::object::contain::{GarrisonContain, GarrisonContainModuleData};
    use crate::object::registry::OBJECT_REGISTRY;
    use crate::player::Player;
    use crate::team::Team;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, RwLock};

    fn isolated_filter_case(name: &str) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            matches!(
                crate::test_process::run_bounded(
                    name.strip_prefix("gamelogic::").unwrap_or(name),
                    "GENERALS_PARTITION_FILTER_OWNER_CHILD",
                ),
                crate::test_process::TestProcess::Child
            )
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = name;
            true
        }
    }

    #[derive(Debug)]
    struct TestStealthContain {
        contained: Vec<crate::common::ObjectID>,
        apparent_player: Arc<RwLock<Player>>,
        stealth_units: u32,
    }

    impl ContainModuleInterface for TestStealthContain {
        fn can_contain(&self, _object_id: crate::common::ObjectID) -> bool {
            true
        }

        fn contain_object(&mut self, object_id: crate::common::ObjectID) -> Result<(), String> {
            self.contained.push(object_id);
            Ok(())
        }

        fn release_object(&mut self, object_id: crate::common::ObjectID) -> Result<(), String> {
            self.contained.retain(|id| *id != object_id);
            Ok(())
        }

        fn get_contained_objects(&self) -> std::borrow::Cow<'_, [crate::common::ObjectID]> {
            std::borrow::Cow::Borrowed(&self.contained)
        }

        fn get_contained_count(&self) -> usize {
            self.contained.len()
        }

        fn get_max_capacity(&self) -> usize {
            usize::MAX
        }

        fn get_stealth_units_contained(&self) -> u32 {
            self.stealth_units
        }

        fn apparent_controlling_player_for_owner(
            &self,
            _owner: &Object,
            _observer: Option<&Player>,
            _player: &dyn Fn(crate::common::Int) -> Option<Arc<RwLock<Player>>>,
        ) -> Option<Arc<RwLock<Player>>> {
            Some(Arc::clone(&self.apparent_player))
        }
    }

    fn object_with_kind_of(kind_of: &str) -> Arc<std::sync::RwLock<Object>> {
        let mut template = DefaultThingTemplate::new("TestStructure".to_string());
        let mut fields = HashMap::new();
        fields.insert("KindOf".to_string(), kind_of.to_string());
        template
            .parse_object_fields_from_ini(&fields)
            .expect("valid template fixture");

        Object::new(Arc::new(template), ObjectStatusMaskType::none(), None)
            .expect("test structure object")
    }

    fn structure_object() -> Arc<std::sync::RwLock<Object>> {
        object_with_kind_of("STRUCTURE")
    }

    fn registered_object_with_kind_of(
        object_id: crate::common::ObjectID,
        kind_of: &str,
        team: Arc<RwLock<Team>>,
    ) -> Arc<std::sync::RwLock<Object>> {
        let mut template = DefaultThingTemplate::new(format!("TestObject{object_id}"));
        let mut fields = HashMap::new();
        fields.insert("KindOf".to_string(), kind_of.to_string());
        template
            .parse_object_fields_from_ini(&fields)
            .expect("valid template fixture");

        Object::new_with_id(
            Arc::new(template),
            object_id,
            ObjectStatusMaskType::none(),
            Some(team),
        )
        .expect("registered test object")
    }

    fn attach_garrison_contain(object: &Arc<std::sync::RwLock<Object>>) {
        let contain: Arc<Mutex<dyn ContainModuleInterface>> = Arc::new(Mutex::new(
            GarrisonContain::new(
                Arc::downgrade(object),
                game_engine::common::thing::module::ModuleDataHandle::new(
                    crate::contain_module_overrides::ContainModuleDataAdapter::new(GarrisonContainModuleData::default()),
                ),
            )
            .expect("garrison contain"),
        ));
        object
            .write()
            .expect("object write lock")
            .set_contain(Some(contain));
    }

    fn reset_player_list_with_players(players: &[Arc<RwLock<Player>>]) {
        let __player_list_arc = ThePlayerList();
        let mut list = __player_list_arc.write().expect("player list write lock");
        list.clear();
        for player in players {
            list.add_player(Arc::clone(player));
        }
    }

    fn team_for_player(name: &str, id: u32, player_id: u32) -> Arc<RwLock<Team>> {
        let mut team = Team::new(AsciiString::from(name), id);
        team.set_controlling_player_id(Some(player_id));
        Arc::new(RwLock::new(team))
    }

    #[test]
    fn squad_filter_rejects_without_squad_like_cpp_null_pointer() {
        let object =
            registered_object_with_kind_of(94_001, "INFANTRY", team_for_player("T", 94, 0));
        let filter = PartitionFilterAcceptOnSquad::new(None);

        assert!(!filter.allow(&object));

        OBJECT_REGISTRY.unregister_object(94_001);
    }

    #[test]
    fn squad_filter_uses_squad_membership_not_team_id() {
        let team = team_for_player("SquadTeam", 95, 0);
        let member = registered_object_with_kind_of(95_001, "INFANTRY", Arc::clone(&team));
        let non_member_same_team =
            registered_object_with_kind_of(95_002, "INFANTRY", Arc::clone(&team));

        let mut squad = Squad::new();
        squad.add_object_id(95_001);
        let filter = PartitionFilterAcceptOnSquad::new(Some(Arc::new(squad)));

        assert!(filter.allow(&member));
        assert!(!filter.allow(&non_member_same_team));

        OBJECT_REGISTRY.unregister_object(95_001);
        OBJECT_REGISTRY.unregister_object(95_002);
    }

    #[test]
    fn squad_filter_rejects_dead_squad_member() {
        let object =
            registered_object_with_kind_of(96_001, "INFANTRY", team_for_player("T", 96, 0));
        let mut squad = Squad::new();
        squad.add_object_id(96_001);
        let filter = PartitionFilterAcceptOnSquad::new(Some(Arc::new(squad)));

        object
            .write()
            .expect("object write lock")
            .set_effectively_dead(true);

        assert!(!filter.allow(&object));

        OBJECT_REGISTRY.unregister_object(96_001);
    }

    #[test]
    fn garrisonable_filter_uses_contain_interface_not_structure_kind() {
        let object = structure_object();

        assert!(!PartitionFilterGarrisonable::new(true).allow(&object));
        assert!(PartitionFilterGarrisonable::new(false).allow(&object));

        attach_garrison_contain(&object);

        assert!(PartitionFilterGarrisonable::new(true).allow(&object));
        assert!(!PartitionFilterGarrisonable::new(false).allow(&object));
    }

    #[test]
    fn garrisonable_by_player_rejects_when_player_is_missing() {
        let object = structure_object();
        attach_garrison_contain(&object);

        let filter = PartitionFilterGarrisonableByPlayer::new(
            PlayerId(u8::MAX),
            true,
            CommandSourceType::FromPlayer,
        );

        assert!(!filter.allow(&object));
    }

    #[test]
    fn line_of_sight_filter_rejects_missing_source() {
        OBJECT_REGISTRY.clear();
        let target = structure_object();
        let filter = PartitionFilterLineOfSight::new(93_001);

        assert!(!filter.allow(&target));
    }

    #[test]
    fn player_affiliation_uses_player_team_relationships() {
        let player0 = Arc::new(RwLock::new(Player::new(0)));
        let player1 = Arc::new(RwLock::new(Player::new(1)));
        let mut players = crate::player::PlayerList::new();
        players.add_player(Arc::clone(&player0));
        players.add_player(Arc::clone(&player1));
        player0
            .write()
            .unwrap()
            .set_player_relationship_by_index(1, Relationship::Enemies);
        let enemy_team = team_for_player("EnemyTeam", 1, 1);
        let target = owned_filter_object(93_901, "STRUCTURE", Arc::clone(&enemy_team));
        let enemy_filter =
            PartitionFilterPlayerAffiliation::new(PlayerId(0), AFFILIATION_ALLOW_ENEMIES, true);
        let neutral_filter =
            PartitionFilterPlayerAffiliation::new(PlayerId(0), AFFILIATION_ALLOW_NEUTRAL, true);
        assert!(enemy_filter.allow_with_players(&target, &players).unwrap());
        assert!(
            !neutral_filter
                .allow_with_players(&target, &players)
                .unwrap()
        );
        let reject_enemy =
            PartitionFilterPlayerAffiliation::new(PlayerId(0), AFFILIATION_ALLOW_ENEMIES, false);
        assert!(!reject_enemy.allow_with_players(&target, &players).unwrap());
        // Another same-index roster must not alter this roster's relation.
        let mut foreign = crate::player::PlayerList::new();
        foreign.add_player(Arc::new(RwLock::new(Player::new(0))));
        foreign.add_player(Arc::new(RwLock::new(Player::new(1))));
        assert!(!enemy_filter.allow_with_players(&target, &foreign).unwrap());
        assert!(
            neutral_filter
                .allow_with_players(&target, &foreign)
                .unwrap()
        );
        assert!(enemy_filter.allow_with_players(&target, &players).unwrap());
        // CPP Player::getRelationship checks an exact team override first.
        player0
            .write()
            .unwrap()
            .set_team_relationship(&enemy_team.read().unwrap(), Relationship::Allies);
        assert!(!enemy_filter.allow_with_players(&target, &players).unwrap());
        let allies =
            PartitionFilterPlayerAffiliation::new(PlayerId(0), AFFILIATION_ALLOW_ALLIES, true);
        assert!(allies.allow_with_players(&target, &players).unwrap());
        // Own-controller fallback applies even when no relation bit is allowed.
        let own = owned_filter_object(93_902, "STRUCTURE", team_for_player("OwnTeam", 2, 0));
        assert!(
            PartitionFilterPlayerAffiliation::new(PlayerId(0), 0, true)
                .allow_with_players(&own, &players)
                .unwrap()
        );
        assert!(
            !PartitionFilterPlayerAffiliation::new(PlayerId(0), 0, false)
                .allow_with_players(&own, &players)
                .unwrap()
        );
    }

    #[test]
    fn reject_behind_uses_transform_x_vector() {
        if !isolated_filter_case(concat!(
            module_path!(),
            "::reject_behind_uses_transform_x_vector"
        )) {
            return;
        }
        OBJECT_REGISTRY.clear();

        let team = team_for_player("SourceTeam", 20, 0);
        let source = registered_object_with_kind_of(92_001, "STRUCTURE", team);
        {
            let mut source_guard = source.write().expect("source write lock");
            source_guard
                .set_position(&crate::common::Coord3D::new(0.0, 0.0, 0.0))
                .expect("set source position");
            source_guard
                .set_orientation(std::f32::consts::FRAC_PI_2)
                .expect("set source orientation");
        }

        let ahead = object_with_kind_of("STRUCTURE");
        ahead
            .write()
            .expect("ahead write lock")
            .set_position(&crate::common::Coord3D::new(0.0, 10.0, 0.0))
            .expect("set ahead position");
        let behind = object_with_kind_of("STRUCTURE");
        behind
            .write()
            .expect("behind write lock")
            .set_position(&crate::common::Coord3D::new(0.0, -10.0, 0.0))
            .expect("set behind position");

        let filter =
            PartitionFilterRejectBehind::new(source.read().expect("source read lock").get_id());

        assert!(filter.allow(&ahead));
        assert!(!filter.allow(&behind));

        OBJECT_REGISTRY.unregister_object(92_001);
    }

    #[test]
    fn reject_buildings_only_accepts_enemy_fs_base_defense_for_human_sources() {
        if !isolated_filter_case(concat!(
            module_path!(),
            "::reject_buildings_only_accepts_enemy_fs_base_defense_for_human_sources"
        )) {
            return;
        }
        OBJECT_REGISTRY.clear();

        let player0 = Arc::new(RwLock::new(Player::new(0)));
        let player1 = Arc::new(RwLock::new(Player::new(1)));
        let source_team = team_for_player("SourceTeam", 10, 0);
        let enemy_team = team_for_player("EnemyTeam", 11, 1);

        player0
            .write()
            .expect("player0 write lock")
            .set_player_type(crate::player::PlayerType::Human, false);
        player0
            .write()
            .expect("player0 write lock")
            .set_default_team(Some(Arc::clone(&source_team)));
        player1
            .write()
            .expect("player1 write lock")
            .set_default_team(Some(Arc::clone(&enemy_team)));
        player0
            .write()
            .expect("player0 write lock")
            .set_player_relationship_by_index(1, Relationship::Enemies);
        reset_player_list_with_players(&[Arc::clone(&player0), Arc::clone(&player1)]);

        let source = registered_object_with_kind_of(91_001, "STRUCTURE", Arc::clone(&source_team));
        let generic_defense =
            registered_object_with_kind_of(91_002, "STRUCTURE|DEFENSE", Arc::clone(&enemy_team));
        let fs_base_defense = registered_object_with_kind_of(
            91_003,
            "STRUCTURE|FS_BASE_DEFENSE",
            Arc::clone(&enemy_team),
        );

        let garrisoned_attack_structure =
            registered_object_with_kind_of(91_004, "STRUCTURE|CAN_ATTACK", Arc::clone(&enemy_team));
        attach_garrison_contain(&garrisoned_attack_structure);

        let filter =
            PartitionFilterRejectBuildings::new(source.read().expect("source read lock").get_id());

        assert!(!filter.allow(&generic_defense));
        assert!(filter.allow(&fs_base_defense));
        assert!(filter.allow(&garrisoned_attack_structure));

        OBJECT_REGISTRY.unregister_object(91_001);
        OBJECT_REGISTRY.unregister_object(91_002);
        OBJECT_REGISTRY.unregister_object(91_003);
        OBJECT_REGISTRY.unregister_object(91_004);
    }

    #[test]
    fn reject_buildings_computer_sources_acquire_plain_enemy_structures() {
        if !isolated_filter_case(concat!(
            module_path!(),
            "::reject_buildings_computer_sources_acquire_plain_enemy_structures"
        )) {
            return;
        }
        OBJECT_REGISTRY.clear();

        let player0 = Arc::new(RwLock::new(Player::new(0)));
        let player1 = Arc::new(RwLock::new(Player::new(1)));
        let player2 = Arc::new(RwLock::new(Player::new(2)));
        let source_team = team_for_player("ComputerSourceTeam", 12, 0);
        let enemy_team = team_for_player("ComputerEnemyTeam", 13, 1);
        let neutral_team = team_for_player("NeutralTeam", 14, 2);

        player0
            .write()
            .expect("player0 write lock")
            .set_player_type(crate::player::PlayerType::Computer, false);
        player0
            .write()
            .expect("player0 write lock")
            .set_default_team(Some(Arc::clone(&source_team)));
        player1
            .write()
            .expect("player1 write lock")
            .set_default_team(Some(Arc::clone(&enemy_team)));
        player0
            .write()
            .expect("player0 write lock")
            .set_player_relationship_by_index(1, Relationship::Enemies);
        player2
            .write()
            .expect("player2 write lock")
            .set_default_team(Some(Arc::clone(&neutral_team)));
        reset_player_list_with_players(&[
            Arc::clone(&player0),
            Arc::clone(&player1),
            Arc::clone(&player2),
        ]);

        let source = registered_object_with_kind_of(91_101, "INFANTRY", Arc::clone(&source_team));
        let plain_enemy_structure =
            registered_object_with_kind_of(91_102, "STRUCTURE", Arc::clone(&enemy_team));
        let unaffiliated_structure =
            registered_object_with_kind_of(91_103, "STRUCTURE", Arc::clone(&neutral_team));

        let filter =
            PartitionFilterRejectBuildings::new(source.read().expect("source read lock").get_id());

        assert!(filter.allow(&plain_enemy_structure));
        assert!(!filter.allow(&unaffiliated_structure));

        OBJECT_REGISTRY.unregister_object(91_101);
        OBJECT_REGISTRY.unregister_object(91_102);
        OBJECT_REGISTRY.unregister_object(91_103);
    }

    fn owned_filter_object(
        id: crate::common::ObjectID,
        kind_of: &str,
        team: Arc<RwLock<Team>>,
    ) -> Arc<RwLock<Object>> {
        let mut template = DefaultThingTemplate::new(format!("OwnedFilter{id}"));
        template
            .parse_object_fields_from_ini(&HashMap::from([(
                "KindOf".to_string(),
                kind_of.to_string(),
            )]))
            .expect("valid template fixture");
        Object::new_unpublished_preparing_ai(
            Arc::new(template),
            id,
            ObjectStatusMaskType::none(),
            Some(team),
            false,
            None,
            None,
        )
        .unwrap()
    }

    #[test]
    fn stealthed_disguiser_without_disguise_module_is_not_hidden() {
        let team = team_for_player("SourceTeam", 30, 0);
        let source = owned_filter_object(93_101, "STRUCTURE", Arc::clone(&team));
        let target = owned_filter_object(93_102, "DISGUISER", team);
        target.write().unwrap().set_status(
            ObjectStatusMaskType::STEALTHED | ObjectStatusMaskType::DISGUISED,
            true,
        );
        assert!(!partition_target_is_hidden(
            &source.read().unwrap(),
            &target.read().unwrap(),
            &|_| None,
            &|_| None,
        ).unwrap());
    }

    #[test]
    fn stealthed_container_hides_enemy_undetected_passengers() {
        let player0 = Arc::new(RwLock::new(Player::new(0)));
        let player1 = Arc::new(RwLock::new(Player::new(1)));
        let source_team = team_for_player("SourceTeam", 31, 0);
        let enemy_team = team_for_player("EnemyTeam", 32, 1);
        player0
            .write()
            .unwrap()
            .set_default_team(Some(Arc::clone(&source_team)));
        player1
            .write()
            .unwrap()
            .set_default_team(Some(Arc::clone(&enemy_team)));
        player0
            .write()
            .unwrap()
            .set_player_relationship_by_index(1, Relationship::Enemies);
        let mut players = crate::player::PlayerList::new();
        players.add_player(Arc::clone(&player0));
        players.add_player(Arc::clone(&player1));
        let source = owned_filter_object(93_201, "STRUCTURE", Arc::clone(&source_team));
        let container = owned_filter_object(93_202, "STRUCTURE", Arc::clone(&enemy_team));
        let passenger = owned_filter_object(93_203, "INFANTRY", Arc::clone(&enemy_team));
        passenger
            .write()
            .unwrap()
            .set_status(ObjectStatusMaskType::STEALTHED, true);
        let second_passenger = owned_filter_object(93_204, "INFANTRY", Arc::clone(&enemy_team));
        second_passenger.write().unwrap().set_status(
            ObjectStatusMaskType::STEALTHED | ObjectStatusMaskType::DETECTED,
            true,
        );
        let contain: Arc<Mutex<dyn ContainModuleInterface>> =
            Arc::new(Mutex::new(TestStealthContain {
                contained: vec![93_203],
                apparent_player: Arc::clone(&player1),
                stealth_units: 1,
            }));
        container.write().unwrap().set_contain(Some(contain));
        let objects = HashMap::from([
            (93_201, Arc::clone(&source)),
            (93_202, Arc::clone(&container)),
            (93_203, Arc::clone(&passenger)),
            (93_204, Arc::clone(&second_passenger)),
        ]);
        let lookup = |id| objects.get(&id).cloned();
        let source_guard = source.read().unwrap();
        let hidden = || {
            partition_target_is_hidden(
                &source_guard,
                &container.read().unwrap(),
                &|id| players.get_player(id).cloned(),
                &lookup,
            ).unwrap()
        };
        assert!(hidden());
        let ordered_contain: Arc<Mutex<dyn ContainModuleInterface>> =
            Arc::new(Mutex::new(TestStealthContain {
                contained: vec![93_203, 93_204],
                apparent_player: Arc::clone(&player1),
                stealth_units: 2,
            }));
        container
            .write()
            .unwrap()
            .set_contain(Some(ordered_contain));
        assert!(
            hidden(),
            "CPP inspects first passenger, not the detected second passenger"
        );
        // CPP PartitionManager.cpp5520 reads the first actual passenger's detection.
        passenger
            .write()
            .unwrap()
            .set_status(ObjectStatusMaskType::DETECTED, true);
        assert!(!hidden());
        passenger
            .write()
            .unwrap()
            .set_status(ObjectStatusMaskType::DETECTED, false);
        // CPP5527 observes the source team's override before the player's relation.
        source_team
            .write()
            .unwrap()
            .set_override_team_relationship(32, Relationship::Allies);
        assert!(!hidden());
    }

    #[test]
    fn stealthed_container_same_team_id_override_is_enemy() {
        let player0 = Arc::new(RwLock::new(Player::new(0)));
        let player1 = Arc::new(RwLock::new(Player::new(1)));
        let source_team = team_for_player("SameIdSourceTeam", 33, 0);
        let apparent_team = team_for_player("SameIdApparentTeam", 33, 1);
        player0
            .write()
            .unwrap()
            .set_default_team(Some(Arc::clone(&source_team)));
        player1
            .write()
            .unwrap()
            .set_default_team(Some(Arc::clone(&apparent_team)));
        source_team
            .write()
            .unwrap()
            .set_override_team_relationship(33, Relationship::Enemies);
        let mut players = crate::player::PlayerList::new();
        players.add_player(Arc::clone(&player0));
        players.add_player(Arc::clone(&player1));

        let source = owned_filter_object(93_301, "STRUCTURE", Arc::clone(&source_team));
        let container = owned_filter_object(93_302, "STRUCTURE", Arc::clone(&apparent_team));
        let passenger = owned_filter_object(93_303, "INFANTRY", Arc::clone(&apparent_team));
        passenger
            .write()
            .unwrap()
            .set_status(ObjectStatusMaskType::STEALTHED, true);
        let contain: Arc<Mutex<dyn ContainModuleInterface>> =
            Arc::new(Mutex::new(TestStealthContain {
                contained: vec![93_303],
                apparent_player: Arc::clone(&player1),
                stealth_units: 1,
            }));
        container.write().unwrap().set_contain(Some(contain));
        let objects = HashMap::from([(93_303, Arc::clone(&passenger))]);

        assert!(partition_target_is_hidden(
            &source.read().unwrap(),
            &container.read().unwrap(),
            &|id| players.get_player(id).cloned(),
            &|id| objects.get(&id).cloned(),
        ).unwrap());
    }
}
