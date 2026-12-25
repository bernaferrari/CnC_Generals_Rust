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
