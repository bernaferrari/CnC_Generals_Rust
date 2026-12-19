use super::*;
use game_engine::common::{
    ini::INILoadType,
    name_key_generator::NameKeyNamespace,
    thing::{
        module::StaticGameLodLevel, module_factory::ModuleFactory,
        receiving_module_content::ReceivingModuleContent,
    },
};

#[test]
fn receiving_native_failed_drawable_restore_leaves_no_live_roster_node() {
    use crate::drawable::drawable::{BasicDrawableArchive, DrawableModuleArchive};
    use generals_presentation::drawable_state::{DrawableModuleState, ModelDrawContinuation};

    crate::test_support::ensure_ambient_host();
    let mut modules = ModuleFactory::new_receiving(NameKeyNamespace::new());
    gamelogic::contain_module_overrides::register_native_module_data_catalog(&mut modules).unwrap();
    let mut content = ReceivingModuleContent::new(modules);
    let name = "NativeRosterMalformedDecode";
    content
        .load_ini_text(
            &format!("Object {name}\nDraw = W3DDefaultDraw DrawTag\nEnd\nEnd"),
            INILoadType::Overwrite,
        )
        .unwrap();
    let saved = GameClientArchive {
        frame: 37,
        next_drawable_id: 1,
        drawables: vec![GameClientDrawableArchive {
            template_name: name.into(),
            object_id: INVALID_ID,
            drawable: BasicDrawableArchive {
                drawable_id: 1,
                // W3DDefaultDraw has a valid bucket and tag but cannot receive
                // model continuation state. The detached owner must discard it.
                modules: vec![DrawableModuleArchive {
                    identifier: "DrawTag".into(),
                    state: DrawableModuleState::Model(ModelDrawContinuation {
                        recoil: Default::default(),
                        sub_objects: Vec::new(),
                        animation_percent: None,
                    }),
                }],
                ..Default::default()
            },
        }],
        briefing_history: Vec::new(),
        named_timer_flash: None,
    };
    saved.validate().unwrap();
    let mut receiving = GameClient::new().unwrap();
    let policy = ReceivingDrawablePolicy {
        time_of_day: None,
        use_draw_module_lod: true,
        static_game_lod: StaticGameLodLevel::High,
        use_tree_sway: true,
    };
    let error = receiving
        .restore_from_archive_with_receiving_content(&saved, &mut content, policy)
        .unwrap_err();
    assert!(
        error.contains("unregistered drawable module continuation"),
        "{error}"
    );
    assert!(receiving.drawables.native_drawable_order.is_empty());
    assert!(receiving.drawables.drawable_map.is_empty());

    let mut particles = crate::effects::particle_manager::ParticleSystemManager::new();
    let draw_models = receiving.admit_native_draw_frame(false);
    let receiving_frame = receiving.get_frame();
    receiving
        .run_native_draw_particle_phase_with_services(
            &mut particles,
            None,
            &[],
            NativeParticleFrames {
                logic_frame: 1,
                client_frame: receiving_frame,
            },
            draw_models,
            true,
        )
        .unwrap();
    receiving.reset().unwrap();
    let template = content.resolve_template(name).unwrap();
    let next = receiving
        .create_drawable_from_template(template.effective_admission().template())
        .unwrap();
    assert_eq!(receiving.drawables.native_drawable_order, [next]);
}

#[test]
fn staged_drawable_allocation_skips_saved_ids_and_keeps_the_loaded_counter() {
    use crate::drawable::drawable::BasicDrawableArchive;

    crate::test_support::ensure_ambient_host();
    let mut modules = ModuleFactory::new_receiving(NameKeyNamespace::new());
    gamelogic::contain_module_overrides::register_native_module_data_catalog(&mut modules).unwrap();
    let mut content = ReceivingModuleContent::new(modules);
    let name = "DrawableCursorOwner";
    content
        .load_ini_text(&format!("Object {name}\nEnd"), INILoadType::Overwrite)
        .unwrap();
    let archive = GameClientArchive {
        frame: 37,
        next_drawable_id: 1,
        drawables: vec![GameClientDrawableArchive {
            template_name: name.into(),
            object_id: INVALID_ID,
            drawable: BasicDrawableArchive {
                drawable_id: 1,
                ..Default::default()
            },
        }],
        briefing_history: Vec::new(),
        named_timer_flash: None,
    };

    let mut staged = NativeDrawableWorld::new();
    staged.borrow_native().begin_archive_restore(&archive);
    // The saved ID may be ahead of a wrapped cursor when the map is staged.
    let temporary = staged.alloc_drawable_id();
    assert_eq!(temporary, DrawableId(2));
    let mut receiver = GameClient::new().unwrap();
    receiver.install_prepared_native_drawable_world(staged);
    receiver.restore_from_archive_with_receiving_content(
        &archive,
        &mut content,
        ReceivingDrawablePolicy {
            time_of_day: None,
            use_draw_module_lod: true,
            static_game_lod: StaticGameLodLevel::High,
            use_tree_sway: true,
        },
    ).unwrap();
    assert!(receiver.find_drawable_by_id(DrawableId(1)).is_some());
    assert!(receiver.find_drawable_by_id(DrawableId(3)).is_none());
    assert_eq!(receiver.get_drawable_id_counter(), 4);
    assert!(receiver.drawables.reserved_archive_ids.is_none());
}

#[test]
fn receiving_native_loaded_id_reuses_exact_detached_roster_position() {
    crate::test_support::ensure_ambient_host();
    let mut template = ThingTemplate::new();
    template.set_template_name("NativeRosterPosition".into());
    let mut client = GameClient::new().unwrap();
    let first = client.create_drawable_from_template(&template).unwrap();
    let second = client.create_drawable_from_template(&template).unwrap();
    let (mut node, position) = client
        .drawables
        .take_native_drawable_for_load(first)
        .unwrap();
    assert_eq!(position, 1);
    assert_eq!(client.drawables.native_drawable_order, [second]);
    let decoded = DrawableId(177);
    node.set_id(decoded);
    client
        .drawables
        .restore_native_drawable_after_load(decoded, node, position);
    assert_eq!(client.drawables.native_drawable_order, [second, decoded]);
    assert!(!client.drawables.drawable_map.contains_key(&first));
    assert_eq!(
        client
            .drawables
            .drawable_map
            .get(&decoded)
            .unwrap()
            .get_id(),
        decoded
    );
}

#[test]
fn failed_new_restore_clears_stale_drawable_postprocess_order() {
    crate::test_support::ensure_ambient_host();
    let mut client = GameClient::new().unwrap();
    client.pending_drawable_post_process_order = Some(vec![DrawableId(77)]);
    assert!(
        client
            .restore_from_archive(&invalid_drawable_archive())
            .is_err()
    );
    assert!(client.pending_drawable_post_process_order.is_none());
}

#[test]
fn drawable_load_postprocess_uses_archive_order_when_final_roster_is_reversed() {
    crate::test_support::ensure_ambient_host();
    if crate::core::game_client::global_boundary_fixture::run_in_private_child(
        module_path!(),
        "drawable_load_postprocess_uses_archive_order_when_final_roster_is_reversed",
    ) {
        return;
    }

    struct LocalPlayers;
    impl game_engine::common::audio::game_audio::AudioLocalityResolver for LocalPlayers {
        fn get_local_player_index(&self) -> Option<i32> {
            None
        }
        fn is_player_active(&self, _: i32) -> bool {
            false
        }
        fn player_exists(&self, _: i32) -> bool {
            false
        }
        fn has_default_team(&self, _: i32) -> bool {
            false
        }
        fn get_relationship_to_local_team(
            &self,
            _: i32,
            _: i32,
        ) -> game_engine::common::audio::game_audio::AudioLocalityRelationship {
            game_engine::common::audio::game_audio::AudioLocalityRelationship::Neutral
        }
    }

    let mut factory = game_engine::common::thing::ThingFactory::new();
    let template = factory.new_template("NativeLoadPostProcessOrder");
    let mut source = GameClient::new().unwrap();
    let first = source.create_drawable_from_template(&template).unwrap();
    let second = source.create_drawable_from_template(&template).unwrap();
    source
        .find_drawable_by_id_mut(first)
        .unwrap()
        .set_object_id(Some(101));
    source
        .find_drawable_by_id_mut(second)
        .unwrap()
        .set_object_id(Some(202));

    let archive = source.capture_archive().unwrap();
    let old_factory = game_engine::common::thing::get_thing_factory()
        .unwrap()
        .replace(factory);
    let mut receiving = GameClient::new().unwrap();
    receiving.restore_from_archive(&archive).unwrap();
    let final_roster = receiving.drawables.native_drawable_order.clone();
    let pending_order = receiving
        .pending_drawable_post_process_order
        .clone()
        .expect("successful archive restore records its postprocess order");
    let locality =
        game_engine::common::audio::AudioSubmissionLocality::from_resolver(-1, &LocalPlayers);
    let mut visited = Vec::new();
    receiving
        .load_drawable_post_process_with_native_audio(
            None,
            |_| locality,
            |object_id| {
                visited.push(object_id);
                None
            },
        )
        .unwrap();
    let pending_consumed = receiving.pending_drawable_post_process_order.is_none();
    *game_engine::common::thing::get_thing_factory().unwrap() = old_factory;

    // Save walks the live prepend roster (newest first). Load create+restore
    // re-prepends each decoded node, so the final roster is the reverse of the
    // archive postprocess order (C++ Drawable list push_front on birth).
    assert_eq!(pending_order, [second, first]);
    assert_eq!(final_roster, [first, second]);
    assert_eq!(visited, [Some(202), Some(101)]);
    assert!(pending_consumed);
}
