//! Legacy object delivery. Sim decides travel, blast eligibility and damage.
//! The receiving world owns target identities and the deferred impact queue.

use super::{WeaponAffectsMask, WeaponBonus, WeaponSlotType, WeaponTemplate};
use crate::common::KindOf;
use crate::common::{Coord3D, ObjectID, ObjectStatusTypes, PlayerMaskType};
use crate::damage::DamageInfo;
use crate::object::{Object, ObjectError};
use crate::path::PathfindLayerEnum;
use crate::system::engine_stores::WorldServices;
use game_engine::common::common_services::{LogicRandom, ReceivingLogicRandom};
use generals_sim::combat::damage_admission::{
    DamageHitWeaponFacts, DamageSourceFacts, RadiusVictimAdmission, build_damage_victim_hit,
    evaluate_radius_victim_admission, radius_damage_cone_allows,
};
use generals_sim::object::sphere_edge_distance_squared;
use generals_sim::weapon::{WeaponDeliveryDecision, WeaponDeliveryFacts, evaluate_weapon_delivery};
use glam::Vec3;
use std::sync::{Arc, RwLock, Weak};

use super::shell_flight::{Flight, Step};

type Actor = Arc<RwLock<Object>>;

// Only a failure *before* the first damage callback may be retried.
pub(super) fn impact_lock_error<T>(err: std::sync::TryLockError<T>) -> ObjectError {
    match err {
        std::sync::TryLockError::WouldBlock => ObjectError::WeaponImpactBusy,
        std::sync::TryLockError::Poisoned(_) => ObjectError::LockPoisoned,
    }
}

fn position(p: &Coord3D) -> Vec3 {
    Vec3::new(p.x, p.y, p.z)
}

/// A delayed shot must never follow a recycled numeric ID into a new unit.
#[derive(Debug)]
pub(super) struct Recipient {
    pub(super) id: ObjectID,
    pub(super) actor: Weak<RwLock<Object>>,
}

impl Recipient {
    pub(super) fn resolve(&self, world: &WorldServices) -> Option<Actor> {
        let actor = world.object_registry().get_object(self.id)?;
        self.actor.ptr_eq(&Arc::downgrade(&actor)).then_some(actor)
    }
}

/// Snapshot the aim while the target is read-locked. Release that borrow
/// before the same target may need a write lock for immediate damage.
pub(crate) struct ShotAim {
    point: Vec3,
    target: Option<Recipient>,
    layer: PathfindLayerEnum,
    infantry: bool,
}

impl ShotAim {
    pub(crate) fn ground(point: &Coord3D) -> Self {
        Self {
            point: position(point),
            target: None,
            layer: PathfindLayerEnum::Ground,
            infantry: false,
        }
    }

    pub(crate) fn object(actor: &Actor, target: &Object) -> Self {
        Self {
            point: position(target.get_position()),
            target: Some(Recipient {
                id: target.get_id(),
                actor: Arc::downgrade(actor),
            }),
            layer: PathfindLayerEnum::from_u32(target.get_layer() as u32),
            infantry: target.is_kind_of(KindOf::Infantry),
        }
    }

    fn offset(&mut self, world: &WorldServices, offset: glam::Vec2) -> Result<(), ObjectError> {
        self.point.x += offset.x;
        self.point.y += offset.y;
        self.point.z = world
            .terrain()
            .try_read()
            .map_err(|_| ObjectError::InvalidState)?
            .get_layer_height(self.point.x, self.point.y, self.layer, None, true);
        Ok(())
    }

    /// Weapon.cpp:950-1008. Projectileless non-laser hits still use victimPos.
    fn scatter(
        &mut self,
        world: &WorldServices,
        rule: &WeaponTemplate,
        random: &mut impl LogicRandom,
    ) -> Result<f32, ObjectError> {
        let radius = rule.scatter_radius
            + if self.infantry {
                rule.infantry_inaccuracy_dist.max(0.0)
            } else {
                0.0
            };
        if radius <= 0.0 {
            return Ok(0.0);
        }
        let distance = random.next_real(0.0, radius);
        let angle = random.next_real(0.0, std::f32::consts::TAU);
        if rule.is_laser() || has_projectile(rule) {
            self.offset(world, glam::Vec2::from_angle(angle) * distance)?;
        }
        Ok(distance)
    }
}

fn has_projectile(rule: &WeaponTemplate) -> bool {
    let name = rule.projectile_name.trim();
    !name.is_empty() && !name.eq_ignore_ascii_case("none")
}

#[derive(Debug)]
pub struct WeaponDelayedDamageInfo {
    pub(super) frame: u32,
    pub(super) template: Arc<WeaponTemplate>,
    pub(super) origin: ObjectID,
    pub(super) launcher: Weak<RwLock<Object>>,
    pub(super) target: Option<Recipient>,
    pub(super) point: Vec3,
    pub(super) bonus: WeaponBonus,
}

impl super::WeaponStore {
    /// A scripted ground detonation has no launcher or tracked victim.
    pub fn schedule_ground_impact(
        &mut self,
        template: Arc<WeaponTemplate>,
        point: Coord3D,
        frame: u32,
        bonus: WeaponBonus,
    ) {
        self.delayed_damage_info.push(WeaponDelayedDamageInfo {
            frame,
            template,
            origin: crate::common::INVALID_ID,
            launcher: Weak::new(),
            target: None,
            point: position(&point),
            bonus,
        });
    }
}

pub(super) enum Mount<'a> {
    Equipped(WeaponSlotType),
    Temporary(&'a super::Weapon),
}

impl WeaponDelayedDamageInfo {
    pub(crate) fn deliver(
        world: &Arc<WorldServices>,
        source: &mut Object,
        slot: WeaponSlotType,
        bonus: WeaponBonus,
        aim: ShotAim,
        frame: u32,
    ) -> Result<(), ObjectError> {
        Self::fire(world, source, Mount::Equipped(slot), bonus, aim, frame)
    }

    pub(super) fn fire(
        world: &Arc<WorldServices>,
        source: &mut Object,
        mount: Mount<'_>,
        bonus: WeaponBonus,
        mut aim: ShotAim,
        frame: u32,
    ) -> Result<(), ObjectError> {
        let weapon = match mount {
            Mount::Equipped(slot) => source
                .get_weapon_in_slot(slot)
                .ok_or(ObjectError::NoWeapon)?,
            Mount::Temporary(weapon) => weapon,
        };
        let slot = weapon.get_weapon_slot();
        let template = Arc::clone(weapon.get_template());
        let mut random = ReceivingLogicRandom::new(world.common());
        // Pick from a tentative sequence. Rejected shots retain their pattern.
        let mut pattern = (!template.scatter_targets.is_empty()).then(|| weapon.instance.clone());
        if let Some(offset) = pattern.as_mut().and_then(|p| {
            p.take_scatter_offset(&template, |last| random.next_int(0, last) as usize)
        }) {
            aim.target = None;
            aim.infantry = false;
            aim.layer = PathfindLayerEnum::Ground;
            aim.offset(world, offset)?;
        }
        let from = position(source.get_position());
        let distance = from.distance(aim.point);
        let scatter_radius = aim.scatter(world, &template, &mut random)?;
        let ShotAim {
            mut point, target, ..
        } = aim;
        if !distance.is_finite() {
            return Err(ObjectError::TargetInvalid);
        }
        let decision = evaluate_weapon_delivery(WeaponDeliveryFacts {
            has_projectile_template: has_projectile(&template),
            is_projectile_detonation: false,
            is_laser: template.is_laser(),
            scatter_radius,
            primary_damage_radius: template.get_primary_damage_radius(&bonus),
            secondary_damage_radius: template.get_secondary_damage_radius(&bonus),
            damage_dealt_at_self_position: template.damage_dealt_at_self_position,
            source_victim_distance: distance,
            weapon_speed: template.weapon_speed,
            victim_exists: target.is_some(),
            inflict_damage: true,
            current_frame: frame,
        });
        let mut flight = None;
        let (due, at_source, direct) = match decision {
            WeaponDeliveryDecision::ImmediateDamage {
                damage_at_source,
                damage_id_is_victim,
            } => (frame, damage_at_source, damage_id_is_victim),
            WeaponDeliveryDecision::DelayedDamage {
                damage_frame,
                damage_at_source,
                damage_id_is_victim,
                ..
            } => (damage_frame, damage_at_source, damage_id_is_victim),
            WeaponDeliveryDecision::Laser { direct_object_hit } => {
                (frame, false, direct_object_hit)
            }
            WeaponDeliveryDecision::CreateProjectile => {
                let mut launched = Flight::launch(world, &template, from, point)?;
                if target.is_some() {
                    launched.set_object_goal();
                }
                flight = Some(launched);
                (frame, false, true)
            }
        };
        if at_source {
            point = from;
        }
        let impact = Self {
            frame: due,
            template,
            origin: source.get_id(),
            launcher: Weak::new(),
            target: target.filter(|_| direct),
            point,
            bonus,
        };
        if let Some(flight) = flight {
            let stream = impact.launch(
                world,
                slot,
                weapon.projectile_stream_id,
                flight,
                source.get_team(),
            )?;
            if let Mount::Equipped(slot) = mount {
                source
                    .get_weapon_in_slot_mut(slot)
                    .ok_or(ObjectError::NoWeapon)?
                    .projectile_stream_id = stream;
            }
        } else if due == frame {
            impact.apply(world, Some(source))?;
        } else {
            impact.enqueue(world)?;
        }
        if let (Mount::Equipped(slot), Some(pattern)) = (mount, pattern) {
            source
                .get_weapon_in_slot_mut(slot)
                .ok_or(ObjectError::NoWeapon)?
                .instance = pattern;
        }
        Ok(())
    }

    fn bind_launcher(&mut self, world: &WorldServices) {
        if let Some(launcher) = world.object_registry().get_object(self.origin) {
            self.launcher = Arc::downgrade(&launcher);
        }
    }

    fn launch(
        mut self,
        world: &Arc<WorldServices>,
        slot: WeaponSlotType,
        previous: ObjectID,
        flight: Flight,
        team: Option<Arc<RwLock<crate::team::Team>>>,
    ) -> Result<ObjectID, ObjectError> {
        self.bind_launcher(world);
        let id = world.allocate_projectile_id();
        let actor = super::interception::FlightActor::prepare(
            world,
            id,
            &self.template,
            team,
            flight.position(),
        )
        .map_err(ObjectError::WeaponFireFailed)?;
        let cell = world.weapon_store();
        let mut guard = cell.write();
        let store = guard.as_mut().ok_or_else(|| {
            ObjectError::WeaponFireFailed("missing receiving weapon store".into())
        })?;
        if let Some(actor) = &actor {
            actor.register();
        }
        let stream = store.streams.add(
            world,
            &self.template,
            self.origin,
            slot,
            previous,
            id,
            flight.position(),
            self.target.as_ref().map(|t| t.id),
            self.point,
            self.frame,
        );
        store.projectiles.push(LiveProjectile {
            id,
            flight,
            updated: self.frame,
            actor,
            payload: Some(self),
        });
        Ok(stream)
    }

    fn enqueue(mut self, world: &WorldServices) -> Result<(), ObjectError> {
        self.bind_launcher(world);
        let cell = world.weapon_store();
        let mut store = cell.write();
        store
            .as_mut()
            .ok_or_else(|| ObjectError::WeaponFireFailed("missing receiving weapon store".into()))?
            .delayed_damage_info
            .push(self);
        Ok(())
    }

    pub(super) fn resolve(&self, world: &WorldServices) -> Result<(), ObjectError> {
        let launcher = world
            .object_registry()
            .get_object(self.origin)
            .filter(|actor| self.launcher.ptr_eq(&Arc::downgrade(actor)));
        let mut source = launcher
            .as_ref()
            .map(|actor| actor.try_write())
            .transpose()
            .map_err(impact_lock_error)?;
        self.apply(world, source.as_deref_mut())
    }

    fn apply(&self, world: &WorldServices, source: Option<&mut Object>) -> Result<(), ObjectError> {
        let primary = self
            .target
            .as_ref()
            .and_then(|target| target.resolve(world).map(|actor| (target.id, actor)));
        let radius = self
            .template
            .get_primary_damage_radius(&self.bonus)
            .max(self.template.get_secondary_damage_radius(&self.bonus));
        let kills_self = self
            .template
            .affects_mask
            .contains(WeaponAffectsMask::KILLS_SELF);
        if radius <= 0.0 {
            if kills_self {
                if let Some(source) = source {
                    self.hit(source, None, 0.0, true)?;
                }
            } else if let Some((_, victim)) = primary {
                let mut victim = victim.try_write().map_err(impact_lock_error)?;
                self.hit(&mut victim, source.as_deref(), 0.0, false)?;
            }
            return Ok(());
        }

        let mut center = self.point;
        if let Some((_, actor)) = &primary {
            let victim = actor.try_read().map_err(impact_lock_error)?;
            center = position(victim.get_position());
        }
        // Weapon.cpp:1283,1438 uses the same FROM_BOUNDINGSPHERE_3D distance
        // for the strict outer cutoff and the inclusive primary damage tier.
        let splash_distance_sq = |unit: &Object| {
            let geometry = unit.get_geometry_info();
            let mut sphere_center = position(unit.get_position());
            sphere_center.z += geometry.get_z_delta_to_center_position();
            let distance_sq = sphere_edge_distance_squared(
                sphere_center.distance_squared(center),
                geometry.get_bounding_sphere_radius(),
            );
            (distance_sq < radius * radius).then_some(distance_sq)
        };
        // Borrow the shooter directly. The attack machine already holds its
        // write lock, so even an incidental registry read of it would deadlock.
        let registry = world.object_registry();
        let mut ids = registry.get_all_object_ids();
        ids.sort_unstable();
        let mut candidates = Vec::new();
        for id in ids {
            if id == self.origin {
                continue;
            }
            let Some(actor) = registry.get_object(id) else {
                continue;
            };
            let victim = actor.try_read().map_err(impact_lock_error)?;
            let Some(distance_sq) = splash_distance_sq(&victim) else {
                continue;
            };
            let admission = evaluate_radius_victim_admission(
                self.template.affects_mask.bits(),
                source.is_some(),
                self.origin,
                id,
                primary.as_ref().is_some_and(|(primary, _)| id == *primary),
                source.as_deref().map(Object::get_producer_id),
                || {
                    source
                        .as_deref()
                        .is_some_and(|s| s.get_template_name() == victim.get_template_name())
                },
                || {
                    source
                        .as_deref()
                        .map_or(crate::common::Relationship::Neutral, |s| {
                            s.relationship_to(&victim)
                        })
                },
                || victim.is_significantly_above_terrain(),
                || {
                    source
                        .as_deref()
                        .map_or(crate::common::Relationship::Neutral, |s| {
                            victim.relationship_to(s)
                        })
                },
            );
            if admission == RadiusVictimAdmission::Admit {
                drop(victim);
                candidates.push((actor, distance_sq));
            }
        }
        // Reserve all admitted victims before mutating the first one. A busy
        // object must never turn a rejected shot into a partial blast.
        let victims = candidates
            .iter()
            .map(|(actor, distance)| {
                actor
                    .try_write()
                    .map(|victim| (victim, *distance))
                    .map_err(impact_lock_error)
            })
            .collect::<Result<Vec<_>, _>>()?;
        for (mut victim, distance_sq) in victims {
            self.hit(&mut victim, source.as_deref(), distance_sq, false)?;
        }
        if let Some(source) = source
            && (kills_self || self.template.affects_mask.contains(WeaponAffectsMask::SELF))
            && let Some(distance_sq) = splash_distance_sq(source)
        {
            self.hit(source, None, distance_sq, kills_self)?;
        }
        Ok(())
    }

    fn hit(
        &self,
        victim: &mut Object,
        source: Option<&Object>,
        distance_sq: f32,
        kill: bool,
    ) -> Result<(), ObjectError> {
        if victim.is_destroyed()
            || victim.is_effectively_dead()
            || victim.get_body_module().is_none()
        {
            return Ok(());
        }
        let rule = &self.template;
        let source_facts = source.map(|source| {
            let (x, y) = source.get_unit_direction_vector_2d();
            DamageSourceFacts {
                position: position(source.get_position()),
                x_axis: Vec3::new(x, y, 0.0),
                producer_id: Some(source.get_producer_id()),
                controlling_player_mask: source
                    .get_controlling_player_id()
                    .and_then(|id| 1u32.checked_shl(id))
                    .unwrap_or(0),
                projectile_launcher_id: None,
            }
        });
        let victim_pos = position(victim.get_position());
        if !kill
            && !radius_damage_cone_allows(
                rule.radius_damage_angle,
                source_facts.map(|s| s.position),
                source_facts.map(|s| s.x_axis),
                victim_pos,
            )
        {
            return Ok(());
        }
        let plan = build_damage_victim_hit(
            victim.get_id(),
            victim_pos,
            distance_sq,
            kill,
            source_facts,
            DamageHitWeaponFacts {
                source_id: self.origin,
                primary_damage: rule.get_primary_damage(&self.bonus),
                secondary_damage: rule.get_secondary_damage(&self.bonus),
                primary_radius: rule.get_primary_damage_radius(&self.bonus),
                shock_wave_amount: rule.shock_wave_amount,
                shock_wave_radius: rule.shock_wave_radius,
                shock_wave_taper_off: rule.shock_wave_taper_off,
            },
        );
        let mut info = DamageInfo::with_simple(
            plan.amount,
            plan.attributed_source_id,
            rule.damage_type,
            rule.death_type,
        );
        info.input.source_template = source.map(|s| Arc::clone(s.get_template()));
        info.input.source_player_mask = PlayerMaskType::from_bits_retain(plan.source_player_mask);
        info.input.kill = plan.kill_self;
        info.input.damage_status_type = ObjectStatusTypes::from_u32(rule.damage_status_type.bits());
        info.input.shock_wave_vector = Coord3D::new(
            plan.shock_wave_vector.x,
            plan.shock_wave_vector.y,
            plan.shock_wave_vector.z,
        );
        info.input.shock_wave_amount = rule.shock_wave_amount;
        info.input.shock_wave_radius = plan.shock_wave_radius;
        info.input.shock_wave_taper_off = plan.shock_wave_taper_off;
        victim.attempt_damage_at(&mut info, self.frame)
    }
}

/// A missile can linger for its contrail after detonation. Taking its
/// payload transfers exactly one impact to the normal damage queue.
#[derive(Debug)]
pub(super) struct LiveProjectile {
    pub(super) id: ObjectID,
    pub(super) flight: Flight,
    pub(super) updated: u32,
    pub(super) actor: Option<super::interception::FlightActor>,
    pub(super) payload: Option<WeaponDelayedDamageInfo>,
}

/// Immutable render observation. No actor references or flight path copies.
#[derive(Clone, Debug)]
pub struct VisibleProjectile {
    pub id: ObjectID,
    pub shooter: ObjectID,
    pub target: Option<ObjectID>,
    pub position: Vec3,
    pub velocity: Vec3,
    pub goal: Vec3,
    pub homing: bool,
    pub age: f32,
    pub max_lifetime: f32,
    pub damage: f32,
    pub object_name: String,
    pub exhaust_name: String,
}

impl LiveProjectile {
    pub(super) fn visible(&self) -> Option<VisibleProjectile> {
        // MissileAIUpdate::detonate hides the mesh immediately, even while
        // KillSelfDelay keeps the projectile alive for the stream.
        let payload = self.payload.as_ref()?;
        let (motion, age, max_lifetime) = self.flight.presentation();
        Some(VisibleProjectile {
            id: self.id,
            shooter: payload.origin,
            target: payload.target.as_ref().map(|target| target.id),
            position: motion.position,
            velocity: motion.velocity,
            goal: motion.goal,
            homing: motion.homing,
            age,
            max_lifetime,
            damage: payload.template.get_primary_damage(&payload.bonus),
            object_name: payload.template.projectile_name.clone(),
            exhaust_name: payload.template.projectile_exhaust_names[0]
                .clone()
                .unwrap_or_default(),
        })
    }

    pub(super) fn sample(&self) -> (ObjectID, Vec3) {
        (self.id, self.flight.position())
    }

    pub(super) fn advance(
        &mut self,
        world: &WorldServices,
        frame: u32,
        contacts: &super::interception::ContactScene,
        due: &mut Vec<WeaponDelayedDamageInfo>,
    ) -> Result<bool, ObjectError> {
        let mut projectile = match self.actor.as_ref() {
            Some(actor) => match actor.live()? {
                Some(body) => Some(body),
                None => return Ok(false),
            },
            None => None,
        };
        if self.updated >= frame {
            return Ok(true);
        }
        let actor = self
            .payload
            .as_ref()
            .and_then(|hit| hit.target.as_ref())
            .and_then(|target| target.resolve(world));
        let target = actor
            .as_ref()
            .map(|actor| actor.try_read())
            .transpose()
            .map_err(impact_lock_error)?;
        let target = target
            .as_deref()
            .filter(|unit| !unit.is_destroyed() && !unit.is_effectively_dead());
        let goal = target.map(|unit| position(unit.get_position()));
        while self.updated < frame {
            let from = self.flight.position();
            let mut step = self.flight.advance(world, goal)?;
            self.updated += 1;
            let contact = self.payload.as_ref().and_then(|hit| {
                contacts.first(
                    self.id,
                    hit,
                    projectile.as_deref(),
                    target,
                    self.updated,
                    [from, self.flight.position()],
                )
            });
            if let Some((_, point)) = &contact {
                step = self.flight.intercept(*point);
            }
            match step {
                Step::Flying => (),
                Step::Retire => return Ok(false),
                Step::Detonate { point, retain } => {
                    if let Some(mut hit) = self.payload.take() {
                        hit.point = point;
                        hit.frame = self.updated;
                        // Blasts stay centered at the physical detonation. A
                        // point warhead can hit only the original actor there.
                        if hit.template.get_primary_damage_radius(&hit.bonus) > 0.0
                            || hit.template.get_secondary_damage_radius(&hit.bonus) > 0.0
                        {
                            hit.target = None;
                        } else if let Some((recipient, _)) = contact {
                            hit.target = Some(recipient);
                        } else if !target.is_some_and(|unit| {
                            let radius = unit.get_geometry_info().get_bounding_circle_radius();
                            position(unit.get_position()).distance_squared(point) <= radius * radius
                        }) {
                            hit.target = None;
                        }
                        due.push(hit);
                    }
                    if !retain {
                        return Ok(false);
                    }
                }
            }
        }
        if let Some(actor) = projectile.as_mut() {
            actor.set_prepared_position(&self.flight.position());
        }
        drop(projectile);
        if self.payload.is_none() {
            self.actor = None;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::GeometryInfo;
    use crate::system::engine_stores::new_world_services;
    use game_engine::common::system::GeometryType;

    #[test]
    fn splash_uses_3d_sphere_edges_for_victim_and_shooter() {
        // PartitionManager.cpp:863-908 and Weapon.cpp:1283,1438. Both actors
        // have their origin at zero, sphere center at Z=4 and sphere radius 5.
        for (point, expected_health) in [
            (Vec3::new(10.0, 0.0, 4.0), 75.0),  // exactly on the primary edge
            (Vec3::new(10.0, 0.0, 0.0), 90.0),  // height moves it into secondary
            (Vec3::new(18.0, 0.0, 4.0), 90.0),  // only the sphere overlaps
            (Vec3::new(20.0, 0.0, 4.0), 100.0), // outer edge is excluded
        ] {
            let world = new_world_services();
            let actor = |id| {
                let mut object = Object::new_test(id, 100.0);
                object.bind_owner_world_for_test(&world);
                let mut geometry = GeometryInfo::default();
                geometry
                    .shape
                    .set(GeometryType::Cylinder, false, 8.0, 5.0, 5.0);
                object.set_geometry_info(geometry);
                let actor = Arc::new(RwLock::new(object));
                world.object_registry().register_object(id, &actor);
                actor
            };
            let source = actor(1);
            let victim = actor(2);
            let mut rule = WeaponTemplate::new("Splash".into());
            rule.primary_damage = 25.0;
            rule.primary_damage_radius = 5.0;
            rule.secondary_damage = 10.0;
            rule.secondary_damage_radius = 15.0;
            rule.affects_mask.insert(WeaponAffectsMask::SELF);
            let impact = WeaponDelayedDamageInfo {
                frame: 0,
                template: Arc::new(rule),
                origin: 1,
                launcher: Arc::downgrade(&source),
                target: None,
                point,
                bonus: WeaponBonus::new(),
            };
            impact.resolve(&world).unwrap();
            assert_eq!(
                [
                    victim.read().unwrap().get_health(),
                    source.read().unwrap().get_health()
                ],
                [expected_health; 2],
                "blast at {point:?}"
            );
        }
    }
}
