//! Map archive preloading, shell-residual resolution, map/GameData lighting,
//! terrain visual hydration, and minimap presentation bounds repair.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

use glam::Vec3;
use log::{error, info, warn};

use super::super::{CnCGameEngine, DEFAULT_SKIRMISH_MAP, GameMode, GraphicsSystem, RenderPipeline};
use crate::assets::archive::ArchiveReadSnapshot;
use crate::assets::manager::AssetManager;
use crate::game_logic::GameLogic;
use crate::game_logic::script_loader::{
    OwnedChunkyMapPreload, load_owned_chunky_map_from_snapshot,
};
use crate::graphics::render_pipeline::CachedLighting;
use crate::lock_or_recover;
use crate::presentation_frame::PresentationWorldEnv;

pub(super) type SpawnedChunkyMapPreload = (u64, Vec<PathBuf>, JoinHandle<OwnedChunkyMapPreload>);

fn archive_snapshot_reader(
    snapshot: ArchiveReadSnapshot,
) -> impl Fn(&str) -> Option<Vec<u8>> + Send + Sync {
    move |path| snapshot.read_file(path).ok().flatten()
}

pub(super) fn spawn_owned_chunky_map_preload(
    application_assets: &Arc<Mutex<AssetManager>>,
    map_name: &str,
) -> Option<SpawnedChunkyMapPreload> {
    let snapshot = {
        let mut assets = lock_or_recover(application_assets);
        assets.archive_file_system_mut().concurrent_read_snapshot()
    };
    let generation = snapshot.archive_generation();
    let local_roots = snapshot.local_search_roots().to_vec();
    let map_name = map_name.to_owned();
    std::thread::Builder::new()
        .name("match-map-chunky-preload".to_owned())
        .spawn(move || load_owned_chunky_map_from_snapshot(&snapshot, &map_name))
        .ok()
        .map(|handle| (generation, local_roots, handle))
}

fn archive_snapshot_selection_still_current(
    application_assets: &Arc<Mutex<AssetManager>>,
    generation: u64,
    local_roots: &[PathBuf],
) -> bool {
    let mut assets = lock_or_recover(application_assets);
    let files = assets.archive_file_system_mut();
    files.local_search_roots() == local_roots && files.archive_mount_generation() == generation
}

pub(super) fn join_map_preload(
    application_assets: &Arc<Mutex<AssetManager>>,
    map_preload: Option<SpawnedChunkyMapPreload>,
) -> Option<OwnedChunkyMapPreload> {
    let (generation, local_roots, preload) = map_preload?;
    match preload.join() {
        Ok(result)
            if archive_snapshot_selection_still_current(
                application_assets,
                generation,
                &local_roots,
            ) =>
        {
            Some(result)
        }
        Ok(_) => {
            info!("Discarding stale match map preload after archive mount mutation");
            None
        }
        Err(_) => {
            warn!("Match map preload worker panicked; falling back to serial map decode");
            None
        }
    }
}

/// Object-scene and terrain lighting resolved at the presentation/map
/// activation boundary. They are intentionally independent: C++ selects
/// `TerrainObjectsLighting[tod][0]` for W3D scene lights and
/// `TerrainLighting[tod][0]` for TerrainVisual.
#[derive(Debug, Clone, Default)]
pub(super) struct MapActivationLighting {
    pub(super) object: Option<CachedLighting>,
    pub(super) terrain: Option<CachedLighting>,
    pub(super) sky_color: Option<[f32; 3]>,
}

fn has_explicit_map_lighting(env: &PresentationWorldEnv) -> bool {
    env.sun_direction.is_some()
        || env.sun_color.is_some()
        || env.ambient_color.is_some()
        || env.fog_color.is_some()
        || env.fog_start.zip(env.fog_end).is_some()
}

/// Resolve the frozen map frame without deriving lighting from map names or a
/// guessed time of day. Explicit `MapMetadata` values override only their own
/// channels; absent channels fall through to the authored GameData primary
/// record. With neither source present we leave the existing renderer state
/// intact rather than introducing a synthetic light.
pub(super) fn resolve_map_activation_lighting(
    env: Option<&PresentationWorldEnv>,
) -> MapActivationLighting {
    let Some(env) = env else {
        return MapActivationLighting::default();
    };

    let map_has_lighting = has_explicit_map_lighting(env);
    let fog_color = env.fog_color;
    let fog_range = env.fog_start.zip(env.fog_end);

    // NumberGlobalLights controls the W3D object-scene light list. If it is
    // zero, retain Main's existing forward/Graphics lighting instead of
    // constructing an artificial zero-direction scene light.
    let object_primary = env
        .primary_object_lighting
        .filter(|lighting| lighting.object_light_active);
    let object = (map_has_lighting || object_primary.is_some()).then(|| CachedLighting {
        #[cfg(feature = "game_client")]
        dynamic_lights: Vec::new(),
        sun_direction: env
            .sun_direction
            .or_else(|| object_primary.map(|lighting| lighting.render_light_pos())),
        sun_color: env
            .sun_color
            .or_else(|| object_primary.map(|lighting| lighting.diffuse)),
        ambient_color: env
            .ambient_color
            .or_else(|| object_primary.map(|lighting| lighting.ambient)),
        fog_color,
        fog_range,
        fogged_light_fraction: Some(env.fogged_light_fraction()),
    });

    // TerrainVisual follows the authored terrain index-zero record directly,
    // independently of whether a W3D object directional light is enabled.
    let terrain_primary = env.primary_terrain_lighting;
    let terrain = (map_has_lighting || terrain_primary.is_some()).then(|| CachedLighting {
        #[cfg(feature = "game_client")]
        dynamic_lights: Vec::new(),
        sun_direction: env
            .sun_direction
            .or_else(|| terrain_primary.map(|lighting| lighting.render_light_pos())),
        sun_color: env
            .sun_color
            .or_else(|| terrain_primary.map(|lighting| lighting.diffuse)),
        ambient_color: env
            .ambient_color
            .or_else(|| terrain_primary.map(|lighting| lighting.ambient)),
        fog_color,
        fog_range,
        fogged_light_fraction: Some(env.fogged_light_fraction()),
    });

    MapActivationLighting {
        object,
        terrain,
        // Retain the existing GraphicsSystem sky residual only when supplied
        // explicitly by map metadata; GameData lighting has no sky fallback.
        sky_color: env.fog_color,
    }
}

impl CnCGameEngine {
    #[inline]
    pub(in crate::cnc_game_engine) fn map_name_is_shell_residual(map: &str) -> bool {
        let trimmed = map.trim();
        if trimmed.is_empty() {
            return true;
        }
        let lower = trimmed.to_ascii_lowercase();
        lower.contains("shellmap")
            || lower == "default map"
            || lower.ends_with("shellmapmd.map")
            || lower.contains("\\shellmapmd\\")
            || lower.contains("/shellmapmd/")
    }

    /// Wave 840: skirmish start must not keep boot ShellMapMD when a real control/
    /// setup map is available (or when empty -> DEFAULT_SKIRMISH_MAP).
    pub(super) fn resolve_skirmish_start_map_name(&self, mode: GameMode, map: String) -> String {
        let map_name = if map.trim().is_empty() {
            DEFAULT_SKIRMISH_MAP.to_string()
        } else {
            map
        };
        if mode != GameMode::Skirmish || !Self::map_name_is_shell_residual(&map_name) {
            return map_name;
        }
        #[cfg(feature = "game_client")]
        {
            let setup_handle = self.game_client.skirmish_setup();
            let setup = lock_or_recover(&setup_handle);
            let selected = setup.selected_map().trim().to_string();
            if !Self::map_name_is_shell_residual(&selected) {
                return selected;
            }
            let info_map = setup.lobby().get_map().trim().to_string();
            if !Self::map_name_is_shell_residual(&info_map) {
                return info_map;
            }
        }
        // Last resort: still refuse shell residual for skirmish authority start.
        warn!(
            "Wave 840: rejecting shell residual map '{}' for skirmish start; using {}",
            map_name, DEFAULT_SKIRMISH_MAP
        );
        DEFAULT_SKIRMISH_MAP.to_string()
    }

    /// Post-InGame presentation sync for a freshly loaded map: heightmap and
    /// skybox hints, shadow tint, terrain visual hydration, minimap bounds, and
    /// map lighting. Returns `(terrain_sync_elapsed, minimap_elapsed)`, or
    /// `None` if the presentation environment could not be seeded.
    pub(super) fn sync_loaded_map_presentation(
        &mut self,
        loaded_map_name: &str,
    ) -> Option<(Duration, Duration)> {
        // Wave 455: seed presentation env then apply presentation-only heightmap/skybox hints.
        if let Err(error) = self.ensure_presentation_env_seeded() {
            error!("Match start presentation environment unavailable: {error}");
            return None;
        }
        Self::apply_heightmap_hint(&mut self.render_pipeline);
        Self::apply_skybox_hint(&mut self.render_pipeline);
        // C++ WorldHeightMap.cpp:822-827: apply map-authored shadow tint to the
        // stencil shadow renderer when present in the GlobalLighting chunk.
        if let Some(shadow_color) = self
            .game_logic
            .last_parsed_map_settings_ref()
            .and_then(|meta| meta.shadow_color)
        {
            self.render_pipeline.set_shadow_color_argb(shadow_color);
        }
        if let Err(error) = self.ensure_presentation_env_seeded() {
            error!("Match start presentation environment unavailable: {error}");
            return None;
        }
        let terrain_sync_started = Instant::now();
        Self::sync_render_terrain_visual(
            &mut self.game_logic,
            &mut self.render_pipeline,
            &self.graphics_system,
            &self.application_assets,
            loaded_map_name,
        );
        let terrain_sync_elapsed = terrain_sync_started.elapsed();
        let minimap_started = Instant::now();
        if let Err(err) = self.reinitialize_minimap_renderer() {
            warn!("Failed to reinitialize minimap renderer: {}", err);
        }
        let minimap_elapsed = minimap_started.elapsed();

        // Apply map lighting if provided by map settings.
        if let Err(error) = self.ensure_presentation_env_seeded() {
            error!("Match start presentation environment unavailable: {error}");
            return None;
        }
        Self::apply_map_lighting(&mut self.graphics_system, &mut self.render_pipeline);
        Some((terrain_sync_elapsed, minimap_elapsed))
    }

    pub(in crate::cnc_game_engine) fn apply_map_lighting(
        graphics_system: &mut GraphicsSystem,
        render_pipeline: &mut RenderPipeline,
    ) {
        // Wave 456 / hq-0za: presentation-only map lighting (no live
        // GameLogic dual-read). GameData index-zero object and terrain values
        // were frozen into this frame at map activation.
        let env = render_pipeline.presentation_frame().map(|p| &p.world_env);
        let resolved = resolve_map_activation_lighting(env);

        if let Some(env) = env {
            info!(
                "Applying frozen map/GameData lighting: map_metadata={} object_primary={} terrain_primary={} object={:?} terrain={:?}",
                env.has_map_metadata,
                env.primary_object_lighting.is_some(),
                env.primary_terrain_lighting.is_some(),
                resolved.object,
                resolved.terrain,
            );
        }

        if resolved.object.is_none() && resolved.terrain.is_none() {
            warn!(
                "Presentation env has no authored GameData or map lighting; preserving existing renderer lighting"
            );
            return;
        }

        render_pipeline
            .set_environment_lighting_with_terrain(resolved.object.clone(), resolved.terrain);
        if let Some(object) = resolved.object {
            graphics_system.set_lighting(
                object.ambient_color,
                object.sun_color,
                object.sun_direction,
                resolved.sky_color,
            );
        }
    }

    /// Wave 467: seed pipeline presentation (host+GW) and mirror into `last_presentation_frame`.
    pub(in crate::cnc_game_engine) fn ensure_presentation_env_seeded(
        &mut self,
    ) -> Result<(), String> {
        self.host_ensure_presentation_env_for_hints()?;
        if self.last_presentation_frame.is_none() {
            self.last_presentation_frame = self.render_pipeline.presentation_frame_handle();
        }
        Ok(())
    }

    pub(in crate::cnc_game_engine) fn apply_heightmap_hint(render_pipeline: &mut RenderPipeline) {
        // Wave 455: presentation-only env boundary — no live GameLogic dual-read.
        let Some(pres) = render_pipeline.presentation_frame() else {
            return;
        };
        let Some(path) = pres.world_env.heightmap_hint.clone() else {
            render_pipeline.set_heightmap_hint(None);
            return;
        };
        // Keep renderer parity-safe: map-adjacent TGA companions are frequently preview art.
        // Feeding those into terrain elevation creates severe startup terrain corruption.
        if path.to_ascii_lowercase().ends_with(".tga") {
            render_pipeline.set_heightmap_hint(None);
            return;
        }
        render_pipeline.set_heightmap_hint(Some(path));
    }

    pub(in crate::cnc_game_engine) fn sync_render_terrain_visual(
        game_logic: &mut GameLogic,
        render_pipeline: &mut RenderPipeline,
        graphics_system: &GraphicsSystem,
        application_assets: &Arc<Mutex<AssetManager>>,
        map_name: &str,
    ) {
        // Wave 459: presentation-only terrain visual sync (no live GameLogic dual-read).
        // Call sites must seed presentation via ensure_presentation_env_for_hints first.
        let Some(bounds) = render_pipeline
            .presentation_frame()
            .map(|p| p.world_env.world_bounds_vec3())
        else {
            warn!(
                "No presentation frame for terrain visual sync on '{}'; skipping",
                map_name
            );
            return;
        };

        // Capture one owner-scoped read view after the map archive mounts so
        // terrain tile lanes can read independent class chains in parallel
        // without serializing extraction behind the asset manager mutex.
        let archive_snapshot = {
            let mut assets = lock_or_recover(application_assets);
            assets.archive_file_system_mut().concurrent_read_snapshot()
        };

        let hint_loaded = if render_pipeline.heightmap_hint().is_some() {
            match render_pipeline.load_heightmap_from_hint(
                &graphics_system.device_arc(),
                &graphics_system.queue_arc(),
                Some(bounds),
            ) {
                Ok(()) => true,
                Err(err) => {
                    warn!(
                        "Failed to load terrain visual from heightmap hint for '{}': {}",
                        map_name, err
                    );
                    false
                }
            }
        } else {
            false
        };

        if !hint_loaded {
            let read_virtual_file = archive_snapshot_reader(archive_snapshot.clone());
            match render_pipeline.load_heightmap_from_runtime_terrain_with_source_reader(
                &graphics_system.device_arc(),
                &graphics_system.queue_arc(),
                &read_virtual_file,
            ) {
                Ok(true) => {}
                Ok(false) => {
                    warn!(
                        "No runtime terrain heightmap available for '{}'; terrain visual may remain empty",
                        map_name
                    );
                }
                Err(err) => {
                    warn!(
                        "Failed to load terrain visual from runtime terrain for '{}': {}",
                        map_name, err
                    );
                }
            }
        }

        // Always hydrate source tiles through the mounted archive after either
        // heightmap route, matching C++ WorldHeightMap tile load.
        #[cfg(feature = "game_client")]
        {
            let read_virtual_file = archive_snapshot_reader(archive_snapshot);
            match render_pipeline.hydrate_native_terrain_gpu_with_source_reader(
                &graphics_system.device_arc(),
                &graphics_system.queue_arc(),
                &read_virtual_file,
            ) {
                Ok(true) => info!(
                    "Hydrated terrain source tiles from archive for '{}'",
                    map_name
                ),
                Ok(false) => {}
                Err(err) => warn!(
                    "Archive terrain source tile hydrate failed for '{}': {}",
                    map_name, err
                ),
            }
        }

        #[cfg(feature = "game_client")]
        if let Some(visual) = render_pipeline.native_terrain_mut() {
            visual.hydrate_mounted_water_track_textures(|filename| {
                lock_or_recover(application_assets).read_terrain_wake_texture(filename)
            });
        }

        // C++ WaterRenderObjClass::renderWater traverses the map's authored
        // PolygonTrigger water areas. This runs after both hint and frozen
        // runtime-heightmap hydration, including rematch and save restore.
        if let Some((areas, gpu_meshes)) = render_pipeline.sync_map_water_areas_from_presentation()
        {
            info!(
                "Installed authored map water: areas={} gpu_meshes={}",
                areas, gpu_meshes
            );
        }

        // C++ W3DRadar::refreshTerrain (W3DRadar.cpp:1421-1432): re-run
        // buildTerrainTexture once WorldHeightMap tiles are resident.
        game_logic.admit_radar_terrain_colors(
            render_pipeline.frozen_radar_terrain_colors(game_logic.radar()),
            game_logic.radar_water_color(),
        );

        // Presentation already seeded by caller; road bake cannot dual-read live GameLogic.
        if let Err(err) = render_pipeline.sync_runtime_map_roads() {
            warn!(
                "Failed to sync runtime map roads for '{}': {}",
                map_name, err
            );
        }
    }

    pub(in crate::cnc_game_engine) fn apply_skybox_hint(render_pipeline: &mut RenderPipeline) {
        // Wave 455: presentation-only env boundary — no live GameLogic dual-read.
        let Some(pres) = render_pipeline.presentation_frame() else {
            return;
        };
        let enabled = pres.world_env.skybox_enabled;
        let textures = pres.world_env.skybox_textures.clone();
        render_pipeline.set_skybox_enabled(enabled);
        if let Some(textures) = textures {
            render_pipeline.set_skybox_hint(textures);
        }
    }

    pub(in crate::cnc_game_engine) fn reinitialize_minimap_renderer(
        &mut self,
    ) -> anyhow::Result<()> {
        // Wave 468/594: presentation-first bounds; heightmap repair stamps
        // freeze then mirrors host world size for pathfinding.
        self.ensure_presentation_env_seeded()
            .map_err(anyhow::Error::msg)?;
        let mut world_bounds = self.presentation_world_bounds();
        self.render_pipeline.initialize_minimap_renderer(
            self.graphics_system.device_arc(),
            self.graphics_system.queue_arc(),
            world_bounds,
        )?;

        world_bounds = self.repair_minimap_presentation_bounds(world_bounds);

        self.render_pipeline
            .sync_heightmap_world_bounds(world_bounds);
        self.render_pipeline
            .update_minimap_world_bounds(world_bounds);
        Ok(())
    }

    /// Wave 594: when presentation world bounds are degenerate, stamp
    /// heightmap-derived extents into the pipeline freeze, mirror host world
    /// size for pathfinding, and keep `last_presentation_frame` aligned.
    fn repair_minimap_presentation_bounds(&mut self, world_bounds: (Vec3, Vec3)) -> (Vec3, Vec3) {
        let world_width = (world_bounds.1.x - world_bounds.0.x).abs();
        let world_height = (world_bounds.1.z - world_bounds.0.z).abs();
        if world_width > 1.0 && world_height > 1.0 {
            return world_bounds;
        }
        let Some((w, h)) = self.render_pipeline.heightmap_world_size() else {
            return world_bounds;
        };
        let half_w = w * 0.5;
        let half_h = h * 0.5;
        let repaired = (
            Vec3::new(-half_w, 0.0, -half_h),
            Vec3::new(half_w, 0.0, half_h),
        );
        if let Some(pres) = self.render_pipeline.presentation_frame_mut() {
            pres.world_env.world_min = repaired.0.to_array();
            pres.world_env.world_max = repaired.1.to_array();
        }
        self.host_override_world_size(w, h);
        // Never replace a newer logic freeze with the match-start seed (frame 0).
        if let Some(pres) = self.render_pipeline.presentation_frame() {
            let pipeline_frame = pres.frame.0;
            let last_frame = self
                .last_presentation_frame
                .as_ref()
                .map(|p| p.frame.0)
                .unwrap_or(0);
            if self.last_presentation_frame.is_none() || pipeline_frame >= last_frame {
                self.last_presentation_frame = self.render_pipeline.presentation_frame_handle();
            }
        }
        repaired
    }

    /// Wave 461: single presentation-first world bounds probe for camera/HUD/minimap.
    /// Prefers pipeline freeze, then `last_presentation_frame`, then host GameLogic.
    pub(in crate::cnc_game_engine) fn presentation_world_bounds(&self) -> (Vec3, Vec3) {
        if let Some(frame) = self
            .render_pipeline
            .presentation_frame()
            .or(self.last_presentation_frame.as_deref())
        {
            frame.world_env.world_bounds_vec3()
        } else {
            self.host_world_bounds()
        }
    }
}
