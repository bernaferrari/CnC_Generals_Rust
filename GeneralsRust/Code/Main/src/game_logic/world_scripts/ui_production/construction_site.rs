//! Construction-site occupant clearing, terrain flattening, shroud, and clear-path checks.
#![allow(unused_imports, non_snake_case)]
use super::*;
use super::build_prerequisites::{leftover_has_ai_update, leftover_kindof_bits};
use super::placement_geometry::{placement_plane_angle, xy_shapes_collide};

impl GameLogic {
    /// C++ BuildAssistant::moveObjectsForConstruction (BuildAssistant.cpp:1392-1470).
    /// Candidate set = iteratePotentialCollisions(pos, gi, angle) — filtered by
    /// PartitionFilterWouldCollide (PartitionManager.cpp:3619-3622), the SAME
    /// shape-exact wouldCollide test isLocationClearOfObjects uses, NOT a
    /// radius-sum circle. Query geometry: authored BOX, else BOX(major, major)
    /// (BuildAssistant.cpp:1397-1401). FALSE when a shape-overlapping occupant
    /// is an enemy or has no AI; neutral/allied AI occupants are shoved aside.
    /// Mines, inert, removable, and ALWAYS_SELECTABLE occupants are skipped.
    pub(crate) fn move_objects_for_construction(
        &mut self,
        template_name: &str,
        location: glam::Vec3,
        orientation: f32,
        builder_id: Option<ObjectId>,
    ) -> bool {
        self.move_objects_for_construction_with_effects(
            template_name,
            location,
            orientation,
            builder_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn move_objects_for_construction_with_effects(
        &mut self,
        template_name: &str,
        location: glam::Vec3,
        orientation: f32,
        builder_id: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        self.move_objects_for_construction_with_candidates_with_effects(
            template_name,
            location,
            orientation,
            builder_id,
            None,
            effects,
        )
    }

    /// A synchronous LINEBUILD may restrict collision candidates to the owned
    /// objects admitted before its first tile. C++ freshly created objects have
    /// dirty partition information but no collision cells until the next
    /// PartitionManager update. None retains ordinary construction behavior.
    /// Membership filters the existing visitation order; it never reorders or
    /// removes live objects and is not an alternate object registry.
    pub(crate) fn move_objects_for_construction_with_candidates(
        &mut self,
        template_name: &str,
        location: glam::Vec3,
        orientation: f32,
        builder_id: Option<ObjectId>,
        eligible_candidates: Option<&std::collections::HashSet<ObjectId>>,
    ) -> bool {
        self.move_objects_for_construction_with_candidates_with_effects(
            template_name,
            location,
            orientation,
            builder_id,
            eligible_candidates,
            &mut Default::default(),
        )
    }

    pub(crate) fn move_objects_for_construction_with_candidates_with_effects(
        &mut self,
        template_name: &str,
        location: glam::Vec3,
        orientation: f32,
        builder_id: Option<ObjectId>,
        eligible_candidates: Option<&std::collections::HashSet<ObjectId>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use game_engine::common::system::kind_of::KindOfMask;
        let builder = builder_id.and_then(|id| self.objects.get(&id)).cloned();
        let player_id = builder.as_ref().and_then(|b| b.owner_player_id);
        // C++ BuildAssistant.cpp:1397-1401 query geometry.
        let (q_major, q_minor, q_is_box) = self.structure_place_footprint(template_name);
        let query_shape = PlacementShape {
            x: location.x,
            z: location.z,
            y: location.y,
            // C++ BuildAssistant.cpp:1397-1401: the authored box keeps its
            // height; any other geometry becomes a ten-unit tall square.
            height: if q_is_box {
                self.structure_place_max_height_above(template_name)
            } else {
                10.0
            },
            angle: orientation,
            geom_type: crate::game_logic::HostGeometryType::Box,
            major: q_major.max(1.0),
            minor: if q_is_box {
                q_minor.max(1.0)
            } else {
                q_major.max(1.0)
            },
        };
        // C++ BuildAssistant.cpp:1409-1410 scoot distance.
        let aside_r =
            (query_shape.major * query_shape.major + query_shape.minor * query_shape.minor).sqrt()
                * 1.4;
        let mut any_unmovables = false;
        let mut to_move: Vec<(ObjectId, glam::Vec3)> = Vec::new();
        for (id, obj) in self.objects.registered() {
            if eligible_candidates.is_some_and(|candidates| !candidates.contains(id)) {
                continue;
            }
            if builder_id == Some(*id) || !obj.is_alive() {
                continue;
            }
            let leftover = leftover_kindof_bits(&obj.template_name);
            if obj.is_kind_of(KindOf::Mine)
                || obj.is_kind_of(KindOf::Inert)
                || leftover & (KindOfMask::MINE.bits() | KindOfMask::INERT.bits()) != 0
            {
                continue;
            }
            if obj.is_kind_of(KindOf::AlwaysSelectable)
                || leftover & KindOfMask::ALWAYS_SELECTABLE.bits() != 0
                || self.occupant_is_removable_for_construction(obj)
            {
                continue;
            }
            let p = obj.get_position();
            let r = Self::structure_place_radius(obj);
            // C++ PartitionFilterWouldCollide shape-exact candidate test
            // (PartitionManager.cpp:3619-3622): objects whose authored shape
            // misses the pad shape are never candidates. The old radius-sum
            // circle flagged authored-shape neutral props that legally miss
            // the pad and aborted the whole placement.
            let obj_shape = if (*obj.geometry_info()).authored {
                let geometry = &(*obj.geometry_info());
                PlacementShape {
                    x: p.x,
                    z: p.z,
                    y: p.y,
                    height: geometry.max_height_above_position(),
                    angle: obj.get_orientation(),
                    geom_type: geometry.geom_type,
                    major: geometry.major_radius.max(1.0),
                    minor: geometry.minor_radius.max(1.0),
                }
            } else {
                PlacementShape {
                    x: p.x,
                    z: p.z,
                    y: p.y,
                    // Residual: the fallback cylinder's vertical extent is
                    // its radius.
                    height: r,
                    angle: obj.get_orientation(),
                    geom_type: crate::game_logic::HostGeometryType::Cylinder,
                    major: r,
                    minor: r,
                }
            };
            if !xy_shapes_collide(&query_shape, &obj_shape) {
                continue;
            }
            let dx = p.x - location.x;
            let dz = p.z - location.z;
            // Leftover `object_relationship_enemy` — C++ ENEMIES are unmovable.
            let enemy = if let Some(b) = &builder {
                self.object_relationship(b, obj) == game_engine::common::game_common::Relationship::Enemies
            } else if let Some(pid) = player_id {
                obj.owner_player_id.is_some_and(|oid| {
                    self.player_relationship(pid, oid) == game_engine::common::game_common::Relationship::Enemies
                })
            } else {
                false
            };
            if enemy {
                any_unmovables = true;
                continue;
            }
            // Leftover `move_object_aside`: C++ getAIUpdateInterface().
            // Live `is_mobile` is the host stand-in for getAI() (physics.rs).
            if leftover_has_ai_update(&obj.template_name).unwrap_or(false) || obj.is_mobile() {
                let dir = if dx * dx + dz * dz < 0.01 {
                    glam::Vec3::new(1.0, 0.0, 0.0)
                } else {
                    glam::Vec3::new(dx, 0.0, dz).normalize_or_zero()
                };
                to_move.push((*id, location + dir * aside_r.max(q_major + r + 8.0)));
            } else {
                any_unmovables = true;
            }
        }
        for (id, dest) in to_move {
            if let Some(obj) = self.objects.get_mut(&id) {
                obj.set_destination_with_operation(
                    dest,
                    &mut self.movement_events.writer(self.frame),
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    self.frame,
                    &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                );
            }
        }
        // C++ placement commit ends the preview session and its bibs
        // (InGameUI::destroyPlacementIcons removeAllBibs on placement end).
        let moved = !any_unmovables;
        if moved {
            self.clear_placement_highlight_bibs_with_effects(effects);
        }
        moved
    }

    /// C++ Player::getPlayerType()==PLAYER_HUMAN on this match's controller.
    /// Local presentation selection is independent of human/computer policy.
    pub(crate) fn player_is_human(&self, player_id: u32) -> bool {
        self.players
            .get(&player_id)
            .is_some_and(|player| player.is_human)
    }

    /// C++ BuildAssistant::isRemovableForConstruction.
    fn occupant_is_removable_for_construction(&self, obj: &Object) -> bool {
        use game_engine::common::system::kind_of::KindOfMask;
        if obj.is_kind_of(KindOf::Inert) {
            return false;
        }
        let leftover = leftover_kindof_bits(&obj.template_name);
        if leftover & KindOfMask::INERT.bits() != 0 {
            return false;
        }
        if obj.is_kind_of(KindOf::Shrubbery) || obj.is_kind_of(KindOf::ClearedByBuild) {
            return true;
        }
        if leftover & (KindOfMask::SHRUBBERY.bits() | KindOfMask::CLEARED_BY_BUILD.bits()) != 0 {
            return true;
        }
        obj.status.effectively_dead
    }

    /// C++ TerrainLogic::flattenTerrain + getGroundHeight Z snap (shared by
    /// DozerAIUpdate::build and OCL LIKE_EXISTING structure placement).
    pub(in super::super::super) fn flatten_and_snap_structure_terrain(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let Some(obj) = self.objects.get(&id) else {
            return false;
        };
        let pos = obj.get_position();
        let angle = obj.get_orientation();
        let geom = (*obj.geometry_info());
        let radius = Self::structure_place_radius(obj).max(1.0);
        // C++ flattenTerrain returns immediately for GeometryIsSmall.
        let skip_flatten = geom.authored && geom.is_small;
        let mut accepted_height = |change| {
            if let Some(receiver) = effects.terrain.as_mut() {
                receiver.accepted_height(change);
            }
        };
        let snapped_height = {
            let mut terrain = write_or_recover(self.world_services.terrain());
            if terrain.has_height_map() {
                if !skip_flatten {
                    if geom.authored
                        && matches!(geom.geom_type, crate::game_logic::HostGeometryType::Box)
                    {
                        if let Err(error) = terrain.flatten_terrain_box_at_with_effects(
                            pos.x,
                            pos.z,
                            placement_plane_angle(angle),
                            geom.major_radius,
                            geom.minor_radius,
                            &mut accepted_height,
                        ) {
                            log::warn!("construction terrain flatten rejected: {error}");
                        }
                    } else if geom.authored {
                        if let Err(error) = terrain.flatten_terrain_at_with_effects(
                            pos.x,
                            pos.z,
                            geom.major_radius,
                            &mut accepted_height,
                        ) {
                            log::warn!("construction terrain flatten rejected: {error}");
                        }
                    } else {
                        if let Err(error) = terrain.flatten_terrain_at_with_effects(
                            pos.x,
                            pos.z,
                            radius,
                            &mut accepted_height,
                        ) {
                            log::warn!("construction terrain flatten rejected: {error}");
                        }
                    }
                }
                Some(terrain.get_ground_height(pos.x, pos.z, None))
            } else {
                None
            }
        };
        // Release the terrain loan before object callbacks and mine effects.
        // Source order remains flatten -> snap -> pathfinder admission.
        if let Some(h) = snapped_height.or_else(|| self.terrain_height_at(pos)) {
            return self.set_owned_object_position_with_effects(
                id,
                glam::Vec3::new(pos.x, h, pos.z),
                self.frame,
                effects,
            );
        }
        true
    }

    /// C++ DozerAIUpdate.cpp:1692-1696 flattenTerrain + getGroundHeight Z snap.
    /// C++ `TerrainLogic::flattenTerrain` uses GEOMETRY_BOX two-triangle coverage
    /// (TerrainLogic.cpp:2620-2746); cylinder/sphere uses majorRadius disk.
    pub(in super::super::super) fn flatten_and_snap_construction(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if !self.flatten_and_snap_structure_terrain(id, effects) {
            return;
        }
        self.sweep_under_construction_footprint_mines_with_effects(id, effects);
    }

    /// C++ AIUpdateInterface::isQuickPathAvailable residual (simplified host pathfind).
    ///
    /// An absent or immobile builder needs no route. Other builders must
    /// have a movement interface and a reachable destination.
    pub fn builder_has_clear_path_to(&self, builder_id: ObjectId, goal: glam::Vec3) -> bool {
        let Some(builder) = self.objects.get(&builder_id) else {
            return true;
        };
        if !builder.is_alive() {
            return false;
        }
        if builder.is_kind_of(KindOf::Immobile) {
            return true;
        }
        if !builder.has_ai_update_interface() {
            return false;
        }
        let start = builder.get_position();
        // C++ BuildAssistant.cpp:987 calls ai->isQuickPathAvailable —
        // AIUpdate.cpp:2080-2091 → Pathfinder::clientSafeQuickDoesPathExistForUI
        // (AIPathfind.cpp:8055-8103): terrain-zone compare that explicitly does
        // NOT take structures into account (:8079-8081) and fail-opens TRUE on
        // UNINITIALIZED zones (:8073-8078). The structure-aware
        // clientSafeQuickDoesPathExist (AIPathfind.cpp:7997-8046) is the
        // AIPlayer.cpp:596 dozer teleport-check site, NOT the build gate —
        // using it here walled the pad scan behind the base's own
        // Structure-kindof ring (LBC_NO_CLEAR_PATH at every out-of-pocket pad).
        self.quick_path_available_residual(start, goal)
    }

    /// C++ Pathfinder::clientSafeQuickDoesPathExistForUI residual.
    pub(in super::super::super) fn quick_path_available_residual(
        &self,
        start: glam::Vec3,
        goal: glam::Vec3,
    ) -> bool {
        self.pathfinding_system
            .grid
            .quick_path_exists_for_ui(start, goal)
    }

    /// C++ PartitionManager::getShroudStatusForPlayer == CELLSHROUD_CLEAR residual.
    ///
    /// Fail-open when shroud grid is not initialized (synthetic/host tests).
    pub fn is_build_location_shroud_clear(&self, player_id: u32, position: glam::Vec3) -> bool {
        use glam::Vec3 as Coord3D;
        use gamelogic::system::shroud_manager::{ShroudState, get_shroud_manager};
        let shroud_manager = self.world_services.shroud();
        let Ok(shroud) = shroud_manager.lock() else {
            return true;
        };
        if !shroud.has_shroud_grid() {
            return true;
        }
        // Match host vision residual Coord3D axis order (x, z, y).
        let coord = Coord3D::new(position.x, position.z, position.y);
        matches!(
            shroud.get_shroud_state(player_id, &coord),
            ShroudState::Visible
        )
    }

    /// True when residual LegalBuildCode is LBC_OK.
    pub fn is_location_legal_to_build(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
    ) -> bool {
        self.is_location_legal_to_build_with_effects(
            team,
            position,
            template_name,
            &mut Default::default(),
        )
    }

    pub(crate) fn is_location_legal_to_build_with_effects(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        self.is_location_legal_to_build_for_builder_with_effects(
            team,
            position,
            template_name,
            None,
            effects,
        )
    }

    /// Confirm placement using the caller's explicit footprint orientation.
    pub(crate) fn is_location_legal_to_build_at_angle_for_builder(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        orientation: f32,
        builder_id: Option<ObjectId>,
    ) -> bool {
        self.is_location_legal_to_build_at_angle_for_builder_with_effects(
            team,
            position,
            template_name,
            orientation,
            builder_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn is_location_legal_to_build_at_angle_for_builder_with_effects(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        orientation: f32,
        builder_id: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_production_buildable_command_residual::{
            LBC_OK, LOCAL_LEGAL_FAIL_STEALTHED_WITHOUT_FEEDBACK, LOCAL_LEGAL_IGNORE_STEALTHED,
        };
        self.legal_build_code_at_angle_for_builder_ex_with_effects(
            team,
            position,
            template_name,
            orientation,
            builder_id,
            LOCAL_LEGAL_IGNORE_STEALTHED | LOCAL_LEGAL_FAIL_STEALTHED_WITHOUT_FEEDBACK,
            effects,
        ) == LBC_OK
    }

    pub fn is_location_legal_to_build_for_builder(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        builder_id: Option<ObjectId>,
    ) -> bool {
        self.is_location_legal_to_build_for_builder_with_effects(
            team,
            position,
            template_name,
            builder_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn is_location_legal_to_build_for_builder_with_effects(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        builder_id: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_production_buildable_command_residual::LBC_OK;
        self.legal_build_code_at_for_builder_with_effects(
            team,
            position,
            template_name,
            builder_id,
            effects,
        ) == LBC_OK
    }
}
