//! Host objects `impl GameLogic` — `object_queries`.
//! find_object, players, session queries. Child of `world_objects` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use super::super::*;

use crate::{read_factory_without_flushing, read_or_recover};

impl GameLogic {
    /// Resolve a missing transitional name through this world's TeamFactory.
    /// An existing identity always wins, even when its Team has since gone.
    pub(crate) fn team_id_for_relationship(
        factory: &gamelogic::team::TeamFactoryHandle,
        identity: Option<u32>,
        name: &str,
    ) -> Option<u32> {
        identity.or_else(|| {
            if name.is_empty() {
                return None;
            }
            read_factory_without_flushing(factory, |factory| {
                factory
                    .instances()
                    .first_for_prototype(name)
                    .map(|team| read_or_recover(&team).get_id())
            })
        })
    }

    /// Build the immutable translator pick view from this world's canonical
    /// Object-list order. The snapshot carries only facts; HostObjectStore
    /// remains the sole mutable gameplay-object owner.
    pub fn translator_pick_object_view(
        &self,
    ) -> game_engine::common::message_stream::TranslatorPickObjectView {
        use game_engine::common::message_stream::{
            TranslatorPickObjectFact, TranslatorPickObjectView,
        };
        use generals_sim::object::ObjectShroudStatus;

        let local_player = self.local_player_id();
        let camera = &self.view.session_view.camera;
        let mut facts = Vec::with_capacity(self.objects.registered_len());
        let shroud = self.services.world_services.shroud().lock().ok();
        for (id, object) in self.objects.registered() {
            let position = object.get_position();
            let locally_controlled = local_player
                .is_some_and(|player| object.owner_player_id == Some(player));
            let hidden_for_local_player = !object.get_template().vision.always_visible
                && local_player
                    .and_then(|player| shroud.as_ref()?.get_host_object_shroud_status(player, id.0))
                    .is_some_and(|status| match status {
                        ObjectShroudStatus::Fogged => !locally_controlled,
                        ObjectShroudStatus::Shrouded | ObjectShroudStatus::InvalidButPreviousValid => true,
                        _ => false,
                    });
            facts.push(TranslatorPickObjectFact {
                object_id: id.0,
                position: [position.x, position.y, position.z],
                locally_controlled,
                selectable: object.transit.contained_by.is_none()
                    && object.is_selectable()
                    && object.core.selectable,
                force_attackable: object.is_kind_of(KindOf::ForceAttackable),
                mine: object.is_kind_of(KindOf::Mine),
                shrubbery: object.is_kind_of(KindOf::Shrubbery),
                destroyed: object.status.destroyed,
                effectively_dead: object.status.effectively_dead,
                unselectable: object.status.unselectable,
                masked: object.status.masked,
                hidden_for_local_player,
                structure: object.is_kind_of(KindOf::Structure),
                garrisonable: object.is_garrison_contain(),
                crate_object: object.is_kind_of(KindOf::Crate),
                always_selectable: object.is_kind_of(KindOf::AlwaysSelectable),
                infantry: object.is_kind_of(KindOf::Infantry),
                vehicle: object.is_kind_of(KindOf::Vehicle),
                aircraft: object.is_kind_of(KindOf::Aircraft),
                template_name: object.identity.template_name.clone(),
                contained: object.transit.contained_by.is_some(),
                off_map: object.status.off_map,
                car_bomb: object.status.is_carbomb,
            });
        }
        TranslatorPickObjectView {
            local_player_index: local_player.map_or(-1, |player| player as i32),
            objects: facts,
            native_drawables: Vec::new(),
            camera: Some(camera.screen_projection()),
        }
    }
}

/// C++ `SpecialPowerStore::canUseSpecialPower` (`SpecialPower.cpp:308`)
/// requires `Object::getSpecialPowerModule`. Frenzy/CashHack and every other
/// command fail closed without an authored module on the firing object.
/// Capture / Hacker-disable live residuals store that module outside
/// `special_power_modules` and still count as present.
///
/// A per-object cooldown entry for this power is equivalent C++
/// `SpecialPowerModule` evidence: the countdown only exists because a live
/// module (or its host residual bind) was armed. `SpecialPowerModule::isReady`
/// reads the timer, not the parsed INI record, so cooldown-tracked objects
/// without a parsed module record still carry the module.
fn object_has_special_power_module(
    obj: &Object,
    power: &crate::command_system::SpecialPowerType,
) -> bool {
    if obj
        .thing()
        .template
        .special_power_module_for_command(power)
        .is_some()
    {
        return true;
    }
    if obj
        .thing()
        .template
        .capture.power
        .special_power_type()
        .as_ref()
        == Some(power)
    {
        return true;
    }
    matches!(
        power,
        crate::command_system::SpecialPowerType::HackerDisableBuilding
    ) && obj.thing().template.powers.hacker_disable_building.is_some()
        // Cooldown-tracked residual evidence (see doc above).
        || obj.abilities.special_powers.cooldowns.contains_key(power)
}

/// C++ `Team::getRelationship` team/player override maps written by
/// `TEAM_SET_OVERRIDE_RELATION_TO_TEAM` / `_TO_PLAYER`.
fn owned_source_team_override(
    team_factory: &gamelogic::team::TeamFactoryHandle,
    source_team_id: Option<u32>,
    source_team_name: &str,
    target_team_id: Option<u32>,
    target_team_name: &str,
    target_owner: Option<u32>,
) -> Option<game_engine::common::game_common::Relationship> {
    if !team_factory.has_relationship_overrides() {
        return None;
    }
    // Live objects carry their exact Team IDs. Only older callers without an
    // identity may resolve by name; a missing ID must not select a peer Team.
    let (source, target) = read_factory_without_flushing(team_factory, |factory| {
        let resolve = |id: Option<u32>, name: &str| match id {
            Some(id) => factory.instances().find_by_id(id),
            None if !name.trim().is_empty() => factory.instances().first_for_prototype(name),
            None => None,
        };
        (
            resolve(source_team_id, source_team_name),
            resolve(target_team_id, target_team_name),
        )
    });
    let source = source?;
    let source_guard = read_or_recover(&source);
    if let Some(target_arc) = target {
        let relationship = if std::sync::Arc::ptr_eq(&source, &target_arc) {
            source_guard.override_relationship_with_team(&source_guard)
        } else {
            let target_guard = read_or_recover(&target_arc);
            source_guard.override_relationship_with_team(&target_guard)
        };
        if let Some(rel) = relationship {
            return Some(rel);
        }
    }
    if let Some(pid) = target_owner {
        if let Some(rel) = source_guard.override_relationship_with_player(pid as i32) {
            return Some(rel);
        }
    }
    None
}

impl GameLogic {
    #[inline]
    pub fn find_object(&self, id: ObjectId) -> Option<&Object> {
        self.host_object(id)
    }

    #[inline]
    pub fn find_object_mut(&mut self, id: ObjectId) -> Option<&mut Object> {
        self.host_object_mut(id)
    }

    /// Find the nearest supply center (refinery/supply dropzone) for a team.

    /// Whether any road leads there. Aircraft need none.
    pub(crate) fn can_get_to(&self, id: ObjectId, to: Vec3) -> bool {
        let Some(unit) = self.objects.get(&id) else { return false };
        unit.motion.locomotor.locomotor_surfaces & crate::game_logic::object::LOCO_SURFACE_AIR != 0
            || self.road_leads_to(unit.get_position(), to, unit.motion.locomotor.locomotor_surfaces)
    }

    /// Whether one can drive up to something.
    pub(crate) fn road_leads_to(&self, from: Vec3, to: Vec3, surfaces: u32) -> bool {
        !self.rules.motion_rules.enhanced() || !self.scenario.map_load.map_loaded || self.ground_beside(from, to, surfaces).is_some()
    }

    /// Ground within reach next to something, on its side of any cliff. The
    /// thing itself stands on ground nobody can drive on.
    pub(crate) fn ground_beside(&self, from: Vec3, to: Vec3, surfaces: u32) -> Option<Vec3> {
        const AROUND: [(f32, f32); 8] = [(1., 0.), (0.7, 0.7), (0., 1.), (-0.7, 0.7), (-1., 0.), (-0.7, -0.7), (0., -1.), (0.7, -0.7)];
        if self.quick_path_exists_in_world(from, to, surfaces) {
            return Some(to);
        }
        [15., 30., 50., 70.].into_iter().find_map(|far| {
            AROUND.iter().map(|(x, z)| to + Vec3::new(x * far, 0., z * far)).filter(|beside| {
                self.terrain_ground_height_at(*beside).is_some_and(|height| (height - to.y).abs() < 15.)
                    && self.quick_path_exists_in_world(from, *beside, surfaces)
            }).min_by(|a, b| a.distance_squared(from).total_cmp(&b.distance_squared(from)))
        })
    }

    /// C++ `ResourceGatheringManager::findBestSupplyWarehouse` scan cap.
    /// `max_scan` is already AI-doubled via `warehouse_scan_distance`.
    /// C++ `computeRelativeCost` returns FLT_MAX when `!isClearToApproach`.
    pub(in super::super) fn find_nearest_harvestable_supply_within(
        &mut self,
        team: Team,
        from: Vec3,
        max_scan: Option<f32>,
        query_id: ObjectId,
    ) -> Option<ObjectId> {
        let _ = team; // supplies are neutral/shared residual
        let preferred = self
            .objects
            .get(&query_id)
            .filter(|collector| collector.thing().template.docking.supply_truck_metadata.is_some())
            .and_then(|collector| collector.work.supply.preferred_dock_id);
        if let Some(preferred) = preferred
            && self.supply_warehouse_available_for(preferred, query_id)
        {
            return Some(preferred);
        }
        let supply_truck_query = self
            .objects
            .get(&query_id)
            .is_some_and(|collector| collector.thing().template.docking.supply_truck_metadata.is_some());
        // Snapshot object facts first so cancellation reconciliation can
        // mutably borrow this world without retaining an ObjectStore borrow.
        let candidates: Vec<_> = self
            .objects
            .registered()
            .filter_map(|(&id, obj)| {
                if !obj.is_alive() || obj.status.destroyed {
                    return None;
                }
                let harvestable = obj.is_kind_of(KindOf::SupplySource)
                    || obj.is_kind_of(KindOf::Harvestable)
                    || obj.is_kind_of(KindOf::Resource)
                    || obj.identity.object_type == ObjectType::Supply;
                if !harvestable {
                    return None;
                }
                if obj.warehouse_boxes() == 0
                    && (obj.is_kind_of(KindOf::SupplySource)
                        || obj.is_kind_of(KindOf::Harvestable)
                        || obj.identity.object_type == ObjectType::Supply)
                    && obj.thing().template.docking.dock_kind == DockKind::SupplyWarehouse
                {
                    return None;
                }
                Some((
                    id,
                    obj.team,
                    obj.get_position(),
                    obj.status.under_construction,
                    obj.thing().template.docking.dock_kind,
                ))
            })
            .collect();
        let candidates: Vec<_> = candidates
            .into_iter()
            .filter_map(|(id, team, position, under_construction, dock_kind)| {
                if dock_kind == DockKind::SupplyWarehouse {
                    if supply_truck_query {
                        if let Some(scan_limit) = max_scan {
                            // Keep the C++ strict comparison verbatim: NaN
                            // distances are not admitted by `distance < cap`.
                            if !(position.distance_squared(from) < scan_limit * scan_limit) {
                                return None;
                            }
                        }
                        if !self.supply_warehouse_available_for(id, query_id) {
                            return None;
                        }
                        if !self.can_get_to(query_id, position) {
                            return None;
                        }
                    } else {
                        self.sync_host_dock_queue_cancellations_for_dock(id);
                        if !self
                            .logistics.transports.host_dock_approach_queues
                            .is_clear_to_approach(id, query_id)
                        {
                            return None;
                        }
                    }
                }
                Some(
                    generals_sim::target_acquisition::AcquisitionCandidate {
                        id,
                        team,
                        position,
                        is_alive: true,
                        is_neutral: team == Team::Neutral,
                        under_construction,
                        combat_kind: true,
                        effectively_stealthed: false,
                        is_air: false,
                        eject_invulnerable: false,
                    },
                )
            })
            .collect();
        let scan = max_scan.filter(|d| *d > 0.0).unwrap_or(f32::MAX);
        generals_sim::target_acquisition::pick_nearest_target(
            ObjectId(u32::MAX),
            Team::Neutral,
            from,
            candidates,
            |_| scan,
            |_| true,
        )
        .map(|(id, _, _)| id)
    }

    pub(in super::super) fn find_nearest_supply_center(
        &mut self,
        team: Team,
        owner_player_id: Option<u32>,
        from_position: Vec3,
        query_id: ObjectId,
    ) -> Option<ObjectId> {
        let manager_ids = owner_player_id
            .and_then(|pid| self.roster.players.get(&pid))
            .map(|player| player.resource_gathering.get_supply_centers())
            .unwrap_or_default();
        let candidates: Vec<_> = self
            .objects
            .registered()
            .filter_map(|(&obj_id, obj)| {
                if obj.team != team
                    || !obj.is_alive()
                    || !obj.is_constructed()
                    || self.player_owner_for_host_object(obj) != owner_player_id
                {
                    return None;
                }
                let on_manager = manager_ids.contains(&obj_id);
                let kind_fallback = obj.thing().template.docking.dock_kind
                    == crate::game_logic::DockKind::SupplyCenter
                    || obj.is_kind_of(KindOf::SupplyCenter)
                    || obj.thing().template.modules.has_supply_center_create;
                if !manager_ids.is_empty() {
                    if !on_manager {
                        return None;
                    }
                } else if !kind_fallback {
                    return None;
                }
                Some(
                    generals_sim::target_acquisition::AcquisitionCandidate {
                        id: obj_id,
                        team: obj.team,
                        position: obj.get_position(),
                        is_alive: true,
                        is_neutral: false,
                        under_construction: false,
                        combat_kind: true,
                        effectively_stealthed: false,
                        is_air: false,
                        eject_invulnerable: false,
                    },
                )
            })
            .collect();
        // C++ computeRelativeCost rejects a supply center whose DockUpdate
        // approach vector is full before distance ordering. Reconciling queue
        // cancellations is mutable, so filter after candidate snapshotting.
        let mut clear_candidates = Vec::with_capacity(candidates.len());
        for candidate in candidates {
            let center_id = candidate.id;
            if self.supply_center_accepts_deposit(center_id, team, owner_player_id)
                && self.supply_center_clear_to_approach(center_id, query_id)
            {
                clear_candidates.push(candidate);
            }
        }
        generals_sim::target_acquisition::pick_nearest_target(
            ObjectId(u32::MAX),
            team,
            from_position,
            clear_candidates,
            |_| f32::MAX,
            |_| true,
        )
        .map(|(id, _, _)| id)
    }

    /// C++ `SupplyTruckAIUpdate::m_preferredDock` overrides the ordinary
    /// ResourceManager center search after `AIPlayer::queueSupplyTruck` issues
    /// a `CMD_FROM_PLAYER` dock order.  Keep that preference only while it is
    /// still a live, constructed friendly SupplyCenter; a destroyed or
    /// repurposed dock falls back to the normal closest-center behavior.
    pub(in super::super) fn preferred_supply_center_or_nearest(
        &mut self,
        collector_id: ObjectId,
        team: Team,
        owner_player_id: Option<u32>,
        from_position: Vec3,
    ) -> Option<ObjectId> {
        let preferred = self
            .objects
            .get(&collector_id)
            .and_then(|collector| collector.work.supply.preferred_dock_id);
        if let Some(center_id) = preferred {
            let valid_preferred_center = self
                .supply_center_accepts_deposit(center_id, team, owner_player_id)
                && self.supply_center_clear_to_approach(center_id, collector_id);
            if valid_preferred_center {
                return Some(center_id);
            }
        }

        self.find_nearest_supply_center(team, owner_player_id, from_position, collector_id)
    }

    #[inline]
    pub fn get_objects(&self) -> crate::game_logic::HostObjectRead<'_> {
        self.host_objects()
    }

    /// Partition-backed candidate ids near a world position (empty if partition cold).
    /// Callers must still apply team/alive/stealth filters — this is broadphase only.
    #[inline]
    pub fn object_ids_near(&self, position: glam::Vec3, radius: f32) -> Vec<ObjectId> {
        self.partition_manager
            .ids_in_radius(position.x, position.z, radius)
            .into_iter()
            .map(ObjectId)
            .collect()
    }

    /// Conservative candidates for a physical effect, once each in ID order.
    /// Use the latest bounds of pending movers as well as the published cells.
    /// The receiver still tests the actual distance, height and cover. A
    /// contained rider can leave the cells without invalidating the index.
    /// Fall back only before the partition has been populated.
    pub(in crate::game_logic) fn impact_candidates(
        &self,
        center: glam::Vec3,
        radius: f32,
    ) -> Vec<ObjectId> {
        let partition = &self.partition_manager;
        if partition.registered_count() == 0 {
            let mut ids: Vec<_> = self.objects.registered_keys().copied().collect();
            ids.sort_unstable();
            return ids;
        }
        let mut ids = Vec::new();
        partition.visit_distinct_sweep_candidates(center - radius, center + radius, |raw| {
            ids.push(ObjectId(raw));
        });
        let indexed = ids.len();
        ids.extend(partition.incoming_in_radius(center, radius).map(ObjectId));
        if ids.len() != indexed {
            ids.sort_unstable();
            ids.dedup();
        }
        ids
    }

    /// Get all players (for snapshot/save system)
    pub fn get_players(&self) -> &game_engine::common::fast_hash::FxHashMap<u32, Player> {
        &self.roster.players
    }

    /// Get mutable players (for snapshot restoration)
    pub(crate) fn get_players_mut(
        &mut self,
    ) -> &mut game_engine::common::fast_hash::FxHashMap<u32, Player> {
        &mut self.roster.players
    }

    /// Transfer an object to the player's default Team. As in Object::setTeam,
    /// an inactive controller redirects the object to this session's neutral
    /// player. Command authority follows the resulting `owner_player_id`.
    pub fn transfer_object_to_player(&mut self, object_id: ObjectId, player_id: u32) -> generals_sim::GameLogicResult<bool> {
        self.transfer_object_to_player_with_effects(
            object_id,
            player_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn transfer_object_to_player_with_effects(
        &mut self,
        object_id: ObjectId,
        player_id: u32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(destination) = self.host_default_team_id(player_id) else {
            return Ok(false);
        };
        self.transfer_object_to_selected_team_with_effects(
            object_id,
            player_id,
            destination,
            presentation_effects,
        )
    }

    /// Transfer through the exact Team selected by an enclosing operation.
    /// This keeps later callbacks from changing a player-wide transfer's
    /// already chosen destination by replacing that player's default Team.
    pub(in crate::game_logic) fn transfer_object_to_selected_team_with_effects(
        &mut self,
        object_id: ObjectId,
        player_id: u32,
        destination: u32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let requested_owner = self
            .team_factory
            .with_read_without_flushing(|factory| {
                factory.instances().find_by_id(destination).and_then(|team| {
                    team.read()
                        .ok()
                        .and_then(|team| team.get_controlling_player_id())
                })
            })
            .ok()
            .flatten();
        if requested_owner != Some(player_id) {
            return Ok(false);
        }
        self.inactive_controller_neutral_team(player_id)?;
        self.set_host_object_team_with_effects(object_id, destination, presentation_effects)
    }
}

mod ability_approach;
mod player_registry_and_frames;
mod relationship_and_enter_queries;
mod special_power_and_capture_queries;

#[cfg(test)]
mod sides_relationship_tests;

#[cfg(test)]
mod can_use_special_power_module_gate_tests;

#[cfg(test)]
mod human_enter_fog_gate_tests;

#[cfg(test)]
mod dock_approach_owner_tests;

#[cfg(test)]
#[path = "object_queries/script_name_owner_tests.rs"]
mod script_name_owner_tests;

#[cfg(test)]
mod receiving_player_team_relationship_owner_tests;
