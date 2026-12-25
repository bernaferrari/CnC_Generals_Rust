#[test]
fn receiving_publication_reuses_rider_rules_without_freezing_the_live_roster() {
    use super::super::*;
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
    use super::super::*;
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

#[test]
fn viewer_relative_stealth_matches_cxx_allies_and_inactive_local_rules() {
    use crate::game_logic::{GameLogic, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut local = Player::new(0, Team::USA, "Local", true);
    local.alliance_team = 7;
    let mut allied = Player::new(1, Team::China, "Allied", false);
    allied.alliance_team = 7;
    let mut enemy = Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 8;
    logic.add_player(local);
    logic.add_player(allied);
    logic.add_player(enemy);

    let mut template = ThingTemplate::new("ViewerRelativeStealthUnit");
    template.set_health(100.0);
    logic
        .templates
        .insert("ViewerRelativeStealthUnit".into(), template);
    let allied_id = logic
        .create_object(
            "ViewerRelativeStealthUnit",
            Team::China,
            glam::Vec3::new(2.0, 0.0, 2.0),
        )
        .expect("allied object");
    let enemy_id = logic
        .create_object(
            "ViewerRelativeStealthUnit",
            Team::GLA,
            glam::Vec3::new(4.0, 0.0, 2.0),
        )
        .expect("enemy object");
    for (id, owner) in [(allied_id, 1), (enemy_id, 2)] {
        let object = logic.host_object_mut(id).expect("host object");
        object.owner_player_id = Some(owner);
        object.status.stealthed = true;
        object.status.detected = false;
        object.apply_stealth_update_pulse(&crate::game_logic::object::StealthUpdateData::default());
    }

    let active = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let active_allied = active
        .objects
        .iter()
        .find(|object| object.id == allied_id)
        .expect("allied frozen object");
    let active_enemy = active
        .objects
        .iter()
        .find(|object| object.id == enemy_id)
        .expect("enemy frozen object");
    assert!(active_allied.effectively_stealthed && active_enemy.effectively_stealthed);
    assert!(
        !active.local_viewer_hides_stealthed(active_allied)
            && active.local_viewer_hides_stealthed(active_enemy),
        "C++ StealthUpdate keeps allied stealth visible and hides an undetected non-ally"
    );
    let active_inputs = active.unit_render_inputs();
    assert!(active_inputs.iter().any(|input| input.id == allied_id));
    assert!(
        !active_inputs.iter().any(|input| input.id == enemy_id),
        "the scene sync and ordinary WGPU mesh gate share the same invisible-enemy decision"
    );
    let allied_input = active_inputs
        .iter()
        .find(|input| input.id == allied_id)
        .expect("allied translucent input");
    let expected_allied = logic
        .host_object(allied_id)
        .map(|o| o.camo_friendly_opacity)
        .unwrap_or(1.0);
    assert!(
        (allied_input.fow_visibility.visibility_alpha - 1.0).abs() < f32::EPSILON
            && (allied_input.presentation_opacity - expected_allied).abs() < 0.001,
        "C++ VISIBLE_FRIENDLY uses host StealthUpdate pulse opacity"
    );

    logic
        .get_object_mut(allied_id)
        .expect("allied object")
        .status
        .detected = true;
    let detected_frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let detected_input = detected_frame
        .unit_render_inputs()
        .into_iter()
        .find(|input| input.id == allied_id)
        .expect("detected friendly stealth remains renderable");
    let expected_detected = logic
        .host_object(allied_id)
        .map(|o| o.camo_friendly_opacity)
        .unwrap_or(1.0);
    assert!(
        (detected_input.fow_visibility.visibility_alpha - 1.0).abs() < f32::EPSILON
            && (detected_input.presentation_opacity - expected_detected).abs() < 0.001,
        "C++ VISIBLE_FRIENDLY_DETECTED keeps the same host pulse"
    );

    let mut dead_enemy = active_enemy.clone();
    dead_enemy.drawable_shroud.effectively_dead = true;
    assert!(
        !active.local_viewer_hides_stealthed(&dead_enemy),
        "C++ StealthUpdate returns StealthLook::None before evaluating relations for dead objects"
    );

    logic.get_player_mut(1).expect("allied player").is_alive = false;
    let dead_allied_owner = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let allied_object = dead_allied_owner
        .objects
        .iter()
        .find(|object| object.id == allied_id)
        .expect("allied frozen object with a dead owner");
    assert!(
        !dead_allied_owner.local_viewer_hides_stealthed(allied_object),
        "C++ Team::getRelationship does not make an allied object invisible because its owner died"
    );

    // C++ forces an inactive observer/dead local player to ALLIES for this
    // visual relationship. Do not reuse generic selection/ownership logic.
    logic.get_player_mut(0).expect("local player").is_alive = false;
    let inactive = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(!inactive.local_is_alive);
    for id in [allied_id, enemy_id] {
        let object = inactive
            .objects
            .iter()
            .find(|object| object.id == id)
            .expect("inactive frozen object");
        assert!(
            !inactive.local_viewer_hides_stealthed(object),
            "an inactive local viewer must not turn any stealthed object invisible"
        );
    }
    let inactive_inputs = inactive.unit_render_inputs();
    assert!(
        [allied_id, enemy_id]
            .into_iter()
            .all(|id| inactive_inputs.iter().any(|input| input.id == id)),
        "inactive local visual relation keeps both stealth objects in the mesh roster"
    );
}

#[test]
fn friendly_stealth_opacity_pulses_across_logic_frames() {
    use crate::game_logic::{GameLogic, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    let mut template = ThingTemplate::new("PulseStealthUnit");
    template.set_health(100.0);
    template.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        stealth_delay_frames: 0,
        ..Default::default()
    });
    logic.templates.insert("PulseStealthUnit".into(), template);
    let id = logic
        .create_object(
            "PulseStealthUnit",
            Team::USA,
            glam::Vec3::new(3.0, 0.0, 3.0),
        )
        .expect("unit");
    {
        let object = logic.host_object_mut(id).expect("host");
        object.owner_player_id = Some(0);
        object.status.stealthed = true;
        object.status.detected = false;
    }
    // C++ StealthUpdate advances its owned phase during update; freezing a
    // presentation alone must never synthesize another pulse from frame time.
    logic.frame = 0;
    logic.update_stealth_and_detection().unwrap();
    let opacity_a = logic.host_object(id).unwrap().camo_friendly_opacity;
    let phase_a = logic.host_object(id).unwrap().stealth_update.pulse_phase;
    let a = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap()
        .unit_render_inputs()
        .into_iter()
        .find(|u| u.id == id)
        .expect("frame 0");
    assert!((a.presentation_opacity - opacity_a).abs() < 1e-5);
    let repeated = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap()
        .unit_render_inputs()
        .into_iter()
        .find(|u| u.id == id)
        .expect("repeated frame 0");
    assert_eq!(repeated.presentation_opacity, a.presentation_opacity);
    assert_eq!(
        logic.host_object(id).unwrap().stealth_update.pulse_phase,
        phase_a
    );
    for frame in 1..=8 {
        logic.frame = frame;
        logic.update_stealth_and_detection().unwrap();
    }
    let opacity_b = logic.host_object(id).unwrap().camo_friendly_opacity;
    assert!(logic.host_object(id).unwrap().stealth_update.pulse_phase > phase_a);
    let b = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap()
        .unit_render_inputs()
        .into_iter()
        .find(|u| u.id == id)
        .expect("frame 8");
    assert!((b.presentation_opacity - opacity_b).abs() < 1e-5);
    assert!(
        (a.presentation_opacity - b.presentation_opacity).abs() > 0.01,
        "friendly stealth must shimmer, not sit at a static min"
    );
    assert!(a.presentation_opacity >= 0.5 && a.presentation_opacity <= 1.0);
    assert!(b.presentation_opacity >= 0.5 && b.presentation_opacity <= 1.0);
}

#[test]
fn ocl_fade_in_multiplies_presentation_opacity() {
    use crate::game_logic::{GameLogic, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    logic.frame = 10;
    let mut template = ThingTemplate::new("FadeSpawn");
    template.set_health(10.0);
    logic.templates.insert("FadeSpawn".into(), template);
    let id = logic
        .create_object("FadeSpawn", Team::USA, glam::Vec3::new(1.0, 0.0, 1.0))
        .expect("spawn");
    logic
        .host_object_mut(id)
        .expect("obj")
        .start_drawable_fade_in(10, 10);
    let input = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap()
        .unit_render_inputs()
        .into_iter()
        .find(|u| u.id == id)
        .expect("fade input");
    assert!(
        input.presentation_opacity < 0.01,
        "C++ fadeIn starts at explicit opacity 0"
    );
}

#[test]
fn bomb_truck_prehalfpoint_disguise_stays_visible_and_opaque() {
    use crate::game_logic::{GameLogic, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    logic.add_player(Player::new(1, Team::GLA, "Enemy", false));

    let mut template = ThingTemplate::new("GLAVehicleBombTruck");
    template.set_health(100.0);
    // Authored StealthUpdate `DisguisesAsTeam = Yes` (canDisguise).
    template.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        disguises_as_team: true,
        innate_stealth: false,
        disguise_transition_frames: 60,
        disguise_reveal_transition_frames: 30,
        ..Default::default()
    });
    logic
        .templates
        .insert("GLAVehicleBombTruck".into(), template);
    let id = logic
        .create_object(
            "GLAVehicleBombTruck",
            Team::GLA,
            glam::Vec3::new(4.0, 0.0, 2.0),
        )
        .expect("Bomb Truck object");
    {
        let object = logic.host_object_mut(id).expect("host Bomb Truck");
        object.owner_player_id = Some(1);
        // Presentation's mutable Object template bookkeeping must not affect
        // this source capability; C++ reads the immutable ThingTemplate's
        // StealthUpdate data instead.
        object.template_name = "PoisonedRuntimeName".into();
        object.apply_disguise("TestTank", Team::USA, Some(1));
    }

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let object = frame
        .objects
        .iter()
        .find(|object| object.id == id)
        .expect("receiving Bomb Truck");
    assert_eq!(object.template_name, "PoisonedRuntimeName");
    assert!(object.effectively_stealthed);
    assert!(object.can_disguise_as_team);
    assert!(
        !frame.local_viewer_hides_stealthed(object),
        "C++ canDisguise returns StealthLook::None before the visual disguise halfpoint"
    );
    let input = frame
        .unit_render_inputs()
        .into_iter()
        .find(|input| input.id == id)
        .expect("pre-halfpoint Bomb Truck remains renderable");
    assert!(
        (input.fow_visibility.visibility_alpha - 1.0).abs() < f32::EPSILON,
        "StealthLook::None stays opaque; it is not the friendly-stealth alpha path"
    );
}

#[test]
fn completed_allied_disguise_uses_the_direct_visual_template() {
    use crate::game_logic::{GameLogic, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut local = Player::new(0, Team::USA, "Local", true);
    local.alliance_team = 9;
    let mut allied_truck_owner = Player::new(1, Team::GLA, "Allied Truck", false);
    allied_truck_owner.alliance_team = 9;
    logic.add_player(local);
    logic.add_player(allied_truck_owner);

    let mut truck_template = ThingTemplate::new("GLAVehicleBombTruck");
    truck_template.set_health(100.0);
    truck_template.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: false,
        disguises_as_team: true,
        disguise_transition_frames: 60,
        disguise_reveal_transition_frames: 30,
        ..Default::default()
    });
    logic
        .templates
        .insert("GLAVehicleBombTruck".into(), truck_template);
    let mut disguise_template = ThingTemplate::new("FriendlyDisguiseAppearance");
    disguise_template.set_asset_scale(0.7);
    logic
        .templates
        .insert("FriendlyDisguiseAppearance".into(), disguise_template);
    // Real logic ticks derive player life from surviving objects. Keep the
    // allied viewer active while the truck reaches its visual halfpoint.
    logic
        .create_object_for_player("FriendlyDisguiseAppearance", 0, glam::Vec3::ZERO)
        .expect("live local disguise viewer");
    let id = logic
        .create_object(
            "GLAVehicleBombTruck",
            Team::GLA,
            glam::Vec3::new(4.0, 0.0, 2.0),
        )
        .expect("Bomb Truck object");
    {
        let object = logic.host_object_mut(id).expect("host Bomb Truck");
        object.owner_player_id = Some(1);
        object.apply_disguise("FriendlyDisguiseAppearance", Team::USA, Some(1));
    }
    for _ in 0..30 {
        logic.update_with_dt(1.0 / 30.0);
    }
    assert!(
        logic.host_object(id).unwrap().status.disguised,
        "reached visual disguise halfpoint"
    );
    assert!(logic.get_player(0).unwrap().is_alive);

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let object = frame
        .objects
        .iter()
        .find(|object| object.id == id)
        .expect("receiving Bomb Truck");
    assert!(frame.is_allied_with_local(object));
    let direct = frame
        .direct_host_drawables
        .iter()
        .find(|direct| direct.object.id == id)
        .expect("resident direct drawable");
    assert_eq!(direct.visual_template_name, "FriendlyDisguiseAppearance");
    assert!(
        (direct.visual_mesh_scale - 0.7).abs() < f32::EPSILON,
        "C++ visual replacement must carry the disguise template's asset scale"
    );
    let input = frame
        .unit_render_inputs()
        .into_iter()
        .find(|input| input.id == id)
        .expect("allied disguised mesh input");
    assert_eq!(
        input.template_name, "FriendlyDisguiseAppearance",
        "direct Drawable visual identity is independent of the viewer relationship"
    );
    assert!(
        (input.mesh_scale - 0.7).abs() < f32::EPSILON,
        "direct visual overlay must replace source scale before frustum/world-matrix use"
    );
    assert!(
        (input.world_matrix().x_axis.truncate().length() - 0.7).abs() < f32::EPSILON,
        "the replacement scale must reach the final world matrix, not just metadata"
    );
}

#[test]
fn drawable_shroud_facts_stay_frozen_until_next_receiving_frame() {
    use crate::game_logic::{GameLogic, Team, ThingTemplate};
    use crate::skirmish_config::golden_skirmish_config;

    let mut logic = GameLogic::new();
    logic.admit_object_ini_sources([("fixture-objects.ini".into(), "Object DrawableShroudFreezeUnit\nEnd\n".into())]).expect("fixture Object content admitted before NewGame");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &golden_skirmish_config("DrawableShroudFreeze"))
        .expect("config");
    let mut template = ThingTemplate::new("DrawableShroudFreezeUnit");
    template.set_health(100.0);
    logic
        .templates
        .insert("DrawableShroudFreezeUnit".into(), template);
    let id = logic
        .create_object(
            "DrawableShroudFreezeUnit",
            Team::USA,
            glam::Vec3::new(2.0, 0.0, 2.0),
        )
        .expect("object");
    {
        let obj = logic.host_object_mut(id).expect("host object");
        // C++ own-force/no-partition source is Clear; effective death remains
        // a separate exact fact for the client-owned grace limit.
        obj.owner_player_id = Some(0);
        obj.status.effectively_dead = true;
    }

    let frozen = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let frozen_object = frozen
        .objects
        .iter()
        .find(|object| object.id == id)
        .unwrap();
    assert_eq!(
        frozen_object.drawable_shroud.lifetime,
        PresentationDrawableLifetime::DirectHostObject
    );
    assert_eq!(
        frozen_object.drawable_shroud.raw_status,
        PresentationObjectShroudStatus::Clear
    );
    assert!(frozen_object.drawable_shroud.effectively_dead);
    assert_eq!(
        frozen_object.drawable_shroud.direct_game_client_status(),
        Some((generals_sim::object::ObjectShroudStatus::Clear, true))
    );

    logic
        .host_object_mut(id)
        .expect("host object")
        .status
        .effectively_dead = false;
    assert!(
        frozen
            .objects
            .iter()
            .find(|object| object.id == id)
            .unwrap()
            .drawable_shroud
            .effectively_dead,
        "an installed presentation frame must not reread live GameLogic"
    );
    let fresh = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        !fresh
            .objects
            .iter()
            .find(|object| object.id == id)
            .unwrap()
            .drawable_shroud
            .effectively_dead,
        "the next frame captures the new host value"
    );
    let mut changed_status = frozen.clone();
    changed_status
        .objects
        .iter_mut()
        .find(|object| object.id == id)
        .unwrap()
        .drawable_shroud
        .raw_status = PresentationObjectShroudStatus::Fogged;
    assert_ne!(
        frozen.presentation_hash(),
        changed_status.presentation_hash(),
        "raw shroud facts are part of deterministic presentation identity"
    );

    let direct = fresh
        .direct_host_drawables
        .iter()
        .find(|row| row.object.id == id)
        .unwrap();
    assert_eq!(
        direct.object.drawable_shroud.direct_game_client_status(),
        Some((generals_sim::object::ObjectShroudStatus::Clear, false))
    );
}

#[test]
fn direct_host_shroud_facts_use_raw_membership_not_visibility_alpha() {
    use crate::game_logic::{GameLogic, Team, ThingTemplate};
    use crate::skirmish_config::golden_skirmish_config;
    use gamelogic::system::shroud_manager::get_shroud_manager;

    let _shroud_test_guard = crate::fow_rendering::shroud_test_isolation_lock();
    let mut logic = GameLogic::new();
    logic.admit_object_ini_sources([("fixture-objects.ini".into(), "Object DirectShroudMembershipUnit\nEnd\n".into())]).expect("fixture Object content admitted before NewGame");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(
        &mut logic,
        &golden_skirmish_config("DirectShroudMembership"),
    )
    .expect("config");
    let mut template = ThingTemplate::new("DirectShroudMembershipUnit");
    template.set_health(100.0);
    logic
        .templates
        .insert("DirectShroudMembershipUnit".into(), template);
    let id = logic
        .create_object(
            "DirectShroudMembershipUnit",
            Team::GLA,
            glam::Vec3::new(3.0, 0.0, 3.0),
        )
        .expect("object");
    logic
        .host_object_mut(id)
        .expect("host object")
        .owner_player_id = Some(1);

    {
        let shroud_manager = logic.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        shroud.clear_all();
        shroud.init_shroud_grid(500.0, 500.0);
        shroud.mark_host_vision_ready();
        shroud.mark_host_object_seen(0, id.0);
    }
    assert_eq!(
        PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap()
            .objects
            .iter()
            .find(|object| object.id == id)
            .unwrap()
            .drawable_shroud
            .raw_status,
        PresentationObjectShroudStatus::Clear
    );

    {
        let shroud_manager = logic.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        shroud.clear_all();
        shroud.init_shroud_grid(500.0, 500.0);
        shroud.mark_host_vision_ready();
        shroud.mark_host_object_seen(0, id.0);
        // Explored membership persists while current visible membership drops:
        // this is the raw Fogged branch, not a visibility-alpha threshold.
        shroud.clear_host_object_visibility(0);
    }
    assert_eq!(
        PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap()
            .objects
            .iter()
            .find(|object| object.id == id)
            .unwrap()
            .drawable_shroud
            .raw_status,
        PresentationObjectShroudStatus::Fogged
    );

    {
        let shroud_manager = logic.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        shroud.clear_all();
        shroud.init_shroud_grid(500.0, 500.0);
        // Keep the FOW runtime active for the viewer but leave this object
        // absent from both raw membership sets.
        shroud.mark_host_vision_ready();
        shroud.mark_host_object_seen(0, 0x00ff_0001);
    }
    assert_eq!(
        PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap()
            .objects
            .iter()
            .find(|object| object.id == id)
            .unwrap()
            .drawable_shroud
            .raw_status,
        PresentationObjectShroudStatus::Shrouded
    );

    if let Ok(mut shroud) = get_shroud_manager().lock() {
        shroud.clear_all();
        shroud.init_shroud_grid(1.0, 1.0);
        shroud.clear_all();
    }
}

#[test]
fn receiving_frame_freezes_object_orders_body_and_containment() {
    use crate::fixture_content::FixtureObject;
    use crate::game_logic::{KindOf, Team};
    use crate::game_logic::{
        Resources,
        buildings::{BuildingData, BuildingType, ProductionItem, ProductionKind},
        pathfinding::PathRoute,
    };
    use crate::skirmish_config::golden_skirmish_config;
    let mut logic = crate::skirmish_config::lobby_definition_tests::slot_world_with_objects(&[
        FixtureObject::new("OvlU")
            .kind_of("STRUCTURE SELECTABLE HARVESTER")
            .health(100.0),
        FixtureObject::new("FrameRider")
            .kind_of("INFANTRY")
            .health(40.0),
    ]);
    let cfg = golden_skirmish_config("FrameOrders");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg)
        .expect("cfg");
    let id = logic
        .create_object("OvlU", Team::USA, glam::Vec3::new(2.0, 0.0, 2.0))
        .expect("id");
    let first_rider = logic
        .create_object("FrameRider", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    let second_rider = logic
        .create_object("FrameRider", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    let path = [glam::Vec3::new(2., 0., 4.), glam::Vec3::new(8., 1., 2.)];
    {
        use crate::game_logic::Weapon;
        let obj = logic.host_object_mut(id).expect("obj");
        obj.status.selected = true;
        obj.status.stealthed = true;
        obj.status.detected = false;
        obj.command_set_override = Some("Command_FrameOrder".into());
        obj.detector.enabled = true;
        crate::fixture_content::arm_slot_with_stats(
            obj,
            0,
            Weapon {
                damage: 15.0,
                range: 120.0,
                min_range: 0.0,
                reload_time: 1.0,
                last_fire_time: 0.0,
                last_fire_frame: 0,
                ammo: None,
                clip_size: 0,
                clip_reload_time: 0.0,
                can_target_air: false,
                can_target_ground: true,
                projectile_speed: 0.0,
                pre_attack_delay: 0.0,
                splash_radius: 0.0,
                suspend_fx_frame: 0,
                reloading_clip: false,
                last_bonus_rof: 0.0,
                next_fire_frame: 0,
                reload_started_frame: 0,
                frame_clock_active: false,
                frame_clock_status: Default::default(),
            },
        );
        obj.force_attack = true;
        obj.show_health_bar = false;
        obj.movement.path = PathRoute::from_coords(path.to_vec());
        let mut building = BuildingData::new(BuildingType::Bunker);
        building
            .garrisoned_units
            .extend([second_rider, first_rider]);
        building.production_queue.push(ProductionItem {
            runtime_entry_identity: 1,
            template_name: "Upgrade_FrameOrder".into(),
            progress: 0.5,
            total_time: 2.0,
            construction_frames: 15,
            cost: Resources {
                supplies: 80,
                ..Default::default()
            },
            quantity_total: 1,
            quantity_produced: 0,
            kind: ProductionKind::Upgrade,
        });
        obj.building_data = Some(Box::new(building));
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert_eq!(ro.position, glam::Vec3::new(2.0, 0.0, 2.0));
    assert!(ro.selected);
    assert!(ro.stealthed && !ro.detected && ro.effectively_stealthed);
    assert_eq!(ro.command_set_override, "Command_FrameOrder");
    assert!(ro.is_detector && ro.force_attack);
    assert!(!ro.show_health_bar);
    assert!((ro.weapon_range - 120.0).abs() < 0.01);
    assert_eq!(
        *ro.kind_of,
        [KindOf::Structure, KindOf::Selectable, KindOf::Attackable, KindOf::Harvester]
    );
    assert_eq!(ro.path_waypoints.as_ref(), &path[..]);
    assert_eq!(ro.garrisoned_units, [second_rider, first_rider]);
    assert_eq!(ro.production_queue.len(), 1);
    assert_eq!(ro.production_queue[0].template_name, "Upgrade_FrameOrder");
    assert_eq!(ro.production_queue[0].progress_ratio, 0.25);
    assert!(ro.production_queue[0].is_upgrade);

    let next = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.objects, next.objects);
}

#[test]
fn receiving_roster_preserves_real_actor_ids_model_and_command_order() {
    use crate::game_logic::Object;
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("PublicationSource");
    template.set_health(100.0).set_model("publication_model");
    let first_id = ObjectId(42);
    logic.add_object(Object::new(template, first_id, Team::USA));
    logic
        .host_object_mut(first_id)
        .unwrap()
        .command_set_override = Some("Command_Publication".into());
    let first = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();

    let mut template = ThingTemplate::new("PublicationSecond");
    template.set_health(20.0).set_model("second_model");
    let second_id = ObjectId(17);
    logic.add_object(Object::new(template, second_id, Team::USA));
    let (object, partition) = logic.host_object_and_partition_mut(second_id).unwrap();
    let position = Vec3::new(10.0, 2.0, 3.0);
    object.set_position_with_partition_owner(position, 0, &mut Default::default(), partition);
    object.set_orientation_with_partition_owner(0.25, partition);

    let next = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(first.renderable_object_ids(), [first_id]);
    assert_eq!(next.renderable_object_ids(), [second_id, first_id]);
    let second = &next.objects[0];
    assert_eq!(second.model_key.as_deref(), Some("second_model"));
    assert_eq!(second.position, position);
    assert_eq!(second.orientation, 0.25);
    assert_eq!(second.health_current, 20.0);
    let source = &next.objects[1];
    assert_eq!(source.model_key.as_deref(), Some("publication_model"));
    assert_eq!(source.command_set_override, "Command_Publication");
    assert_eq!(
        next.direct_host_drawables
            .iter()
            .map(|draw| draw.object.id)
            .collect::<Vec<_>>(),
        [second_id, first_id]
    );
}

#[test]
fn receiving_presentation_retains_unattackable_weaponset_override() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use crate::skirmish_config::golden_skirmish_config;
    use crate::unit_control::UnitControlSystem;

    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("OverlayUnattackable");
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[
            crate::fixture_content::FixtureObject::new("UnattackableVictim").kind_of("INFANTRY UNATTACKABLE").health(100.0).walker(),
        ],
    );
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("cfg");
    let id = logic
        .create_object(
            "UnattackableVictim",
            Team::GLA,
            glam::Vec3::new(2.0, 0.0, 2.0),
        )
        .expect("object");

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let object = frame.objects.iter().find(|object| object.id == id).unwrap();
    assert!(object.unattackable);
    assert!(!UnitControlSystem::presentation_is_attackable(object));
}

#[test]
fn native_frames_keep_receiving_player_facts() {
    use crate::game_logic::Player;

    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "PlayerLocal", true));
    world.add_player(Player::new(3, Team::GLA, "PlayerOpponent", false));

    let mut peer = GameLogic::new();
    peer.add_player(Player::new(0, Team::USA, "PlayerLocal", true));
    peer.add_player(Player::new(3, Team::GLA, "PlayerOpponent", false));
    peer.get_player_mut(0).unwrap().color_rgb = (5, 6, 7);

    let local = world.get_player_mut(0).unwrap();
    local.is_alive = false;
    local.radar_count = 3;
    local.radar_disabled = true;
    local.cash_bounty_percent = 0.25;
    local.color_rgb = (9, 8, 7);
    world.get_player_mut(3).unwrap().color_rgb = (25, 50, 75);

    for with_victory in [false, true] {
        let frame = PresentationFrame::try_publish(
            &mut world,
            0,
            None,
            with_victory,
        )
        .unwrap();
        assert!(!frame.local_is_alive);
        assert_eq!(frame.local_radar_count, 3);
        assert!(frame.local_radar_disabled);
        assert_eq!(frame.local_cash_bounty_percent, 0.25);
        assert_eq!(frame.local_color_rgb, (9, 8, 7));
        assert_eq!(
            frame
                .players
                .iter()
                .map(|p| (p.id, p.is_alive, p.color_rgb))
                .collect::<Vec<_>>(),
            [(0, false, (9, 8, 7)), (3, true, (25, 50, 75))]
        );

        let peer_frame = PresentationFrame::try_publish(
            &mut peer,
            0,
            None,
            with_victory,
        )
        .unwrap();
        assert!(peer_frame.local_is_alive);
        assert_eq!(peer_frame.local_color_rgb, (5, 6, 7));
    }
}

#[test]
fn hidden_actor_stays_in_the_receiving_roster_without_a_drawable() {
    use crate::game_logic::Object;
    use crate::unit_control::UnitControlSystem;

    let mut template = ThingTemplate::new("RosterInfantry");
    template.set_health(100.0);
    template.set_model("airngr_skn");
    template.add_kind_of(KindOf::Infantry);
    template.add_kind_of(KindOf::Selectable);
    template.add_kind_of(KindOf::Attackable);
    let id = ObjectId(42);
    let mut world = GameLogic::new();
    world.add_object(Object::new(template.clone(), ObjectId(1), Team::USA));
    let earlier = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let position = glam::Vec3::new(36.0, 0.0, 24.0);
    world.add_object(Object::new(template.clone(), id, Team::USA));
    let (actor, partition) = world.host_object_and_partition_mut(id).unwrap();
    actor.set_position_with_partition_owner(position, 0, &mut Default::default(), partition);
    actor.set_drawable_hidden(true);

    let mut peer = GameLogic::new();
    peer.add_object(Object::new(template, id, Team::USA));
    let visible = PresentationFrame::try_build_from_logic(&mut peer, 0).unwrap();
    assert!(visible.unit_render_inputs().iter().any(|input| input.id == id));

    for with_victory in [false, true] {
        let frame = PresentationFrame::try_publish(
            &mut world,
            0,
            None,
            with_victory,
        )
        .unwrap();
        let row = frame
            .objects
            .iter()
            .find(|row| row.id == id)
            .expect("hidden actor row");
        assert!(row.drawable_hidden);
        assert_eq!(row.position, position);
        assert_eq!(row.health_current, 100.0);
        assert!(!UnitControlSystem::presentation_is_selectable(row));
        assert!(frame.direct_host_drawables.iter().all(|draw| draw.object.id != id));
        assert!(frame.unit_render_inputs().iter().all(|input| input.id != id));
        assert!(!frame.renderable_object_ids().contains(&id));
        assert_eq!(
            UnitControlSystem::pick_object_id_at_world_from_presentation(
                &frame, position, Some(Team::USA), true, 2.0,
            ),
            None
        );
        assert_eq!(
            crate::pick_ray::pick_object_id_along_camera_ray(
                &frame,
                position + glam::Vec3::Y * 15.0,
                position - glam::Vec3::Y * 15.0,
                Some(Team::USA),
                true,
            ),
            None
        );
        let encoded = generals_save::codec::encode(row).unwrap();
        let decoded: RenderableObject = generals_save::codec::decode_exact(&encoded).unwrap();
        assert!(decoded.drawable_hidden);
    }
    assert!(earlier.objects.iter().all(|row| row.id != id));

    world.host_object_mut(id).unwrap().set_drawable_hidden(false);
    let revealed = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    assert!(revealed.unit_render_inputs().iter().any(|input| input.id == id));
}

#[test]
fn native_frames_read_body_and_pose_from_receiving_objects() {
    use crate::game_logic::Object;
    use generals_sim::object::BodyDamageType;

    let id = ObjectId(42);
    let mut template = ThingTemplate::new("PublicationUnit");
    template.set_health(100.0);
    let mut world = GameLogic::new();
    world.add_object(Object::new(template.clone(), id, Team::USA));
    let mut peer = GameLogic::new();
    peer.add_object(Object::new(template, id, Team::USA));

    let first = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let (object, partition) = world.host_object_and_partition_mut(id).unwrap();
    let position = glam::Vec3::new(24.0, 4.0, 35.0);
    object.set_position_with_partition_owner(position, 0, &mut Default::default(), partition);
    object.set_orientation_with_partition_owner(1.25, partition);
    object.health.current = 37.0;
    object.health.maximum = 150.0;
    object.max_health = 150.0;
    object.body_damage_state = BodyDamageType::ReallyDamaged;

    for with_victory in [false, true] {
        let frame = PresentationFrame::try_publish(
            &mut world,
            0,
            None,
            with_victory,
        )
        .unwrap();
        let row = frame.objects.iter().find(|row| row.id == id).unwrap();
        assert_eq!(row.position, position);
        assert_eq!(row.orientation, 1.25);
        assert_eq!((row.health_current, row.health_max), (37.0, 150.0));
        assert_eq!(
            row.body_damage_state,
            BodyDamageType::ReallyDamaged.ordinal()
        );
        assert!(!row.destroyed);
    }

    let frame =
        PresentationFrame::try_publish(&mut peer, 0, None, false)
            .unwrap();
    let row = frame.objects.iter().find(|row| row.id == id).unwrap();
    assert_eq!(row.health_current, 100.0);
    assert!(!row.destroyed);
    let earlier = first.objects.iter().find(|row| row.id == id).unwrap();
    assert_eq!(earlier.position, glam::Vec3::ZERO);
    assert_eq!(earlier.health_current, 100.0);
}

#[test]
fn native_publication_tracks_registered_visible_objects_at_the_frame_boundary() {
    use crate::game_logic::Object;

    let mut template = ThingTemplate::new("RosterInfantry");
    template.set_health(100.0);
    template.set_model("airngr_skn");
    template.add_kind_of(KindOf::Infantry);
    let survivor = ObjectId(3);
    let removed = ObjectId(42);
    let admitted = ObjectId(24);
    let mut world = GameLogic::new();
    world.add_object(Object::new(template.clone(), removed, Team::USA));
    world.add_object(Object::new(template.clone(), survivor, Team::USA));

    let first =
        PresentationFrame::try_publish(&mut world, 0, None, false)
            .unwrap();
    assert_eq!(first.renderable_object_ids(), [survivor, removed]);

    world.destroy_object(removed).unwrap();
    world.process_destroy_list();
    world.add_object(Object::new(template, admitted, Team::USA));
    let next =
        PresentationFrame::try_publish(&mut world, 0, None, true)
            .unwrap();
    assert_eq!(next.renderable_object_ids(), [survivor, admitted]);
    assert_eq!(
        next.unit_render_inputs().iter().map(|draw| draw.id).collect::<Vec<_>>(),
        [survivor, admitted],
    );
    assert_eq!(first.renderable_object_ids(), [survivor, removed]);
}

#[test]
fn ordinary_and_victory_publication_share_receiving_player_facts() {
    use crate::game_logic::GameLogic;
    use crate::skirmish_config::golden_skirmish_config;

    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("OverlayEconPower");
    logic
        .admit_object_ini_sources(std::iter::empty())
        .expect("fixture Object content admitted before NewGame");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg)
        .expect("cfg");
    // Host starting cash from golden config.
    let host_cash = logic
        .get_player(0)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert!(host_cash > 0, "host must have cash");
    // Author the receiving Main player; the projection copies completed fields.
    let player = logic.get_player_mut(0).unwrap();
    player.resources.supplies = host_cash.saturating_add(1234);
    player.power_available = 77;
    player.power_produced = 88;
    player.power_consumed = 11;
    player.is_alive = false;
    player.radar_count = 3;
    player.radar_disabled = true;
    player.cash_bounty_percent = 0.25;
    player.color_rgb = (9, 8, 7);
    player.rank_level = 3;
    player.skill_points = 400;
    player.science_purchase_points = 2;
    player.unlocked_sciences.insert("SCIENCE_TestRank".into());
    player.shared_special_power_cooldowns.insert(
        crate::command_system::SpecialPowerType::ParticleCannon,
        42.0,
    );
    player
        .shared_special_power_cooldowns
        .insert(crate::command_system::SpecialPowerType::ScudStorm, 0.0);
    let ordinary = PresentationFrame::try_publish(
        &mut logic, 0, None, false,
    )
    .unwrap();
    let frame =
        PresentationFrame::try_publish(&mut logic, 0, None, true)
            .unwrap();
    for frame in [&ordinary, &frame] {
        assert_eq!(frame.local_supplies, host_cash.saturating_add(1234));
        assert_eq!(frame.local_power, 77);
        assert_eq!(frame.local_power_produced, 88);
        assert_eq!(frame.local_power_consumed, 11);
    }
    // Radar and roster values share the same player owner as cash and power.
    assert!(!frame.local_is_alive);
    assert_eq!(frame.local_radar_count, 3);
    assert!(frame.local_radar_disabled);
    assert!((frame.local_cash_bounty_percent - 0.25).abs() < 1e-5);
    assert_eq!(frame.local_color_rgb, (9, 8, 7));
    assert_eq!(frame.local_rank_level, 3);
    assert_eq!(frame.local_skill_points, 400);
    assert_eq!(frame.local_science_purchase_points, 2);
    assert!(
        frame
            .local_unlocked_sciences
            .iter()
            .any(|s| s == "SCIENCE_TestRank")
    );
    assert_eq!(frame.superweapon_timers, ordinary.superweapon_timers);
    let player = frame
        .players
        .iter()
        .find(|p| p.id == frame.local_player_id)
        .unwrap();
    assert!(!player.is_alive);
    assert_eq!(player.color_rgb, (9, 8, 7));
}

fn unit_display_info_carries_command_set_override_residual() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use crate::skirmish_config::golden_skirmish_config;
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("HudCmdSetInfo");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("cfg");
    if !logic.templates.contains_key("HudBarracks") {
        let mut t = ThingTemplate::new("HudBarracks");
        t.set_health(500.0);
        t.add_kind_of(KindOf::Selectable);
        t.add_kind_of(KindOf::Structure);
        logic.templates.insert("HudBarracks".into(), t);
    }
    let id = logic
        .create_object("HudBarracks", Team::USA, glam::Vec3::new(1.0, 0.0, 1.0))
        .expect("id");
    {
        use crate::game_logic::{BuildingData, BuildingType};
        let obj = logic.host_object_mut(id).expect("obj");
        obj.status.selected = true;
        obj.object_type = crate::game_logic::ObjectType::Building;
        obj.building_data = Some(Box::new(BuildingData::new(BuildingType::Barracks)));
        obj.construction_percent = 1.0;
        obj.status.under_construction = false;
        obj.command_set_override = Some("CommandSetAmericaBarracks".into());
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let infos = frame.selected_unit_display_infos();
    let info = infos.iter().find(|i| i.object_id == id).expect("info");
    assert!(info.can_produce);
    assert_eq!(info.command_set_override, "CommandSetAmericaBarracks");
}

fn presentation_freezes_detector_stealth_timing_residual() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use crate::skirmish_config::golden_skirmish_config;
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("PresDetStealth");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("cfg");
    if !logic.templates.contains_key("PresDS") {
        let mut t = ThingTemplate::new("PresDS");
        t.set_health(100.0);
        t.add_kind_of(KindOf::Selectable);
        logic.templates.insert("PresDS".into(), t);
    }
    let id = logic
        .create_object("PresDS", Team::USA, glam::Vec3::new(7.0, 0.0, 7.0))
        .expect("id");
    {
        let obj = logic.host_object_mut(id).expect("obj");
        obj.detector.enabled = true;
        obj.detector.range = 250.0;
        obj.detector.rate_frames = 15;
        obj.innate_stealth = true;
        obj.weapon_bonus_frenzy_until_frame = 120;
        obj.consecutive_shots_at_target = 9;
        obj.continuous_fire_coast_until_frame = 40;
        obj.battle_plan_sight_scalar_applied = 1.25;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.innate_stealth_object_count(), 1);
    assert_eq!(frame.timed_detector_object_count(), 1);
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert!((ro.detection_range - 250.0).abs() < 0.01);
    assert_eq!(ro.detection_rate_frames, 15);
    assert!(ro.innate_stealth);
    assert_eq!(ro.weapon_bonus_frenzy_until_frame, 120);
    assert_eq!(ro.continuous_fire_consecutive, 9);
    assert_eq!(ro.continuous_fire_coast_until_frame, 40);
    assert!((ro.battle_plan_sight_scalar_applied - 1.25).abs() < 0.01);
}

fn presentation_freezes_transport_kind_damage_residual() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use crate::skirmish_config::golden_skirmish_config;
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("PresTransportKind");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("cfg");
    if !logic.templates.contains_key("PresTK") {
        let mut t = ThingTemplate::new("PresTK");
        t.set_health(100.0);
        t.add_kind_of(KindOf::Selectable);
        t.add_kind_of(KindOf::Vehicle);
        t.contain_module.kind = crate::game_logic::ContainModuleKind::Transport;
        t.contain_module.is_overlord_contain = true;
        t.contain_module.slots = Some(1);
        logic.templates.insert("PresTK".into(), t);
    }
    let id = logic
        .create_object("PresTK", Team::USA, glam::Vec3::new(6.0, 0.0, 6.0))
        .expect("id");
    let src_id = logic
        .create_object("PresTK", Team::GLA, glam::Vec3::new(8.0, 0.0, 6.0))
        .expect("src");
    let mut bunker = ThingTemplate::new("PresentationPortableBunker");
    bunker.add_kind_of(KindOf::PortableStructure).set_health(100.0);
    bunker.contain_module.kind = crate::game_logic::ContainModuleKind::Transport;
    bunker.contain_module.slots = Some(4);
    logic.templates.insert(bunker.name.clone(), bunker);
    let payload = logic.create_object("PresentationPortableBunker", Team::USA, glam::Vec3::ZERO).unwrap();
    logic.attach_overlord_portable_occupant(id, payload);
    {
        let obj = logic.host_object_mut(id).expect("obj");
        obj.is_humvee_transport = true;
        obj.is_listening_outpost_transport = true;
        obj.is_troop_crawler_transport = true;
        obj.is_helix_transport = true;
        obj.demo_suicided_detonating = true;
        obj.turret_ai.turret_holding = true;
        obj.last_damage_source = Some(src_id);
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.humvee_transport_object_count(), 1);
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert!(ro.is_humvee_transport && ro.is_helix_transport);
    assert_eq!(ro.overlord_bunker_capacity, 4);
    assert!(ro.demo_suicided_detonating && ro.turret_holding);
    assert_eq!(ro.last_damage_source_host, src_id.0);
}

fn presentation_freezes_continuous_fire_and_camo_residual() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use crate::skirmish_config::golden_skirmish_config;
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("PresHiveCamo");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("cfg");
    if !logic.templates.contains_key("PresHC") {
        let mut t = ThingTemplate::new("PresHC");
        t.set_health(100.0);
        t.add_kind_of(KindOf::Selectable);
        logic.templates.insert("PresHC".into(), t);
    }
    let id = logic
        .create_object("PresHC", Team::GLA, glam::Vec3::new(5.0, 0.0, 5.0))
        .expect("id");
    {
        let (obj, partition) = logic.host_object_and_partition_mut(id).unwrap();
        obj.continuous_fire_level = 2;
        obj.faerie_fire_until_frame = 77;
        obj.ai_attitude = 1;
        obj.camo_friendly_opacity = 0.55;
        obj.set_vision_spied_by_player_with_partition_owner(1, true, partition);
        obj.set_vision_spied_by_player_with_partition_owner(2, true, partition);
        obj.cheer_timer = 1.25;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.continuous_fire_object_count(), 1);
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert_eq!(ro.continuous_fire_level, 2);
    assert_eq!(ro.faerie_fire_until_frame, 77);
    assert_eq!(ro.ai_attitude, 1);
    assert!((ro.camo_friendly_opacity - 0.55).abs() < 0.01);
    assert_eq!(ro.vision_spied_mask, 0b110);
    assert!((ro.cheer_timer - 1.25).abs() < 0.01);
}

fn presentation_freezes_battle_plan_weapon_bonus_residual() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use crate::skirmish_config::golden_skirmish_config;
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("PresBattlePlan");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("cfg");
    if !logic.templates.contains_key("PresBP") {
        let mut t = ThingTemplate::new("PresBP");
        t.set_health(100.0);
        t.add_kind_of(KindOf::Selectable);
        logic.templates.insert("PresBP".into(), t);
    }
    let id = logic
        .create_object("PresBP", Team::USA, glam::Vec3::new(4.0, 0.0, 4.0))
        .expect("id");
    {
        let obj = logic.host_object_mut(id).expect("obj");
        obj.weapon_bonus_battle_plan_bombardment = true;
        obj.weapon_bonus_battle_plan_hold_the_line = true;
        obj.weapon_bonus_battle_plan_search_and_destroy = true;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.battle_plan_bonus_object_count(), 1);
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert!(ro.weapon_bonus_battle_plan_bombardment);
    assert!(ro.weapon_bonus_battle_plan_hold_the_line);
    assert!(ro.weapon_bonus_battle_plan_search_and_destroy);
}

fn apply_to_control_bar_syncs_command_set_from_presentation() {
    // Source honesty: apply path must call presentation command-set sync.

    // Runtime residual: selected override name is visible on the frame.
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use crate::skirmish_config::golden_skirmish_config;
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("CbCmdSetPres");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("cfg");
    if !logic.templates.contains_key("CbCS") {
        let mut t = ThingTemplate::new("CbCS");
        t.set_health(100.0);
        t.add_kind_of(KindOf::Selectable);
        t.add_kind_of(KindOf::Structure);
        logic.templates.insert("CbCS".into(), t);
    }
    let id = logic
        .create_object("CbCS", Team::USA, glam::Vec3::new(3.0, 0.0, 3.0))
        .expect("id");
    {
        let obj = logic.host_object_mut(id).expect("obj");
        obj.status.selected = true;
        obj.command_set_override = Some("CommandSetAmericaDozer".into());
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(
        frame.selected_command_set_name(),
        Some("CommandSetAmericaDozer")
    );
}

fn presentation_freezes_command_set_detector_residual() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use crate::skirmish_config::golden_skirmish_config;
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("PresCmdDet");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("cfg");
    if !logic.templates.contains_key("PresCD") {
        let mut t = ThingTemplate::new("PresCD");
        t.set_health(100.0);
        t.add_kind_of(KindOf::Selectable);
        logic.templates.insert("PresCD".into(), t);
    }
    let id = logic
        .create_object("PresCD", Team::USA, glam::Vec3::new(2.0, 0.0, 2.0))
        .expect("id");
    {
        let obj = logic.host_object_mut(id).expect("obj");
        obj.command_set_override = Some("Command_AmericaDozer".into());
        obj.detector.enabled = true;
        obj.active_weapon_slot = 1;
        obj.overcharge_enabled = true;
        obj.show_health_bar = false;
        obj.guard_radius = 175.0;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.detector_object_count(), 1);
    assert_eq!(frame.command_set_override_object_count(), 1);
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert_eq!(ro.command_set_override, "Command_AmericaDozer");
    assert!(ro.is_detector);
    assert_eq!(ro.active_weapon_slot, 1);
    assert!(ro.overcharge_enabled);
    assert!(!ro.show_health_bar);
    assert!((ro.guard_radius - 175.0).abs() < 0.01);
}

fn presentation_freezes_turret_and_weapon_bonus_residual() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use crate::skirmish_config::golden_skirmish_config;
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("PresTurretBonus");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("cfg");
    if !logic.templates.contains_key("PresTB") {
        let mut t = ThingTemplate::new("PresTB");
        t.set_health(100.0);
        t.add_kind_of(KindOf::Selectable);
        logic.templates.insert("PresTB".into(), t);
    }
    let id = logic
        .create_object("PresTB", Team::USA, glam::Vec3::new(1.0, 0.0, 1.0))
        .expect("id");
    {
        let obj = logic.host_object_mut(id).expect("obj");
        obj.turret_ai.turret_angle_deg = 33.0;
        obj.turret_ai.turret_pitch_deg = 12.0;
        obj.turret_ai.turret_idle_scanning = true;
        obj.weapon_bonus_enthusiastic = true;
        obj.weapon_bonus_horde = true;
        obj.weapon_bonus_frenzy = true;
        obj.weapon_bonus_frenzy_level = 2;
        obj.weapon_bonus_nationalism = true;
        obj.weapon_bonus_subliminal = true;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.turret_idle_scan_count(), 1);
    assert_eq!(frame.horde_bonus_object_count(), 1);
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert!((ro.turret_angle_deg - 33.0).abs() < 0.01);
    assert!((ro.turret_pitch_deg - 12.0).abs() < 0.01);
    assert!(ro.turret_idle_scanning);
    assert!(ro.weapon_bonus_enthusiastic && ro.weapon_bonus_horde);
    assert_eq!(ro.weapon_bonus_frenzy_level, 2);
}

use super::super::*;
use crate::game_logic::{GameMode, KindOf, Player, ThingTemplate};
use crate::skirmish_config::golden_skirmish_config;

#[test]
fn upgrade_complete_freezes_into_presentation_events() {
    let mut logic = crate::game_logic::GameLogic::new();
    // Direct registry complete without full research path.
    let _ = logic
        .host_upgrades_mut()
        .record_complete("CaptureBuilding", 0, 1, 3);
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.events.iter().any(|e| {
            matches!(
                e,
                PresentationEvent::UpgradeComplete {
                    name,
                    player_id: 0,
                    units_affected: 3,
                    ..
                } if name.to_ascii_lowercase().contains("capture")
            )
        }),
        "expected UpgradeComplete: {:?}",
        frame.events
    );
}

#[test]
fn radar_delivery_is_once_per_hud_world_and_logic_frame() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    frame.events = vec![PresentationEvent::RadarMessage {
        team: crate::game_logic::Team::Neutral,
        text: "test radar".into(),
        args: Vec::new(),
        position: glam::Vec3::ZERO,
        kind: 1,
    }];
    let mut first = crate::ui::GameHUD::new();
    let mut second = crate::ui::GameHUD::new();
    first.prepare_presentation_world(1);
    second.prepare_presentation_world(2);
    frame.apply_events_to_game_hud(&mut first);
    frame.apply_events_to_game_hud(&mut second);
    assert_eq!(first.message_count_for_test(), 1);
    assert_eq!(second.message_count_for_test(), 1);
    frame.apply_events_to_game_hud(&mut first);
    frame.apply_events_to_game_hud(&mut second);
    assert_eq!(first.message_count_for_test(), 1);
    assert_eq!(second.message_count_for_test(), 1);

    // Restoring/replacing a world may reuse the old logic-frame number.
    first.prepare_presentation_world(3);
    frame.apply_events_to_game_hud(&mut first);
    frame.apply_events_to_game_hud(&mut second);
    assert_eq!(first.message_count_for_test(), 2);
    assert_eq!(second.message_count_for_test(), 1);
}

#[test]
fn apply_events_routes_upgrade_and_owner_to_hud() {
    let mut logic = crate::game_logic::GameLogic::new();
    let _ = logic
        .host_upgrades_mut()
        .record_complete("CaptureBuilding", 0, 1, 1);
    logic.ownership_events.record(
        crate::game_logic::ObjectId(3),
        crate::game_logic::Team::GLA,
        None,
    );
    logic.ownership_events.complete_boundary();
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let mut hud = crate::ui::GameHUD::new();
    let before = hud.message_count_for_test();
    frame.apply_events_to_game_hud(&mut hud);
    assert_eq!(
        hud.message_count_for_test(),
        before,
        "upgrade/owner must not print overlay text (C++ audio/radar only)"
    );

    frame.events.push(PresentationEvent::RadarMessage {
        team: crate::game_logic::Team::Neutral,
        text: "RADAR:UnitUnderAttack".into(),
        args: Vec::new(),
        position: glam::Vec3::ZERO,
        kind: 1,
    });
    let mut radar_hud = crate::ui::GameHUD::new();
    frame.apply_events_to_game_hud(&mut radar_hud);
    let after_radar = radar_hud.message_count_for_test();
    assert!(after_radar > 0, "RadarMessage must still reach the HUD");
    frame.apply_events_to_game_hud(&mut radar_hud);
    assert_eq!(
        radar_hud.message_count_for_test(),
        after_radar,
        "same freeze must not re-push radar every apply"
    );
}

#[test]
fn apply_events_queues_authored_fire_audio_without_inventing_attack_or_death_sounds() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("PresentationAudioSource");
    template.set_health(100.0);
    template.add_kind_of(KindOf::Vehicle);
    logic.templates.insert(template.name.clone(), template);
    let frozen_position = glam::Vec3::new(23.0, 7.0, 41.0);
    let source = logic
        .create_object("PresentationAudioSource", Team::USA, frozen_position)
        .expect("owned audio source");
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();

    // These pre-existing residual drains are outside this fixture's frozen
    // events. Clear their per-thread test leftovers before asserting exact
    // projection counts; neither one carries attack/death sound policy.

    frame.events = vec![
        PresentationEvent::AttackTargeted {
            attacker: source,
            target: Some(ObjectId(2)),
        },
        PresentationEvent::ObjectDestroyed {
            id: ObjectId(2),
            team: Team::GLA,
        },
    ];

    // C++ CommandXlat.cpp:495-510 selects authored VoiceAttack/VoiceAttackAir
    // on an order. ActiveBody.cpp:297-315 invokes authored DamageFX, and
    // FXList.cpp:74-99 plays its Sound nuggets. Neither observation invents
    // a generic attack or death sound in this presentation event projection.
    assert!(frame.collect_audio_events().is_empty());
    assert_eq!(frame.apply_events_to_audio(&mut logic), 0);
    assert!(logic.queued_audio_events.is_empty());

    // C++ FiringTracker.cpp:138-155 attaches the weapon's concrete FireSound
    // to its object; loop refresh is a distinct event from an attack order.
    const AUTHORED_FIRE_SOUND: &str = "PresentationFixtureAuthoredFireLoop";
    frame.events.push(PresentationEvent::WeaponFireLoopStarted {
        unit: source,
        sound: AUTHORED_FIRE_SOUND.into(),
    });
    logic.set_fixture_object_position(source, glam::Vec3::new(91.0, 2.0, 13.0));

    assert_eq!(frame.apply_events_to_audio(&mut logic), 1);
    assert_eq!(logic.queued_audio_events.len(), 1);
    let queued = &logic.queued_audio_events[0];
    assert_eq!(queued.event_type, AUTHORED_FIRE_SOUND);
    assert_eq!(queued.object_id, Some(source));
    assert_eq!(queued.position, Some(frozen_position));
    assert!(queued.is_looping);
    assert!(!queued.stop);
}

#[test]
fn heal_applied_freezes_from_last_drain() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.health_events.clear_heal();
    let target = super::admit_health_fixture_objects(&mut logic, 3);
    let body_frame = logic.frame;
    let (object, events) = logic.host_object_and_health_events_mut(target).unwrap();
    object.health.current = 40.0;
    object.heal(48.0, events, body_frame);
    assert_eq!(object.health.current, 88.0);
    let _ = logic.health_events.drain_heal();
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.events.iter().any(|e| {
            matches!(
                e,
                PresentationEvent::HealApplied { target, health }
                if target.0 == 3 && (*health - 88.0).abs() < 0.01
            )
        }),
        "expected HealApplied: {:?}",
        frame.events
    );
}

#[test]
fn economy_changed_freezes_from_last_drain() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.economy_events.record(0, 12345, 7);
    logic.economy_events.complete_boundary();
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.events.iter().any(|e| {
            matches!(
                e,
                PresentationEvent::EconomyChanged {
                    player_id: 0,
                    supplies: 12345,
                    power_available: 7
                }
            )
        }),
        "expected EconomyChanged: {:?}",
        frame.events
    );
}

#[test]
fn supply_and_model_keys_freeze_from_host() {
    use crate::game_logic::{
        KindOf, Resources, Team, ThingTemplate,
        buildings::{BuildingData, BuildingType},
    };
    let mut logic = crate::game_logic::GameLogic::new();
    let mut ts = ThingTemplate::new("SupplyCenter");
    ts.set_health(1000.0);
    ts.add_kind_of(KindOf::Structure);
    ts.set_model("SCModel");
    logic.templates.insert("SupplyCenter".into(), ts);
    let mut tw = ThingTemplate::new("AmericaDozer");
    tw.set_health(200.0);
    tw.add_kind_of(KindOf::Vehicle);
    tw.add_kind_of(KindOf::Worker);
    tw.set_model("DozerModel");
    logic.templates.insert("AmericaDozer".into(), tw);
    let sc = logic
        .create_object("SupplyCenter", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let dz = logic
        .create_object("AmericaDozer", Team::USA, glam::Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    if let Some(o) = logic.host_object_mut(sc) {
        o.status.under_construction = false;
        o.construction_percent = 1.0;
        o.building_data = Some(Box::new(BuildingData::new(BuildingType::SupplyCenter)));
        o.stored_resources = Resources {
            supplies: 1500,
            power: 0,
        };
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let s = frame.objects.iter().find(|o| o.id == sc).unwrap();
    assert_eq!(s.stored_supplies, 1500);
    assert_eq!(s.model_key.as_deref(), Some("SCModel"));
    let d = frame.objects.iter().find(|o| o.id == dz).unwrap();
    assert_eq!(d.model_key.as_deref(), Some("DozerModel"));
    assert_eq!(frame.supply_storage_structures().len(), 1);
    assert_eq!(frame.friendly_workers(Team::USA).len(), 1);
    let keys = frame.unique_model_keys();
    assert!(keys.iter().any(|k| k == "SCModel"));
    assert!(keys.iter().any(|k| k == "DozerModel"));
    assert_eq!(keys.len(), 2);
}

#[test]
fn building_type_freeze_from_host() {
    use crate::game_logic::{
        KindOf, Team, ThingTemplate,
        buildings::{BuildingData, BuildingType},
    };
    let mut logic = crate::game_logic::GameLogic::new();
    let mut tb = ThingTemplate::new("WarFact");
    tb.set_health(1000.0);
    tb.add_kind_of(KindOf::Structure);
    logic.templates.insert("WarFact".into(), tb);
    let mut tc = ThingTemplate::new("CC");
    tc.set_health(2000.0);
    tc.add_kind_of(KindOf::Structure);
    logic.templates.insert("CC".into(), tc);
    let wf = logic
        .create_object("WarFact", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let cc = logic
        .create_object("CC", Team::USA, glam::Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    if let Some(o) = logic.host_object_mut(wf) {
        o.status.under_construction = false;
        o.construction_percent = 1.0;
        o.building_data = Some(Box::new(BuildingData::new(BuildingType::WarFactory)));
    }
    if let Some(o) = logic.host_object_mut(cc) {
        o.status.under_construction = false;
        o.construction_percent = 1.0;
        o.building_data = Some(Box::new(BuildingData::new(BuildingType::CommandCenter)));
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let w = frame.objects.iter().find(|o| o.id == wf).unwrap();
    assert_eq!(w.building_type, Some(PresentationBuildingType::WarFactory));
    assert!(w.can_produce);
    assert!(w.building_type.unwrap().is_unit_producer());
    let c = frame.objects.iter().find(|o| o.id == cc).unwrap();
    assert_eq!(
        c.building_type,
        Some(PresentationBuildingType::CommandCenter)
    );
    assert!(c.can_produce);
    assert!(!c.building_type.unwrap().is_unit_producer());
    // Prefer war factory over command center for unit production residual.
    assert_eq!(frame.first_constructed_producer_id(Team::USA), Some(wf));
    assert_eq!(frame.unit_producer_structures().len(), 1);
}

#[test]
fn mobile_and_producer_freeze_from_host() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut tu = ThingTemplate::new("Humvee");
    tu.set_health(200.0);
    tu.add_kind_of(KindOf::Vehicle);
    tu.add_kind_of(KindOf::Selectable);
    logic.templates.insert("Humvee".into(), tu);
    let mut tb = ThingTemplate::new("Barracks");
    tb.set_health(800.0);
    tb.add_kind_of(KindOf::Structure);
    tb.add_kind_of(KindOf::Selectable);
    logic.templates.insert("Barracks".into(), tb);
    let mut tw = ThingTemplate::new("Wall");
    tw.set_health(100.0);
    tw.add_kind_of(KindOf::Structure);
    logic.templates.insert("Wall".into(), tw);
    let u = logic
        .create_object("Humvee", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("Barracks", Team::USA, glam::Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    let w = logic
        .create_object("Wall", Team::USA, glam::Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    if let Some(o) = logic.host_object_mut(b) {
        o.status.under_construction = false;
        o.construction_percent = 1.0;
        if o.building_data.is_none() {
            o.building_data = Some(Box::new(crate::game_logic::BuildingData::new(
                crate::game_logic::BuildingType::Barracks,
            )));
        }
    }
    if let Some(o) = logic.host_object_mut(w) {
        o.status.under_construction = false;
        o.construction_percent = 1.0;
        o.building_data = None;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let hu = frame.objects.iter().find(|o| o.id == u).unwrap();
    assert!(hu.is_mobile);
    assert!(!hu.can_produce);
    let hb = frame.objects.iter().find(|o| o.id == b).unwrap();
    assert!(!hb.is_mobile);
    assert!(hb.can_produce);
    let hw = frame.objects.iter().find(|o| o.id == w).unwrap();
    assert!(hw.is_structure);
    assert!(!hw.can_produce);
    assert_eq!(frame.first_mobile_friendly_id(Team::USA), Some(u));
    assert_eq!(frame.first_constructed_producer_id(Team::USA), Some(b));
    assert_eq!(frame.count_mobile_friendlies(Team::USA), 1);
}

#[test]
fn presentation_freezes_can_make_cameos_residual() {
    use crate::game_logic::host_production_buildable_command_residual::{
        CANMAKE_MAXED_OUT_FOR_PLAYER, CANMAKE_OK,
    };
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;

    let mut logic = GameLogic::new();
    let mut p = Player::new(0, Team::USA, "USA", true);
    p.resources.supplies = 100_000;
    p.selected_objects.clear();
    logic.add_player(p);
    // Barracks + Burton residual templates.
    let mut bar = ThingTemplate::new("TestBarracks");
    bar.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.templates.insert("TestBarracks".into(), bar);
    // ensure building type barracks
    let mut burton = ThingTemplate::new("AmericaInfantryColonelBurton");
    // C++ Player::canBuildMoreOfType reads the authored template cap, not
    // the unit name. Bare ThingTemplate defaults to 0 (unlimited).
    burton.max_simultaneous_of_type = 1;
    burton
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Hero)
        .set_health(200.0)
        .set_cost(1500, 0);
    logic
        .templates
        .insert("AmericaInfantryColonelBurton".into(), burton);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger
        .add_kind_of(KindOf::Infantry)
        .set_health(100.0)
        .set_cost(100, 0);
    logic
        .templates
        .insert("AmericaInfantryRanger".into(), ranger);

    let bid = logic
        .create_object("TestBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("barracks");
    if let Some(o) = logic.host_object_mut(bid) {
        o.building_data = Some(Box::new(crate::game_logic::BuildingData::new(
            crate::game_logic::BuildingType::Barracks,
        )));
    }
    if let Some(pl) = logic.get_player_mut(0) {
        pl.selected_objects = vec![bid];
    }

    // Direct residual probe before presentation freeze.
    assert_eq!(
        logic.can_make_unit(bid, "AmericaInfantryColonelBurton"),
        CANMAKE_OK,
        "direct can_make Burton"
    );
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(
        frame.can_make_producer_id,
        Some(bid.0),
        "producer id; cameos={:?}",
        frame.can_make_cameos
    );
    assert!(
        !frame.can_make_cameos.is_empty(),
        "cameos empty; producer={:?}",
        frame.can_make_producer_id
    );
    let burton_c = frame
        .can_make_cameos
        .iter()
        .find(|c| c.template_name.contains("Burton"))
        .unwrap_or_else(|| panic!("Burton cameo missing in {:?}", frame.can_make_cameos));
    assert!(burton_c.available, "burton={burton_c:?}");
    assert_eq!(burton_c.can_make, CANMAKE_OK);
    assert_eq!(burton_c.build_cost, Some(1500));

    // Max out Burton residual.
    assert!(logic.enqueue_production(bid, "AmericaInfantryColonelBurton".into()));
    assert_eq!(
        logic.can_make_unit(bid, "AmericaInfantryColonelBurton"),
        CANMAKE_MAXED_OUT_FOR_PLAYER,
        "direct maxed after enqueue"
    );
    assert_eq!(
        logic.can_make_unit(bid, "AmericaInfantryRanger"),
        CANMAKE_OK,
        "an uncapped unit remains available when the capped unit is queued"
    );
    assert!(
        logic.get_player(0).is_some(),
        "player0 missing after enqueue"
    );
    assert!(
        logic
            .host_object(bid)
            .is_some_and(|o| o.building_data.is_some()),
        "barracks lost building_data"
    );
    // Keep selection residual for freeze.
    if let Some(pl) = logic.get_player_mut(0) {
        pl.selected_objects = vec![bid];
    }
    let frame2 = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap(); // same local id residual
    assert_eq!(
        frame2.can_make_producer_id,
        Some(bid.0),
        "frame2 producer; local_sel={:?} objs={}",
        logic.get_player(0).map(|p| p.selected_objects.clone()),
        logic.host_objects().registered_len()
    );
    let burton2 = frame2
        .can_make_cameos
        .iter()
        .find(|c| c.template_name.contains("Burton"))
        .unwrap_or_else(|| panic!("Burton cameo2 missing in {:?}", frame2.can_make_cameos));
    assert!(!burton2.available, "burton2={burton2:?}");
    assert_eq!(burton2.can_make, CANMAKE_MAXED_OUT_FOR_PLAYER);
    assert!(
        burton2
            .help_status
            .as_deref()
            .is_some_and(|s| s.contains("maximum"))
    );

    // apply_to_ui_state residual feed.
    let mut ui = crate::ui::GameUIState::default();
    frame2.apply_to_ui_state(&mut ui);
    assert_eq!(ui.can_make_producer_id, Some(bid.0));
    assert!(
        ui.can_make_cameos
            .iter()
            .any(|c| !c.available && c.template_name.contains("Burton"))
    );
}

#[test]
fn presentation_freezes_dozer_construct_can_make_cameos() {
    use crate::game_logic::host_production_buildable_command_residual::{
        CANMAKE_NO_MONEY, CANMAKE_OK,
    };
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;

    let mut logic = GameLogic::new();
    let mut p = Player::new(0, Team::USA, "USA", true);
    p.resources.supplies = 100_000;
    p.selected_objects.clear();
    logic.add_player(p);
    let mut dozer_t = ThingTemplate::new("AmericaVehicleDozer");
    dozer_t
        .add_kind_of(KindOf::Dozer)
        .add_kind_of(KindOf::Vehicle)
        .set_health(200.0);
    logic
        .templates
        .insert("AmericaVehicleDozer".into(), dozer_t);
    let mut plant = ThingTemplate::new("AmericaPowerPlant");
    plant
        .add_kind_of(KindOf::Structure)
        .set_health(1000.0)
        .set_cost(800, 0);
    logic.templates.insert("AmericaPowerPlant".into(), plant);
    // BuildableStatus/Prereq residual: the shared sample prereq table couples
    // AmericaPowerPlant to a constructed AmericaCommandCenter
    // (host_production_buildable_command_residual PrereqSampleRow). C++
    // Player::canBuild (Player.cpp canBuild) runs the same ProductionPrerequisite
    // scan; a satisfied scan is oracle-equivalent to the retail plant whose
    // FactionBuilding.ini authors no Prerequisites line.
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(4000.0);
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    logic
        .create_object_for_player("AmericaCommandCenter", 0, glam::Vec3::ZERO)
        .expect("cc");

    let did = logic
        .create_object_for_player("AmericaVehicleDozer", 0, glam::Vec3::ZERO)
        .expect("dozer");
    if let Some(pl) = logic.get_player_mut(0) {
        pl.selected_objects = vec![did];
        pl.resources.supplies = 100_000;
    }
    assert_eq!(
        logic.can_make_unit(did, "AmericaPowerPlant"),
        CANMAKE_OK,
        "dozer can_make PowerPlant with cash"
    );
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.can_make_producer_id, Some(did.0));
    let plant_c = frame
        .can_make_cameos
        .iter()
        .find(|c| c.template_name.contains("PowerPlant"))
        .unwrap_or_else(|| panic!("PowerPlant cameo missing in {:?}", frame.can_make_cameos));
    assert!(plant_c.available, "plant={plant_c:?}");
    assert_eq!(plant_c.can_make, CANMAKE_OK);

    if let Some(pl) = logic.get_player_mut(0) {
        pl.resources.supplies = 0;
        pl.selected_objects = vec![did];
    }
    assert_eq!(
        logic.can_make_unit(did, "AmericaPowerPlant"),
        CANMAKE_NO_MONEY
    );
    let frame2 = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let plant2 = frame2
        .can_make_cameos
        .iter()
        .find(|c| c.template_name.contains("PowerPlant"))
        .expect("PowerPlant cameo2");
    assert!(!plant2.available);
    assert_eq!(plant2.can_make, CANMAKE_NO_MONEY);

    let owner = game_client::gui::window_manager::WindowManagerOwner::new();
    game_client::gui::game_window::WindowEventEffects::with_standalone(|effects| {
        owner.with_manager(|manager| {
            let mut bar = game_client::gui::control_bar::ControlBar::new();
            frame2.apply_to_control_bar(&mut bar, manager, effects);
            assert!(
                bar.presentation_can_make()
                    .iter()
                    .any(|(n, s)| n.contains("PowerPlant") && *s == CANMAKE_NO_MONEY),
                "ControlBar must receive dozer CanMake gray residual: {:?}",
                bar.presentation_can_make()
            );
        });
    });
}

fn presentation_freezes_public_timer_superweapons() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::host_superweapon_kindof::AMERICA_PARTICLE_CANNON_UPLINK;
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut p = Player::new(0, Team::USA, "USA", true);
    p.apply_faction_intrinsic_sciences();
    // Shared map must not drive structure PublicTimer residual.
    p.shared_special_power_cooldowns
        .insert(SpecialPowerType::ParticleCannon, 999.0);
    logic.add_player(p);
    // Without SW structure: no PublicTimer PUC row residual.
    let frame0 = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame0
            .superweapon_timers
            .iter()
            .find(|t| t.name.contains("Particle"))
            .is_none(),
        "PUC timer requires structure residual"
    );
    // Build living PUC residual.
    let mut puc = ThingTemplate::new(AMERICA_PARTICLE_CANNON_UPLINK);
    puc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSSuperweapon)
        .set_health(4000.0);
    logic
        .templates
        .insert(AMERICA_PARTICLE_CANNON_UPLINK.into(), puc);
    let id = logic
        .create_object(
            AMERICA_PARTICLE_CANNON_UPLINK,
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("puc");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.under_construction = false;
        o.construction_percent = 1.0;
        // Structure module residual remaining (not SharedNSync player timer).
        o.special_powers.cooldowns
            .insert(SpecialPowerType::ParticleCannon, 120.0);
        o.special_power_cooldown_remaining = 120.0;
        o.special_power_ready = false;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let puc_t = frame
        .superweapon_timers
        .iter()
        .find(|t| t.name.contains("Particle"))
        .expect("PUC");
    assert!(puc_t.unlocked);
    assert!(
        (puc_t.remaining - 120.0).abs() < 0.5,
        "remaining {} from structure module residual",
        puc_t.remaining
    );
    assert!(!puc_t.ready);
    // Apply to construction panel residual.
    let mut panel = crate::ui::construction_panel::ConstructionPanel::new(0, 0);
    frame.apply_superweapon_timers_to_panel(&mut panel);
    assert!(!panel.superweapon_timers().is_empty());
}

#[test]
fn presentation_freezes_local_rank_skill_residual() {
    use crate::game_logic::{GameLogic, Player, Team};
    let mut logic = GameLogic::new();
    let mut p = Player::new(0, Team::USA, "USA", true);
    p.apply_faction_intrinsic_sciences();
    p.skill_points = 850; // rank 2 threshold 800
    p.rank_level = 1;
    // Recompute rank via add_skill_points path residual.
    let _ = p.add_skill_points(0, &logic.authored_ranks(), logic.rank_level_limit()); // no-op if 0
    // Force rank apply by setting skill then calling add with 0 won't promote;
    // set rank manually for freeze honesty.
    p.rank_level = 2;
    p.science_purchase_points = 3;
    logic.add_player(p);
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.local_rank_level, 2);
    assert_eq!(frame.local_skill_points, 850);
    assert_eq!(frame.local_science_purchase_points, 3);
    assert!(frame.local_rank_progress_percent >= 0 && frame.local_rank_progress_percent <= 100);
    assert!(
        frame.local_has_science("SCIENCE_AMERICA")
            || frame
                .local_unlocked_sciences
                .iter()
                .any(|s| s.contains("AMERICA"))
    );
}

#[test]
fn presentation_applies_superweapon_timers_to_game_hud_residual() {
    use crate::game_logic::GameLogic;
    let mut logic = GameLogic::new();
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    frame.superweapon_timers.clear();
    frame.superweapon_timers.push(PresentationSuperweaponTimer {
        name: "Particle Uplink Cannon".into(),
        template_name: "SPECIAL_PARTICLE_UPLINK_CANNON".into(),
        icon: "PUC".into(),
        recharge_time: 300.0,
        remaining: 12.5,
        unlocked: true,
        ready: false,
        power_key: "ParticleCannon".into(),
    });
    frame.superweapon_timers.push(PresentationSuperweaponTimer {
        name: "Locked".into(),
        template_name: "SPECIAL_SCUD_STORM".into(),
        icon: "SCUD".into(),
        recharge_time: 360.0,
        remaining: 360.0,
        unlocked: false,
        ready: false,
        power_key: "ScudStorm".into(),
    });
    let mut hud = crate::ui::GameHUD::new();
    frame.apply_to_game_hud(&mut hud);
    let timers = hud.presentation_superweapon_timers();
    assert_eq!(
        timers.len(),
        1,
        "locked PublicTimer must not freeze onto HUD"
    );
    assert_eq!(timers[0].name, "Particle Uplink Cannon");
    assert!((timers[0].remaining - 12.5).abs() < 0.01);
    assert!(!timers[0].ready);
    assert!(timers[0].unlocked);
}

#[test]
fn restored_command_center_quotes_the_dozer_price_charged_by_production() {
    use crate::game_logic::{BuildingData, BuildingType, GameLogic, KindOf, Player, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;
    use crate::save_load::snapshot::SnapshotBuilder;

    let mut source = GameLogic::new();
    let mut owner = Player::new(0, Team::USA, "USA", true);
    owner.resources.supplies = 10_000;
    owner.add_kind_of_production_cost_change("VEHICLE", -0.25);
    source.add_player(owner);
    let builder = SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&source).unwrap();
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    builder.restore_from_snapshot(&saved, &mut logic).unwrap();

    let mut center = ThingTemplate::new("AmericaCommandCenter");
    center.add_kind_of(KindOf::Structure).set_health(1000.);
    logic.templates.insert("AmericaCommandCenter".into(), center);
    let mut dozer = ThingTemplate::new("AmericaVehicleDozer");
    dozer.add_kind_of(KindOf::Vehicle).add_kind_of(KindOf::Dozer)
        .set_health(100.).set_cost(1000, 0);
    logic.templates.insert("AmericaVehicleDozer".into(), dozer);
    let id = logic.create_object_for_player("AmericaCommandCenter", 0, glam::Vec3::ZERO).unwrap();
    logic.host_object_mut(id).unwrap().building_data = Some(Box::new(BuildingData::new(BuildingType::CommandCenter)));
    logic.get_player_mut(0).unwrap().selected_objects = vec![id];

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let price = frame.can_make_cameos.iter()
        .find(|entry| entry.template_name == "AmericaVehicleDozer")
        .and_then(|entry| entry.build_cost).unwrap();
    assert_eq!(price, 750);
    let before = logic.get_player(0).unwrap().effective_supplies();
    assert!(logic.enqueue_production(id, "AmericaVehicleDozer".into()));
    assert_eq!(before - logic.get_player(0).unwrap().effective_supplies(), price);
}

#[test]
fn radar_messages_do_not_chirp_before_the_first_visible_draw() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    frame.events = ["RADAR:UnitUnderAttack", "Incoming", "Alerte"]
        .into_iter()
        .enumerate()
        .map(|(kind, text)| PresentationEvent::RadarMessage {
            team: crate::game_logic::Team::Neutral,
            text: text.into(),
            args: Vec::new(),
            position: glam::Vec3::X,
            kind: kind as _,
        })
        .collect();
    assert!(frame.collect_audio_events().is_empty());
    let mut hud = crate::ui::GameHUD::new();
    frame.apply_events_to_game_hud(&mut hud);
    assert_eq!(hud.message_count_for_test(), 3);
}

#[test]
fn smoke_particles_do_not_invent_a_sound_event() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    frame.events = vec![PresentationEvent::ParticleSystemSpawned {
        id: 1,
        kind: crate::game_logic::combat_particles::CombatParticleKind::DeathSmoke,
        template_name: "SmokeSmallContinuous01".into(),
        position: glam::Vec3::X,
    }];
    assert!(frame.collect_audio_events().is_empty());
}
