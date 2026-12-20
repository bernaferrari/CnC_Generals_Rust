use super::*;

/// C++ `TheDisplay->createLightPulse` request (W3DDisplay.cpp).
#[derive(Debug, Clone, PartialEq)]
pub struct DisplayLightPulse {
    pub pos: [f32; 3],
    pub color: [f32; 3],
    pub inner_radius: f32,
    pub outer_radius: f32,
    pub increase_frames: u32,
    pub decay_frames: u32,
}

/// Scene light created by `W3DDisplay::createLightPulse` (far atten + fade).
#[derive(Debug, Clone, PartialEq)]
pub struct DisplayDynamicLight {
    pub pos: [f32; 3],
    pub color: [f32; 3],
    pub far_atten_start: f32,
    pub far_atten_end: f32,
    pub increase_frames: u32,
    pub decay_frames: u32,
    pub cur_increase_frames: u32,
    pub cur_decay_frames: u32,
    pub target_color: [f32; 3],
    pub target_far_atten_end: f32,
    pub decay_range: bool,
    pub decay_color: bool,
    pub far_attenuation: bool,
    pub enabled: bool,
}

/// C++ `PATHFIND_CELL_SIZE_F` (pathfind cell = 10 world units).
const PATHFIND_CELL_SIZE_F: f32 = 10.0;

/// C++ `W3DDisplay::createLightPulse` size cull:
/// `innerRadius + attenuationWidth < 2 * PATHFIND_CELL_SIZE_F + 1`.
pub fn light_pulse_too_small(inner_radius: f32, outer_radius: f32) -> bool {
    inner_radius + outer_radius < 2.0 * PATHFIND_CELL_SIZE_F + 1.0
}

/// C++ `TheDisplay->createLightPulse(pos, color, innerRadius, outerRadius, increase, decay)`.
/// Prefer [`FxClientState::create_display_light_pulse`] on the receiving client.
pub fn create_display_light_pulse_on(fx: &mut FxClientState, pulse: DisplayLightPulse) -> bool {
    fx.create_display_light_pulse(pulse)
}

/// Scene-local light pulse admission (tests / owned DisplayLightScene).
pub fn create_display_light_pulse(scene: &mut DisplayLightScene, pulse: DisplayLightPulse) -> bool {
    scene.create_pulse(pulse)
}

pub fn scene_dynamic_lights(scene: &DisplayLightScene) -> Vec<DisplayDynamicLight> {
    scene.lights().to_vec()
}

/// C++ `Get_Far_Attenuation_Range(midRange, range)` then
/// `factor = 1 - (dist - midRange) / (range - midRange)` (`HeightMap.cpp`).
/// `None` means the light is skipped (`dist >= range` or `midRange < 0.1`).
pub fn far_atten_factor(dist: f32, mid_range: f32, range: f32) -> Option<f32> {
    if dist >= range {
        return None;
    }
    if mid_range < 0.1 {
        return None;
    }
    let denom = range - mid_range;
    if denom <= 0.0 {
        return Some(1.0);
    }
    Some((1.0 - (dist - mid_range) / denom).clamp(0.0, 1.0))
}

/// C++ `HeightMapRenderObjClass::doTheDynamicLight` for POINT/SPOT lights
/// sourced from `createLightPulse` scene lights. Packed diffuse is BGRA
/// (`B | G<<8 | R<<16 | A<<24`), `Float_To_Int_Chop` toward zero.
pub fn do_the_dynamic_light(
    vertex_xyz: [f32; 3],
    vertex_normal: [f32; 3],
    vertex_diffuse: u32,
    lights: &[DisplayDynamicLight],
) -> u32 {
    const OO255: f32 = 1.0 / 255.0;
    let mut shade_r = (((vertex_diffuse >> 16) & 0xFF) as f32) * OO255;
    let mut shade_g = (((vertex_diffuse >> 8) & 0xFF) as f32) * OO255;
    let mut shade_b = ((vertex_diffuse & 0xFF) as f32) * OO255;
    let alpha = ((vertex_diffuse >> 24) & 0xFF) as u32;

    for light in lights {
        if !light.enabled || !light.far_attenuation {
            continue;
        }
        let dx = vertex_xyz[0] - light.pos[0];
        let dy = vertex_xyz[1] - light.pos[1];
        let dz = vertex_xyz[2] - light.pos[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        let Some(factor) = far_atten_factor(dist, light.far_atten_start, light.far_atten_end)
        else {
            continue;
        };
        if dist <= 0.0 {
            continue;
        }
        let inv = 1.0 / dist;
        let light_ray = [-dx * inv, -dy * inv, -dz * inv];
        let mut shade = light_ray[0] * vertex_normal[0]
            + light_ray[1] * vertex_normal[1]
            + light_ray[2] * vertex_normal[2];
        shade *= factor;
        shade = shade.clamp(0.0, 1.0);
        shade_r += shade * light.color[0];
        shade_g += shade * light.color[1];
        shade_b += shade * light.color[2];
        shade_r += factor * light.color[0];
        shade_g += factor * light.color[1];
        shade_b += factor * light.color[2];
    }

    shade_r = shade_r.clamp(0.0, 1.0) * 255.0;
    shade_g = shade_g.clamp(0.0, 1.0) * 255.0;
    shade_b = shade_b.clamp(0.0, 1.0) * 255.0;
    (shade_b as u32) | ((shade_g as u32) << 8) | ((shade_r as u32) << 16) | (alpha << 24)
}

/// Light a vertex from the live `createLightPulse` scene list.
pub fn do_the_dynamic_light_from_scene(
    scene: &DisplayLightScene,
    vertex_xyz: [f32; 3],
    vertex_normal: [f32; 3],
    vertex_diffuse: u32,
) -> u32 {
    gamelogic::helpers::tick_scene_point_lights();
    let mut lights = scene_dynamic_lights(scene);
    for light in gamelogic::helpers::scene_point_lights() {
        lights.push(DisplayDynamicLight {
            pos: light.pos,
            color: [
                light.diffuse[0] + light.ambient[0],
                light.diffuse[1] + light.ambient[1],
                light.diffuse[2] + light.ambient[2],
            ],
            far_atten_start: light.far_start,
            far_atten_end: light.far_end,
            increase_frames: 0,
            decay_frames: 0,
            cur_increase_frames: 0,
            cur_decay_frames: 0,
            target_color: light.diffuse,
            target_far_atten_end: light.far_end,
            decay_range: false,
            decay_color: false,
            far_attenuation: true,
            enabled: light.enabled,
        });
    }
    do_the_dynamic_light(vertex_xyz, vertex_normal, vertex_diffuse, &lights)
}

/// C++ `W3DDynamicLight::On_Frame_Update` fade (increase then decay range/color).
pub fn tick_scene_dynamic_lights(scene: &mut DisplayLightScene) {
    scene.update();
}

pub fn clear_scene_dynamic_lights(scene: &mut DisplayLightScene) {
    scene.clear_lights();
}

pub fn drain_display_light_pulses(scene: &mut DisplayLightScene) -> Vec<DisplayLightPulse> {
    scene.drain_pulses()
}

pub fn register_light_pulse_hook(fx: &mut FxClientState, hook: LightPulseHook) {
    fx.register_light_pulse_hook(hook);
}

pub fn register_fx_audio(fx: &mut FxClientState, hook: AudioHook) {
    fx.register_audio(hook);
}

pub fn register_decal_manager(fx: &mut FxClientState, manager: Arc<Mutex<DecalManager>>) {
    fx.register_decal_manager(manager);
}

pub fn get_decal_manager(fx: &FxClientState) -> Option<Arc<Mutex<DecalManager>>> {
    fx.decal_manager()
}

pub fn register_camera_shake_system(
    fx: &mut FxClientState,
    system: Arc<Mutex<CameraShakeSystem>>,
) {
    fx.register_camera_shake_system(system);
}
