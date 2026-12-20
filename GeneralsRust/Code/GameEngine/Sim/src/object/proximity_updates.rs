//! Checkpoint and EnemyNear state owned by the receiving Object roster.
//! Spatial queries and presentation belong to the world driving the updates.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use serde::{Deserialize, Serialize};

/// Authored module data for EnemyNearUpdate (`ScanDelayTime`).
#[derive(Clone, Debug)]
pub struct EnemyNearUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub enemy_scan_delay_time: u32,
}

impl Default for EnemyNearUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            enemy_scan_delay_time: ENEMY_NEAR_DEFAULT_SCAN_DELAY_FRAMES,
        }
    }
}

impl ModuleData for EnemyNearUpdateModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl EnemyNearUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, ENEMY_NEAR_UPDATE_FIELDS)
    }
}

const ENEMY_NEAR_UPDATE_FIELDS: &[FieldParse<EnemyNearUpdateModuleData>] = &[FieldParse {
    token: "ScanDelayTime",
    parse: |_ini, data, tokens| {
        let token = tokens.first().ok_or(INIError::InvalidData)?;
        data.enemy_scan_delay_time = INI::parse_duration_unsigned_int(token)?;
        Ok(())
    },
}];

/// Authored module data for CheckpointUpdate (`ScanDelayTime`).
#[derive(Clone, Debug)]
pub struct CheckpointUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Delay between enemy/ally scans in frames
    pub enemy_scan_delay_time: u32,
}

impl Default for CheckpointUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            enemy_scan_delay_time: CHECKPOINT_DEFAULT_SCAN_DELAY_FRAMES,
        }
    }
}

impl ModuleData for CheckpointUpdateModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl CheckpointUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, CHECKPOINT_UPDATE_FIELDS)
    }
}

const CHECKPOINT_UPDATE_FIELDS: &[FieldParse<CheckpointUpdateModuleData>] = &[FieldParse {
    token: "ScanDelayTime",
    parse: |_ini, data, tokens| {
        let token = tokens
            .iter()
            .copied()
            .find(|token| *token != "=")
            .ok_or(INIError::InvalidData)?;
        data.enemy_scan_delay_time = INI::parse_duration_unsigned_int(token)?;
        Ok(())
    },
}];

pub const fn checkpoint_open(ally_near: bool, enemy_near: bool) -> bool {
    ally_near && !enemy_near
}

pub const fn enemy_near_edges(was_near: bool, enemy_near: bool) -> (bool, bool) {
    (enemy_near && !was_near, !enemy_near && was_near)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ObjectProximityUpdates {
    pub checkpoint: Option<CheckpointUpdateState>,
    pub enemy_near: Option<EnemyNearUpdateState>,
}

impl ObjectProximityUpdates {
    pub fn is_empty(&self) -> bool {
        self.checkpoint.is_none() && self.enemy_near.is_none()
    }
}

/// C++ default ScanDelayTime = LOGICFRAMES_PER_SECOND.
pub const CHECKPOINT_DEFAULT_SCAN_DELAY_FRAMES: u32 = 30;
/// C++ minor radius step residual per frame.
pub const CHECKPOINT_RADIUS_STEP: f32 = 0.333;
/// Default max minor radius residual when geometry peel missing.
pub const CHECKPOINT_DEFAULT_MAX_MINOR_RADIUS: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CheckpointDoorAnim {
    #[default]
    None,
    Opening,
    Closing,
}

impl CheckpointDoorAnim {
    pub fn model_condition(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Opening => Some("DOOR_1_OPENING"),
            Self::Closing => Some("DOOR_1_CLOSING"),
        }
    }
}

/// Per-object CheckpointUpdate residual state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckpointUpdateState {
    pub enemy_near: bool,
    pub ally_near: bool,
    pub scan_delay: u32,
    pub scan_delay_time: u32,
    pub max_minor_radius: f32,
    /// Live path-blocking radius residual (geometry minor).
    pub path_radius: f32,
    pub door_anim: CheckpointDoorAnim,
    pub open: bool,
    pub vision_range: f32,
}

impl Default for CheckpointUpdateState {
    fn default() -> Self {
        Self {
            enemy_near: false,
            ally_near: false,
            scan_delay: 0,
            scan_delay_time: CHECKPOINT_DEFAULT_SCAN_DELAY_FRAMES,
            max_minor_radius: CHECKPOINT_DEFAULT_MAX_MINOR_RADIUS,
            path_radius: CHECKPOINT_DEFAULT_MAX_MINOR_RADIUS,
            door_anim: CheckpointDoorAnim::None,
            open: false,
            vision_range: 100.0, // retail AmericaCheckpoint VisionRange
        }
    }
}

impl CheckpointUpdateState {
    pub fn new(max_minor_radius: f32, vision_range: f32) -> Self {
        let r = max_minor_radius.max(0.1);
        Self {
            max_minor_radius: r,
            path_radius: r,
            vision_range: vision_range.max(0.0),
            ..Self::default()
        }
    }

    /// Desired open state: ally near and no enemy near.
    pub fn desired_open(ally_near: bool, enemy_near: bool) -> bool {
        checkpoint_open(ally_near, enemy_near)
    }

    /// Apply a scan result (when scan_delay hits 0).
    pub fn apply_scan(&mut self, enemy_near: bool, ally_near: bool) -> bool {
        let change = self.enemy_near != enemy_near || self.ally_near != ally_near;
        self.enemy_near = enemy_near;
        self.ally_near = ally_near;
        let open = Self::desired_open(ally_near, enemy_near);
        if change {
            self.open = open;
            self.door_anim = if open {
                CheckpointDoorAnim::Opening
            } else {
                CheckpointDoorAnim::Closing
            };
        }
        change
    }

    /// One frame residual.
    ///
    /// `scan_result`: Some((enemy, ally)) when a scan should run this frame.
    /// Returns true if door anim state changed this frame.
    pub fn tick(&mut self, scan_result: Option<(bool, bool)>) -> bool {
        let mut changed = false;
        if let Some((enemy, ally)) = scan_result {
            self.scan_delay = self.scan_delay_time.max(1);
            changed = self.apply_scan(enemy, ally);
        } else if self.scan_delay > 0 {
            self.scan_delay = self.scan_delay.saturating_sub(1);
        } else {
            // Due for scan but caller provided none — keep prior.
            self.scan_delay = self.scan_delay_time.max(1);
        }

        // Geometry radius crawl residual.
        if self.open {
            if self.path_radius > 0.0 {
                self.path_radius = (self.path_radius - CHECKPOINT_RADIUS_STEP).max(0.0);
            }
        } else if self.path_radius < self.max_minor_radius {
            self.path_radius =
                (self.path_radius + CHECKPOINT_RADIUS_STEP).min(self.max_minor_radius);
        }
        changed
    }

    pub fn needs_scan(&self) -> bool {
        self.scan_delay == 0
    }
}

/// C++ default `m_enemyScanDelayTime = LOGICFRAMES_PER_SECOND`.
pub const ENEMY_NEAR_DEFAULT_SCAN_DELAY_FRAMES: u32 = 30;
/// Model condition bit name residual.
pub const ENEMY_NEAR_MODEL_CONDITION: &str = "ENEMYNEAR";

/// Per-object EnemyNearUpdate residual state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnemyNearUpdateState {
    pub enemy_near: bool,
    pub scan_delay: u32,
    pub scan_delay_time: u32,
    pub model_enemy_near: bool,
    pub vision_range: f32,
}

impl Default for EnemyNearUpdateState {
    fn default() -> Self {
        Self {
            enemy_near: false,
            scan_delay: 0,
            scan_delay_time: ENEMY_NEAR_DEFAULT_SCAN_DELAY_FRAMES,
            model_enemy_near: false,
            vision_range: 150.0, // host default residual vision for walls
        }
    }
}

impl EnemyNearUpdateState {
    pub fn new(vision_range: f32) -> Self {
        Self {
            vision_range: vision_range.max(0.0),
            ..Self::default()
        }
    }

    /// One frame residual. `enemy_present` is the scan result when a scan runs.
    /// Returns `(became_near, became_clear)`.
    pub fn tick(&mut self, enemy_present_if_scanning: Option<bool>) -> (bool, bool) {
        let was = self.enemy_near;
        if self.scan_delay == 0 {
            self.scan_delay = self.scan_delay_time.max(1);
            if let Some(present) = enemy_present_if_scanning {
                self.enemy_near = present;
            }
        } else {
            self.scan_delay = self.scan_delay.saturating_sub(1);
        }
        let (became_near, became_clear) = enemy_near_edges(was, self.enemy_near);
        if became_near {
            self.model_enemy_near = true;
        } else if became_clear {
            self.model_enemy_near = false;
        }
        (became_near, became_clear)
    }

    /// Force an immediate scan result (tests / script).
    pub fn force_scan(&mut self, enemy_present: bool) -> (bool, bool) {
        self.scan_delay = 0;
        self.tick(Some(enemy_present))
    }
}

#[cfg(test)]
mod checkpoint_tests {
    use super::*;

    #[test]
    fn ally_opens_enemy_closes() {
        let mut d = CheckpointUpdateState::new(9.0, 100.0);
        d.scan_delay = 0;
        let ch = d.tick(Some((false, true)));
        assert!(ch && d.open);
        assert_eq!(d.door_anim, CheckpointDoorAnim::Opening);
        // Radius shrinks while open.
        let r0 = d.path_radius;
        let _ = d.tick(None);
        assert!(d.path_radius < r0);

        d.scan_delay = 0;
        let ch = d.tick(Some((true, true)));
        assert!(ch && !d.open);
        assert_eq!(d.door_anim, CheckpointDoorAnim::Closing);
    }
}

#[cfg(test)]
mod enemy_near_tests {
    use super::*;

    #[test]
    fn rising_and_falling_edges() {
        let mut d = EnemyNearUpdateState::new(100.0);
        d.scan_delay = 0;
        let (near, clear) = d.tick(Some(true));
        assert!(near && !clear);
        assert!(d.model_enemy_near);
        // Drain delay without changing until next scan.
        for _ in 0..d.scan_delay_time {
            let _ = d.tick(None);
        }
        d.scan_delay = 0;
        let (near, clear) = d.tick(Some(false));
        assert!(!near && clear);
        assert!(!d.model_enemy_near);
    }
}
