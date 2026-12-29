//! Adapt the receiving world's projectile callback to simulation impact rules.
//! Borrows end before the world handles Body damage and detonation FX/OCL.
use super::*;
use generals_sim::combat::{
    projectile_contact::{
        ProjectileCollision, ProjectileContactObject, VerticalExtents, VirtualProjectileContact,
    },
    projectile_impact::{ImpactCause, ProjectileAfterUpdate, ProjectileImpact},
};

#[derive(Default)]
pub(in crate::game_logic) struct PreparedProjectileImpact {
    pub damage: Vec<DamageEvent>,
    pub retired: Vec<ObjectId>,
    pub detonation_pose: Option<Vec3>,
    /// Bodies and the blast must be sampled at the same instant.
    pub contact_fraction: Option<f32>,
    /// A terrain blast also samples moving victims at impact. It must not
    /// trigger the object-contact retirement path.
    pub terrain_fraction: Option<f32>,
    pub virtual_death: Option<VirtualProjectileDeath>,
    /// C++ garrison clearing subverts the normal detonation. The owned path
    /// defers victim scoring/killing/FX so each occupant enters the real
    /// Object::kill pipeline from the GameLogic owner.
    pub garrison_hit_kill: Option<crate::game_logic::weapon_bootstrap::GarrisonHitKillPlan>,
}

/// Check the already-confirmed partition contact in the receiving world.
pub(in crate::game_logic) fn accepts_owned_projectile_contact(
    projectile: &Projectile,
    objects: HostObjectRead<'_>,
    target: ObjectId,
    frame: u32,
) -> bool {
    projectile
        .registered_collision()
        .is_some_and(|collision| accepts_contact(projectile, collision, objects, target, frame))
}

fn accepts_contact(
    projectile: &Projectile,
    mut collision: ProjectileCollision,
    objects: HostObjectRead<'_>,
    target: ObjectId,
    frame: u32,
) -> bool {
    // An airborne body can intercept a passing flight. Keep custom masks,
    // launcher exclusions, team relationships and stealth in one policy.
    if projectile.flight.is_some()
        && collision.mask.bits() == generals_sim::combat::projectile::DEFAULT_PROJECTILE_COLLISIONS
        && objects.lookup(&target).is_some_and(|o| {
            o.is_kind_of(KindOf::Aircraft)
                && o.is_above_terrain()
                && o.transit.contained_by.is_none()
                && o.is_alive()
        })
    {
        collision
            .mask
            .insert(generals_sim::weapon::WeaponCollideMask::ENEMIES);
    }
    collision.accepts_object(
        target,
        frame,
        |id| objects.lookup(&id),
        |projectile, other| objects.relationship(projectile, other),
    )
}

/// Facts borrowed from the driving world for this callback. The projectile
/// arena and partition remain installed while the flight advances.
pub(in crate::game_logic) struct ProjectileScene<'a> {
    pub travel: &'a crate::game_logic::game_logic::FrameTravel,
    pub players: &'a game_engine::common::fast_hash::FxHashMap<u32, Player>,
    pub team_factory: &'a gamelogic::team::TeamFactoryHandle,
    pub air: Option<&'a generals_sim::environment::atmosphere::Atmosphere>,
    pub has_physics: bool,
}

impl ProjectileScene<'_> {
    /// Include bodies still overlapping at the endpoint. Deferring those to
    /// the next partition pass would let a later crossing win this tick.
    fn first_contact(
        &self,
        shot: &Projectile,
        ground_strike: Option<GroundStrike>,
        collision: ProjectileCollision,
        objects: HostObjectRead<'_>,
        partition: &crate::game_logic::partition_manager::PartitionManager,
        frame: u32,
    ) -> Option<(f32, ObjectId, Vec3)> {
        if !self.has_physics {
            return None;
        }
        let (start, end, until) = match ground_strike {
            Some(hit) => (hit.start, hit.end, hit.fraction),
            None => (shot.previous_position?, shot.position, 1.),
        };
        let limit = if ground_strike.is_some() {
            start.lerp(end, until)
        } else {
            end
        };
        let actor = objects.lookup(&shot.id)?;
        if actor.status.no_collisions || actor.is_kind_of(KindOf::NoCollide) {
            return None;
        }
        let (shape, _) = crate::game_logic::game_logic::world_tick::host_object_collide_geom(actor);
        let pad = Vec3::splat(shape.get_bounding_circle_radius().max(1.) + 16. + self.travel.reach);
        let view = objects
            .with_players(self.players)
            .with_team_factory(self.team_factory);
        let mut best: Option<(f32, ObjectId)> = None;
        partition.visit_distinct_sweep_candidates(
            start.min(limit) - pad,
            start.max(limit) + pad,
            |raw| {
                let id = ObjectId(raw);
                if id == shot.id || id == shot.shooter_id {
                    return;
                }
                let Some(other) = view.lookup(&id) else {
                    return;
                };
                if !GameLogic::projectile_pair(frame, actor, other) {
                    return;
                }
                let Some(t) = self.travel.crossing(actor, start, end, other) else {
                    return;
                };
                if t <= until
                    && best.is_none_or(|(time, old)| t < time || (t == time && id.0 < old.0))
                    && accepts_contact(shot, collision, view, id, frame)
                {
                    best = Some((t, id));
                }
            },
        );
        best.map(|(t, id)| (t, id, start.lerp(end, t)))
    }
}

fn find_virtual_contact(
    projectile: &Projectile,
    objects: HostObjectRead<'_>,
    frame: u32,
) -> Option<(ObjectId, Vec3)> {
    projectile.collision().find_virtual_contact(
        VirtualProjectileContact {
            prev_position: projectile.previous_position.unwrap_or(projectile.position),
            position: projectile.position,
            vertical_extents: projectile.collision_geometry.as_ref().map(vertical_extents),
            launch_controller: (projectile.source_owner_player_id, projectile.source_team),
        },
        frame,
        |id| objects.lookup(&id),
        |(source_owner, source_team), other| {
            let same_owner = match (source_owner, other.owner_player_id) {
                (Some(a), Some(b)) => Some(a == b),
                _ => None,
            };
            if same_owner == Some(true) || (same_owner.is_none() && source_team == other.team) {
                Some(game_engine::common::game_common::Relationship::Allies)
            } else if other.team == Team::Neutral {
                Some(game_engine::common::game_common::Relationship::Neutral)
            } else {
                Some(game_engine::common::game_common::Relationship::Enemies)
            }
        },
        || objects.registered(),
    )
}

impl ProjectileContactObject for Object {
    fn object_id(&self) -> ObjectId {
        self.id
    }

    fn position(&self) -> Vec3 {
        self.get_position()
    }

    fn controller(&self) -> (Option<u32>, Team) {
        (self.owner_player_id, self.team)
    }

    fn contained_by(&self) -> Option<ObjectId> {
        self.transit.contained_by
    }

    fn producer(&self) -> Option<ObjectId> {
        self.work.producer_id
    }

    fn is_kind_of(&self, kind: KindOf) -> bool {
        self.is_kind_of(kind)
    }

    fn is_fence(&self) -> bool {
        self.get_template().geometry.fence_width > 0.0
    }

    fn has_parking_place(&self) -> bool {
        self.thing().template.docking.parking_place.is_some()
    }

    fn is_burned(&self) -> bool {
        self.has_object_status_bit("BURNED")
    }

    fn is_sneaky_at(&self, frame: u32) -> bool {
        self.get_sneaky_targeting_offset(frame).is_some()
    }

    fn is_alive(&self) -> bool {
        self.is_alive()
    }

    fn is_under_construction(&self) -> bool {
        self.status.under_construction
    }

    fn selection_radius(&self) -> f32 {
        self.display.selection_radius
    }

    fn vertical_extents(&self) -> VerticalExtents {
        vertical_extents(self.geometry_info())
    }
}

fn vertical_extents(shape: &crate::game_logic::HostGeometryInfo) -> VerticalExtents {
    VerticalExtents {
        below: if shape.geom_type == crate::game_logic::HostGeometryType::Sphere {
            shape.major_radius
        } else {
            0.0
        },
        above: shape.max_height_above_position(),
    }
}

fn mark_missile_detonated(
    objects: &mut crate::game_logic::HostObjectStore,
    projectile: &Projectile,
    collision: bool,
) {
    if let Some(actor) = objects.get_mut(&projectile.id) {
        if projectile.projectile_actor_birth.map(|birth| birth.0)
            == Some(actor.display.visual_object_generation)
        {
            actor.set_status_missile_killing_self(true);
            if collision {
                actor.status.no_collisions = true;
            }
        }
    }
}

/// Mutable simulation loans for one callback. No arena or registry is
/// removed from its owner while damage and retirement are prepared.
pub(in crate::game_logic) struct ImpactWorld<'a, 'map> {
    pub objects: &'a mut crate::game_logic::HostObjectStore,
    pub countermeasures:
        Option<&'a mut generals_sim::combat::countermeasures::CountermeasuresRegistry>,
    pub frame: u32,
    pub terrain: Option<&'a crate::game_logic::game_logic::FlightTerrainView<'map>>,
    pub partition: Option<&'a mut crate::game_logic::partition_manager::PartitionManager>,
    pub ownership_events: &'a mut crate::game_logic::host_owner_log::OwnershipEvents,
    pub historic_damage_limit: u32,
    pub receiving_objects: Option<&'a crate::assets::ReceivingObjectDefinitions>,
}

#[cfg(test)]
impl<'a, 'map> ImpactWorld<'a, 'map> {
    pub(super) fn fixture(
        objects: &'a mut crate::game_logic::HostObjectStore,
        frame: u32,
        ownership_events: &'a mut crate::game_logic::host_owner_log::OwnershipEvents,
    ) -> Self {
        Self {
            objects,
            frame,
            ownership_events,
            countermeasures: None,
            terrain: None,
            partition: None,
            historic_damage_limit: 0,
            receiving_objects: None,
        }
    }
}

impl CombatSystem {
    /// A live scene sweeps moving actors and defers garrison deaths to the
    /// owning world. Standalone tests supply no scene or world callbacks.
    pub(in crate::game_logic) fn prepare_projectile_step(
        &mut self,
        proj_id: ObjectId,
        callback: ProjectileCallback,
        world: ImpactWorld<'_, '_>,
        scene: Option<ProjectileScene<'_>>,
        runtime: &mut dyn ProjectilePresentationRuntime,
    ) -> PreparedProjectileImpact {
        let ImpactWorld {
            objects,
            mut countermeasures,
            frame,
            terrain,
            mut partition,
            ownership_events,
            historic_damage_limit,
            receiving_objects,
        } = world;
        let mut result = PreparedProjectileImpact::default();
        if let Some(projectile) = self.projectiles.get_mut(&proj_id) {
            if projectile.missile_motion.is_some()
                && !objects.get(&proj_id).is_some_and(|actor| {
                    projectile.projectile_actor_birth.map(|birth| birth.0)
                        == Some(actor.display.visual_object_generation)
                })
            {
                result.retired.push(proj_id);
                return result;
            }
            let impact = match callback {
                ProjectileCallback::ObjectContact {
                    target,
                    pose,
                    fraction,
                } => {
                    result.contact_fraction = Some(fraction);
                    projectile.position = pose;
                    Some(ProjectileImpact::object_contact(pose, target))
                }
                ProjectileCallback::Update(dt) => {
                    if let Some(reg) = countermeasures.as_mut() {
                        apply_countermeasure_report_and_decoy(
                            projectile,
                            proj_id,
                            objects.read(),
                            reg,
                            frame,
                        );
                    }
                    let target = projectile
                        .target_id
                        .and_then(|target_id| objects.get(&target_id));
                    let target_exists = projectile.target_id.is_none() || target.is_some();
                    // CPP getGoalObject uses registry presence even for a dead object.
                    // Sample the target row here; generals-sim owns whether and
                    // how the MoveTo goal is refreshed inside advance_flight.
                    // A screened seeker coasts toward its last fix. Keep the
                    // live ID for reacquisition, fuel, collision and kill rules.
                    let air = scene.as_ref().and_then(|world| world.air);
                    let tracked = target.filter(|t| {
                        !air.is_some_and(|a| a.screens(projectile.position, t.get_position()))
                    });
                    let homing_goal_target = tracked.map(missile_goal_object_facts);
                    let kill_target = if projectile.is_homing
                        && projectile.completed_missile_kill_move()
                    {
                        target.zip(objects.get(&proj_id)).map(|(target, missile)| {
                            use crate::game_logic::partition_geometry::bounding_spheres_distance_squared;
                            MissileKillTarget {
                                origin: target.get_position(),
                                edge_distance_squared: bounding_spheres_distance_squared(
                                    missile.get_position(),
                                    missile.geometry_info(),
                                    target.get_position(),
                                    target.geometry_info(),
                                ),
                            }
                        })
                    } else {
                        None
                    };
                    let mut retarget_failed = false;
                    if let Some(crate::game_logic::weapon_bootstrap::HostProjectileFlight::Dumb(
                        dumb,
                    )) = projectile.flight.as_ref()
                    {
                        // DumbProjectileBehavior::update checks the exhausted
                        // path before victim adjustment (cpp:565-586). After a
                        // retail xfer load the vector is empty, so a moving
                        // victim must not regenerate it and revive the shell.
                        if dumb.flight_path_adjust_per_frame > 0.0
                            && projectile.flight_runtime.step < projectile.flight_runtime.path.len()
                            && let Some(tgt) = tracked
                        {
                            retarget_failed =
                                !crate::game_logic::weapon_bootstrap::adjust_flight_path_end(
                                    &mut projectile.flight_runtime,
                                    dumb,
                                    dumb_projectile_target_center(tgt),
                                    |start, end| {
                                        partition.as_deref().and_then(|owner| {
                                            owner.terrain_high_along_line(start, end)
                                        })
                                    },
                                );
                            projectile.target_position = projectile.flight_runtime.path_end;
                        }
                    }
                    // A terminal ground hit may hide a missile during flight.
                    // Its active segment still ends at that hit, so an earlier
                    // body can intercept it before any detonation is committed.
                    let before_flight = projectile.registered_collision();
                    let (step, ground_strike) = if retarget_failed {
                        (ProjectileStep::DETONATE, None)
                    } else {
                        let actor = if projectile.missile_motion.is_some() {
                            let expected = projectile.projectile_actor_birth.map(|birth| birth.0);
                            match objects.get_mut(&proj_id) {
                                Some(actor) if Some(actor.display.visual_object_generation) == expected => {
                                    Some(actor)
                                }
                                _ => {
                                    result.retired.push(proj_id);
                                    return result;
                                }
                            }
                        } else {
                            None
                        };
                        let mut world = ProjectileWorld {
                            actor,
                            terrain,
                            partition: partition.as_deref_mut(),
                            presentation: runtime,
                            ground_strike: None,
                        };
                        let step = projectile.advance_flight(
                            dt,
                            target_exists,
                            kill_target,
                            homing_goal_target,
                            Some(frame),
                            &mut world,
                        );
                        (step, world.ground_strike)
                    };
                    // DumbProjectileBehavior.cpp:561-575 detonates *before*
                    // movement on expiry or path exhaustion. A body crossing
                    // later in the frame cannot intercept that explosion.
                    let sweep = match step {
                        ProjectileStep::Alive | ProjectileStep::Hold => true,
                        ProjectileStep::Detonate {
                            pre_physics_pose: None,
                            ..
                        } => {
                            ground_strike.is_some()
                                || projectile
                                    .previous_position
                                    .is_some_and(|start| start != projectile.position)
                        }
                        _ => false,
                    };
                    let crossing = if sweep
                        && !retarget_failed
                        && projectile.projectile_actor_birth.is_some()
                        && let Some(scene) = &scene
                        && let Some(partition) = partition.as_deref()
                        && let Some(collision) = projectile.registered_collision().or(before_flight)
                    {
                        scene.first_contact(
                            projectile,
                            ground_strike,
                            collision,
                            objects.read(),
                            partition,
                            frame,
                        )
                    } else {
                        None
                    };
                    if let Some((fraction, target, pose)) = crossing {
                        projectile.position = pose;
                        result.contact_fraction = Some(fraction);
                        Some(ProjectileImpact::object_contact(pose, target))
                    } else {
                        result.terrain_fraction = ground_strike.map(|hit| hit.fraction);
                        match ProjectileAfterUpdate::after_flight(
                            step,
                            projectile.position,
                            projectile.is_warhead_armed(),
                            projectile.missile_drawable_hidden(),
                            projectile.projectile_actor_birth.is_some(),
                        ) {
                            ProjectileAfterUpdate::Wait => return result,
                            ProjectileAfterUpdate::Retire => {
                                result.retired.push(proj_id);
                                return result;
                            }
                            ProjectileAfterUpdate::SearchVirtualContact => {
                                let contact =
                                    find_virtual_contact(projectile, objects.read(), frame);
                                if let Some((_, hit_pos)) = contact {
                                    projectile.position = hit_pos;
                                }
                                ProjectileImpact::after_virtual_step(
                                    projectile.position,
                                    projectile.target_position,
                                    projectile.target_id.is_some(),
                                    contact.map(|(id, _)| id),
                                )
                            }
                            ProjectileAfterUpdate::Detonate(impact) => Some(impact),
                        }
                    }
                }
            };
            let Some(impact) = impact else {
                return result;
            };
            let contact = impact.contacted_object();
            if let Some(target_id) = contact {
                if let Some(flight) = projectile.flight.as_ref() {
                    if scene.is_some() {
                        // C++ DumbProjectileBehavior.cpp:483-494 /
                        // MissileAIUpdate.cpp:341-350: clearing occupants
                        // subverts the normal explosion; the projectile is
                        // destroyed without detonating. The GameLogic owner
                        // executes the victim kills, building FX, and the
                        // dumb-only academy stat.
                        if let Some(plan) =
                            crate::game_logic::weapon_bootstrap::plan_garrison_hit_kill(
                                objects,
                                target_id,
                                projectile.shooter_id,
                                flight,
                            )
                        {
                            result.garrison_hit_kill = Some(plan);
                            result.retired.push(proj_id);
                            return result;
                        }
                    } else if crate::game_logic::weapon_bootstrap::apply_garrison_hit_kill(
                        objects,
                        target_id,
                        projectile.shooter_id,
                        flight,
                        ownership_events,
                    )
                    .is_some()
                    {
                        Self::play_garrison_hit_kill_fx(
                            objects.read(),
                            target_id,
                            flight.garrison_hit_kill_fx(),
                            &mut |name, object| runtime.fx(name, object),
                        );
                        result.retired.push(proj_id);
                        return result;
                    }
                }
            }
            if matches!(
                impact.cause,
                ImpactCause::Flight {
                    retain_actor: true,
                    ..
                }
            ) {
                mark_missile_detonated(objects, projectile, false);
            }
            result.detonation_pose = Some(impact.actor_position);
            Self::maybe_record_historic_bonus(
                &mut self.historic_bonus,
                frame,
                historic_damage_limit,
                projectile,
                impact.weapon_position,
                objects.read(),
            );
            result
                .damage
                .extend(projectile.warhead().detonation_damage(&impact, |position| {
                    Self::splash_area_event(projectile, objects.read(), position, true)
                }));
            self.impact_fx.extend(ProjectileImpactFx::weapon_detonation(
                projectile,
                impact.weapon_position,
                contact.filter(|_| projectile.flight.is_none()),
                impact.pre_physics_pose(),
            ));
            result.virtual_death =
                Self::collect_virtual_projectile_death(projectile, receiving_objects);

            let retain_actor = match impact.cause {
                ImpactCause::Flight { retain_actor, .. } => retain_actor,
                ImpactCause::Object(_) | ImpactCause::Ground => {
                    let retain_actor = projectile.retain_detonated_missile();
                    if retain_actor {
                        mark_missile_detonated(objects, projectile, true);
                    }
                    retain_actor
                }
            };
            if !retain_actor {
                result.retired.push(proj_id);
            }
        }
        result
    }
}
