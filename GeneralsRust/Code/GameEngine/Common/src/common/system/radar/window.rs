//! C++ `Radar::newMap` LeftHUD bind + `screenPixelToWorld` / `localPixelToRadar`.

use super::{
    Coord3D, ICoord2D, RADAR_CELL_HEIGHT, RADAR_CELL_WIDTH, RadarSystem, radar_draw_positions,
};
use crate::common::name_key_generator::NameKeyGenerator;
use std::sync::{Arc, OnceLock};

/// Screen rectangle of `ControlBar.wnd:LeftHUD`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RadarWindowGeom {
    pub screen_x: i32,
    pub screen_y: i32,
    pub width: i32,
    pub height: i32,
}

/// Client window lookup used by `Radar::newMap`.
pub trait RadarWindowSource: Send + Sync {
    fn find_left_hud(&self) -> Option<RadarWindowGeom>;
}

fn window_source() -> Option<Arc<dyn RadarWindowSource>> {
    crate::common::common_services::common_services()
        .system
        .radar_hooks
        .lock()
        .window_source
        .clone()
}

pub fn left_hud_name_key() -> i32 {
    NameKeyGenerator::name_to_key("ControlBar.wnd:LeftHUD") as i32
}

impl RadarSystem {
    /// C++ `NAMEKEY("ControlBar.wnd:LeftHUD")` + `winGetWindowFromId`.
    pub fn bind_left_hud_window(&mut self) {
        let _ = left_hud_name_key();
        if let Some(source) = window_source() {
            self.radar_window = source.find_left_hud();
        }
    }

    #[must_use]
    pub fn radar_window(&self) -> Option<RadarWindowGeom> {
        self.radar_window
    }
}
