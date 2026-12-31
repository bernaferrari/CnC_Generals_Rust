//! Weapon.cpp:2388 and ProjectileStreamUpdate.cpp:45–183. The weapon retains
//! the stream ID, while the receiving store owns the ring and its lifetime.
//! Only completed W3D lines cross the presentation boundary.

use super::{WeaponSlotType, WeaponStore, WeaponTemplate};
use crate::common::{INVALID_ID, KindOf, ObjectID};
use crate::helpers::ProjectileStreamState as Geometry;
use crate::object::Object;
use crate::object::draw::w3d_projectile_stream_draw::{
    W3DProjectileStreamDrawModuleData as Style, stream_lines,
};
use crate::system::engine_stores::WorldServices;
use generals_game_domain::ObjectId;
use generals_sim::combat::projectile_stream::{
    ProjectileStreamState, STREAM_HOLE, skim_stream_points_for_vehicle,
};
use glam::{Vec3, Vec3Swizzles};
use std::collections::BTreeMap;
use std::sync::{Arc, RwLock, Weak};

#[derive(Clone, Debug)]
pub struct VisibleProjectileStream {
    pub shooter_id: ObjectID,
    pub stream_name: String,
    pub target_id: Option<ObjectID>,
    pub geometry: Geometry,
}

#[derive(Debug, Default)]
pub struct ProjectileVisuals {
    pub flights: Vec<super::VisibleProjectile>,
    pub streams: Vec<VisibleProjectileStream>,
}

impl WeaponStore {
    /// Observe both halves of a frame under the same read guard. A render
    /// publication never advances either the legacy or the host simulation.
    pub fn projectile_visuals(world: &WorldServices) -> ProjectileVisuals {
        let cell = world.weapon_store();
        let guard = cell.read();
        let Some(store) = guard.as_ref() else {
            return ProjectileVisuals::default();
        };
        ProjectileVisuals {
            flights: store
                .projectiles
                .iter()
                .filter_map(|shot| shot.visible())
                .collect(),
            streams: store.streams.visible(),
        }
    }

    pub fn visible_projectile_streams(world: &WorldServices) -> Vec<VisibleProjectileStream> {
        let cell = world.weapon_store();
        let guard = cell.read();
        guard
            .as_ref()
            .map(|store| store.streams.visible())
            .unwrap_or_default()
    }
}

#[derive(Debug, Default)]
pub(super) struct Streams {
    active: BTreeMap<ObjectID, Stream>,
}

#[derive(Debug)]
struct Stream {
    source: Arc<Source>,
    state: ProjectileStreamState,
    visible: Option<VisibleProjectileStream>,
}

/// The Arc identifies this particular equipped weapon, even across a reset
/// followed by reuse of the same numeric stream, shooter and slot IDs.
#[derive(Debug)]
struct Source {
    shooter: ObjectID,
    actor: Weak<RwLock<Object>>,
    slot: WeaponSlotType,
    style: Option<Style>,
}

impl Source {
    fn registered(&self, world: &WorldServices) -> Option<Arc<RwLock<Object>>> {
        let actor = world.object_registry().get_object(self.shooter)?;
        self.actor.ptr_eq(&Arc::downgrade(&actor)).then_some(actor)
    }
}

mod continuation;
pub(super) use continuation::StreamRecord;

fn stream_style(world: &WorldServices, name: &str) -> Option<Option<Style>> {
    let template = world
        .common()
        .thing_factory
        .try_lock()?
        .as_ref()?
        .find_effective_template(name)?;
    if !template.get_behavior_module_info().iter().any(|entry| {
        entry
            .name
            .as_str()
            .eq_ignore_ascii_case("ProjectileStreamUpdate")
    }) {
        return None;
    }
    let style = template
        .get_draw_module_info()
        .iter()
        .find_map(|entry| entry.data.read().as_any().downcast_ref::<Style>().cloned());
    Some(style)
}

impl Streams {
    fn visible(&self) -> Vec<VisibleProjectileStream> {
        self.active
            .values()
            .filter_map(|stream| stream.visible.clone())
            .collect()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.active.is_empty()
    }

    pub(super) fn clear(&mut self) {
        self.active.clear();
    }

    pub(super) fn add(
        &mut self,
        world: &Arc<WorldServices>,
        weapon: &WeaponTemplate,
        shooter: ObjectID,
        slot: WeaponSlotType,
        prior_stream_id: ObjectID,
        projectile: ObjectID,
        start: Vec3,
        target: Option<ObjectID>,
        goal: Vec3,
        frame: u32,
    ) -> ObjectID {
        let name = weapon.projectile_stream_name.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("NONE") || projectile == INVALID_ID {
            return INVALID_ID;
        }
        let Some(actor) = world.object_registry().get_object(shooter) else {
            return INVALID_ID;
        };
        let actor = Arc::downgrade(&actor);
        let reusable = self.active.get_mut(&prior_stream_id).filter(|stream| {
            stream.source.shooter == shooter
                && stream.source.slot == slot
                && stream.source.actor.ptr_eq(&actor)
                && stream.state.stream_name == name
        });
        let (id, stream) = if let Some(stream) = reusable {
            (prior_stream_id, stream)
        } else {
            let Some(style) = stream_style(world, name) else {
                return INVALID_ID;
            };
            // An imported or wrapped object cursor must never join a shot to
            // another weapon's surviving stream.
            let entry = loop {
                let id = world.allocate_projectile_id();
                if let std::collections::btree_map::Entry::Vacant(entry) = self.active.entry(id) {
                    break entry;
                }
            };
            let id = *entry.key();
            let stream = entry.insert(Stream {
                source: Arc::new(Source {
                    shooter,
                    actor,
                    slot,
                    style,
                }),
                state: ProjectileStreamState::new(name.to_owned()),
                visible: None,
            });
            (id, stream)
        };
        let state = &mut stream.state;
        let target = target.filter(|&id| id != INVALID_ID).map(ObjectId);
        // Sim handles changing IDs and changing positions. Switching between
        // target kinds also breaks a line in ProjectileStreamUpdate::addProjectile.
        if (target.is_some() && state.target_pos.is_some())
            || (target.is_none() && state.target_id.is_some() && goal != Vec3::ZERO)
        {
            state.add_point(STREAM_HOLE, None, None, frame);
        }
        state.add_projectile_point(
            start,
            Some(ObjectId(projectile)),
            target,
            target.is_none().then_some(goal),
            frame,
        );
        id
    }

    /// Refresh the ring in simulation order. Actor reads and draw preparation
    /// happen after releasing the store's write guard.
    pub(super) fn refresh(&mut self, live: &BTreeMap<ObjectID, Vec3>, frame: u32) -> Presentation {
        let mut samples = Vec::with_capacity(self.active.len());
        for (&id, stream) in &mut self.active {
            let state = &mut stream.state;
            state.cull_dead_projectiles(|pid| live.contains_key(&pid.0));
            for (pos, pid) in state.points.iter_mut().zip(&state.point_projectile_ids) {
                if let Some(pos_now) = pid.and_then(|pid| live.get(&pid.0)) {
                    *pos = *pos_now;
                }
            }
            samples.push(Sample {
                id,
                source: Arc::clone(&stream.source),
                points: state.points.clone(),
            });
        }
        Presentation { samples, frame }
    }
}

struct Sample {
    id: ObjectID,
    source: Arc<Source>,
    points: Vec<Vec3>,
}

pub(super) struct Presentation {
    samples: Vec<Sample>,
    frame: u32,
}

impl Presentation {
    pub(super) fn publish(self, world: &Arc<WorldServices>) {
        if self.samples.is_empty() {
            return;
        }
        let prepared: Vec<_> = self
            .samples
            .into_iter()
            .map(|mut sample| {
                let keep = sample.observe_owner(world);
                let lines = sample
                    .source
                    .style
                    .as_ref()
                    .map(|style| stream_lines(&sample.points, style.max_segments));
                (sample.id, sample.source, keep, lines)
            })
            .collect();
        let cell = world.weapon_store();
        let mut guard = cell.write();
        let Some(store) = guard.as_mut() else {
            return;
        };
        for (id, source, keep, lines) in prepared {
            let Some(stream) = store.streams.active.get_mut(&id) else {
                continue;
            };
            if !Arc::ptr_eq(&stream.source, &source) || stream.state.last_frame > self.frame {
                continue;
            }
            if !keep {
                store.streams.active.remove(&id);
                continue;
            }
            stream.visible = lines
                .filter(|lines| !lines.is_empty())
                .zip(source.style.as_ref())
                .map(|(lines, style)| VisibleProjectileStream {
                    shooter_id: source.shooter,
                    stream_name: stream.state.stream_name.clone(),
                    target_id: stream.state.target_id.map(|id| id.0),
                    geometry: Geometry {
                        lines,
                        texture_name: style.texture_name.clone(),
                        width: style.width,
                        tile_factor: style.tile_factor,
                        scroll_rate: style.scroll_rate,
                    },
                });
        }
    }
}

impl Sample {
    /// A retired launcher can leave shots in flight. Conversely an equipped
    /// launcher keeps its empty stream across arbitrary gaps between volleys.
    fn observe_owner(&mut self, world: &WorldServices) -> bool {
        let Some(actor) = self.source.registered(world) else {
            return !self.points.is_empty();
        };
        let Ok(owner) = actor.try_read() else {
            return true;
        };
        if self.points.is_empty() {
            return owner
                .get_weapon_in_slot(self.source.slot)
                .is_some_and(|weapon| weapon.projectile_stream_id == self.id);
        }
        if owner.is_kind_of(KindOf::Vehicle) {
            // The shared simulation skim uses Y up. GameLogic uses Z up.
            for point in &mut self.points {
                *point = point.xzy();
            }
            let shape = owner.get_geometry_info();
            self.points = skim_stream_points_for_vehicle(
                &self.points,
                owner.get_position().xzy(),
                shape.get_max_height_above_position(),
                shape.get_major_radius(),
            );
            for point in &mut self.points {
                *point = point.xzy();
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{DefaultThingTemplate, GeometryInfo};
    use crate::contain_module_overrides::register_native_module_data_catalog;
    use crate::system::engine_stores::{new_world_services, with_world_services};
    use crate::weapon::{Weapon, WeaponTemplateSet};
    use game_engine::common::name_key_generator::NameKeyNamespace;
    use game_engine::common::system::GeometryType;
    use game_engine::common::thing::{module_factory::ModuleFactory, thing_factory::ThingFactory};

    const SHOOTER: ObjectID = 70;
    const SLOT: WeaponSlotType = WeaponSlotType::Primary;

    fn mount(world: &Arc<WorldServices>) {
        let mut template = DefaultThingTemplate::new("Dragon".into());
        template.add_kind_of(KindOf::Vehicle);
        let mut actor = Object::new_test_from_template(SHOOTER, 100.0, Arc::new(template));
        actor.bind_owner_world_for_test(world);
        let mut geometry = GeometryInfo::default();
        geometry
            .shape
            .set(GeometryType::Cylinder, false, 4.0, 2.0, 2.0);
        actor.set_geometry_info(geometry);
        let mut rule = WeaponTemplate::new("Spray".into());
        rule.projectile_stream_name = "Hose".into();
        let mut set = WeaponTemplateSet::new();
        set.weapon_templates[SLOT as usize] = Some(Arc::new(rule));
        actor.weapon_set.add_weapon_template_set(set);
        actor.weapon_set.refresh(0);
        world
            .object_registry()
            .register_object(SHOOTER, &Arc::new(RwLock::new(actor)));
    }

    fn world() -> Arc<WorldServices> {
        let world = new_world_services();
        let mut catalog = ModuleFactory::new_receiving(NameKeyNamespace::new());
        register_native_module_data_catalog(&mut catalog).unwrap();
        let mut templates = ThingFactory::new();
        let ini = "Object Hose
            Draw = W3DProjectileStreamDraw ModuleTag_Draw
                Texture = Fire.tga
                Width = 4
                TileFactor = 2
                ScrollRate = 0.75
                MaxSegments = 5
            End
            Behavior = ProjectileStreamUpdate ModuleTag_Stream
            End
        End";
        assert_eq!(
            templates.load_ini_text_with_module_factory(ini, &mut catalog),
            1
        );
        *world.common().thing_factory.lock() = Some(templates);
        *world.weapon_store().write() = Some(WeaponStore::new());
        mount(&world);
        world
    }

    fn add(world: &Arc<WorldServices>, projectile: ObjectID, target: Option<ObjectID>) -> ObjectID {
        let actor = world.object_registry().get_object(SHOOTER).unwrap();
        let mut owner = actor.write().unwrap();
        let gun = owner.get_weapon_in_slot_mut(SLOT).unwrap();
        let id = world.weapon_store().write().as_mut().unwrap().streams.add(
            world,
            gun.get_template(),
            SHOOTER,
            SLOT,
            gun.projectile_stream_id,
            projectile,
            Vec3::ZERO,
            target,
            Vec3::X,
            1,
        );
        assert_ne!(id, INVALID_ID);
        gun.projectile_stream_id = id;
        id
    }

    fn refresh(world: &Arc<WorldServices>, ids: &[ObjectID]) {
        let live = ids
            .iter()
            .map(|&id| (id, Vec3::new((id - 100) as f32, 0.0, 1.0)))
            .collect();
        let batch = world
            .weapon_store()
            .write()
            .as_mut()
            .unwrap()
            .streams
            .refresh(&live, 2);
        batch.publish(world);
    }

    fn count(world: &WorldServices) -> usize {
        world
            .weapon_store()
            .read()
            .as_ref()
            .unwrap()
            .streams
            .active
            .len()
    }

    #[test]
    fn moving_projectiles_use_authored_draw_data_roof_skim_holes_and_segment_cap() {
        let owner = world();
        let peer = world();
        with_world_services(&peer, || {
            let stream = add(&owner, 101, Some(10));
            assert_eq!(stream, add(&owner, 102, Some(10)));
            assert_eq!(stream, add(&owner, 103, Some(11)));
            assert_eq!(stream, add(&owner, 104, Some(11)));
            refresh(&owner, &[101, 102, 103, 104]);
            assert!(WeaponStore::visible_projectile_streams(&peer).is_empty());
            let rows = WeaponStore::visible_projectile_streams(&owner);
            assert_eq!(rows.len(), 1);
            let row = &rows[0];
            assert_eq!((row.shooter_id, row.target_id), (SHOOTER, Some(11)));
            let shape = &row.geometry;
            assert_eq!(shape.texture_name.as_str(), "Fire.tga");
            assert_eq!(
                (shape.width, shape.tile_factor, shape.scroll_rate),
                (4.0, 2.0, 0.75)
            );
            assert_eq!(
                shape.lines,
                [
                    vec![Vec3::new(1., 0., 4.5), Vec3::new(2., 0., 4.5)],
                    vec![Vec3::new(3., 0., 4.5), Vec3::new(4., 0., 1.)]
                ]
            );
            add(&owner, 105, None);
            add(&owner, 106, None);
            refresh(&owner, &[101, 102, 103, 104, 105, 106]);
            let rows = WeaponStore::visible_projectile_streams(&owner);
            assert_eq!(rows[0].target_id, None);
            assert_eq!(rows[0].geometry.lines.len(), 2);
            assert_eq!(rows[0].geometry.lines[0][0].x, 3.0);
            refresh(&owner, &[101, 102, 103, 105, 106]);
            let rows = WeaponStore::visible_projectile_streams(&owner);
            assert_eq!(rows[0].geometry.lines.len(), 1);
            assert_eq!(rows[0].geometry.lines[0][0].x, 5.);
        });
    }

    #[test]
    fn empty_equipped_stream_survives_but_replacing_the_shooter_preserves_only_live_old_shots() {
        let world = world();
        let first = add(&world, 101, None);
        refresh(&world, &[]);
        assert_eq!(count(&world), 1);
        assert_eq!(add(&world, 102, None), first);
        add(&world, 103, None);
        let retained = world.object_registry().get_object(SHOOTER).unwrap();
        mount(&world);
        let second = add(&world, 104, None);
        assert_ne!(second, first);
        refresh(&world, &[102, 103, 104]);
        assert_eq!(count(&world), 2);
        let rows = WeaponStore::visible_projectile_streams(&world);
        assert_eq!(rows[0].geometry.lines[0][0].z, 1.0);
        drop(retained);
        refresh(&world, &[104]);
        assert_eq!(count(&world), 1);
        world.object_registry().unregister_object(SHOOTER);
        refresh(&world, &[]);
        assert_eq!(count(&world), 0);
        assert!(WeaponStore::visible_projectile_streams(&world).is_empty());
    }

    #[test]
    fn replacing_the_weapon_in_place_starts_a_new_line_without_stealing_the_old_shots() {
        let world = world();
        let first = add(&world, 101, None);
        add(&world, 102, None);
        {
            let actor = world.object_registry().get_object(SHOOTER).unwrap();
            let mut owner = actor.write().unwrap();
            let gun = owner.get_weapon_in_slot_mut(SLOT).unwrap();
            *gun = Weapon::new(Arc::clone(gun.get_template()), SLOT);
        }
        let second = add(&world, 103, None);
        assert_ne!(first, second);
        add(&world, 104, None);
        refresh(&world, &[101, 102, 103, 104]);
        let rows = WeaponStore::visible_projectile_streams(&world);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].geometry.lines[0][0].x, 1.);
        assert_eq!(rows[1].geometry.lines[0][0].x, 3.);
        refresh(&world, &[]);
        assert_eq!(count(&world), 1);
        assert_eq!(add(&world, 105, None), second);
    }

    #[test]
    fn stale_publication_after_reset_cannot_borrow_a_peer_world_or_revive_a_stream() {
        let owner = world();
        let peer = world();
        let id = add(&owner, 101, None);
        assert_eq!(id, add(&peer, 101, None));
        add(&owner, 102, None);
        let live = BTreeMap::from([(101, Vec3::X), (102, Vec3::Y)]);
        let pending = || {
            owner
                .weapon_store()
                .write()
                .as_mut()
                .unwrap()
                .streams
                .refresh(&live, 2)
        };
        pending().publish(&peer);
        assert!(WeaponStore::visible_projectile_streams(&peer).is_empty());
        let stale = pending();
        owner
            .weapon_store()
            .write()
            .as_mut()
            .unwrap()
            .reset()
            .unwrap();
        stale.publish(&owner);
        assert_eq!(count(&owner), 0);
        assert!(WeaponStore::visible_projectile_streams(&owner).is_empty());
    }
}
