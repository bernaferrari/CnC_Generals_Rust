//! Frame and trigger geometry for one synchronous script dispatch.

use super::TriggerWorld;
use game_engine::polygon_trigger::PolygonTrigger;
use std::sync::{Arc, Mutex};

fn lock_or_recover<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Trigger history for the receiving simulation and its authored map polygons.
pub type ScriptTriggerWorld = TriggerWorld<PolygonTrigger>;

/// The receiving team's area-condition state, without a TeamFactory dependency.
pub trait TeamTriggerEdges {
    fn mark_team_trigger_edge(&self, team_id: u32);
}

/// Both owners for the synchronous trigger reaction to one Object movement.
#[derive(Clone, Copy)]
pub struct ObjectTriggerEdges<'a> {
    world: &'a Mutex<ScriptTriggerWorld>,
    teams: &'a dyn TeamTriggerEdges,
}

impl<'a> ObjectTriggerEdges<'a> {
    pub fn new(world: &'a Mutex<ScriptTriggerWorld>, teams: &'a dyn TeamTriggerEdges) -> Self {
        Self { world, teams }
    }

    pub fn moved(self, object: ObjectTriggerObservation<'_>) {
        let team = {
            let mut world = lock_or_recover(self.world);
            let frame = world.current_frame();
            object.report(&mut world, frame)
        };
        if let Some(team_id) = team {
            self.teams.mark_team_trigger_edge(team_id);
        }
    }

    /// Initial admission and restore can discover edges without a pose setter.
    pub fn reconcile<'objects>(
        self,
        frame: u32,
        objects: impl IntoIterator<Item = ObjectTriggerObservation<'objects>>,
    ) {
        let teams: Vec<_> = {
            let mut world = lock_or_recover(self.world);
            world.set_current_frame(frame);
            objects
                .into_iter()
                .filter_map(|object| object.report(&mut world, frame))
                .collect()
        };
        for team_id in teams {
            self.teams.mark_team_trigger_edge(team_id);
        }
    }
}

/// The fields consumed by the C++ Object trigger-position update.
pub struct ObjectTriggerObservation<'a> {
    pub id: u32,
    pub x: f32,
    pub z: f32,
    pub skip: bool,
    pub team_name: Option<&'a str>,
    pub team_id: Option<u32>,
}

impl ObjectTriggerObservation<'_> {
    fn report(self, world: &mut ScriptTriggerWorld, frame: u32) -> Option<u32> {
        if world.update_object_flags_and_report(
            self.id,
            self.x,
            self.z,
            frame,
            self.skip,
            self.team_name,
        ) {
            self.team_id
        } else {
            None
        }
    }
}

/// A program frame supplied by the caller, with its map's trigger history
/// when the dispatch belongs to a receiving match.
#[derive(Clone)]
pub struct ScriptContext {
    pub current_frame: u32,
    trigger_world: Option<Arc<Mutex<ScriptTriggerWorld>>>,
}

impl ScriptContext {
    pub fn at_frame(current_frame: u32) -> Self {
        Self {
            current_frame,
            trigger_world: None,
        }
    }

    pub fn for_session_at_frame(
        current_frame: u32,
        trigger_world: Arc<Mutex<ScriptTriggerWorld>>,
    ) -> Self {
        Self {
            current_frame,
            trigger_world: Some(trigger_world),
        }
    }

    /// Read the trigger state lent for this dispatch, or an empty standalone
    /// view when the caller supplied only a frame.
    pub fn with_trigger_world<R>(&self, read: impl FnOnce(&ScriptTriggerWorld) -> R) -> R {
        match &self.trigger_world {
            Some(world) => read(&lock_or_recover(world)),
            None => read(&ScriptTriggerWorld::default()),
        }
    }

    /// Installed empty maps are authoritative, just like maps with triggers.
    pub fn owned_trigger_area(&self, area_name: &str) -> Option<Option<PolygonTrigger>> {
        self.with_trigger_world(|world| {
            world
                .has_authored_trigger_geometry()
                .then(|| world.trigger_area_by_name(area_name))
        })
    }
}
