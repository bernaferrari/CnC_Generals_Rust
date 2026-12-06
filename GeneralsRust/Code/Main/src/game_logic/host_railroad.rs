//! Host RailroadBehavior residual (C++ `RailroadBehavior::update`).
//!
//! Live host never populates crate `OBJECT_REGISTRY`, so crate
//! `RailroadBehavior::update` early-outs. This residual is the production
//! path: locomotives follow track waypoints, wait at stations, and hitch
//! carriages — the minimal C++ `RailroadGuideAIUpdate.cpp` update loop.
//!
//! Sources:
//! - `RailroadGuideAIUpdate.cpp` `RailroadBehavior::update` (~652-832)
//! - `loadTrackData` (~480-616)
//! - `FindPosByPathDistance` (~1355-1482)
//! - `createCarriages` / `getPulled` / `updatePositionTrackDistance`
//!
//! Fail-closed: not full collide crush / xfer. Collide audio is C++
//! `playImpactSound` uses the victim's bounce override or the train's authored cue.

use super::ObjectId;
use crate::game_logic::{AudioEventRequest, GameLogic, KindOf, Team};
pub use generals_sim::railroad::{
    HostConductorState, HostRailroadCar, HostRailroadRegistry, HostTrackPoint, HostTrainTrack,
    HostWaypointSnap, RAILROAD_DEFAULT_HITCH_RADIUS, RAILROAD_SPEED_MAX, RAILROAD_UNHITCH_FRAMES,
    RAILROAD_WAIT_AT_STATION_FRAMES, find_pos_by_path_distance, is_railroad_carriage_template,
    is_railroad_locomotive_template, is_railroad_template, railroad_coord_to_host,
};
use generals_sim::railroad::{RailroadDefinition, RailroadSound, RailroadTemplateRole};
use glam::Vec3;

#[cfg(test)]
use generals_sim::railroad::{
    FACADE_HANDLE, RAILROAD_ACCELERATION, RAILROAD_BRAKING, RAILROAD_STOP_SPEED,
};

// Retail CivilianUnit.ini cues for synthetic templates without module data.
const RAILROAD_RUNNING_SOUND: &str = "TrainRunningLoop";
const RAILROAD_WHISTLE_SOUND: &str = "TrainWhistle";
const RAILROAD_CLICKETY_SOUND: &str = "TrainClicketyClack";
const RAILROAD_MEATY_SOUND: &str = "InfantryCrush";
const RAILROAD_BIG_METAL_SOUND: &str = "BuildingFallingMetal";
const RAILROAD_SMALL_METAL_SOUND: &str = "VehicleImpactHeavy";
/// Leftover `RailroadBehaviorModuleData::kill_speed_min` default.
pub const RAILROAD_KILL_SPEED_MIN: f32 = 1.0;
/// Leftover `running_garrison_speed_max` default.
pub const RAILROAD_RUNNING_GARRISON_SPEED_MAX: f32 = 1.0;
/// Leftover / C++ `NORMAL_VEL_Z` in `playImpactSound`.
const RAILROAD_NORMAL_VEL_Z: f32 = 0.25;
/// Leftover / C++ `NORMAL_MASS` in `playImpactSound`.
const RAILROAD_NORMAL_MASS: f32 = 50.0;

fn resolve_railroad_sound(
    sound: &RailroadSound,
    template: &crate::game_logic::ThingTemplate,
) -> Option<String> {
    let name = if let RailroadSound::VictimBounce(name) = sound {
        name
    } else if let Some(receiving) = &template.receiving_client_template {
        receiving.railroad.as_ref()?.sound_name(sound)?
    } else {
        fixture_sound_name(sound)
    };
    (!name.is_empty() && !name.eq_ignore_ascii_case("NoSound")).then(|| name.to_owned())
}

fn fixture_sound_name(sound: &RailroadSound) -> &str {
    match sound {
        RailroadSound::Running => RAILROAD_RUNNING_SOUND,
        RailroadSound::Whistle => RAILROAD_WHISTLE_SOUND,
        RailroadSound::Clickety => RAILROAD_CLICKETY_SOUND,
        RailroadSound::Meaty => RAILROAD_MEATY_SOUND,
        RailroadSound::BigMetal => RAILROAD_BIG_METAL_SOUND,
        RailroadSound::SmallMetal => RAILROAD_SMALL_METAL_SOUND,
        RailroadSound::VictimBounce(name) => name,
    }
}

fn authored_railroad(object: &crate::game_logic::Object) -> Option<&RailroadDefinition> {
    object
        .get_template()
        .receiving_client_template
        .as_ref()?
        .railroad
        .as_deref()
}

fn railroad_role(
    registry: &mut HostRailroadRegistry,
    object: &crate::game_logic::Object,
) -> Option<RailroadTemplateRole> {
    match &object.get_template().receiving_client_template {
        Some(template) => template.railroad.as_ref().map(|definition| definition.role),
        None => registry.role_for_template(&object.template_name),
    }
}

/// C++ `RailroadBehavior::playImpactSound` event pick.
/// Victim bounce sound wins; else KindOf: Infantry → Meaty,
/// HugeVehicle||Structure → BigMetal, Vehicle → SmallMetal.
fn railroad_impact_sound(
    bounce_sound: &str,
    infantry: bool,
    huge_vehicle: bool,
    structure: bool,
    vehicle: bool,
) -> Option<RailroadSound> {
    if !bounce_sound.is_empty() {
        return Some(RailroadSound::VictimBounce(bounce_sound.to_owned()));
    }
    if infantry {
        Some(RailroadSound::Meaty)
    } else if huge_vehicle || structure {
        Some(RailroadSound::BigMetal)
    } else if vehicle {
        Some(RailroadSound::SmallMetal)
    } else {
        None
    }
}

pub fn leftover_railroad_impact_volume(vel_len: f32, victim_mass: f32, has_physics: bool) -> f32 {
    let mut vel = RAILROAD_NORMAL_VEL_Z;
    let mut mass = RAILROAD_NORMAL_MASS;
    if has_physics {
        vel += vel_len;
        mass += victim_mass;
        vel *= 0.5;
        mass *= 0.5;
    }
    vel = vel.clamp(0.0, RAILROAD_NORMAL_VEL_Z);
    mass = mass.clamp(0.0, RAILROAD_NORMAL_MASS);
    let mut volume = leftover_normalize_to_range(
        leftover_mu_law(vel, RAILROAD_NORMAL_VEL_Z, 500.0),
        -1.0,
        1.0,
        0.25,
        1.0,
    );
    volume *= leftover_normalize_to_range(
        leftover_mu_law(mass, RAILROAD_NORMAL_MASS, 500.0),
        -1.0,
        1.0,
        0.25,
        1.0,
    );
    volume
}

fn leftover_normalize_to_range(
    value: f32,
    in_min: f32,
    in_max: f32,
    out_min: f32,
    out_max: f32,
) -> f32 {
    if (in_max - in_min).abs() < f32::EPSILON {
        return out_min;
    }
    let t = (value - in_min) / (in_max - in_min);
    out_min + (out_max - out_min) * t
}

fn leftover_mu_law(value: f32, max_value: f32, mu: f32) -> f32 {
    let normalized = value / max_value.max(0.0001);
    let numerator = (1.0 + mu * normalized.abs()).ln();
    let denominator = (1.0 + mu).ln();
    normalized.signum() * (numerator / denominator)
}

fn leftover_railroad_faction_structure(obj: &crate::game_logic::Object) -> bool {
    // Leftover on_collide: FSPower / Factory / Defense / FSTechnology / RebuildHole.
    obj.is_kind_of(KindOf::FSPower)
        || obj.is_kind_of(KindOf::FSWarFactory)
        || obj.is_kind_of(KindOf::FSBarracks)
        || obj.is_kind_of(KindOf::FSAirfield)
        || obj.is_kind_of(KindOf::FSBaseDefense)
        || obj.is_kind_of(KindOf::FSTechnology)
        || obj
            .template_name
            .to_ascii_lowercase()
            .contains("rebuildhole")
}

fn leftover_railroad_demo_trap(obj: &crate::game_logic::Object) -> bool {
    obj.is_kind_of(KindOf::DemoTrap)
}

/// Leftover `on_collide` sites that call `play_impact_sound`.
fn leftover_railroad_should_play_impact(
    is_locomotive: bool,
    conductor: HostConductorState,
    speed: f32,
    victim_is_structure: bool,
    victim_is_faction: bool,
    victim_is_demo_trap: bool,
    victim_contained_by_train: bool,
    victim_entering_train: bool,
    victim_dead: bool,
    definition: Option<&RailroadDefinition>,
) -> bool {
    let running_garrison_speed_max = definition
        .map_or(RAILROAD_RUNNING_GARRISON_SPEED_MAX, |rules| {
            rules.running_garrison_speed_max
        });
    let kill_speed_min = definition.map_or(RAILROAD_KILL_SPEED_MIN, |rules| rules.kill_speed_min);
    if victim_is_structure && victim_is_faction {
        return true;
    }
    if victim_is_structure && victim_is_demo_trap {
        return true;
    }
    if conductor == HostConductorState::WaitAtStation
        && speed < running_garrison_speed_max
        && victim_entering_train
    {
        return false;
    }
    if victim_contained_by_train {
        return false;
    }
    if conductor == HostConductorState::WaitAtStation
        || (conductor == HostConductorState::Coast && speed < running_garrison_speed_max)
        || !is_locomotive
    {
        return false;
    }
    if victim_dead {
        return false;
    }
    // Leftover kill-speed path kills without play_impact_sound.
    speed < kill_speed_min
}

impl GameLogic {
    /// RailroadBehavior::~RailroadBehavior releases the running sound handle.
    pub(crate) fn retire_railroad_car(&mut self, object: &crate::game_logic::Object) {
        let Some(car) = self.railroad.remove_car(object.id) else {
            return;
        };
        if car.running_sound_playing
            && let Some(event) =
                resolve_railroad_sound(&RailroadSound::Running, object.get_template())
        {
            self.queue_audio_event(
                AudioEventRequest::new(&event)
                    .with_object(object.id)
                    .with_position(object.get_position())
                    .stopping_object_loop(),
            );
        }
    }

    pub fn railroad_registry_reset(&mut self) {
        self.railroad = HostRailroadRegistry::default();
    }
    pub fn with_railroad_registry<R>(&self, f: impl FnOnce(&HostRailroadRegistry) -> R) -> R {
        f(&self.railroad)
    }
    pub fn with_railroad_registry_mut<R>(
        &mut self,
        f: impl FnOnce(&mut HostRailroadRegistry) -> R,
    ) -> R {
        f(&mut self.railroad)
    }
    pub fn inject_railroad_track(&mut self, id: ObjectId, track: HostTrainTrack) {
        self.railroad.inject_track(id, track);
    }
    pub fn railroad_car(&self, id: ObjectId) -> Option<HostRailroadCar> {
        self.railroad.get(id).cloned()
    }
    pub fn restore_railroad_car(&mut self, car: HostRailroadCar) {
        self.railroad.restore_car(car);
    }
    pub(crate) fn owned_railroad_waypoints(&self) -> Vec<HostWaypointSnap> {
        let terrain = self
            .world_services
            .terrain()
            .read()
            .expect("owned railroad terrain");
        terrain
            .waypoints()
            .iter()
            .map(|waypoint| {
                let position = waypoint.get_location();
                HostWaypointSnap {
                    id: waypoint.get_id(),
                    name: waypoint.get_name().as_str().into(),
                    position: railroad_coord_to_host(position.x, position.y, position.z),
                    link0: waypoint.get_link(0),
                }
            })
            .collect()
    }
}

fn heading_xz(from: Vec3, to: Vec3) -> f32 {
    let dx = to.x - from.x;
    let dz = to.z - from.z;
    if dx == 0.0 && dz == 0.0 {
        0.0
    } else {
        dz.atan2(dx)
    }
}

fn xz_dist(a: Vec3, b: Vec3) -> f32 {
    let dx = a.x - b.x;
    let dz = a.z - b.z;
    (dx * dx + dz * dz).sqrt()
}

impl GameLogic {
    /// Live host railroad tick. C++ `RailroadBehavior::update` per locomotive.
    pub fn update_railroads(&mut self) {
        self.update_railroads_with_effects(&mut Default::default())
    }

    pub(crate) fn update_railroads_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let pose_frame = self.frame;
        // Keep the C++ list traversal order while reusing this world's
        // template classifications on subsequent ticks.
        let railroad = &mut self.railroad;
        let living: Vec<_> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if !obj.is_alive() {
                    return None;
                }
                if obj.status.under_construction || obj.construction_percent + 0.001 < 1.0 {
                    return None;
                }
                let role = railroad_role(railroad, obj);
                if role.is_none() && railroad.get(*id).is_none() {
                    return None;
                }
                Some((*id, obj.get_position(), role))
            })
            .collect();

        if living.is_empty() {
            return;
        }

        let terrain_snaps = self.owned_railroad_waypoints();

        // Ensure cars + load tracks (C++ loadTrackData once per locomotive).
        for (id, pos, role) in &living {
            let locomotive = *role == Some(RailroadTemplateRole::Locomotive);
            let definition = self.objects.get(id).and_then(authored_railroad);
            self.railroad
                .load_car_track(*id, locomotive, definition, *pos, &terrain_snaps);
        }

        // Share the locomotive track with any still-trackless carriages.
        let loco_tracks: Vec<(ObjectId, HostTrainTrack)> = self.with_railroad_registry(|reg| {
            living
                .iter()
                .filter_map(|(id, _, role)| {
                    if *role != Some(RailroadTemplateRole::Locomotive) {
                        return None;
                    }
                    reg.get(*id).and_then(|c| c.track.clone()).map(|t| (*id, t))
                })
                .collect()
        });

        let hitch_jobs: Vec<(ObjectId, Vec3, Team, f32, Vec<String>, Option<ObjectId>)> = self
            .with_railroad_registry(|reg| {
                living
                    .iter()
                    .filter_map(|(id, pos, role)| {
                        if *role != Some(RailroadTemplateRole::Locomotive) {
                            return None;
                        }
                        let car = reg.get(*id)?;
                        if car.carriages_created || car.track.is_none() {
                            return None;
                        }
                        let team = self.objects.get(id).map(|o| o.team).unwrap_or(Team::USA);
                        Some((
                            *id,
                            *pos,
                            team,
                            car.hitch_radius,
                            car.carriage_template_names.clone(),
                            car.trailer_id,
                        ))
                    })
                    .collect()
            });
        for (loco_id, loco_pos, team, hitch_r, templates, existing_trailer) in hitch_jobs {
            let mut trailer = existing_trailer;
            if trailer.is_none() {
                let max_r = hitch_r * 2.0;
                let mut best: Option<(ObjectId, f32)> = None;
                for (oid, pos, role) in &living {
                    if *oid == loco_id || *role == Some(RailroadTemplateRole::Locomotive) {
                        continue;
                    }
                    if *role != Some(RailroadTemplateRole::Carriage)
                        && self.with_railroad_registry(|r| {
                            r.get(*oid).map(|c| c.is_locomotive).unwrap_or(true)
                        })
                    {
                        continue;
                    }
                    let already = self.with_railroad_registry(|r| {
                        r.get(*oid)
                            .map(|c| c.has_ever_been_hitched)
                            .unwrap_or(false)
                    });
                    if already {
                        continue;
                    }
                    let d = xz_dist(loco_pos, *pos);
                    if d <= max_r * 3.0 && best.map(|(_, bd)| d < bd).unwrap_or(true) {
                        best = Some((*oid, d));
                    }
                }
                trailer = best.map(|(id, _)| id);
            }
            if trailer.is_none() {
                if let Some(first) = templates.first() {
                    let spawn_pos = Vec3::new(loco_pos.x - hitch_r * 2.0, loco_pos.y, loco_pos.z);
                    if let Some(cid) = self
                        .create_object_with_script_effects(first, team, spawn_pos, None, effects)
                    {
                        trailer = Some(cid);
                    }
                }
            }
            if let Some(tid) = trailer {
                let definition = self.objects.get(&tid).and_then(authored_railroad);
                let reg = &mut self.railroad;
                {
                    if let Some(loco) = reg.get_mut(loco_id) {
                        loco.trailer_id = Some(tid);
                        loco.carriages_created = true;
                    }
                    let track = reg.get(loco_id).and_then(|c| c.track.clone());
                    let car = reg.ensure_authored_car(tid, false, definition);
                    car.has_ever_been_hitched = true;
                    if car.track.is_none() {
                        car.track = track;
                    }
                    car.track_data_loaded = true;
                }
                // Remaining INI carriages after the first.
                let mut parent = tid;
                for extra in templates.iter().skip(1) {
                    let parent_pos = self
                        .objects
                        .get(&parent)
                        .map(|o| o.get_position())
                        .unwrap_or(loco_pos);
                    let spawn_pos =
                        Vec3::new(parent_pos.x - hitch_r * 2.0, parent_pos.y, parent_pos.z);
                    let Some(cid) = self
                        .create_object_with_script_effects(extra, team, spawn_pos, None, effects)
                    else {
                        break;
                    };
                    let definition = self.objects.get(&cid).and_then(authored_railroad);
                    let reg = &mut self.railroad;
                    {
                        if let Some(p) = reg.get_mut(parent) {
                            p.trailer_id = Some(cid);
                        }
                        let track = reg.get(loco_id).and_then(|c| c.track.clone());
                        let car = reg.ensure_authored_car(cid, false, definition);
                        car.has_ever_been_hitched = true;
                        car.track = track;
                        car.track_data_loaded = true;
                    }
                    parent = cid;
                }
            } else {
                self.with_railroad_registry_mut(|reg| {
                    if let Some(loco) = reg.get_mut(loco_id) {
                        loco.carriages_created = true;
                    }
                });
            }
        }

        // Tick locomotives (lead cars) then pull the hitch chain.
        let loco_ids: Vec<ObjectId> = living
            .iter()
            .filter_map(|(id, _, role)| {
                (*role == Some(RailroadTemplateRole::Locomotive)).then_some(*id)
            })
            .collect();

        let mut poses: Vec<(ObjectId, Vec3, f32)> = Vec::new();
        let mut wall_ops: Vec<(ObjectId, bool)> = Vec::new();
        for loco_id in loco_ids {
            self.with_railroad_registry_mut(|reg| {
                if let Some(track) = loco_tracks
                    .iter()
                    .find(|(id, _)| *id == loco_id)
                    .map(|(_, t)| t.clone())
                {
                    if let Some(car) = reg.get_mut(loco_id) {
                        if car.track.is_none() {
                            car.track = Some(track);
                        }
                    }
                }
                let (
                    pos,
                    heading,
                    mut pull_dist,
                    pull_speed,
                    pull_dir,
                    mut next,
                    track,
                    before,
                    after,
                ) = {
                    let Some(loco) = reg.get_mut(loco_id) else {
                        return;
                    };
                    if loco.track.is_none() {
                        return;
                    }
                    let before = loco.conductor_state;
                    loco.tick_conductor();
                    let after = loco.conductor_state;
                    let Some(pos) = loco.advance_along_track() else {
                        return;
                    };
                    let heading = {
                        let track = loco.track.as_ref().unwrap();
                        let (ahead, _, _, _) = find_pos_by_path_distance(
                            track,
                            loco.track_distance + loco.hitch_radius.max(1.0),
                        );
                        heading_xz(pos, ahead)
                    };
                    (
                        pos,
                        heading,
                        loco.track_distance,
                        loco.speed,
                        loco.direction,
                        loco.trailer_id,
                        loco.track.clone(),
                        before,
                        after,
                    )
                };
                if before != HostConductorState::WaitAtStation
                    && after == HostConductorState::WaitAtStation
                {
                    wall_ops.push((loco_id, true));
                } else if before == HostConductorState::WaitAtStation
                    && after != HostConductorState::WaitAtStation
                {
                    wall_ops.push((loco_id, false));
                }
                poses.push((loco_id, pos, heading));
                reg.record_move();

                // Pull trailers: C++ getPulled / updatePositionTrackDistance.
                while let Some(tid) = next {
                    let hitch_r = reg
                        .get(tid)
                        .map(|c| c.hitch_radius)
                        .unwrap_or(RAILROAD_DEFAULT_HITCH_RADIUS);
                    pull_dist -= hitch_r * 2.0;
                    let Some(car) = reg.get_mut(tid) else {
                        break;
                    };
                    if car.track.is_none() {
                        car.track = track.clone();
                    }
                    car.speed = pull_speed;
                    car.direction = pull_dir;
                    car.track_distance = pull_dist;
                    car.has_ever_been_hitched = true;
                    if let Some(pos) = car.advance_along_track() {
                        let heading = car
                            .track
                            .as_ref()
                            .map(|t| {
                                let (ahead, _, _, _) = find_pos_by_path_distance(
                                    t,
                                    car.track_distance + car.hitch_radius.max(1.0),
                                );
                                heading_xz(pos, ahead)
                            })
                            .unwrap_or(0.0);
                        poses.push((tid, pos, heading));
                    }
                    next = car.trailer_id;
                }
            });
        }

        for (head, on) in wall_ops.iter().copied().filter(|(_, on)| !*on) {
            self.make_a_wall_out_of_this_train(head, false);
        }
        for (id, pos, heading) in poses {
            if !self.set_owned_object_position_with_effects(id, pos, pose_frame, effects) {
                continue;
            }
            if let Some(obj) = self.objects.get_mut(&id) {
                obj.set_orientation_with_effects(
                    heading,
                    &mut effects.reborrow_for_world(
                        &mut self.partition_manager,
                        &self.host_trigger_world,
                        &self.team_factory,
                    ),
                );
            }
        }
        for (head, on) in wall_ops.iter().copied().filter(|(_, on)| *on) {
            self.make_a_wall_out_of_this_train(head, true);
        }

        // C++ RailroadBehavior::onCollide → playImpactSound.
        self.queue_railroad_collide_impact_audio();

        // C++ TheAudio add/remove on the locomotive / car pose.
        let audio = self
            .railroad
            .drain_audio(self.objects.registered_keys().copied());
        for (id, cue) in audio {
            let Some(object) = self.objects.get(&id) else {
                continue;
            };
            let Some(event_name) = resolve_railroad_sound(&cue.sound, object.get_template()) else {
                continue;
            };
            let pos = cue.position.unwrap_or_else(|| object.get_position());
            let priority = cue
                .volume
                .map(|vol| (64.0 + vol * 136.0).clamp(0.0, 255.0) as u8)
                .unwrap_or(140);
            let mut req = AudioEventRequest::new(&event_name)
                .with_object(id)
                .with_priority(priority);
            req = req.with_position(pos);
            if cue.looping {
                req = req.looping();
            }
            if cue.stop {
                req = req.stopping_object_loop();
            }
            if let Some(player_index) = cue.player_index {
                req = req.with_player_index(player_index);
            }
            self.queue_audio_event(req);
        }
    }

    /// C++ `RailroadBehavior::onCollide` sites that call `playImpactSound`.
    fn queue_railroad_collide_impact_audio(&mut self) {
        let snaps = self
            .railroad
            .collide_snaps(self.objects.registered_keys().copied());
        let mut jobs: Vec<(ObjectId, RailroadSound, Vec3, Option<i32>, f32)> = Vec::new();
        for snap in snaps {
            if snap.waiting_in_wings || snap.end_of_line {
                continue;
            }
            let Some(train) = self.objects.get(&snap.id) else {
                continue;
            };
            if !train.is_alive() {
                continue;
            }
            let definition = authored_railroad(train);
            let train_pos = train.get_position();
            let us_r = snap.hitch_radius.max(train.physics_collide_circle_radius());
            for (&id, victim) in self.objects.registered() {
                if id == snap.id || !victim.is_alive() || victim.is_kind_of(KindOf::NoCollide) {
                    continue;
                }
                let them_r = victim.physics_collide_circle_radius();
                let dist = xz_dist(train_pos, victim.get_position());
                if (us_r + them_r) - dist + 1.0 <= 0.0 {
                    continue;
                }
                if self.railroad.get(id).is_some()
                    || railroad_role(&mut self.railroad, victim).is_some()
                {
                    continue;
                }
                let faction = leftover_railroad_faction_structure(victim);
                let demo = leftover_railroad_demo_trap(victim);
                let entering = victim.target == Some(snap.id);
                let contained = victim.contained_by == Some(snap.id);
                let dead = victim.status.effectively_dead;
                if !leftover_railroad_should_play_impact(
                    snap.is_locomotive,
                    snap.conductor_state,
                    snap.speed,
                    victim.is_kind_of(KindOf::Structure),
                    faction,
                    demo,
                    contained,
                    entering,
                    dead,
                    definition,
                ) {
                    continue;
                }
                let Some(event) = railroad_impact_sound(
                    &victim.bounce_sound_name,
                    victim.is_kind_of(KindOf::Infantry),
                    victim.is_kind_of(KindOf::HugeVehicle),
                    victim.is_kind_of(KindOf::Structure),
                    victim.is_kind_of(KindOf::Vehicle),
                ) else {
                    continue;
                };
                // C++ buildings typically lack PhysicsBehavior → max MuLaw volume.
                let has_physics = !victim.is_kind_of(KindOf::Structure);
                let vel = victim.movement.velocity;
                let vel_len = (vel.x * vel.x + vel.y * vel.y + vel.z * vel.z).sqrt();
                let volume =
                    leftover_railroad_impact_volume(vel_len, victim.physics_mass, has_physics);
                jobs.push((
                    snap.id,
                    event,
                    victim.get_position(),
                    victim.owner_player_id.map(|p| p as i32),
                    volume,
                ));
            }
        }
        self.with_railroad_registry_mut(|reg| {
            for (car_id, event, pos, player, volume) in jobs {
                if let Some(car) = reg.get_mut(car_id) {
                    car.play_impact_sound(event, pos, player, volume);
                }
            }
        });
    }

    pub fn set_railroad_held(&mut self, id: ObjectId, held: bool) {
        if self.railroad.get(id).is_none() {
            let Some(object) = self.objects.get(&id) else {
                return;
            };
            let Some(role) = railroad_role(&mut self.railroad, object) else {
                return;
            };
            self.railroad.ensure_authored_car(
                id,
                role == RailroadTemplateRole::Locomotive,
                authored_railroad(object),
            );
        }
        self.railroad
            .get_mut(id)
            .expect("admitted railroad car")
            .held = held;
    }

    /// C++ `RailroadBehavior::makeAWallOutOfThisTrain` — recurse trailer hitch.
    fn make_a_wall_out_of_this_train(&mut self, head: ObjectId, on: bool) {
        let mut chain = Vec::new();
        let mut next = Some(head);
        self.with_railroad_registry(|reg| {
            while let Some(id) = next {
                chain.push(id);
                next = reg.get(id).and_then(|c| c.trailer_id);
            }
        });
        for id in chain {
            let Some(obj) = self.objects.get(&id) else {
                continue;
            };
            if on {
                self.pathfinding_system.create_wall_from_object(obj);
            } else {
                self.pathfinding_system.remove_wall_from_object(obj);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{KindOf, ThingTemplate};

    fn straight_track(len: f32, station_at: Option<f32>) -> HostTrainTrack {
        let mut points = vec![
            HostTrackPoint {
                position: Vec3::new(0.0, 0.0, 0.0),
                distance_from_prev: 0.0,
                distance_from_first: 0.0,
                handle: 1,
                is_station: false,
                is_disembark: false,
                is_ping_pong: false,
                is_tunnel_or_bridge: false,
            },
            HostTrackPoint {
                position: Vec3::new(len * 0.5, 0.0, 0.0),
                distance_from_prev: len * 0.5,
                distance_from_first: len * 0.5,
                handle: 2,
                is_station: station_at
                    .map(|s| (s - len * 0.5).abs() < 1.0)
                    .unwrap_or(false),
                is_disembark: false,
                is_ping_pong: false,
                is_tunnel_or_bridge: false,
            },
            HostTrackPoint {
                position: Vec3::new(len, 0.0, 0.0),
                distance_from_prev: len * 0.5,
                distance_from_first: len,
                handle: 3,
                is_station: false,
                is_disembark: false,
                is_ping_pong: false,
                is_tunnel_or_bridge: false,
            },
        ];
        if let Some(s) = station_at {
            if (s - len * 0.5).abs() >= 1.0 {
                points[0].is_station = s.abs() < 1.0;
            }
        }
        HostTrainTrack {
            points,
            length: len,
            is_looping: true,
        }
    }

    fn spawn_train(logic: &mut GameLogic, name: &str, pos: Vec3) -> ObjectId {
        let mut tmpl = ThingTemplate::new(name);
        tmpl.add_kind_of(KindOf::Vehicle).set_health(1000.0);
        logic.templates.insert(name.into(), tmpl);
        let id = logic
            .create_object(name, Team::USA, pos)
            .expect("spawn railroad object");
        if let Some(o) = logic.objects.get_mut(&id) {
            o.construction_percent = 1.0;
            o.status.under_construction = false;
        }
        id
    }

    fn wall_blocked(logic: &GameLogic, id: ObjectId) -> bool {
        let Some(obj) = logic.host_object(id) else {
            return false;
        };
        let cell = logic
            .pathfinding_system
            .grid
            .world_to_grid(obj.get_position());
        logic.pathfinding_system.grid.is_static_blocked(cell)
    }

    /// C++ RailroadBehavior::update: locomotive advances trackDistance by speed.
    #[test]
    fn locomotive_moves_along_track() {
        let mut logic = GameLogic::new();
        let id = spawn_train(&mut logic, "CivilianTrainEngine", Vec3::ZERO);
        logic.inject_railroad_track(id, straight_track(400.0, None));
        let start = logic.host_object(id).unwrap().get_position();
        for _ in 0..30 {
            logic.update_railroads();
        }
        let after = logic.host_object(id).unwrap().get_position();
        assert!(
            after.x > start.x + 1.0,
            "train must move along track x {start:?} -> {after:?}"
        );
        let car = logic.railroad_car(id).expect("registered locomotive");
        assert!(car.track_distance > 0.0);
        assert!(car.speed > 0.0);
        assert_eq!(car.conductor_state, HostConductorState::Accelerate);
        assert!(
            logic.queued_audio_events.iter().any(|e| {
                e.event_type == RAILROAD_RUNNING_SOUND
                    && e.is_looping
                    && !e.stop
                    && e.object_id == Some(id)
            }),
            "Accelerate must queue the train's running loop: {:?}",
            logic.queued_audio_events
        );
    }

    #[test]
    fn railroad_authored_role_and_conductor_rules_stay_with_each_world() {
        use crate::fixture_content::{FixtureObject, admit_fixture_content};

        fn world(speed_max: f32, friction: f32) -> (GameLogic, ObjectId, ObjectId) {
            let mut logic = GameLogic::new();
            let module = format!(
                "Behavior = RailroadBehavior Rail\n IsLocomotive = Yes\n SpeedMax = {speed_max}\n Acceleration = 2\n Braking = 0.25\n Friction = {friction}\n WaitAtStationTime = 3000\n CarriageTemplateName = FreightFixture\nEnd"
            );
            admit_fixture_content(
                &mut logic,
                &[
                    FixtureObject::new("RailFixture")
                        .kind_of("VEHICLE")
                        .health(1000.0)
                        .module(&module),
                    FixtureObject::new("FreightFixture")
                        .kind_of("VEHICLE")
                        .health(1000.0)
                        .module("Behavior = RailroadBehavior Rail\n IsLocomotive = No\nEnd"),
                    FixtureObject::new("DecorationTrainEngine")
                        .kind_of("VEHICLE")
                        .health(1000.0),
                ],
                &[],
            );
            let id = logic
                .create_object("RailFixture", Team::USA, Vec3::ZERO)
                .unwrap();
            let prop = logic
                .create_object("DecorationTrainEngine", Team::USA, Vec3::Z * 100.0)
                .unwrap();
            logic.inject_railroad_track(id, straight_track(400.0, None));
            (logic, id, prop)
        }

        let (mut first, id, prop) = world(0.03, 0.5);
        let (mut second, other, other_prop) = world(0.5, 0.75);
        assert_eq!((id, prop), (other, other_prop));
        first.set_railroad_held(id, true);
        first.update_railroads();
        second.update_railroads();
        assert!(first.railroad_car(prop).is_none());
        assert!(second.railroad_car(prop).is_none());

        let fast = second.railroad_car(id).unwrap();
        let slow = first.railroad_car(id).unwrap();
        assert!(slow.is_locomotive && slow.held);
        assert!(!fast.held);
        assert_eq!(slow.speed, 0.03);
        assert_eq!(fast.speed, 0.04);
        assert_eq!(slow.wait_at_station_time, 90);
        let trailer = first.railroad_car(slow.trailer_id.unwrap()).unwrap();
        assert!(!trailer.is_locomotive);
        assert_eq!(
            first.host_object(trailer.object_id).unwrap().template_name,
            "FreightFixture"
        );

        for (world, state) in [
            (&mut first, HostConductorState::ApplyBrakes),
            (&mut second, HostConductorState::Coast),
        ] {
            let car = world.railroad.get_mut(id).unwrap();
            car.speed = 0.2;
            car.conductor_state = state;
            world.update_railroads();
        }
        let stopped = first.railroad_car(id).unwrap();
        assert_eq!(stopped.conductor_state, HostConductorState::WaitAtStation);
        assert_eq!(stopped.wait_at_station_timer, 90);
        let coasting = second.railroad_car(id).unwrap();
        assert_eq!(coasting.speed, 0.2 * 0.75);
        assert_eq!(
            coasting.track_distance,
            fast.track_distance + coasting.speed
        );
    }

    #[test]
    fn railroad_audio_uses_receiving_content_across_restore() {
        use crate::fixture_content::{FixtureObject, admit_fixture_content};

        fn world(running: &str) -> (GameLogic, ObjectId) {
            let mut logic = GameLogic::new();
            let module = format!(
                "Behavior = RailroadBehavior ModuleTag_Railroad\n  IsLocomotive = Yes\n  RunningSound = {running}\n  ClicketyClackSound = NoSound\nEnd",
            );
            admit_fixture_content(
                &mut logic,
                &[FixtureObject::new("CivilianTrainEngine")
                    .kind_of("VEHICLE")
                    .health(1000.0)
                    .module(&module)],
                &[],
            );
            let id = logic
                .create_object("CivilianTrainEngine", Team::USA, Vec3::ZERO)
                .unwrap();
            logic.inject_railroad_track(id, straight_track(400.0, None));
            (logic, id)
        }

        let (mut source, id) = world("SourceTrainLoop");
        let (mut receiver, receiver_id) = world("ReceivingTrainLoop");
        assert_eq!(id, receiver_id);
        source.update_railroads();
        let queued_names = |logic: &GameLogic| {
            logic
                .queued_audio_events
                .iter()
                .map(|event| event.event_type.to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(queued_names(&source), ["SourceTrainLoop"]);
        assert!(queued_names(&receiver).is_empty());

        use crate::save_load::snapshot::{SnapshotBuilder, WorldSnapshot, apply_world_lifecycle};
        let bytes = SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap()
            .to_bytes()
            .unwrap();
        let tail = WorldSnapshot::from_bytes(&bytes).unwrap();
        apply_world_lifecycle(&tail, &mut receiver).unwrap();
        receiver.update_railroads();
        assert_eq!(queued_names(&receiver), ["ReceivingTrainLoop"]);
        assert_eq!(queued_names(&source), ["SourceTrainLoop"]);

        receiver.destroy_object(id).unwrap();
        receiver.process_destroy_list();
        assert!(receiver.railroad_car(id).is_none());
        assert!(receiver.queued_audio_events.iter().any(|event| {
            event.event_type == "ReceivingTrainLoop"
                && event.object_id == Some(id)
                && event.stop
                && event.object_loop_stop_only
        }));
        assert_eq!(queued_names(&source), ["SourceTrainLoop"]);
    }

    #[test]
    fn railroad_xfer_fields_survive_typed_lifecycle_snapshot() {
        let mut logic = GameLogic::new();
        let id = spawn_train(&mut logic, "CivilianTrainEngine", Vec3::ZERO);
        logic.inject_railroad_track(id, straight_track(400.0, None));
        for _ in 0..20 {
            logic.update_railroads();
        }
        let before = logic.railroad_car(id).expect("moving loco");
        assert!(before.speed > 0.0);
        assert!(before.track_distance > 0.0);
        let saved_speed = before.speed;
        let saved_dist = before.track_distance;
        let saved_state = before.conductor_state;

        use crate::save_load::snapshot::{SnapshotBuilder, WorldSnapshot, apply_world_lifecycle};
        let bytes = SnapshotBuilder::new()
            .create_world_snapshot(&logic)
            .unwrap()
            .to_bytes()
            .unwrap();
        logic.railroad_registry_reset();
        assert!(logic.railroad_car(id).is_none());
        let tail = WorldSnapshot::from_bytes(&bytes).unwrap();
        apply_world_lifecycle(&tail, &mut logic).unwrap();

        let after = logic.railroad_car(id).expect("restored loco");
        assert_eq!(after.conductor_state, saved_state);
        assert!((after.speed - saved_speed).abs() < 1e-5);
        assert!((after.track_distance - saved_dist).abs() < 1e-5);
        assert!(after.track_data_loaded);
    }

    /// C++ FindPosByPathDistance station edge → APPLY_BRAKES → WAIT_AT_STATION.
    #[test]
    fn locomotive_waits_at_station_then_departs() {
        let mut logic = GameLogic::new();
        let id = spawn_train(&mut logic, "CivilianTrainEngine", Vec3::ZERO);
        logic.inject_railroad_track(id, straight_track(80.0, Some(40.0)));
        logic.with_railroad_registry_mut(|reg| {
            let car = reg.ensure_car(id, true);
            car.wait_at_station_time = 8;
            // C++ default 0.99 needs ~370 frames from SpeedMax; tighten for the test.
            car.braking = 0.8;
        });
        let mut saw_wait = false;
        for _ in 0..200 {
            logic.update_railroads();
            if let Some(car) = logic.railroad_car(id) {
                if car.conductor_state == HostConductorState::WaitAtStation {
                    saw_wait = true;
                    assert!(car.speed.abs() < RAILROAD_STOP_SPEED + 0.01);
                    assert!(
                        wall_blocked(&logic, id),
                        "createAWall must stamp the stopped locomotive"
                    );
                    break;
                }
            }
        }
        assert!(saw_wait, "station waypoint must apply brakes");
        for _ in 0..20 {
            logic.update_railroads();
        }
        let car = logic.railroad_car(id).unwrap();
        assert_eq!(car.conductor_state, HostConductorState::Accelerate);
        assert!(car.speed.abs() > 0.0, "must depart after WaitAtStationTime");
        assert!(
            !wall_blocked(&logic, id),
            "removeWall must clear the locomotive on depart"
        );
    }

    /// hq-w1rig: hitch chain is stamped at station and cleared on depart.
    #[test]
    fn station_stop_stamps_train_and_carriage_wall() {
        let mut logic = GameLogic::new();
        let loco = spawn_train(&mut logic, "CivilianTrainEngine", Vec3::new(0.0, 0.0, 0.0));
        let car = spawn_train(
            &mut logic,
            "CivilianTrainCoalCar",
            Vec3::new(-10.0, 0.0, 0.0),
        );
        logic.inject_railroad_track(loco, straight_track(80.0, Some(40.0)));
        logic.with_railroad_registry_mut(|reg| {
            let loco_car = reg.ensure_car(loco, true);
            loco_car.wait_at_station_time = 8;
            loco_car.braking = 0.8;
        });
        let mut saw_wait = false;
        for _ in 0..200 {
            logic.update_railroads();
            if logic
                .railroad_car(loco)
                .map(|c| c.conductor_state == HostConductorState::WaitAtStation)
                .unwrap_or(false)
            {
                saw_wait = true;
                assert!(wall_blocked(&logic, loco), "loco wall at station");
                assert!(
                    wall_blocked(&logic, car),
                    "carriage wall via makeAWall recurse"
                );
                break;
            }
        }
        assert!(saw_wait, "must stop at station");
        for _ in 0..20 {
            logic.update_railroads();
        }
        assert_eq!(
            logic.railroad_car(loco).unwrap().conductor_state,
            HostConductorState::Accelerate
        );
        assert!(!wall_blocked(&logic, loco), "removeWall on station depart");
        assert!(
            !wall_blocked(&logic, car),
            "carriage wall must clear on depart"
        );
    }

    #[test]
    fn script_set_train_held_blocks_station_departure() {
        let mut logic = GameLogic::new();
        logic.scripts_loaded = true;
        let id = spawn_train(&mut logic, "CivilianTrainEngine", Vec3::ZERO);
        if let Some(obj) = logic.objects.get_mut(&id) {
            obj.name = "CivilianTrain".into();
        }
        // Object::setName registers the name with the ScriptEngine's cache
        // (C++ addObjectToCache); the SET_TRAIN_HELD action resolves through it.
        assert!(logic.add_receiving_named_script_object(id));
        logic.inject_railroad_track(id, straight_track(80.0, Some(40.0)));
        logic.with_railroad_registry_mut(|reg| {
            let car = reg.ensure_car(id, true);
            car.conductor_state = HostConductorState::WaitAtStation;
            car.wait_at_station_timer = 0;
            car.held = false;
        });

        logic.execute_train_held_script_for_test("CivilianTrain", true);
        assert!(
            logic.railroad_car(id).expect("car").held,
            "SET_TRAIN_HELD must write HostRailroadCar.held"
        );
        for _ in 0..8 {
            logic.update_railroads();
        }
        assert_eq!(
            logic.railroad_car(id).expect("car").conductor_state,
            HostConductorState::WaitAtStation,
            "held train must not leave WaitAtStation"
        );

        logic.execute_train_held_script_for_test("CivilianTrain", false);
        assert!(!logic.railroad_car(id).expect("car").held);
        logic.update_railroads();
        assert_eq!(
            logic.railroad_car(id).expect("car").conductor_state,
            HostConductorState::Accelerate,
            "released train must depart the station"
        );
    }

    /// C++ getPulled: carriage trackDistance = puller - 2*hitchRadius.
    #[test]
    fn hitch_pulls_carriage_behind_locomotive() {
        let mut logic = GameLogic::new();
        let loco = spawn_train(
            &mut logic,
            "CivilianTrainEngine",
            Vec3::new(100.0, 0.0, 0.0),
        );
        let car = spawn_train(
            &mut logic,
            "CivilianTrainCoalCar",
            Vec3::new(90.0, 0.0, 0.0),
        );
        logic.inject_railroad_track(loco, straight_track(400.0, None));
        // Start away from the looping track seam: negative carriage distance
        // deliberately wraps in CPP FindPosByPathDistance, so x ordering
        // only represents physical trailing on this interior segment.
        logic.with_railroad_registry_mut(|registry| {
            registry.ensure_car(loco, true).track_distance = 100.0;
        });
        for _ in 0..40 {
            logic.update_railroads();
        }
        let loco_pos = logic.host_object(loco).unwrap().get_position();
        let car_pos = logic.host_object(car).unwrap().get_position();
        assert!(loco_pos.x > 1.0, "loco moved {loco_pos:?}");
        assert!(
            car_pos.x < loco_pos.x,
            "carriage must trail locomotive {car_pos:?} vs {loco_pos:?}"
        );
        let loco_state = logic.railroad_car(loco).unwrap();
        let car_state = logic.railroad_car(car).unwrap();
        assert_eq!(loco_state.trailer_id, Some(car));
        assert!(car_state.has_ever_been_hitched);
        assert!(
            (loco_state.track_distance - car_state.track_distance - loco_state.hitch_radius * 2.0)
                .abs()
                < 1.0,
            "hitch spacing loco={} car={}",
            loco_state.track_distance,
            car_state.track_distance
        );
    }

    #[test]
    fn load_track_from_linked_waypoints_matches_cpp_walk() {
        let snaps = vec![
            HostWaypointSnap {
                id: 10,
                name: "TrainPathStart".into(),
                position: Vec3::new(0.0, 0.0, 0.0),
                link0: Some(11),
            },
            HostWaypointSnap {
                id: 11,
                name: "TrainPathStation".into(),
                position: Vec3::new(100.0, 0.0, 0.0),
                link0: Some(12),
            },
            HostWaypointSnap {
                id: 12,
                name: "TrainPathEnd".into(),
                position: Vec3::new(200.0, 0.0, 0.0),
                link0: None,
            },
        ];
        let track = HostTrainTrack::from_linked_waypoints(&snaps, 0).unwrap();
        assert!(!track.is_looping);
        assert!((track.length - 200.0).abs() < 0.01);
        assert!(track.points[1].is_station);
        let (p, _, end, _) = find_pos_by_path_distance(&track, 50.0);
        assert!((p.x - 50.0).abs() < 0.01);
        assert!(!end);
        let (_, _, end, _) = find_pos_by_path_distance(&track, 250.0);
        assert!(end);
    }

    #[test]
    fn cpp_defaults_match() {
        assert!((RAILROAD_SPEED_MAX - 4.0).abs() < 0.001);
        assert!((RAILROAD_ACCELERATION - 1.01).abs() < 0.001);
        assert!((RAILROAD_BRAKING - 0.99).abs() < 0.001);
        assert_eq!(RAILROAD_WAIT_AT_STATION_FRAMES, 150);
        assert_eq!(RAILROAD_UNHITCH_FRAMES, 2);
        assert!((RAILROAD_KILL_SPEED_MIN - 1.0).abs() < 0.001);
        assert!(is_railroad_locomotive_template("CivilianTrainEngine"));
        assert!(is_railroad_carriage_template("CivilianTrainCoalCar"));
        assert!(!is_railroad_locomotive_template("AmericaVehicleChinook"));
        assert!(!is_railroad_template("RailedTransport"));
    }

    /// Conductor audio without GameLogic: whistle at wait/4, running on depart.
    #[test]
    fn conductor_audio_cues_match_cpp_handles() {
        let mut car = HostRailroadCar::new_locomotive(ObjectId(1));
        car.conductor_state = HostConductorState::WaitAtStation;
        car.wait_at_station_time = 8;
        car.wait_at_station_timer = 3;
        car.tick_conductor();
        let cues = car.take_pending_audio();
        assert!(
            cues.iter()
                .any(|c| matches!(c.sound, RailroadSound::Whistle) && !c.stop),
            "wait/4 whistle: {cues:?}"
        );
        car.tick_conductor();
        car.tick_conductor();
        let cues = car.take_pending_audio();
        assert!(
            cues.iter()
                .any(|c| matches!(c.sound, RailroadSound::Running) && c.looping && !c.stop),
            "depart running: {cues:?}"
        );
        assert!(car.running_sound_playing);
        car.tick_conductor();
        let cues = car.take_pending_audio();
        assert!(
            cues.iter()
                .all(|c| !matches!(c.sound, RailroadSound::Running) || c.stop),
            "no restart: {cues:?}"
        );

        let mut car = HostRailroadCar::new_locomotive(ObjectId(2));
        car.track = Some(straight_track(400.0, None));
        car.running_sound_playing = true;
        let pos = car.advance_along_track().expect("pos");
        let cues = car.take_pending_audio();
        assert!(
            cues.iter()
                .any(|c| { matches!(c.sound, RailroadSound::Clickety) && c.position == Some(pos) }),
            "clickety at pose: {cues:?}"
        );
    }

    /// C++ :713/:721/:739-740/:1451-1455 Running / Whistle / Clickety.
    #[test]
    fn locomotive_queues_running_whistle_and_clickety() {
        let mut logic = GameLogic::new();
        let id = spawn_train(&mut logic, "CivilianTrainEngine", Vec3::ZERO);
        logic.inject_railroad_track(id, straight_track(400.0, None));
        logic.update_railroads();
        assert!(
            logic.queued_audio_events.iter().any(|e| {
                e.event_type == RAILROAD_RUNNING_SOUND
                    && e.is_looping
                    && !e.stop
                    && e.object_id == Some(id)
            }),
            "depart/accelerate must queue TrainRunning: {:?}",
            logic.queued_audio_events
        );
        assert!(
            logic.queued_audio_events.iter().any(|e| {
                e.event_type == RAILROAD_CLICKETY_SOUND
                    && e.object_id == Some(id)
                    && e.position.is_some()
                    && !e.is_looping
            }),
            "track-joint edge must queue TrainClickety at pose: {:?}",
            logic.queued_audio_events
        );
        logic.queued_audio_events.clear();
        logic.update_railroads();
        assert!(
            logic
                .queued_audio_events
                .iter()
                .all(|e| e.event_type != RAILROAD_RUNNING_SOUND || e.stop),
            "already-playing running must not restart: {:?}",
            logic.queued_audio_events
        );

        let mut logic = GameLogic::new();
        let id = spawn_train(&mut logic, "CivilianTrainEngine", Vec3::ZERO);
        logic.inject_railroad_track(id, straight_track(80.0, Some(40.0)));
        logic.with_railroad_registry_mut(|reg| {
            let car = reg.ensure_car(id, true);
            car.conductor_state = HostConductorState::WaitAtStation;
            car.wait_at_station_time = 8;
            car.wait_at_station_timer = 3;
            car.held = false;
            car.running_sound_playing = true;
            // The injected track still needs actual first-update admission.
        });
        logic.update_railroads();
        assert!(
            logic.queued_audio_events.iter().any(|e| {
                e.event_type == RAILROAD_WHISTLE_SOUND && e.object_id == Some(id) && !e.stop
            }),
            "wait/4 must queue TrainWhistle: {:?}",
            logic.queued_audio_events
        );
        logic.queued_audio_events.clear();
        logic.update_railroads();
        logic.update_railroads();
        assert!(
            logic.queued_audio_events.iter().any(|e| {
                e.event_type == RAILROAD_RUNNING_SOUND
                    && e.is_looping
                    && !e.stop
                    && e.object_id == Some(id)
            }),
            "station depart must queue TrainRunning: {:?}",
            logic.queued_audio_events
        );
    }

    fn spawn_victim(logic: &mut GameLogic, name: &str, pos: Vec3, kinds: &[KindOf]) -> ObjectId {
        let mut tmpl = ThingTemplate::new(name);
        for kind in kinds {
            tmpl.add_kind_of(*kind);
        }
        tmpl.set_health(100.0);
        logic.templates.insert(name.into(), tmpl);
        let id = logic
            .create_object(name, Team::USA, pos)
            .expect("spawn victim");
        if let Some(o) = logic.objects.get_mut(&id) {
            o.construction_percent = 1.0;
            o.status.under_construction = false;
            o.owner_player_id = Some(3);
            o.selection_radius = 8.0;
        }
        id
    }

    #[test]
    fn leftover_impact_event_name_matches_cpp_kindof() {
        assert_eq!(
            railroad_impact_sound("", true, false, false, false)
                .as_ref()
                .map(fixture_sound_name),
            Some(RAILROAD_MEATY_SOUND)
        );
        assert_eq!(
            railroad_impact_sound("", false, false, false, true)
                .as_ref()
                .map(fixture_sound_name),
            Some(RAILROAD_SMALL_METAL_SOUND)
        );
        assert_eq!(
            railroad_impact_sound("", false, true, false, true)
                .as_ref()
                .map(fixture_sound_name),
            Some(RAILROAD_BIG_METAL_SOUND)
        );
        assert_eq!(
            railroad_impact_sound("", false, false, true, false)
                .as_ref()
                .map(fixture_sound_name),
            Some(RAILROAD_BIG_METAL_SOUND)
        );
        assert!(railroad_impact_sound("", false, false, false, false).is_none());
        assert_eq!(
            railroad_impact_sound("VictimBounce", true, false, false, false)
                .as_ref()
                .map(fixture_sound_name),
            Some("VictimBounce")
        );
        let vol = leftover_railroad_impact_volume(0.0, 1.0, true);
        assert!(
            (0.25..=1.0).contains(&vol),
            "C++ MuLaw volume in [0.25, 1.0]: {vol}"
        );
    }

    #[test]
    fn collide_infantry_queues_leftover_meaty_hit() {
        let mut logic = GameLogic::new();
        let loco = spawn_train(&mut logic, "CivilianTrainEngine", Vec3::ZERO);
        logic.inject_railroad_track(loco, straight_track(400.0, None));
        let victim = spawn_victim(&mut logic, "AmericaRanger", Vec3::ZERO, &[KindOf::Infantry]);
        logic.update_railroads();
        assert!(
            logic.queued_audio_events.iter().any(|e| {
                e.event_type == RAILROAD_MEATY_SOUND
                    && e.object_id == Some(loco)
                    && e.player_index == Some(3)
                    && e.position.is_some()
                    && !e.stop
            }),
            "sub-kill infantry collide must queue TrainMeatyHit: {:?}",
            logic.queued_audio_events
        );
        let _ = victim;
    }

    #[test]
    fn collide_vehicle_queues_cpp_small_metal_hit() {
        let mut logic = GameLogic::new();
        let loco = spawn_train(&mut logic, "CivilianTrainEngine", Vec3::ZERO);
        logic.inject_railroad_track(loco, straight_track(400.0, None));
        let _victim = spawn_victim(
            &mut logic,
            "AmericaTankCrusader",
            Vec3::ZERO,
            &[KindOf::Vehicle],
        );
        logic.update_railroads();
        assert!(
            logic.queued_audio_events.iter().any(|e| {
                e.event_type == RAILROAD_SMALL_METAL_SOUND && e.object_id == Some(loco)
            }),
            "vehicle collide must queue TrainSmallMetalHit: {:?}",
            logic.queued_audio_events
        );
    }

    #[test]
    fn collide_huge_vehicle_queues_cpp_big_metal_hit() {
        let mut logic = GameLogic::new();
        let loco = spawn_train(&mut logic, "CivilianTrainEngine", Vec3::ZERO);
        logic.inject_railroad_track(loco, straight_track(400.0, None));
        let _victim = spawn_victim(
            &mut logic,
            "ChinaTankOverlord",
            Vec3::ZERO,
            &[KindOf::Vehicle, KindOf::HugeVehicle],
        );
        logic.update_railroads();
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| { e.event_type == RAILROAD_BIG_METAL_SOUND && e.object_id == Some(loco) }),
            "huge-vehicle collide must queue TrainBigMetalHit: {:?}",
            logic.queued_audio_events
        );
    }

    #[test]
    fn collide_faction_structure_queues_leftover_big_metal() {
        let mut logic = GameLogic::new();
        let loco = spawn_train(&mut logic, "CivilianTrainEngine", Vec3::ZERO);
        logic.inject_railroad_track(loco, straight_track(400.0, None));
        let _victim = spawn_victim(
            &mut logic,
            "AmericaPowerPlant",
            Vec3::ZERO,
            &[KindOf::Structure, KindOf::FSPower],
        );
        // Leftover faction path plays impact even at kill speed.
        logic.with_railroad_registry_mut(|reg| {
            if let Some(car) = reg.get_mut(loco) {
                car.speed = 3.0;
            }
        });
        logic.update_railroads();
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| { e.event_type == RAILROAD_BIG_METAL_SOUND && e.object_id == Some(loco) }),
            "faction structure collide must queue TrainBigMetalHit: {:?}",
            logic.queued_audio_events
        );
    }

    #[test]
    fn collide_bounce_sound_wins_over_kindof() {
        let mut logic = GameLogic::new();
        let loco = spawn_train(&mut logic, "CivilianTrainEngine", Vec3::ZERO);
        logic.inject_railroad_track(loco, straight_track(400.0, None));
        let victim = spawn_victim(&mut logic, "BounceRanger", Vec3::ZERO, &[KindOf::Infantry]);
        if let Some(o) = logic.objects.get_mut(&victim) {
            o.bounce_sound_name = "VictimBounce".into();
        }
        logic.update_railroads();
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| { e.event_type == "VictimBounce" && e.object_id == Some(loco) }),
            "leftover bounce sound must win: {:?}",
            logic.queued_audio_events
        );
        assert!(
            logic
                .queued_audio_events
                .iter()
                .all(|e| e.event_type != RAILROAD_MEATY_SOUND),
            "bounce must suppress Meaty: {:?}",
            logic.queued_audio_events
        );
    }

    #[test]
    fn collide_kill_speed_does_not_play_impact() {
        let mut logic = GameLogic::new();
        let loco = spawn_train(&mut logic, "CivilianTrainEngine", Vec3::ZERO);
        logic.inject_railroad_track(loco, straight_track(400.0, None));
        logic.update_railroads();
        logic.queued_audio_events.clear();
        logic.with_railroad_registry_mut(|reg| {
            if let Some(car) = reg.get_mut(loco) {
                car.speed = RAILROAD_KILL_SPEED_MIN;
                car.conductor_state = HostConductorState::Accelerate;
            }
        });
        let loco_pos = logic.host_object(loco).unwrap().get_position();
        let _victim = spawn_victim(&mut logic, "KillSpeedRanger", loco_pos, &[KindOf::Infantry]);
        logic.update_railroads();
        assert!(
            logic
                .queued_audio_events
                .iter()
                .all(|e| e.event_type != RAILROAD_MEATY_SOUND
                    && e.event_type != RAILROAD_BIG_METAL_SOUND
                    && e.event_type != RAILROAD_SMALL_METAL_SOUND),
            "leftover kill-speed path has no play_impact_sound: {:?}",
            logic.queued_audio_events
        );
    }
}
