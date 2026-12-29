use super::*;

#[test]
fn receiving_publication_reuses_rider_rules_without_freezing_the_live_roster() {
    use super::super::super::*;
    use crate::game_logic::Player;
    use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};
    use glam::Vec3;

    const OBJECTS: &str = r#"
Object MemoBike
 KindOf = SELECTABLE VEHICLE
 Locomotor = SET_NORMAL CombatBikeGroundLocomotor CombatBikeCliffLocomotor
 Behavior = RiderChangeContain RiderModule
  Slots = 1
  AllowInsideKindOf = INFANTRY
  Rider2 = MemoRifle RIDER2 WEAPON_RIDER2 STATUS_RIDER2 MemoCommands SET_NORMAL
  ScuttleDelay = 1500
  ScuttleStatus = TOPPLED
 End
End
Object MemoBlockedBike
 KindOf = SELECTABLE VEHICLE
 Locomotor = SET_NORMAL CombatBikeGroundLocomotor CombatBikeCliffLocomotor
 Behavior = RiderChangeContain RiderModule
  Slots = 1
  AllowInsideKindOf = INFANTRY
  Rider2 = MemoBlockedEquivalent RIDER2 WEAPON_RIDER2 STATUS_RIDER2 MemoCommands SET_SLUGGISH
  Rider3 = MemoRifle RIDER3 WEAPON_RIDER3 STATUS_RIDER3 MemoCommands SET_NORMAL
  ScuttleDelay = 1500
  ScuttleStatus = TOPPLED
 End
End
Object MemoRifle
 KindOf = SELECTABLE INFANTRY
 TransportSlotCount = 1
End
ObjectReskin MemoAlternate MemoRifle
End
ObjectReskin MemoBlockedEquivalent MemoRifle
End
Object MemoUnrelated
 KindOf = SELECTABLE INFANTRY
 TransportSlotCount = 1
End
"#;

    fn receive() -> GameLogic {
        let mut world = GameLogic::new();
        world
            .admit_object_ini_sources([("rider-roster.ini".into(), OBJECTS.into())])
            .unwrap();
        world.add_player(Player::new(1, Team::GLA, "RiderOwner", true));
        world
    }

    fn spawn(world: &mut GameLogic, template: &str, x: f32) -> ObjectId {
        world
            .create_object_for_player_with_effects_checked(
                template,
                1,
                Vec3::new(x, 0.0, 12.0),
                None,
                &mut Default::default(),
            )
            .unwrap()
            .unwrap()
    }

    fn publish(world: &mut GameLogic) -> PresentationFrame {
        let mut receiving_order: Vec<_> = world.host_objects().registered_keys().copied().collect();
        receiving_order.sort_unstable();
        let frame =
            PresentationFrame::try_publish(world, 1, None, true)
                .unwrap();
        assert_eq!(
            frame.objects.iter().map(|row| row.id).collect::<Vec<_>>(),
            receiving_order
        );
        frame
    }

    fn riders(frame: &PresentationFrame, actor: ObjectId) -> &[String] {
        &frame
            .objects
            .iter()
            .find(|row| row.id == actor)
            .unwrap()
            .transport.rider_change_allowed_templates
    }

    let mut world = receive();
    let mut peer = receive();
    let bike = spawn(&mut world, "MemoBike", 12.0);
    let hidden_bike = spawn(&mut world, "MemoBike", 24.0);
    let blocked_bike = spawn(&mut world, "MemoBlockedBike", 36.0);
    let peer_bike = spawn(&mut peer, "MemoBike", 12.0);
    assert_eq!(bike, peer_bike);
    world.host_object_mut(hidden_bike).unwrap().set_drawable_hidden(true);
    world.host_object_mut(blocked_bike).unwrap().set_drawable_hidden(true);

    let first = publish(&mut world);
    assert_eq!(riders(&first, bike), ["MemoRifle"]);
    assert_eq!(riders(&first, hidden_bike), ["MemoRifle"]);
    assert!(
        first.poses.direct_host_drawables.iter().all(|row| row.object.id != hidden_bike),
        "the hidden bike has a roster row without a resident Drawable"
    );

    let unchanged = PresentationFrame::try_publish_into(
        &mut world,
        1,
        None,
        true,
        Default::default(),
        Some(&first),
    )
    .unwrap();
    for id in [bike, hidden_bike] {
        let previous = first.objects.by_id(id).unwrap();
        assert!(unchanged.objects.by_id(id).unwrap().shares_payload_with(previous));
    }

    let rider = spawn(&mut world, "MemoAlternate", 48.0);
    spawn(&mut peer, "MemoUnrelated", 48.0);
    assert_eq!(riders(&first, bike), ["MemoRifle"]);

    let current = PresentationFrame::try_publish_into(
        &mut world,
        1,
        None,
        true,
        Default::default(),
        Some(&unchanged),
    )
    .unwrap();
    assert_eq!(current.objects, publish(&mut world).objects);
    assert_eq!(current.frame, first.frame, "spawning a rider did not advance the clock");
    assert_eq!(riders(&current, bike), ["MemoRifle", "MemoAlternate"]);
    assert_eq!(riders(&current, hidden_bike), ["MemoRifle", "MemoAlternate"]);
    assert_eq!(
        riders(&current, blocked_bike),
        ["MemoRifle"],
        "the first equivalent row cannot authorize this alternate"
    );
    assert_eq!(riders(&publish(&mut peer), peer_bike), ["MemoRifle"]);
    assert_eq!(
        current
            .poses.direct_host_drawables
            .iter()
            .map(|row| row.object.id)
            .collect::<Vec<_>>(),
        [bike, rider],
    );

    let builder = SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&world).unwrap();
    let wire = generals_save::codec::encode(&saved).unwrap();
    let restored = decode_bincode_world_snapshot(&wire).unwrap();
    builder.restore_from_snapshot(&restored, &mut peer).unwrap();
    assert_eq!(riders(&publish(&mut peer), peer_bike), ["MemoRifle", "MemoAlternate"]);
}

#[test]
fn unit_render_input_world_matrix_applies_mesh_scale() {
    use super::super::super::*;
    use glam::Vec3;
    let mut u = UnitRenderInput {
        mesh_scale: 2.0,
        position: Vec3::new(10.0, 0.0, 20.0),
        ..unit_render_input_fixture()
    };
    let m = u.world_matrix();
    // Column-major: scale is on the diagonal of the upper 3x3 after T*R*S.
    let sx = m.x_axis.truncate().length();
    let sy = m.y_axis.truncate().length();
    let sz = m.z_axis.truncate().length();
    assert!((sx - 2.0).abs() < 1e-4 && (sy - 2.0).abs() < 1e-4 && (sz - 2.0).abs() < 1e-4);
    assert!((m.w_axis.x - 10.0).abs() < 1e-4 && (m.w_axis.z - 20.0).abs() < 1e-4);

    u.mesh_scale = 0.0; // C++ setInstanceScale accepts a collapsed zero scale.
    // W3DModelDraw::doDrawModule (W3DModelDraw.cpp:2022-2026) scales the
    // Drawable transform (Object * instance * Physics, Drawable.cpp) with
    // Matrix3D::Scale, which multiplies only the 3x3 (matrix3d.h:897-911):
    // a zero scale collapses the axes while the physics-local translation
    // stays whole. Factoring geometry may not replace that translation.
    u.physics_visual_local = Some(glam::Mat4::from_translation(glam::Vec3::new(5.0, 7.0, 9.0)));
    let m1 = u.world_matrix();
    assert!(m1.is_finite());
    assert_eq!(m1.x_axis.truncate(), glam::Vec3::ZERO);
    assert_eq!(m1.w_axis, m.w_axis + glam::Vec4::new(5.0, 7.0, 9.0, 0.0));
    let native_parent = u.world_matrix_without_geometry_scale();
    assert!(native_parent.is_finite());
    assert_eq!(
        native_parent.w_axis, m1.w_axis,
        "native geometry factoring preserves the original post-scale translation"
    );
    assert_eq!(native_parent.x_axis.truncate().length(), 1.0);
}

#[test]
fn aflame_bits_come_from_host_not_death_type_name() {
    use crate::game_logic::host_enum_table_residual::{aflame_model_bit, burned_model_bit};
    let flame = 1u128 << aflame_model_bit();
    let burn = 1u128 << burned_model_bit();
    let mut u = unit_render_input_fixture();
    u.conditions.model_condition_bits = flame;
    u.death_type_name.clear();
    u.conditions.destroyed = false;
    let bits = u.model_condition_bits_with_combat_flags();
    assert_ne!(
        bits & flame,
        0,
        "live AFLAME must survive empty death_type_name"
    );
    assert_eq!(bits & burn, 0, "death name must not invent BURNED");

    u.conditions.model_condition_bits = 0;
    u.death_type_name = "DEATH_BURNED".into();
    u.conditions.destroyed = true;
    let bits = u.model_condition_bits_with_combat_flags();
    assert_eq!(bits & flame, 0, "death type name must not stamp AFLAME");
}

#[test]
fn slow_death_flight_keeps_the_authored_exploded_pose_in_the_frozen_draw() {
    use crate::game_logic::host_enum_table_residual::dying_model_bit;
    use crate::game_logic::native_die_definition::SlowDeathFlight;
    use crate::game_logic::{AIState, GameLogic, Team};

    const BLAST_ACTOR: &str = r#"
Object BlastActor
 KindOf = INFANTRY
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 100
  InitialHealth = 100
 End
 Draw = W3DModelDraw ModuleTag_Draw
  DefaultConditionState
   Model = Blast_SKN
  End
  ConditionState = DYING
   Animation = Blast_SKL.Blast_Death
  End
  ConditionState = DYING EXPLODED_FLAILING
   Animation = Blast_SKL.Blast_Flail
  End
  ConditionState = DYING EXPLODED_BOUNCING
   Animation = Blast_SKL.Blast_Bounce
  End
 End
End
"#;
    let mut logic = GameLogic::new();
    logic
        .admit_object_ini_sources([("blast-object.ini".into(), BLAST_ACTOR.into())])
        .unwrap();
    let id = logic
        .create_object("BlastActor", Team::GLA, glam::Vec3::ZERO)
        .unwrap();
    let object = logic.host_object_mut(id).unwrap();
    object.active_body_ledger.health.current = 0.0;
    object.status.effectively_dead = true;
    object.restore_ai_state(AIState::Dead);
    object.model_condition_bits |= 1u128 << dying_model_bit();

    for (phase, clip) in [
        (SlowDeathFlight::Flailing, "blast_skl.blast_flail"),
        (SlowDeathFlight::Bouncing, "blast_skl.blast_bounce"),
    ] {
        phase.apply_model(logic.host_object_mut(id).unwrap());
        let frame =
            crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut logic, 0)
                .unwrap();
        let inputs = frame.unit_render_inputs();
        let input = inputs
            .iter()
            .find(|row| row.id == id)
            .expect("corpse is present");
        assert_eq!(input.draw_models[0].animations[0].name, clip);
    }
}

#[test]
fn shock_tumble_keeps_the_completed_infantry_transform_in_the_draw() {
    use crate::game_logic::{GameLogic, Team};
    let mut logic = GameLogic::new();
    logic.admit_object_ini_sources([("tumble.ini".into(), r#"
Object TumblingInfantry
 KindOf = INFANTRY
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 100
  InitialHealth = 100
 End
 Draw = W3DModelDraw ModuleTag_Draw
  DefaultConditionState
   Model = Trooper_SKN
  End
 End
End
"#.into())]).unwrap();
    let id = logic.create_object("TumblingInfantry", Team::GLA, glam::Vec3::ZERO).unwrap();
    let pose = glam::Mat4::from_rotation_y(0.4) * glam::Mat4::from_rotation_x(0.7);
    assert!(logic.set_registered_object_transform(id, pose));
    let frame = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(logic.set_registered_object_transform(id, glam::Mat4::IDENTITY));
    let input = frame.unit_render_inputs().into_iter().find(|row| row.id == id).unwrap();
    assert!(input.world_matrix_with_mesh_scale(1.).abs_diff_eq(pose, 1e-6));
}

#[test]
fn shock_and_airborne_motion_never_invent_death_poses() {
    use crate::game_logic::host_enum_table_residual::{
        exploded_bouncing_model_bit, exploded_flailing_model_bit, splatted_model_bit,
        stunned_flailing_model_bit, stunned_model_bit,
    };
    let flail = 1u128 << exploded_flailing_model_bit();
    let bounce = 1u128 << exploded_bouncing_model_bit();
    let splat = 1u128 << splatted_model_bit();
    let stunned = 1u128 << stunned_model_bit();
    let airborne_stun = 1u128 << stunned_flailing_model_bit();
    let poses = flail | bounce | splat | stunned | airborne_stun;
    let mut input = unit_render_input_fixture();
    input.shock_was_airborne = true;
    input.shock_allow_bounce = true;
    assert_eq!(input.model_condition_bits_with_combat_flags() & poses, 0);

    // Object.cpp:1834 and PhysicsUpdate.cpp:768–769 swap the surviving
    // victim's stunned pose on first ground contact.
    input.conditions.shock_stun_frames = 3;
    assert_eq!(
        input.model_condition_bits_with_combat_flags() & poses,
        airborne_stun
    );
    input.conditions.shock_grounded_once = true;
    assert_eq!(input.model_condition_bits_with_combat_flags() & poses, stunned);

    // An unrelated death after landing is not a fall kill. An explicit
    // SPLATTED from the physics damage callback must still pass through.
    input.conditions.shock_stun_frames = 0;
    input.conditions.destroyed = true;
    assert_eq!(input.model_condition_bits_with_combat_flags() & poses, 0);
    input.conditions.model_condition_bits |= splat;
    assert_eq!(input.model_condition_bits_with_combat_flags() & poses, splat);
}

#[test]
fn jet_afterburner_bits_survive_presentation_and_exhaust_not_invented() {
    use crate::game_logic::host_enum_table_residual::{
        jetafterburner_model_bit, jetexhaust_model_bit,
    };
    use crate::presentation_frame::PresentationObjectType;
    let ab = 1u128 << jetafterburner_model_bit();
    let ex = 1u128 << jetexhaust_model_bit();
    let mut u = unit_render_input_fixture();
    u.conditions.object_type = PresentationObjectType::Aircraft;
    u.conditions.model_condition_bits = ab;
    u.conditions.moving = true;
    u.conditions.airborne_target = true;
    u.velocity = glam::Vec3::new(5.0, 0.0, 0.0);
    u.conditions.jet_slow_death_active = false;
    let bits = u.model_condition_bits_with_combat_flags();
    assert_ne!(bits & ab, 0, "takeoff JETAFTERBURNER must not be wiped");
    assert_eq!(bits & ex, 0, "presentation must not invent JETEXHAUST");
    u.conditions.jet_slow_death_active = true;
    u.conditions.model_condition_bits = 0;
    let crash = u.model_condition_bits_with_combat_flags();
    assert_ne!(crash & ab, 0, "crash still stamps JETAFTERBURNER");
}

#[test]
fn topple_world_matrix_falls_along_crush_direction() {
    let mut u = unit_render_input_fixture();
    u.mesh_scale = 1.0;
    u.orientation = 0.0;
    u.conditions.topple_lean_radians = 0.4;
    u.topple_dir_x = 0.0;
    u.topple_dir_y = 1.0;
    let along_z = u.world_matrix();
    u.topple_dir_x = 1.0;
    u.topple_dir_y = 0.0;
    let along_x = u.world_matrix();
    assert!(
        (along_z.x_axis - along_x.x_axis).length() > 0.05
            || (along_z.z_axis - along_x.z_axis).length() > 0.05,
        "crush direction must change the fall axis"
    );
}

#[test]
fn collapse_lean_tilts_like_a_topple_without_toppled_art() {
    let mut u = unit_render_input_fixture();
    u.mesh_scale = 1.0;
    u.orientation = 0.0;
    let upright = u.world_matrix();
    let upright_bits = u.model_condition_bits_with_combat_flags();
    u.local_lean = [0.15, 0.0];
    let collapsing = u.world_matrix();
    assert!((collapsing.y_axis - upright.y_axis).length() > 0.1, "the sinking hall tilts");
    assert_eq!(u.model_condition_bits_with_combat_flags(), upright_bits, "no TOPPLED art");
    u.local_lean = [0.0, 0.0];
    u.conditions.topple_lean_radians = 0.15;
    u.topple_dir_x = 1.0;
    u.topple_dir_y = 0.0;
    assert!((u.world_matrix().y_axis - collapsing.y_axis).length() < 1e-5, "same axes as a topple");
}

fn renderable_fixture() -> RenderableObject {
    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("DrawSubject");
    template.add_kind_of(KindOf::Vehicle);
    template.set_health(100.0);
    logic.definitions.templates.insert(template.name.clone(), template);
    let id = logic
        .create_object("DrawSubject", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    frame.objects.by_id(id).unwrap().clone()
}

fn unit_render_input_fixture() -> UnitRenderInput {
    UnitRenderInput::from_renderable(&renderable_fixture())
}

#[test]
fn frozen_draw_keeps_the_selected_weapon_and_environment_across_later_edits() {
    use crate::game_logic::host_enum_table_residual::{
        night_model_bit, snow_model_bit, using_weapon_a_model_bit, using_weapon_c_model_bit,
    };

    let mut row = renderable_fixture();
    row.weapon.attacking = true;
    row.weapon.is_firing_weapon = true;
    row.weapon.active_weapon_slot = 2;
    let first = UnitRenderInput::from_renderable_with_environment(None, &row, true, false, 7);

    row.weapon.active_weapon_slot = 0;
    let second = UnitRenderInput::from_renderable_with_environment(None, &row, false, true, 8);
    let snow = 1u128 << snow_model_bit();
    let night = 1u128 << night_model_bit();
    let primary = 1u128 << using_weapon_a_model_bit();
    let tertiary = 1u128 << using_weapon_c_model_bit();
    let mask = primary | tertiary | snow | night;
    assert_eq!(
        first.model_condition_bits_with_combat_flags() & mask,
        tertiary | snow
    );
    assert_eq!(
        second.model_condition_bits_with_combat_flags() & mask,
        primary | night
    );
    assert_eq!(
        (first.conditions.logic_frame, second.conditions.logic_frame),
        (7, 8)
    );
}
