//! A legacy shot is split across the C++ weapon, projectile behavior, physics
//! body and ProjectileStreamUpdate Xfers. Persist only owned values and IDs.
//! Templates and registered actor handles always come from the receiving world.

use super::interception::{FlightActor, SavedBody};
use super::shell_flight::Flight;
use super::streams::{StreamRecord, Streams};
use super::weapon_instance_combat::{LiveProjectile, Recipient};
use super::{WeaponBonus, WeaponBonusField, WeaponDelayedDamageInfo as Impact, WeaponTemplate};
use crate::common::{INVALID_ID, ObjectID};
use crate::object::Object;
use crate::system::engine_stores::WorldServices;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock, Weak};

/// Serializable continuation of one world's legacy combat driver. It never
/// advances the independent host projectile arena.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WeaponContinuation {
    frame: u32,
    next_id: ObjectID,
    delayed: Vec<SavedImpact>,
    shots: Vec<SavedShot>,
    streams: Vec<StreamRecord>,
    #[serde(default)]
    defenses: Vec<super::point_defense::SavedDefense>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SavedShot {
    id: ObjectID,
    updated: u32,
    flight: Flight,
    body: Option<SavedBody>,
    payload: Option<SavedImpact>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SavedImpact {
    frame: u32,
    template: String,
    origin: ObjectID,
    launcher_present: bool,
    target: Option<ObjectID>,
    point: Vec3,
    bonus: [f32; 5],
}

const FIELDS: [WeaponBonusField; 5] = [
    WeaponBonusField::Damage,
    WeaponBonusField::Radius,
    WeaponBonusField::Range,
    WeaponBonusField::RateOfFire,
    WeaponBonusField::PreAttack,
];

type Actor = Arc<RwLock<Object>>;

impl SavedImpact {
    fn capture(world: &WorldServices, hit: &Impact) -> Self {
        let launcher_present = hit.origin != INVALID_ID
            && world
                .object_registry()
                .get_object(hit.origin)
                .is_some_and(|actor| hit.launcher.ptr_eq(&Arc::downgrade(&actor)));
        Self {
            frame: hit.frame,
            template: hit.template.name.clone(),
            origin: hit.origin,
            launcher_present,
            target: hit
                .target
                .as_ref()
                .and_then(|target| target.resolve(world).map(|_| target.id)),
            point: hit.point,
            bonus: FIELDS.map(|field| hit.bonus.get_field(field)),
        }
    }

    fn validate(&self) -> Result<(), String> {
        if self.template.trim().is_empty()
            || self.target == Some(INVALID_ID)
            || self.launcher_present && self.origin == INVALID_ID
            || !self.point.length_squared().is_finite()
            || !self.bonus.iter().all(|value| value.is_finite())
        {
            return Err("invalid saved weapon impact".into());
        }
        Ok(())
    }

    fn restore(
        &self,
        template: Arc<WeaponTemplate>,
        resolve: impl Fn(ObjectID) -> Option<Actor>,
    ) -> Impact {
        let mut bonus = WeaponBonus::new();
        for (field, value) in FIELDS.into_iter().zip(self.bonus) {
            bonus.set_field(field, value);
        }
        Impact {
            frame: self.frame,
            template,
            origin: self.origin,
            launcher: if self.launcher_present {
                resolve(self.origin)
                    .as_ref()
                    .map(Arc::downgrade)
                    .unwrap_or_default()
            } else {
                Weak::new()
            },
            target: self.target.and_then(|id| {
                resolve(id).map(|actor| Recipient {
                    id,
                    actor: Arc::downgrade(&actor),
                })
            }),
            point: self.point,
            bonus,
        }
    }
}

impl WeaponContinuation {
    /// Capture in delivery order at a frame boundary, without ticking or
    /// resolving outstanding impacts. Empty worlds need no content catalog.
    pub fn capture(world: &WorldServices) -> Result<Option<Self>, String> {
        let cell = world.weapon_store();
        let guard = cell.read();
        let Some(store) = guard.as_ref() else {
            return Ok(None);
        };
        let defenses = super::point_defense::capture(world, &store.defenses);
        if defenses.is_empty()
            && store.projectiles.is_empty()
            && store.streams.is_empty()
            && store.delayed_damage_info.is_empty()
        {
            return Ok(None);
        }
        let (frame, next_id) = world.projectile_clock();
        let impact = |hit: &Impact| SavedImpact::capture(world, hit);
        let mut shots = Vec::with_capacity(store.projectiles.len());
        for shot in &store.projectiles {
            shots.push(SavedShot {
                id: shot.id,
                updated: shot.updated,
                flight: shot.flight.clone(),
                body: shot.actor.as_ref().map(FlightActor::snapshot).transpose()?,
                payload: shot.payload.as_ref().map(impact),
            });
        }
        let saved = Self {
            frame,
            next_id,
            defenses,
            shots,
            streams: store.streams.capture(world)?,
            delayed: store.delayed_damage_info.iter().map(impact).collect(),
        };
        saved.validate()?;
        Ok(Some(saved))
    }

    fn impacts(&self) -> impl Iterator<Item = &SavedImpact> {
        self.delayed
            .iter()
            .chain(self.shots.iter().filter_map(|shot| shot.payload.as_ref()))
    }

    /// Reject corrupt paths and duplicate identities before installing actors.
    pub fn validate(&self) -> Result<(), String> {
        if self.next_id == INVALID_ID {
            return Err("invalid projectile ID cursor".into());
        }
        super::point_defense::validate(&self.defenses)?;
        let mut flights = HashSet::with_capacity(self.shots.len());
        for shot in &self.shots {
            if shot.id == INVALID_ID
                || !flights.insert(shot.id)
                || shot
                    .body
                    .is_some_and(|body| !body.is_valid() || shot.payload.is_none())
                || shot
                    .payload
                    .as_ref()
                    .is_some_and(|hit| hit.frame > shot.updated)
            {
                return Err("invalid saved projectile".into());
            }
            shot.flight.validate_saved(shot.payload.is_some())?;
        }
        for impact in self.impacts() {
            impact.validate()?;
        }
        let mut ids = flights.clone();
        let mut slots = HashSet::new();
        for stream in &self.streams {
            stream.validate(&mut ids, &flights, &mut slots)?;
        }
        if ids.contains(&self.next_id) {
            return Err("projectile cursor collides with live identity".into());
        }
        Ok(())
    }

    /// Resolve names exactly as DumbProjectileBehavior::xfer does. The
    /// receiving store can be replaced while retaining an outgoing roster.
    fn resolve_catalog(
        &self,
        world: &WorldServices,
    ) -> Result<HashMap<&str, Arc<WeaponTemplate>>, String> {
        let cell = world.weapon_store();
        let guard = cell.read();
        let store = guard.as_ref().ok_or("missing receiving weapon catalog")?;
        let mut templates = HashMap::new();
        for impact in self.impacts() {
            let template = store
                .find_weapon_template(&impact.template)
                .ok_or_else(|| format!("unknown saved weapon {}", impact.template))?;
            templates.insert(impact.template.as_str(), Arc::clone(template));
        }
        let outgoing: HashMap<_, _> = store
            .projectiles
            .iter()
            .filter_map(|old| old.actor.as_ref().map(|actor| (old.id, actor.object())))
            .collect();
        for shot in &self.shots {
            if let Some(existing) = world.object_registry().get_object(shot.id)
                && !outgoing
                    .get(&shot.id)
                    .is_some_and(|actor| Arc::ptr_eq(actor, &existing))
            {
                return Err("saved projectile ID is in use".into());
            }
        }
        Ok(templates)
    }

    fn restore_bodies(
        &self,
        world: &Arc<WorldServices>,
        templates: &HashMap<&str, Arc<WeaponTemplate>>,
    ) -> Result<HashMap<ObjectID, FlightActor>, String> {
        let mut actors = HashMap::new();
        for shot in &self.shots {
            if let (Some(body), Some(hit)) = (shot.body, &shot.payload) {
                let actor = FlightActor::restore(
                    world,
                    shot.id,
                    &templates[hit.template.as_str()],
                    shot.flight.position(),
                    body,
                )?;
                actors.insert(shot.id, actor);
            }
        }
        Ok(actors)
    }

    /// Install after actor and content admission. Preparing bodies and resolving
    /// templates is fallible, so do it before replacing the receiving queues.
    pub fn restore(world: &Arc<WorldServices>, saved: Option<&Self>) -> Result<(), String> {
        let cell = world.weapon_store();
        let Some(saved) = saved else {
            if let Some(store) = cell.write().as_mut() {
                store.clear_pending_fire();
            }
            return Ok(());
        };
        saved.validate()?;
        let templates = saved.resolve_catalog(world)?;
        let mut actors = saved.restore_bodies(world, &templates)?;
        // Point defense can itself have a pending impact against a missile.
        // Rebind to the new body even while the old registry is still installed.
        let bodies: HashMap<_, _> = actors
            .iter()
            .map(|(&id, actor)| (id, Arc::clone(actor.object())))
            .collect();
        let restore = |hit: &SavedImpact| {
            hit.restore(Arc::clone(&templates[hit.template.as_str()]), |id| {
                bodies
                    .get(&id)
                    .cloned()
                    .or_else(|| world.object_registry().get_object(id))
            })
        };
        let defenses = super::point_defense::restore(world, &saved.defenses, &bodies)?;
        let delayed = saved.delayed.iter().map(restore).collect();
        let shots: Vec<_> = saved
            .shots
            .iter()
            .map(|shot| LiveProjectile {
                id: shot.id,
                updated: shot.updated,
                flight: shot.flight.clone(),
                actor: actors.remove(&shot.id),
                payload: shot.payload.as_ref().map(restore),
            })
            .collect();

        let mut guard = cell.write();
        let store = guard.as_mut().ok_or("missing receiving weapon catalog")?;
        let mut streams = Streams::restore(world, &saved.streams)?;
        let presentation = if streams.is_empty() {
            None
        } else {
            Some(streams.refresh(
                &shots.iter().map(LiveProjectile::sample).collect(),
                saved.frame,
            ))
        };
        store.defenses = defenses;
        store.projectiles = shots;
        store.delayed_damage_info = delayed;
        store.streams = streams;
        world.restore_projectile_clock(saved.frame, saved.next_id);
        for actor in store
            .projectiles
            .iter()
            .filter_map(|shot| shot.actor.as_ref())
        {
            actor.register();
        }
        drop(guard);
        if let Some(frame) = presentation {
            frame.publish(world);
        }
        Ok(())
    }
}
