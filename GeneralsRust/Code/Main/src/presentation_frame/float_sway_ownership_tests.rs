//! Production frame/input regression for FloatUpdate instance ownership.
use super::*;
use generals_sim::object::float_update::FloatUpdateState;
use crate::game_logic::{GameLogic, Object, ObjectId, Team, ThingTemplate};

fn boat_world(yaw: f32, pitch: f32) -> GameLogic {
    let mut world = GameLogic::new();
    let mut object = Object::new(ThingTemplate::new("FrozenBoat"), ObjectId(77), Team::USA);
    object.float_update = Some(FloatUpdateState {
        yaw,
        pitch,
        ..Default::default()
    });
    object.set_position(glam::Vec3::new(10.0, 3.0, 20.0));
    object.set_orientation(0.6);
    world.add_object(object);
    world
}

fn boat_input(frame: &PresentationFrame) -> UnitRenderInput {
    UnitRenderInput::from_renderable(
        frame
            .objects
            .iter()
            .find(|object| object.id == ObjectId(77))
            .unwrap(),
    )
}

/// C++ FloatUpdate.cpp:106-114 writes the sway into the Drawable's instance
/// matrix (keep its Z rotation, then Rotate_Y(yaw), Rotate_X(pitch)); the
/// Drawable transform is Object * instance (Drawable.cpp:2639-2647).
fn sway_instance(input: &UnitRenderInput) -> glam::Mat4 {
    crate::game_logic::host_float_update::rebuild_receiving_instance(
        glam::Mat4::IDENTITY,
        input.float_yaw,
        input.float_pitch,
    )
}

#[test]
fn frozen_sway_survives_same_id_other_world_freeze_and_reset() {
    let mut first = boat_world(0.3, -0.1);
    let frame = PresentationFrame::try_build_from_logic(&mut first, 1).unwrap();
    let input = boat_input(&frame);
    assert_eq!((input.float_yaw, input.float_pitch), (0.3, -0.1));
    let expected = input.world_matrix_with_drawable_instance(Some(sway_instance(&input)));
    let mut second = boat_world(-0.8, 0.2);
    let other_frame = PresentationFrame::try_build_from_logic(&mut second, 1).unwrap();
    let other_input = boat_input(&other_frame);
    assert_eq!((other_input.float_yaw, other_input.float_pitch), (-0.8, 0.2));
    assert_ne!(
        other_input.world_matrix_with_drawable_instance(Some(sway_instance(&other_input))),
        expected
    );
    assert_eq!(
        (input.float_yaw, input.float_pitch),
        (0.3, -0.1),
        "same-ID other-world freeze must not replace a completed input sway"
    );
    second.reset();
    assert_eq!(
        input.world_matrix_with_drawable_instance(Some(sway_instance(&input))),
        expected,
        "resetting another world must not clear a completed input sway"
    );
}

#[test]
fn frozen_sway_uses_cpp_heading_yaw_pitch_order() {
    let mut world = boat_world(0.3, -0.1);
    let frame = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
    let input = boat_input(&frame);
    let instance = sway_instance(&input);
    // In C++ Z-up space the instance is Ry(yaw) * Rx(pitch) after the kept
    // Z rotation (identity here). Analytic basis vectors distinguish the two
    // noncommuting rotations without reading globals.
    let basis = glam::Mat4::from_cols(glam::Vec4::X, glam::Vec4::Z, glam::Vec4::Y, glam::Vec4::W);
    let cpp = basis * instance * basis;
    let (sy, cy) = 0.3f32.sin_cos();
    let (sp, cp) = (-0.1f32).sin_cos();
    assert!(cpp.x_axis.truncate().abs_diff_eq(glam::Vec3::new(cy, 0.0, -sy), 1e-6));
    assert!(cpp.y_axis.truncate().abs_diff_eq(glam::Vec3::new(sy * sp, cp, cy * sp), 1e-6));
    // The heading is the Object transform, applied before the instance.
    let matrix = input.world_matrix_with_drawable_instance(Some(instance));
    let object = glam::Mat4::from_translation(input.position)
        * glam::Mat4::from_rotation_y(input.orientation);
    assert!(matrix.abs_diff_eq(object * instance, 1e-6));
    assert_eq!(matrix.w_axis.truncate(), input.position);
}

#[test]
fn zero_sway_and_serialized_frozen_pose_keep_defaults() {
    let mut world = boat_world(0.0, 0.0);
    let frame = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
    let input = boat_input(&frame);
    let expected = glam::Mat4::from_translation(input.position)
        * glam::Mat4::from_rotation_y(input.orientation);
    assert_eq!(input.world_matrix(), expected);
    let default_data = FloatUpdateState::default();
    assert!(
        !default_data.enabled,
        "C++ FloatUpdateModuleData ctor defaults disabled"
    );
    assert_eq!((default_data.yaw, default_data.pitch), (0.0, 0.0));
    let mut nonzero = boat_world(0.25, -0.15);
    let frame = PresentationFrame::try_build_from_logic(&mut nonzero, 1).unwrap();
    let input = boat_input(&frame);
    let object = frame
        .objects
        .iter()
        .find(|object| object.id == input.id)
        .unwrap();
    let bytes = serde_json::to_vec(object).unwrap();
    let restored: RenderableObject = serde_json::from_slice(&bytes).unwrap();
    let restored_input = UnitRenderInput::from_renderable(&restored);
    assert_eq!(restored_input.world_matrix(), input.world_matrix());
    assert_eq!((restored.float_yaw, restored.float_pitch), (0.25, -0.15));
}

#[cfg(feature = "game_client")]
#[test]
fn enhanced_floats_enabled_hulls_on_the_swell_and_classic_keeps_the_authored_sway() {
    let mut world = boat_world(0.3, -0.1);
    world.objects.get_mut(&ObjectId(77)).unwrap().float_update.as_mut().unwrap().enabled = true;
    let frame = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
    let mut input = boat_input(&frame);
    assert!(input.float_enabled, "presentation carries FloatUpdate m_enabled");
    let authored = Some(sway_instance(&input));
    let mut terrain = game_client::terrain::terrain_visual::TerrainVisualImpl::new();
    // Classic: no terrain, or terrain without surface detail, keeps C++.
    assert_eq!(input.enhanced_float_instance(authored, None, None), authored);
    terrain.set_surface_detail(false, false);
    assert_eq!(input.enhanced_float_instance(authored, Some(&terrain), None), authored);
    // Enhanced replaces the sine sway with the swell pose, keeping the
    // instance heading and leaving the object transform untouched.
    terrain.set_surface_detail(true, false);
    let enhanced = input.enhanced_float_instance(authored, Some(&terrain), None).unwrap();
    assert_ne!(Some(enhanced), authored);
    let pose = terrain.float_pose(input.position, input.orientation, input.selection_radius, 0.0).unwrap();
    assert!(enhanced.abs_diff_eq(pose.instance(0.0), 1e-6));
    // Disabled FloatUpdate (sway only, not snapped to water) stays authored.
    input.float_enabled = false;
    assert_eq!(input.enhanced_float_instance(authored, Some(&terrain), None), authored);
    // Old presentation snapshots without the field default to not afloat.
    let object = frame.objects.iter().find(|object| object.id == ObjectId(77)).unwrap();
    let mut json = serde_json::to_value(object).unwrap();
    json.as_object_mut().unwrap().remove("float_enabled");
    let restored: RenderableObject = serde_json::from_value(json).unwrap();
    assert!(!restored.float_enabled);
}

#[cfg(feature = "game_client")]
#[test]
fn enhanced_wrecks_bob_flood_list_and_settle_before_removal_and_classic_keeps_the_sway() {
    use game_client::terrain::water_buoyancy::{SINK_BOB_FRAMES, SINK_FLOOD_FRAMES};
    let mut world = boat_world(0.3, -0.1);
    {
        let wreck = world.objects.get_mut(&ObjectId(77)).unwrap();
        wreck.float_update.as_mut().unwrap().enabled = true;
        // An OCL wreck thrown into the water with an authored lifetime.
        wreck.lifetime_update = Some(generals_sim::object::lifetime::LifetimeTimer {
            expire_at_frame: 1 + 900,
            active: true,
        });
    }
    let frame = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
    let mut input = boat_input(&frame);
    assert_eq!(input.float_sink_until, Some(901));
    assert!(input.is_sinking_wreck());
    let authored = Some(sway_instance(&input));
    type Terrain = game_client::terrain::terrain_visual::TerrainVisualImpl;
    let at = |hulls: &mut SinkingHulls, input: &mut UnitRenderInput, terrain: Option<&Terrain>, f: u32| {
        input.logic_frame = f;
        hulls.instance(input, authored, terrain, None, glam::Vec3::ZERO)
    };

    // Classic: authored sway, no clock started, no air in the water.
    let mut terrain = game_client::terrain::terrain_visual::TerrainVisualImpl::new();
    let mut hulls = SinkingHulls::default();
    terrain.set_surface_detail(false, false);
    hulls.begin_draw();
    assert_eq!(at(&mut hulls, &mut input, Some(&terrain), 400), authored);
    assert_eq!(at(&mut hulls, &mut input, None, 400), authored);
    hulls.finish_draw(Some(&mut terrain));
    assert_eq!(hulls.tracked(), 0);
    assert_eq!(terrain.sink_ring_uniforms(), [[0.; 4]; 16]);

    // Enhanced: first rides the swell exactly like a live hull.
    terrain.set_surface_detail(true, false);
    let swell = input.enhanced_float_instance(authored, Some(&terrain), None);
    hulls.begin_draw();
    assert_eq!(at(&mut hulls, &mut input, Some(&terrain), 10), swell);
    hulls.finish_draw(Some(&mut terrain));
    assert_eq!(terrain.sink_ring_uniforms()[0][3], 0.0, "no air while bobbing");

    // Flooding: lists toward one end, goes lower, air rings at the surface.
    hulls.begin_draw();
    let mid = at(&mut hulls, &mut input, Some(&terrain), 10 + SINK_BOB_FRAMES + SINK_FLOOD_FRAMES / 2).unwrap();
    hulls.finish_draw(Some(&mut terrain));
    let rings = terrain.sink_ring_uniforms();
    assert!(rings[0][3] > 0.0 && rings[1][1] > 0.5, "{rings:?}");
    assert_eq!([rings[0][0], rings[0][1], rings[0][2]], input.position.to_array());
    let tip = mid.transform_point3(glam::Vec3::X * 10.0).y - mid.w_axis.y;
    assert!(tip.abs() > 1.0, "bow or stern dips: {tip}");

    // Settled well below the waterline before the lifetime removes it.
    hulls.begin_draw();
    let settled = at(&mut hulls, &mut input, Some(&terrain), 10 + SINK_BOB_FRAMES + SINK_FLOOD_FRAMES).unwrap();
    hulls.finish_draw(Some(&mut terrain));
    assert!(settled.w_axis.y < -4.0, "{settled:?}");
    assert!(10 + SINK_BOB_FRAMES + SINK_FLOOD_FRAMES < 901);
    // Same logic frame, same pose: independent of how often we draw.
    hulls.begin_draw();
    assert_eq!(at(&mut hulls, &mut input, Some(&terrain), 10 + SINK_BOB_FRAMES + SINK_FLOOD_FRAMES), Some(settled));
    hulls.finish_draw(Some(&mut terrain));

    // A short remaining life compresses the timeline: settled by removal.
    let mut short = input.clone();
    short.id = ObjectId(78);
    short.float_sink_until = Some(2000 + 120);
    let mut fresh = SinkingHulls::default();
    hulls.begin_draw();
    at(&mut fresh, &mut short, Some(&terrain), 2000);
    let near_end = at(&mut fresh, &mut short, Some(&terrain), 2000 + 105).unwrap();
    assert!(near_end.w_axis.y < -4.0, "{near_end:?}");

    // A live afloat hull keeps riding the swell.
    let mut live = input.clone();
    live.float_sink_until = None;
    live.destroyed = false;
    assert_eq!(at(&mut hulls, &mut live, Some(&terrain), 5000), swell);
    // Wrecks that stop drawing are forgotten.
    hulls.begin_draw();
    at(&mut hulls, &mut short, Some(&terrain), 5000);
    hulls.finish_draw(Some(&mut terrain));
    assert_eq!(hulls.tracked(), 1, "frame 5000 forgets the frame-460 wreck clock");
}
