//! Shared helpers for host script query snapshots and trigger edge state.

mod snapshot_queries;

use std::collections::HashMap;
use std::sync::Arc;

/// Host-path script query snapshot (IDs/poses only — no crate `Object`).
#[derive(Debug, Clone, Default)]
pub struct HostScriptQuerySnapshot {
    pub named: HashMap<String, u32>,
    pub team_ids: HashMap<u32, Vec<u32>>,
    pub objects: Vec<HostScriptQueryObject>,
    /// Named trigger-area AABBs (min_x, min_z, max_x, max_z). Circular/script
    /// pads only — map polygons are tested with `point_in_trigger_int`.
    pub areas: HashMap<String, (f32, f32, f32, f32)>,
    /// Script team-instance name → host object ids (C++ Team member list).
    pub team_instance_ids: HashMap<String, Vec<u32>>,
    /// Live host Player money/power/object census keyed by lowercase SIDE name.
    pub player_census: HashMap<String, HostScriptPlayerCensus>,
    /// World tech-building census for SKIRMISH_TECH_BUILDING_WITHIN_DISTANCE.
    pub tech_buildings: Vec<HostTechBuildingCensus>,
}

/// C++ KINDOF_TECH_BUILDING row for host leftover eval (pose + owner only).
#[derive(Debug, Clone, Default)]
pub struct HostTechBuildingCensus {
    pub x: f32,
    pub z: f32,
    pub owner_player: String,
    pub team: u32,
    pub off_map: bool,
}

pub(crate) use generals_sim::scripting::world::HostScriptPlayerCensus;
pub(crate) use generals_sim::scripting::world::HostScriptQueryObject;

/// C++ the evaluating engine's TheScriptEngine host facts: the snapshot of the
/// world whose scripts are being evaluated. A query of no world has no facts.
#[derive(Clone)]
pub struct HostScriptQuery {
    world: Option<Arc<crate::system::engine_stores::WorldServices>>,
}

impl HostScriptQuery {
    /// The world whose facts these are (none for a worldless query).
    pub(crate) fn world(&self) -> Option<&Arc<crate::system::engine_stores::WorldServices>> {
        self.world.as_ref()
    }

    /// The host facts of `world`.
    pub fn of(world: &Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { world: Some(Arc::clone(world)) }
    }

    pub fn from_world(world: Option<Arc<crate::system::engine_stores::WorldServices>>) -> Self {
        Self { world }
    }

    /// Tests: the query of the world they published on this thread.
    #[cfg(test)]
    pub(crate) fn published_for_test() -> Self {
        Self::from_world(crate::system::engine_stores::try_active_services())
    }

    fn with_mut<R>(&self, f: impl FnOnce(&mut HostScriptQuerySnapshot) -> R) -> R {
        match self.world.as_deref() {
            Some(world) => {
                let mut slot = crate::lock_or_recover(world.host_script_query());
                f(&mut slot)
            }
            None => f(&mut HostScriptQuerySnapshot::default()),
        }
    }

    /// Inject a read-only host name/team/area query map for crate conditions.
    pub fn set_host_script_query_snapshot(&self, snap: HostScriptQuerySnapshot) {
        self.with_mut(|slot| *slot = snap);
    }

    pub fn host_script_named_unit_id(&self, name: &str) -> Option<u32> {
        self.with_mut(|slot| slot.named_unit_id(name))
    }

    /// True when a host snapshot was injected (any named/team/object/area/tech row).
    pub(crate) fn host_script_query_has_any(&self) -> bool {
        self.with_mut(|slot| slot.has_any())
    }

    /// C++ AIGroup::isIdle / isGroupAiDead over host snapshot members.
    /// Empty group is idle and dead (vacuous C++ loops).
    pub(crate) fn host_team_sequential_status(&self, team_name: &str) -> (bool, bool) {
        let ids = self.host_script_team_member_ids(team_name);
        if ids.is_empty() {
            return (true, true);
        }
        let mut idle = true;
        let mut all_dead = true;
        self.with_mut(|slot| {
            let snap = slot;
            for id in ids {
                let Some(obj) = snap.objects.iter().find(|o| o.id == id) else {
                    continue;
                };
                let dead = obj.effectively_dead || !obj.alive;
                if !dead {
                    all_dead = false;
                }
                if !(obj.idle || dead) {
                    idle = false;
                }
            }
        });
        (idle, all_dead)
    }

    pub(crate) fn host_script_query_object_by_id(&self, id: u32) -> Option<HostScriptQueryObject> {
        self.with_mut(|slot| slot.object_by_id(id).cloned())
    }

    pub(crate) fn host_script_team_unit_ids(&self, team: u32) -> Vec<u32> {
        self.with_mut(|slot| slot.team_unit_ids(team).to_vec())
    }

    pub(crate) fn host_script_team_member_ids(&self, team_name: &str) -> Vec<u32> {
        if team_name.is_empty() {
            return Vec::new();
        }
        let mut ids = self.with_mut(|slot| {
            let snap = slot;
            snap.team_instance_ids
                .get(team_name)
                .cloned()
                .or_else(|| {
                    snap.team_instance_ids.iter().find_map(|(name, listed)| {
                        name.eq_ignore_ascii_case(team_name).then(|| listed.clone())
                    })
                })
                .unwrap_or_default()
        });
        if ids.is_empty()
            && let Ok(factory) = crate::team::get_team_factory().lock() {
                for team in factory.instances().snapshot_for_prototype(team_name) {
                    if let Ok(team_guard) = team.read() {
                        ids.extend(team_guard.get_members().iter().copied());
                    }
                }
            }
        if ids.is_empty() {
            let ord = match team_name.to_ascii_lowercase().as_str() {
                "gla" => 0,
                "usa" | "america" => 1,
                "china" => 2,
                "neutral" => 3,
                _ => team_name.parse::<u32>().unwrap_or(u32::MAX),
            };
            ids = self.host_script_team_unit_ids(ord);
        }
        ids.sort_unstable();
        ids.dedup();
        ids
    }
}

pub(crate) use generals_sim::scripting::context::ScriptTriggerWorld as HostTriggerWorld;

pub fn host_object_did_enter(
    world: &HostTriggerWorld,
    object_id: u32,
    trigger: &crate::polygon_trigger::PolygonTrigger,
    now: u32,
) -> bool {
    world.did_enter(object_id, trigger, now)
}

pub fn host_object_did_exit(
    world: &HostTriggerWorld,
    object_id: u32,
    trigger: &crate::polygon_trigger::PolygonTrigger,
    now: u32,
) -> bool {
    world.did_exit(object_id, trigger, now)
}

bitflags::bitflags! {
    /// Ground and air bits authored by World Builder in a SurfacesAllowed parameter.
    #[derive(Clone, Copy)]
    pub(crate) struct ScriptSurfacesAllowed: u32 {
        const GROUND = 0x01;
        const AIR = 0x02;
    }
}

impl std::fmt::Debug for HostScriptQuery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostScriptQuery")
            .field("bound", &self.world.is_some())
            .finish()
    }
}
