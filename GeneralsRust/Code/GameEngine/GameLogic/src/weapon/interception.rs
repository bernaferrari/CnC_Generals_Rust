//! A live projectile with an ActiveBody is an ordinary damage recipient.
//! The flight owns movement and lifetime, the registry only exposes the actor
//! to the existing WeaponSet targeting and Body damage paths.

mod contact;
pub(super) use contact::ContactScene;

use super::{WeaponTemplate, weapon_instance_combat::impact_lock_error};
use crate::common::{Coord3D, ObjectID};
use crate::object::body::active_body::ActiveBodyModuleData;
use crate::object::registry::ObjectRegistry;
use crate::object::{Object, ObjectError};
use crate::system::engine_stores::WorldServices;
use crate::team::{TEAM_ID_INVALID, Team, TeamID};
use game_engine::common::thing::module::CapturedModuleData;
use std::sync::{Arc, RwLock, Weak};

/// Object.cpp:4042,4102. A projectile keeps its own allegiance after
/// capture or destruction of its launcher.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct SavedBody {
    health: f32,
    team: Option<TeamID>,
}

impl SavedBody {
    pub(super) fn is_valid(self) -> bool {
        self.health.is_finite() && self.health >= 0.0 && self.team != Some(TEAM_ID_INVALID)
    }
}

#[derive(Debug)]
pub(super) struct FlightActor {
    id: ObjectID,
    registry: Weak<ObjectRegistry>,
    object: Arc<RwLock<Object>>,
}

impl FlightActor {
    pub(super) fn prepare(
        world: &Arc<WorldServices>,
        id: ObjectID,
        rule: &WeaponTemplate,
        team: Option<Arc<RwLock<Team>>>,
        position: Coord3D,
    ) -> Result<Option<Self>, String> {
        let template = world
            .common()
            .thing_factory
            .try_lock()
            .ok_or("projectile definitions busy")?
            .as_ref()
            .and_then(|factory| factory.find_effective_template(rule.projectile_name.trim()))
            .ok_or("missing projectile template")?;
        let Some(module) = template
            .get_behavior_module_info()
            .iter()
            .find(|entry| entry.name.as_str().eq_ignore_ascii_case("ActiveBody"))
        else {
            // Inert shells do not acquire an artificial health pool.
            return Ok(None);
        };
        let data = {
            let data = module.data.read();
            if let Some(body) = data.downcast_ref::<ActiveBodyModuleData>() {
                body.clone()
            } else if let Some(fields) = data.downcast_ref::<CapturedModuleData>() {
                let number = |key| {
                    fields
                        .field(key)
                        .map(str::parse::<f32>)
                        .transpose()
                        .map_err(|e| e.to_string())
                };
                let max_health = number("MaxHealth")?.ok_or("ActiveBody requires MaxHealth")?;
                ActiveBodyModuleData {
                    max_health,
                    initial_health: number("InitialHealth")?.unwrap_or(max_health),
                    ..Default::default()
                }
            } else {
                return Err("invalid projectile ActiveBody data".into());
            }
        };
        let template = crate::helpers::adapt_owned_thing_template(template);
        let object = Object::projectile_body(world, id, template, team, data, position)?;
        Ok(Some(Self {
            id,
            registry: Arc::downgrade(world.object_registry()),
            object: Arc::new(RwLock::new(object)),
        }))
    }

    pub(super) fn restore(
        world: &Arc<WorldServices>,
        id: ObjectID,
        template: &WeaponTemplate,
        position: Coord3D,
        saved: SavedBody,
    ) -> Result<Self, String> {
        let team = saved
            .team
            .map(|team_id| {
                world
                    .team_factory()
                    .with_read_without_flushing(|factory| factory.instances().find_by_id(team_id))
                    .map_err(|_| "projectile team roster unavailable")?
                    .ok_or_else(|| format!("missing saved projectile team {team_id}"))
            })
            .transpose()?;
        let actor = Self::prepare(world, id, template, team, position)?
            .ok_or("missing saved projectile body")?;
        {
            let object = actor.object.read().map_err(|_| "invalid projectile")?;
            let body = object.get_body_module().ok_or("missing projectile body")?;
            let mut body = body.lock().map_err(|_| "invalid projectile body")?;
            if saved.health > body.get_max_health() {
                return Err("saved projectile health out of range".into());
            }
            let delta = saved.health - body.get_health();
            body.internal_change_health(delta)
                .map_err(|e| e.to_string())?;
        }
        Ok(actor)
    }

    pub(super) fn snapshot(&self) -> Result<SavedBody, String> {
        let actor = self
            .object
            .try_read()
            .map_err(|_| "projectile busy during save")?;
        Ok(SavedBody {
            health: Self::read_health(&actor).map_err(|err| err.to_string())?,
            team: actor.get_team_id(),
        })
    }

    // The general Object query returns zero when the body is busy. That is
    // not a death event and must neither retire the flight nor corrupt a save.
    fn read_health(actor: &Object) -> Result<f32, ObjectError> {
        let body = actor.get_body_module().ok_or(ObjectError::NoBodyModule)?;
        Ok(body.try_lock().map_err(impact_lock_error)?.get_health())
    }

    pub(super) fn object(&self) -> &Arc<RwLock<Object>> {
        &self.object
    }

    pub(super) fn register(&self) {
        if let Some(registry) = self.registry.upgrade() {
            registry.register_object(self.id, &self.object);
        }
    }

    /// Lock before advancing so a contended actor can retry this whole frame.
    pub(super) fn live(
        &self,
    ) -> Result<Option<std::sync::RwLockWriteGuard<'_, Object>>, ObjectError> {
        let current = self.registry.upgrade().and_then(|r| r.get_object(self.id));
        if !current.is_some_and(|actor| Arc::ptr_eq(&actor, &self.object)) {
            return Ok(None);
        }
        let actor = self.object.try_write().map_err(impact_lock_error)?;
        if actor.is_destroyed() || actor.is_effectively_dead() || Self::read_health(&actor)? <= 0.0
        {
            return Ok(None);
        }
        Ok(Some(actor))
    }
}

impl Drop for FlightActor {
    fn drop(&mut self) {
        if let Some(registry) = self.registry.upgrade() {
            registry.unregister_if_same(self.id, &self.object);
        }
    }
}
