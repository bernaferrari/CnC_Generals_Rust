//! Area membership, trigger transitions, perimeter distance, sighting, and bridge queries.
use super::*;

impl HostScriptExecutionDriver<'_> {
    pub(super) fn drive_team_area_membership(
        &mut self,
        team: &str,
        area: &str,
        current_player: Option<&str>,
        calling: Option<u32>,
        condition: Option<u32>,
        which_to_consider: u32,
    ) -> ScriptOwnerQuery<generals_sim::scripting::world::ScriptTeamAreaMembership> {
        let team = self
            .world
            .resolve_owned_script_team(team, calling, condition)
            .expect("owned team area query");
        let Some(area_name) = self.world.qualified_script_area(area, current_player) else {
            return ScriptOwnerQuery::Missing;
        };
        let Some((_, members)) = team else {
            return ScriptOwnerQuery::Missing;
        };
        let trigger_world = self
            .world
            .host_trigger_world
            .lock()
            .expect("owned team area polygon");
        let Some(trigger) = trigger_world.trigger_area_by_canonical_name(&area_name) else {
            return ScriptOwnerQuery::Missing;
        };

        let current_frame = self.world.frame;
        let mut host = OwnedTeamAreaHost {
            world: self.world,
            trigger_world: &trigger_world,
        };
        // C++ Object::isInside reads the tracked slot. The receiving host
        // trigger owner is projected at the early script boundary, with
        // movement updates retaining the same slot/frame semantics; the sim
        // owns the member filter and aggregation order.
        ScriptOwnerQuery::Present(evaluate_team_area_membership(
            &members,
            which_to_consider,
            &trigger,
            current_frame,
            &mut host,
        ))
    }

    pub(super) fn drive_player_outside_area_preflight(
        &mut self,
        player: &str,
        player_mask: u32,
        area: &str,
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<(u32, bool)> {
        let Some(owner) = self
            .query_condition_player_id(player, player_mask, current_player)
            .filter(|id| self.world.players.contains_key(id))
        else {
            return ScriptOwnerQuery::Missing;
        };
        let area_exists = self.world.qualified_script_area(area, current_player)
            .is_some_and(|name| self.world.has_qualified_script_area(&name));
        ScriptOwnerQuery::Present((1u32.checked_shl(owner).unwrap_or(0), area_exists))
    }

    pub(super) fn drive_player_area_value(
        &mut self,
        player: &str,
        player_mask: u32,
        area: &str,
        current_player: Option<&str>,
        query: ScriptPlayerAreaQuery<'_>,
    ) -> ScriptOwnerQuery<generals_sim::scripting::world::ScriptPlayerAreaCensus> {
        use generals_sim::scripting::world::ScriptPlayerAreaCensus;

        let resolve_player = |driver: &mut Self| {
            driver
                .query_condition_player_id(player, player_mask, current_player)
                .filter(|id| driver.world.players.contains_key(id))
        };
        let mask_for = |id| 1u32.checked_shl(id).unwrap_or(0);
        // CPP2088 resolves SIDE first for value. CPP420/513/2472 need
        // a live polygon before they can resolve SIDE.
        let value_owner = if matches!(query, ScriptPlayerAreaQuery::Value) {
            match resolve_player(self) {
                Some(owner) => Some(owner),
                None => return ScriptOwnerQuery::Present(ScriptPlayerAreaCensus::MissingPlayer),
            }
        } else {
            None
        };
        let Some(area) = self.world.qualified_script_area(area, current_player) else {
            return match value_owner {
                Some(owner) => ScriptOwnerQuery::Present(ScriptPlayerAreaCensus::MissingArea {
                    player_mask: mask_for(owner),
                }),
                None => ScriptOwnerQuery::Missing,
            };
        };
        if value_owner.is_none() && !self.world.has_qualified_script_area(&area) {
            return ScriptOwnerQuery::Missing;
        }
        let Some(owner) = value_owner.or_else(|| resolve_player(self)) else {
            return ScriptOwnerQuery::Present(ScriptPlayerAreaCensus::MissingPlayer);
        };
        let player_mask = mask_for(owner);
        let geometry = self
            .world
            .host_trigger_world
            .lock()
            .expect("owned player polygon census");
        let Some(trigger) = geometry.trigger_area_by_canonical_name(&area) else {
            return ScriptOwnerQuery::Present(ScriptPlayerAreaCensus::MissingArea { player_mask });
        };
        let mut value = 0i32;
        let mut changed = false;
        for object in self
            .world
            .host_objects()
            .registered_values()
            .filter(|object| object.owner_player_id == Some(owner))
        {
            changed |= geometry.did_enter_or_exit(object.id.0, self.world.frame);
            let position = object.get_position();
            let point = glam::IVec3::new(
                position.x as i32,
                position.z as i32,
                position.y as i32,
            );
            if !trigger.point_in_trigger_int(&point) {
                continue;
            }
            let dead = Self::status(object).effectively_dead;
            let inert = object.is_kind_of(KindOf::Inert);
            let contribution = match &query {
                ScriptPlayerAreaQuery::Templates(names) => {
                    if (!dead && !inert || object.is_kind_of(KindOf::Crate))
                        && names.contains(&object.template_name)
                    {
                        1
                    } else {
                        0
                    }
                }
                ScriptPlayerAreaQuery::Kind(kind) => {
                    let mask = crate::game_logic::host_radar_stealth_vision_residual::live_object_kind_of_cpp_mask(object.thing().template.kind_of.iter());
                    let matches = generals_sim::kind_of::classic::kind_of_indices(*kind)
                        .iter()
                        .any(|index| mask & (1u128 << index) != 0);
                    if !dead && !inert && matches { 1 } else { 0 }
                }
                ScriptPlayerAreaQuery::Units => {
                    if !dead && !inert && !object.is_kind_of(KindOf::Projectile) {
                        1
                    } else {
                        0
                    }
                }
                ScriptPlayerAreaQuery::Value => {
                    if !dead && !inert {
                        object.thing().template.build_cost.supplies as i32
                    } else {
                        0
                    }
                }
            };
            value = value.wrapping_add(contribution);
        }
        ScriptOwnerQuery::Present(ScriptPlayerAreaCensus::Measured {
            player_mask,
            value,
            membership_changed: changed,
        })
    }

    pub(super) fn drive_named_inside_area(
        &mut self,
        unit: &str,
        area: &str,
        current_player: Option<&str>,
        this_object: Option<generals_game_domain::primitives::ObjectID>,
    ) -> ScriptOwnerQuery<bool> {
        let Some(pos) = self
            .world
            .owned_named_script_object(unit, this_object.map(ObjectId))
            .and_then(|id| self.world.host_object(id))
            .map(|object| object.get_position())
        else {
            return ScriptOwnerQuery::Missing;
        };
        let Some(area) = self.world.qualified_script_area(area, current_player) else {
            return ScriptOwnerQuery::Missing;
        };
        let world = self
            .world
            .host_trigger_world
            .lock()
            .expect("owned named polygon query");
        let Some(trigger) = world.trigger_area_by_canonical_name(&area) else {
            return ScriptOwnerQuery::Missing;
        };
        // CPP current float position truncates to integer; Main is Y-up/XZ.
        // Inside deliberately includes dead/inert objects, unlike Entered.
        let point = glam::IVec3::new(pos.x as i32, pos.z as i32, pos.y as i32);
        ScriptOwnerQuery::Present(trigger.point_in_trigger_int(&point))
    }

    pub(super) fn drive_named_entered_area(
        &mut self,
        unit: &str,
        area: &str,
        current_player: Option<&str>,
        this_object: Option<generals_game_domain::primitives::ObjectID>,
    ) -> ScriptOwnerQuery<bool> {
        let Some(object) = self
            .world
            .owned_named_script_object(unit, this_object.map(ObjectId))
            .and_then(|id| self.world.host_object(id))
        else {
            return ScriptOwnerQuery::Missing;
        };
        if object.is_kind_of(KindOf::Inert) {
            return ScriptOwnerQuery::Present(false);
        }
        let id = object.id;
        let Some(area) = self.world.qualified_script_area(area, current_player) else {
            return ScriptOwnerQuery::Missing;
        };
        let world = self
            .world
            .host_trigger_world
            .lock()
            .expect("owned named polygon entry");
        let Some(trigger) = world.trigger_area_by_canonical_name(&area) else {
            return ScriptOwnerQuery::Missing;
        };
        ScriptOwnerQuery::Present(gamelogic::scripting::host_object_did_enter(
            &world,
            id.0,
            &trigger,
            self.world.frame,
        ))
    }

    pub(super) fn drive_named_exited_area(
        &mut self,
        unit: &str,
        area: &str,
        current_player: Option<&str>,
        this_object: Option<generals_game_domain::primitives::ObjectID>,
    ) -> ScriptOwnerQuery<bool> {
        let Some(id) = self
            .world
            .owned_named_script_object(unit, this_object.map(ObjectId))
            .filter(|id| self.world.host_object(*id).is_some())
        else {
            return ScriptOwnerQuery::Missing;
        };
        let Some(area) = self.world.qualified_script_area(area, current_player) else {
            return ScriptOwnerQuery::Missing;
        };
        let world = self
            .world
            .host_trigger_world
            .lock()
            .expect("owned named polygon exit");
        let Some(trigger) = world.trigger_area_by_canonical_name(&area) else {
            return ScriptOwnerQuery::Missing;
        };
        ScriptOwnerQuery::Present(gamelogic::scripting::host_object_did_exit(
            &world,
            id.0,
            &trigger,
            self.world.frame,
        ))
    }

    pub(super) fn drive_building_entered_by_player(
        &self,
        player: &str,
        building: &str,
        current_player: Option<&str>,
        this_object: Option<generals_game_domain::primitives::ObjectID>,
    ) -> ScriptOwnerQuery<bool> {
        let Some(object) = self
            .world
            .owned_named_script_object(building, this_object.map(ObjectId))
            .and_then(|id| self.world.host_object(id))
        else {
            return ScriptOwnerQuery::Missing;
        };
        if object.get_template().contain_module.kind == crate::game_logic::ContainModuleKind::None {
            return ScriptOwnerQuery::Present(false);
        }
        let Some(player_id) = self.script_player_id(player, current_player) else {
            return ScriptOwnerQuery::Missing;
        };
        ScriptOwnerQuery::Present(object.player_who_entered == Some(player_id))
    }

    pub(super) fn drive_sighting_observer(
        &self,
        unit: &str,
        this_object: Option<generals_game_domain::primitives::ObjectID>,
    ) -> ScriptOwnerQuery<u32> {
        self.world
            .owned_named_script_object(unit, this_object.map(ObjectId))
            .filter(|id| self.world.host_object(*id).is_some())
            .map_or(ScriptOwnerQuery::Missing, |id| ScriptOwnerQuery::Present(id.0))
    }

    pub(super) fn drive_any_sighted_object(
        &self,
        observer: u32,
        player: u32,
        filter: ScriptSightingFilter<'_>,
    ) -> bool {
        let Some(looker) = self.world.host_object(ObjectId(observer))
        else {
            return false;
        };
        let observer = ScriptSightingObserver {
            position: looker.get_position(),
            vision_range: looker.vision_range,
            off_map: looker.status.off_map,
        };
        // CPP filters candidate life, not the looking object's life.
        self.world.host_objects().registered_values().any(|candidate| {
            candidate.id != looker.id
                && !candidate.status.effectively_dead
                && self.is_in_script_partition(candidate)
                && filter.accepts(
                    observer,
                    ScriptSightingCandidate {
                        position: candidate.get_position(),
                        off_map: candidate.status.off_map,
                        effectively_stealthed: candidate.is_effectively_stealthed(),
                        owner: candidate.owner_player_id,
                        template: &candidate.template_name,
                    },
                    player,
                    || self.world.script_sighting_relationship(looker, candidate),
                )
        })
    }

    pub(super) fn drive_supplies_value_in_perimeter(
        &mut self,
        owner: u32,
        distance: f32,
        area: &str,
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<f32> {
        let Some(area) = self.world.qualified_script_area(area, current_player) else {
            return ScriptOwnerQuery::Missing;
        };
        let (bounds, radius) = {
            let triggers = self.world.host_trigger_world.lock().expect("owned script trigger query");
            let Some(trigger) = triggers.trigger_area_by_canonical_name(&area) else {
                return ScriptOwnerQuery::Missing;
            };
            (trigger.get_bounds(), trigger.get_radius() + distance)
        };
        let center = glam::Vec2::new(
            (bounds.lo.x + bounds.hi.x) as f32 / 2.0,
            (bounds.lo.y + bounds.hi.y) as f32 / 2.0,
        );
        let radius_squared = radius * radius;
        let price = self.world.supply_box_value() as u32;
        let max_value = self.world.host_objects().registered_values()
            .filter(|object| {
                if object.status.off_map
                    || !object.is_kind_of(KindOf::Structure)
                    || object.thing().template.dock_kind != crate::game_logic::DockKind::SupplyWarehouse
                {
                    return false;
                }
                let position = object.get_position();
                glam::Vec2::new(position.x, position.z).distance_squared(center) < radius_squared
                    && (self.world.player_owner_for_host_object(object) == Some(owner)
                        || GameLogic::object_relationship_from_owner_to_team_identity(
                            &self.world.team_factory,
                            &self.world.players,
                            Some(owner),
                            object.owner_player_id,
                            object.team_instance_id,
                            &object.team_instance_name,
                        ) == game_engine::common::game_common::Relationship::Neutral)
            })
            .map(|object| price.wrapping_mul(object.warehouse_boxes() as u32))
            .max()
            .unwrap_or(0);
        ScriptOwnerQuery::Present(max_value as f32)
    }

    pub(super) fn drive_tech_building_within_distance(
        &mut self,
        player_id: u32,
        distance: f32,
        area: &str,
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<bool> {
        use game_engine::common::game_common::Relationship;
        let Some(area) = self.world.qualified_script_area(area, current_player) else {
            return ScriptOwnerQuery::Missing;
        };
        let Some(player) = self.world.players.get(&player_id) else {
            return ScriptOwnerQuery::Missing;
        };
        let Some(trigger) = self
            .world
            .host_trigger_world
            .lock()
            .expect("owned script trigger query")
            .trigger_area_by_canonical_name(&area)
        else {
            return ScriptOwnerQuery::Missing;
        };
        // Avoid get_center_point's ambient terrain-height lookup. FROM_CENTER_2D
        // uses only the polygon bounds; get_radius preserves CPP's formula.
        let bounds = trigger.get_bounds();
        let center_x = (bounds.lo.x + bounds.hi.x) as f32 / 2.0;
        let center_z = (bounds.lo.y + bounds.hi.y) as f32 / 2.0;
        let radius = trigger.get_radius() + distance;
        let radius_sq = radius * radius;
        let found = self.world.host_objects().registered_values().any(|object| {
            let position = object.get_position();
            if !object.is_kind_of(KindOf::TechBuilding)
                || object.owner_player_id == Some(player.id)
                || position.x < self.world.world_min.x
                || position.x > self.world.world_max.x
                || position.z < self.world.world_min.z
                || position.z > self.world.world_max.z
            {
                return false;
            }
            let team = if object.team_instance_name.is_empty() {
                self.world
                    .default_host_team_instance_name(object.owner_player_id, object.team)
            } else {
                object.team_instance_name.clone()
            };
            let relationship = GameLogic::team_id_for_relationship(
                &self.world.team_factory,
                object.team_instance_id,
                &team,
            )
            .and_then(|id| player.team_relationship_override(id))
            .unwrap_or_else(|| {
                let Some(target) = object
                    .owner_player_id
                    .and_then(|id| self.world.players.get(&id))
                else {
                    return Relationship::Neutral;
                };
                // CPP Player542 reads relationships even for defeated players.
                player.map_relationship(target.id).unwrap_or_else(|| {
                    if player.alliance_team >= 0 && player.alliance_team == target.alliance_team {
                        Relationship::Allies
                    } else if player.alliance_team >= 0 && target.alliance_team >= 0 {
                        Relationship::Enemies
                    } else {
                        Relationship::Neutral
                    }
                })
            });
            if relationship == Relationship::Allies {
                return false;
            }
            let dx = position.x - center_x;
            let dz = position.z - center_z;
            dx * dx + dz * dz < radius_sq
        });
        ScriptOwnerQuery::Present(found)
    }

    pub(super) fn drive_team_area_transition(
        &mut self,
        transition: generals_sim::scripting::world::ScriptTeamAreaTransition,
        team: &str,
        area: &str,
        current_player: Option<&str>,
        calling: Option<u32>,
        condition: Option<u32>,
        surfaces_allowed: u32,
    ) -> ScriptOwnerQuery<bool> {
        let Some((team_id, members)) = self
            .world
            .resolve_owned_script_team(team, calling, condition)
            .expect("owned team trigger transition query")
        else {
            return ScriptOwnerQuery::Missing;
        };
        let Some(area_name) = self.world.qualified_script_area(area, current_player) else {
            return ScriptOwnerQuery::Missing;
        };
        let Some(team_entered_or_exited) = self.world.team_factory.team_entered_or_exited(team_id)
        else {
            return ScriptOwnerQuery::Missing;
        };
        // Drop the receiving Team read guard before querying trigger slots;
        // no TeamFactory or Team lock is nested beneath the trigger owner.
        let now = self.world.frame;
        // C++ Team::m_enteredOrExited gates the query and is cleared by the
        // existing update_team_states hook after the sides finish.
        if !team_entered_or_exited {
            return ScriptOwnerQuery::Present(false);
        }
        let trigger_world = self
            .world
            .host_trigger_world
            .lock()
            .expect("owned team trigger transitions");
        let Some(trigger) = trigger_world.trigger_area_by_canonical_name(&area_name) else {
            return ScriptOwnerQuery::Missing;
        };
        let mut host = OwnedTeamAreaHost {
            world: self.world,
            trigger_world: &trigger_world,
        };
        ScriptOwnerQuery::Present(evaluate_team_area_transition(
            transition,
            team_entered_or_exited,
            &members,
            surfaces_allowed,
            &trigger,
            now,
            &mut host,
        ))
    }

    pub(super) fn drive_bridge_damage_states_changed(&self) -> Option<bool> {
        Some(
            self.world
                .world_services
                .terrain()
                .read()
                .is_ok_and(|terrain| terrain.bridge_damage_states_changed()),
        )
    }

    pub(super) fn drive_bridge_status(
        &self,
        name: &str,
        this_object: Option<u32>,
    ) -> Option<ScriptBridgeStatus> {
        // Resolve only this world's name/ID pair. The shared named tracker may
        // contain the same ID from a foreign world and is not an owner.
        let bridge = self
            .world
            .owned_named_script_object(name, this_object.map(ObjectId))
            .filter(|id| self.world.host_object(*id).is_some())?;
        let terrain = self
            .world
            .world_services
            .terrain()
            .read()
            .ok()?;
        Some(ScriptBridgeStatus {
            broken: terrain.is_bridge_broken(bridge.0),
            repaired: terrain.is_bridge_repaired(bridge.0),
        })
    }
}
