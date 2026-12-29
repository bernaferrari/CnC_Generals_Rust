//! Draw ownership of DynamicShroudClearingRangeUpdate's authored 30 grid decals.
use crate::game_logic::{GameLogic, ObjectId, ScriptPresentationEffects};
use game_client::radius_decal::{ShadowHandle, ShadowTypeInfo};
use generals_sim::object::dynamic_shroud::{
    DynamicShroudConfig, DynamicShroudRuntime, GRID_FX_DECAL_COUNT, grid_decal_planar_positions,
};
use std::sync::{Arc, Weak};

const MARK_COUNT: usize = GRID_FX_DECAL_COUNT;
const DECAL_WIDTH: f32 = 200.0;

#[derive(Debug, Default)]
pub(crate) struct SpyGridRoster(Vec<SpyGrid>);

impl Clone for SpyGridRoster {
    fn clone(&self) -> Self {
        // DynamicShroudClearingRangeUpdate::xfer transfers creation state,
        // and loadPostProcess never recreates the receiving decal handles.
        Self::default()
    }
}

#[derive(Debug)]
struct SpyGrid {
    ping: ObjectId,
    identity: Weak<()>,
    start_frame: u32,
    config: DynamicShroudConfig,
    runtime: DynamicShroudRuntime,
    last_frame: Option<u32>,
    info: ShadowTypeInfo,
    color: u32,
    marks: [Option<ShadowHandle>; MARK_COUNT],
}

impl Drop for SpyGrid {
    fn drop(&mut self) {
        for mark in self.marks.iter().flatten() {
            mark.release();
        }
    }
}

impl GameLogic {
    pub(crate) fn admit_spy_grid(&mut self, ping: ObjectId) {
        let Some(ping_object) = self.objects.get(&ping) else {
            return;
        };
        let Some(template) = self
            .definitions.object_content.receiving_module_content
            .as_ref()
            .and_then(|content| content.admitted_template(&ping_object.identity.template_name))
        else {
            return;
        };
        let Some(module) = template
            .behavior_modules()
            .iter()
            .find(|module| module.name.as_str() == "DynamicShroudClearingRangeUpdate")
        else {
            return;
        };
        let Some(module) = module
            .data
            .read()
            .get_dynamic_shroud_clearing_range_update_config()
        else {
            return;
        };
        let decal = module.grid_decal_template;
        if decal.texture_name.is_empty() {
            return;
        }
        let players = self.radius_decal_player_view(ping_object.owner_player_id);
        let Some(owner) = players.owner_player_index else {
            return;
        };
        if decal.only_visible_to_owning_player && players.local_player_index != Some(owner) {
            return;
        }
        let color = if decal.color == 0 {
            players.owner_argb
        } else {
            decal.color
        };
        let config = DynamicShroudConfig {
            shrink_delay: module.shrink_delay,
            shrink_time: module.shrink_time,
            grow_delay: module.grow_delay,
            grow_time: module.grow_time,
            final_vision: module.final_vision,
            change_interval: module.change_interval,
            grow_interval: module.grow_interval,
        };
        self.special_ops.recon.spy_grid_decals.0.push(SpyGrid {
            ping,
            identity: Arc::downgrade(&ping_object.display.visual_draw_identity_token),
            start_frame: self.timing.frame,
            config,
            runtime: DynamicShroudRuntime::new(
                config,
                self.timing.frame,
                ping_object.get_shroud_clearing_range(),
            ),
            last_frame: None,
            info: ShadowTypeInfo {
                allow_updates: false,
                allow_world_align: true,
                shadow_type: decal.shadow_type,
                shadow_name: decal.texture_name.into(),
                size_x: DECAL_WIDTH,
                size_y: DECAL_WIDTH,
                offset_x: 0.0,
                offset_y: 0.0,
            },
            color,
            marks: std::array::from_fn(|_| None),
        });
    }

    pub(crate) fn update_spy_grid_decals(&mut self, effects: &mut ScriptPresentationEffects<'_>) {
        let objects = &self.objects;
        let frame = self.timing.frame;
        let mut allocator = effects
            .view
            .as_deref_mut()
            .and_then(|view| view.projected_radius_allocator());
        self.special_ops.recon.spy_grid_decals.0.retain_mut(|grid| {
            let Some(object) = objects.get(&grid.ping) else {
                return false;
            };
            if !object.is_alive()
                || !std::ptr::eq(
                    grid.identity.as_ptr(),
                    Arc::as_ptr(&object.display.visual_draw_identity_token),
                )
            {
                return false;
            }
            if grid.last_frame == Some(frame) {
                return true;
            }

            if grid.last_frame.is_none() {
                if let Some(allocator) = allocator.as_deref_mut() {
                    for mark in &mut grid.marks {
                        *mark = allocator.allocate_authored_radius(&grid.info);
                        if let Some(mark) = mark {
                            mark.set_color(grid.color);
                        }
                    }
                }
            }

            // The creation frame runs the first update, which animates before
            // increasing vision. Entering Sustaining only kills decals on its
            // next update, after the last grow frame has been drawn.
            let next_frame = grid
                .last_frame
                .map_or(grid.start_frame, |last| last.saturating_add(1));
            let mut grid_frame = None;
            for update_frame in next_frame..=frame {
                let effects = grid.runtime.update(grid.config, update_frame);
                if effects.kill_grid_decals {
                    return false;
                }
                grid_frame = effects.animate_grid_decals.or(grid_frame);
            }
            if let Some(grid_frame) = grid_frame {
                let center = object.get_position();
                let opacity = game_engine::base_type::real_to_int(255.0 * grid_frame.opacity);
                let positions = grid_decal_planar_positions(center.x, center.z, grid_frame.radius);
                for (mark, (x, y)) in grid.marks.iter().zip(positions) {
                    if let Some(mark) = mark {
                        mark.set_position(x, y, 0.0);
                        mark.set_opacity(opacity);
                    }
                }
            }
            grid.last_frame = Some(frame);
            true
        });
    }
}
