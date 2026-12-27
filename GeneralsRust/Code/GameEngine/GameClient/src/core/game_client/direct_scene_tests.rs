pub(super) fn presentation_drawable_sync_for_test(
    object_id: u32,
    host_epoch: u64,
    visual_template_name: &str,
    resident: bool,
    destroyed: bool,
    position: [f32; 3],
    orientation: f32,
) -> PresentationDrawableSync {
    PresentationDrawableSync {
        receiving_science_player: None,
        module_admission: PresentationModuleAdmission::Compatibility,
        draw_indicator_color: [255; 3],
        draw_physics: crate::core::game_client::PresentationDrawPhysics::default(),
        draw_velocity_magnitude_squared: 0.0,
        draw_logic_frame: 0,
        object_id,
        ambient_audio_locality: None,
        host_epoch,
        resident,
        visual_template_name: visual_template_name.to_string(),
        template_name: "UnderlyingTemplate".to_string(),
        position,
        orientation,
        float_yaw: 0.0,
        float_pitch: 0.0,
        destroyed,
        model_condition_bits: 0,
        body_damage_state: 0,
        kind_names: std::sync::Arc::new(Vec::new()),
        team_color: [1.0, 1.0, 1.0, 1.0],
        effectively_stealthed: false,
        scene_hidden_by_stealth: false,
        health_current: 0.0,
        health_max: 0.0,
        selected: false,
        veterancy_level: 0,
        under_construction: false,
        construction_percent: 0.0,
        sold: false,
        ammo_pip_total: 0,
        ammo_pip_full: 0,
        occupant_count: 0,
        max_garrison: 0,
        disabled: false,
        is_carbomb: false,
        bomb_type: 0,
        bomb_timer_seconds: 0,
        weapon_bonus_enthusiastic: false,
        show_healing: false,
        healing_icon_type: 0,
        garrisoned_ids: Vec::new(),
        emoticon_name: String::new(),
        emoticon_frames_left: 0,
        formation_id: 0,
        caption: String::new(),
        draw_module_names: std::sync::Arc::new(Vec::new()),
        health_box_width: 0.0,
        health_box_z_offset: 0.0,
    }
}

#[test]
fn direct_scene_candidate_refreshes_clear_history_only_for_the_current_binding() {
    crate::test_support::ensure_ambient_host();
    let mut client = GameClient::new().unwrap();
    let object_id = 212;
    let host_epoch = 8;
    let entry = presentation_drawable_sync_for_test(
        object_id,
        host_epoch,
        "VisualA",
        true,
        false,
        [0.0, 0.0, 0.0],
        0.0,
    );
    assert_eq!(
        client.sync_presentation_drawables([entry]).unwrap(),
        (1, 0, 0)
    );
    let initial = client
        .presentation_direct_drawable_state(host_epoch, object_id)
        .expect("resident direct visual gets a binding key");

    let decision = client.evaluate_frozen_direct_scene_shroud_candidates(
        10,
        [FrozenDirectSceneShroudCandidate {
            binding_key: initial.binding_key,
            raw_status: ObjectShroudStatus::Clear,
            effectively_dead: false,
        }],
    );
    assert_eq!(
        decision,
        [FrozenDirectSceneShroudDecision {
            binding_key: initial.binding_key,
            decision: crate::drawable::SceneShroudDecision::RenderDrawable {
                final_status: ObjectShroudStatus::Clear,
                pushes_projected_shroud_pass: false,
            },
        }],
        "only an accepted direct scene candidate refreshes clear history"
    );

    assert_eq!(
        client.apply_frozen_direct_shroud_statuses(
            69,
            [FrozenDirectShroudStatus {
                binding_key: initial.binding_key,
                raw_status: ObjectShroudStatus::Fogged,
                effectively_dead: false,
            }],
        ),
        1
    );
    assert!(
        !client
            .presentation_direct_drawable_state(host_epoch, object_id)
            .expect("current binding remains queryable")
            .fully_obscured,
        "the 2-second scene clear history keeps the next client update visible"
    );

    assert_eq!(
        client.apply_frozen_direct_shroud_statuses(
            70,
            [FrozenDirectShroudStatus {
                binding_key: initial.binding_key,
                raw_status: ObjectShroudStatus::Fogged,
                effectively_dead: false,
            }],
        ),
        1
    );
    assert!(
        client
            .presentation_direct_drawable_state(host_epoch, object_id)
            .expect("same binding remains queryable")
            .fully_obscured,
        "the source limit is strict: frame 70 is outside a clear at frame 10"
    );

    let stale = PresentationDirectDrawableBindingKey {
        binding_generation: initial.binding_key.binding_generation.wrapping_add(1),
        ..initial.binding_key
    };
    assert!(
        client
            .evaluate_frozen_direct_scene_shroud_candidates(
                71,
                [FrozenDirectSceneShroudCandidate {
                    binding_key: stale,
                    raw_status: ObjectShroudStatus::Clear,
                    effectively_dead: false,
                }],
            )
            .is_empty(),
        "a stale ledger must not refresh the current direct Drawable"
    );
}

#[test]
fn hidden_direct_scene_candidate_does_not_refresh_clear_history() {
    crate::test_support::ensure_ambient_host();
    let mut client = GameClient::new().unwrap();
    let object_id = 213;
    let host_epoch = 8;
    let entry = presentation_drawable_sync_for_test(
        object_id,
        host_epoch,
        "VisualA",
        true,
        false,
        [0.0, 0.0, 0.0],
        0.0,
    );
    assert_eq!(
        client.sync_presentation_drawables([entry]).unwrap(),
        (1, 0, 0)
    );
    let binding = client
        .presentation_direct_drawable_state(host_epoch, object_id)
        .expect("resident direct visual gets a binding key")
        .binding_key;
    client
        .find_drawable_by_id_mut(binding.drawable_id)
        .expect("binding owns a live drawable")
        .as_any_mut()
        .downcast_mut::<crate::drawable::BasicDrawable>()
        .expect("presentation direct binding uses BasicDrawable")
        .set_drawable_hidden(true);
    assert!(
        client
            .presentation_direct_drawable_state(host_epoch, object_id)
            .expect("current binding exports exact scene-hidden state")
            .scene_effectively_hidden,
        "Main must cull the same C++ hidden predicate before model load"
    );

    assert_eq!(
        client.evaluate_frozen_direct_scene_shroud_candidates(
            10,
            [FrozenDirectSceneShroudCandidate {
                binding_key: binding,
                raw_status: ObjectShroudStatus::Clear,
                effectively_dead: false,
            }],
        ),
        [FrozenDirectSceneShroudDecision {
            binding_key: binding,
            decision: crate::drawable::SceneShroudDecision::HiddenDirectDrawable,
        }],
        "the BasicDrawable hidden predicate remains authoritative at scene dispatch"
    );
    assert_eq!(
        client.apply_frozen_direct_shroud_statuses(
            11,
            [FrozenDirectShroudStatus {
                binding_key: binding,
                raw_status: ObjectShroudStatus::Fogged,
                effectively_dead: false,
            }],
        ),
        1
    );
    assert!(
        client
            .presentation_direct_drawable_state(host_epoch, object_id)
            .expect("current binding remains queryable")
            .fully_obscured,
        "a hidden clear candidate cannot establish later C++ clear grace"
    );
}

#[test]
fn presentation_visible_flag_does_not_suppress_cxx_direct_scene_clear_history() {
    crate::test_support::ensure_ambient_host();
    let mut client = GameClient::new().unwrap();
    let object_id = 214;
    let host_epoch = 8;
    let entry = presentation_drawable_sync_for_test(
        object_id,
        host_epoch,
        "VisualA",
        true,
        false,
        [0.0, 0.0, 0.0],
        0.0,
    );
    assert_eq!(
        client.sync_presentation_drawables([entry]).unwrap(),
        (1, 0, 0)
    );
    let binding = client
        .presentation_direct_drawable_state(host_epoch, object_id)
        .expect("resident direct visual gets a binding key")
        .binding_key;
    client
        .find_drawable_by_id_mut(binding.drawable_id)
        .expect("binding owns a live drawable")
        .set_visible(false);

    assert_eq!(
        client.evaluate_frozen_direct_scene_shroud_candidates(
            10,
            [FrozenDirectSceneShroudCandidate {
                binding_key: binding,
                raw_status: ObjectShroudStatus::Clear,
                effectively_dead: false,
            }],
        ),
        [FrozenDirectSceneShroudDecision {
            binding_key: binding,
            decision: crate::drawable::SceneShroudDecision::RenderDrawable {
                final_status: ObjectShroudStatus::Clear,
                pushes_projected_shroud_pass: false,
            },
        }],
        "C++ scene visibility excludes Rust's broader presentation visible flag"
    );
    assert_eq!(
        client.apply_frozen_direct_shroud_statuses(
            69,
            [FrozenDirectShroudStatus {
                binding_key: binding,
                raw_status: ObjectShroudStatus::Fogged,
                effectively_dead: false,
            }],
        ),
        1
    );
    assert!(
        !client
            .presentation_direct_drawable_state(host_epoch, object_id)
            .expect("same binding remains queryable")
            .fully_obscured,
        "the accepted clear candidate establishes the source two-second grace"
    );
}

#[test]
fn direct_scene_uses_viewer_relative_stealth_not_generic_effective_stealth() {
    crate::test_support::ensure_ambient_host();
    let mut client = GameClient::new().unwrap();
    let object_id = 215;
    let host_epoch = 8;
    let mut entry = presentation_drawable_sync_for_test(
        object_id,
        host_epoch,
        "VisualA",
        true,
        false,
        [0.0, 0.0, 0.0],
        0.0,
    );
    // The host has generic stealth for overlay/UI purposes, but C++
    // `m_hiddenByStealth` is a viewer-relative look. A friendly viewer
    // must still dispatch this Drawable (the WGPU frame supplies its
    // translucent presentation alpha separately).
    entry.effectively_stealthed = true;
    entry.scene_hidden_by_stealth = false;
    assert_eq!(
        client.sync_presentation_drawables([entry.clone()]).unwrap(),
        (1, 0, 0)
    );
    let binding = client
        .presentation_direct_drawable_state(host_epoch, object_id)
        .expect("resident direct visual gets a binding key");
    assert!(
        !binding.scene_effectively_hidden,
        "generic effective stealth must not become C++ hiddenByStealth"
    );
    assert!(matches!(
        client
            .evaluate_frozen_direct_scene_shroud_candidates(
                10,
                [FrozenDirectSceneShroudCandidate {
                    binding_key: binding.binding_key,
                    raw_status: ObjectShroudStatus::Clear,
                    effectively_dead: false,
                }],
            )
            .as_slice(),
        [FrozenDirectSceneShroudDecision {
            decision: crate::drawable::SceneShroudDecision::RenderDrawable { .. },
            ..
        }]
    ));

    // An undetected non-allied viewer gets C++ `StealthLook::Invisible`.
    entry.scene_hidden_by_stealth = true;
    assert_eq!(
        client.sync_presentation_drawables([entry]).unwrap(),
        (0, 1, 0)
    );
    assert!(
        client
            .presentation_direct_drawable_state(host_epoch, object_id)
            .expect("same direct binding remains queryable")
            .scene_effectively_hidden
    );
    assert_eq!(
        client.evaluate_frozen_direct_scene_shroud_candidates(
            11,
            [FrozenDirectSceneShroudCandidate {
                binding_key: binding.binding_key,
                raw_status: ObjectShroudStatus::Clear,
                effectively_dead: false,
            }],
        ),
        [FrozenDirectSceneShroudDecision {
            binding_key: binding.binding_key,
            decision: crate::drawable::SceneShroudDecision::HiddenDirectDrawable,
        }],
        "only the frozen viewer-relative look hides the direct scene candidate"
    );
}
