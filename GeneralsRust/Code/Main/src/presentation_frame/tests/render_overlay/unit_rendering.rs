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
            .rider_change_allowed_templates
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
        first.direct_host_drawables.iter().all(|row| row.object.id != hidden_bike),
        "the hidden bike has a roster row without a resident Drawable"
    );

    let rider = spawn(&mut world, "MemoAlternate", 48.0);
    spawn(&mut peer, "MemoUnrelated", 48.0);
    assert_eq!(riders(&first, bike), ["MemoRifle"]);

    let current = publish(&mut world);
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
            .direct_host_drawables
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
        receiving_draw_models: None,
        id: ObjectId(1),
        template_name: "T".into(),
        model_key: "M".into(),
        physics_visual_local: None,
        object_pose: None,
        #[cfg(feature = "game_client")]
        specialized_draw: None,
        draw_models: Default::default(),
        draw_playback_identity: None,
        #[cfg(feature = "game_client")]
        native_emp_update: false,
        draw_animation_completion_targets: Vec::new(),
        projectile_clip_statuses: [None; 3],
        mesh_scale: 2.0,
        team: Team::USA,
        team_color: [1.0, 1.0, 1.0, 1.0],
        position: Vec3::new(10.0, 0.0, 20.0),
        orientation: 0.0,
        float_yaw: 0.0,
        float_pitch: 0.0,
        float_enabled: false,
        rests_on_ground: false,
        float_sink_since: None,
        float_sink_until: None,
        topple_lean_radians: 0.0,
        ash: 0.0,
        topple_dir_x: 1.0,
        topple_dir_y: 0.0,
        local_lean: [0.0, 0.0],
        shadows_enabled: true,
        shadow_type_bits: 0,
        shadow_size_x: 0.0,
        shadow_ground_y: 0.0,
        shadow: Default::default(),
        terrain_decal_type: 8,
        terrain_decal_size: 0.0,
        terrain_decal_opacity: 0.0,
        turret_angle_deg: 0.0,
        turret_pitch_deg: 0.0,
        alt_turret_angle_deg: 0.0,
        alt_turret_pitch_deg: 0.0,
        selected: false,
        selection_radius: 5.0,
        selection_flash_remaining: 0,
        selection_flash_color: None,

        model_condition_bits: 0,
        production_door_phase: 0,
        is_structure: false,
        is_unit: true,
        moving: false,
        attacking: false,
        is_firing_weapon: false,
        is_aiming_weapon: false,
        active_weapon_slot: 0,
        weapon_fire_status: 0,
        is_panicking: false,
        moving_backwards: false,
        weapon_set_player_upgrade: false,
        second_life: false,
        front_crushed: false,
        back_crushed: false,
        user_1: false,
        user_2: false,
        weapon_crate_upgrade: 0,
        armor_crate_upgrade: 0,
        enemy_near: false,
        armed: false,
        shock_was_airborne: false,
        shock_allow_bounce: false,
        shock_grounded_once: false,
        shock_stun_frames: 0,
        power_plant_rods_extended: false,
        power_plant_rods_done_frame: 0,
        jet_slow_death_active: false,
        anim_steer_turn: 0,
        body_damage_state: 0,
        poison_tinted: false,
        defector_flash: false,
        is_deployed: false,
        radar_active: false,
        radar_extend_complete: false,
        effectively_stealthed: false,
        under_construction: false,
        construction_percent: 0.0,
        max_height_above_position: 0.0,

        disguised: false,
        disguise_as_template: None,
        occupant_count: 0,
        ai_state_ordinal: 0,
        combat_cycle_rider: 0,
        contained_by: None,
        parachuting: false,
        using_ability: false,
        airborne_target: false,
        object_type: PresentationObjectType::Neutral,
        velocity: Vec3::ZERO,
        enhanced_models: false,
        veterancy: PresentationVeterancy::Rookie,
        over_water: false,
        cell_is_cliff: false,
        cell_is_underwater: false,
        disabled: false,
        parachute_open: false,
        world_is_snow: false,
        object_weather: 0,
        object_time: 0,
        world_is_night: false,

        captured: false,
        overcharge_enabled: false,
        death_type_name: String::new(),
        continuous_fire_level: 0,
        prone: false,
        jammed: false,
        destroyed: false,
        continuous_fire_coast_until_frame: 0,
        logic_frame: 0,
        is_surrendered: false,
        engine_bridged: false,
        fow_visibility: ObjectVisibility::FULLY_VISIBLE,
        presentation_opacity: 1.0,
        second_material_pass_opacity: 0.0,
        status_tint: [0.0; 3],
        stored_supplies: 0,
        drawable_supply_boxes: 0,
        drawable_supply_max_boxes: 0,
        dock_kind: crate::game_logic::DockKind::None,
        drawable_shroud: PresentationDrawableShroudFacts::default(),
        sub_object_visibility: Default::default(),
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
    u.model_condition_bits = flame;
    u.death_type_name.clear();
    u.destroyed = false;
    let bits = u.model_condition_bits_with_combat_flags();
    assert_ne!(
        bits & flame,
        0,
        "live AFLAME must survive empty death_type_name"
    );
    assert_eq!(bits & burn, 0, "death name must not invent BURNED");

    u.model_condition_bits = 0;
    u.death_type_name = "DEATH_BURNED".into();
    u.destroyed = true;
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
    object.health.current = 0.0;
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
    input.shock_stun_frames = 3;
    assert_eq!(
        input.model_condition_bits_with_combat_flags() & poses,
        airborne_stun
    );
    input.shock_grounded_once = true;
    assert_eq!(input.model_condition_bits_with_combat_flags() & poses, stunned);

    // An unrelated death after landing is not a fall kill. An explicit
    // SPLATTED from the physics damage callback must still pass through.
    input.shock_stun_frames = 0;
    input.destroyed = true;
    assert_eq!(input.model_condition_bits_with_combat_flags() & poses, 0);
    input.model_condition_bits |= splat;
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
    u.object_type = PresentationObjectType::Aircraft;
    u.model_condition_bits = ab;
    u.moving = true;
    u.airborne_target = true;
    u.velocity = glam::Vec3::new(5.0, 0.0, 0.0);
    u.jet_slow_death_active = false;
    let bits = u.model_condition_bits_with_combat_flags();
    assert_ne!(bits & ab, 0, "takeoff JETAFTERBURNER must not be wiped");
    assert_eq!(bits & ex, 0, "presentation must not invent JETEXHAUST");
    u.jet_slow_death_active = true;
    u.model_condition_bits = 0;
    let crash = u.model_condition_bits_with_combat_flags();
    assert_ne!(crash & ab, 0, "crash still stamps JETAFTERBURNER");
}

#[test]
fn topple_world_matrix_falls_along_crush_direction() {
    let mut u = unit_render_input_fixture();
    u.mesh_scale = 1.0;
    u.orientation = 0.0;
    u.topple_lean_radians = 0.4;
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
    u.topple_lean_radians = 0.15;
    u.topple_dir_x = 1.0;
    u.topple_dir_y = 0.0;
    assert!((u.world_matrix().y_axis - collapsing.y_axis).length() < 1e-5, "same axes as a topple");
}

fn unit_render_input_fixture() -> UnitRenderInput {
    UnitRenderInput {
        receiving_draw_models: None,
        id: ObjectId(1),
        template_name: "T".into(),
        model_key: "M".into(),
        physics_visual_local: None,
        object_pose: None,
        #[cfg(feature = "game_client")]
        specialized_draw: None,
        draw_models: Default::default(),
        draw_playback_identity: None,
        #[cfg(feature = "game_client")]
        native_emp_update: false,
        draw_animation_completion_targets: Vec::new(),
        projectile_clip_statuses: [None; 3],
        mesh_scale: 1.0,
        team: Team::USA,
        team_color: [1.0, 1.0, 1.0, 1.0],
        position: glam::Vec3::ZERO,
        orientation: 0.0,
        float_yaw: 0.0,
        float_pitch: 0.0,
        float_enabled: false,
        rests_on_ground: false,
        float_sink_since: None,
        float_sink_until: None,
        topple_lean_radians: 0.0,
        ash: 0.0,
        topple_dir_x: 1.0,
        topple_dir_y: 0.0,
        local_lean: [0.0, 0.0],
        shadows_enabled: true,
        shadow_type_bits: 0,
        shadow_size_x: 0.0,
        shadow_ground_y: 0.0,
        shadow: Default::default(),
        terrain_decal_type: 8,
        terrain_decal_size: 0.0,
        terrain_decal_opacity: 0.0,
        turret_angle_deg: 0.0,
        turret_pitch_deg: 0.0,
        alt_turret_angle_deg: 0.0,
        alt_turret_pitch_deg: 0.0,
        selected: false,
        selection_radius: 5.0,
        selection_flash_remaining: 0,
        selection_flash_color: None,

        model_condition_bits: 0,
        production_door_phase: 0,
        is_structure: false,
        is_unit: true,
        moving: false,
        attacking: false,
        is_firing_weapon: false,
        is_aiming_weapon: false,
        active_weapon_slot: 0,
        weapon_fire_status: 0,
        is_panicking: false,
        moving_backwards: false,
        weapon_set_player_upgrade: false,
        second_life: false,
        front_crushed: false,
        back_crushed: false,
        user_1: false,
        user_2: false,
        weapon_crate_upgrade: 0,
        armor_crate_upgrade: 0,
        enemy_near: false,
        armed: false,
        shock_was_airborne: false,
        shock_allow_bounce: false,
        shock_grounded_once: false,
        shock_stun_frames: 0,
        power_plant_rods_extended: false,
        power_plant_rods_done_frame: 0,
        jet_slow_death_active: false,
        anim_steer_turn: 0,
        body_damage_state: 0,
        poison_tinted: false,
        defector_flash: false,
        is_deployed: false,
        radar_active: false,
        radar_extend_complete: false,
        effectively_stealthed: false,
        under_construction: false,
        construction_percent: 0.0,
        max_height_above_position: 0.0,

        disguised: false,
        disguise_as_template: None,
        occupant_count: 0,
        ai_state_ordinal: 0,
        combat_cycle_rider: 0,
        contained_by: None,
        parachuting: false,
        using_ability: false,
        airborne_target: false,
        object_type: PresentationObjectType::Neutral,
        velocity: glam::Vec3::ZERO,
        enhanced_models: false,
        veterancy: PresentationVeterancy::Rookie,
        over_water: false,
        cell_is_cliff: false,
        cell_is_underwater: false,
        disabled: false,
        parachute_open: false,
        world_is_snow: false,
        object_weather: 0,
        object_time: 0,
        world_is_night: false,
        captured: false,
        overcharge_enabled: false,
        death_type_name: String::new(),
        continuous_fire_level: 0,
        prone: false,
        jammed: false,
        destroyed: false,
        continuous_fire_coast_until_frame: 0,
        logic_frame: 0,
        is_surrendered: false,
        engine_bridged: false,
        fow_visibility: ObjectVisibility::FULLY_VISIBLE,
        presentation_opacity: 1.0,
        second_material_pass_opacity: 0.0,
        status_tint: [0.0; 3],
        stored_supplies: 0,
        drawable_supply_boxes: 0,
        drawable_supply_max_boxes: 0,
        dock_kind: crate::game_logic::DockKind::None,
        drawable_shroud: PresentationDrawableShroudFacts::default(),
        sub_object_visibility: Default::default(),
    }
}
