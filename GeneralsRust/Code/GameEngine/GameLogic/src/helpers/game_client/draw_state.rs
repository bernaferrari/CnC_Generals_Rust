// Drawable state, camera view bridge, and TheGameClient
//
// Split from `helpers.rs` for module-size parity.
// Observable behavior is unchanged.

// Frozen draw records moved to `generals_presentation::draw` under hq-z1ahpj.1;
// re-exported so `gamelogic::helpers::X` keeps resolving for logic-side users.
pub(crate) use generals_presentation::draw::BoneOverrideState;
pub(crate) use generals_presentation::draw::DrawWheelInfo;
pub(crate) use generals_presentation::draw::MeshUvOverrideState;
pub(crate) use generals_presentation::draw::SubObjectVisibilityState;
use generals_presentation::draw::{ModelDrawSourceIdentity, ModelDrawState};

/// Persistent point light (C++ `W3DDynamicLight` used by police cars).
#[derive(Clone, Debug)]
pub(crate) struct ScenePointLight {
    pub(crate) id: u64,
    pub(crate) pos: [f32; 3],
    pub(crate) ambient: [f32; 3],
    pub(crate) diffuse: [f32; 3],
    pub(crate) far_start: f32,
    pub(crate) far_end: f32,
    pub(crate) enabled: bool,
    pub(crate) fade_remaining: u32,
}

/// Light value and its transient fade state share the point-light map's lock.
#[derive(Clone, Debug)]
pub(crate) struct ScenePointLightState {
    light: ScenePointLight,
}

impl ScenePointLightState {
    fn begin_fade(&mut self, frames: u32) {
        // C++ W3DDynamicLight treats a zero decay-frame count as "never decays"
        // in On_Frame_Update. Do not turn that value into a one-frame removal.
        if frames == 0 {
            self.light.fade_remaining = 0;
            return;
        }
        self.light.fade_remaining = frames.max(1);
    }

    fn update(
        &mut self,
        pos: [f32; 3],
        ambient: [f32; 3],
        diffuse: [f32; 3],
        far_start: f32,
        far_end: f32,
    ) {
        self.light.pos = pos;
        self.light.ambient = ambient;
        self.light.diffuse = diffuse;
        self.light.far_start = far_start;
        self.light.far_end = far_end;
        self.light.enabled = true;
        self.light.fade_remaining = 0;
    }

}

use crate::{lock_or_recover, read_or_recover};

/// Function-pointer visual bridge hooks registered for one world.
/// Callers copy the desired `fn` pointer out and drop the guard before calling it.
#[derive(Default)]
pub(crate) struct DrawHooks {
    pub(crate) terrain_visual_raw_height: Option<fn(i32, i32, i32)>,
    pub(crate) terrain_visual_lighting_changed: Option<fn()>,
    pub(crate) terrain_visual_add_prop: Option<fn(u32, [f32; 3], f32, f32, &str)>,
    pub(crate) texture_aspect_hook: Option<fn(&str) -> Option<Real>>,
    pub(crate) preload_asset_hook: Option<fn(&str)>,
    pub(crate) receives_dynamic_lights_hook: Option<fn(ObjectID, bool)>,
}

/// Presentation data associated with one GameLogic world. C++ stores its
/// Drawable list on GameClient and W3D lights in draw modules. These bridge
/// maps belong to the world bundle so a staged restore cannot mutate the
/// still-playable world or leak records into the next match.
pub(crate) struct ClientVisualState {
    pub(crate) point_lights: parking_lot::Mutex<HashMap<u64, ScenePointLightState>>,
    pub(crate) next_point_light: std::sync::atomic::AtomicU64,
    pub(crate) hooks: parking_lot::Mutex<DrawHooks>,
    pub(crate) terrain_visual_pending_props:
        parking_lot::Mutex<Vec<(u32, [f32; 3], f32, f32, String)>>,
}

impl Default for ClientVisualState {
    fn default() -> Self {
        Self {
            point_lights: parking_lot::Mutex::new(HashMap::new()),
            next_point_light: std::sync::atomic::AtomicU64::new(1),
            hooks: parking_lot::Mutex::new(DrawHooks::default()),
            terrain_visual_pending_props: parking_lot::Mutex::new(Vec::new()),
        }
    }
}
