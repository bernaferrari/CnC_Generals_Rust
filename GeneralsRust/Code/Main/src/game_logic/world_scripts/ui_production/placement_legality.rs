//! Build-location legality queries, placement highlight bibs, and terrain checks.
#![allow(unused_imports, non_snake_case)]
use super::*;
use super::placement_geometry::{
    factory_exit_shape, factory_expanded_bounds, placement_plane_angle, xy_shapes_collide,
};

/// Living things a building cannot simply replace. Mines are ignored, plants
/// are bulldozed, and inert things (radiation, pings, streams) have no body.
fn can_obstruct_building(obj: &crate::game_logic::Object) -> bool {
    obj.is_alive()
        && !obj.is_kind_of(KindOf::Mine)
        && !obj.is_kind_of(KindOf::Shrubbery)
        && !obj.is_kind_of(KindOf::ClearedByBuild)
        && !obj.is_kind_of(KindOf::Inert)
        && !obj.cleared_by_builders()
}

/// See [`GameLogic::survey_building_site`].
pub(crate) struct SiteSurvey<'a> {
    world: &'a GameLogic,
    objects: Vec<&'a crate::game_logic::Object>,
}

impl SiteSurvey<'_> {
    /// The computer answers to ground, access and room to build, not to its
    /// own fog: AIPlayer.cpp:520-523 never asks for SHROUD_REVEALED.
    pub(crate) fn legal_for_ai(
        &self,
        player_id: u32,
        position: glam::Vec3,
        template_name: &str,
        builder_id: Option<ObjectId>,
    ) -> bool {
        use crate::game_logic::host_production_buildable_command_residual::{
            LBC_OK, LOCAL_LEGAL_CLEAR_PATH, LOCAL_LEGAL_NO_OBJECT_OVERLAP, LOCAL_LEGAL_TERRAIN_RESTRICTIONS,
        };
        let Some(player) = self.world.roster.players.get(&player_id) else {
            return false;
        };
        // The building will stand on the ground there, whatever height the
        // plan was drawn at. Otherwise a plan made for a plateau would find
        // nothing in its way down in the valley.
        let position = position.with_y(self.world.terrain_ground_height_at(position).unwrap_or(position.y));
        let orientation = self
            .world
            .definitions.templates
            .get(template_name)
            .and_then(ThingTemplate::placement_preview_facts)
            .map_or(0.0, |(angle, _)| angle);
        self.world.legal_build_code_among(
            &self.objects,
            player.team,
            position,
            template_name,
            orientation,
            builder_id,
            LOCAL_LEGAL_CLEAR_PATH | LOCAL_LEGAL_TERRAIN_RESTRICTIONS | LOCAL_LEGAL_NO_OBJECT_OVERLAP,
            Some(player_id),
            &mut Default::default(),
        ) == LBC_OK
    }
}

impl GameLogic {
    /// C++ BuildAssistant::isLocationLegalToBuild (subset).
    ///
    /// Checks world bounds, living structure overlap, and for supply centers
    /// LBC_TOO_CLOSE_TO_SUPPLIES vs SUPPLY_SOURCE residual. Fail-closed vs full
    /// terrain slope / shroud graph.
    pub fn legal_build_code_at(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
    ) -> u32 {
        self.legal_build_code_at_for_builder(team, position, template_name, None)
    }

    /// C++ isLocationLegalToBuild with optional builder for CLEAR_PATH.
    /// Confirm-place: IGNORE_STEALTHED | FAIL_STEALTHED_WITHOUT_FEEDBACK.
    pub fn legal_build_code_at_for_builder(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        builder_id: Option<ObjectId>,
    ) -> u32 {
        self.legal_build_code_at_for_builder_with_effects(
            team,
            position,
            template_name,
            builder_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn legal_build_code_at_for_builder_with_effects(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        builder_id: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> u32 {
        use crate::game_logic::host_production_buildable_command_residual::{
            LOCAL_LEGAL_FAIL_STEALTHED_WITHOUT_FEEDBACK, LOCAL_LEGAL_IGNORE_STEALTHED,
        };
        self.legal_build_code_at_for_builder_ex_with_effects(
            team,
            position,
            template_name,
            builder_id,
            LOCAL_LEGAL_IGNORE_STEALTHED | LOCAL_LEGAL_FAIL_STEALTHED_WITHOUT_FEEDBACK,
            effects,
        )
    }

    pub fn legal_build_code_at_for_builder_ex(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        builder_id: Option<ObjectId>,
        options: u32,
    ) -> u32 {
        self.legal_build_code_at_for_builder_ex_with_effects(
            team,
            position,
            template_name,
            builder_id,
            options,
            &mut Default::default(),
        )
    }

    pub(crate) fn legal_build_code_at_for_builder_ex_with_effects(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        builder_id: Option<ObjectId>,
        options: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> u32 {
        // Existing angleless callers retain their authored view-angle policy.
        // Resolve it once; explicit commands bypass this compatibility route.
        let orientation = self
            .definitions.templates
            .get(template_name)
            .and_then(ThingTemplate::placement_preview_facts)
            .map(|(angle, _)| angle)
            .unwrap_or(0.0);
        self.legal_build_code_at_angle_for_builder_ex_with_effects(
            team,
            position,
            template_name,
            orientation,
            builder_id,
            options,
            effects,
        )
    }

    #[cfg(test)]
    /// C++ BuildAssistant footprint legality receives the command's facing.
    /// This is the same borrowed query used by previews and confirm placement,
    /// with explicit orientation rather than ambient placement-view discovery.
    pub(crate) fn legal_build_code_at_angle_for_builder_ex(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        orientation: f32,
        builder_id: Option<ObjectId>,
        options: u32,
    ) -> u32 {
        self.legal_build_code_at_angle_for_builder_ex_with_effects(
            team,
            position,
            template_name,
            orientation,
            builder_id,
            options,
            &mut Default::default(),
        )
    }

    pub(crate) fn legal_build_code_at_angle_for_builder_ex_with_effects(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        orientation: f32,
        builder_id: Option<ObjectId>,
        options: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> u32 {
        self.legal_build_code_at_angle_with_player(
            team,
            position,
            template_name,
            orientation,
            builder_id,
            options,
            None,
            effects,
        )
    }

    /// AIPlayer passes its own player separately from the optional builder.
    pub fn is_location_legal_to_build_for_ai(
        &self,
        player_id: u32,
        position: glam::Vec3,
        template_name: &str,
        builder_id: Option<ObjectId>,
    ) -> bool {
        self.survey_building_site(position, 0.0)
            .legal_for_ai(player_id, position, template_name, builder_id)
    }

    /// Everything that could stand in the way of a building placed within
    /// `reach` of `center`. One survey serves a whole search.
    pub(crate) fn survey_building_site(&self, center: glam::Vec3, reach: f32) -> SiteSurvey<'_> {
        // Wider than any footprint pair plus the largest supply border.
        const MARGIN: f32 = 600.0;
        let far = (reach + MARGIN).powi(2);
        SiteSurvey {
            world: self,
            objects: self
                .objects
                .registered_values()
                .filter(|o| {
                    let p = o.get_position();
                    (p.x - center.x).powi(2) + (p.z - center.z).powi(2) <= far && can_obstruct_building(o)
                })
                .collect(),
        }
    }

    pub(super) fn legal_build_code_at_angle_with_player(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        orientation: f32,
        builder_id: Option<ObjectId>,
        options: u32,
        spacing_player: Option<u32>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> u32 {
        let objects: Vec<_> = self.objects.registered_values().filter(|o| can_obstruct_building(o)).collect();
        self.legal_build_code_among(
            &objects, team, position, template_name, orientation, builder_id, options, spacing_player, effects,
        )
    }

    fn legal_build_code_among(
        &self,
        objects: &[&crate::game_logic::Object],
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        orientation: f32,
        builder_id: Option<ObjectId>,
        options: u32,
        spacing_player: Option<u32>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> u32 {
        use crate::game_logic::host_production_buildable_command_residual::{
            cell_shroud_blocks_build, legal_build_objects_in_the_way,
        };
        use crate::game_logic::host_structure_economy::SUPPLY_BUILD_BORDER;
        let (min, max) = self.world_bounds();
        // Use real map extent (no generous pad) for C++ off-map / edge residual.
        let min_x = min.x;
        let max_x = max.x;
        let min_z = min.z;
        let max_z = max.z;
        let in_bounds = position.x.is_finite()
            && position.z.is_finite()
            && position.x >= min_x
            && position.x <= max_x
            && position.z >= min_z
            && position.z <= max_z;
        let (_, extra_bib) = self.factory_exit_widths(template_name);
        let place_r = self.structure_place_radius_for_template(template_name) + extra_bib.max(0.0);
        // C++ BuildAssistant::isLocationClearOfObjects queries
        // iteratePotentialCollisions with the template geometry at the
        // placement angle (BuildAssistant.cpp:648-651), so the overlap test
        // below uses the authored footprint shape, not a center-distance sum.
        let (query_major, query_minor, query_is_box) =
            self.structure_place_footprint(template_name);
        let placement_angle = orientation;
        let query_shape = PlacementShape {
            x: position.x,
            z: position.z,
            y: position.y,
            height: self.structure_place_max_height_above(template_name),
            angle: placement_angle,
            geom_type: if query_is_box {
                crate::game_logic::HostGeometryType::Box
            } else {
                crate::game_logic::HostGeometryType::Cylinder
            },
            major: query_major,
            minor: query_minor,
        };
        use crate::game_logic::host_production_buildable_command_residual::{
            LOCAL_LEGAL_CLEAR_PATH, LOCAL_LEGAL_NO_ENEMY_OBJECT_OVERLAP,
            LOCAL_LEGAL_NO_OBJECT_OVERLAP, LOCAL_LEGAL_SHROUD_REVEALED,
            LOCAL_LEGAL_TERRAIN_RESTRICTIONS,
        };
        // Existing preview/confirm callers supply only stealth options and
        // already rely on the full checks. The ordinary AI explicitly passes
        // BuildAssistant's two source option sets.
        let explicit_checks =
            options & (LOCAL_LEGAL_NO_OBJECT_OVERLAP | LOCAL_LEGAL_NO_ENEMY_OBJECT_OVERLAP) != 0;
        let checks = |flag| !explicit_checks || options & flag != 0;
        let only_check_enemies = options == LOCAL_LEGAL_NO_ENEMY_OBJECT_OVERLAP;
        let builder = builder_id.and_then(|id| self.objects.get(&id));
        let mut blockers: Vec<(f32, f32, f32)> = Vec::new();
        let mut blocker_ids: Vec<ObjectId> = Vec::new();
        // C++ BuildAssistant.cpp:949-968: supply sources are collision-tested
        // with their exact (expanded) footprint geometry, so the shapes —
        // not center radii — are collected here.
        let mut supply_sources: Vec<PlacementShape> = Vec::new();
        let mut stealth_fail_no_bib = false;
        let mut busy_ally_in_way = false;
        let query_radius = query_shape.bounding_radius();
        for &obj in objects {
            let p = obj.get_position();
            let supply = obj.is_kind_of(KindOf::SupplySource);
            if !supply && (*obj.geometry_info()).authored {
                // Out of touch even with the widest factory apron on both sides.
                const APRONS: f32 = 200.0;
                let touch = place_r.max(query_radius) + Self::structure_place_radius(obj) + APRONS;
                if (p.x - position.x).powi(2) + (p.z - position.z).powi(2) > touch * touch { continue; }
            }
            let r = Self::structure_place_radius(obj)
                + self.factory_exit_widths(&obj.identity.template_name).1.max(0.0);
            if supply {
                let geometry = &(*obj.geometry_info());
                supply_sources.push(if geometry.authored {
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
                    let fallback = r.max(10.0);
                    PlacementShape {
                        x: p.x,
                        z: p.z,
                        y: p.y,
                        height: fallback,
                        angle: obj.get_orientation(),
                        geom_type: crate::game_logic::HostGeometryType::Cylinder,
                        major: fallback,
                        minor: fallback,
                    }
                });
            }
            // C++ BuildAssistant.cpp:642-742 isLocationClearOfObjects:
            // reject immobile, disabled, and ENEMY. Mines are ignored.
            let rel = builder
                .map(|b| self.object_relationship(b, obj))
                .unwrap_or(game_engine::common::game_common::Relationship::Neutral);
            // Patch 1.01: allied USING_ABILITY / isBusy cannot be scooted.
            if rel == game_engine::common::game_common::Relationship::Allies
                && (obj.status.using_ability
                    || matches!(
                        obj.ai_state(),
                        crate::game_logic::AIState::SpecialAbility
                            | crate::game_logic::AIState::Capturing
                    ))
            {
                let dx = p.x - position.x;
                let dz = p.z - position.z;
                let overlap = if explicit_checks {
                    xy_shapes_collide(
                        &query_shape,
                        &ordinary_build_site::placement_shape_for_object(obj),
                    )
                } else {
                    dx * dx + dz * dz < (place_r + r) * (place_r + r)
                };
                if overlap {
                    busy_ally_in_way = true;
                }
            }
            // C++ BuildAssistant.cpp:663-679 IGNORE_STEALTHED: an unseen
            // stealthed non-ally is skipped outright — unless
            // FAIL_STEALTHED_WITHOUT_FEEDBACK is set, in which case it merely
            // suppresses feedbackWithFailure and the object still has to
            // qualify as an immobile/disabled/enemy blocker whose shape
            // exactly overlaps the footprint (iteratePotentialCollisions) to
            // fail the placement.
            let mut stealth_no_feedback = false;
            if rel != game_engine::common::game_common::Relationship::Allies && obj.is_effectively_stealthed() {
                use crate::game_logic::host_production_buildable_command_residual::{
                    LOCAL_LEGAL_FAIL_STEALTHED_WITHOUT_FEEDBACK, LOCAL_LEGAL_IGNORE_STEALTHED,
                };
                if options & LOCAL_LEGAL_IGNORE_STEALTHED != 0 {
                    if options & LOCAL_LEGAL_FAIL_STEALTHED_WITHOUT_FEEDBACK != 0 {
                        stealth_no_feedback = true;
                    } else {
                        continue;
                    }
                }
            }
            // C++ BuildAssistant.cpp:704-742 isLocationClearOfObjects rejects
            // exactly KINDOF_IMMOBILE (any relationship — they cannot move out
            // of the way), isDisabled() objects, and ENEMIES. Mobile
            // allied/neutral objects (dozer standing on the pad, neutral
            // crews) are NOT hard blockers here: BuildAssistant
            // moveObjectsForConstruction shoves them at place time. The old
            // `is_kind_of(Structure)` class ringed every real-map base with
            // immovable-looking neutral tech/civilian structures and failed
            // every pad with LBC_OBJECTS_IN_THE_WAY (construct_fail_no_building).
            let immobile = obj.is_kind_of(KindOf::Immobile);
            if only_check_enemies && immobile && builder.is_some()
                && rel != game_engine::common::game_common::Relationship::Enemies
            {
                continue;
            }
            let blocks = immobile || obj.is_disabled()
                || rel == game_engine::common::game_common::Relationship::Enemies;
            if blocks {
                // C++ PartitionFilterWouldCollide::allow
                // (PartitionManager.cpp:5149-5172): an object only blocks when
                // its shape actually overlaps the template geometry at the
                // placement angle (xy_collideTest_Circle_Circle / Rect_Rect /
                // Rect_Circle), not on a center-distance radius sum. Objects
                // without authored geometry keep the port's radius residual
                // as a circle shape.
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
                        // its radius, matching the template fallback residual.
                        height: r,
                        angle: obj.get_orientation(),
                        geom_type: crate::game_logic::HostGeometryType::Cylinder,
                        major: r,
                        minor: r,
                    }
                };
                if xy_shapes_collide(&query_shape, &obj_shape) {
                    // C++ BuildAssistant.cpp:709-747: a stealthed blocker
                    // under FAIL_STEALTHED_WITHOUT_FEEDBACK still fails the
                    // placement here — on the same exact-overlap,
                    // immobile/disabled/enemy terms as any other blocker —
                    // but yields LBC_GENERIC_FAILURE with no bib feedback.
                    if stealth_no_feedback {
                        stealth_fail_no_bib = true;
                    } else {
                        blockers.push((p.x, p.z, r));
                        blocker_ids.push(obj.id);
                    }
                }
            }
        }

        // C++ runs a second nearby-structure query even when no object touches
        // the candidate footprint. Its expanded bounds and exits are distinct
        // from the ordinary obstruction query above.
        let mut factory_in_way = false;
        if !only_check_enemies {
            let (mut my_exit_width, mut my_extra) = self.factory_exit_widths(template_name);
            // BuildAssistant.cpp:762-770: only an explicitly supplied
            // skirmish-AI player expands the candidate's bounds. A builder's
            // owner alone is not enough: dozer execution passes NULL here.
            if spacing_player
                .and_then(|id| self.roster.players.get(&id))
                .is_some_and(|player| player.map_side.is_skirmish_ai)
            {
                let minimum = 3.0 * generals_sim::pathfinding::PATHFIND_CELL_SIZE_F;
                if my_extra < minimum {
                    my_extra = minimum;
                    my_exit_width = (my_exit_width - my_extra).max(0.0);
                }
            }
            let my_bounds = factory_expanded_bounds(&query_shape, my_extra, my_extra);
            let my_exit = factory_exit_shape(&query_shape, my_exit_width);
            let range = 2.0 * (query_major + query_minor);
            for &obj in objects {
                if !obj.is_kind_of(KindOf::Structure) {
                    continue;
                }
                let at = obj.get_position();
                let reach = range + Self::structure_place_radius(obj) * 1.5;
                if (at.x - position.x).powi(2) + (at.z - position.z).powi(2) > reach * reach {
                    continue;
                }
                let rel = builder
                    .map(|b| self.object_relationship(b, obj))
                    .unwrap_or(game_engine::common::game_common::Relationship::Neutral);
                if options & crate::game_logic::host_production_buildable_command_residual::LOCAL_LEGAL_IGNORE_STEALTHED != 0
                    && rel != game_engine::common::game_common::Relationship::Allies
                    && obj.is_effectively_stealthed()
                {
                    continue;
                }
                let p = obj.get_position();
                let geometry = &(*obj.geometry_info());
                let his_shape = PlacementShape {
                    x: p.x,
                    z: p.z,
                    y: p.y,
                    height: if geometry.authored {
                        geometry.max_height_above_position()
                    } else {
                        Self::structure_place_radius(obj)
                    },
                    angle: obj.get_orientation(),
                    geom_type: if geometry.authored {
                        geometry.geom_type
                    } else {
                        crate::game_logic::HostGeometryType::Cylinder
                    },
                    major: if geometry.authored {
                        geometry.major_radius.max(1.0)
                    } else {
                        Self::structure_place_radius(obj)
                    },
                    minor: if geometry.authored {
                        geometry.minor_radius.max(1.0)
                    } else {
                        Self::structure_place_radius(obj)
                    },
                };
                let dx = p.x - position.x;
                let dz = p.z - position.z;
                let radius = range + his_shape.bounding_radius();
                if dx * dx + dz * dz > radius * radius {
                    continue;
                }
                let (his_exit_width, his_extra) = self.factory_exit_widths(&obj.identity.template_name);
                // BuildAssistant.cpp:827 uses myExtraWidth for an existing box's
                // minor radius, while its major radius uses hisExtraWidth.
                let his_bounds = factory_expanded_bounds(&his_shape, his_extra, my_extra);
                let his_exit = factory_exit_shape(&his_shape, his_exit_width);
                let bounds_overlap = xy_shapes_collide(&his_bounds, &my_bounds);
                let immobile = obj.is_kind_of(KindOf::Immobile);
                let exit_overlap = immobile
                    && (my_exit
                        .as_ref()
                        .is_some_and(|exit| xy_shapes_collide(&his_bounds, exit))
                        || his_exit
                            .as_ref()
                            .is_some_and(|exit| xy_shapes_collide(exit, &my_bounds))
                        || my_exit
                            .as_ref()
                            .zip(his_exit.as_ref())
                            .is_some_and(|(mine, his)| xy_shapes_collide(his, mine)));
                if bounds_overlap || exit_overlap {
                    factory_in_way = true;
                    if !blocker_ids.contains(&obj.id) {
                        blocker_ids.push(obj.id);
                    }
                    break;
                }
            }
        }

        let in_way = busy_ally_in_way
            || factory_in_way
            || legal_build_objects_in_the_way(
                (position.x, position.z),
                place_r,
                &blockers,
            );
        if stealth_fail_no_bib {
            return crate::game_logic::host_production_buildable_command_residual::LBC_GENERIC_FAILURE;
        }
        // C++ BuildAssistant.cpp:683-688 returns OBJECTS_IN_THE_WAY for a busy
        // ally BEFORE any addFactionBib, so that case adds no bibs here either.
        // C++ parity note (W3DBibBuffer.cpp:279-285 + BuildAssistant.cpp:713):
        // the add is a per-owner UPDATE (addBib dedupes by object id) and the
        // sync inside PRUNES Object-kind bibs that are no longer current
        // blockers, so dragging the placement around cannot grow the bib set
        // unboundedly and stale highlight rectangles disappear as soon as the
        // cursor leaves the blocked spot.
        if !busy_ally_in_way {
            self.bib_blocking_objects_for_build_with_effects(position, &blocker_ids, effects);
        }
        // KINDOF_CANNOT_BUILD_NEAR_SUPPLIES bit, rather than assigning the
        // rule to every supply-looking basename. C++ BuildAssistant.cpp:944-968:
        // templates locate the CLOSEST supply source inside
        // boundingCircle + SupplyBuildBorder*2 and collide the unexpanded
        // template geometry at the placement angle against that source's
        // footprint expanded by the INI SupplyBuildBorder. Every other
        // supply source is irrelevant, and a center-distance circle test
        // cannot reproduce the rotated-box result.
        let too_close = if self
            .definitions.templates
            .get(template_name)
            .is_some_and(|template| template.is_kind_of(KindOf::CannotBuildNearSupplies))
        {
            let border = if self.scenario.map_load.map_loaded {
                self.services.world_services
                    .common()
                    .system
                    .runtime_global_data
                    .read()
                    .economy.supply_build_border
            } else {
                SUPPLY_BUILD_BORDER
            };
            if border > 0.0 {
                let range = query_shape.bounding_radius() + border * 2.0;
                // C++ getClosestObject(FROM_BOUNDINGSPHERE_2D): nearest by
                // boundary-to-boundary distance, inside the range gate.
                let closest = supply_sources
                    .iter()
                    .map(|shape| {
                        let dx = shape.x - position.x;
                        let dz = shape.z - position.z;
                        let dist =
                            (dx * dx + dz * dz).sqrt() - shape.bounding_radius();
                        (dist, shape)
                    })
                    .filter(|(dist, _)| *dist < range)
                    .min_by(|(a, _), (b, _)| {
                        a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)
                    });
                closest.is_some_and(|(_, source)| {
                    // GeometryInfo::expandFootprint grows both radii.
                    let expanded = PlacementShape {
                        x: source.x,
                        z: source.z,
                        y: source.y,
                        height: source.height,
                        angle: source.angle,
                        geom_type: source.geom_type,
                        major: source.major + border,
                        minor: source.minor + border,
                    };
                    xy_shapes_collide(&query_shape, &expanded)
                })
            } else {
                false
            }
        } else {
            false
        };
        // C++ SHROUD_REVEALED: require CELLSHROUD_CLEAR for human build.
        // When fog_of_war is off or no shroud grid is initialized, fail-open (clear).
        let shrouded = if !checks(LOCAL_LEGAL_SHROUD_REVEALED) || !self.rules.match_rules.skirmish_rules.fog_of_war {
            false
        } else {
            let player_id = builder_id
                .and_then(|id| self.objects.get(&id))
                .and_then(|builder| builder.owner_player_id)
                .or_else(|| self.unique_player_id_for_team(team))
                .unwrap_or(0);
            let clear = self.is_build_location_shroud_clear(player_id, position);
            cell_shroud_blocks_build(clear)
        };
        let no_clear = checks(LOCAL_LEGAL_CLEAR_PATH)
            && builder_id.is_some_and(|id| !self.builder_has_clear_path_to(id, position));
        use crate::game_logic::host_production_buildable_command_residual::LBC_OK;
        let preceding = crate::game_logic::host_production_buildable_command_residual::legal_build_code_from_checks_with_path(
            in_bounds, shrouded, in_way, too_close, no_clear, false, false, false,
        );
        if preceding != LBC_OK || !checks(LOCAL_LEGAL_TERRAIN_RESTRICTIONS) {
            return preceding;
        }
        self.placement_terrain_code(position, &query_shape)
    }

    pub(crate) fn bib_blocking_objects_for_build_with_effects(
        &self,
        _position: glam::Vec3,
        blocker_ids: &[ObjectId],
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(visual) = effects.terrain.as_mut() else {
            return;
        };
        {
            for id in blocker_ids {
                let Some(obj) = self.objects.get(id) else {
                    continue;
                };
                if !obj.is_alive() {
                    continue;
                }
                let p = obj.get_position();
                let angle = obj.get_orientation();
                let transform = glam::Mat4::from_translation(glam::Vec3::new(p.x, p.y, p.z))
                    * glam::Mat4::from_rotation_y(angle);
                let (major, minor, is_box) = {
                    let g = &(*obj.geometry_info());
                    if g.authored {
                        (
                            g.major_radius.max(1.0),
                            g.minor_radius.max(1.0),
                            g.minor_radius > 0.0 && (g.major_radius - g.minor_radius).abs() > 0.01,
                        )
                    } else {
                        let r = Self::structure_place_radius(obj).max(1.0);
                        (r, r, false)
                    }
                };
                visual.placement_bib(id.0, transform, major, minor, is_box);
            }
            // Bound the session: drop Object-kind bibs that were added by
            // earlier preview frames but are no longer in the blocker set.
            let owners: Vec<u32> = blocker_ids.iter().map(|id| id.0).collect();
            visual.retain_placement_bibs(&owners);
        }
    }

    pub(crate) fn clear_placement_highlight_bibs_with_effects(
        &self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if let Some(visual) = effects.terrain.as_mut() {
            visual.clear_placement_bibs();
        }
    }

    /// C++ BuildAssistant.cpp:472–523 and 1006–1042.
    fn placement_terrain_code(&self, position: glam::Vec3, shape: &PlacementShape) -> u32 {
        use crate::game_logic::host_production_buildable_command_residual::{
            LBC_NOT_FLAT_ENOUGH, LBC_OK, LBC_RESTRICTED_TERRAIN,
        };
        use crate::game_logic::host_structure_economy::{
            ALLOWED_HEIGHT_VARIATION_FOR_BUILDING, MIN_DIST_FROM_EDGE_OF_MAP_FOR_BUILD,
        };
        use game_engine::common::system::build_assistant::visit_footprint_samples;
        use generals_game_domain::terrain::MAP_XY_FACTOR;
        use generals_sim::pathfinding::{PathfindCellType, PathfindLayerEnum};

        let owner = self.services.world_services.terrain();
        let terrain = read_or_recover(owner);
        let grid = &self.pathfinding_system.grid;
        let ground = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            terrain.geometry(),
            self.scenario.map_load.map_loaded,
            self.battle.terrain.as_ref(),
            grid,
        );
        if grid.layer_for_destination(position, &ground) != PathfindLayerEnum::Ground {
            return LBC_RESTRICTED_TERRAIN;
        }

        let (min, max) = self.world_bounds();
        let (edge, allowed_variation) = if self.scenario.map_load.map_loaded {
            let data = self
                .services.world_services
                .common()
                .system
                .runtime_global_data
                .read();
            (
                data.economy.min_dist_from_edge_of_map_for_build,
                data.economy.allowed_height_variation_for_building,
            )
        } else {
            (
                MIN_DIST_FROM_EDGE_OF_MAP_FOR_BUILD,
                ALLOWED_HEIGHT_VARIATION_FOR_BUILDING,
            )
        };
        let circular = shape.geom_type != crate::game_logic::HostGeometryType::Box;
        let depth = if circular { shape.major } else { shape.minor };
        let mut high = f32::NEG_INFINITY;
        let mut low = f32::INFINITY;
        // The coarse pass can reject flatness before a restriction that
        // would only be found by the fine pass.
        for resolution in [3.0 * MAP_XY_FACTOR, MAP_XY_FACTOR] {
            let result = visit_footprint_samples(
                (shape.x, shape.z),
                placement_plane_angle(shape.angle),
                (shape.major, depth),
                circular,
                resolution,
                |x, z| {
                    if (edge > 0.0
                        && (x < min.x + edge
                            || x > max.x - edge
                            || z < min.z + edge
                            || z > max.z - edge))
                        || x < min.x
                        || x > max.x
                        || z < min.z
                        || z > max.z
                        || self
                            .battle.terrain
                            .as_ref()
                            .is_some_and(|terrain| terrain.restricts_construction_at(x, z))
                    {
                        return Err(LBC_RESTRICTED_TERRAIN);
                    }
                    let sample = glam::Vec3::new(x, position.y, z);
                    let origin = grid.origin();
                    let size = grid.grid_size();
                    let cell = crate::game_logic::pathfinding::GridPos {
                        x: ((x - origin.x) / size).floor() as i32,
                        y: ((z - origin.z) / size).floor() as i32,
                    };
                    if matches!(
                        grid.cell_type(cell),
                        PathfindCellType::Water
                            | PathfindCellType::Cliff
                            | PathfindCellType::Impassable
                    ) {
                        return Err(LBC_RESTRICTED_TERRAIN);
                    }
                    if let Some(height) = self
                        .terrain_ground_with_height_map(sample, terrain.height_map())
                        .filter(|height| height.is_finite())
                    {
                        high = high.max(height);
                        low = low.min(height);
                    } else if self.scenario.map_load.map_loaded {
                        return Err(LBC_RESTRICTED_TERRAIN);
                    }
                    Ok(())
                },
            );
            if let Err(code) = result {
                return code;
            }
            if high - low > allowed_variation {
                return LBC_NOT_FLAT_ENOUGH;
            }
        }
        // A small circular footprint can contain no points on either sample grid.
        // C++ accepts it when the other placement checks pass.
        LBC_OK
    }
}
