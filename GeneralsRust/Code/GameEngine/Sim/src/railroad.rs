//! RailroadBehavior track traversal, conductor state, and per-world car registry.

use generals_game_domain::math::PortableMath as _;
use generals_game_domain::ObjectId;
use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// C++ `RailroadBehaviorModuleData::m_speedMax` default.
pub const RAILROAD_SPEED_MAX: f32 = 4.0;
/// C++ `m_acceleration` default.
pub const RAILROAD_ACCELERATION: f32 = 1.01;
/// C++ `m_braking` default.
pub const RAILROAD_BRAKING: f32 = 0.99;
/// C++ `m_friction` default.
pub const RAILROAD_FRICTION: f32 = 0.97;
/// C++ `m_waitAtStationTime` default (logic frames).
pub const RAILROAD_WAIT_AT_STATION_FRAMES: i32 = 150;
/// C++ `0.02f * direction` push-start while accelerating.
pub const RAILROAD_ACCEL_PUSH: f32 = 0.02;
/// C++ station-depart kick `0.05f * direction`.
pub const RAILROAD_STATION_DEPART_SPEED: f32 = 0.05;
/// C++ `fabs(speed) < 0.1f` stop threshold.
pub const RAILROAD_STOP_SPEED: f32 = 0.1;
/// C++ `getMajorRadius()` fallback when host geometry is missing.
pub const RAILROAD_DEFAULT_HITCH_RADIUS: f32 = 20.0;
/// C++ `FRAMES_UNPULLED_LONG_ENOUGH_TO_UNHITCH`.
pub const RAILROAD_UNHITCH_FRAMES: i32 = 2;
#[derive(Debug, Clone, PartialEq)]
pub enum RailroadSound {
    Running,
    Whistle,
    Clickety,
    Meaty,
    BigMetal,
    SmallMetal,
    VictimBounce(String),
}

/// Rules captured once from an admitted RailroadBehavior module.
#[derive(Debug, Clone)]
pub struct RailroadDefinition {
    pub role: RailroadTemplateRole,
    pub speed_max: f32,
    pub acceleration: f32,
    pub braking: f32,
    pub friction: f32,
    pub wait_at_station_time: i32,
    pub carriage_template_names: Vec<String>,
    pub running_garrison_speed_max: f32,
    pub kill_speed_min: f32,
    pub running_sound: String,
    pub whistle_sound: String,
    pub clickety_clack_sound: String,
    pub meaty_impact_sound: String,
    pub big_metal_impact_sound: String,
    pub small_metal_impact_sound: String,
}

impl RailroadDefinition {
    pub fn sound_name(&self, sound: &RailroadSound) -> Option<&str> {
        match sound {
            RailroadSound::Running => Some(&self.running_sound),
            RailroadSound::Whistle => Some(&self.whistle_sound),
            RailroadSound::Clickety => Some(&self.clickety_clack_sound),
            RailroadSound::Meaty => Some(&self.meaty_impact_sound),
            RailroadSound::BigMetal => Some(&self.big_metal_impact_sound),
            RailroadSound::SmallMetal => Some(&self.small_metal_impact_sound),
            RailroadSound::VictimBounce(_) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RailroadAudioCue {
    pub sound: RailroadSound,
    pub looping: bool,
    pub stop: bool,
    pub position: Option<Vec3>,
    pub player_index: Option<i32>,
}

pub const FACADE_HANDLE: u32 = 0x00_FACADE;

fn alnum_lower(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// `alnum_lower(s).contains(needle)` for any needle, without allocating for
/// ordinary template-name lengths.
fn alnum_lower_contains_any(s: &str, needles: &[&[u8]]) -> bool {
    let mut buf = [0u8; 128];
    let mut len = 0;
    for b in s.bytes().filter(u8::is_ascii_alphanumeric) {
        if len == buf.len() {
            let folded = alnum_lower(s);
            return needles.iter().any(|needle| {
                folded
                    .as_bytes()
                    .windows(needle.len())
                    .any(|w| w == *needle)
            });
        }
        buf[len] = b.to_ascii_lowercase();
        len += 1;
    }
    let folded = &buf[..len];
    needles
        .iter()
        .any(|needle| folded.windows(needle.len()).any(|w| w == *needle))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RailroadTemplateRole {
    Locomotive,
    Carriage,
}

pub fn railroad_template_role(template_name: &str) -> Option<RailroadTemplateRole> {
    if !alnum_lower_contains_any(template_name, &[b"train", b"locomotive", b"carriage"]) {
        return None;
    }
    let name = alnum_lower(template_name);
    if name.contains("transport") || name.contains("railed") {
        return None;
    }
    if name.contains("trainengine") || name.contains("locomotive") {
        return Some(RailroadTemplateRole::Locomotive);
    }
    (name.contains("traincar")
        || name.contains("traincoal")
        || name.contains("traintanker")
        || name.contains("traincaboose")
        || name.contains("carriage")
        || (name.contains("train")
            && (name.contains("car") || name.contains("coal") || name.contains("tanker"))))
    .then_some(RailroadTemplateRole::Carriage)
}

/// C++ `IsLocomotive = Yes` name residual (no KINDOF_TRAIN in retail).
pub fn is_railroad_locomotive_template(template_name: &str) -> bool {
    railroad_template_role(template_name) == Some(RailroadTemplateRole::Locomotive)
}

/// Map-placed / INI carriage residual.
pub fn is_railroad_carriage_template(template_name: &str) -> bool {
    railroad_template_role(template_name) == Some(RailroadTemplateRole::Carriage)
}

pub fn is_railroad_template(template_name: &str) -> bool {
    railroad_template_role(template_name).is_some()
}

/// C++ `RailroadBehavior::ConductorState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostConductorState {
    ApplyBrakes,
    WaitAtStation,
    Accelerate,
    Coast,
}

/// Effect emitted when the conductor stops at or leaves a station.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RailroadStationEvent {
    Arrived { disembark: bool },
    Departed,
}

/// C++ `TrackPoint`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostTrackPoint {
    pub position: Vec3,
    pub distance_from_prev: f32,
    pub distance_from_first: f32,
    pub handle: u32,
    pub is_station: bool,
    pub is_disembark: bool,
    pub is_ping_pong: bool,
    pub is_tunnel_or_bridge: bool,
}

/// C++ `TrainTrack`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HostTrainTrack {
    pub points: Vec<HostTrackPoint>,
    pub length: f32,
    pub is_looping: bool,
}

impl HostTrainTrack {
    /// C++ `RailroadBehavior::loadTrackData` walk of `getLink(0)`.
    pub fn from_linked_waypoints(
        waypoints: &[HostWaypointSnap],
        anchor_index: usize,
    ) -> Option<Self> {
        if waypoints.is_empty() || anchor_index >= waypoints.len() {
            return None;
        }
        let by_id: HashMap<u32, usize> = waypoints
            .iter()
            .enumerate()
            .map(|(i, w)| (w.id, i))
            .collect();
        let anchor = &waypoints[anchor_index];
        let mut track = HostTrainTrack::default();
        track.points.push(HostTrackPoint {
            position: anchor.position,
            distance_from_prev: 0.0,
            distance_from_first: 0.0,
            handle: anchor.id,
            is_station: anchor.name.ends_with("Station"),
            is_disembark: anchor.name.ends_with("Disembark"),
            is_ping_pong: false,
            is_tunnel_or_bridge: anchor.name.ends_with("Tunnel"),
        });
        let mut scanner_id = anchor.id;
        let mut hops = 0usize;
        loop {
            hops += 1;
            if hops > 4096 {
                break;
            }
            let Some(&idx) = by_id.get(&scanner_id) else {
                break;
            };
            let scanner = &waypoints[idx];
            let Some(next_id) = scanner.link0 else {
                break;
            };
            let Some(&next_idx) = by_id.get(&next_id) else {
                break;
            };
            let next = &waypoints[next_idx];
            let delta = next.position - scanner.position;
            let dist = delta.length();
            track.length += dist;
            track.points.push(HostTrackPoint {
                position: next.position,
                distance_from_prev: dist,
                distance_from_first: track.length,
                handle: scanner.id,
                is_station: next.name.ends_with("Station"),
                is_disembark: scanner.name.ends_with("Disembark"),
                is_ping_pong: scanner.name.ends_with("PingPong"),
                is_tunnel_or_bridge: next.name.ends_with("Tunnel"),
            });
            scanner_id = next.id;
            if scanner_id == anchor.id {
                track.is_looping = true;
                break;
            }
        }
        if track.points.len() < 2 {
            return None;
        }
        Some(track)
    }
}

/// Terrain / test waypoint snapshot (host XZ plane).
#[derive(Debug, Clone)]
pub struct HostWaypointSnap {
    pub id: u32,
    pub name: String,
    pub position: Vec3,
    pub link0: Option<u32>,
}

/// C++ Coord3D (x/y plane, z height) → host Vec3 (x/z plane, y height).
pub fn railroad_coord_to_host(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, z, y)
}

/// C++ `FindPosByPathDistance` interpolation.
pub fn find_pos_by_path_distance(
    track: &HostTrainTrack,
    dist: f32,
) -> (Vec3, bool, bool, Option<u32>) {
    let Some(last) = track.points.last() else {
        return (Vec3::ZERO, false, false, None);
    };
    let mut actual = dist;
    let mut waiting_in_wings = false;
    let mut end_of_line = false;
    if track.is_looping && track.length > 0.0 {
        while actual < 0.0 {
            actual += track.length;
        }
        while actual > track.length {
            actual -= track.length;
        }
    } else {
        if dist < 0.0 {
            waiting_in_wings = true;
        } else if dist >= track.length {
            end_of_line = true;
        }
        actual = dist.clamp(0.0, track.length);
    }
    if actual <= track.points[0].distance_from_first {
        return (
            track.points[0].position,
            waiting_in_wings,
            end_of_line,
            Some(track.points[0].handle),
        );
    }
    for pair in track.points.windows(2) {
        let this_pt = &pair[0];
        let next_pt = &pair[1];
        if this_pt.distance_from_first < actual && next_pt.distance_from_first >= actual {
            let difference = actual - this_pt.distance_from_first;
            let mut delta = next_pt.position - this_pt.position;
            let len = delta.length();
            if len > 0.0 {
                delta /= len;
            }
            return (
                this_pt.position + delta * difference,
                waiting_in_wings,
                end_of_line,
                Some(this_pt.handle),
            );
        }
    }
    (
        last.position,
        waiting_in_wings,
        end_of_line,
        Some(last.handle),
    )
}

/// Per-car C++ `RailroadBehavior` runtime.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostRailroadCar {
    pub object_id: ObjectId,
    pub is_locomotive: bool,
    pub is_lead_carriage: bool,
    pub track_data_loaded: bool,
    pub carriages_created: bool,
    pub has_ever_been_hitched: bool,
    pub held: bool,
    pub disembark: bool,
    pub in_tunnel: bool,
    pub waiting_in_wings: bool,
    pub end_of_line: bool,
    pub conductor_state: HostConductorState,
    pub speed: f32,
    pub direction: f32,
    /// The last upstream distance copied by getPulled, then advanced by a detached lead.
    pub puller_distance: Option<f32>,
    pub unpulled_updates: i32,
    pub track_distance: f32,
    pub wait_at_station_timer: i32,
    pub current_point_handle: u32,
    pub most_recent_special_handle: u32,
    pub trailer_id: Option<ObjectId>,
    pub hitch_radius: f32,
    pub speed_max: f32,
    pub acceleration: f32,
    pub braking: f32,
    pub friction: f32,
    pub wait_at_station_time: i32,
    pub carriage_template_names: Vec<String>,
    pub track: Option<HostTrainTrack>,
    /// C++ reloads the authored event with a fresh audio handle.
    #[serde(skip)]
    pub running_sound_playing: bool,
    #[serde(skip)]
    pending_audio: Vec<RailroadAudioCue>,
}

impl HostRailroadCar {
    pub fn capture_continuation(&self) -> Self {
        let mut saved = self.clone();
        saved.running_sound_playing = false;
        saved.pending_audio.clear();
        saved
    }

    pub fn new_locomotive(object_id: ObjectId) -> Self {
        Self {
            object_id,
            is_locomotive: true,
            is_lead_carriage: true,
            track_data_loaded: false,
            carriages_created: false,
            has_ever_been_hitched: false,
            held: false,
            disembark: false,
            in_tunnel: false,
            waiting_in_wings: true,
            end_of_line: false,
            conductor_state: HostConductorState::Accelerate,
            speed: 0.0,
            direction: 1.0,
            puller_distance: None,
            unpulled_updates: 0,
            track_distance: 0.0,
            wait_at_station_timer: 0,
            current_point_handle: FACADE_HANDLE,
            most_recent_special_handle: FACADE_HANDLE,
            trailer_id: None,
            hitch_radius: RAILROAD_DEFAULT_HITCH_RADIUS,
            speed_max: RAILROAD_SPEED_MAX,
            acceleration: RAILROAD_ACCELERATION,
            braking: RAILROAD_BRAKING,
            friction: RAILROAD_FRICTION,
            wait_at_station_time: RAILROAD_WAIT_AT_STATION_FRAMES,
            carriage_template_names: Vec::new(),
            track: None,
            running_sound_playing: false,
            pending_audio: Vec::new(),
        }
    }

    pub fn new_carriage(object_id: ObjectId) -> Self {
        let mut car = Self::new_locomotive(object_id);
        car.is_locomotive = false;
        car.is_lead_carriage = false;
        car.conductor_state = HostConductorState::Coast;
        car
    }

    fn ensure_running(&mut self) {
        if !self.running_sound_playing {
            self.play_running();
        }
    }

    fn play_running(&mut self) {
        self.running_sound_playing = true;
        self.pending_audio.push(RailroadAudioCue {
            sound: RailroadSound::Running,
            looping: true,
            stop: false,
            position: None,
            player_index: None,
        });
    }

    fn stop_running(&mut self) {
        if !self.running_sound_playing {
            return;
        }
        self.running_sound_playing = false;
        self.pending_audio.push(RailroadAudioCue {
            sound: RailroadSound::Running,
            looping: true,
            stop: true,
            position: None,
            player_index: None,
        });
    }

    pub fn take_pending_audio(&mut self) -> Vec<RailroadAudioCue> {
        std::mem::take(&mut self.pending_audio)
    }

    /// Only an active end of a train reports the railroad collision interface.
    pub fn is_railroad_contact_end(&self) -> bool {
        self.track.is_some()
            && !self.waiting_in_wings
            && !self.end_of_line
            && (self.is_lead_carriage || self.trailer_id.is_none())
    }

    /// C++ locomotive conductor block inside `RailroadBehavior::update`.
    pub fn tick_conductor(&mut self) -> Option<RailroadStationEvent> {
        if !self.is_locomotive {
            return None;
        }
        match self.conductor_state {
            HostConductorState::ApplyBrakes => {
                self.speed *= self.braking;
                if self.speed.abs() < RAILROAD_STOP_SPEED {
                    self.speed = 0.0;
                    self.wait_at_station_timer = self.wait_at_station_time;
                    self.conductor_state = HostConductorState::WaitAtStation;
                    return Some(RailroadStationEvent::Arrived {
                        disembark: std::mem::take(&mut self.disembark),
                    });
                }
            }
            HostConductorState::WaitAtStation => {
                self.wait_at_station_timer -= 1;
                if self.wait_at_station_timer <= 0 && !self.held {
                    self.conductor_state = HostConductorState::Accelerate;
                    self.speed = RAILROAD_STATION_DEPART_SPEED * self.direction;
                    // C++ :713 departure always adds m_runningSound; unlike
                    // the acceleration branch, an existing handle is no gate.
                    self.play_running();
                    return Some(RailroadStationEvent::Departed);
                } else if self.wait_at_station_timer == self.wait_at_station_time / 4 {
                    // C++ :719-721 whistle at wait/4.
                    self.pending_audio.push(RailroadAudioCue {
                        sound: RailroadSound::Whistle,
                        looping: false,
                        stop: false,
                        position: None,
                        player_index: None,
                    });
                }
            }
            HostConductorState::Accelerate => {
                self.speed += RAILROAD_ACCEL_PUSH * self.direction;
                self.speed *= self.acceleration;
                if self.speed > self.speed_max {
                    self.speed = self.speed_max;
                } else if self.speed < -self.speed_max {
                    self.speed = -self.speed_max;
                }
                // C++ :739-740 restart running if not already playing.
                self.ensure_running();
            }
            HostConductorState::Coast => {}
        }
        None
    }

    /// C++ lead-carriage `trackDistance += speed` + station sniff.
    pub fn advance_along_track(&mut self) -> Option<(Vec3, Vec3)> {
        let track = self.track.as_ref()?;
        let is_looping = track.is_looping;
        let length = track.length;
        if self.is_lead_carriage {
            if self.conductor_state == HostConductorState::Coast {
                self.speed *= self.friction;
                self.stop_running();
            }
            let mut distance = self.puller_distance.unwrap_or(self.track_distance) + self.speed;
            if is_looping && length > 0.0 {
                while distance > length {
                    distance -= length;
                }
                while distance < 0.0 {
                    distance += length;
                }
            }
            self.puller_distance = Some(distance);
            self.track_distance = distance - self.hitch_radius * 2.0;
        }
        let (puller_hitch, _, puller_reached_end, _) = find_pos_by_path_distance(
            self.track.as_ref()?,
            self.puller_distance.unwrap_or(self.track_distance),
        );
        // FindPosByPathDistance sets the end-of-line flag during either
        // lookup. Once set, it stays latched until the train is retired.
        self.end_of_line |= puller_reached_end;
        self.sample_track_position()
            .map(|rear| (rear, puller_hitch))
    }

    fn accept_pull(&mut self, upstream_distance: f32, speed: f32, direction: f32) -> Option<Vec3> {
        self.unpulled_updates = 0;
        self.puller_distance = Some(upstream_distance);
        self.track_distance = upstream_distance - self.hitch_radius * 2.0;
        self.speed = speed;
        self.direction = direction;
        self.has_ever_been_hitched = true;
        self.sample_track_position()
    }

    fn sample_track_position(&mut self) -> Option<Vec3> {
        let track_distance = self.track_distance;
        let (pos, waiting, end, handle) = {
            let track = self.track.as_ref()?;
            find_pos_by_path_distance(track, track_distance)
        };
        self.waiting_in_wings = waiting;
        self.end_of_line |= end;
        if let Some(handle) = handle {
            let edge = handle != self.current_point_handle;
            if edge {
                let pt = self
                    .track
                    .as_ref()
                    .and_then(|t| t.points.iter().find(|p| p.handle == handle).cloned());
                if let Some(pt) = pt {
                    self.in_tunnel = pt.is_tunnel_or_bridge;
                    if self.is_locomotive {
                        if pt.is_station || pt.is_disembark {
                            self.conductor_state = HostConductorState::ApplyBrakes;
                            self.disembark = pt.is_disembark && !pt.is_station;
                            // C++ :1432/:1438 station / disembark stop running.
                            self.stop_running();
                        } else if pt.is_ping_pong && self.most_recent_special_handle != handle {
                            self.most_recent_special_handle = handle;
                            self.conductor_state = HostConductorState::ApplyBrakes;
                            self.disembark = false;
                            self.stop_running();
                            self.direction = -self.direction;
                        }
                    }
                    // C++ :1451-1455 clickety at pose, volume speed/10 (pose only).
                    if !self.in_tunnel {
                        self.pending_audio.push(RailroadAudioCue {
                            sound: RailroadSound::Clickety,
                            looping: false,
                            stop: false,
                            position: Some(pos),
                            player_index: None,
                        });
                    }
                }
                self.current_point_handle = handle;
            }
        }
        Some(pos)
    }
}

#[derive(Debug, Default)]
pub struct RailroadStep {
    pub visuals: Vec<RailroadVisual>,
    pub station_events: Vec<(ObjectId, RailroadStationEvent)>,
    pub retire: Vec<ObjectId>,
}

#[derive(Debug)]
pub enum RailroadVisual {
    Pose(RailroadPose),
    Drawable {
        object_id: ObjectId,
        hidden: Option<bool>,
    },
}

impl RailroadVisual {
    fn drawable(car: &HostRailroadCar, is_looping: bool) -> Self {
        Self::Drawable {
            object_id: car.object_id,
            hidden: (!is_looping).then_some(car.waiting_in_wings || car.end_of_line),
        }
    }
}

#[derive(Debug)]
pub struct RailroadPose {
    pub object_id: ObjectId,
    rear: Vec3,
    puller_hitch: Vec3,
    hitch_radius: f32,
    in_tunnel: bool,
}

impl RailroadPose {
    fn new(car: &HostRailroadCar, rear: Vec3, puller_hitch: Vec3) -> Self {
        Self {
            object_id: car.object_id,
            rear,
            puller_hitch,
            hitch_radius: car.hitch_radius,
            in_tunnel: car.in_tunnel,
        }
    }

    /// C++ RailroadBehavior::updatePositionTrackDistance rotates about the
    /// previous rear hitch, then translates the hitch to its new track point.
    pub fn project(&self, previous: Mat4, ground_height: impl FnOnce(Vec3) -> f32) -> Mat4 {
        let center = previous.w_axis.truncate();
        let forward = previous.x_axis.truncate();
        let yaw = forward.z.p_atan2(forward.x);
        let (sin, cos) = yaw.p_sin_cos();
        let old_rear = center - Vec3::new(cos, 0.0, sin) * self.hitch_radius;
        let toward_puller = self.puller_hitch - old_rear;
        let desired_yaw = toward_puller.z.p_atan2(toward_puller.x);
        let delta = desired_yaw - yaw;
        let turn = if delta > std::f32::consts::PI {
            delta - std::f32::consts::TAU
        } else if delta < -std::f32::consts::PI {
            delta + std::f32::consts::TAU
        } else {
            delta
        };

        let rotation = Mat4::from_rotation_y(-turn);
        let mut transform = rotation * previous;
        let rotated_offset = rotation.transform_vector3(center - old_rear);
        let height = if self.in_tunnel {
            center.y
        } else {
            ground_height(old_rear)
        };
        transform.w_axis = (self.rear + rotated_offset).with_y(height).extend(1.0);
        transform
    }
}

#[derive(Debug, Clone, Default)]
pub struct HostRailroadRegistry {
    cars: HashMap<ObjectId, HostRailroadCar>,
    // This classification depends only on the exact template name.
    template_roles: rustc_hash::FxHashMap<String, Option<RailroadTemplateRole>>,
    /// Test / script inject: track used when TerrainLogic is empty.
    injected_tracks: HashMap<ObjectId, HostTrainTrack>,
    moved_count: u32,
}

impl HostRailroadRegistry {
    pub fn role_for_template(&mut self, name: &str) -> Option<RailroadTemplateRole> {
        if let Some(&role) = self.template_roles.get(name) {
            return role;
        }
        let role = railroad_template_role(name);
        self.template_roles.insert(name.to_owned(), role);
        role
    }

    pub fn get(&self, id: ObjectId) -> Option<&HostRailroadCar> {
        self.cars.get(&id)
    }

    #[inline]
    pub fn has_cars(&self) -> bool {
        !self.cars.is_empty()
    }

    pub fn get_mut(&mut self, id: ObjectId) -> Option<&mut HostRailroadCar> {
        self.cars.get_mut(&id)
    }

    pub fn inject_track(&mut self, id: ObjectId, track: HostTrainTrack) {
        self.injected_tracks.insert(id, track);
    }

    pub fn moved_count(&self) -> u32 {
        self.moved_count
    }

    pub fn ensure_car(&mut self, id: ObjectId, locomotive: bool) -> &mut HostRailroadCar {
        Self::admit_car(&mut self.cars, id, locomotive, None)
    }

    pub fn ensure_authored_car(
        &mut self,
        id: ObjectId,
        locomotive: bool,
        definition: Option<&RailroadDefinition>,
    ) -> &mut HostRailroadCar {
        Self::admit_car(&mut self.cars, id, locomotive, definition)
    }

    fn admit_car<'cars>(
        cars: &'cars mut HashMap<ObjectId, HostRailroadCar>,
        id: ObjectId,
        locomotive: bool,
        definition: Option<&RailroadDefinition>,
    ) -> &'cars mut HostRailroadCar {
        cars.entry(id).or_insert_with(|| {
            let mut car = if locomotive {
                HostRailroadCar::new_locomotive(id)
            } else {
                HostRailroadCar::new_carriage(id)
            };
            if let Some(definition) = definition {
                car.speed_max = definition.speed_max;
                car.acceleration = definition.acceleration;
                car.braking = definition.braking;
                car.friction = definition.friction;
                car.wait_at_station_time = definition.wait_at_station_time;
                car.carriage_template_names
                    .clone_from(&definition.carriage_template_names);
            }
            car
        })
    }

    pub fn attach_carriage(
        &mut self,
        puller: ObjectId,
        carriage: ObjectId,
        track: &HostTrainTrack,
        definition: Option<&RailroadDefinition>,
        hitch_radius: Option<f32>,
    ) -> bool {
        if puller == carriage
            || !self.cars.contains_key(&puller)
            || self
                .cars
                .get(&carriage)
                .is_some_and(|car| car.has_ever_been_hitched || car.is_locomotive)
            || definition.is_some_and(|rules| rules.role != RailroadTemplateRole::Carriage)
        {
            return false;
        }
        let car = self.ensure_authored_car(carriage, false, definition);
        if let Some(radius) = hitch_radius {
            car.hitch_radius = radius;
        }
        car.has_ever_been_hitched = true;
        car.track = Some(track.clone());
        car.track_data_loaded = true;
        if let Some(parent) = self.cars.get_mut(&puller) {
            parent.trailer_id = Some(carriage);
        }
        true
    }

    /// Walk the receiving chain in hitch order. A cyclic record is bounded
    /// here so station callbacks always return.
    pub fn chain(&self, head: ObjectId) -> impl Iterator<Item = ObjectId> + '_ {
        let mut used = rustc_hash::FxHashSet::default();
        std::iter::successors(Some(head), |&id| self.get(id)?.trailer_id)
            .take_while(move |&id| used.insert(id))
    }

    pub fn remove_car(&mut self, id: ObjectId) -> Option<HostRailroadCar> {
        self.injected_tracks.remove(&id);
        self.cars.remove(&id)
    }

    /// C++ update and getPulled run in object-list order. A pull later in
    /// that same frame resets the counter written by the carriage update.
    pub fn step_car(
        &mut self,
        id: ObjectId,
        step: &mut RailroadStep,
        mut object_exists: impl FnMut(ObjectId) -> bool,
    ) {
        if step.retire.contains(&id) {
            return;
        }
        let limit = self.cars.len();
        let Some(car) = self.cars.get_mut(&id) else {
            return;
        };
        let Some(track) = &car.track else {
            return;
        };
        let is_looping = track.is_looping;
        if car.unpulled_updates > RAILROAD_UNHITCH_FRAMES {
            car.is_lead_carriage = true;
        }
        if !car.is_lead_carriage {
            car.unpulled_updates += 1;
            step.visuals.push(RailroadVisual::drawable(car, is_looping));
            return;
        }
        if let Some(event) = car.tick_conductor() {
            step.station_events.push((id, event));
        }
        let Some((mut rear, puller_hitch)) = car.advance_along_track() else {
            return;
        };
        step.visuals.push(RailroadVisual::Pose(RailroadPose::new(
            car,
            rear,
            puller_hitch,
        )));
        let drawable = RailroadVisual::drawable(car, is_looping);
        self.moved_count = self.moved_count.saturating_add(1);

        let mut previous = id;
        let mut next = car.trailer_id;
        let mut distance = car.track_distance;
        let speed = car.speed;
        let direction = car.direction;
        for _ in 0..limit {
            let Some(trailer) =
                next.filter(|&trailer| object_exists(trailer) && !step.retire.contains(&trailer))
            else {
                if let Some(tail) = self.cars.get_mut(&previous) {
                    tail.trailer_id = None;
                    if tail.end_of_line {
                        step.retire.push(previous);
                    }
                }
                break;
            };
            let Some(trailer_car) = self.cars.get_mut(&trailer) else {
                break;
            };
            if trailer_car.track.is_none() {
                trailer_car.unpulled_updates = 0;
                break;
            }
            if let Some(position) = trailer_car.accept_pull(distance, speed, direction) {
                step.visuals.push(RailroadVisual::Pose(RailroadPose::new(
                    trailer_car,
                    position,
                    rear,
                )));
                rear = position;
            }
            previous = trailer;
            next = trailer_car.trailer_id;
            distance = trailer_car.track_distance;
        }
        // Only a car's own update changes its drawable state. The recursive
        // getPulled call above changes pose but leaves the drawable flags alone.
        step.visuals.push(drawable);
    }

    pub fn load_car_track(
        &mut self,
        id: ObjectId,
        locomotive: bool,
        definition: Option<&RailroadDefinition>,
        position: Vec3,
        waypoints: &[HostWaypointSnap],
    ) {
        let injected = self.injected_tracks.get(&id);
        let car = Self::admit_car(&mut self.cars, id, locomotive, definition);
        if car.track_data_loaded {
            return;
        }
        if locomotive {
            car.track = injected
                .cloned()
                .or_else(|| load_track_near(position, waypoints));
        }
        car.track_data_loaded = true;
    }

    /// Replace a car after save/load. C++ `RailroadBehavior::xfer` v3.
    pub fn restore_car(&mut self, mut car: HostRailroadCar) {
        // Xfer v3 keeps no playing handle. The next conductor update can
        // start the receiving template's loop on its own mixer.
        car.running_sound_playing = false;
        self.cars.insert(car.object_id, car);
    }

    /// Capture continuations in the caller's object-registration order.
    /// Objects without railroad state have no continuation, matching the
    /// object-order scan C++ performs through RailroadBehavior instances.
    pub fn capture_continuations_in_order(
        &self,
        object_ids: impl IntoIterator<Item = ObjectId>,
    ) -> Vec<HostRailroadCar> {
        object_ids
            .into_iter()
            .filter_map(|id| self.get(id))
            .map(HostRailroadCar::capture_continuation)
            .collect()
    }

    /// Reject malformed owners and pull continuations before any receiving
    /// railroad state is replaced. Error strings are save-format compatibility
    /// behavior and must not be softened or reordered.
    pub fn validate_continuations(
        cars: &[HostRailroadCar],
        mut contains_object: impl FnMut(ObjectId) -> bool,
    ) -> Result<(), String> {
        let mut seen = std::collections::HashSet::new();
        for car in cars {
            let id = car.object_id;
            if id.0 == 0 || !contains_object(id) || !seen.insert(id) {
                return Err(format!("invalid railroad continuation owner {}", id.0));
            }
            if !(0..=RAILROAD_UNHITCH_FRAMES + 1).contains(&car.unpulled_updates)
                || car
                    .puller_distance
                    .is_some_and(|distance| !distance.is_finite())
            {
                return Err(format!(
                    "invalid railroad pull continuation for object {}",
                    id.0
                ));
            }
        }
        Ok(())
    }

    /// Rebuild a registry from validated continuations. `restore_car` keeps
    /// the C++ xfer rule that no running-audio handle survives save/load.
    pub fn from_car_continuations(cars: &[HostRailroadCar]) -> Self {
        let mut registry = Self::default();
        for car in cars {
            registry.restore_car(car.clone());
        }
        registry
    }

    pub fn drain_audio(
        &mut self,
        order: impl Iterator<Item = ObjectId>,
    ) -> Vec<(ObjectId, RailroadAudioCue)> {
        let mut out = Vec::new();
        for id in order {
            let Some(car) = self.cars.get_mut(&id) else {
                continue;
            };
            out.extend(car.take_pending_audio().into_iter().map(|cue| (id, cue)));
        }
        out
    }
}

fn load_track_near(pos: Vec3, snaps: &[HostWaypointSnap]) -> Option<HostTrainTrack> {
    if snaps.is_empty() {
        return None;
    }
    let mut best = 0usize;
    let mut best_d = f32::MAX;
    for (i, wp) in snaps.iter().enumerate() {
        let d = (wp.position - pos).length();
        if d < best_d {
            best_d = d;
            best = i;
        }
    }
    HostTrainTrack::from_linked_waypoints(snaps, best)
}

#[cfg(test)]
mod pose_tests {
    use super::*;

    #[test]
    fn projection_matches_cpp_rear_hitch_and_elevation() {
        // Outputs of RailroadBehavior::updatePositionTrackDistance on the
        // straight and elbow segments of the extracted C++ fixture.
        for (old_xz, old_yaw, rear_xz, hitch_xz, in_tunnel, expected, expected_yaw) in [
            (
                (22.0, 0.0),
                0.0,
                (15.0, 0.0),
                (35.0, 0.0),
                false,
                Vec3::new(25.0, 1.2, 0.0),
                0.0,
            ),
            (
                (47.0, 2.0),
                0.0,
                (50.0, 3.0),
                (50.0, 23.0),
                false,
                Vec3::new(55.264, 3.6, 11.503),
                1.01649,
            ),
            (
                (47.0, 2.0),
                0.0,
                (50.0, 3.0),
                (50.0, 23.0),
                true,
                Vec3::new(55.264, 7.0, 11.503),
                1.01649,
            ),
            (
                (50.0, 17.0),
                std::f32::consts::FRAC_PI_2,
                (26.0, 0.0),
                (46.0, 0.0),
                false,
                Vec3::new(21.039, 4.65, -8.682),
                -2.08994,
            ),
        ] {
            let pose = RailroadPose {
                object_id: ObjectId(1),
                rear: Vec3::new(rear_xz.0, 3.0, rear_xz.1),
                puller_hitch: Vec3::new(hitch_xz.0, 3.0, hitch_xz.1),
                hitch_radius: 10.0,
                in_tunnel,
            };
            let previous = Mat4::from_translation(Vec3::new(old_xz.0, 7.0, old_xz.1))
                * Mat4::from_rotation_y(-old_yaw);
            let projected = pose.project(previous, |rear| {
                assert!(!in_tunnel);
                rear.x * 0.1 - rear.z * 0.05
            });
            let position = projected.w_axis.truncate();
            let yaw = projected.x_axis.z.p_atan2(projected.x_axis.x);
            assert!(
                position.abs_diff_eq(expected, 0.001),
                "{position:?} vs {expected:?}"
            );
            assert!(
                (yaw - expected_yaw).abs() < 0.00001,
                "{yaw} vs {expected_yaw}"
            );
        }
    }
}

#[cfg(test)]
mod serde_tests {
    use super::*;

    #[test]
    fn railroad_capture_preserves_input_order_and_omits_unregistered_ids() {
        let mut registry = HostRailroadRegistry::default();
        let mut first = HostRailroadCar::new_locomotive(ObjectId(9));
        first.track_distance = 19.5;
        first.held = true;
        let mut second = HostRailroadCar::new_carriage(ObjectId(4));
        second.track_distance = 7.25;
        second.unpulled_updates = 2;
        registry.restore_car(first);
        registry.restore_car(second);

        let captured =
            registry.capture_continuations_in_order([ObjectId(4), ObjectId(999), ObjectId(9)]);

        assert_eq!(
            captured.iter().map(|car| car.object_id).collect::<Vec<_>>(),
            vec![ObjectId(4), ObjectId(9)]
        );
        assert_eq!(captured[0].track_distance, 7.25);
        assert_eq!(captured[0].unpulled_updates, 2);
        assert_eq!(captured[1].track_distance, 19.5);
        assert!(captured[1].held);
    }

    #[test]
    fn railroad_validate_rejects_missing_zero_and_duplicate_owners() {
        let valid = HostRailroadCar::new_locomotive(ObjectId(7));
        assert!(
            HostRailroadRegistry::validate_continuations(&[valid.clone()], |id| id == ObjectId(7))
                .is_ok()
        );

        let zero = HostRailroadCar::new_locomotive(ObjectId(0));
        assert_eq!(
            HostRailroadRegistry::validate_continuations(&[zero], |_| true).unwrap_err(),
            "invalid railroad continuation owner 0"
        );
        assert_eq!(
            HostRailroadRegistry::validate_continuations(&[valid.clone()], |_| false).unwrap_err(),
            "invalid railroad continuation owner 7"
        );
        assert_eq!(
            HostRailroadRegistry::validate_continuations(&[valid.clone(), valid], |id| id
                == ObjectId(7),)
            .unwrap_err(),
            "invalid railroad continuation owner 7"
        );
    }

    #[test]
    fn railroad_validate_rejects_invalid_pull_continuations() {
        let mut invalid_count = HostRailroadCar::new_locomotive(ObjectId(7));
        invalid_count.unpulled_updates = -1;
        let mut overflow_count = invalid_count.clone();
        overflow_count.unpulled_updates = RAILROAD_UNHITCH_FRAMES + 2;
        let mut infinite = HostRailroadCar::new_locomotive(ObjectId(7));
        infinite.puller_distance = Some(f32::INFINITY);
        let mut nan = HostRailroadCar::new_locomotive(ObjectId(7));
        nan.puller_distance = Some(f32::NAN);

        for invalid in [invalid_count, overflow_count, infinite, nan] {
            assert_eq!(
                HostRailroadRegistry::validate_continuations(&[invalid], |_| true).unwrap_err(),
                "invalid railroad pull continuation for object 7"
            );
        }

        let mut boundary = HostRailroadCar::new_locomotive(ObjectId(7));
        boundary.unpulled_updates = RAILROAD_UNHITCH_FRAMES + 1;
        boundary.puller_distance = Some(55.5);
        assert!(HostRailroadRegistry::validate_continuations(&[boundary], |_| true).is_ok());
    }

    #[test]
    fn railroad_rebuild_preserves_continuation_and_resets_running_audio() {
        let mut car = HostRailroadCar::new_locomotive(ObjectId(7));
        car.conductor_state = HostConductorState::WaitAtStation;
        car.track_distance = 55.0;
        car.wait_at_station_timer = 12;
        car.held = true;
        car.running_sound_playing = true;

        let registry = HostRailroadRegistry::from_car_continuations(&[car]);
        let restored = registry.get(ObjectId(7)).unwrap();

        assert_eq!(restored.conductor_state, HostConductorState::WaitAtStation);
        assert_eq!(restored.track_distance, 55.0);
        assert_eq!(restored.wait_at_station_timer, 12);
        assert!(restored.held);
        assert!(!restored.running_sound_playing);
    }
}
