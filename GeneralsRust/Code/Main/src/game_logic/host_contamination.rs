//! Victim geometry and tick planning for persistent weapon fields.
use super::{ObjectId, Team};
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Only living, grounded objects participate. Capture once before damage callbacks
/// can move or destroy victims, preserving the registered object order.
pub(super) struct FieldTarget {
    pub id: ObjectId,
    pub center: Vec3,
    pub radius: f32,
}

pub type ObjectGeometry = (ObjectId, Vec3, Team, bool, f32, f32, bool);

#[derive(Debug, Clone, Copy)]
pub struct FieldHit {
    pub target_id: ObjectId,
    pub damage: f32,
    pub zone_id: u32,
}

#[derive(Debug, Clone)]
pub struct RadiationTickPlan {
    pub zone_id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub hits: Vec<FieldHit>,
}

pub(super) enum FieldTargets {
    Spheres(Vec<FieldTarget>),
    Planar(Vec<(ObjectId, Vec3)>),
}

impl FieldTargets {
    pub fn geometry(objects: &[ObjectGeometry]) -> Self {
        Self::Spheres(
            objects
                .iter()
                .filter_map(|&(id, pos, _, alive, height, radius, airborne)| {
                    (alive && !airborne).then_some(FieldTarget {
                        id,
                        center: pos + Vec3::Y * height,
                        radius,
                    })
                })
                .collect(),
        )
    }

    // Production uses Weapon.cpp FROM_BOUNDINGSPHERE_3D. Point-only queries
    // use inclusive XZ distance and attribute damage to the producer.
    pub fn select<T>(
        &self,
        origin: Vec3,
        radius: f32,
        producer: ObjectId,
        field: Option<ObjectId>,
        hit: impl Fn(ObjectId) -> T,
    ) -> (ObjectId, Vec<T>) {
        match self {
            Self::Spheres(targets) => {
                let hits = targets
                    .iter()
                    .filter(|target| {
                        target.id != producer
                            && Some(target.id) != field
                            && generals_sim::object::sphere_edge_distance_squared(
                                origin.distance_squared(target.center),
                                target.radius,
                            ) < radius * radius
                    })
                    .map(|target| hit(target.id))
                    .collect();
                (field.unwrap_or(producer), hits)
            }
            Self::Planar(targets) => {
                let hits = targets
                    .iter()
                    .filter(|(id, pos)| {
                        let offset = origin - *pos;
                        *id != producer
                            && (offset.x * offset.x + offset.z * offset.z).sqrt() <= radius
                    })
                    .map(|(id, _)| hit(*id))
                    .collect();
                (producer, hits)
            }
        }
    }
}

/// Small and medium radiation fields share the same saved state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RadiationZone {
    pub id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub position: Vec3,
    pub radius: f32,
    pub damage_per_tick: f32,
    pub activate_frame: u32,
    pub expires_frame: u32,
    pub next_tick_frame: u32,
    /// Live OCL field object bound before this zone's first tick.
    #[serde(default)]
    pub object_id: Option<ObjectId>,
    pub total_damage_applied: f32,
    pub damage_applications: u32,
    pub objects_destroyed: u32,
}

pub(super) struct RadiationProfile {
    pub template: &'static str,
    pub max_health: f32,
    pub radius: f32,
    pub damage: f32,
    pub duration: u32,
}

impl RadiationProfile {
    pub fn spawn(
        &self,
        id: u32,
        source_object: ObjectId,
        source_team: Team,
        position: Vec3,
        activate_frame: u32,
    ) -> RadiationZone {
        RadiationZone {
            id,
            source_object,
            source_team,
            position,
            radius: self.radius,
            damage_per_tick: self.damage,
            activate_frame,
            expires_frame: activate_frame.saturating_add(self.duration),
            next_tick_frame: activate_frame,
            object_id: None,
            total_damage_applied: 0.0,
            damage_applications: 0,
            objects_destroyed: 0,
        }
    }
}

impl RadiationZone {
    pub(super) fn bind(zones: &mut [Self], id: u32, object: ObjectId) -> bool {
        let Some(zone) = zones.iter_mut().find(|z| z.id == id) else {
            return false;
        };
        if zone.object_id.is_some() {
            return false;
        }
        zone.object_id = Some(object);
        true
    }

    pub(super) fn prune(zones: &mut Vec<Self>, frame: u32, expirations: &mut u32) {
        let before = zones.len();
        zones.retain(|z| !z.is_expired(frame));
        *expirations = expirations.saturating_add((before - zones.len()) as u32);
    }

    pub fn is_expired(&self, current_frame: u32) -> bool {
        current_frame >= self.expires_frame
    }

    pub fn is_due_tick(&self, current_frame: u32) -> bool {
        !self.is_expired(current_frame) && current_frame >= self.next_tick_frame
    }
}

pub(super) struct RadiationTick {
    pub zone_id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub position: Vec3,
    pub damage: f32,
    pub victims: Vec<ObjectId>,
}

pub(super) fn plan_radiation_ticks(
    zones: &[RadiationZone],
    frame: u32,
    targets: impl FnOnce() -> FieldTargets,
) -> Vec<RadiationTick> {
    let targets = std::cell::LazyCell::new(targets);
    zones
        .iter()
        .filter(|zone| zone.is_due_tick(frame))
        .map(|zone| {
            let (source_object, victims) = targets.select(
                zone.position,
                zone.radius,
                zone.source_object,
                zone.object_id,
                std::convert::identity,
            );
            RadiationTick {
                zone_id: zone.id,
                source_object,
                source_team: zone.source_team,
                position: zone.position,
                damage: zone.damage_per_tick,
                victims,
            }
        })
        .collect()
}

pub(super) fn radiation_hit_plans(
    zones: &[RadiationZone],
    frame: u32,
    targets: impl FnOnce() -> FieldTargets,
) -> Vec<RadiationTickPlan> {
    plan_radiation_ticks(zones, frame, targets)
        .into_iter()
        .map(|tick| RadiationTickPlan {
            zone_id: tick.zone_id,
            source_object: tick.source_object,
            source_team: tick.source_team,
            hits: tick
                .victims
                .into_iter()
                .map(|target_id| FieldHit {
                    target_id,
                    zone_id: tick.zone_id,
                    damage: tick.damage,
                })
                .collect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::host_nuclear_tanks::{HostNuclearTanksRegistry, SMALL_RADIATION_RADIUS};

    #[test]
    fn point_queries_include_the_boundary_and_spheres_use_the_field_as_source() {
        let mut registry = HostNuclearTanksRegistry::new();
        let producer = ObjectId(1);
        let field = ObjectId(2);
        let victim = ObjectId(3);
        let id = registry.spawn_radiation_zone(producer, Team::China, Vec3::ZERO, 0);
        assert!(registry.bind_radiation_object(id, field));
        assert!(!registry.bind_radiation_object(id, victim));
        let edge = Vec3::X * SMALL_RADIATION_RADIUS;
        let planar =
            registry.plan_due_ticks(0, &[(victim, edge + Vec3::Y * 100.0, Team::China, true)]);
        assert_eq!(planar[0].source_object, producer);
        assert_eq!(planar[0].hits[0].target_id, victim);
        let spheres = registry.plan_due_ticks_with_geometry(
            0,
            &[
                (field, Vec3::ZERO, Team::China, true, 0.0, 0.0, false),
                (victim, edge, Team::China, true, 0.0, 0.0, false),
                (ObjectId(4), edge, Team::China, true, 0.0, 1.0, false),
                (ObjectId(5), Vec3::ZERO, Team::China, true, 0.0, 0.0, true),
            ],
        );
        assert_eq!(spheres[0].source_object, field);
        assert_eq!(spheres[0].hits.len(), 1);
        assert_eq!(spheres[0].hits[0].target_id, ObjectId(4));
    }
}
