//! Apply Options changes to the receiving game host.
//!
//! The retail OptionsMenu WND remains in GameClient. Main is the sole camera
//! and physical-world input authority for the offline world, so it consumes
//! typed changes to its input and audio services.

#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]

use super::*;
#[cfg(feature = "game_client")]
use game_client::gui::options_host_bridge::{HostOptionsRequest, TerrainLodEffect};
#[cfg(feature = "game_client")]
use game_engine::common::game_lod::SessionStaticLodResult;

#[cfg(feature = "game_client")]
fn apply_receiving_static_detail(
    lighting: &mut crate::game_logic::lighting_rules::LightingDefinitions,
    renderer: &mut crate::graphics::render_pipeline::RenderPipeline,
    result: SessionStaticLodResult,
) {
    match result {
        SessionStaticLodResult::Apply { level, rules, use_trees } => {
            lighting.use_trees = use_trees;
            lighting.apply_static_lod(level, rules, |definitions| {
                renderer.set_native_terrain_track_detail(&definitions.effective.terrain_tracks);
            });
        }
        SessionStaticLodResult::MarkerOnly { level, use_trees } => {
            lighting.static_lod_level = Some(level);
            lighting.use_trees = use_trees;
        }
    }
}

#[cfg(feature = "game_client")]
pub(super) fn receiving_terrain_lod<'a>(
    lighting: &'a mut crate::game_logic::lighting_rules::LightingDefinitions,
    renderer: &'a mut crate::graphics::render_pipeline::RenderPipeline,
) -> impl FnMut(TerrainLodEffect) + 'a {
    move |effect| match effect {
        TerrainLodEffect::TextureReduction(reduction) => renderer.apply_texture_lod(reduction),
        TerrainLodEffect::StaticDetail(result) => {
            apply_receiving_static_detail(lighting, renderer, result);
        }
    }
}

/// Build the visual C++ `DrawRMBScrollAnchor` residual only for a live Main
/// RMB drag. This keeps the preference separate from camera simulation and
/// makes its inactive/no-anchor cases directly testable without a window.
#[inline]
pub(super) fn active_rmb_scroll_anchor_overlay(
    draw_anchor: bool,
    is_rmb_scrolling: bool,
    rmb_scroll_anchor: Option<(f32, f32)>,
    display_size: (f32, f32),
) -> Option<crate::graphics::selection_renderer::RmbScrollAnchorOverlay> {
    crate::graphics::selection_renderer::RmbScrollAnchorOverlay::from_active_rmb_scroll(
        draw_anchor,
        is_rmb_scrolling,
        rmb_scroll_anchor,
        display_size,
    )
}

/// C++ `LookAtXlat.cpp` moves an enabled RMB drag anchor only once the cursor
/// exceeds half the display extent from it.  Keeping this pure makes the
/// camera rule independently testable without a window/GPU fixture.
#[inline]
pub(super) fn clamp_move_rmb_scroll_anchor(
    anchor: &mut (f32, f32),
    current: (f32, f32),
    display_size: (f32, f32),
    move_anchor: bool,
) {
    if !move_anchor {
        return;
    }

    let max_x = (display_size.0.max(1.0)) * 0.5;
    let max_y = (display_size.1.max(1.0)) * 0.5;
    if current.0 + max_x < anchor.0 {
        anchor.0 = current.0 + max_x;
    } else if current.0 - max_x > anchor.0 {
        anchor.0 = current.0 - max_x;
    }
    if current.1 + max_y < anchor.1 {
        anchor.1 = current.1 + max_y;
    } else if current.1 - max_y > anchor.1 {
        anchor.1 = current.1 - max_y;
    }
}

#[cfg(feature = "game_client")]
use crate::lock_or_recover;

#[cfg(feature = "game_client")]
impl CnCGameEngine {
    /// Apply OptionsMenu updates without routing them through legacy GameLogic.
    ///
    /// Preferences are intentionally accepted in Menu as well as an active
    /// match: a player may configure them before starting a game, and they
    /// remain process/UI preferences rather than savegame state.
    pub(crate) fn host_tick_options_bridge(&mut self) {
        for request in self.control.game_client.take_host_options_requests() {
            match request {
                HostOptionsRequest::AudioVolumes(volumes) => {
                    if let Some(device) = self
                        .application.subsystem_manager
                        .get::<AudioManagerSubsystem>()
                        .and_then(AudioManagerSubsystem::receiving_audio_device)
                    {
                        let mut audio = lock_or_recover(&device);
                        for (affect, volume) in volumes.settings() {
                            audio.set_volume(volume, affect);
                        }
                    }
                }
                HostOptionsRequest::AlternateMouse { enabled } => {
                    self.pointer.use_alternate_mouse = enabled;
                }
                HostOptionsRequest::MoveRmbScrollAnchor { enabled } => {
                    self.pointer.move_rmb_scroll_anchor = enabled;
                }
                HostOptionsRequest::DrawRmbScrollAnchor { enabled } => {
                    self.pointer.draw_rmb_scroll_anchor = enabled;
                }
                HostOptionsRequest::TerrainTrackRules {
                    selected_level,
                    rules,
                    use_trees,
                } => {
                    apply_receiving_static_detail(
                        &mut self.game_logic.rules.combat_rules.lighting_definitions,
                        &mut self.render.render_pipeline,
                        SessionStaticLodResult::Apply {
                            level: selected_level,
                            rules,
                            use_trees,
                        },
                    );
                }
                HostOptionsRequest::StaticLodMarkerOnly { level, use_trees } => {
                    apply_receiving_static_detail(
                        &mut self.game_logic.rules.combat_rules.lighting_definitions,
                        &mut self.render.render_pipeline,
                        SessionStaticLodResult::MarkerOnly { level, use_trees },
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_move_rmb_scroll_anchor_keeps_the_press_anchor_fixed() {
        let mut anchor = (10.0, 990.0);
        clamp_move_rmb_scroll_anchor(&mut anchor, (1000.0, 0.0), (400.0, 300.0), false);
        assert_eq!(anchor, (10.0, 990.0));
    }

    #[test]
    fn enabled_move_rmb_scroll_anchor_clamps_both_axes_like_look_at_xlat() {
        let mut anchor = (10.0, 990.0);
        clamp_move_rmb_scroll_anchor(&mut anchor, (1000.0, 0.0), (400.0, 300.0), true);
        assert_eq!(anchor, (800.0, 150.0));
    }

    #[test]
    fn active_main_rmb_gesture_gates_the_draw_anchor_overlay() {
        let display_size = (400.0, 300.0);
        assert!(
            active_rmb_scroll_anchor_overlay(false, true, Some((100.0, 125.0)), display_size,)
                .is_none()
        );
        assert!(
            active_rmb_scroll_anchor_overlay(true, false, Some((100.0, 125.0)), display_size)
                .is_none()
        );
        assert!(active_rmb_scroll_anchor_overlay(true, true, None, display_size).is_none());

        let overlay =
            active_rmb_scroll_anchor_overlay(true, true, Some((100.0, 125.0)), display_size)
                .expect("an active Main RMB gesture has a visible anchor");
        assert_eq!(overlay.position, glam::Vec2::new(100.0, 125.0));
        assert_eq!(overlay.window_size, glam::Vec2::new(400.0, 300.0));
    }
}
