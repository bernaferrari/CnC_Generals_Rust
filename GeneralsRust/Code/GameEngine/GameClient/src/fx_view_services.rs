//! Camera effects at the existing FXList.cpp nugget observation point.
//! These are synchronous loans, never a published active-view selection.
use super::*;
use crate::message_stream::game_message::Coord3D as MessageCoord3D;

/// The driving client supplies camera, drawable and visibility observations.
/// Catalog lookups return owned definitions so no catalog guard survives a
/// nugget callback. BoneFX recursively uses these same receiving services.
pub struct FxViewServices<'a> {
    pub add_scorch: &'a mut dyn FnMut([f32; 3], f32, i32),
    pub shake: &'a mut dyn FnMut(&Coord3D, ViewShakeKind),
    pub find_list: &'a mut dyn FnMut(&str) -> Option<Arc<FXList>>,
    pub bone_transforms: &'a mut dyn FnMut(u32, &str, i32, usize) -> Vec<Matrix3D>,
    pub position_visible: &'a mut dyn FnMut(Option<&Coord3D>) -> bool,
    pub create_light_pulse: &'a mut dyn FnMut(DisplayLightPulse) -> bool,
    pub play_fx_audio: &'a mut dyn FnMut(&str, Option<MessageCoord3D>) -> bool,
    /// Receiving client's presentation random stream.
    /// Shared with the view's shake sink, which draws from the same stream.
    pub client_random: &'a std::cell::RefCell<game_engine::common::random_value::RandomState>,
}

/// Particle system spawn queued by `FXListManagerInterface` on a world so the
/// owning `GameClient` can execute it against its live `ParticleSystemManager`.
#[derive(Clone)]
pub(super) struct BridgeFxParticleSpawn {
    pub nugget: ParticleSystemFXNugget,
    pub primary: Vec3,
    pub matrix: Option<Mat3>,
    pub object_id: Option<u32>,
    pub override_radius: f32,
    pub inline_draws: Option<Vec<crate::effects::fxlist_integration::ParticleFxInlineDraw>>,
}

#[derive(Default)]
pub(super) struct BridgeFxPendingQueue {
    pub light_pulses: Vec<DisplayLightPulse>,
    pub particle_spawns: Vec<BridgeFxParticleSpawn>,
}

pub(super) fn bridge_fx_pending_queue(
    world: &Arc<WorldServices>,
) -> Arc<Mutex<BridgeFxPendingQueue>> {
    gamelogic::helpers::get_or_init_bridge_fx_pending_in::<Mutex<BridgeFxPendingQueue>>(world)
}

pub(super) fn enqueue_bridge_particle_spawn(
    world: Option<&Arc<WorldServices>>,
    spawn: BridgeFxParticleSpawn,
) -> bool {
    let target_world = world
        .cloned()
        .or_else(gamelogic::system::engine_stores::try_active_services);
    let Some(target_world) = target_world else {
        return false;
    };
    let queue = bridge_fx_pending_queue(&target_world);
    queue
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .particle_spawns
        .push(spawn);
    true
}

/// Flush pending light pulses and particle systems emitted via
/// `FXListManagerInterface` on `world` into the receiving client's live
/// `FxClientState` (`DisplayLightScene`) and `ParticleSystemManager`.
/// Returns `(flushed_light_pulses, flushed_particle_spawns)`.
pub fn flush_bridge_fx_effects_for_world(
    world: &Arc<WorldServices>,
    fx_state: &mut FxClientState,
    particles: Option<&mut crate::effects::particle_manager::ParticleSystemManager>,
) -> (usize, usize) {
    let Some(raw) = gamelogic::helpers::bridge_fx_pending_in(world) else {
        return (0, 0);
    };
    let Ok(queue) = raw.downcast::<Mutex<BridgeFxPendingQueue>>() else {
        return (0, 0);
    };
    let (light_pulses, particle_spawns) = {
        let mut guard = queue.lock().unwrap_or_else(|poison| poison.into_inner());
        (
            std::mem::take(&mut guard.light_pulses),
            std::mem::take(&mut guard.particle_spawns),
        )
    };

    let light_count = light_pulses.len();
    for pulse in light_pulses {
        let _ = fx_state.create_display_light_pulse(pulse);
    }

    let mut particle_count = 0usize;
    if !particle_spawns.is_empty() {
        if let Some(manager) = particles {
            let mut client_random = world.snapshot_client_random();
            let terrain = world.terrain();
            for spawn in particle_spawns {
                let created = spawn.nugget.do_fx_with_services_and_inline_draws(
                    spawn.primary,
                    spawn.matrix.as_ref(),
                    spawn.object_id,
                    spawn.override_radius,
                    manager,
                    &mut |low, high| client_random.next_real(low, high),
                    &mut |position| {
                        let terrain = terrain.read().unwrap_or_else(|error| error.into_inner());
                        let point = glam::Vec3::new(position.x, position.y, position.z);
                        let layer = terrain.get_layer_for_destination(&point);
                        Some(terrain.get_layer_height(point.x, point.y, layer, None, true))
                    },
                    spawn.inline_draws.as_deref(),
                );
                particle_count += created.len();
            }
            world.store_client_random(client_random);
        }
    }

    (light_count, particle_count)
}

/// Retained Core entrypoints still use their own tactical driver. The adapter
/// borrows no View across callbacks: another nugget can synchronously invoke
/// sound, particles or another FXList without a reentrant View borrow.
pub(super) fn with_tactical_fx_view_services<R>(
    run: impl FnOnce(&mut FxViewServices<'_>) -> R,
) -> R {
    with_world_tactical_fx_view_services(None, run)
}

/// Retained tactical effects borrow rules and the positional audio dispatcher
/// from the bound world without publishing Common for the list.
pub(super) fn with_world_tactical_fx_view_services<R>(
    world: Option<&Arc<WorldServices>>,
    run: impl FnOnce(&mut FxViewServices<'_>) -> R,
) -> R {
    // C++ FXList.cpp:150,430-435 draws from the ongoing client random stream
    // rather than resetting to INITIAL_SEED on every bridge FX call.
    let rng_world = world
        .cloned()
        .or_else(gamelogic::system::engine_stores::try_active_services);
    let client_random = std::cell::RefCell::new(
        rng_world
            .as_ref()
            .map(|w| w.snapshot_client_random())
            .unwrap_or_default(),
    );
    let result = {
        let mut shake = |position: &Coord3D, kind| {
            with_tactical_view(|view| {
                let point = ViewPoint3::new(position.x, position.y, position.z);
                let mut rng = client_random.borrow_mut();
                if let Some(world) = world {
                    let rules = world.common().system.runtime_global_data.read();
                    view.shake_with_services(&point, kind, &rules, &mut |lo, hi| {
                        rng.next_real(lo, hi)
                    });
                } else {
                    view.shake(&point, kind, &mut rng);
                }
            });
        };
        let mut find_list = |name: &str| {
            world.and_then(|world| find_world_fx_list(world, name))
        };
        // This retained Core entrypoint has no receiving GameClient borrow.
        // Leave bone lookup absent; FXListAtBonePos keeps its GameLogic Drawable fallback.
        let mut bones = |_, _: &str, _, _| Vec::new();
        let mut add_scorch = |position, radius, kind| {
            crate::terrain::scorch_mesh::add_terrain_scorch(position, radius, kind);
        };
        // Route bridge light pulses onto the bound world's per-instance pending
        // queue so the owning GameClient admits them into its real DisplayLightScene
        // instead of dropping them into a temporary local scene.
        let pending_queue = rng_world.as_ref().map(bridge_fx_pending_queue);
        let mut ephemeral = DisplayLightScene::default();
        let mut create_light_pulse = |pulse: DisplayLightPulse| {
            if let Some(queue) = pending_queue.as_ref() {
                queue
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner())
                    .light_pulses
                    .push(pulse);
                true
            } else {
                ephemeral.create_pulse(pulse)
            }
        };
        let mut play_fx_audio = |name: &str, position: Option<MessageCoord3D>| {
            let Some(world) = world else { return false };
            if !name.is_empty() {
                let dispatch = world
                    .common()
                    .system
                    .gameplay_audio_dispatch
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner())
                    .clone();
                if let Some(dispatch) = dispatch {
                    if let Some(p) = position {
                        dispatch.play_positional_sound(name, p.x, p.y, p.z);
                    } else {
                        dispatch.play_2d_sound(name);
                    }
                }
            }
            // The bound world's decision is final even without an audio backend.
            true
        };
        let mut position_visible = |position: Option<&Coord3D>| {
            let Some(world) = world else {
                return false;
            };
            fx_pos_cell_is_clear_with_visibility(
                position,
                fx_local_player_index_in_world(Some(world)),
                &world.shroud_visibility(),
            )
        };
        run(&mut FxViewServices {
            add_scorch: &mut add_scorch,
            shake: &mut shake,
            find_list: &mut find_list,
            bone_transforms: &mut bones,
            position_visible: &mut position_visible,
            create_light_pulse: &mut create_light_pulse,
            play_fx_audio: &mut play_fx_audio,
            client_random: &client_random,
        })
    };
    if let Some(rng_world) = rng_world {
        rng_world.store_client_random(client_random.into_inner());
    }
    result
}

impl FXList {
    /// Original positional visibility gate, then immediate authored order.
    /// No whole-list preflight, command extraction or deferred second pass.
    pub fn do_fx_pos_with_view(
        &self,
        primary: Option<&Coord3D>,
        matrix: Option<&Matrix3D>,
        speed: f32,
        secondary: Option<&Coord3D>,
        radius: f32,
        view: &mut FxViewServices<'_>,
    ) {
        if !(view.position_visible)(primary) {
            return;
        }
        self.do_fx_pos_visible_with_view(primary, matrix, speed, secondary, radius, view);
    }

    pub(super) fn do_fx_pos_visible_with_view(
        &self,
        primary: Option<&Coord3D>,
        matrix: Option<&Matrix3D>,
        speed: f32,
        secondary: Option<&Coord3D>,
        radius: f32,
        view: &mut FxViewServices<'_>,
    ) {
        for nugget in &self.nuggets {
            nugget.do_fx_pos_with_view(primary, matrix, speed, secondary, radius, view);
        }
    }

    /// Core-object form retains the existing object visibility policy.
    pub fn do_fx_obj_with_view(
        &self,
        primary: Option<&Object>,
        secondary: Option<&Object>,
        view: &mut FxViewServices<'_>,
    ) {
        if !fx_obj_is_visible(primary, fx_local_player_index()) {
            return;
        }
        self.do_fx_obj_visible_with_view(primary, secondary, view);
    }

    pub(super) fn do_fx_obj_visible_with_view(
        &self,
        primary: Option<&Object>,
        secondary: Option<&Object>,
        view: &mut FxViewServices<'_>,
    ) {
        for nugget in &self.nuggets {
            nugget.do_fx_obj_with_view(primary, secondary, view);
        }
    }

    /// Host form consumes the driving world's object observation, without
    /// resolving an ObjectId in a foreign object registry.
    pub fn do_fx_obj_host_with_view(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        view: &mut FxViewServices<'_>,
    ) {
        if primary.is_shrouded {
            return;
        }
        for nugget in &self.nuggets {
            nugget.do_fx_obj_host_with_view(primary, secondary, view);
        }
    }
}

#[cfg(test)]
#[path = "fx_view_services_tests.rs"]
mod tests;
