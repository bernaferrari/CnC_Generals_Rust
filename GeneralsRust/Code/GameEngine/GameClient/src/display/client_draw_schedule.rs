//! Dual-world W3DDisplay::draw CPU phases (W3DDisplay.cpp:1730-1835).
//!
//! Order: freeze → sync-time → updateViews (Drawable::draw) → particles → drawViews (GPU).

#[path = "client_draw_schedule_state.rs"]
mod schedule_state;
pub use schedule_state::ClientDrawScheduleState;

use generals_presentation::draw::{CameraTimeObservation, DrawTimeObservation};

use gamelogic::helpers::{ClientObjectDrawPort, ClientVisualHandle};

#[cfg(test)]
use crate::effects::particle_manager::get_particle_system_manager_mut;

const W3D_FRAME_LENGTH_MS: u32 = 33;
const DRAWABLE_OVERSCAN: f32 = 75.0;
const VIEW_REGION_Y_PAD: f32 = 60.0;
const SAFE_Z: f32 = 999_999.0;

#[derive(Debug, Clone, Copy)]
pub struct ViewAabb {
    pub lo: [f32; 3],
    pub hi: [f32; 3],
}

impl ViewAabb {
    pub fn contains(self, pos: [f32; 3]) -> bool {
        pos[0] >= self.lo[0]
            && pos[0] <= self.hi[0]
            && pos[1] >= self.lo[1]
            && pos[1] <= self.hi[1]
            && pos[2] >= self.lo[2]
            && pos[2] <= self.hi[2]
    }

    pub fn unbounded() -> Self {
        Self {
            lo: [f32::MIN, f32::MIN, f32::MIN],
            hi: [f32::MAX, f32::MAX, f32::MAX],
        }
    }
}

pub fn run_dual_world_cpu_phases(
    schedule: &mut ClientDrawScheduleState,
    view: &crate::display::view::View,
    client_frame: u32,
    logic_frame: u32,
    bound_object_draws: Option<&ClientObjectDrawPort>,
) {
    // Ownerless harness compatibility: legacy callers that never admitted a
    // visual world still sample the published compatibility world once at this
    // boundary. Production clients pass the port of their bound visual world
    // and never select whichever world happens to be active.
    let ownerless_port;
    let object_draws = if let Some(port) = bound_object_draws {
        port
    } else {
        ownerless_port = gamelogic::system::engine_stores::try_active_services()
            .map(|services| ClientVisualHandle::new(services).object_draw_port());
        let Some(port) = ownerless_port.as_ref() else {
            return;
        };
        port
    };
    if !object_draws.has_objects() || !schedule.begin_frame(client_frame) {
        return;
    }

    // W3DDisplay.cpp:1730–1782. Sample each freeze source at most once.
    // Only a nonzero visual step needs the camera projection and draw settings.
    let camera = CameraTimeObservation {
        time_frozen: view.is_time_frozen(),
        movement_finished: view.is_camera_movement_finished(),
    };
    if !camera.freezes_time()
        && !generals_presentation::client_ports::ClientScriptStatePort::is_time_frozen_debug(
            object_draws,
        )
        && !generals_presentation::client_ports::ClientScriptStatePort::is_time_frozen_script(
            object_draws,
        )
        && !object_draws.is_game_paused()
    {
        schedule.advance_visual_sync();
        let region = view_aabb_from_tactical(view);
        let show_client_physics = game_engine::common::ini::get_global_data()
            .map(|data| data.read().show_client_physics)
            .unwrap_or(true);
        let time = DrawTimeObservation::new(Some(camera), false, false, show_client_physics)
            .with_logic_frame(logic_frame);
        draw_logic_drawables_in_region(
            region,
            &time,
            object_draws,
            #[cfg(test)]
            &mut schedule.drawn,
        );
    }

    #[cfg(test)]
    update_fixture_particles_after_transforms(logic_frame);
}

#[cfg(test)]
fn update_fixture_particles_after_transforms(logic_frame: u32) {
    if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
        if let Some(manager) = manager_guard.as_mut() {
            manager.update(0, logic_frame);
        }
    }
}

fn draw_logic_drawables_in_region(
    region: ViewAabb,
    time: &DrawTimeObservation,
    object_draws: &ClientObjectDrawPort,
    #[cfg(test)] drawn: &mut Vec<u32>,
) {
    use gamelogic::drawable::Drawable as LogicDrawable;

    for drawable in object_draws.drawable_candidates_in_object_order() {
        let Ok(mut guard) = drawable.write() else {
            continue;
        };
        let pos = guard.get_position();
        if !region.contains([pos.x, pos.y, pos.z]) {
            continue;
        }
        #[cfg(test)]
        let id = guard.get_drawable_id();
        guard.draw(None, time);
        #[cfg(test)]
        drawn.push(id);
    }
}

fn view_aabb_from_tactical(view: &crate::display::view::View) -> ViewAabb {
    let Ok(box_pts) = view.get_screen_corner_world_points_at_z(0.0) else {
        return ViewAabb::unbounded();
    };
    let mut lo_x = box_pts[0].x;
    let mut lo_y = box_pts[0].y;
    let mut hi_x = box_pts[0].x;
    let mut hi_y = box_pts[0].y;
    for pt in &box_pts {
        lo_x = lo_x.min(pt.x);
        lo_y = lo_y.min(pt.y);
        hi_x = hi_x.max(pt.x);
        hi_y = hi_y.max(pt.y);
    }
    let bias = view.guard_band_bias();
    lo_x -= DRAWABLE_OVERSCAN + bias.x;
    lo_y -= DRAWABLE_OVERSCAN + bias.y + VIEW_REGION_Y_PAD;
    hi_x += DRAWABLE_OVERSCAN + bias.x;
    hi_y += DRAWABLE_OVERSCAN + bias.y;
    ViewAabb {
        lo: [lo_x, lo_y, -SAFE_Z],
        hi: [hi_x, hi_y, SAFE_Z],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn client_frames_are_independent_and_consume_frozen_frames() {
        let mut first = ClientDrawScheduleState::default();
        let mut peer = ClientDrawScheduleState::default();
        assert!(!first.begin_frame(u32::MAX));
        assert!(first.begin_frame(0));
        first.advance_visual_sync();
        assert!(!first.begin_frame(0));
        assert!(peer.begin_frame(0));
        assert_eq!(peer.sync_time_ms, 0);
        assert_eq!(first.sync_time_ms, W3D_FRAME_LENGTH_MS);
        // Frozen frame: no sync, but the latch still consumes the frame.
        assert!(first.begin_frame(1));
        assert!(!first.begin_frame(1));
        assert_eq!(first.sync_time_ms, W3D_FRAME_LENGTH_MS);
    }

    #[test]
    fn sync_wraps_at_the_unsigned_clock_boundary() {
        let mut schedule = ClientDrawScheduleState::default();
        schedule.sync_time_ms = u32::MAX - 10;
        schedule.advance_visual_sync();
        assert_eq!(schedule.sync_time_ms, 22);
    }

    fn register_schedule_object(
        world: &Arc<gamelogic::system::engine_stores::WorldServices>,
        object_id: u32,
        drawable_id: u32,
        position: generals_game_domain::primitives::Coord3D,
    ) {
        use gamelogic::object::drawable::{
            Drawable as LogicObjectDrawable, DrawableExt, DrawableType,
        };
        use std::sync::RwLock;

        let template = Arc::new(gamelogic::common::DefaultThingTemplate::new(format!(
            "ClientDrawSchedule{object_id}"
        )));
        let object = Arc::new(RwLock::new(gamelogic::object::Object::new_raw(
            template,
            object_id,
            generals_sim::object::ObjectStatusMaskType::none(),
            None,
        )));
        let mut logic_drawable = LogicObjectDrawable::new(
            drawable_id,
            object_id,
            format!("ClientDrawSchedule{object_id}"),
            DrawableType::Animated,
        );
        logic_drawable
            .set_transform(generals_game_domain::primitives::Matrix3D::from_translation(position));
        logic_drawable.friend_bind_to_object(&object);
        let logic_drawable = Arc::new(RwLock::new(logic_drawable));
        object.write().unwrap().set_drawable(Some(logic_drawable));
        gamelogic::system::engine_stores::with_world_services(world, || {
            // Draw candidates come from the receiving world's object registry.
            gamelogic::object::registry::OBJECT_REGISTRY.register_object(object_id, &object);
        });
    }

    fn install_script_engine(world: &Arc<gamelogic::system::engine_stores::WorldServices>) {
        let engine = gamelogic::scripting::engine::ScriptEngine::new_with_services(world).unwrap();
        *world.scripts().engine().write().unwrap() = Some(engine);
    }

    fn set_script_freeze(
        world: &Arc<gamelogic::system::engine_stores::WorldServices>,
        debug: bool,
        script: bool,
    ) {
        let mut slot = world.scripts().engine().write().unwrap();
        let engine = slot.as_mut().expect("fixture script engine");
        engine.set_time_frozen_debug(debug);
        if script {
            engine.do_freeze_time();
        } else {
            engine.do_unfreeze_time();
        }
    }

    #[test]
    fn bound_world_supplies_object_order_pause_and_script_freeze_for_draw_schedule() {
        crate::test_support::ensure_ambient_host();
        let owner = gamelogic::system::engine_stores::new_world_services();
        let foreign = gamelogic::system::engine_stores::new_world_services();
        install_script_engine(&owner);
        install_script_engine(&foreign);
        let mut client = crate::core::game_client::GameClient::new().unwrap();
        client.set_frame(41);
        client.tactical_view.init();
        client
            .tactical_view
            .look_at(&crate::display::view::Point3::new(0.0, 0.0, 0.0));
        client.bind_visual_world(gamelogic::helpers::ClientVisualHandle::new(Arc::clone(
            &owner,
        )));

        let region = view_aabb_from_tactical(&client.tactical_view);
        let position = generals_game_domain::primitives::Coord3D::new(
            (region.lo[0] + region.hi[0]) * 0.5,
            (region.lo[1] + region.hi[1]) * 0.5,
            0.0,
        );
        // Insertion is deliberately reverse-sorted: the legacy registry
        // enumeration consumed by the schedule is ObjectID order, not admission order.
        register_schedule_object(&owner, 942_012, 952_012, position);
        register_schedule_object(&owner, 942_011, 952_011, position);
        let outside =
            generals_game_domain::primitives::Coord3D::new(position.x, position.y, SAFE_Z + 1.0);
        register_schedule_object(&owner, 942_013, 952_013, outside);
        // A same-coordinate foreign object with a lower ID is the ambient decoy.
        register_schedule_object(&foreign, 1, 953_001, position);

        let owner_port =
            gamelogic::helpers::ClientVisualHandle::new(Arc::clone(&owner)).object_draw_port();
        assert!(owner_port.has_objects());
        assert_eq!(owner_port.drawable_candidates_in_object_order().len(), 3);

        assert!(
            region.contains([position.x, position.y, position.z]),
            "fixture position must be inside the tactical view region: {region:?}"
        );
        assert!(!client.tactical_view.is_time_frozen());
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            client.run_dual_world_cpu_phases();
        });
        assert_eq!(client.draw_schedule.drawn, [952_011, 952_012]);
        assert_eq!(client.draw_schedule.sync_time_ms, W3D_FRAME_LENGTH_MS);
        client.run_dual_world_cpu_phases();
        assert!(client.draw_schedule.drawn.is_empty());
        assert_eq!(client.draw_schedule.sync_time_ms, W3D_FRAME_LENGTH_MS);

        owner
            .session_flags()
            .game_paused
            .store(true, std::sync::atomic::Ordering::Relaxed);
        foreign
            .session_flags()
            .game_paused
            .store(false, std::sync::atomic::Ordering::Relaxed);
        client.set_frame(42);
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            client.run_dual_world_cpu_phases();
        });
        assert_eq!(
            client.draw_schedule.drawn,
            Vec::<u32>::new(),
            "pause in the bound world must freeze the client drawable update"
        );

        owner
            .session_flags()
            .game_paused
            .store(false, std::sync::atomic::Ordering::Relaxed);
        foreign
            .session_flags()
            .game_paused
            .store(true, std::sync::atomic::Ordering::Relaxed);
        client.run_dual_world_cpu_phases();
        assert!(client.draw_schedule.drawn.is_empty());
        assert_eq!(client.draw_schedule.sync_time_ms, W3D_FRAME_LENGTH_MS);
        client.set_frame(43);
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            client.run_dual_world_cpu_phases();
        });
        assert_eq!(
            client.draw_schedule.drawn,
            vec![952_011, 952_012],
            "foreign pause state must not freeze the receiving client's bound world"
        );

        set_script_freeze(&owner, false, true);
        set_script_freeze(&foreign, false, false);
        client.set_frame(44);
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            client.run_dual_world_cpu_phases();
        });
        assert_eq!(
            client.draw_schedule.drawn,
            Vec::<u32>::new(),
            "script freeze in the bound world must freeze the client drawable update"
        );

        set_script_freeze(&owner, false, false);
        set_script_freeze(&foreign, false, true);
        client.set_frame(45);
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            client.run_dual_world_cpu_phases();
        });
        assert_eq!(
            client.draw_schedule.drawn,
            vec![952_011, 952_012],
            "foreign script freeze must not freeze the receiving client's bound world"
        );

        set_script_freeze(&owner, true, false);
        set_script_freeze(&foreign, false, false);
        client.set_frame(46);
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            client.run_dual_world_cpu_phases();
        });
        assert_eq!(
            client.draw_schedule.drawn,
            Vec::<u32>::new(),
            "debug freeze in the bound world must freeze the client drawable update"
        );

        set_script_freeze(&owner, false, false);
        set_script_freeze(&foreign, true, false);
        client.set_frame(47);
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            client.run_dual_world_cpu_phases();
        });
        assert_eq!(
            client.draw_schedule.drawn,
            vec![952_011, 952_012],
            "foreign debug freeze must not freeze the receiving client's bound world"
        );
        assert_eq!(client.draw_schedule.sync_time_ms, 4 * W3D_FRAME_LENGTH_MS);
    }
}
