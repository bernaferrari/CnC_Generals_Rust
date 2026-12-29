//! In-world structure placement ghost/bib overlays, ground marker rings, and
//! minimap click/move command routing.

#[cfg(feature = "game_client")]
use std::sync::Mutex;

#[cfg(any(feature = "game_client", test))]
use glam::Mat4;
use glam::{Vec2, Vec3};

use super::super::{
    CnCGameEngine, MinimapActionKind, MinimapInteraction, PendingMapCommand, SoundType,
};
#[cfg(feature = "game_client")]
use crate::assets::AssetManager;
#[cfg(feature = "game_client")]
use crate::assets::mesh_asset_resolve::drawable_w3d_model_key;
use crate::command_system::{CommandType, GameCommand, ModifierKeys};
use crate::graphics::selection_renderer::{GroundCircle, GroundEffect};
use crate::platform::wall_time_now;

/// C++ `InGameUI.cpp:77` `placementOpacity`.
#[cfg(any(feature = "game_client", test))]
pub(super) const STRUCTURE_PLACEMENT_GHOST_OPACITY: f32 = 0.45;
/// C++ `InGameUI.cpp:78` `illegalBuildColor`.
#[cfg(any(feature = "game_client", test))]
const STRUCTURE_PLACEMENT_ILLEGAL_TINT: [f32; 3] = [1.0, 0.0, 0.0];
/// Standalone client DrawableID for the live host place-icon (not an ObjectID).
#[cfg(feature = "game_client")]
const STRUCTURE_PLACEMENT_GHOST_DRAWABLE_ID: u32 = 0x504C_4143;
/// The building in hand and every one that waits its turn.
pub(crate) const PLAN_DRAWABLES: std::ops::Range<u32> =
    STRUCTURE_PLACEMENT_GHOST_DRAWABLE_ID..STRUCTURE_PLACEMENT_GHOST_DRAWABLE_ID + 4096;

/// C++ `Drawable::colorTint`: red only when illegal; legal is untinted.
#[cfg(any(feature = "game_client", test))]
pub(super) fn structure_placement_ghost_tint(illegal: bool) -> Option<[f32; 3]> {
    illegal.then_some(STRUCTURE_PLACEMENT_ILLEGAL_TINT)
}

/// Same hull matrix as `UnitRenderInput::world_matrix` (Y-up + yaw).
#[cfg(any(feature = "game_client", test))]
pub(super) fn structure_placement_model_transform(
    world_x: f32,
    world_y: f32,
    world_z: f32,
    facing_radians: f32,
) -> Mat4 {
    Mat4::from_translation(Vec3::new(world_x, world_y, world_z))
        * Mat4::from_rotation_y(facing_radians)
}

/// C++ `addFactionBibDrawable` local corners are ground-plane (x, y, 0).
/// TerrainVisual overlay uploads `[corner.x, height, corner.z]`, so map C++ Y -> world Z.
#[cfg(any(feature = "game_client", test))]
pub(super) fn structure_placement_bib_transform(
    world_x: f32,
    world_z: f32,
    facing_radians: f32,
) -> Mat4 {
    let hull = structure_placement_model_transform(world_x, 0.0, world_z, facing_radians);
    Mat4::from_cols(hull.x_axis, hull.z_axis, hull.y_axis, hull.w_axis)
}

/// Authored W3D key for the building being placed (never a footprint circle).
#[cfg(feature = "game_client")]
fn structure_placement_model_key(
    asset_manager: &Mutex<AssetManager>,
    template_name: &str,
) -> String {
    let key = drawable_w3d_model_key(Some(asset_manager), template_name);
    if key.is_empty() {
        template_name.trim().to_string()
    } else {
        key
    }
}

impl CnCGameEngine {
    pub(in crate::cnc_game_engine) fn handle_minimap_interaction(
        &mut self,
        interaction: MinimapInteraction,
    ) {
        let pointer = Vec2::new(interaction.screen_position.x, interaction.screen_position.y);
        let Some(world_pos) = self.render.render_pipeline.handle_minimap_click(pointer) else {
            return;
        };

        match interaction.kind {
            MinimapActionKind::LeftClick | MinimapActionKind::LeftDrag => {
                // C++ ControlBarCallback lookAt — cancel scripted rotate/path/lock.
                self.host_player_look_at(world_pos);
            }
            MinimapActionKind::RightClick => {
                // C++ ControlBarCallback.cpp:251-292 — a non-pan radar click
                // handles only a position-targeted special power or an armed
                // attack-move; every other click is an unconditional move.
                let location = self.clamp_command_position_to_map(world_pos);
                if self.pending_minimap_special_power_accepts_position()
                    || matches!(
                        self.orders.pending_map_command.as_ref(),
                        Some(PendingMapCommand::AttackMove)
                    )
                {
                    self.commit_pending_map_command(location, None);
                } else {
                    self.issue_minimap_move(world_pos);
                }
            }
        }
    }

    /// Radius-cursor / guard rings only. Structure placement is the C++ 3D model ghost.
    pub(in crate::cnc_game_engine) fn collect_ground_marker_circles(
        &mut self,
    ) -> Vec<GroundCircle> {
        let mut out = Vec::new();

        // C++ InGameUI::placeBuildAvailable / handleBuildPlacements: translucent
        // building Drawable at placementOpacity 0.45 + faction bibs.
        // A retained draw already has the collected model and terrain grid.
        // Refresh placement legality only when the host owns the map again.
        if !self.game_logic.is_simulating() {
            self.submit_structure_placement_model_ghost();
        }

        // Special-power / AttackMove / Guard radius cursor.
        if let Some(ov) = self.game_hud().construction_panel.radius_overlay()
            && ov.radius > 0.0
        {
            let color = if ov.is_legal {
                [ov.color.0, ov.color.1, ov.color.2, ov.color.3.max(0.35)]
            } else {
                [1.0, 0.1, 0.1, 0.5]
            };
            out.push(GroundCircle {
                effect: GroundEffect::Radius,
                position: Vec3::new(ov.centre.0, 0.0, ov.centre.1),
                radius: ov.radius.max(1.0),
                color,
            });
        }

        // Active guard-area residual for selected units (C++ Guard area ring).
        const GUARD_AREA_RADIUS: f32 = 100.0; // matches RadiusCursor GUARD_AREA
        if let Some(frame) = self.last_presentation_frame.as_ref() {
            // Where one has to stand for the air drop.
            if let Some(drop) = &frame.messages.notices.drop && let Some((radius, color)) = drop.circle() {
                out.push(GroundCircle { effect: GroundEffect::Radius, position: drop.at.with_y(0.), radius, color });
            }
            for obj in &frame.objects {
                if obj.destroyed || !obj.selected {
                    continue;
                }
                let Some(gp) = obj.orders.guard_position else {
                    continue;
                };
                out.push(GroundCircle {
                    effect: GroundEffect::Radius,
                    position: Vec3::new(gp.x, 0.0, gp.z),
                    radius: GUARD_AREA_RADIUS,
                    color: [0.35, 0.75, 1.0, 0.35],
                });
            }
        }

        out
    }

    /// C++ `InGameUI::placeBuildAvailable` + `handleBuildPlacements`:
    /// spawn the building model at `placementOpacity` 0.45, red-tint when
    /// `isLegalBuildLocation` fails, and add/remove faction bibs.
    fn submit_structure_placement_model_ghost(&mut self) {
        #[cfg(gpui_menu_native)]
        {
            let grid = self
                .orders.pending_structure_placement
                .as_ref()
                .and_then(|pending| {
                    let mode = self.build_grid_mode();
                    let dragging = pending.row.count > 1;
                    if (mode == 0 && !dragging)
                        || !self.native_bar_visible()
                        || !self.lookat_input_enabled()
                    {
                        return None;
                    }
                    let preview = self.game_hud().construction_panel.placement_preview();
                    let origin = Vec3::new(preview.world_pos.0, 0., preview.world_pos.1);
                    // Snap mode has already resolved the final site, including row
                    // alignment. Only the unsnapped guide needs a lattice origin.
                    let center = if mode == 1 && !dragging {
                        Self::nearest_grid_point(origin)
                    } else {
                        origin
                    };
                    let row = if mode == 2 {
                        Self::grid_row_length(center, pending.grid_sites[0])
                    } else {
                        0.
                    };
                    let legal = preview.is_legal;
                    // A freehand row shows the true footprints without enabling grid lines.
                    let style = match mode {
                        0 => 0.,
                        1 if !dragging => 1.,
                        _ if legal => 2.,
                        _ => -2.,
                    };
                    let (rx, rz) = preview.footprint_half_extents;
                    let (sin, cos) = preview.facing_radians.sin_cos();
                    Some([
                        center.x,
                        center.z,
                        Self::BUILD_GRID_STEP,
                        style,
                        rx,
                        rz,
                        cos,
                        sin,
                        row,
                    ])
                });
            let tiles = if let Some(g) = grid
                && self.build_grid_mode() == 2
            {
                self.survey_build_grid(Vec3::new(g[0], 0., g[1]))
            } else {
                [0; 16]
            };
            let row = self
                .orders.pending_structure_placement
                .as_ref()
                .map(|p| p.row)
                .unwrap_or_default();
            if let Some(visual) = self.render.render_pipeline.native_terrain_mut() {
                visual.set_build_grid(
                    grid,
                    tiles,
                    [row.step.x, row.step.z, row.count as f32, row.mask as f32],
                );
            }
        }
        // Everything waiting for a builder already stands there as a plan.
        #[cfg(all(feature = "game_client", gpui_menu_native))]
        {
            let sites = self.unbegun_sites();
            for (index, (name, at, facing)) in sites.into_iter().enumerate() {
                let (major, minor, _) = self.game_logic.structure_place_footprint(&name);
                self.submit_building_ghost(1 + index as u32, &name, at, facing, major.max(minor), crate::presentation_frame::building_life::PLAN_OPACITY, None);
            }
        }
        let placement = self.game_hud().construction_panel.placement_preview();
        if !placement.is_active() {
            self.sync_structure_placement_faction_bibs(None);
            return;
        }

        let world_x = placement.world_pos.0;
        let world_z = placement.world_pos.1;
        let facing = placement.facing_radians;
        let illegal = !placement.is_legal;
        let half = placement.footprint_half_extents;

        #[cfg(feature = "game_client")]
        {
            let name = placement.template_name.clone();
            self.submit_building_ghost(
                0, &name, Vec3::new(world_x, 0., world_z), facing,
                half.0.max(half.1), STRUCTURE_PLACEMENT_GHOST_OPACITY,
                structure_placement_ghost_tint(illegal),
            );
        }

        self.sync_structure_placement_faction_bibs(Some((world_x, world_z, facing, half, illegal)));
    }

    /// Every building of the player that is ordered and not begun: queued
    /// behind other work, on its way to the builder this very moment, or handed
    /// back because the builder died. All look alike until the simulation puts
    /// the site itself there, which goes on looking the same.
    #[cfg(all(feature = "game_client", gpui_menu_native))]
    fn unbegun_sites(&self) -> Vec<(String, Vec3, f32)> {
        use crate::command_system::CommandType;
        let mut sites: Vec<(String, Vec3, f32)> = self.orders.planned_orders.sites().map(|(name, at, facing)| (name.to_owned(), at, facing)).collect();
        sites.extend(self.game_logic.command_queue.iter().filter(|c| c.player_id == self.current_player_id).filter_map(|c| match &c.command_type {
            CommandType::DozerConstruct { template_name, location, orientation } => Some((template_name.clone(), *location, *orientation)),
            _ => None,
        }));
        sites.extend(self.orders.build_plans.waiting());
        // The same place twice would only shimmer.
        let mut seen: Vec<Vec3> = Vec::new();
        sites.retain(|s| {
            let new = !seen.iter().any(|at| at.with_y(0.).distance_squared(s.1.with_y(0.)) < 4.);
            if new { seen.push(s.1); }
            new
        });
        sites.truncate(64);
        sites
    }

    /// A see-through building that is not there yet.
    #[cfg(feature = "game_client")]
    #[allow(clippy::too_many_arguments)]
    fn submit_building_ghost(
        &mut self, slot: u32, template: &str, at: Vec3, facing: f32, reach: f32, opacity: f32,
        tint: Option<[f32; 3]>,
    ) {
        let height = self.sample_presentation_height_under(at.with_y(0.));
        let submission = game_client::render_bridge::DrawSubmission {
            drawable_id: game_client::render_bridge::DrawableId(STRUCTURE_PLACEMENT_GHOST_DRAWABLE_ID + slot),
            model_name: structure_placement_model_key(&self.application.application_assets, template),
            world_transform: structure_placement_model_transform(at.x, height, at.z, facing),
            render_state: game_client::render_bridge::RenderStateOverrides {
                opacity,
                construction_tint: tint,
                ..Default::default()
            },
            bounding_sphere: ww3d_core::BoundingSphere::new(ww3d_core::glam::Vec3::ZERO, reach.max(30.) * 2.),
            opaque: false,
            transparent: true,
            cast_shadow: false,
            ..Default::default()
        };
        self.control.game_client.render_bridge_mut().submit(submission);
    }

    /// C++ `TheTerrainVisual->addFactionBibDrawable` when LBC != OK,
    /// `removeFactionBibDrawable` when legal.
    fn sync_structure_placement_faction_bibs(
        &mut self,
        active: Option<(f32, f32, f32, (f32, f32), bool)>,
    ) {
        #[cfg(feature = "game_client")]
        {
            let Some(visual) = self.render.render_pipeline.native_terrain_mut() else {
                return;
            };
            let Some((world_x, world_z, facing, half, illegal)) = active else {
                visual.remove_faction_bib(
                    STRUCTURE_PLACEMENT_GHOST_DRAWABLE_ID,
                    game_client::terrain::terrain_visual::TerrainBibOwnerKind::Drawable,
                );
                return;
            };
            if illegal {
                visual.add_faction_bib(
                    STRUCTURE_PLACEMENT_GHOST_DRAWABLE_ID,
                    game_client::terrain::terrain_visual::TerrainBibOwnerKind::Drawable,
                    structure_placement_bib_transform(world_x, world_z, facing),
                    half.0,
                    half.1,
                    true,
                    0.0,
                    0.0,
                    true,
                    0.0,
                );
            } else {
                visual.remove_faction_bib(
                    STRUCTURE_PLACEMENT_GHOST_DRAWABLE_ID,
                    game_client::terrain::terrain_visual::TerrainBibOwnerKind::Drawable,
                );
            }
        }
        #[cfg(not(feature = "game_client"))]
        {
            let _ = active;
        }
    }

    fn issue_minimap_move(&mut self, world_pos: Vec3) {
        // Selection via presentation-first ui_selected_ids.
        let selected = self.ui_selected_ids(self.current_player_id);
        if selected.is_empty() {
            return;
        }

        // C++ ControlBarCallback.cpp:289-292 posts MSG_DO_MOVETO directly.
        let clamped = self.clamp_command_position_to_map(world_pos);
        self.host_admit_user_command(GameCommand {
            command_type: CommandType::MoveTo {
                destination: clamped,
                waypoints: Vec::new(),
            },
            player_id: self.current_player_id,
            command_id: 0,
            timestamp: wall_time_now(),
            selected_units: selected,
            modifier_keys: ModifierKeys::default(),
        });
        self.play_sound_effect(SoundType::Command);
    }

    /// World-command admission clips to map extents, independently of the camera.
    fn clamp_command_position_to_map(&self, mut position: Vec3) -> Vec3 {
        let (min, max) = self.presentation_world_bounds();
        position.x = position.x.max(min.x).min(max.x);
        position.z = position.z.max(min.z).min(max.z);
        position
    }
}
