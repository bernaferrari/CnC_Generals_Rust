//! Invalidate the receiving match’s terrain projection at map boundaries.

use super::*;

impl CnCGameEngine {
    pub(super) fn invalidate_presentation_terrain_cache(&mut self) {
        self.game_logic.work.snapshot_cache.terrain_heightmap.invalidate();
    }
}

#[cfg(all(test, feature = "game_client"))]
use crate::presentation_frame::PresentationTerrainCache;
#[cfg(all(test, feature = "game_client"))]
use std::sync::Arc;

#[cfg(all(test, feature = "game_client"))]
impl PresentationTerrainCache {
    fn runtime_heightmap_for_logic(
        &mut self,
        logic: &GameLogic,
    ) -> Option<Arc<crate::presentation_frame::PresentationRuntimeHeightmap>> {
        let terrain = crate::read_or_recover(logic.services.world_services.terrain());
        self.resolve(logic, terrain.height_map())
    }
}

#[cfg(all(test, feature = "game_client"))]
mod tests {
    use super::*;

    fn logic_with_terrain(heights: &[f32]) -> GameLogic {
        let mut logic = GameLogic::new();
        logic.override_world_size(10.0, 10.0);
        assert!(logic.restore_terrain_heights_from_grid(2, 2, heights));
        logic
    }

    #[test]
    fn cache_reuses_payload_for_same_terrain_revision() {
        let mut logic = logic_with_terrain(&[0.0, 0.0, 0.0, 10.0]);
        let mut cache = PresentationTerrainCache::default();

        let first = cache
            .runtime_heightmap_for_logic(&logic)
            .expect("terrain payload");
        let second = cache
            .runtime_heightmap_for_logic(&logic)
            .expect("same terrain payload");

        assert!(Arc::ptr_eq(&first, &second));
    }

    #[test]
    fn cliff_option_replaces_cached_payload_without_mutating_old_frame() {
        let mut logic = logic_with_terrain(&[0.0, 0.0, 0.0, 10.0]);
        let mut rules = logic.lighting_rules_baseline().clone();
        rules.adjust_cliff_textures = false;
        logic.admit_lighting_rules_base(rules.clone());
        let mut cache = PresentationTerrainCache::default();
        let disabled = cache.runtime_heightmap_for_logic(&logic).unwrap();
        rules.adjust_cliff_textures = true;
        logic.admit_lighting_rules_base(rules);
        let enabled = cache.runtime_heightmap_for_logic(&logic).unwrap();
        assert!(!disabled.to_height_map().adjust_cliff_textures);
        assert!(enabled.to_height_map().adjust_cliff_textures);
        assert!(!Arc::ptr_eq(&disabled, &enabled));
    }

    #[test]
    fn presentation_frame_clone_shares_cached_terrain_payload() {
        let mut logic = logic_with_terrain(&[0.0, 0.0, 0.0, 10.0]);
        let mut cache = PresentationTerrainCache::default();
        let shared = cache
            .runtime_heightmap_for_logic(&logic)
            .expect("terrain payload");

        let frame =
            crate::presentation_frame::PresentationFrame::try_publish(
                &mut logic,
                0,
                Some(shared),
                false,
            )
            .expect("publish terrain from the receiving world");
        // RenderPipeline receives a cloned immutable frame, so this is the
        // exact ownership operation used by the presentation handoff.
        let pipeline_frame = frame.clone();
        let frame_payload = frame
            .world_env
            .runtime_heightmap
            .as_ref()
            .expect("frame terrain payload");
        let pipeline_payload = pipeline_frame
            .world_env
            .runtime_heightmap
            .as_ref()
            .expect("pipeline terrain payload");

        assert!(Arc::ptr_eq(frame_payload, pipeline_payload));
    }

    #[test]
    fn terrain_replacement_gets_new_payload_and_keeps_old_frame_sampling_frozen() {
        let mut logic = logic_with_terrain(&[0.0, 0.0, 0.0, 10.0]);
        let mut cache = PresentationTerrainCache::default();
        let first = cache
            .runtime_heightmap_for_logic(&logic)
            .expect("initial terrain payload");
        let first_env =
            crate::presentation_frame::PresentationWorldEnv::from_logic_with_runtime_heightmap(
                &logic,
                Some(first.clone()),
            );
        let first_sample = first_env
            .sample_gameplay_terrain_height(5.0, 5.0)
            .expect("initial frozen sample");

        assert!(logic.restore_terrain_heights_from_grid(2, 2, &[20.0, 20.0, 20.0, 20.0]));
        // Detached heights can change without a Core revision or an explicit
        // engine reset. Invalidation still forces a fresh map at a boundary.
        let restored = cache.runtime_heightmap_for_logic(&logic).unwrap();
        assert!(!Arc::ptr_eq(&first, &restored));
        cache.invalidate();

        let replacement = cache
            .runtime_heightmap_for_logic(&logic)
            .expect("replacement terrain payload");
        assert!(!Arc::ptr_eq(&restored, &replacement));
        assert_eq!(restored.heights, replacement.heights);
        let replacement_env =
            crate::presentation_frame::PresentationWorldEnv::from_logic_with_runtime_heightmap(
                &logic,
                Some(replacement.clone()),
            );
        let replacement_sample = replacement_env
            .sample_gameplay_terrain_height(5.0, 5.0)
            .expect("replacement frozen sample");

        assert!(!Arc::ptr_eq(&first, &replacement));
        assert!(
            (first_sample - replacement_sample).abs() > 0.1,
            "old and replacement snapshots must expose their own terrain samples"
        );
        assert_eq!(
            first_env
                .sample_gameplay_terrain_height(5.0, 5.0)
                .expect("old frame stays usable"),
            first_sample
        );
    }
}

#[cfg(all(test, feature = "game_client"))]
#[path = "presentation_terrain_revision_tests.rs"]
mod revision_tests;
