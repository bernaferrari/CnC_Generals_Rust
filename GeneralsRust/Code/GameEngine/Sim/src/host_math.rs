//! Pure timing (30 FPS frame conversion) and 2D XZ geometry helpers shared by
//! simulation rules and the host.

/// Converts milliseconds to logic frames at 30 FPS (`(ms * 30.0 / 1000.0).round()`).
pub fn host_ms_to_frames_round_mul(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) * 30.0 / 1000.0).round() as u32
}

/// Converts milliseconds to logic frames at 30 FPS (`(ms * 30.0 / 1000.0).ceil()`).
pub fn host_ms_to_frames_ceil_mul(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) * 30.0 / 1000.0).ceil() as u32
}

/// Converts milliseconds to logic frames at 30 FPS (`(ms * (30.0 / 1000.0)).ceil()`).
pub fn host_ms_to_frames_ceil_pre_mul(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) * (30.0 / 1000.0)).ceil() as u32
}

/// Converts milliseconds to logic frames at 30 FPS (`(ms / (1000.0 / 30.0)).round()`).
pub fn host_ms_to_frames_round_div(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) / (1000.0 / 30.0)).round() as u32
}

/// Inclusive 2D XZ radius test (`dx*dx + dz*dz <= r*r`).
pub fn host_in_radius_2d(center: (f32, f32), target: (f32, f32), radius: f32) -> bool {
    let dx = center.0 - target.0;
    let dz = center.1 - target.1;
    dx * dx + dz * dz <= radius * radius
}

/// Euclidean 2D XZ distance between `(ax, az)` and `(bx, bz)`.
pub fn host_distance_2d_xz(ax: f32, az: f32, bx: f32, bz: f32) -> f32 {
    let dx = ax - bx;
    let dz = az - bz;
    (dx * dx + dz * dz).sqrt()
}
