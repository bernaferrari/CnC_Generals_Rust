use super::*;

#[test]
fn building_progress_does_not_move_the_drawable_or_override_the_builder_phase() {
    use crate::game_logic::host_enum_table_residual::{
        actively_being_constructed_model_bit, awaiting_construction_model_bit,
        partially_constructed_model_bit, preorder_model_bit,
    };

    let mut world = crate::game_logic::GameLogic::new();
    world.add_player(crate::game_logic::Player::new(
        0,
        crate::game_logic::Team::USA,
        "Owner",
        true,
    ));
    let source = r#"
Object ConstructionPose
  KindOf = STRUCTURE
  Geometry = BOX
  GeometryMajorRadius = 16
  GeometryMinorRadius = 16
  GeometryHeight = 40
  Body = ActiveBody Body
    MaxHealth = 200
    InitialHealth = 200
  End
  Draw = W3DModelDraw Shell
    DefaultConditionState
      Model = Shell
      Flags = ADJUST_HEIGHT_BY_CONSTRUCTION_PERCENT
    End
  End
  Draw = W3DModelDraw Scaffold
    DefaultConditionState
      Model = Scaffold
    End
  End
End
"#;
    world
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "construction-pose.ini".into(),
                source.into(),
            )])
            .unwrap(),
        )
        .unwrap();
    let position = Vec3::new(100.0, 50.0, 180.0);
    let id = world
        .create_object_for_player("ConstructionPose", 0, position)
        .unwrap();
    let site = world.host_object_mut(id).unwrap();
    site.status.under_construction = true;
    site.work.construction.percent = 0.0;
    site.set_under_construction_model_conditions(true);

    let frame =
        crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let snapshot = frame.objects.iter().find(|object| object.id == id).unwrap();
    assert_eq!(snapshot.position, position);
    assert_eq!(snapshot.visual.draw_models.len(), 2);
    let input = UnitRenderInput::from_renderable(snapshot);
    let base = input.world_matrix();
    assert_eq!(base.w_axis.truncate(), position);
    let bits = input.model_condition_bits_with_combat_flags();
    assert_ne!(bits & (1 << partially_constructed_model_bit()), 0);
    assert_ne!(bits & (1 << actively_being_constructed_model_bit()), 0);
    assert_eq!(bits & (1 << awaiting_construction_model_bit()), 0);
    assert_eq!(bits & (1 << preorder_model_bit()), 0);

    let mut building = base;
    let mut scaffold = base;
    input.draw_models[0].adjust_construction_height(&mut building, true, 0.0, 40.0);
    input.draw_models[1].adjust_construction_height(&mut scaffold, true, 0.0, 40.0);
    assert_eq!(building.w_axis.y, 10.0);
    assert_eq!(scaffold.w_axis.y, 50.0);
}

#[test]
fn source_object_instance_physics_scale_order_preserves_noncommuting_translation() {
    let mut world = crate::game_logic::GameLogic::new();
    let id = ObjectId(42);
    world.add_object(crate::game_logic::Object::new(
        crate::game_logic::ThingTemplate::new("InstanceOrder"),
        id,
        crate::game_logic::Team::USA,
    ));
    let frame =
        crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let mut input = UnitRenderInput::from_renderable(
        frame.objects.iter().find(|object| object.id == id).unwrap(),
    );
    input.position = Vec3::new(13., 14., 15.);
    input.orientation = 0.3;
    input.float_yaw = 0.4;
    input.float_pitch = 0.2;
    let instance =
        glam::Mat4::from_translation(Vec3::new(3., 4., 5.)) * glam::Mat4::from_rotation_z(0.6);
    let physics = glam::Mat4::from_translation(Vec3::Y * 2.) * glam::Mat4::from_rotation_x(0.2);
    input.physics_visual_local = Some(physics);
    let base = glam::Mat4::from_translation(input.position)
        * glam::Mat4::from_rotation_y(input.orientation);
    for scale in [0., 2.] {
        input.mesh_scale = scale;
        let expected = base * instance * physics * glam::Mat4::from_scale(Vec3::splat(scale));
        let actual = input.world_matrix_with_drawable_instance(Some(instance));
        assert!(
            actual
                .to_cols_array()
                .iter()
                .zip(expected.to_cols_array())
                .all(|(a, b)| (a - b).abs() < 1e-5)
        );
        let baked = input.world_matrix_without_geometry_scale_and_instance(Some(instance));
        assert_eq!(baked.w_axis, actual.w_axis);
        assert!(baked.x_axis.truncate().length() > 0.9);
    }
}
