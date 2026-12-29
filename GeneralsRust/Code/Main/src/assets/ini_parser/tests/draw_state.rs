use super::*;

#[test]
fn compiled_particle_draws_follow_conditions_and_installed_draw_ownership() {
    let mut parser = IniParser::new();
    parser.parse_ini_content(r#"
Object ParticleProbe
  Draw = W3DModelDraw ParticleDraw
    IgnoreConditionStates = DAMAGED
    DefaultConditionState
      Model = DefaultProbe
      ParticleSysBone = turret IdleParticles
    End
    ConditionState = DAMAGED
      Model = IgnoredProbe
      ParticleSysBone = turret IgnoredParticles
    End
    ConditionState = MOVING
      Model = MobileProbe
      ParticleSysBone = turret MovingParticles
    End
    ConditionState = ATTACKING REALLYDAMAGED
      Model = AttackProbe
      ParticleSysBone = turret AttackParticles
    End
    TransitionState = TRANS_Standing TRANS_Moving
      Model = TransitionProbe
      ParticleSysBone = turret TransitionParticles
    End
  End
  Draw = W3DModelDraw NoParticleDraw
    DefaultConditionState
      Model = NoParticleProbe
    End
  End
End
Object OtherParticleProbe
  Draw = W3DModelDraw ParticleDraw
    DefaultConditionState
      Model = DefaultProbe
    End
    ConditionState = MOVING
      Model = OtherProbe
      ParticleSysBone = turret OtherParticles
    End
  End
End
"#, "particle_probe.ini").unwrap();
    let definition = parser.get_definition("ParticleProbe").unwrap();
    let draws = definition.compile_particle_draws();
    let mut selections = super::super::ParticleSelections::default();
    assert_eq!(draws.len(), 1);

    let ignored = model_condition_bit("DAMAGED");
    let moving = model_condition_bit("MOVING");
    let attacking = model_condition_bit("ATTACKING");
    let damaged = model_condition_bit("REALLYDAMAGED");
    for (bits, expected) in [
        (0, "IdleParticles"),
        (ignored, "IdleParticles"),
        (moving, "MovingParticles"),
        (moving | ignored, "MovingParticles"),
        (attacking | damaged, "AttackParticles"),
        (attacking, "AttackParticles"),
        (attacking | moving, "MovingParticles"),
    ] {
        let selected = definition.particle_sys_bones_for_compiled_draws(&draws, &mut selections, bits, |_, _| false);
        assert!(selected.iter().any(|(_, system)| system == expected));
        assert_eq!(selected, definition.particle_sys_bones_for_conditions(bits));
        assert_eq!(
            definition.particle_sys_bones_for_compiled_draws(&draws, &mut selections, bits, |tag, transition| transition && tag == "ParticleDraw"),
            definition.particle_sys_bones_for_unowned_draws(bits, |tag, transition| transition && tag == "ParticleDraw"),
        );
    }

    // Same module number and flags, different state indices. Exercise eviction
    // in both directions and make sure a hit still consults the current owner.
    let other = parser.get_definition("OtherParticleProbe").unwrap();
    let other_draws = other.compile_particle_draws();
    for (object, compiled) in [(definition, &draws), (other, &other_draws), (definition, &draws)] {
        assert_eq!(
            object.particle_sys_bones_for_compiled_draws(compiled, &mut selections, moving, |_, _| false),
            object.particle_sys_bones_for_conditions(moving),
        );
        assert!(object.particle_sys_bones_for_compiled_draws(
            compiled, &mut selections, moving, |_, _| true,
        ).is_empty());
    }
}

#[test]
fn retained_draw_states_select_source_models_with_default_inheritance_and_aliases() {
    let ini_content = r#"
Object ConditionStateProbe
  Draw = W3DModelDraw ModuleTag_01
    DefaultConditionState
      Model = ProbePristine
    End
    ConditionState = DAMAGED MOVING
      Model = ProbeDamagedMoving
    End
    AliasConditionState REALLYDAMAGED MOVING
    ConditionState = DAMAGED
    End
    ConditionState = RUBBLE
      Model = NONE
    End
    TransitionState = TRANS_Standing TRANS_Moving
      Model = ProbeTransitionOnly
    End
  End
End
"#;

    let mut parser = IniParser::new();
    parser
        .parse_ini_content(ini_content, "condition_state_probe.ini")
        .expect("parse source Draw state table");
    let definition = parser
        .get_definition("ConditionStateProbe")
        .expect("parsed object definition");

    assert_eq!(definition.draw_modules.len(), 1);
    let module = &definition.draw_modules[0];
    assert_eq!(module.condition_states.len(), 5);
    assert_eq!(
        module.condition_states[1].condition_sets,
        vec![
            vec!["DAMAGED".to_string(), "MOVING".to_string()],
            vec!["REALLYDAMAGED".to_string(), "MOVING".to_string()],
        ],
        "the compact AliasConditionState spelling must retain raw source order"
    );

    assert_eq!(
        definition.select_primary_model_for_conditions(0),
        AuthoredConditionModelSelection::Model("ProbePristine".to_string())
    );
    assert_eq!(
        definition.select_primary_model_for_conditions(model_condition_bit("DAMAGED")),
        AuthoredConditionModelSelection::Model("ProbePristine".to_string()),
        "normal states inherit DefaultConditionState Model exactly like C++"
    );
    assert_eq!(
        definition.select_primary_model_for_conditions(
            model_condition_bit("DAMAGED") | model_condition_bit("MOVING"),
        ),
        AuthoredConditionModelSelection::Model("ProbeDamagedMoving".to_string()),
        "more matching source bits win"
    );
    assert_eq!(
        definition.select_primary_model_for_conditions(
            model_condition_bit("REALLYDAMAGED") | model_condition_bit("MOVING"),
        ),
        AuthoredConditionModelSelection::Model("ProbeDamagedMoving".to_string()),
        "an alias selects its preceding source state"
    );
    assert_eq!(
        definition.select_primary_model_for_conditions(model_condition_bit("RUBBLE")),
        AuthoredConditionModelSelection::Suppressed,
        "Model = NONE must not fall through to a guessed pristine model"
    );
}

#[test]
fn object_scale_parses_decimal_with_retail_inline_comment() {
    let source = r#"
Object ScaledRetailObject
  Scale = .66 ; cinematics use this exact Object INI form
End
"#;
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(source, "scaled_retail_object.ini")
        .expect("parse object scale");
    let definition = parser
        .get_definition("ScaledRetailObject")
        .expect("scaled definition");
    assert!(definition.scale_was_specified);
    assert!((definition.scale - 0.66).abs() < f32::EPSILON);
}

#[test]
fn transition_key_and_acbits_parse_and_play_before_destination() {
    let ini_content = r#"
Object TransitionPlayProbe
  Draw = W3DModelDraw ModuleTag_01
    DefaultConditionState
      Model = ProbeIdle
      TransitionKey = TRANS_Standing
      Flags = ADJUST_HEIGHT_BY_CONSTRUCTION_PERCENT
    End
    ConditionState = MOVING
      Model = ProbeMove
      TransitionKey = TRANS_Moving
    End
    TransitionState = TRANS_Standing TRANS_Moving
      Model = ProbeStandToMove
      Animation = ProbeHier.StandToMove
      AnimationMode = ONCE
    End
  End
End
"#;
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(ini_content, "transition_play_probe.ini")
        .expect("parse TransitionKey/Flags probe");
    let definition = parser
        .get_definition("TransitionPlayProbe")
        .expect("parsed transition probe");
    let module = &definition.draw_modules[0];
    assert_eq!(module.condition_states[0].transition_key, "trans_standing");
    assert_eq!(
        module.condition_states[0].flags,
        1u32 << ACBIT_ADJUST_HEIGHT_BY_CONSTRUCTION_PERCENT
    );
    assert_eq!(module.condition_states[1].transition_key, "trans_moving");
    assert_eq!(
        module.condition_states[1].flags,
        1u32 << ACBIT_ADJUST_HEIGHT_BY_CONSTRUCTION_PERCENT,
        "normal states inherit Default Flags like C++"
    );
    assert!(module.condition_states[2].is_transition);
    assert!(module.condition_states[2].transition_key.is_empty());

    let dest = definition
        .select_draw_models_for_conditions(model_condition_bit("MOVING"))
        .expect("dest moving state");
    assert_eq!(dest[0].model_key, "ProbeMove");
    assert!(!dest[0].is_transition);

    let playing = definition
        .select_draw_models_for_conditions_from(model_condition_bit("MOVING"), &[(0, 0, false)])
        .expect("transition should play");
    assert_eq!(playing[0].model_key, "ProbeStandToMove");
    assert!(playing[0].is_transition);
    assert_eq!(playing[0].animations[0].name, "probehier.standtomove");

    let finished = definition
        .select_draw_models_for_conditions_from(
            model_condition_bit("MOVING"),
            &[(0, playing[0].selected_condition_state_index, true)],
        )
        .expect("completed transition yields dest");
    assert_eq!(finished[0].model_key, "ProbeMove");
    assert!(!finished[0].is_transition);

    assert_eq!(construction_percent_height_delta(0.0, 40.0), Some(-40.0));
    assert_eq!(construction_percent_height_delta(25.0, 40.0), Some(-30.0));
    assert_eq!(construction_percent_height_delta(-1.0, 40.0), None);
    let original = glam::Mat4::from_translation(glam::Vec3::Y * 80.0);
    let mut building = original;
    dest[0].adjust_construction_height(&mut building, true, 0.25, 40.0);
    assert_eq!(building.w_axis.y, 50.0);
    let mut scaffold = original;
    AuthoredDrawModel::default().adjust_construction_height(&mut scaffold, true, 0.25, 40.0);
    assert_eq!(scaffold, original);
    let mut selling = original;
    dest[0].adjust_construction_height(&mut selling, false, 0.25, 40.0);
    assert_eq!(selling, building);
}

#[test]
fn live_draw_playback_isolated_between_game_instances_with_equal_object_ids() {
    use crate::assets::{LiveDrawPlayback, LiveDrawPlaybackKey};
    use crate::game_logic::{GameLogic, Team, ThingTemplate};
    use std::collections::HashMap;

    let source = r#"
Object TransitionPlayProbe
  Draw = W3DModelDraw ModuleTag_01
    DefaultConditionState
      Model = ProbeIdle
      TransitionKey = TRANS_Standing
    End
    ConditionState = MOVING
      Model = ProbeMove
      TransitionKey = TRANS_Moving
    End
    TransitionState = TRANS_Standing TRANS_Moving
      Model = ProbeStandToMove
      Animation = ProbeHier.StandToMove
      AnimationMode = ONCE
    End
  End
End
"#;
    let mut parser = IniParser::new();
    parser
        .parse_ini_content(source, "live_transition_world_isolation.ini")
        .expect("parse transition fixture");
    let definition = parser
        .get_definition("TransitionPlayProbe")
        .expect("transition fixture definition");

    // The two independent worlds intentionally allocate the same numeric id.
    let make_world = || {
        let mut world = GameLogic::new();
        world.definitions.templates.insert(
            "TransitionPlayProbe".into(),
            ThingTemplate::new("TransitionPlayProbe"),
        );
        let id = world
            .create_object("TransitionPlayProbe", Team::USA, glam::Vec3::ZERO)
            .expect("fixture object");
        (world, id)
    };
    let (mut world_a, id_a) = make_world();
    let (mut world_b, id_b) = make_world();
    assert_eq!(id_a, id_b, "fixture must exercise equal cross-world ids");

    // The production owner is one RenderPipeline map; GameLogic contributes
    // only immutable, Send-safe world/object identities.
    let mut playback = HashMap::<LiveDrawPlaybackKey, LiveDrawPlayback>::new();
    let identity_for = |world: &GameLogic, id| {
        let object = world.objects.get(&id).expect("fixture object");
        world.live_draw_playback_identity(object)
    };
    let identity_a = identity_for(&world_a, id_a);
    let identity_b = identity_for(&world_b, id_b);

    let standing = definition
        .select_draw_models_for_conditions(0)
        .expect("standing destination");
    let selected_a =
        definition.apply_live_draw_transition_playback(&mut playback, &identity_a, standing);
    assert_eq!(selected_a[0].model_key, "ProbeIdle");
    assert!(!selected_a[0].is_transition);
    let moving_a = definition
        .select_draw_models_for_conditions(model_condition_bit("MOVING"))
        .expect("moving destination");
    let selected_a =
        definition.apply_live_draw_transition_playback(&mut playback, &identity_a, moving_a);
    assert_eq!(selected_a[0].model_key, "ProbeStandToMove");
    assert!(selected_a[0].is_transition);
    let completion_a = identity_a.completion_target(selected_a[0].module_index);
    assert_eq!(completion_a.object_id(), id_a.0);
    assert_eq!(completion_a.world_epoch(), identity_a.world_epoch());
    assert_eq!(
        completion_a.object_generation(),
        identity_a.object_generation()
    );

    // B's first selected state has no prior B state, so A's standing state
    // cannot trigger the authored transition despite the shared ObjectId.
    let moving_b = definition
        .select_draw_models_for_conditions(model_condition_bit("MOVING"))
        .expect("moving destination");
    let selected_b =
        definition.apply_live_draw_transition_playback(&mut playback, &identity_b, moving_b);
    assert_eq!(selected_b[0].model_key, "ProbeMove");
    assert!(!selected_b[0].is_transition);

    // Renderer completion targets the precise world/object/module key.
    playback
        .get_mut(&completion_a.playback_key())
        .expect("A transition state")
        .animation_complete = true;
    let moving_b = definition
        .select_draw_models_for_conditions(model_condition_bit("MOVING"))
        .expect("B moving destination");
    let selected_b =
        definition.apply_live_draw_transition_playback(&mut playback, &identity_b, moving_b);
    assert_eq!(selected_b[0].model_key, "ProbeMove");
    assert!(!selected_b[0].is_transition);
    let moving_a = definition
        .select_draw_models_for_conditions(model_condition_bit("MOVING"))
        .expect("A moving destination");
    let selected_a =
        definition.apply_live_draw_transition_playback(&mut playback, &identity_a, moving_a);
    assert_eq!(selected_a[0].model_key, "ProbeMove");
    assert!(!selected_a[0].is_transition);

    // World reset advances only A's identity epoch. B's active transition
    // remains pending, and an old A completion cannot mutate a new A identity.
    let standing_b = definition
        .select_draw_models_for_conditions(0)
        .expect("B standing destination");
    let _ = definition.apply_live_draw_transition_playback(&mut playback, &identity_b, standing_b);
    let moving_b = definition
        .select_draw_models_for_conditions(model_condition_bit("MOVING"))
        .expect("B moving destination");
    let selected_b =
        definition.apply_live_draw_transition_playback(&mut playback, &identity_b, moving_b);
    assert!(selected_b[0].is_transition);
    let completion_b = identity_b.completion_target(selected_b[0].module_index);
    world_a.reset();
    let moving_b = definition
        .select_draw_models_for_conditions(model_condition_bit("MOVING"))
        .expect("B moving destination after other-world reset");
    let selected_b =
        definition.apply_live_draw_transition_playback(&mut playback, &identity_b, moving_b);
    assert!(selected_b[0].is_transition);
    assert!(playback.contains_key(&completion_b.playback_key()));
    let old_a_key = identity_a.playback_key(0);
    drop(identity_a);
    drop(completion_a);
    playback.retain(|key, _| key.is_alive());
    assert!(
        !playback.contains_key(&old_a_key),
        "reset retires A after frozen owners drop"
    );
    assert!(
        playback.contains_key(&completion_b.playback_key()),
        "A reset preserves B"
    );

    // Re-admitting B's same numeric id assigns a new generation. A late
    // completion for the retired identity cannot finish the replacement.
    let old_generation = world_b
        .objects
        .get(&id_b)
        .expect("world B object")
        .display.visual_object_generation;
    let replacement =
        crate::game_logic::Object::new(ThingTemplate::new("TransitionPlayProbe"), id_b, Team::USA);
    // A new lifetime follows ordinary old-Object retirement; it never replaces
    // a still-installed object or drops pending callbacks by numeric ID.
    world_b.destroy_object(id_b).unwrap();
    world_b.process_destroy_list();
    world_b.try_admit_host_object(replacement).unwrap();
    let new_identity = identity_for(&world_b, id_b);
    assert_ne!(old_generation, new_identity.object_generation());
    playback
        .get_mut(&completion_b.playback_key())
        .expect("old B transition state")
        .animation_complete = true;
    let standing_b = definition
        .select_draw_models_for_conditions(0)
        .expect("replacement standing destination");
    let _ =
        definition.apply_live_draw_transition_playback(&mut playback, &new_identity, standing_b);
    let moving_b = definition
        .select_draw_models_for_conditions(model_condition_bit("MOVING"))
        .expect("replacement moving destination");
    let selected_b =
        definition.apply_live_draw_transition_playback(&mut playback, &new_identity, moving_b);
    assert!(selected_b[0].is_transition);
    let old_b_key = completion_b.playback_key();
    drop(identity_b);
    drop(completion_b);
    playback.retain(|key, _| key.is_alive());
    assert!(
        !playback.contains_key(&old_b_key),
        "replacement retires the prior B generation"
    );
    assert!(playback.contains_key(&new_identity.playback_key(0)));

    assert!(
        world_a.objects.registered_is_empty(),
        "reset clears only world A"
    );
    assert_eq!(world_b.objects.registered_len(), 1);
}

#[test]
fn retained_draw_modules_select_each_non_suppressed_model_in_source_order() {
    let ini_content = r#"
Object MultiDrawProbe
  Draw = W3DModelDraw ModuleTag_01
    DefaultConditionState
      Model = ProbeBody
    End
    ConditionState = DAMAGED
      Model = ProbeBodyDamaged
    End
  End
  Draw = W3DModelDraw ModuleTag_02
    DefaultConditionState
      Model = NONE
    End
  End
  Draw = W3DModelDraw ModuleTag_03
    DefaultConditionState
      Model = ProbeDoor
    End
    ConditionState = DOOR_1_OPENING
      Model = ProbeDoorOpening
    End
  End
End
"#;

    let mut parser = IniParser::new();
    parser
        .parse_ini_content(ini_content, "multi_draw_probe.ini")
        .expect("parse source Draw modules");
    let definition = parser
        .get_definition("MultiDrawProbe")
        .expect("parsed object definition");

    assert_eq!(
        definition.select_draw_models_for_conditions(0),
        Some(vec![
            AuthoredDrawModel {
                module_index: 0,
                model_key: "ProbeBody".to_string(),
                ..Default::default()
            },
            AuthoredDrawModel {
                module_index: 2,
                model_key: "ProbeDoor".to_string(),
                ..Default::default()
            },
        ]),
        "each selected W3D module must remain distinct and preserve source order"
    );
    assert_eq!(
        definition.select_draw_models_for_conditions(
            model_condition_bit("DAMAGED") | model_condition_bit("DOOR_1_OPENING"),
        ),
        Some(vec![
            AuthoredDrawModel {
                module_index: 0,
                selected_condition_state_index: 1,
                model_key: "ProbeBodyDamaged".to_string(),
                ..Default::default()
            },
            AuthoredDrawModel {
                module_index: 2,
                selected_condition_state_index: 1,
                model_key: "ProbeDoorOpening".to_string(),
                ..Default::default()
            },
        ]),
        "condition matching is independent for every authored Draw module"
    );
}
