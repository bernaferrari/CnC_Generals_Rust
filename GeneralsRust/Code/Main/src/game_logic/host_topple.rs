//! Host ToppleUpdate (trees / crushable props).
//!
//! C++: `ToppleUpdate` + `Object::topple` + collide-driven topple when crusher_level > 1.
//! - Upright → Falling → Down state machine
//! - Angular accumulation to ~π/2 then optional bounce or stop
//! - On down + kill_when_toppled: death DEATH_TOPPLED via unresistable kill
//! - Collide residual: crusher_level > 1 applies topple force away from crusher
//!
//! - Script `adjustToppleDirection` is not applied

use serde::{Deserialize, Serialize};

/// C++ TOPPLE_OPTIONS_NONE
pub const TOPPLE_OPTIONS_NONE: u32 = 0;
/// C++ TOPPLE_OPTIONS_NO_BOUNCE
pub const TOPPLE_OPTIONS_NO_BOUNCE: u32 = 0x1;
/// C++ TOPPLE_OPTIONS_NO_FX
pub const TOPPLE_OPTIONS_NO_FX: u32 = 0x2;

/// C++ ANGULAR_LIMIT = PI/2 - PI/64
pub const TOPPLE_ANGULAR_LIMIT: f32 = std::f32::consts::FRAC_PI_2 - std::f32::consts::PI / 64.0;

/// C++ START_VELOCITY_PERCENT
pub const TOPPLE_INITIAL_VELOCITY_PERCENT: f32 = 0.2;
/// C++ START_ACCEL_PERCENT
pub const TOPPLE_INITIAL_ACCEL_PERCENT: f32 = 0.01;
/// C++ VELOCITY_BOUNCE_PERCENT
pub const TOPPLE_BOUNCE_VELOCITY_PERCENT: f32 = 0.3;
/// Rust-only floor on a crusher's per-frame speed (see `try_topple_from_crusher`).
pub const TOPPLE_MIN_CRUSH_SPEED: f32 = 0.05;
/// C++ VELOCITY_BOUNCE_LIMIT
pub const TOPPLE_VELOCITY_BOUNCE_LIMIT: f32 = 0.01;

fn default_topple_shadows_enabled() -> bool {
    true
}

/// C++ `VELOCITY_BOUNCE_SOUND_LIMIT` — skip BounceFX below this.
pub const TOPPLE_VELOCITY_BOUNCE_SOUND_LIMIT: f32 = 0.03;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HostToppleState {
    #[default]
    Upright = 0,
    Falling = 1,
    Down = 2,
}

/// Per-object ToppleUpdate residual runtime.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostToppleData {
    pub state: HostToppleState,
    pub dir_x: f32,
    pub dir_y: f32,
    pub angular_velocity: f32,
    pub angular_acceleration: f32,
    pub angular_accumulation: f32,
    pub options: u32,
    pub kill_when_toppled: bool,
    pub kill_when_start_toppled: bool,
    /// Share of a tree turned to ash that has blown away. Zero is wood.
    #[serde(default)]
    pub ash: f32,
    /// Column height when the shared body rules move this fall. Zero keeps
    /// the original constant acceleration.
    #[serde(default)]
    pub column_height: f32,
    /// Presentation residual: accumulated lean radians about fall axis.
    pub lean_radians: f32,
    /// C++ `ToppleUpdateModuleData::m_stumpName`.
    #[serde(default)]
    pub stump_name: String,
    /// C++ `ToppleUpdateModuleData::m_toppleFX`.
    #[serde(default)]
    pub topple_fx: String,
    /// C++ `ToppleUpdateModuleData::m_bounceFX`.
    #[serde(default)]
    pub bounce_fx: String,
    /// C++ `Drawable::setShadowsEnabled(false)` while falling / down.
    #[serde(default = "default_topple_shadows_enabled")]
    pub shadows_enabled: bool,
    /// Source had MODELCONDITION_BURNED when topple started (copied onto stump).
    #[serde(default)]
    pub burned_at_topple: bool,
    #[serde(default)]
    pub pending_stump_name: String,
    #[serde(default)]
    pub pending_topple_fx: String,
    #[serde(default)]
    pub pending_bounce_fx: String,
}

impl Default for HostToppleData {
    fn default() -> Self {
        Self {
            state: HostToppleState::Upright,
            dir_x: 0.0,
            dir_y: 0.0,
            angular_velocity: 0.0,
            angular_acceleration: 0.0,
            angular_accumulation: 0.0,
            options: TOPPLE_OPTIONS_NONE,
            kill_when_toppled: true,
            kill_when_start_toppled: false,
            ash: 0.0,
            lean_radians: 0.0,
            column_height: 0.0,
            stump_name: String::new(),
            topple_fx: String::new(),
            bounce_fx: String::new(),
            shadows_enabled: true,
            burned_at_topple: false,
            pending_stump_name: String::new(),
            pending_topple_fx: String::new(),
            pending_bounce_fx: String::new(),
        }
    }
}

impl HostToppleData {
    pub fn is_able_to_be_toppled(&self) -> bool {
        self.state == HostToppleState::Upright
    }

    /// C++ ToppleUpdate::applyTopplingForce.
    /// Returns true if object should be killed immediately (killWhenStartToppled).
    pub fn apply_toppling_force(
        &mut self,
        dir_x: f32,
        dir_y: f32,
        topple_speed: f32,
        options: u32,
    ) -> bool {
        if self.state != HostToppleState::Upright {
            return false;
        }
        if self.ash > 0. {
            // No trunk is left to fall. Whatever hit it carries the ash off.
            let stands = generals_sim::environment::landscape::ASH_STANDS;
            if self.ash < stands {
                self.ash = stands;
                let away = glam::Vec2::new(dir_x, dir_y).normalize_or(glam::Vec2::X);
                (self.dir_x, self.dir_y) = away.into();
            }
            return false;
        }
        if self.kill_when_start_toppled {
            self.state = HostToppleState::Down;
            self.shadows_enabled = false;
            return true;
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
        let speed = topple_speed.max(0.0);
        self.dir_x = dx;
        self.dir_y = dy;
        self.angular_velocity = speed * TOPPLE_INITIAL_VELOCITY_PERCENT;
        self.angular_acceleration = speed * TOPPLE_INITIAL_ACCEL_PERCENT;
        self.angular_accumulation = 0.0;
        self.lean_radians = 0.0;
        self.options = options;
        self.state = HostToppleState::Falling;
        self.shadows_enabled = false;
        let no_fx = (options & TOPPLE_OPTIONS_NO_FX) != 0;
        if !no_fx && !self.topple_fx.is_empty() {
            self.pending_topple_fx = self.topple_fx.clone();
        }
        if !self.stump_name.is_empty() {
            self.pending_stump_name = self.stump_name.clone();
        }
        false
    }

    /// Hand a fall that has just begun to the shared body rules.
    pub fn fall_as_column(&mut self, height: f32, force: f32) {
        if self.state == HostToppleState::Falling && self.angular_accumulation == 0. {
            self.column_height = height.max(1.);
            self.angular_velocity = generals_sim::body::column::sever(force);
        }
    }

    /// Bind NatureProp ToppleUpdate peel when the object first gains the module.
    pub fn bind_authored_for_template(&mut self, template_name: &str) {
        let authored = authored_topple_for_template(template_name);
        if self.stump_name.is_empty() {
            self.stump_name = authored.stump_name;
        }
        if self.topple_fx.is_empty() {
            self.topple_fx = authored.topple_fx;
        }
        if self.bounce_fx.is_empty() {
            self.bounce_fx = authored.bounce_fx;
        }
    }

    pub fn take_pending_topple_fx(&mut self) -> Option<String> {
        if self.pending_topple_fx.is_empty() {
            None
        } else {
            Some(std::mem::take(&mut self.pending_topple_fx))
        }
    }

    pub fn take_pending_bounce_fx(&mut self) -> Option<String> {
        if self.pending_bounce_fx.is_empty() {
            None
        } else {
            Some(std::mem::take(&mut self.pending_bounce_fx))
        }
    }

    pub fn take_pending_stump_name(&mut self) -> Option<String> {
        if self.pending_stump_name.is_empty() {
            None
        } else {
            Some(std::mem::take(&mut self.pending_stump_name))
        }
    }
    /// C++ ToppleUpdate::update one logic frame.
    /// Returns true when the object should die via DEATH_TOPPLED this frame.
    pub fn tick(&mut self) -> bool {
        self.tick_with_gravity(generals_sim::body::GRAVITY)
    }

    pub(in crate::game_logic) fn tick_with_gravity(&mut self, gravity: f32) -> bool {
        if self.state != HostToppleState::Falling {
            return false;
        }
        self.shadows_enabled = false;
        let mut cur_vel = self.angular_velocity;
        if self.angular_accumulation + cur_vel > TOPPLE_ANGULAR_LIMIT {
            cur_vel = TOPPLE_ANGULAR_LIMIT - self.angular_accumulation;
        }
        self.lean_radians += cur_vel;
        self.angular_accumulation += cur_vel;

        if self.angular_accumulation >= TOPPLE_ANGULAR_LIMIT - 1e-6 && self.angular_velocity > 0.0 {
            // Hit ground: bounce or stop.
            let landing = self.angular_velocity;
            self.angular_velocity *= -TOPPLE_BOUNCE_VELOCITY_PERCENT;
            let sound = self.angular_velocity.abs();
            let mut no_bounce = (self.options & TOPPLE_OPTIONS_NO_BOUNCE) != 0;
            if self.column_height > 0. {
                let rebound = generals_sim::body::column::land(landing);
                no_bounce |= rebound.is_none();
                self.angular_velocity = rebound.unwrap_or(0.);
            } else {
                no_bounce |= sound < TOPPLE_VELOCITY_BOUNCE_LIMIT;
            }
            if no_bounce {
                self.angular_velocity = 0.0;
                self.state = HostToppleState::Down;
                self.shadows_enabled = false;
                return self.kill_when_toppled;
            }
            let no_fx = (self.options & TOPPLE_OPTIONS_NO_FX) != 0;
            if !no_fx
                && sound >= TOPPLE_VELOCITY_BOUNCE_SOUND_LIMIT
                    * if self.column_height > 0. { 0.4 } else { 1. }
                && !self.bounce_fx.is_empty()
            {
                self.pending_bounce_fx = self.bounce_fx.clone();
            }
        } else if self.column_height > 0. {
            self.angular_velocity = generals_sim::body::column::fall_with_gravity(
                self.angular_accumulation, self.angular_velocity, self.column_height, gravity,
            );
        } else {
            self.angular_velocity += self.angular_acceleration;
        }
        false
    }
}

/// Name peel: trees / shrubs / light poles that accept ToppleUpdate residual.
pub fn is_topple_capable_template(name: &str) -> bool {
    // Cinematic props follow their scripted model animations. In particular
    // CINE_TreeBirds has no ToppleUpdate in the retail object definition.
    // An explicitly installed topple_data still takes precedence at collision.
    if name.as_bytes().get(..5).is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"CINE_")) {
        return false;
    }
    let bytes = name.as_bytes();
    const NEEDLES: &[&[u8]] = &[
        b"tree",
        b"shrub",
        b"bush",
        b"palm",
        b"pine",
        b"oak",
        b"birch",
        b"lightpole",
        b"streetlight",
        b"sign",
        b"fence",
    ];
    // A needle must be a whole word of the name: it begins at the start,
    // after a non-letter or at a CamelCase capital, and ends (allowing a
    // plural) before a lowercase letter. "Cloak", "Design", "Spine" and
    // "Signal" are not props.
    // Names without capitals carry no word boundaries; keep substring rules.
    let cased = bytes.iter().any(u8::is_ascii_uppercase);
    let lower = |i: usize| cased && bytes.get(i).is_some_and(u8::is_ascii_lowercase);
    let word_start = |i: usize| {
        !cased || i == 0 || bytes[i].is_ascii_uppercase() || !bytes[i - 1].is_ascii_alphabetic()
    };
    let word_end = |i: usize| {
        !lower(i)
            || (bytes[i] == b's' && !lower(i + 1))
            || (bytes[i] == b'e' && bytes.get(i + 1) == Some(&b's') && !lower(i + 2))
    };
    NEEDLES.iter().any(|needle| {
        bytes.len() >= needle.len()
            && bytes.windows(needle.len()).enumerate().any(|(i, w)| {
                word_start(i)
                    && word_end(i + needle.len())
                    && w.iter().zip(*needle).all(|(a, b)| a.to_ascii_lowercase() == *b)
            })
    })
}

/// Authored ToppleUpdate peel for a live-host template.
#[derive(Debug, Clone, Default)]
pub struct AuthoredTopplePeel {
    pub stump_name: String,
    pub topple_fx: String,
    pub bounce_fx: String,
}

/// NatureProp ToppleUpdate: trees leave a `{Name}Stump` and play tree FX.
pub fn authored_topple_for_template(name: &str) -> AuthoredTopplePeel {
    if !is_topple_capable_template(name) {
        return AuthoredTopplePeel::default();
    }
    let n = name.to_ascii_lowercase();
    let is_tree = n.contains("tree")
        || n.contains("oak")
        || n.contains("pine")
        || n.contains("palm")
        || n.contains("birch")
        || n.contains("shrub")
        || n.contains("bush");
    AuthoredTopplePeel {
        stump_name: if is_tree {
            format!("{name}Stump")
        } else {
            String::new()
        },
        topple_fx: "FX_ToppleTree".to_string(),
        bounce_fx: if is_tree {
            "FX_TreeBounce".to_string()
        } else {
            String::new()
        },
    }
}

/// C++ onCollide: crusher_level > 1 can topple.
pub fn crusher_can_topple(crusher_level: u8) -> bool {
    crusher_level > 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cinematic_tree_does_not_invent_a_stump_or_bounce() {
        assert!(!is_topple_capable_template("CINE_TreeBirds"));
        let inferred = authored_topple_for_template("cine_treebirds");
        assert!(inferred.stump_name.is_empty());
        assert!(inferred.bounce_fx.is_empty());
        assert!(is_topple_capable_template("OakTree"));
        for prop in ["TreePine02", "PalmTree", "SignPost", "Fence_Wood", "StreetLight01", "shrub3", "Bushes", "TreesBare", "oaktree"] {
            assert!(is_topple_capable_template(prop), "{prop}");
        }
        for not_prop in ["GLAInfantryCloak", "AmericaDesignCenter", "SpineRidge", "SignalTower"] {
            assert!(!is_topple_capable_template(not_prop), "{not_prop}");
        }
    }

    #[test]
    fn topple_falls_and_kills_without_bounce() {
        let mut t = HostToppleData::default();
        assert!(t.is_able_to_be_toppled());
        assert!(!t.apply_toppling_force(1.0, 0.0, 1.0, TOPPLE_OPTIONS_NO_BOUNCE));
        assert_eq!(t.state, HostToppleState::Falling);
        let mut killed = false;
        for _ in 0..600 {
            if t.tick() {
                killed = true;
                break;
            }
        }
        assert!(killed, "should reach down and request kill");
        assert_eq!(t.state, HostToppleState::Down);
        assert!(t.lean_radians > 1.0);
    }

    #[test]
    fn start_topple_kill_immediate() {
        let mut t = HostToppleData {
            kill_when_start_toppled: true,
            ..Default::default()
        };
        assert!(t.apply_toppling_force(0.0, 1.0, 2.0, TOPPLE_OPTIONS_NONE));
        assert_eq!(t.state, HostToppleState::Down);
    }

    #[test]
    fn apply_queues_stump_and_topple_fx() {
        let mut t = HostToppleData::default();
        t.bind_authored_for_template("TreeOak");
        assert_eq!(t.stump_name, "TreeOakStump");
        assert_eq!(t.topple_fx, "FX_ToppleTree");
        assert!(!t.apply_toppling_force(0.0, 1.0, 1.0, TOPPLE_OPTIONS_NONE));
        assert!(!t.shadows_enabled);
        assert_eq!(t.take_pending_stump_name().as_deref(), Some("TreeOakStump"));
        assert_eq!(t.take_pending_topple_fx().as_deref(), Some("FX_ToppleTree"));
        assert!(t.dir_x.abs() < 1e-5);
        assert!((t.dir_y - 1.0).abs() < 1e-5);
    }

    #[test]
    fn no_fx_option_skips_topple_fx() {
        let mut t = HostToppleData::default();
        t.bind_authored_for_template("TreeOak");
        t.apply_toppling_force(1.0, 0.0, 1.0, TOPPLE_OPTIONS_NO_FX);
        assert!(t.take_pending_topple_fx().is_none());
        assert_eq!(t.take_pending_stump_name().as_deref(), Some("TreeOakStump"));
    }
}
