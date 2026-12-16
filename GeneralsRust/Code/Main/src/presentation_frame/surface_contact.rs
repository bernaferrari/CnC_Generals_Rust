//! Freeze support using the particle/flight grid's healthy layer selection.
//! Main and Sim are Y-up. Only the particle adapter needs a swizzle.
use super::{GameLogic, KindOf};
use generals_sim::environment::{CELL, EnvironmentField, SurfaceMoisture};
use generals_sim::pathfinding::PathfindLayerEnum;
use generals_sim::surface_motion::{Coupling, Motion};
use generals_sim::time::LOGIC_FRAME_TIMESTEP;
use glam::{Vec3, Vec3Swizzles};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct SurfaceContact {
    pub layer: u8,
    pub solid: f32,
    ride_height: f32,
    pub water: Option<f32>,
}

impl SurfaceContact {
    /// A surface locomotor can carry its model origin above its contact
    /// plane. Preserve the actual position for pressure and visibility.
    pub fn ride_height(obj: &crate::game_logic::Object) -> f32 {
        if obj.is_kind_of(KindOf::Aircraft) || obj.is_kind_of(KindOf::Structure) {
            return 0.;
        }
        obj.loco_preferred_height.max(0.)
    }

    pub fn at(world: &GameLogic, position: Vec3, ride_height: f32) -> Option<Self> {
        let owner = world.world_services.terrain();
        let terrain = owner.read().unwrap_or_else(|e| e.into_inner());
        let map = terrain.geometry();
        let ground = world.terrain_ground_with_height_map(position, &map.height_map)?;
        let support = world.pathfinding_system.grid.support_below(
            map.height_map.has_height_map().then_some(map),
            position + Vec3::Y * 0.05,
            ground,
            true,
        );
        let solid = support.height.max(ground);
        let water = support.exposed_water(
            terrain
                .regions()
                .water_height_at_location(position.x, position.z),
        );
        Some(Self {
            layer: support.layer,
            solid,
            ride_height,
            water,
        })
    }

    pub fn height(self) -> f32 {
        self.water.unwrap_or(self.solid)
    }

    pub fn isolated_from_ground(self) -> bool {
        self.layer != PathfindLayerEnum::Ground as u8 && self.water.is_none()
    }

    pub fn apply(self, mut motion: Motion, coupling: Coupling) -> Option<Motion> {
        // The environment texture describes the bed, not a second surface
        // on top of a bridge. A dry deck cannot churn the river below.
        if self.isolated_from_ground() && !matches!(coupling, Coupling::Wing | Coupling::Rotor) {
            return None;
        }
        motion.clearance = motion.position.y - self.height() - self.ride_height;
        motion.in_water = self.water.is_some() && motion.clearance <= 2.;
        Some(motion)
    }
}

pub(super) fn travel_kind(has: impl Fn(KindOf) -> bool) -> Option<Coupling> {
    if has(KindOf::Aircraft) || has(KindOf::Structure) {
        None
    } else if has(KindOf::Vehicle) || has(KindOf::Boat) {
        Some(Coupling::Hull)
    } else if has(KindOf::Infantry) {
        Some(Coupling::Foot)
    } else {
        None
    }
}

/// Consume completed movement before the display can skip a turn. Only the
/// last admitted pose per mover is retained. Never queried by game logic.
#[derive(Default)]
pub(super) struct TravelHistory {
    pub tick: Option<u32>,
    observer: Option<u32>,
    previous: HashMap<u32, (u8, Vec3)>,
    current: HashMap<u32, (u8, Vec3)>,
    movers: Vec<(u32, Coupling, Motion, f32)>,
}

impl TravelHistory {
    pub fn advance(
        &mut self,
        world: &GameLogic,
        player: u32,
        field: &mut EnvironmentField,
        rain: &SurfaceMoisture,
    ) {
        use crate::fow_rendering::ObjectShroudFrame;
        use generals_sim::object::ObjectShroudStatus;
        if self.observer != Some(player) {
            self.previous.clear();
            self.observer = Some(player);
        }
        if self.tick == Some(world.frame) {
            return;
        }
        self.movers.clear();
        {
            let team = super::live_draw_source::receiving_local_team(world, player);
            let shroud = world.world_services.shroud().lock().ok();
            let visibility = ObjectShroudFrame::new(shroud.as_deref(), player);
            let shell = world.isInShellGame();
            for obj in world.host_objects().registered_values() {
                let velocity = obj.movement.velocity;
                if velocity.xz().length_squared() <= 1.
                    || obj.status.destroyed
                    || obj.health.current <= 0.01
                    || obj.status.airborne_target
                    || obj.status.disabled_held
                    || obj.drawable_hidden
                    || obj.contained_by.is_some()
                    || obj.is_effectively_stealthed()
                {
                    continue;
                }
                let Some(kind) = travel_kind(|k| obj.is_kind_of(k)) else {
                    continue;
                };
                let (visible, status) =
                    super::build::object_visibility(world, obj, &visibility, player, team, shell);
                if (!shell && shroud.is_none())
                    || visible.fully_obscures_drawable()
                    || matches!(
                        status,
                        ObjectShroudStatus::Fogged | ObjectShroudStatus::Shrouded
                    )
                {
                    continue;
                }
                self.movers.push((
                    obj.id.0,
                    kind,
                    Motion {
                        position: obj.get_position(),
                        velocity,
                        radius: obj.selection_radius.max(5.),
                        clearance: 0.,
                        in_water: false,
                    },
                    SurfaceContact::ride_height(obj),
                ));
            }
        }
        self.record(world.frame, field, rain, |p, ride| {
            SurfaceContact::at(world, p, ride)
        });
    }

    fn record(
        &mut self,
        tick: u32,
        field: &mut EnvironmentField,
        rain: &SurfaceMoisture,
        support: impl Fn(Vec3, f32) -> Option<SurfaceContact>,
    ) {
        if self.tick == Some(tick) {
            return;
        }
        if self.tick.and_then(|old| old.checked_add(1)) != Some(tick) {
            self.previous.clear();
        }
        self.tick = Some(tick);
        field.advance_on_ground(LOGIC_FRAME_TIMESTEP, rain);
        self.current.clear();
        self.movers.sort_unstable_by_key(|m| m.0);
        for &(id, kind, motion, ride) in &self.movers {
            let end = motion.position;
            if !end.is_finite() || !motion.velocity.is_finite() {
                continue;
            }
            let Some(contact) = support(end, ride) else {
                continue;
            };
            let Some(last) = contact.apply(motion, kind).and_then(|m| m.resolve(kind)) else {
                continue;
            };
            self.current.insert(id, (contact.layer, end));
            // Do not paint a line across a teleport, an unseen interval or
            // an airborne gap. Integrate each short segment at half-cell pitch.
            let start = self
                .previous
                .get(&id)
                .and_then(|&(layer, p)| (layer == contact.layer).then_some(p))
                .filter(|p| {
                    p.distance(end)
                        <= CELL * 0.5 + 2. * motion.velocity.length() * LOGIC_FRAME_TIMESTEP
                })
                .unwrap_or(end);
            let steps = ((start.distance(end) / (CELL * 0.5)).ceil() as u32).clamp(1, 16);
            let dt = LOGIC_FRAME_TIMESTEP / steps as f32;
            for i in 1..=steps {
                let hit = if i == steps {
                    last
                } else {
                    let p = start.lerp(end, i as f32 / steps as f32);
                    let Some(hit) = support(p, ride)
                        .filter(|s| s.layer == contact.layer)
                        .and_then(|surface| {
                            surface.apply(
                                Motion {
                                    position: p,
                                    ..motion
                                },
                                kind,
                            )
                        })
                        .and_then(|m| m.resolve(kind))
                    else {
                        continue;
                    };
                    hit
                };
                hit.deposit(field, dt, |_| false, |_, _| true);
            }
        }
        std::mem::swap(&mut self.previous, &mut self.current);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use generals_sim::{material::Material, surface_motion::Phase};
    use glam::Vec2;

    fn hull(x: f32, z: f32) -> Motion {
        Motion {
            position: Vec3::new(x, 0., z),
            velocity: Vec3::X * 720.,
            radius: 6.,
            clearance: 0.,
            in_water: false,
        }
    }

    #[test]
    fn only_contact_with_exposed_water_sheds_a_wake() {
        let water = SurfaceContact {
            layer: PathfindLayerEnum::Ground as u8,
            ride_height: 0.,
            solid: -12.,
            water: Some(0.),
        };
        let deck = SurfaceContact {
            layer: PathfindLayerEnum::Top as u8,
            ride_height: 0.,
            solid: 12.,
            water: None,
        };
        let wake = |surface: SurfaceContact, y| {
            let mut m = hull(40., 40.);
            m.position.y = y;
            surface
                .apply(m, Coupling::Hull)
                .and_then(|m| m.resolve(Coupling::Hull))
                .and_then(|hit| hit.pressure(Phase::Residual))
                .is_some()
        };
        assert!(wake(water, 0.));
        assert!(!wake(water, 8.));
        let hover = SurfaceContact {
            ride_height: 4.,
            ..water
        };
        assert!(wake(hover, 4.));
        assert!(!wake(hover, 8.));
        assert!(!wake(deck, 12.));
        let mut m = hull(40., 40.);
        m.position.y = 13.;
        assert!(
            deck.apply(m, Coupling::Rotor)
                .unwrap()
                .resolve(Coupling::Rotor)
                .is_none()
        );
    }

    #[test]
    fn tick_path_preserves_turns_and_breaks_at_hidden_intervals() {
        let mut history = TravelHistory::default();
        let mut field = EnvironmentField::new(Vec2::ZERO, 256., 256.);
        field.set_materials(|_| Material::Sand);
        let mut record = |tick, motion: Option<Motion>, field: &mut EnvironmentField| {
            history.movers = motion
                .into_iter()
                .map(|m| (1, Coupling::Hull, m, 0.))
                .collect();
            history.record(tick, field, &SurfaceMoisture::default(), |_, _| {
                Some(SurfaceContact {
                    layer: PathfindLayerEnum::Ground as u8,
                    ride_height: 0.,
                    solid: 0.,
                    water: None,
                })
            });
        };
        record(1, Some(hull(24., 24.)), &mut field);
        record(2, Some(hull(72., 24.)), &mut field);
        record(3, Some(hull(72., 72.)), &mut field);
        let corner = Vec2::new(72., 24.);
        let before = field.sample(corner);
        assert!(before.disturbance > 0.);
        assert!(field.sample(Vec2::new(40., 24.)).disturbance > 0.);
        assert_eq!(field.sample(Vec2::new(40., 56.)).disturbance, 0.);
        record(3, Some(hull(100., 100.)), &mut field);
        assert_eq!(field.sample(corner), before);
        record(4, None, &mut field);
        record(5, Some(hull(120., 72.)), &mut field);
        assert_eq!(field.sample(Vec2::new(104., 72.)).disturbance, 0.);
        record(6, Some(hull(232., 72.)), &mut field);
        assert_eq!(field.sample(Vec2::new(168., 72.)).disturbance, 0.);
    }

    #[test]
    fn wake_and_rotor_spray_cool_the_same_blast_site() {
        let mut field = EnvironmentField::new(Vec2::ZERO, 128., 128.);
        field.set_materials(|p| {
            if p.x < 64. {
                Material::Water
            } else {
                Material::Sand
            }
        });
        let bank = Vec2::new(72., 40.);
        let sea = Vec2::new(56., 40.);
        field.blast(bank, 14., 0.6);
        let hot = field.sample(bank);
        assert!(hot.heat > 0.);
        let surface = SurfaceContact {
            layer: PathfindLayerEnum::Ground as u8,
            ride_height: 0.,
            solid: -12.,
            water: Some(0.),
        };
        let mut m = hull(sea.x, sea.y);
        m.radius = 24.;
        let apply = |field: &mut EnvironmentField, motion, kind| {
            surface
                .apply(motion, kind)
                .unwrap()
                .resolve(kind)
                .unwrap()
                .deposit(field, 0.2, |_| true, |_, _| true);
        };
        apply(&mut field, m, Coupling::Hull);
        let damp = field.sample(bank);
        assert!(damp.heat < hot.heat && damp.wetness > hot.wetness);
        assert!(field.sample(sea).disturbance > 0.);
        m.position.y = 12.;
        m.velocity = Vec3::ZERO;
        apply(&mut field, m, Coupling::Rotor);
        let sprayed = field.sample(bank);
        assert!(sprayed.heat < damp.heat && sprayed.wetness > damp.wetness);
        assert!(sprayed.dust_yield() < hot.dust_yield());
    }
}
