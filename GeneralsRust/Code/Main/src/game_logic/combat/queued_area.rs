// Weapon.cpp:1283–1470. The caller owns the candidate order and decides when
// to sample a pose. Every blast uses the same admission, damage and shock math.
use game_engine::common::game_common::Relationship as SplashRelationship;
use generals_sim::combat::damage_admission::{
    self as admission, DamageHitWeaponFacts, DamageSourceFacts, DamageVictimHitPlan,
    RadiusVictimAdmission,
};
use std::borrow::Cow;

#[derive(Clone, Copy)]
struct SplashPose {
    position: Vec3,
    axis: Vec3,
}

fn swap_height(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.z, v.y)
}

#[derive(Clone, Copy)]
struct Affiliation<'a> {
    owner: Option<u32>,
    team: Option<u32>,
    name: &'a str,
    defector: bool,
}

impl<'a> From<&'a Object> for Affiliation<'a> {
    fn from(actor: &'a Object) -> Self {
        Self {
            owner: actor.owner_player_id,
            team: actor.identity.team_instance_id,
            name: &actor.identity.team_instance_name,
            defector: actor.is_undetected_defector(),
        }
    }
}

impl Affiliation<'_> {
    fn towards(self, world: &GameLogic, other: Self) -> SplashRelationship {
        if self.defector {
            SplashRelationship::Neutral
        } else if other.defector {
            SplashRelationship::Allies
        } else {
            GameLogic::object_relationship_from_identities(
                &world.team_factory,
                world.get_players(),
                self.owner,
                self.team,
                self.name,
                other.owner,
                other.team,
                other.name,
            )
        }
    }
}

#[derive(Clone, Copy)]
enum RelationQuery {
    Similarity,
    DamageMask,
}

pub(in crate::game_logic) struct Splash {
    pub(in crate::game_logic) weapon: DamageHitWeaponFacts<ObjectId>,
    pub(in crate::game_logic) angle: f32,
    pub(in crate::game_logic) affects: u32,
}

pub(in crate::game_logic) struct SplashSource<'a> {
    template: Cow<'a, str>,
    team_name: Cow<'a, str>,
    owner: Option<u32>,
    team_id: Option<u32>,
    defector: bool,
    producer: Option<ObjectId>,
    launcher: Option<ObjectId>,
    mask: u32,
}

impl SplashSource<'static> {
    pub(in crate::game_logic) fn capture(actor: Option<&Object>) -> Self {
        let owner = actor.and_then(|o| o.owner_player_id);
        Self {
            template: actor
                .map(|o| Cow::Owned(o.identity.template_name.clone()))
                .unwrap_or_default(),
            team_name: actor
                .map(|o| Cow::Owned(o.identity.team_instance_name.clone()))
                .unwrap_or_default(),
            owner,
            team_id: actor.and_then(|o| o.identity.team_instance_id),
            defector: actor.is_some_and(Object::is_undetected_defector),
            producer: actor.and_then(|o| o.work.producer_id),
            launcher: None,
            mask: owner.map_or(0, |pid| 1u32 << pid.min(31)),
        }
    }
}

pub(in crate::game_logic) struct SplashHit {
    pub(in crate::game_logic) plan: DamageVictimHitPlan<ObjectId>,
    pub(in crate::game_logic) shock: Option<Vec3>,
}

struct Blast<'a> {
    splash: &'a Splash,
    source: &'a SplashSource<'a>,
    present: bool,
    pose: Option<SplashPose>,
}

impl Blast<'_> {
    fn cone_allows(&self, position: Vec3) -> bool {
        admission::radius_damage_cone_allows(
            self.splash.angle,
            self.pose.map(|p| swap_height(p.position)),
            self.pose.map(|p| swap_height(p.axis)),
            swap_height(position),
        )
    }

    fn hit(
        &self,
        victim: &Object,
        position: Vec3,
        distance_squared: f32,
        primary: bool,
        equivalent: impl FnOnce() -> bool,
        relationship: impl Fn(RelationQuery) -> SplashRelationship,
    ) -> Option<SplashHit> {
        let weapon = self.splash.weapon;
        // Keep relationship and template lookups lazy. A primary hit or
        // KILLS_SELF may bypass those filters entirely.
        let admission = admission::evaluate_radius_victim_admission(
            self.splash.affects,
            self.present,
            weapon.source_id,
            victim.id,
            primary,
            self.source.producer,
            equivalent,
            || relationship(RelationQuery::Similarity),
            || victim.is_significantly_above_terrain(),
            || relationship(RelationQuery::DamageMask),
        );
        let kill_self = match admission {
            RadiusVictimAdmission::Admit => false,
            RadiusVictimAdmission::KillSelf => true,
            RadiusVictimAdmission::Skip => return None,
        };
        if !self.cone_allows(position) {
            return None;
        }
        let source = self
            .pose
            .filter(|_| self.present)
            .map(|pose| DamageSourceFacts {
                position: swap_height(pose.position),
                x_axis: swap_height(pose.axis),
                producer_id: self.source.producer,
                controlling_player_mask: self.source.mask,
                projectile_launcher_id: self.source.launcher,
            });
        let plan = admission::build_damage_victim_hit(
            victim.id,
            swap_height(position),
            distance_squared,
            kill_self,
            source,
            weapon,
        );
        let shock = admission::evaluate_shockwave_force(
            plan.shock_wave_vector,
            weapon.shock_wave_amount,
            plan.shock_wave_radius,
            plan.shock_wave_taper_off,
        )
        .map(swap_height);
        Some(SplashHit { plan, shock })
    }

    fn impact(
        &self,
        world: &GameLogic,
        victim: &Object,
        position: Vec3,
        distance_squared: f32,
        primary: bool,
        fallback_team: Option<Team>,
    ) -> Option<SplashHit> {
        let equivalent = || {
            crate::game_logic::weapon_bootstrap::receiving_splash_templates_equivalent(
                world.get_templates(),
                &self.source.template,
                &victim.identity.template_name,
            )
        };
        self.hit(
            victim,
            position,
            distance_squared,
            primary,
            equivalent,
            |query| {
                let from = Affiliation {
                    owner: self.source.owner,
                    team: self.source.team_id,
                    name: &self.source.team_name,
                    defector: self.source.defector,
                };
                let to = Affiliation::from(victim);
                let relation = match query {
                    RelationQuery::Similarity => from.towards(world, to),
                    RelationQuery::DamageMask => to.towards(world, from),
                };
                // Only standalone scatter fixtures lack both player identities.
                let Some(team) = fallback_team.filter(|_| {
                    from.owner.is_none()
                        && to.owner.is_none()
                        && relation == SplashRelationship::Neutral
                }) else {
                    return relation;
                };
                if team == victim.team {
                    SplashRelationship::Allies
                } else if victim.team != Team::Neutral
                    && (team != Team::Neutral || matches!(query, RelationQuery::DamageMask))
                {
                    SplashRelationship::Enemies
                } else {
                    SplashRelationship::Neutral
                }
            },
        )
    }
}

impl Splash {
    pub(in crate::game_logic) fn instant_hit(
        &self,
        world: &GameLogic,
        source: &SplashSource<'_>,
        victim: &Object,
        distance_squared: f32,
        fallback_team: Option<Team>,
    ) -> Option<SplashHit> {
        let pose = world
            .objects
            .lookup(&self.weapon.source_id)
            .map(|actor| SplashPose {
                position: actor.get_position(),
                axis: actor.get_transform_matrix().x_axis.truncate(),
            });
        Blast {
            splash: self,
            source,
            present: pose.is_some(),
            pose,
        }
        .impact(
            world,
            victim,
            victim.get_position(),
            distance_squared,
            false,
            fallback_team,
        )
    }
}

pub(in crate::game_logic) struct AreaDamage<'a> {
    secondary_radius: f32,
    splash: Splash,
    source: SplashSource<'a>,
    present: bool,
    pose: Option<SplashPose>,
    position: Vec3,
    primary_victim: Option<ObjectId>,
}

pub(in crate::game_logic) struct AreaContact {
    pub(in crate::game_logic) actor: crate::game_logic::ActorHandle,
    pub(in crate::game_logic) distance_squared: f32,
    pub(in crate::game_logic) position: Vec3,
    pub(in crate::game_logic) exposure: f32,
}

#[derive(Default)]
pub(in crate::game_logic) struct AreaContacts {
    pub(in crate::game_logic) hits: Vec<AreaContact>,
    pub(in crate::game_logic) near_misses: Vec<(crate::game_logic::ActorHandle, Vec3)>,
}

impl<'a> AreaDamage<'a> {
    pub(in crate::game_logic) fn new(
        event: &'a DamageEvent,
        objects: HostObjectRead<'_>,
    ) -> Option<Self> {
        let DamageEvent::Area {
            shooter_id,
            position,
            primary_victim,
            radius_source_present,
            radius_source_id,
            radius_source_producer,
            radius_source_pose,
            damage_at_self,
            radius_source_team_id,
            shooter_owner_player_id,
            shooter_team_instance_name,
            shooter_template,
            damage,
            secondary_damage,
            radius,
            secondary_radius,
            shock_wave_amount,
            shock_wave_radius,
            shock_wave_taper_off,
            radius_damage_affects,
            radius_damage_angle,
            ..
        } = event
        else {
            return None;
        };
        let shooter = objects.lookup(shooter_id);
        let pose = radius_source_pose
            .or_else(|| shooter.map(|o| (o.get_position(), o.unit_direction_xz())))
            .map(|(position, (x, z))| SplashPose {
                position,
                axis: Vec3::new(x, 0., z),
            });
        let detonation = radius_source_pose.filter(|_| *damage_at_self);
        Some(Self {
            secondary_radius: *secondary_radius,
            splash: Splash {
                weapon: DamageHitWeaponFacts {
                    source_id: *radius_source_id,
                    primary_damage: *damage,
                    secondary_damage: *secondary_damage,
                    primary_radius: *radius,
                    shock_wave_amount: *shock_wave_amount,
                    shock_wave_radius: *shock_wave_radius,
                    shock_wave_taper_off: *shock_wave_taper_off,
                },
                affects: *radius_damage_affects,
                angle: *radius_damage_angle,
            },
            source: SplashSource {
                template: Cow::Borrowed(shooter_template),
                team_name: Cow::Borrowed(shooter_team_instance_name),
                owner: *shooter_owner_player_id,
                team_id: *radius_source_team_id,
                defector: *radius_source_present
                    && radius_source_id == shooter_id
                    && shooter.is_some_and(Object::is_undetected_defector),
                producer: *radius_source_producer,
                launcher: (shooter_id != radius_source_id).then_some(*shooter_id),
                mask: 0,
            },
            present: *radius_source_present,
            pose,
            position: detonation.map_or(*position, |(at, _)| at),
            primary_victim: if detonation.is_some() {
                None
            } else {
                *primary_victim
            },
        })
    }

    fn shooter_id(&self) -> ObjectId {
        self.source.launcher.unwrap_or(self.splash.weapon.source_id)
    }

    fn blast(&self) -> Blast<'_> {
        Blast {
            splash: &self.splash,
            source: &self.source,
            present: self.present,
            pose: self.pose,
        }
    }

    pub(in crate::game_logic) fn origin(&self) -> Vec3 {
        self.position
    }

    /// Both terrain-buffer trees and gameplay props use the same damage
    /// bands, pressure falloff, shelter, and material breaking threshold.
    pub(in crate::game_logic) fn tree_load(
        &self, world: &GameLogic, root: Vec3, id: Option<ObjectId>,
        body: &generals_sim::material::PhysicalProfile, distance: f32, reach: f32,
    ) -> Option<f32> {
        if distance >= reach || !self.blast().cone_allows(root) {
            return None;
        }
        let weapon = self.splash.weapon;
        let band = if distance < weapon.primary_radius {
            weapon.primary_damage
        } else {
            weapon.secondary_damage
        };
        let shock = admission::evaluate_shockwave_force(
            swap_height(root - self.position),
            weapon.shock_wave_amount,
            weapon.shock_wave_radius,
            weapon.shock_wave_taper_off,
        )
        .map_or(0., |f| f.length());
        // Shock already includes its authored taper. Don't count the same
        // explosion twice when it supplies both damage and impulse.
        let energy = (band * (1. - distance / reach)).max(shock);
        world.tree_pressure_load(
            self.position,
            weapon.primary_radius,
            self.shooter_id(),
            root,
            id,
            body,
            energy,
        )
    }

    /// Freeze hits and the non-damaging fringe together, before excavation or
    /// casualty callbacks change cover. Keep registered encounter order for hits.
    pub(in crate::game_logic) fn contacts(
        &self,
        world: &mut GameLogic,
        contact: Option<(&crate::game_logic::game_logic::FrameTravel, f32)>,
    ) -> AreaContacts {
        let DamageHitWeaponFacts {
            primary_radius: radius,
            shock_wave_radius,
            shock_wave_amount,
            ..
        } = self.splash.weapon;
        let shooter_id = self.shooter_id();
        let outer = radius.max(self.secondary_radius).max(0.);
        let outer_squared = outer * outer;
        let inner = outer.max(shock_wave_radius);
        let ring = inner * 1.75;
        let fringe = world.rules.motion_rules.enhanced() && shock_wave_amount > 0. && shock_wave_radius > 0.;
        let mut contacts = AreaContacts::default();
        let reach = if fringe { ring } else { outer };
        // The frame's maximum lateral displacement bounds every interpolated
        // pose. Bodies changed after that measurement stay on the exact path.
        let sweep = contact.and_then(|(travel, _)| travel.splash_reach());
        let ids = world.objects.splash_candidates(self.position, reach, sweep);
        let mut lo = self.position;
        let mut hi = self.position;
        let mut candidates = Vec::new();
        for id in ids {
            let Some(obj) = world.objects.get_registered(&id) else { continue };
            let pose = match contact {
                Some((travel, fraction)) => travel.position_at(obj, fraction),
                None => obj.get_position(),
            };
            // Translate the query into the current hull's coordinate frame.
            let origin = self.position + (obj.get_position() - pose);
            let distance_squared = splash_distance_squared(origin, obj);
            let strength = if distance_squared < outer_squared {
                None
            } else if fringe
                && obj.is_kind_of(crate::game_logic::KindOf::Infantry)
                && obj.is_alive()
                && obj.transit.contained_by.is_none()
                && !obj.status.airborne_target
            {
                let d = (pose - self.position).with_y(0.).length();
                if !(d >= inner && d < ring && d > 0.) { continue; }
                Some(shock_wave_amount * 0.35 * (1. - (d - inner) / (ring - inner)))
            } else {
                continue;
            };
            let Some(actor) = world.objects.handle(id) else {
                continue;
            };
            if !world.rules.motion_rules.enhanced() {
                contacts.hits.push(AreaContact {
                    actor,
                    distance_squared,
                    position: pose,
                    exposure: 1.,
                });
                continue;
            }
            lo = lo.min(pose);
            hi = hi.max(pose);
            candidates.push((actor, obj, distance_squared, pose, strength));
        }
        if !candidates.is_empty() {
            let air = world.blast_air_cache(lo, hi);
            for (actor, obj, distance_squared, pose, strength) in candidates {
                let reach = if strength.is_some() { ring } else { radius };
                let exposure = world.blast_exposure_with_cache(
                    self.position, reach, obj, pose, shooter_id, Some(&air),
                );
                if let Some(strength) = strength {
                    // Object.cpp:1811-1822 outward impulse plus equal lift.
                    let away = (pose - self.position).with_y(0.);
                    let push = away / away.length() * (strength * exposure);
                    contacts
                        .near_misses
                        .push((actor, push.with_y(push.length())));
                } else {
                    contacts.hits.push(AreaContact {
                        actor,
                        distance_squared,
                        position: pose,
                        exposure,
                    });
                }
            }
        }
        contacts
            .near_misses
            .sort_unstable_by_key(|(actor, _)| actor.id());
        contacts
    }

    pub(in crate::game_logic) fn impact(
        &self,
        world: &GameLogic,
        victim: &Object,
        distance_squared: f32,
        position: Vec3,
    ) -> Option<(f32, Option<Vec3>)> {
        let hit = self.blast().impact(
            world,
            victim,
            position,
            distance_squared,
            self.primary_victim == Some(victim.id),
            None,
        )?;
        Some((hit.plan.amount, hit.shock))
    }
}
