//! Host RailroadBehavior (C++ `RailroadBehavior::update`).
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
//! Railroad contact callbacks run in the receiving partition collision phase.

use generals_game_domain::math::PortableMath as _;
use super::ObjectId;
use crate::game_logic::{AudioEventRequest, GameLogic, KindOf};
pub use generals_sim::railroad::{
    HostConductorState, HostRailroadCar, HostRailroadRegistry, HostTrackPoint, HostTrainTrack,
    HostWaypointSnap, RAILROAD_DEFAULT_HITCH_RADIUS, RAILROAD_SPEED_MAX, RAILROAD_UNHITCH_FRAMES,
    RAILROAD_WAIT_AT_STATION_FRAMES, find_pos_by_path_distance, is_railroad_carriage_template,
    is_railroad_locomotive_template, is_railroad_template, railroad_coord_to_host,
};
use generals_sim::railroad::{
    RailroadDefinition, RailroadSound, RailroadStationEvent, RailroadStep, RailroadTemplateRole,
    RailroadVisual,
};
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
    } else if let Some(receiving) = &template.draw.receiving_client_template {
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
        .draw.receiving_client_template
        .as_ref()?
        .railroad
        .as_deref()
}

fn railroad_role(
    registry: &mut HostRailroadRegistry,
    object: &crate::game_logic::Object,
) -> Option<RailroadTemplateRole> {
    match &object.get_template().draw.receiving_client_template {
        Some(template) => template.railroad.as_ref().map(|definition| definition.role),
        None => registry.role_for_template(&object.identity.template_name),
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

pub fn railroad_impact_volume(vel_len: f32, victim_mass: f32, has_physics: bool) -> f32 {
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
    let mut volume = normalize_to_range(
        mu_law(vel, RAILROAD_NORMAL_VEL_Z, 500.0),
        -1.0,
        1.0,
        0.25,
        1.0,
    );
    volume *= normalize_to_range(
        mu_law(mass, RAILROAD_NORMAL_MASS, 500.0),
        -1.0,
        1.0,
        0.25,
        1.0,
    );
    volume
}

fn normalize_to_range(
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

fn mu_law(value: f32, max_value: f32, mu: f32) -> f32 {
    let normalized = value / max_value.max(0.0001);
    let numerator = (1.0 + mu * normalized.abs()).p_ln();
    let denominator = (1.0 + mu).p_ln();
    normalized.signum() * (numerator / denominator)
}

#[path = "host_railroad/contact.rs"]
mod contact;

impl GameLogic {
    /// RailroadBehavior::~RailroadBehavior releases the running sound handle.
    pub(crate) fn retire_railroad_car(&mut self, object: &crate::game_logic::Object) {
        let Some(car) = self.economy.infrastructure.railroad.remove_car(object.id) else {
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
        self.economy.infrastructure.railroad = HostRailroadRegistry::default();
    }
    #[cfg(test)]
    pub fn with_railroad_registry_mut<R>(
        &mut self,
        f: impl FnOnce(&mut HostRailroadRegistry) -> R,
    ) -> R {
        f(&mut self.economy.infrastructure.railroad)
    }
    #[cfg(test)]
    pub fn inject_railroad_track(&mut self, id: ObjectId, track: HostTrainTrack) {
        self.economy.infrastructure.railroad.inject_track(id, track);
    }
    pub fn railroad_car(&self, id: ObjectId) -> Option<HostRailroadCar> {
        self.economy.infrastructure.railroad.get(id).cloned()
    }
    pub fn restore_railroad_car(&mut self, car: HostRailroadCar) {
        self.economy.infrastructure.railroad.restore_car(car);
    }
    pub(crate) fn owned_railroad_waypoints(&self) -> Vec<HostWaypointSnap> {
        let terrain = crate::read_or_recover(self.services.world_services.terrain());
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

fn xz_dist(a: Vec3, b: Vec3) -> f32 {
    let dx = a.x - b.x;
    let dz = a.z - b.z;
    (dx * dx + dz * dz).sqrt()
}

impl GameLogic {
    /// Live host railroad tick. C++ `RailroadBehavior::update` per locomotive.
    #[cfg(test)]
    pub fn update_railroads(&mut self) {
        if let Err(error) = self.update_railroads_with_effects(&mut Default::default()) {
            log::error!("{error}");
        }
    }

    pub(crate) fn update_railroads_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let pose_frame = self.timing.frame;
        // Keep the C++ list traversal order while reusing this world's
        // template classifications on subsequent ticks.
        let railroad = &mut self.economy.infrastructure.railroad;
        let living: Vec<_> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if !obj.is_alive() {
                    return None;
                }
                if obj.unfinished_for_targeting() {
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
            return Ok(());
        }

        let terrain_snaps = self.owned_railroad_waypoints();

        // Ensure cars + load tracks (C++ loadTrackData once per locomotive).
        for (id, pos, role) in &living {
            let locomotive = *role == Some(RailroadTemplateRole::Locomotive);
            let definition = self.objects.get(id).and_then(authored_railroad);
            self.economy.infrastructure.railroad
                .load_car_track(*id, locomotive, definition, *pos, &terrain_snaps);
            if definition.is_some()
                && let Some(object) = self.objects.get(id)
                && let Some(car) = self.economy.infrastructure.railroad.get_mut(*id)
            {
                car.hitch_radius = object.geometry_info().major_radius;
            }
        }

        let loco_ids: Vec<_> = living
            .iter()
            .filter_map(|(id, _, role)| {
                (*role == Some(RailroadTemplateRole::Locomotive)).then_some(*id)
            })
            .collect();

        for &loco_id in &loco_ids {
            let Some(locomotive) = self.economy.infrastructure.railroad.get(loco_id) else {
                continue;
            };
            let Some(track) = locomotive.track.as_ref() else {
                continue;
            };
            if locomotive.carriages_created {
                continue;
            }
            let track = track.clone();
            let templates = locomotive.carriage_template_names.clone();
            self.create_railroad_carriages(loco_id, &track, &templates, &living, effects);
            if let Some(locomotive) = self.economy.infrastructure.railroad.get_mut(loco_id) {
                locomotive.carriages_created = true;
            }
        }

        let mut step = RailroadStep::default();
        for (id, _, _) in living {
            self.economy.infrastructure.railroad.step_car(id, &mut step, |trailer| {
                self.objects.lookup(&trailer).is_some()
            });
        }
        let RailroadStep {
            visuals,
            station_events,
            retire,
        } = step;

        for &(head, event) in &station_events {
            if event == RailroadStationEvent::Departed {
                self.apply_railroad_station_event(head, event, effects);
            }
        }
        for visual in visuals {
            match visual {
                RailroadVisual::Pose(pose) => {
                    let id = pose.object_id;
                    let Some(object) = self.objects.get(&id) else {
                        continue;
                    };
                    let transform = pose.project(object.get_transform_matrix(), |at| {
                        self.raw_terrain_ground_height_at(at)
                    });
                    self.set_owned_object_transform_with_effects(
                        id, transform, pose_frame, effects,
                    );
                }
                RailroadVisual::Drawable { object_id, hidden } => {
                    let Some(object) = self.objects.get(&object_id) else {
                        continue;
                    };
                    let position = object.get_position();
                    // C++ uses the OVER_WATER model condition to stop smoke
                    // when the draw location is more than 3 units underground.
                    let suppress_smoke =
                        position.y < self.raw_terrain_ground_height_at(position) - 3.0;
                    if let Some(object) = self.objects.get_mut(&object_id) {
                        if let Some(hidden) = hidden {
                            object.set_drawable_hidden(hidden);
                        }
                        if object.motion.surface.over_water != suppress_smoke {
                            object.motion.surface.over_water = suppress_smoke;
                            object.refresh_model_condition_bits();
                        }
                    }
                }
            }
        }
        for (head, event) in station_events {
            if matches!(event, RailroadStationEvent::Arrived { .. }) {
                self.apply_railroad_station_event(head, event, effects);
            }
        }

        // C++ TheAudio add/remove on the locomotive / car pose.
        let audio = self
            .economy.infrastructure.railroad
            .drain_audio(self.objects.registered_keys().copied());
        for (id, cue) in audio {
            let Some(object) = self.objects.get(&id) else {
                continue;
            };
            let Some(event_name) = resolve_railroad_sound(&cue.sound, object.get_template()) else {
                continue;
            };
            let pos = cue.position.unwrap_or_else(|| object.get_position());
            let mut req = AudioEventRequest::new(&event_name)
                .with_object(id)
                .with_priority(140)
                .with_position(pos);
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
        for id in retire {
            self.destroy_object_with_effects(id, effects)?;
        }
        Ok(())
    }

    /// C++ `RailroadBehavior::createCarriages` chooses a map chain or spawns the INI list.
    fn create_railroad_carriages(
        &mut self,
        locomotive: ObjectId,
        track: &HostTrainTrack,
        templates: &[String],
        living: &[(ObjectId, Vec3, Option<RailroadTemplateRole>)],
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(engine) = self.objects.get(&locomotive) else {
            return;
        };
        let authored = authored_railroad(engine).is_some();
        if authored {
            let Some(first) = templates.first() else {
                return;
            };
            if !self.definitions.templates.contains_key(first) && !self.ensure_host_spawn_template(first) {
                return;
            }
        }

        if !authored && templates.is_empty() {
            // Standalone fixtures without receiving INI data can place a
            // single carriage against the engine's synthetic geometry.
            let Some(engine) = self.objects.get(&locomotive) else {
                return;
            };
            let pos = engine.get_position();
            let radius = self
                .economy.infrastructure.railroad
                .get(locomotive)
                .map_or(0.0, |car| car.hitch_radius * 6.0);
            if let Some(car) = living
                .iter()
                .filter(|(id, _, role)| {
                    *role == Some(RailroadTemplateRole::Carriage)
                        && self
                            .economy.infrastructure.railroad
                            .get(*id)
                            .is_some_and(|car| !car.has_ever_been_hitched)
                })
                .map(|(id, other, _)| (*id, xz_dist(pos, *other)))
                .filter(|(_, distance)| *distance <= radius)
                .min_by(|(_, a), (_, b)| a.total_cmp(b))
                .map(|(id, _)| id)
            {
                self.link_railroad_carriage(locomotive, car, locomotive, track);
            }
            return;
        }

        if let Some(mut carriage) = self.nearby_railroad_carriage(locomotive) {
            let mut puller = locomotive;
            while self.link_railroad_carriage(puller, carriage, puller, track) {
                puller = carriage;
                let Some(next) = self.nearby_railroad_carriage(puller) else {
                    break;
                };
                carriage = next;
            }
            return;
        }

        // hitchNewCarriagebyTemplate carries the original locomotive ID
        // through every recursive birth, even when the trailer link advances.
        let mut puller = locomotive;
        for template in templates {
            let Some(carriage) = self.create_railroad_carriage(template, locomotive, effects)
            else {
                break;
            };
            if !self.link_railroad_carriage(puller, carriage, locomotive, track) {
                break;
            }
            puller = carriage;
        }
    }

    /// RailroadGuideAIUpdate.cpp queries the closest allied car centered
    /// behind the puller, one diameter back and within that same radius.
    fn nearby_railroad_carriage(&self, puller: ObjectId) -> Option<ObjectId> {
        use game_engine::common::game_common::Relationship;

        let parent = self.objects.lookup(&puller)?;
        if let Some(existing) = self.economy.infrastructure.railroad.get(puller)?.trailer_id
            && self.objects.lookup(&existing).is_some()
        {
            return Some(existing);
        }
        let radius = parent.geometry_info().major_radius * 2.0;
        let (sin, cos) = parent.get_orientation().p_sin_cos();
        let rear = parent.get_position() - Vec3::new(cos, 0.0, -sin) * radius;
        self.partition_manager
            .closest_in_radius(rear.x, rear.z, radius, |raw| {
                let id = ObjectId(raw);
                let other = self.objects.lookup(&id)?;
                if id == puller
                    || !other.is_alive()
                    || authored_railroad(other)?.role != RailroadTemplateRole::Carriage
                    || self
                        .economy.infrastructure.railroad
                        .get(id)
                        .is_some_and(|car| car.has_ever_been_hitched)
                    || self.object_relationship(parent, other) != Relationship::Allies
                {
                    return None;
                }
                let delta = other.get_position() - rear;
                Some(delta.x * delta.x + delta.z * delta.z)
            })
            .map(ObjectId)
    }

    fn link_railroad_carriage(
        &mut self,
        puller: ObjectId,
        carriage: ObjectId,
        producer: ObjectId,
        track: &HostTrainTrack,
    ) -> bool {
        let Some(object) = self.objects.get_mut(&carriage) else {
            return false;
        };
        let definition = authored_railroad(object);
        if object.get_template().draw.receiving_client_template.is_some() && definition.is_none() {
            return false;
        }
        let radius = definition.map(|_| object.geometry_info().major_radius);
        if !self
            .economy.infrastructure.railroad
            .attach_carriage(puller, carriage, track, definition, radius)
        {
            return false;
        }
        object.work.producer_id = Some(producer);
        true
    }

    pub fn set_railroad_held(&mut self, id: ObjectId, held: bool) {
        if self.economy.infrastructure.railroad.get(id).is_none() {
            let Some(object) = self.objects.get(&id) else {
                return;
            };
            let Some(role) = railroad_role(&mut self.economy.infrastructure.railroad, object) else {
                return;
            };
            self.economy.infrastructure.railroad.ensure_authored_car(
                id,
                role == RailroadTemplateRole::Locomotive,
                authored_railroad(object),
            );
        }
        self.economy.infrastructure.railroad
            .get_mut(id)
            .expect("admitted railroad car")
            .held = held;
    }

    /// Stamp the stopped train before ordering its passengers to exit.
    fn apply_railroad_station_event(
        &mut self,
        head: ObjectId,
        event: RailroadStationEvent,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let chain: Vec<_> = self.economy.infrastructure.railroad.chain(head).collect();
        for id in &chain {
            let Some(obj) = self.objects.get(id) else {
                continue;
            };
            match event {
                RailroadStationEvent::Arrived { .. } => {
                    self.pathfinding_system.create_wall_from_object(obj);
                }
                RailroadStationEvent::Departed => {
                    self.pathfinding_system.remove_wall_from_object(obj);
                }
            }
        }
        if event == (RailroadStationEvent::Arrived { disembark: true }) {
            for id in chain {
                self.order_owned_passengers_to_exit_with_effects(
                    id,
                    false,
                    crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI,
                    effects,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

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
        logic.definitions.templates.insert(name.into(), tmpl);
        let id = logic
            .create_object(name, Team::USA, pos)
            .expect("spawn railroad object");
        if let Some(o) = logic.objects.get_mut(&id) {
            o.work.construction.percent = 1.0;
            o.status.under_construction = false;
        }
        id
    }

    #[test]
    fn railroad_applies_cpp_elbow_pose_to_live_object() {
        for in_tunnel in [false, true] {
            let mut logic = GameLogic::new();
            let engine = spawn_train(&mut logic, "CivilianTrainEngine", Vec3::new(47.0, 7.0, 2.0));
            let mut track = straight_track(100.0, None);
            track.is_looping = false;
            track.points[1].is_tunnel_or_bridge = in_tunnel;
            track.points[2].position = Vec3::new(50.0, 0.0, 50.0);

            let mut car = HostRailroadCar::new_locomotive(engine);
            car.hitch_radius = 10.0;
            car.puller_distance = Some(72.0);
            car.speed = 1.0 - generals_sim::railroad::RAILROAD_ACCEL_PUSH;
            car.acceleration = 1.0;
            car.track = Some(track);
            car.track_data_loaded = true;
            car.carriages_created = true;
            logic.restore_railroad_car(car);

            logic.update_railroads();
            assert_eq!(logic.railroad_car(engine).unwrap().track_distance, 53.0);
            let object = logic.host_object(engine).unwrap();
            let height = if in_tunnel { 7.0 } else { 0.0 };
            let expected = Vec3::new(55.264, height, 11.503);
            let actual = object.get_position();
            assert!(
                actual.abs_diff_eq(expected, 0.001),
                "{actual:?} vs {expected:?}"
            );
            let forward = object.get_transform_matrix().x_axis;
            assert!((forward.z.p_atan2(forward.x) - 1.01649).abs() < 0.00001);
        }
    }

    #[test]
    fn railroad_car_drawable_updates_in_object_list_order() {
        for engine_first in [false, true] {
            let mut logic = GameLogic::new();
            // Newly created objects are prepended to the update list.
            let (engine, trailer) = if engine_first {
                let trailer = spawn_train(&mut logic, "CivilianTrainCar", Vec3::ZERO);
                let engine = spawn_train(&mut logic, "CivilianTrainEngine", Vec3::ZERO);
                (engine, trailer)
            } else {
                let engine = spawn_train(&mut logic, "CivilianTrainEngine", Vec3::ZERO);
                let trailer = spawn_train(&mut logic, "CivilianTrainCar", Vec3::ZERO);
                (engine, trailer)
            };
            let mut track = straight_track(100.0, None);
            track.is_looping = false;
            let mut head = HostRailroadCar::new_locomotive(engine);
            head.track = Some(track.clone());
            head.track_data_loaded = true;
            head.carriages_created = true;
            head.hitch_radius = 10.0;
            logic.restore_railroad_car(head);
            let mut car = HostRailroadCar::new_carriage(trailer);
            car.hitch_radius = 10.0;
            car.waiting_in_wings = false;
            logic.restore_railroad_car(car);
            assert!(logic.link_railroad_carriage(engine, trailer, engine, &track));

            logic.update_railroads();
            assert!(logic.host_object(engine).unwrap().display.appearance.drawable_hidden);
            assert_eq!(
                logic.host_object(trailer).unwrap().display.appearance.drawable_hidden,
                engine_first,
            );
            logic.update_railroads();
            assert!(logic.host_object(trailer).unwrap().display.appearance.drawable_hidden);

            logic.economy.infrastructure.railroad.get_mut(engine).unwrap().puller_distance = Some(50.0);
            logic.update_railroads();
            assert!(!logic.host_object(engine).unwrap().display.appearance.drawable_hidden);
            assert_eq!(
                logic.host_object(trailer).unwrap().display.appearance.drawable_hidden,
                !engine_first,
            );
            logic.update_railroads();
            assert!(!logic.host_object(trailer).unwrap().display.appearance.drawable_hidden);

            logic.economy.infrastructure.railroad.get_mut(engine).unwrap().puller_distance = Some(100.0);
            logic.update_railroads();
            assert!(logic.railroad_car(engine).unwrap().end_of_line);
            assert!(!logic.railroad_car(trailer).unwrap().end_of_line);
            assert!(logic.host_object(engine).unwrap().display.appearance.drawable_hidden);
            assert!(!logic.host_object(trailer).unwrap().display.appearance.drawable_hidden);
        }
    }

    #[test]
    fn railroad_smoke_uses_ground_depth_and_leaves_loop_visibility_alone() {
        let mut logic = GameLogic::new();
        let engine = spawn_train(
            &mut logic,
            "CivilianTrainEngine",
            Vec3::new(25.0, -4.0, 0.0),
        );
        let mut track = straight_track(100.0, None);
        track.points[0].is_tunnel_or_bridge = true;
        let mut head = HostRailroadCar::new_locomotive(engine);
        head.track = Some(track);
        head.track_data_loaded = true;
        head.carriages_created = true;
        head.hitch_radius = 10.0;
        head.puller_distance = Some(35.0);
        logic.restore_railroad_car(head);
        logic
            .objects
            .get_mut(&engine)
            .unwrap()
            .set_drawable_hidden(true);
        let over_water_bit = crate::game_logic::host_enum_table_residual::over_water_model_bit();

        logic.update_railroads();
        let object = logic.host_object(engine).unwrap();
        assert!(object.display.appearance.drawable_hidden);
        assert_eq!(object.get_position().y, -4.0);
        assert!(object.motion.surface.over_water);
        assert_ne!(object.model_condition_bits & (1u128 << over_water_bit), 0);

        let mut transform = object.get_transform_matrix();
        transform.w_axis.y = -3.0;
        assert!(logic.set_registered_object_transform(engine, transform));
        logic.update_railroads();
        let object = logic.host_object(engine).unwrap();
        assert!(object.display.appearance.drawable_hidden);
        assert_eq!(object.get_position().y, -3.0);
        assert!(!object.motion.surface.over_water);
        assert_eq!(object.model_condition_bits & (1u128 << over_water_bit), 0);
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
        let puller_distance = car.puller_distance.expect("conductor track distance");
        assert!(puller_distance > 0.0);
        assert_eq!(car.track_distance, puller_distance - car.hitch_radius * 2.0);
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
            first.host_object(trailer.object_id).unwrap().identity.template_name,
            "FreightFixture"
        );

        for (world, state) in [
            (&mut first, HostConductorState::ApplyBrakes),
            (&mut second, HostConductorState::Coast),
        ] {
            let car = world.economy.infrastructure.railroad.get_mut(id).unwrap();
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
            coasting.puller_distance,
            fast.puller_distance
                .map(|distance| distance + coasting.speed)
        );
    }

    #[test]
    fn railroad_hitches_allied_rear_chain_and_restores_its_producers() {
        use crate::fixture_content::{FixtureObject, admit_fixture_content};
        use crate::save_load::{SnapshotBuilder, WorldSnapshot};
        use game_engine::common::game_common::Relationship;

        fn world() -> (GameLogic, [ObjectId; 6]) {
            let mut logic = GameLogic::new();
            {
                let mut shroud = logic.services.world_services.shroud().lock().unwrap();
                shroud
                    .init_shroud_grid_at_origin_with_cell_size(
                        [0.0, 0.0],
                        512.0,
                        512.0,
                        crate::game_logic::partition_manager::PARTITION_CELL_SIZE_RESIDUAL,
                    )
                    .unwrap();
                logic.partition_manager.configure_grid_from_shroud(&shroud);
            }
            let rail = |name| {
                FixtureObject::new(name)
                    .kind_of("VEHICLE")
                    .health(1000.0)
                    .field("Geometry = CYLINDER")
                    .field("GeometryMajorRadius = 10")
                    .field("GeometryHeight = 4")
            };
            admit_fixture_content(
                &mut logic,
                &[
                    rail("MapEngine").module("Behavior = RailroadBehavior Rail\n IsLocomotive = Yes\n CarriageTemplateName = AuthoredCar AuthoredCar\nEnd"),
                    rail("MapCar").module("Behavior = RailroadBehavior Rail\nEnd"),
                    rail("AuthoredCar").module("Behavior = RailroadBehavior Rail\nEnd"),
                ],
                &[],
            );
            let mut allies = Player::new(0, Team::USA, "Allies", true);
            allies.set_map_relationship(1, Relationship::Enemies);
            logic.add_player(allies);
            logic.add_player(Player::new(1, Team::China, "Enemy", false));
            let mut spawn = |name, owner, x| {
                logic
                    .create_object_for_player(name, owner, Vec3::new(x, 0.0, 64.0))
                    .unwrap()
            };
            let engine = spawn("MapEngine", 0, 100.0);
            let forward_decoy = spawn("MapCar", 0, 105.0);
            let enemy = spawn("MapCar", 1, 80.0);
            let first = spawn("MapCar", 0, 79.0);
            let second = spawn("MapCar", 0, 59.0);
            let third = spawn("MapCar", 0, 39.0);
            let mut track = straight_track(400.0, None);
            for point in &mut track.points {
                point.position.z = 64.0;
            }
            logic.inject_railroad_track(engine, track);
            // Map admission runs the receiving partition update before the
            // first object update can search for map-placed carriages.
            logic
                .update_owned_partition_with_effects(&mut Default::default())
                .unwrap();
            (logic, [engine, forward_decoy, enemy, first, second, third])
        }

        // With the map-placed candidates gone, use the INI sequence and
        // retain the puller's controlling player on both births.
        let (mut fallback, [fallback_engine, candidates @ ..]) = world();
        for candidate in candidates {
            fallback.destroy_object(candidate).unwrap();
        }
        fallback.process_destroy_list();
        fallback.update_railroads();
        let first_spawn = fallback
            .railroad_car(fallback_engine)
            .unwrap()
            .trailer_id
            .unwrap();
        let second_spawn = fallback
            .railroad_car(first_spawn)
            .unwrap()
            .trailer_id
            .unwrap();
        for child in [first_spawn, second_spawn] {
            let car = fallback.host_object(child).unwrap();
            assert_eq!(car.identity.template_name, "AuthoredCar");
            assert_eq!(car.work.producer_id, Some(fallback_engine));
            assert_eq!(car.owner_player_id, Some(0));
        }
        assert_eq!(fallback.host_objects().registered_len(), 3);

        let (mut source, ids) = world();
        let (mut receiver, peer_ids) = world();
        assert_eq!(ids, peer_ids);
        let [engine, forward_decoy, enemy, first, second, third] = ids;
        let check_chain = |world: &GameLogic| {
            for (parent, child) in [(engine, first), (first, second), (second, third)] {
                let parent_state = world.railroad_car(parent).unwrap();
                let child_state = world.railroad_car(child).unwrap();
                assert_eq!(parent_state.trailer_id, Some(child));
                assert_eq!(world.host_object(child).unwrap().work.producer_id, Some(parent));
                assert_eq!(child_state.hitch_radius, 10.0);
                assert_eq!(
                    child_state.track_distance,
                    parent_state.track_distance - 20.0
                );
            }
            assert!(world.railroad_car(third).unwrap().trailer_id.is_none());
            for decoy in [forward_decoy, enemy] {
                assert!(!world.railroad_car(decoy).unwrap().has_ever_been_hitched);
                assert!(world.host_object(decoy).unwrap().work.producer_id.is_none());
            }
            assert_eq!(world.host_objects().registered_len(), ids.len());
        };

        source.update_railroads();
        check_chain(&source);
        assert!(receiver.railroad_car(engine).is_none());

        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let decoded = WorldSnapshot::from_bytes(&snapshot.to_bytes().unwrap()).unwrap();
        builder
            .restore_from_snapshot(&decoded, &mut receiver)
            .unwrap();
        check_chain(&receiver);
        source.update_railroads();
        receiver.update_railroads();
        check_chain(&receiver);
        assert_eq!(
            receiver
                .objects
                .ordered_ids(),
            source.objects.ordered_ids(),
        );
        for id in ids {
            let original = source.railroad_car(id).unwrap();
            let loaded = receiver.railroad_car(id).unwrap();
            assert_eq!(original, loaded);
            assert_eq!(
                source.host_object(id).unwrap().get_position(),
                receiver.host_object(id).unwrap().get_position(),
            );
        }
    }

    #[test]
    fn detached_carriage_coasts_in_object_order_and_resumes_mid_countdown() {
        use crate::save_load::{SnapshotBuilder, WorldSnapshot};

        fn world(head_first: bool) -> (GameLogic, ObjectId, ObjectId) {
            let mut world = GameLogic::new();
            // New objects are prepended to the C++ global update list.
            let (engine, car) = if !head_first {
                let engine = spawn_train(&mut world, "CivilianTrainEngine", Vec3::ZERO);
                let car = spawn_train(&mut world, "CivilianTrainCar", Vec3::ZERO);
                (engine, car)
            } else {
                let car = spawn_train(&mut world, "CivilianTrainCar", Vec3::ZERO);
                let engine = spawn_train(&mut world, "CivilianTrainEngine", Vec3::ZERO);
                (engine, car)
            };
            let mut track = straight_track(120.0, None);
            track.is_looping = false;
            let mut head = HostRailroadCar::new_locomotive(engine);
            head.track = Some(track.clone());
            head.track_data_loaded = true;
            head.carriages_created = true;
            head.hitch_radius = 10.0;
            head.puller_distance = Some(100.0);
            head.speed = 2.0;
            head.acceleration = 1.0;
            head.speed_max = 2.0;
            world.restore_railroad_car(head);

            let mut carriage = HostRailroadCar::new_carriage(car);
            carriage.friction = 0.75;
            carriage.hitch_radius = 10.0;
            world.restore_railroad_car(carriage);
            assert!(world.link_railroad_carriage(engine, car, engine, &track));
            (world, engine, car)
        }

        for head_first in [true, false] {
            let (mut source, engine, car) = world(head_first);
            source.update_railroads();
            let attached = source.railroad_car(car).unwrap();
            assert_eq!(attached.unpulled_updates, i32::from(head_first));
            assert_eq!(attached.puller_distance, Some(82.0));
            assert_eq!(attached.track_distance, 62.0);

            source.destroy_object(engine).unwrap();
            source.process_destroy_list();
            source.update_railroads();

            let builder = SnapshotBuilder::new();
            let snapshot = builder.create_world_snapshot(&source).unwrap();
            let saved = WorldSnapshot::from_bytes(&snapshot.to_bytes().unwrap()).unwrap();
            let (mut receiver, receiver_engine, receiver_car) = world(head_first);
            assert_eq!((engine, car), (receiver_engine, receiver_car));
            builder
                .restore_from_snapshot(&saved, &mut receiver)
                .unwrap();
            assert!(receiver.host_object(engine).is_none());

            let takeover = if head_first { 3 } else { 4 };
            for missed in 2..=takeover + 1 {
                source.update_railroads();
                receiver.update_railroads();
                let coast = source.railroad_car(car).unwrap();
                assert_eq!(coast, receiver.railroad_car(car).unwrap());
                assert_eq!(coast.is_lead_carriage, missed >= takeover);
                let (conductor, own, speed) = match missed.cmp(&takeover) {
                    std::cmp::Ordering::Less => (82.0, 62.0, 2.0),
                    std::cmp::Ordering::Equal => (83.5, 63.5, 1.5),
                    std::cmp::Ordering::Greater => (84.625, 64.625, 1.125),
                };
                assert_eq!(coast.puller_distance, Some(conductor));
                assert_eq!(coast.track_distance, own);
                assert_eq!(coast.speed, speed);
            }

            receiver.economy.infrastructure.railroad.get_mut(car).unwrap().puller_distance = Some(161.0);
            receiver.update_railroads();
            assert!(
                receiver
                    .host_object(car)
                    .is_none_or(|object| !object.is_alive())
            );
            receiver.process_destroy_list();
            assert!(receiver.host_object(car).is_none());
            assert!(receiver.railroad_car(car).is_none());
        }
    }

    #[test]
    fn railroad_disembark_orders_the_whole_train_once_after_restore() {
        use crate::fixture_content::{FixtureObject, admit_fixture_content};
        use crate::game_logic::AIState;
        use crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;
        use crate::save_load::{SnapshotBuilder, WorldSnapshot};

        fn world(disembark: bool) -> (GameLogic, [ObjectId; 4]) {
            let mut logic = GameLogic::new();
            let train = |name| {
                FixtureObject::new(name)
                    .kind_of("VEHICLE SELECTABLE")
                    .health(1000.0)
                    .field("Geometry = CYLINDER")
                    .field("GeometryMajorRadius = 10")
                    .field("GeometryHeight = 4")
                    .module("Behavior = TransportContain Passengers\n Slots = 2\n AllowInsideKindOf = INFANTRY\nEnd")
            };
            admit_fixture_content(
                &mut logic,
                &[
                    train("StationEngine")
                        .module("Behavior = RailroadBehavior Rail\n IsLocomotive = Yes\nEnd"),
                    train("StationCar").module("Behavior = RailroadBehavior Rail\nEnd"),
                    FixtureObject::new("StationRider")
                        .kind_of("INFANTRY SELECTABLE")
                        .health(100.0)
                        .field("TransportSlotCount = 1")
                        .walker(),
                ],
                &[],
            );
            logic.add_player(Player::new(0, Team::USA, "Train operator", true));
            let engine_pos = Vec3::new(100.0, 0.0, 64.0);
            let car_pos = engine_pos - Vec3::X * 20.0;
            let mut spawn =
                |name, position| logic.create_object_for_player(name, 0, position).unwrap();
            let engine = spawn("StationEngine", engine_pos);
            let car = spawn("StationCar", car_pos);
            let head_rider = spawn("StationRider", engine_pos);
            let trailer_rider = spawn("StationRider", car_pos);
            for (rider, hull) in [(head_rider, engine), (trailer_rider, car)] {
                assert!(logic.unit_command_order_enter(rider, hull));
                logic.update_ai(&[rider], 1.0 / 30.0).unwrap();
                assert_eq!(logic.host_object(rider).unwrap().transit.contained_by, Some(hull));
            }

            // The car behind the first point stands at the far end of the
            // loop, which has to be on the map for its rider to step out.
            let mut track = straight_track(120.0, None);
            for point in &mut track.points {
                point.position += engine_pos;
            }
            track.points[0].is_disembark = disembark;
            track.points[0].is_station = !disembark;
            logic.inject_railroad_track(engine, track.clone());
            logic.set_railroad_held(engine, true);
            let head = logic.economy.infrastructure.railroad.get_mut(engine).unwrap();
            head.carriages_created = true;
            head.puller_distance = Some(20.0);
            assert!(logic.link_railroad_carriage(engine, car, engine, &track));

            (logic, [engine, car, head_rider, trailer_rider])
        }

        let (mut source, ids) = world(true);
        let [engine, car, head_rider, trailer_rider] = ids;
        let riders = [(head_rider, engine), (trailer_rider, car)];
        source.update_railroads();
        let braking = source.railroad_car(engine).unwrap();
        assert_eq!(braking.conductor_state, HostConductorState::ApplyBrakes);
        assert!(braking.disembark);
        for (rider, hull) in riders {
            let object = source.host_object(rider).unwrap();
            assert_eq!(object.transit.contained_by, Some(hull));
            assert_ne!(object.ai_state(), AIState::Exiting);
        }

        let (mut receiver, receiver_ids) = world(true);
        assert_eq!(receiver_ids, ids);
        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let decoded = WorldSnapshot::from_bytes(&snapshot.to_bytes().unwrap()).unwrap();
        builder
            .restore_from_snapshot(&decoded, &mut receiver)
            .unwrap();

        source.update_railroads();
        receiver.update_railroads();
        for world in [&mut source, &mut receiver] {
            let stopped = world.railroad_car(engine).unwrap();
            assert_eq!(stopped.conductor_state, HostConductorState::WaitAtStation);
            assert!(!stopped.disembark);
            for (rider, hull) in riders {
                let object = world.host_object(rider).unwrap();
                assert_eq!(object.ai_state(), AIState::Exiting);
                assert_eq!(object.targeting.target, Some(hull));
                assert_eq!(object.transit.contained_by, Some(hull));
                assert_eq!(object.orders.last_command_source, HUNT_CMD_FROM_AI);
                world.update_owned_passenger_exit(rider).unwrap();
                assert!(world.host_object(rider).unwrap().transit.contained_by.is_none());
            }
            world.update_railroads();
            assert!(!world.railroad_car(engine).unwrap().disembark);
        }

        let (mut ordinary, ordinary_ids) = world(false);
        assert_eq!(ordinary_ids, ids);
        ordinary.update_railroads();
        ordinary.update_railroads();
        assert_eq!(
            ordinary.railroad_car(engine).unwrap().conductor_state,
            HostConductorState::WaitAtStation
        );
        for (rider, hull) in riders {
            let object = ordinary.host_object(rider).unwrap();
            assert_eq!(object.transit.contained_by, Some(hull));
            assert_ne!(object.ai_state(), AIState::Exiting);
        }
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
        let saved_puller_distance = before.puller_distance;
        assert!(saved_puller_distance.is_some_and(|distance| distance > 0.0));
        let saved_speed = before.speed;
        let saved_dist = before.track_distance;
        let saved_state = before.conductor_state;
        let saved_track = before.track.clone();
        logic.set_railroad_held(id, true);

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
        assert_eq!(after.puller_distance, saved_puller_distance);
        assert!((after.speed - saved_speed).abs() < 1e-5);
        assert!((after.track_distance - saved_dist).abs() < 1e-5);
        assert!(after.track_data_loaded);
        assert!(after.held);
        assert_eq!(after.track, saved_track);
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

    /// hitch chain is stamped at station and cleared on depart.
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
        logic.scenario.scripts_loaded = true;
        let id = spawn_train(&mut logic, "CivilianTrainEngine", Vec3::ZERO);
        if let Some(obj) = logic.objects.get_mut(&id) {
            obj.identity.name = "CivilianTrain".into();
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
            // Start inside the first segment, away from a wrapped station edge.
            car.puller_distance = Some(10.0 + car.hitch_radius * 2.0);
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
        assert_eq!(car.tick_conductor(), None);
        let cues = car.take_pending_audio();
        assert!(
            cues.iter()
                .any(|c| matches!(c.sound, RailroadSound::Whistle) && !c.stop),
            "wait/4 whistle: {cues:?}"
        );
        assert_eq!(car.tick_conductor(), None);
        assert_eq!(car.tick_conductor(), Some(RailroadStationEvent::Departed));
        let cues = car.take_pending_audio();
        assert!(
            cues.iter()
                .any(|c| matches!(c.sound, RailroadSound::Running) && c.looping && !c.stop),
            "depart running: {cues:?}"
        );
        assert!(car.running_sound_playing);
        assert_eq!(car.tick_conductor(), None);
        let cues = car.take_pending_audio();
        assert!(
            cues.iter()
                .all(|c| !matches!(c.sound, RailroadSound::Running) || c.stop),
            "no restart: {cues:?}"
        );

        let mut car = HostRailroadCar::new_locomotive(ObjectId(2));
        car.track = Some(straight_track(400.0, None));
        car.running_sound_playing = true;
        let (pos, _) = car.advance_along_track().expect("pos");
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
        logic.definitions.templates.insert(name.into(), tmpl);
        let id = logic
            .create_object(name, Team::USA, pos)
            .expect("spawn victim");
        if let Some(o) = logic.objects.get_mut(&id) {
            o.work.construction.percent = 1.0;
            o.status.under_construction = false;
            o.owner_player_id = Some(3);
            o.display.selection_radius = 8.0;
        }
        id
    }

    #[test]
    fn impact_event_name_matches_cpp_kindof() {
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
        let vol = railroad_impact_volume(0.0, 1.0, true);
        assert!(
            (0.25..=1.0).contains(&vol),
            "C++ MuLaw volume in [0.25, 1.0]: {vol}"
        );
    }

    #[test]
    fn collide_infantry_queues_meaty_hit() {
        let mut logic = GameLogic::new();
        let loco = spawn_train(&mut logic, "CivilianTrainEngine", Vec3::ZERO);
        logic.inject_railroad_track(loco, straight_track(400.0, None));
        let victim = spawn_victim(&mut logic, "AmericaRanger", Vec3::ZERO, &[KindOf::Infantry]);
        logic.update_railroads();
        logic
            .dispatch_railroad_contact(loco, victim, Vec3::ZERO, &mut Default::default())
            .unwrap();
        assert!(
            logic.queued_audio_events.iter().any(|e| {
                e.event_type == RAILROAD_MEATY_SOUND
                    && e.object_id.is_none()
                    && e.player_index == Some(3)
                    && e.position.is_some()
                    && !e.stop
            }),
            "sub-kill infantry collide must queue TrainMeatyHit: {:?}",
            logic.queued_audio_events
        );
    }

    #[test]
    fn collide_vehicle_queues_cpp_small_metal_hit() {
        let mut logic = GameLogic::new();
        let loco = spawn_train(&mut logic, "CivilianTrainEngine", Vec3::ZERO);
        logic.inject_railroad_track(loco, straight_track(400.0, None));
        let victim = spawn_victim(
            &mut logic,
            "AmericaTankCrusader",
            Vec3::ZERO,
            &[KindOf::Vehicle],
        );
        logic.update_railroads();
        logic
            .dispatch_railroad_contact(loco, victim, Vec3::ZERO, &mut Default::default())
            .unwrap();
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| { e.event_type == RAILROAD_SMALL_METAL_SOUND && e.object_id.is_none() }),
            "vehicle collide must queue TrainSmallMetalHit: {:?}",
            logic.queued_audio_events
        );
    }

    #[test]
    fn collide_huge_vehicle_queues_cpp_big_metal_hit() {
        let mut logic = GameLogic::new();
        let loco = spawn_train(&mut logic, "CivilianTrainEngine", Vec3::ZERO);
        logic.inject_railroad_track(loco, straight_track(400.0, None));
        let victim = spawn_victim(
            &mut logic,
            "ChinaTankOverlord",
            Vec3::ZERO,
            &[KindOf::Vehicle, KindOf::HugeVehicle],
        );
        logic.update_railroads();
        logic
            .dispatch_railroad_contact(loco, victim, Vec3::ZERO, &mut Default::default())
            .unwrap();
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| { e.event_type == RAILROAD_BIG_METAL_SOUND && e.object_id.is_none() }),
            "huge-vehicle collide must queue TrainBigMetalHit: {:?}",
            logic.queued_audio_events
        );
    }

    #[test]
    fn collide_faction_structure_queues_big_metal() {
        let mut logic = GameLogic::new();
        let loco = spawn_train(&mut logic, "CivilianTrainEngine", Vec3::ZERO);
        logic.inject_railroad_track(loco, straight_track(400.0, None));
        let victim = spawn_victim(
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
        logic
            .dispatch_railroad_contact(loco, victim, Vec3::ZERO, &mut Default::default())
            .unwrap();
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| { e.event_type == RAILROAD_BIG_METAL_SOUND && e.object_id.is_none() }),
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
            o.motion.collision.landing_bounce.sound_name = "VictimBounce".into();
        }
        logic.update_railroads();
        logic
            .dispatch_railroad_contact(loco, victim, Vec3::ZERO, &mut Default::default())
            .unwrap();
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| { e.event_type == "VictimBounce" && e.object_id.is_none() }),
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
        let victim = spawn_victim(&mut logic, "KillSpeedRanger", loco_pos, &[KindOf::Infantry]);
        logic.update_railroads();
        logic
            .dispatch_railroad_contact(loco, victim, Vec3::ZERO, &mut Default::default())
            .unwrap();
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
