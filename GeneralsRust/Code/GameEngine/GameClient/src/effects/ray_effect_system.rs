//! C++ `RayEffectSystem` + `W3DGameClient::createRayEffectByTemplate`.
//!
//! Oracle:
//! - `GameClient/RayEffect.cpp` / `RayEffect.h` (`MAX_RAY_EFFECTS = 128`)
//! - `W3DGameClient::createRayEffectByTemplate` midpoint drawable + addRayEffect

use gamelogic::system::engine_stores::WorldServices;
use generals_presentation::draw::RayEffectTemplateVisuals;
use glam::Vec3;

/// C++ `RayEffectSystem::MAX_RAY_EFFECTS`.
pub const MAX_RAY_EFFECTS: usize = 128;

#[derive(Debug, Clone, PartialEq)]
pub struct LiveRayEffect {
    pub drawable_id: u32,
    pub template_name: String,
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub midpoint: [f32; 3],
    /// C++ LaserUpdate width scalar (1 at max intensity, 0 after FadeLifetime).
    pub width_scalar: f32,
    pub created_frame: u32,
    pub fade_start_frame: u32,
    /// 0 = no auto-expire (`addRayEffect` drawable-owned lifetime).
    pub expire_frame: u32,
    /// C++ W3DLaserDraw OuterBeamWidth (world units).
    pub outer_beam_width: f32,
    /// C++ W3DLaserDraw OuterColor (or InnerColor if outer is black).
    pub color: [f32; 4],
    /// C++ W3DLaserDraw Texture name.
    pub texture_name: String,
    /// True when TheThingFactory produced a real template drawable.
    pub from_template_drawable: bool,
}

/// C++ `LOGICFRAMES_PER_SECOND` (30). Leftover `RayEffectConfig` default
/// lifetime is 500ms → 15 frames; fade-out 100ms → 3 frames. Used when the
/// laser template omits MaxIntensityLifetime/FadeLifetime so FXList beams
/// cannot accumulate forever.
const DEFAULT_RAY_MAX_INTENSITY_FRAMES: u32 = 15;
const DEFAULT_RAY_FADE_FRAMES: u32 = 3;
const DEFAULT_RAY_COLOR: [f32; 4] = [0.85, 0.95, 1.0, 1.0];
const DEFAULT_RAY_WIDTH: f32 = 0.4;

fn fx_list_ray_lifetime_frames(visuals: Option<&RayEffectTemplateVisuals>) -> (u32, u32) {
    if let Some(visuals) = visuals {
        let max_i = if visuals.max_intensity_frames == 0 {
            DEFAULT_RAY_MAX_INTENSITY_FRAMES
        } else {
            visuals.max_intensity_frames
        };
        let fade = if visuals.fade_frames == 0 {
            DEFAULT_RAY_FADE_FRAMES
        } else {
            visuals.fade_frames
        };
        return (max_i, fade);
    }
    (DEFAULT_RAY_MAX_INTENSITY_FRAMES, DEFAULT_RAY_FADE_FRAMES)
}

/// C++ midpoint: `(end - start) * 0.5 + start`.
pub fn ray_effect_midpoint(start: [f32; 3], end: [f32; 3]) -> [f32; 3] {
    [
        (end[0] - start[0]) * 0.5 + start[0],
        (end[1] - start[1]) * 0.5 + start[1],
        (end[2] - start[2]) * 0.5 + start[2],
    ]
}

pub struct RayEffectStore {
    next_id: u32,
    frame: u32,
    slots: [Option<LiveRayEffect>; MAX_RAY_EFFECTS],
}

impl Default for RayEffectStore {
    fn default() -> Self {
        Self::new()
    }
}

impl RayEffectStore {
    fn new() -> Self {
        Self {
            next_id: 1,
            frame: 0,
            slots: std::array::from_fn(|_| None),
        }
    }

    pub(crate) fn init(&mut self) {
        self.slots = std::array::from_fn(|_| None);
        self.next_id = 1;
        self.frame = 0;
    }

    fn free_index(&self) -> Option<usize> {
        self.slots.iter().position(|slot| slot.is_none())
    }

    pub fn live_effects(&self) -> Vec<LiveRayEffect> {
        self.slots.iter().filter_map(|slot| slot.clone()).collect()
    }
}

pub type RayFxState = RayEffectStore;

pub(crate) fn tracer_ray_effect_stores_in(
    world: &std::sync::Arc<WorldServices>,
) -> Option<std::sync::Arc<crate::effects::TracerRayEffectStores>> {
    gamelogic::helpers::legacy_tracer_ray_owner_in(world)?
        .downcast::<crate::effects::TracerRayEffectStores>()
        .ok()
}

#[cfg(test)]
thread_local! {
    static TEST_RAYS: std::cell::RefCell<RayEffectStore> =
        std::cell::RefCell::new(RayEffectStore::new());
}

fn with_ray_store<R>(f: impl FnOnce(&mut RayEffectStore) -> R) -> R {
    let mut f = Some(f);
    #[cfg(test)]
    {
        return TEST_RAYS.with(|slot| f.take().expect("ray callback")(&mut slot.borrow_mut()));
    }
    #[cfg(not(test))]
    {
        f.take().expect("ray callback")(&mut RayEffectStore::new())
    }
}

/// C++ `W3DGameClient::createRayEffectByTemplate`.
/// Empty template name matches `findTemplate` miss (no drawable).
pub fn create_ray_effect_by_template_in_state(
    ray_state: &mut RayFxState,
    start: [f32; 3],
    end: [f32; 3],
    template_name: &str,
) -> Option<LiveRayEffect> {
    if template_name.is_empty() {
        return None;
    }
    let midpoint = ray_effect_midpoint(start, end);
    // Without a receiving world there is no legitimate template/drawable owner.
    // Keep the explicit-state compatibility entrypoint as pure bookkeeping with
    // default visuals instead of selecting an ambient active world.
    let visuals: Option<RayEffectTemplateVisuals> = None;
    let template_drawable_id: Option<u32> = None;
    {
    let store = &mut *ray_state;
    let Some(idx) = store.free_index() else {
        if let Some(id) = template_drawable_id {
            gamelogic::helpers::TheGameClient.destroy_drawable(id);
        }
        return None;
    };
    let drawable_id = template_drawable_id.unwrap_or_else(|| {
        let id = store.next_id;
        store.next_id = store.next_id.wrapping_add(1).max(1);
        id
    });
    if template_drawable_id.is_some() {
        store.next_id = store.next_id.max(drawable_id.saturating_add(1));
    }
    let now = store.frame;
    let (max_intensity, fade) = fx_list_ray_lifetime_frames(visuals.as_ref());
    let fade_start_frame = now.saturating_add(max_intensity);
    let expire_frame = fade_start_frame.saturating_add(fade.max(1));
    let (outer_beam_width, color, texture_name) = match &visuals {
        Some(v) => {
            let color = if v.color[0] + v.color[1] + v.color[2] <= 0.001 {
                DEFAULT_RAY_COLOR
            } else {
                v.color
            };
            (v.outer_beam_width, color, v.texture_name.clone())
        }
        None => (DEFAULT_RAY_WIDTH, DEFAULT_RAY_COLOR, String::new()),
    };
    let entry = LiveRayEffect {
        drawable_id,
        template_name: template_name.to_string(),
        start,
        end,
        midpoint,
        width_scalar: 1.0,
        created_frame: now,
        fade_start_frame,
        expire_frame,
        outer_beam_width,
        color,
        texture_name,
        from_template_drawable: template_drawable_id.is_some(),
    };
    store.slots[idx] = Some(entry.clone());
    Some(entry)
    }
}

/// Ownerless compatibility wrapper. Production callers must use the
/// receiving-world or explicit-state form; this wrapper has no persistent
/// production owner.
pub fn create_ray_effect_by_template(
    start: [f32; 3],
    end: [f32; 3],
    template_name: &str,
) -> Option<LiveRayEffect> {
    #[cfg(test)]
    {
        return TEST_RAYS.with(|slot| {
            create_ray_effect_by_template_in_state(
                &mut slot.borrow_mut(),
                start,
                end,
                template_name,
            )
        });
    }
    #[cfg(not(test))]
    {
        let mut state = RayEffectStore::new();
        create_ray_effect_by_template_in_state(&mut state, start, end, template_name)
    }
}

/// Receiving-world form of [`create_ray_effect_by_template`]. Template
/// visuals, midpoint drawable creation, and capacity rollback all use `stores`.
pub fn create_ray_effect_by_template_in_world(
    stores: &std::sync::Arc<WorldServices>,
    start: [f32; 3],
    end: [f32; 3],
    template_name: &str,
) -> Option<LiveRayEffect> {
    if template_name.is_empty() {
        return None;
    }
    let effect_stores = tracer_ray_effect_stores_in(stores)?;
    let mut ray_state = effect_stores.lock_rays();
    let midpoint = ray_effect_midpoint(start, end);
    let start_c = generals_game_domain::primitives::Coord3D::new(start[0], start[1], start[2]);
    let end_c = generals_game_domain::primitives::Coord3D::new(end[0], end[1], end[2]);
    let visuals = gamelogic::helpers::TheGameClient::ray_effect_template_visuals_in(
        stores,
        template_name,
    );
    let template_drawable_id = gamelogic::helpers::TheGameClient::create_ray_effect_drawable_in(
        stores,
        template_name,
        &start_c,
        &end_c,
    );
    {
        let store = &mut *ray_state;
        let Some(idx) = store.free_index() else {
            if let Some(id) = template_drawable_id {
                gamelogic::helpers::TheGameClient::destroy_drawable_in(stores, id);
            }
            return None;
        };
        let drawable_id = template_drawable_id.unwrap_or_else(|| {
            let id = store.next_id;
            store.next_id = store.next_id.wrapping_add(1).max(1);
            id
        });
        if template_drawable_id.is_some() {
            store.next_id = store.next_id.max(drawable_id.saturating_add(1));
        }
        let now = store.frame;
        let (max_intensity, fade) = fx_list_ray_lifetime_frames(visuals.as_ref());
        let fade_start_frame = now.saturating_add(max_intensity);
        let expire_frame = fade_start_frame.saturating_add(fade.max(1));
        let (outer_beam_width, color, texture_name) = match &visuals {
            Some(v) => {
                let color = if v.color[0] + v.color[1] + v.color[2] <= 0.001 {
                    DEFAULT_RAY_COLOR
                } else {
                    v.color
                };
                (v.outer_beam_width, color, v.texture_name.clone())
            }
            None => (DEFAULT_RAY_WIDTH, DEFAULT_RAY_COLOR, String::new()),
        };
        let entry = LiveRayEffect {
            drawable_id,
            template_name: template_name.to_string(),
            start,
            end,
            midpoint,
            width_scalar: 1.0,
            created_frame: now,
            fade_start_frame,
            expire_frame,
            outer_beam_width,
            color,
            texture_name,
            from_template_drawable: template_drawable_id.is_some(),
        };
        store.slots[idx] = Some(entry.clone());
        Some(entry)
    }
}

/// Explicit-state form of C++ `RayEffectSystem::addRayEffect`.
pub fn add_ray_effect_in_state(
    ray_state: &mut RayFxState,
    drawable_id: u32,
    start: [f32; 3],
    end: [f32; 3],
) -> bool {
    let Some(idx) = ray_state.free_index() else {
        // C++ RayEffectSystem::addRayEffect never replaces a live drawable.
        return false;
    };
    let now = ray_state.frame;
    ray_state.slots[idx] = Some(LiveRayEffect {
        drawable_id,
        template_name: String::new(),
        start,
        end,
        midpoint: ray_effect_midpoint(start, end),
        width_scalar: 1.0,
        created_frame: now,
        fade_start_frame: 0,
        expire_frame: 0,
        outer_beam_width: DEFAULT_RAY_WIDTH,
        color: DEFAULT_RAY_COLOR,
        texture_name: String::new(),
        from_template_drawable: false,
    });
    true
}

/// Explicit-state form of the legacy delete compatibility path.
pub fn delete_ray_effect_in_state(ray_state: &mut RayFxState, drawable_id: u32) -> bool {
    for slot in &mut ray_state.slots {
        if slot.as_ref().is_some_and(|e| e.drawable_id == drawable_id) {
            let from_template = slot.as_ref().is_some_and(|e| e.from_template_drawable);
            *slot = None;
            if from_template {
                gamelogic::helpers::TheGameClient.destroy_drawable(drawable_id);
            }
            return true;
        }
    }
    false
}

/// Explicit-state form of C++ `RayEffectSystem::getRayEffectData`.
pub fn get_ray_effect_data_in_state(
    ray_state: &RayFxState,
    drawable_id: u32,
) -> Option<LiveRayEffect> {
    ray_state.slots.iter().find_map(|slot| {
        slot.as_ref()
            .filter(|e| e.drawable_id == drawable_id)
            .cloned()
    })
}

/// C++ `RayEffectSystem::addRayEffect`.
pub fn add_ray_effect(drawable_id: u32, start: [f32; 3], end: [f32; 3]) -> bool {
    with_ray_store(|store| {
    let Some(idx) = store.free_index() else {
        // C++ RayEffectSystem::addRayEffect never replaces a live drawable.
        return false;
    };
    let now = store.frame;
    store.slots[idx] = Some(LiveRayEffect {
        drawable_id,
        template_name: String::new(),
        start,
        end,
        midpoint: ray_effect_midpoint(start, end),
        width_scalar: 1.0,
        created_frame: now,
        fade_start_frame: 0,
        expire_frame: 0,
        outer_beam_width: DEFAULT_RAY_WIDTH,
        color: DEFAULT_RAY_COLOR,
        texture_name: String::new(),
        from_template_drawable: false,
    });
    true
    })
}

/// C++ LaserUpdate width decay + drawable death → `removeFromRayEffects`.
/// `expire_frame == 0` is drawable-owned (no FXList auto-expire).
pub fn update_ray_effects(current_frame: u32) {
    with_ray_store(|store| {
    if store.frame == 0 && current_frame > 0 {
        for slot in &mut store.slots {
            if let Some(ray) = slot.as_mut() {
                if ray.created_frame == 0 && ray.expire_frame != 0 {
                    let life = ray.expire_frame;
                    let fade = ray.expire_frame.saturating_sub(ray.fade_start_frame);
                    let max_i = life.saturating_sub(fade);
                    ray.created_frame = current_frame;
                    ray.fade_start_frame = current_frame.saturating_add(max_i);
                    ray.expire_frame = ray.fade_start_frame.saturating_add(fade.max(1));
                }
            }
        }
    }
    store.frame = current_frame;
    for slot in &mut store.slots {
        let Some(ray) = slot.as_mut() else {
            continue;
        };
        if ray.expire_frame == 0 {
            ray.width_scalar = 1.0;
            continue;
        }
        if current_frame >= ray.expire_frame {
            let id = ray.drawable_id;
            let from_template = ray.from_template_drawable;
            *slot = None;
            if from_template {
                let _ = store;
                gamelogic::helpers::TheGameClient.destroy_drawable(id);
                return update_ray_effects(current_frame);
            }
            continue;
        }
        if current_frame < ray.fade_start_frame {
            ray.width_scalar = 1.0;
        } else {
            let fade_len = ray.expire_frame.saturating_sub(ray.fade_start_frame).max(1);
            let elapsed = current_frame.saturating_sub(ray.fade_start_frame);
            ray.width_scalar = (1.0 - elapsed as f32 / fade_len as f32).clamp(0.0, 1.0);
        }
    }
    })
}

/// C++ `RayEffectSystem::deleteRayEffect`.
pub fn delete_ray_effect(drawable_id: u32) -> bool {
    with_ray_store(|store| {
    for slot in &mut store.slots {
        if slot.as_ref().is_some_and(|e| e.drawable_id == drawable_id) {
            let from_template = slot.as_ref().is_some_and(|e| e.from_template_drawable);
            *slot = None;
            let _ = store;
            if from_template {
                gamelogic::helpers::TheGameClient.destroy_drawable(drawable_id);
            }
            return true;
        }
    }
    false
    })
}

/// C++ `RayEffectSystem::getRayEffectData`.
pub fn get_ray_effect_data(drawable_id: u32) -> Option<LiveRayEffect> {
    with_ray_store(|store| {
    store.slots.iter().find_map(|slot| {
        slot.as_ref()
            .filter(|e| e.drawable_id == drawable_id)
            .cloned()
    })
    })
}

pub fn live_ray_effects_in_state(ray_state: &RayFxState) -> Vec<LiveRayEffect> {
    ray_state.live_effects()
}

/// Explicit-state form of the legacy update loop. Template destruction still
/// uses the legacy ambient compatibility client here; production callers use
/// [`update_ray_effects_in_world`].
pub fn update_ray_effects_in_state(ray_state: &mut RayFxState, current_frame: u32) {
    if ray_state.frame == 0 && current_frame > 0 {
        for slot in &mut ray_state.slots {
            if let Some(ray) = slot.as_mut() {
                if ray.created_frame == 0 && ray.expire_frame != 0 {
                    let life = ray.expire_frame;
                    let fade = ray.expire_frame.saturating_sub(ray.fade_start_frame);
                    let max_i = life.saturating_sub(fade);
                    ray.created_frame = current_frame;
                    ray.fade_start_frame = current_frame.saturating_add(max_i);
                    ray.expire_frame = ray.fade_start_frame.saturating_add(fade.max(1));
                }
            }
        }
    }
    ray_state.frame = current_frame;
    for slot in &mut ray_state.slots {
        let Some(ray) = slot.as_mut() else {
            continue;
        };
        if ray.expire_frame == 0 {
            ray.width_scalar = 1.0;
            continue;
        }
        if current_frame >= ray.expire_frame {
            let id = ray.drawable_id;
            let from_template = ray.from_template_drawable;
            *slot = None;
            if from_template {
                gamelogic::helpers::TheGameClient.destroy_drawable(id);
                return update_ray_effects_in_state(ray_state, current_frame);
            }
            continue;
        }
        if current_frame < ray.fade_start_frame {
            ray.width_scalar = 1.0;
        } else {
            let fade_len = ray.expire_frame.saturating_sub(ray.fade_start_frame).max(1);
            let elapsed = current_frame.saturating_sub(ray.fade_start_frame);
            ray.width_scalar = (1.0 - elapsed as f32 / fade_len as f32).clamp(0.0, 1.0);
        }
    }
}

/// Explicit-state reset preserving the legacy order: collect template IDs,
/// clear bookkeeping, then destroy those drawables.
pub fn reset_ray_effects_in_state(ray_state: &mut RayFxState) {
    let ids: Vec<u32> = ray_state
        .slots
        .iter()
        .filter_map(|s| {
            s.as_ref()
                .filter(|e| e.from_template_drawable)
                .map(|e| e.drawable_id)
        })
        .collect();
    ray_state.init();
    for id in ids {
        gamelogic::helpers::TheGameClient.destroy_drawable(id);
    }
}

pub fn live_ray_effects() -> Vec<LiveRayEffect> {
    with_ray_store(|store| {
    store.slots.iter().filter_map(|s| s.clone()).collect()
    })
}

/// C++ `RayEffectSystem::reset` / `init`.
pub fn reset_ray_effects() {
    with_ray_store(|store| {
    let ids: Vec<u32> = store
        .slots
        .iter()
        .filter_map(|s| {
            s.as_ref()
                .filter(|e| e.from_template_drawable)
                .map(|e| e.drawable_id)
        })
        .collect();
    store.init();
    let _ = store;
    for id in ids {
        gamelogic::helpers::TheGameClient.destroy_drawable(id);
    }
    })
}

fn update_ray_store_in_world(
    store: &mut RayEffectStore,
    world: &std::sync::Arc<WorldServices>,
    current_frame: u32,
) {
    if store.frame == 0 && current_frame > 0 {
        for slot in &mut store.slots {
            if let Some(ray) = slot.as_mut() {
                if ray.created_frame == 0 && ray.expire_frame != 0 {
                    let life = ray.expire_frame;
                    let fade = ray.expire_frame.saturating_sub(ray.fade_start_frame);
                    let max_i = life.saturating_sub(fade);
                    ray.created_frame = current_frame;
                    ray.fade_start_frame = current_frame.saturating_add(max_i);
                    ray.expire_frame = ray.fade_start_frame.saturating_add(fade.max(1));
                }
            }
        }
    }
    store.frame = current_frame;
    for slot in &mut store.slots {
        let Some(ray) = slot.as_mut() else {
            continue;
        };
        if ray.expire_frame == 0 {
            ray.width_scalar = 1.0;
            continue;
        }
        if current_frame >= ray.expire_frame {
            let id = ray.drawable_id;
            let from_template = ray.from_template_drawable;
            *slot = None;
            if from_template {
                gamelogic::helpers::TheGameClient::destroy_drawable_in(world, id);
                return update_ray_store_in_world(store, world, current_frame);
            }
            continue;
        }
        if current_frame < ray.fade_start_frame {
            ray.width_scalar = 1.0;
        } else {
            let fade_len = ray.expire_frame.saturating_sub(ray.fade_start_frame).max(1);
            let elapsed = current_frame.saturating_sub(ray.fade_start_frame);
            ray.width_scalar = (1.0 - elapsed as f32 / fade_len as f32).clamp(0.0, 1.0);
        }
    }
}

/// Receiving-world form of [`update_ray_effects`]. Expiration destruction uses
/// the same world that created the template drawable.
pub fn update_ray_effects_in_world(
    world: &std::sync::Arc<WorldServices>,
    current_frame: u32,
) {
    let Some(effect_stores) = tracer_ray_effect_stores_in(world) else {
        return;
    };
    let mut ray_state = effect_stores.lock_rays();
    update_ray_store_in_world(&mut ray_state, world, current_frame);
}

/// Receiving-world form of [`delete_ray_effect`].
pub fn delete_ray_effect_in_world(
    world: &std::sync::Arc<WorldServices>,
    drawable_id: u32,
) -> bool {
    let Some(effect_stores) = tracer_ray_effect_stores_in(world) else {
        return false;
    };
    let mut store = effect_stores.lock_rays();
    for slot in &mut store.slots {
        if slot.as_ref().is_some_and(|e| e.drawable_id == drawable_id) {
            let from_template = slot.as_ref().is_some_and(|e| e.from_template_drawable);
            *slot = None;
            if from_template {
                gamelogic::helpers::TheGameClient::destroy_drawable_in(world, drawable_id);
            }
            return true;
        }
    }
    false
}

/// Receiving-world form of [`reset_ray_effects`]: bookkeeping clears before
/// template drawable destruction, preserving the legacy compatibility order.
pub fn reset_ray_effects_in_world(world: &std::sync::Arc<WorldServices>) {
    let Some(effect_stores) = tracer_ray_effect_stores_in(world) else {
        return;
    };
    let ids: Vec<u32> = {
        let mut store = effect_stores.lock_rays();
        let ids = store
            .slots
            .iter()
            .filter_map(|s| {
                s.as_ref()
                    .filter(|e| e.from_template_drawable)
                    .map(|e| e.drawable_id)
            })
            .collect();
        store.init();
        ids
    };
    for id in ids {
        gamelogic::helpers::TheGameClient::destroy_drawable_in(world, id);
    }
}

/// C++ `GameClient::reset` / destructor has already destroyed every Drawable
/// before `TheRayEffects->reset` / delete. Discard ray bookkeeping without
/// calling back into a cleared (or newer) client's drawable table.
pub(crate) fn clear_ray_effects_after_drawables() {
    with_ray_store(|store| store.init());
}

/// GPU line endpoints for the registered ray (start → end).
pub fn bake_ray_effect_gpu_endpoints(effect: &LiveRayEffect) -> ([f32; 3], [f32; 3], [f32; 3]) {
    (effect.start, effect.midpoint, effect.end)
}

/// wgpu line-list for `W3DGameClient::createRayEffectByTemplate`:
/// drawable at C++ midpoint, beam from registered start → end.
#[derive(Debug, Clone, PartialEq)]
pub struct RayEffectGpuMesh {
    pub vertices: Vec<[f32; 3]>,
    pub indices: Vec<u16>,
    pub midpoint: [f32; 3],
}

pub fn bake_ray_effect_gpu_mesh(effect: &LiveRayEffect) -> RayEffectGpuMesh {
    let (start, midpoint, end) = bake_ray_effect_gpu_endpoints(effect);
    RayEffectGpuMesh {
        vertices: vec![start, end],
        indices: vec![0, 1],
        midpoint,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::fxlist_integration::{FXContext, FXNugget, RayEffectFXNugget};
    use crate::effects::particle_manager::ParticleSystemManager;

    #[test]
    fn ray_lifetime_consumes_the_captured_template_visual_snapshot() {
        assert_eq!(
            fx_list_ray_lifetime_frames(None),
            (DEFAULT_RAY_MAX_INTENSITY_FRAMES, DEFAULT_RAY_FADE_FRAMES)
        );
        let authored = RayEffectTemplateVisuals {
            outer_beam_width: 2.0,
            color: [1.0, 1.0, 1.0, 1.0],
            texture_name: String::new(),
            max_intensity_frames: 9,
            fade_frames: 2,
        };
        assert_eq!(fx_list_ray_lifetime_frames(Some(&authored)), (9, 2));
        let zero_authored = RayEffectTemplateVisuals {
            max_intensity_frames: 0,
            fade_frames: 0,
            ..authored
        };
        assert_eq!(
            fx_list_ray_lifetime_frames(Some(&zero_authored)),
            (DEFAULT_RAY_MAX_INTENSITY_FRAMES, DEFAULT_RAY_FADE_FRAMES)
        );
    }

    #[test]
    fn cpp_ray_capacity_rejects_new_beam_without_evicting_existing_drawables() {
        crate::test_support::ensure_ambient_host();
        // RayEffect.cpp:93-130: first free slot, otherwise no state change.
        // Exercise the production insertion API, including delete/reuse.
        let mut rays = RayEffectStore::default();
        for id in 1..=MAX_RAY_EFFECTS as u32 {
            assert!(add_ray_effect_in_state(&mut rays, id, [id as f32, 0.0, 0.0], [0.0, 1.0, 0.0]));
        }
        let before = live_ray_effects_in_state(&rays);
        assert!(!add_ray_effect_in_state(&mut rays, 129, [129.0, 0.0, 0.0], [0.0, 2.0, 0.0]));
        assert_eq!(live_ray_effects_in_state(&rays), before);
        assert!(get_ray_effect_data_in_state(&rays, 1).is_some());
        assert!(get_ray_effect_data_in_state(&rays, 129).is_none());

        assert!(delete_ray_effect_in_state(&mut rays, 64));
        assert!(add_ray_effect_in_state(&mut rays, 129, [129.0, 0.0, 0.0], [0.0, 2.0, 0.0]));
        let reused = live_ray_effects_in_state(&rays);
        assert_eq!(reused.len(), MAX_RAY_EFFECTS);
        assert_eq!(reused[63].drawable_id, 129);
        assert!(get_ray_effect_data_in_state(&rays, 1).is_some());
        assert!(get_ray_effect_data_in_state(&rays, 64).is_none());
    }

    #[test]
    fn fxlist_ray_effect_nugget_gpu_mesh_matches_cpp_midpoint_and_offsets() {
        crate::test_support::ensure_ambient_host();
        let effect_stores = crate::effects::TracerRayEffectStores::default();

        let primary = [10.0_f32, 20.0, 30.0];
        let secondary = [50.0_f32, 60.0, 70.0];
        let primary_offset = [1.0_f32, 2.0, 3.0];
        let secondary_offset = [-1.0_f32, 0.0, 1.0];

        let mut nugget = RayEffectFXNugget::new("GenericLaser".to_string());
        nugget.primary_offset = Vec3::new(primary_offset[0], primary_offset[1], primary_offset[2]);
        nugget.secondary_offset = Vec3::new(
            secondary_offset[0],
            secondary_offset[1],
            secondary_offset[2],
        );

        let mut manager = ParticleSystemManager::new();
        let mut ctx = FXContext {
            particle_manager: &mut manager,
            ray_effect_manager: None,
            decal_manager: None,
            bone_query: None,
            current_frame: 0,
            local_player_index: 0,
            shroud_visibility: None,
            tracer_ray_stores: Some(&effect_stores),
            client_random: &mut Default::default(),
        };
        FXNugget::do_fx_pos(
            &nugget,
            Vec3::new(primary[0], primary[1], primary[2]),
            None,
            0.0,
            Some(Vec3::new(secondary[0], secondary[1], secondary[2])),
            0.0,
            &mut ctx,
        );

        let rays = effect_stores.lock_rays().live_effects();
        assert_eq!(
            rays.len(),
            1,
            "RayEffectFXNugget must call create_ray_effect_by_template"
        );

        let exp_start = [
            primary[0] + primary_offset[0],
            primary[1] + primary_offset[1],
            primary[2] + primary_offset[2],
        ];
        let exp_end = [
            secondary[0] + secondary_offset[0],
            secondary[1] + secondary_offset[1],
            secondary[2] + secondary_offset[2],
        ];
        let exp_mid = [
            (exp_end[0] - exp_start[0]) * 0.5 + exp_start[0],
            (exp_end[1] - exp_start[1]) * 0.5 + exp_start[1],
            (exp_end[2] - exp_start[2]) * 0.5 + exp_start[2],
        ];
        assert_eq!(rays[0].start, exp_start);
        assert_eq!(rays[0].end, exp_end);
        assert_eq!(rays[0].midpoint, exp_mid);
        assert_eq!(rays[0].midpoint, ray_effect_midpoint(exp_start, exp_end));

        let mesh = bake_ray_effect_gpu_mesh(&rays[0]);
        assert_eq!(mesh.vertices, vec![exp_start, exp_end]);
        assert_eq!(mesh.indices, vec![0, 1]);
        assert_eq!(mesh.midpoint, exp_mid);

        assert!(get_ray_effect_data_in_state(&effect_stores.lock_rays(), rays[0].drawable_id).is_some());
        assert!(delete_ray_effect_in_state(&mut effect_stores.lock_rays(), rays[0].drawable_id));
        assert!(get_ray_effect_data_in_state(&effect_stores.lock_rays(), rays[0].drawable_id).is_none());
    }

    #[test]
    fn fxlist_ray_effect_expires_after_max_intensity_plus_fade() {
        crate::test_support::ensure_ambient_host();
        let mut rays = RayEffectStore::default();
        update_ray_effects_in_state(&mut rays, 10);
        let ray = create_ray_effect_by_template_in_state(&mut rays, [0.0, 0.0, 0.0], [10.0, 0.0, 0.0], "GenericLaser")
            .expect("template present");
        assert_eq!(live_ray_effects_in_state(&rays).len(), 1);
        assert!((ray.width_scalar - 1.0).abs() < 1e-5);
        assert!(ray.expire_frame > ray.created_frame);

        update_ray_effects_in_state(&mut rays, ray.fade_start_frame);
        let mid = live_ray_effects_in_state(&rays);
        assert_eq!(mid.len(), 1);
        assert!(mid[0].width_scalar <= 1.0);

        update_ray_effects_in_state(&mut rays, ray.expire_frame);
        assert!(
            live_ray_effects_in_state(&rays).is_empty(),
            "FXList RayEffect must expire after MaxIntensityLifetime+FadeLifetime"
        );
        reset_ray_effects();
    }
}
