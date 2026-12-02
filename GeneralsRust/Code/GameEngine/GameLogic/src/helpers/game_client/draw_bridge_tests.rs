#[cfg(test)]
mod model_draw_bridge_tests {
    use super::*;

    fn source(ordinal: u32, name: &str) -> ModelDrawSourceIdentity {
        ModelDrawSourceIdentity {
            runtime_draw_ordinal: ordinal,
            module_name: name.to_string(),
            module_tag: format!("{name}Tag"),
            module_tag_name_key: ordinal + 100,
        }
    }

    fn state(model_name: &str) -> ModelDrawState {
        ModelDrawState {
            source: Default::default(),
            logic_drawable_id: 0,
            model_name: model_name.to_string(),
            world_transform: Matrix3D::IDENTITY,
            render_object_scale: Some(1.0),
            render_object_color: Some(0),
            condition_flags_bits: 0,
            bone_overrides: Vec::new(),
            animation_name: None,
            animation_time: 0.0,
            animation_mode: 0,
            mesh_uv_overrides: Vec::new(),
            sub_object_visibility: Vec::new(),
            weapon_bone_bindings: Default::default(),
        }
    }

    #[test]
    fn object_keyed_model_draw_state_never_conflates_drawable_id() {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let client = TheGameClient::get().expect("game-client bridge");
        let object_id = 9_010_001;
        let unrelated_client_drawable_id = 42;
        client.clear_object_model_draws(object_id);

        client.begin_object_model_draw_frame(object_id);
        client.begin_active_object_model_draw(object_id, source(0, "W3DModelDraw"));
        client.set_active_object_model_draw(object_id, state("BridgeTank"));
        client.commit_active_object_model_draw(object_id, 777);

        let committed = client.object_model_draws(object_id);
        assert_eq!(committed.len(), 1);
        assert_eq!(committed[0].model_name, "BridgeTank");
        assert_eq!(committed[0].logic_drawable_id, 777);
        assert_eq!(committed[0].source.runtime_draw_ordinal, 0);
        assert!(
            visuals
                .drawables
                .lock()
                .expect("drawable state")
                .get(&unrelated_client_drawable_id)
                .is_none(),
            "object-keyed W3D output must not manufacture a client-DrawableID entry"
        );

        client.clear_object_model_draws(object_id);
    }

    #[test]
    fn draw_modules_commit_in_order_and_wrappers_only_mutate_active_state() {
        let client = TheGameClient::get().expect("game-client bridge");
        let object_id = 9_010_002;
        client.clear_object_model_draws(object_id);
        client.begin_object_model_draw_frame(object_id);

        client.begin_active_object_model_draw(object_id, source(0, "First"));
        client.set_active_object_model_draw(object_id, state("FirstModel"));
        client.commit_active_object_model_draw(object_id, 501);

        client.begin_active_object_model_draw(object_id, source(1, "Second"));
        client.set_active_object_model_draw(object_id, state("SecondModel"));
        let mutated = client.with_active_object_model_draw(object_id, |active| {
            active.animation_time = 0.75;
        });
        assert_eq!(mutated, Some(()));
        client.commit_active_object_model_draw(object_id, 501);

        let committed = client.object_model_draws(object_id);
        assert_eq!(committed.len(), 2);
        assert_eq!(committed[0].model_name, "FirstModel");
        assert_eq!(committed[0].animation_time, 0.0);
        assert_eq!(committed[1].model_name, "SecondModel");
        assert_eq!(committed[1].animation_time, 0.75);
        assert_eq!(committed[1].source.runtime_draw_ordinal, 1);

        client.clear_object_model_draws(object_id);
    }

    #[test]
    fn beginning_hidden_or_empty_frame_clears_previous_model_output() {
        let client = TheGameClient::get().expect("game-client bridge");
        let object_id = 9_010_003;
        client.clear_object_model_draws(object_id);

        client.begin_object_model_draw_frame(object_id);
        client.begin_active_object_model_draw(object_id, source(0, "Visible"));
        client.set_active_object_model_draw(object_id, state("VisibleModel"));
        client.commit_active_object_model_draw(object_id, 502);
        assert_eq!(client.object_model_draws(object_id).len(), 1);

        // Drawable::draw invokes this before its hidden/stealth/shroud return.
        client.begin_object_model_draw_frame(object_id);
        assert!(client.object_model_draws(object_id).is_empty());

        client.clear_object_model_draws(object_id);
    }

    #[test]
    fn drawable_pose_for_tree_prefers_seeded_bridge_state() {
        // C++ W3DTreeDraw::reactToTransformChange reads getDrawable() pose
        // (W3DTreeDraw.cpp:115-127). The live Rust module looks up this bridge.
        let client = TheGameClient::get().expect("game-client bridge");
        let drawable_id = 0x00EE_7101;
        let location = Coord3D::new(8.0, 9.0, 1.0);
        client.seed_drawable_pose_for_test(drawable_id, location, 1.25);

        let pose = client
            .drawable_pose_for_tree(drawable_id)
            .expect("seeded tree pose");
        assert_eq!(pose.0, location);
        assert_eq!(pose.1, 1.25);
        assert_eq!(pose.2, 1.0);
        assert!(client.drawable_pose_for_tree(INVALID_ID).is_none());
    }
}
