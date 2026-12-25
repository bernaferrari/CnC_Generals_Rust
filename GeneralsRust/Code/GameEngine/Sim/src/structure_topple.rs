//! StructureToppleUpdate fall continuation and ordered crush sweep.
use generals_game_domain::math::PortableMath as _;
use serde::{Deserialize, Serialize};
use game_engine::common::random_value::RandomState;

mod phases;

/// C++ TOPPLE_ACCELERATION_FACTOR
pub const STRUCTURE_TOPPLE_ACCEL_FACTOR: f32 = 0.02;
/// Default structural integrity residual (INI StructuralIntegrity).
pub const STRUCTURE_TOPPLE_INTEGRITY_DEFAULT: f32 = 0.1;
/// Default structural decay residual per frame (INI StructuralDecay).
pub const STRUCTURE_TOPPLE_DECAY_DEFAULT: f32 = 0.0;
/// C++ THETA_CEILING — crush only when remaining angle to ground ≤ this.
pub const STRUCTURE_TOPPLE_THETA_CEILING: f32 = std::f32::consts::PI / 6.0;
/// C++ WEAPON_SPACING_PERPENDICULAR residual (along fall).
pub const STRUCTURE_TOPPLE_WEAPON_SPACING: f32 = 25.0;
/// C++ WEAPON_SPACING_PARALLEL residual (across facing).
pub const STRUCTURE_TOPPLE_WEAPON_SPACING_PARALLEL: f32 = 25.0;
/// Retail Object INI `CrushingWeaponName` residual.
pub const STRUCTURE_TOPPLE_CRUSHING_WEAPON_NAME: &str = "ToppledStructureWeapon";
/// Retail Object INI `CrushingFX` residual.
pub const STRUCTURE_TOPPLE_CRUSHING_FX: &str = "FX_DefaultStructureCrushing";
/// Retail `Weapon ToppledStructureWeapon` PrimaryDamage.
pub const TOPPLED_STRUCTURE_WEAPON_PRIMARY_DAMAGE: f32 = 9999.0;
/// Retail `Weapon ToppledStructureWeapon` PrimaryDamageRadius.
pub const TOPPLED_STRUCTURE_WEAPON_PRIMARY_RADIUS: f32 = 20.0;
/// Default building height residual when geometry missing.
pub const STRUCTURE_TOPPLE_DEFAULT_HEIGHT: f32 = 40.0;
/// Default facing half-width residual.
pub const STRUCTURE_TOPPLE_DEFAULT_FACING_WIDTH: f32 = 20.0;

fn default_crushing_weapon_name() -> String {
    STRUCTURE_TOPPLE_CRUSHING_WEAPON_NAME.to_string()
}

fn default_crushing_fx() -> String {
    STRUCTURE_TOPPLE_CRUSHING_FX.to_string()
}

/// Resolve the named crushing weapon against the world's admitted rules.
/// Detached fixtures can use the stock weapon values without a catalog.
pub fn resolve_crushing_weapon(
    catalog: Option<&crate::weapon::WeaponCatalog>,
    name: &str,
) -> (f32, f32) {
    if let Some(catalog) = catalog {
        return catalog.get_by_name(name).map_or((0.0, 0.0), |weapon| {
            (weapon.primary_damage, weapon.primary_damage_radius.max(0.0))
        });
    }
    if name.eq_ignore_ascii_case(STRUCTURE_TOPPLE_CRUSHING_WEAPON_NAME) {
        (
            TOPPLED_STRUCTURE_WEAPON_PRIMARY_DAMAGE,
            TOPPLED_STRUCTURE_WEAPON_PRIMARY_RADIUS,
        )
    } else {
        (0.0, 0.0)
    }
}

fn default_crush_damage() -> f32 {
    TOPPLED_STRUCTURE_WEAPON_PRIMARY_DAMAGE
}

fn default_crush_radius() -> f32 {
    TOPPLED_STRUCTURE_WEAPON_PRIMARY_RADIUS
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum StructureToppleState {
    #[default]
    Standing = 0,
    WaitingForStart = 1,
    Toppling = 2,
    WaitingForDone = 3,
    Done = 4,
}

/// Leftover StructureTopple FXList event queued for live dispatch.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StructureToppleFxEvent {
    pub name: String,
    /// `true` = leftover/C++ `doFXObj` (Done/Angle); `false` = `doFXPos` (Start/Delay).
    pub at_object: bool,
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// Per-structure StructureToppleUpdate residual.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StructureToppleRuntime {
    pub state: StructureToppleState,
    pub topple_start_frame: u32,
    pub dir_x: f32,
    pub dir_y: f32,
    pub topple_velocity: f32,
    pub accumulated_angle: f32,
    pub structural_integrity: f32,
    pub structural_decay: f32,
    pub done_frame: u32,
    /// Presentation lean (radians) — mirrors tree topple lean field consumers.
    pub lean_radians: f32,
    /// C++ m_lastCrushedLocation residual (distance along fall already crushed).
    pub last_crushed_location: f32,
    /// Building height residual for crush projection.
    pub building_height: f32,
    /// Facing half-width residual for crush line.
    pub facing_width: f32,
    /// Authored CrushingWeaponName (empty → C++ `wt == NULL` no-op).
    #[serde(default = "default_crushing_weapon_name")]
    pub crushing_weapon_name: String,
    /// Authored CrushingFX list name.
    #[serde(default = "default_crushing_fx")]
    pub crushing_fx: String,
    /// Resolved CrushingWeaponName PrimaryDamage (0 → no fire).
    #[serde(default = "default_crush_damage")]
    pub crush_damage: f32,
    /// Resolved CrushingWeaponName PrimaryDamageRadius.
    #[serde(default = "default_crush_radius")]
    pub crush_radius: f32,
    /// Authored geometry major radius (0 → use `facing_width`).
    #[serde(default)]
    pub major_radius: f32,
    /// Authored geometry minor radius.
    #[serde(default)]
    pub minor_radius: f32,
    /// Building yaw used for C++ facingWidth projection.
    #[serde(default)]
    pub orientation: f32,
    /// Building world pose for Start/Delay FX (`doFXPos`).
    #[serde(default)]
    pub building_x: f32,
    #[serde(default)]
    pub building_y: f32,
    #[serde(default)]
    pub building_z: f32,
    /// Authored leftover `ToppleStartFX`.
    #[serde(default)]
    pub topple_start_fx: String,
    /// Authored leftover `ToppleDelayFX`.
    #[serde(default)]
    pub topple_delay_fx: String,
    /// Authored leftover `ToppleDoneFX`.
    #[serde(default)]
    pub topple_done_fx: String,
    /// Authored leftover `AngleFX` (radians, FXList name).
    #[serde(default)]
    pub angle_fx: Vec<(f32, String)>,
    #[serde(default)]
    pub min_burst_delay: u32,
    #[serde(default)]
    pub max_burst_delay: u32,
    #[serde(default)]
    pub next_burst_frame: u32,
    /// C++ initial GameClient burst-delay draw happens after ToppleStartFX.
    #[serde(default)]
    pub initial_burst_scheduled: bool,
    #[serde(default)]
    pub delay_burst_x: f32,
    #[serde(default)]
    pub delay_burst_y: f32,
    #[serde(default)]
    pub delay_burst_z: f32,
    #[serde(default)]
    pub start_fx_played: bool,
    #[serde(default)]
    pub done_fx_played: bool,
    #[serde(default)]
    pub last_polled_angle: f32,
    #[serde(default)]
    pub pending_fx: Vec<StructureToppleFxEvent>,
}

impl Default for StructureToppleRuntime {
    fn default() -> Self {
        Self {
            state: StructureToppleState::Standing,
            topple_start_frame: 0,
            dir_x: 1.0,
            dir_y: 0.0,
            topple_velocity: 0.0,
            accumulated_angle: 0.0,
            structural_integrity: STRUCTURE_TOPPLE_INTEGRITY_DEFAULT,
            structural_decay: STRUCTURE_TOPPLE_DECAY_DEFAULT,
            done_frame: 0,
            lean_radians: 0.0,
            last_crushed_location: 0.0,
            building_height: STRUCTURE_TOPPLE_DEFAULT_HEIGHT,
            facing_width: STRUCTURE_TOPPLE_DEFAULT_FACING_WIDTH,
            crushing_weapon_name: default_crushing_weapon_name(),
            crushing_fx: default_crushing_fx(),
            crush_damage: TOPPLED_STRUCTURE_WEAPON_PRIMARY_DAMAGE,
            crush_radius: TOPPLED_STRUCTURE_WEAPON_PRIMARY_RADIUS,
            major_radius: 0.0,
            minor_radius: 0.0,
            orientation: 0.0,
            building_x: 0.0,
            building_y: 0.0,
            building_z: 0.0,
            topple_start_fx: String::new(),
            topple_delay_fx: String::new(),
            topple_done_fx: String::new(),
            angle_fx: Vec::new(),
            min_burst_delay: 0,
            max_burst_delay: 0,
            next_burst_frame: 0,
            initial_burst_scheduled: false,
            delay_burst_x: 0.0,
            delay_burst_y: 0.0,
            delay_burst_z: 0.0,
            start_fx_played: false,
            done_fx_played: false,
            last_polled_angle: 0.0,
            pending_fx: Vec::new(),
        }
    }
}

impl StructureToppleRuntime {
    pub fn is_standing(&self) -> bool {
        self.state == StructureToppleState::Standing
    }

    pub fn is_active(&self) -> bool {
        !matches!(
            self.state,
            StructureToppleState::Standing | StructureToppleState::Done
        )
    }

    /// C++ beginStructureTopple residual.
    pub fn begin(
        &mut self,
        current_frame: u32,
        dir_x: f32,
        dir_y: f32,
        delay_frames: u32,
        client_random: &mut RandomState,
    ) {
        if !self.is_standing() {
            return;
        }
        let mut dx = dir_x;
        let mut dy = dir_y;
        let len = (dx * dx + dy * dy).sqrt();
        if len > 1e-6 {
            dx /= len;
            dy /= len;
        } else {
            dx = 1.0;
            dy = 0.0;
        }
        self.dir_x = dx;
        self.dir_y = dy;
        self.topple_start_frame = current_frame.wrapping_add(delay_frames);
        self.topple_velocity = 0.0;
        self.accumulated_angle = 0.001;
        self.lean_radians = 0.0;
        self.last_crushed_location = 0.0;
        self.structural_integrity = STRUCTURE_TOPPLE_INTEGRITY_DEFAULT;
        self.start_fx_played = false;
        self.done_fx_played = false;
        self.last_polled_angle = 0.0;
        self.initial_burst_scheduled = false;
        self.pending_fx.clear();
        self.state = StructureToppleState::WaitingForStart;
        self.refresh_delay_burst_location();
        self.poll_fx(current_frame, client_random);
    }

    /// Component adapter over the same bounded original phases. Production
    /// lends its owner between these phases to execute FX and crushing.
    pub fn tick(&mut self, current_frame: u32, client_random: &mut RandomState) -> bool {
        let (toppling, effects) = self.prepare_owned_update(current_frame, client_random);
        self.pending_fx.extend(effects);
        if toppling {
            self.advance_owned_angle();
            self.finish_owned_angle(current_frame);
            self.queue_owned_toppling_burst(current_frame, client_random);
            self.lean_radians += self.topple_velocity;
        }
        self.complete_owned_update(current_frame)
    }
}

/// Authored StructureToppleUpdate crush + leftover Start/Delay/Done/Angle FX.
#[derive(Debug, Clone, Default)]
pub struct StructureToppleEffects {
    pub weapon: String,
    pub fx: String,
    pub start_fx: String,
    pub delay_fx: String,
    pub done_fx: String,
    pub angle_fx: Vec<(f32, String)>,
    pub min_burst_delay: u32,
    pub max_burst_delay: u32,
}

/// World-space crush sample from structure topple sweep.
#[derive(Debug, Clone, Copy)]
pub struct StructureToppleCrushSample {
    pub x: f32,
    pub z: f32,
    pub damage: f32,
    pub radius: f32,
}

impl StructureToppleRuntime {
    /// Remaining angle to ground (C++ theta passed to applyCrushingDamage).
    pub fn remaining_theta(&self) -> f32 {
        (std::f32::consts::FRAC_PI_2 - self.accumulated_angle).max(0.0)
    }

    /// C++ facingWidth = length(major*sin(orient-topple), minor*cos) / 2.
    pub fn crush_facing_width(&self) -> f32 {
        if self.major_radius > 1e-6 || self.minor_radius > 1e-6 {
            facing_width(
                self.orientation,
                self.dir_y.p_atan2(self.dir_x),
                self.major_radius,
                self.minor_radius,
            )
        } else {
            self.facing_width
        }
    }

    /// Bind the resolved receiving weapon, or zero damage for an empty name.
    pub fn bind_crushing_weapon(&mut self, name: &str, damage: f32, radius: f32) {
        self.crushing_weapon_name = name.to_owned();
        self.crush_damage = damage;
        self.crush_radius = radius;
        if self.crushing_fx.is_empty() {
            self.crushing_fx = default_crushing_fx();
        }
    }

    /// Stamp geometry used for height + facingWidth (C++ getMaxHeightAbovePosition).
    pub fn bind_geometry(
        &mut self,
        height: f32,
        major_radius: f32,
        minor_radius: f32,
        orientation: f32,
    ) {
        self.building_height = height;
        self.major_radius = major_radius.max(0.0);
        self.minor_radius = minor_radius.max(0.0);
        self.orientation = orientation;
        self.facing_width = self.crush_facing_width();
    }

    /// Stamp world pose used by leftover `doFXPos` Start/Delay.
    pub fn bind_world_pos(&mut self, x: f32, y: f32, z: f32) {
        self.building_x = x;
        self.building_y = y;
        self.building_z = z;
    }

    /// Bind leftover ToppleStart/Delay/Done/AngleFX + burst delay.
    pub fn bind_topple_fx(&mut self, peel: &StructureToppleEffects) {
        if !peel.start_fx.is_empty() {
            self.topple_start_fx = peel.start_fx.clone();
        }
        if !peel.delay_fx.is_empty() {
            self.topple_delay_fx = peel.delay_fx.clone();
        }
        if !peel.done_fx.is_empty() {
            self.topple_done_fx = peel.done_fx.clone();
        }
        if !peel.angle_fx.is_empty() {
            self.angle_fx = peel.angle_fx.clone();
        }
        self.min_burst_delay = peel.min_burst_delay;
        self.max_burst_delay = peel.max_burst_delay;
    }

    fn refresh_delay_burst_location(&mut self) {
        let avg = if self.major_radius > 1e-6 || self.minor_radius > 1e-6 {
            (self.major_radius + self.minor_radius) * 0.5
        } else {
            self.facing_width
        };
        let explosion_r = avg * 0.90;
        self.delay_burst_x = self.building_x + explosion_r * self.dir_x;
        self.delay_burst_z = self.building_z + explosion_r * self.dir_y;
        self.delay_burst_y = self.building_y;
    }

    /// C++ `GameClientRandomValue(min, max)` on the receiving client stream.
    /// The draw is consumed even when min == max; wrapped C++ integer-range
    /// behavior is preserved by `RandomState::next_int`.
    fn burst_delay_frames(&self, client_random: &mut RandomState) -> u32 {
        client_random.next_int(self.min_burst_delay as i32, self.max_burst_delay as i32) as u32
    }

    fn queue_pos_fx(&mut self, name: &str, x: f32, y: f32, z: f32) {
        let name = name.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("none") {
            return;
        }
        self.pending_fx.push(StructureToppleFxEvent {
            name: name.to_string(),
            at_object: false,
            x,
            y,
            z,
        });
    }

    fn queue_obj_fx(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("none") {
            return;
        }
        self.pending_fx.push(StructureToppleFxEvent {
            name: name.to_string(),
            at_object: true,
            x: self.building_x,
            y: self.building_y,
            z: self.building_z,
        });
    }

    fn queue_angle_crossings(&mut self, cur_angle: f32, new_angle: f32) {
        for (angle, name) in &self.angle_fx.clone() {
            if *angle > cur_angle && *angle <= new_angle {
                self.queue_obj_fx(name);
            }
        }
    }

    /// Leftover `do_topple_start_fx` / delay burst / `do_angle_fx` / Done FX.
    pub fn poll_fx(&mut self, current_frame: u32, client_random: &mut RandomState) {
        if self.state == StructureToppleState::Standing {
            return;
        }
        let just_started = !self.start_fx_played;
        if just_started {
            self.queue_pos_fx(
                &self.topple_start_fx.clone(),
                self.building_x,
                self.building_y,
                self.building_z,
            );
            self.start_fx_played = true;
            self.initial_burst_scheduled = false;
            self.last_polled_angle = self.accumulated_angle;
        }
        if !just_started
            && matches!(
                self.state,
                StructureToppleState::WaitingForStart | StructureToppleState::Toppling
            )
            && current_frame >= self.next_burst_frame
        {
            self.queue_pos_fx(
                &self.topple_delay_fx.clone(),
                self.delay_burst_x,
                self.delay_burst_y,
                self.delay_burst_z,
            );
            self.next_burst_frame =
                // C++ StructureToppleUpdate.cpp:208/256: wrapping UnsignedInt add.
                current_frame.wrapping_add(self.burst_delay_frames(client_random));
        }
        if matches!(
            self.state,
            StructureToppleState::Toppling
                | StructureToppleState::WaitingForDone
                | StructureToppleState::Done
        ) {
            let new_angle = self.accumulated_angle;
            self.queue_angle_crossings(self.last_polled_angle, new_angle);
            self.last_polled_angle = new_angle;
        }
        if matches!(
            self.state,
            StructureToppleState::WaitingForDone | StructureToppleState::Done
        ) && !self.done_fx_played
        {
            self.queue_obj_fx(&self.topple_done_fx.clone());
            self.done_fx_played = true;
        }
    }

    /// Consume the initial GameClient burst-delay draw after the start FX has
    /// executed, matching the synchronous C++ ordering.
    pub fn finish_start_fx_dispatch(&mut self, current_frame: u32, client_random: &mut RandomState) {
        if self.state == StructureToppleState::Standing
            || !self.start_fx_played
            || self.initial_burst_scheduled
        {
            return;
        }
        self.initial_burst_scheduled = true;
        self.next_burst_frame = current_frame.wrapping_add(self.burst_delay_frames(client_random));
    }

    pub fn take_pending_fx(&mut self) -> Vec<StructureToppleFxEvent> {
        std::mem::take(&mut self.pending_fx)
    }

    /// C++ applyCrushingDamage / doDamageLine via leftover 25/25 sweep.
    /// Updates `last_crushed_location`. Empty if theta above ceiling or no weapon.
    pub fn take_crush_sweep_samples(
        &mut self,
        building_x: f32,
        building_z: f32,
    ) -> Vec<StructureToppleCrushSample> {
        if self.crushing_weapon_name.trim().is_empty() {
            return Vec::new();
        }
        let theta = self.remaining_theta();
        if theta > STRUCTURE_TOPPLE_THETA_CEILING && self.state == StructureToppleState::Toppling {
            return Vec::new();
        }
        let theta = if matches!(
            self.state,
            StructureToppleState::WaitingForDone | StructureToppleState::Done
        ) {
            0.0
        } else {
            theta
        };
        if self.state == StructureToppleState::Toppling && theta > STRUCTURE_TOPPLE_THETA_CEILING {
            return Vec::new();
        }

        let max_distance = max_crush_distance(self.building_height, theta);
        let topple_angle = self.dir_y.p_atan2(self.dir_x);
        let facing = self.crush_facing_width();
        let (pts, new_last) = crush_points(
            building_x,
            building_z,
            self.last_crushed_location,
            max_distance,
            facing,
            topple_angle,
        );
        self.last_crushed_location = new_last;
        pts.into_iter()
            .map(|(x, z)| StructureToppleCrushSample {
                x,
                z,
                damage: self.crush_damage,
                radius: self.crush_radius,
            })
            .collect()
    }
}

/// C++ StructureToppleUpdate.cpp:355-364 facingWidth from geometry projection.
pub fn facing_width(
    orientation_angle: f32,
    topple_angle: f32,
    major_radius: f32,
    minor_radius: f32,
) -> f32 {
    let angle = orientation_angle - topple_angle;
    let minor_component = minor_radius * angle.p_cos();
    let major_component = major_radius * angle.p_sin();
    (major_component * major_component + minor_component * minor_component).sqrt() * 0.5
}

/// C++ StructureToppleUpdate.cpp:373 `maxDistance = height * (1 - sin(theta))`.
pub fn max_crush_distance(building_height: f32, theta: f32) -> f32 {
    building_height * (1.0 - theta.p_sin())
}

/// C++ applyCrushingDamage j-loop (not including the final maxDistance line).
/// Returns `(j values to fire, m_lastCrushedLocation after the for-loop)`.
pub fn crushing_distances(last_crushed: f32, max_distance: f32) -> (Vec<f32>, f32) {
    let mut js = Vec::new();
    let mut j = last_crushed;
    while j < max_distance {
        js.push(j);
        j += STRUCTURE_TOPPLE_WEAPON_SPACING;
    }
    (js, j)
}

/// C++ doDamageLine i-loop + edge offsets (StructureToppleUpdate.cpp:409-427).
pub fn damage_line_offsets(facing_width: f32, topple_angle: f32) -> Vec<(f32, f32)> {
    let sin_t = topple_angle.p_sin();
    let cos_t = topple_angle.p_cos();
    let mut out = Vec::new();
    let mut i = -facing_width;
    while i < facing_width {
        out.push((i * sin_t, i * cos_t));
        i += STRUCTURE_TOPPLE_WEAPON_SPACING_PARALLEL;
    }
    out.push((facing_width * sin_t, facing_width * cos_t));
    out
}

/// World-space C++ applyCrushingDamage + doDamageLine fire points (ground x/y).
pub fn crush_points(
    building_x: f32,
    building_y: f32,
    last_crushed: f32,
    max_distance: f32,
    facing_width: f32,
    topple_angle: f32,
) -> (Vec<(f32, f32)>, f32) {
    let (js, new_last) = crushing_distances(last_crushed, max_distance);
    let offsets = damage_line_offsets(facing_width, topple_angle);
    let cos_t = topple_angle.p_cos();
    let sin_t = topple_angle.p_sin();
    let mut pts = Vec::with_capacity((js.len() + 1) * offsets.len());
    for j in js {
        let jcos = j * cos_t;
        let jsin = j * sin_t;
        for &(ox, oy) in &offsets {
            pts.push((building_x + jcos + ox, building_y + jsin + oy));
        }
    }
    let jcos = max_distance * cos_t;
    let jsin = max_distance * sin_t;
    for &(ox, oy) in &offsets {
        pts.push((building_x + jcos + ox, building_y + jsin + oy));
    }
    (pts, new_last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crush_sweep_emits_near_ground() {
        let mut t = StructureToppleRuntime::default();
        let mut client_random = RandomState::default();
        t.begin(0, 1.0, 0.0, 0, &mut client_random);
        t.state = StructureToppleState::Toppling;
        t.accumulated_angle = 0.1;
        assert!(t.take_crush_sweep_samples(0.0, 0.0).is_empty());
        t.accumulated_angle = std::f32::consts::FRAC_PI_2 - 0.1;
        t.last_crushed_location = 0.0;
        let s = t.take_crush_sweep_samples(0.0, 0.0);
        assert!(!s.is_empty(), "expected crush samples near ground");
        assert!(s.iter().all(|p| {
            (p.damage - TOPPLED_STRUCTURE_WEAPON_PRIMARY_DAMAGE).abs() < 1e-3
                && (p.radius - TOPPLED_STRUCTURE_WEAPON_PRIMARY_RADIUS).abs() < 1e-3
        }));
    }

    #[test]
    fn crush_sweep_uses_parallel_25_not_three_points() {
        let mut t = StructureToppleRuntime::default();
        let mut client_random = RandomState::default();
        t.begin(0, 1.0, 0.0, 0, &mut client_random);
        t.state = StructureToppleState::WaitingForDone;
        t.accumulated_angle = std::f32::consts::FRAC_PI_2;
        t.bind_geometry(50.0, 80.0, 10.0, 0.0);
        t.last_crushed_location = 0.0;
        let _ = t.take_crush_sweep_samples(0.0, 0.0);
        // facingWidth = length(80*sin(0-0), 10*cos) / 2 = 5, so 25-step still
        // two points per line. Widen via stored facing fallback:
        t.major_radius = 0.0;
        t.minor_radius = 0.0;
        t.facing_width = 60.0;
        t.last_crushed_location = 0.0;
        let s = t.take_crush_sweep_samples(0.0, 0.0);
        let first_line: Vec<_> = s.iter().filter(|p| p.x.abs() < 1e-2).map(|p| p.z).collect();
        assert!(
            first_line.len() >= 4,
            "25-parallel across facing=60 must exceed 3-point line, got {:?}",
            first_line
        );
        assert!(s.iter().all(|p| p.damage < 99999.0));
        assert_eq!(
            t.crushing_weapon_name,
            STRUCTURE_TOPPLE_CRUSHING_WEAPON_NAME
        );
    }

    #[test]
    fn empty_crushing_weapon_name_is_noop() {
        let mut t = StructureToppleRuntime::default();
        let mut client_random = RandomState::default();
        t.begin(0, 1.0, 0.0, 0, &mut client_random);
        t.state = StructureToppleState::WaitingForDone;
        t.bind_crushing_weapon("", 0.0, 0.0);
        assert!(t.take_crush_sweep_samples(0.0, 0.0).is_empty());
    }

    #[test]
    fn structure_topple_reaches_done() {
        let mut t = StructureToppleRuntime::default();
        let mut client_random = RandomState::default();
        t.begin(0, 1.0, 0.0, 0, &mut client_random);
        assert_eq!(t.state, StructureToppleState::WaitingForStart);
        let mut done = false;
        for f in 0..600 {
            if t.tick(f, &mut client_random) {
                done = true;
                break;
            }
        }
        assert!(done, "should complete topple");
        assert_eq!(t.state, StructureToppleState::Done);
        let expected_delta = std::f32::consts::FRAC_PI_2 - 0.001;
        assert!(
            (t.lean_radians - expected_delta).abs() < 1e-5,
            "the original constructor nudge is not a transform rotation"
        );
    }

    #[test]
    fn leftover_start_delay_done_angle_fx_queue() {
        let mut t = StructureToppleRuntime::default();
        t.topple_start_fx = "FX_ToppleStart".into();
        t.topple_delay_fx = "FX_ToppleDelay".into();
        t.topple_done_fx = "FX_ToppleDone".into();
        t.angle_fx = vec![(0.2, "FX_ToppleAngle".into())];
        t.min_burst_delay = 0;
        t.max_burst_delay = 0;
        t.bind_world_pos(10.0, 1.0, 20.0);
        let mut client_random = RandomState::default();
        t.begin(0, 1.0, 0.0, 0, &mut client_random);
        let start = t.take_pending_fx();
        assert!(
            start
                .iter()
                .any(|e| e.name == "FX_ToppleStart" && !e.at_object),
            "leftover do_topple_start_fx is doFXPos: {start:?}"
        );
        assert!(
            !start.iter().any(|e| e.name == "FX_ToppleDelay"),
            "delay burst waits for first update"
        );
        let _ = t.tick(0, &mut client_random);
        t.poll_fx(0, &mut client_random);
        let delay = t.take_pending_fx();
        assert!(
            delay
                .iter()
                .any(|e| e.name == "FX_ToppleDelay" && !e.at_object),
            "leftover do_topple_delay_burst_fx is doFXPos: {delay:?}"
        );
        t.state = StructureToppleState::Toppling;
        t.accumulated_angle = 0.25;
        t.poll_fx(1, &mut client_random);
        let angle = t.take_pending_fx();
        assert!(
            angle
                .iter()
                .any(|e| e.name == "FX_ToppleAngle" && e.at_object),
            "leftover do_angle_fx is doFXObj: {angle:?}"
        );
        t.state = StructureToppleState::WaitingForDone;
        t.accumulated_angle = std::f32::consts::FRAC_PI_2;
        t.poll_fx(2, &mut client_random);
        let done = t.take_pending_fx();
        assert!(
            done.iter()
                .any(|e| e.name == "FX_ToppleDone" && e.at_object),
            "leftover ToppleDoneFX is doFXObj: {done:?}"
        );
    }
}
