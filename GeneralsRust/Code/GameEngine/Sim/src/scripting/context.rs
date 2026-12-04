//! Frame and trigger geometry for one synchronous script dispatch.

use super::TriggerWorld;
use game_engine::polygon_trigger::PolygonTrigger;
use std::sync::{Arc, Mutex};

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

    pub fn moved(self, object_id: u32, x: f32, y: f32, team_name: Option<&str>, team_id: Option<u32>) {
        let crossed = {
            let mut world = self.world.lock().unwrap_or_else(|error| error.into_inner());
            let frame = world.current_frame();
            world.update_object_flags_and_report(
                object_id, x, y, frame, false, team_name,
            )
        };
        if crossed && let Some(team_id) = team_id {
            self.teams.mark_team_trigger_edge(team_id);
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
            Some(world) => read(&world.lock().unwrap_or_else(|error| error.into_inner())),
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
