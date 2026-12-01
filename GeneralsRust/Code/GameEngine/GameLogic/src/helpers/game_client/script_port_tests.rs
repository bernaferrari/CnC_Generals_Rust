#[cfg(test)]
mod script_action_port_tests {
    use super::*;
    use crate::commands::selection::SelectionType;
    use crate::common::{DefaultThingTemplate, KindOf};
    use crate::object::drawable::{Drawable, DrawableExt, DrawableType};
    use crate::system::engine_stores::{new_world_services, with_world_services};

    fn add_local_player(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        index: crate::player::PlayerIndex,
    ) {
        let player = crate::player::Player::new_for_world(index, world);
        world
            .players()
            .write()
            .unwrap()
            .add_player(Arc::new(RwLock::new(player)));
        world
            .players()
            .write()
            .unwrap()
            .set_local_player_index(index);
    }

    fn selectable_object(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        id: ObjectID,
        pos: Coord3D,
    ) -> Arc<RwLock<crate::object::Object>> {
        let mut template = DefaultThingTemplate::new(format!("ScriptActionSelection{id}").into());
        template.add_kind_of(KindOf::AlwaysVisible);
        template.add_kind_of(KindOf::Selectable);
        let object = Arc::new(RwLock::new(crate::object::Object::new_raw(
            Arc::new(template),
            id,
            crate::common::ObjectStatusMaskType::none(),
            None,
        )));
        object.write().unwrap().set_position(&pos).unwrap();
        let drawable = Arc::new(RwLock::new(Drawable::new(
            id,
            id,
            format!("ScriptActionSelectionDrawable{id}"),
            DrawableType::Static,
        )));
        drawable
            .write()
            .unwrap()
            .set_transform(Matrix3D::from_translation(pos));
        let team = Arc::new(RwLock::new(crate::team::Team::new(
            format!("ScriptActionSelectionTeam{id}").into(),
            id.wrapping_add(1),
        )));
        team.write().unwrap().set_controlling_player_id(Some(1));
        with_world_services(world, || {
            let mut guard = object.write().unwrap();
            guard.set_team(Some(Arc::clone(&team))).unwrap();
            guard.set_drawable(Some(drawable));
        });
        world.object_registry().register_object(id, &object);
        object
    }

    fn select_objects(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        ids: Vec<ObjectID>,
    ) {
        world.selection().write().unwrap().initialize_player(1);
        assert!(
            world
                .selection()
                .write()
                .unwrap()
                .get_player_selection(1)
                .unwrap()
                .select_objects(ids, SelectionType::Replace),
            "fixture objects must be selectable"
        );
    }

    #[test]
    fn script_action_exact_world_selection_centroid_uses_owner_world_with_same_id_foreign_active() {
        const FIRST: ObjectID = 0x00D1_A101;
        const SECOND: ObjectID = 0x00D1_A102;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_local_player(&owner, 1);
        add_local_player(&foreign, 1);
        selectable_object(&owner, FIRST, Coord3D::new(10.0, 20.0, 2.0));
        selectable_object(&owner, SECOND, Coord3D::new(30.0, 40.0, 6.0));
        selectable_object(&foreign, FIRST, Coord3D::new(110.0, 120.0, 12.0));
        selectable_object(&foreign, SECOND, Coord3D::new(130.0, 140.0, 16.0));
        select_objects(&owner, vec![FIRST, SECOND]);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        let observed = with_world_services(&foreign, || port.selected_drawable_centroid())
            .expect("owner selection centroid");

        assert_eq!(observed, Coord3D::new(20.0, 30.0, 4.0));
    }

    #[test]
    fn script_action_exact_world_selection_centroid_empty_owner_never_uses_foreign_active_world() {
        const FIRST: ObjectID = 0x00D1_A201;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_local_player(&owner, 1);
        add_local_player(&foreign, 1);
        selectable_object(&foreign, FIRST, Coord3D::new(110.0, 120.0, 12.0));
        select_objects(&foreign, vec![FIRST]);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        let observed = with_world_services(&foreign, || port.selected_drawable_centroid());

        assert_eq!(observed, None);
    }

    fn object_with_drawable(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        id: ObjectID,
    ) -> Arc<RwLock<Drawable>> {
        let drawable = Arc::new(RwLock::new(Drawable::new(
            id,
            id,
            format!("ScriptActionDrawable{id}"),
            DrawableType::Static,
        )));
        let mut object = crate::object::Object::new_test(id, 100.0);
        object.set_drawable(Some(Arc::clone(&drawable)));
        let object = Arc::new(RwLock::new(object));
        world.object_registry().register_object(id, &object);
        drawable
    }

    #[test]
    fn script_action_exact_world_clear_selection_uses_owner_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00D1_A301;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_local_player(&owner, 1);
        add_local_player(&foreign, 1);
        selectable_object(&owner, OBJECT_ID, Coord3D::new(10.0, 20.0, 2.0));
        selectable_object(&foreign, OBJECT_ID, Coord3D::new(110.0, 120.0, 12.0));
        select_objects(&owner, vec![OBJECT_ID]);
        select_objects(&foreign, vec![OBJECT_ID]);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        assert!(with_world_services(&foreign, || port.clear_player_selection(1)));

        assert!(
            owner
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects()
                .is_empty()
        );
        assert_eq!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects(),
            vec![OBJECT_ID]
        );
    }

    #[test]
    fn script_action_exact_world_clear_selection_empty_owner_never_uses_foreign_active_world() {
        const OBJECT_ID: ObjectID = 0x00D1_A401;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_local_player(&owner, 1);
        add_local_player(&foreign, 1);
        selectable_object(&foreign, OBJECT_ID, Coord3D::new(110.0, 120.0, 12.0));
        select_objects(&foreign, vec![OBJECT_ID]);
        owner.selection().write().unwrap().initialize_player(1);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        assert!(with_world_services(&foreign, || port.clear_player_selection(1)));
        assert_eq!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects(),
            vec![OBJECT_ID]
        );
    }

    #[test]
    fn script_action_exact_world_local_player_index_uses_owner_world_with_foreign_active() {
        let owner = new_world_services();
        let foreign = new_world_services();
        add_local_player(&owner, 1);
        add_local_player(&foreign, 2);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        let observed = with_world_services(&foreign, || port.local_player_index());

        assert_eq!(observed, Some(1));
    }

    #[test]
    fn script_action_exact_world_object_sound_uses_owner_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00D1_B101;
        let owner = new_world_services();
        let foreign = new_world_services();
        let owner_drawable = object_with_drawable(&owner, OBJECT_ID);
        let foreign_drawable = object_with_drawable(&foreign, OBJECT_ID);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        assert!(with_world_services(&foreign, || {
            port.set_object_script_sound_enabled(OBJECT_ID, false)
        }));

        assert!(
            !owner_drawable
                .read()
                .unwrap()
                .is_ambient_sound_enabled_from_script()
        );
        assert!(
            foreign_drawable
                .read()
                .unwrap()
                .is_ambient_sound_enabled_from_script()
        );
    }

    #[test]
    fn script_action_exact_world_object_sound_empty_owner_never_uses_foreign_active_world() {
        const OBJECT_ID: ObjectID = 0x00D1_B201;
        let owner = new_world_services();
        let foreign = new_world_services();
        let foreign_drawable = object_with_drawable(&foreign, OBJECT_ID);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        assert!(!with_world_services(&foreign, || {
            port.set_object_script_sound_enabled(OBJECT_ID, false)
        }));
        assert!(
            foreign_drawable
                .read()
                .unwrap()
                .is_ambient_sound_enabled_from_script()
        );
    }

    fn seed_waypoint_chain(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        start_x: f32,
    ) {
        let mut terrain = world.terrain().write().unwrap();
        terrain.admit_waypoint_from_map_for_test(&crate::system::map_loader::MapWaypoint {
            id: 1,
            name: "ScriptActionPathStart".to_string(),
            location: crate::system::map_loader::Coord3D::new(start_x, 5.0, 0.0),
            path_label1: "ScriptActionPath".to_string(),
            path_label2: String::new(),
            path_label3: String::new(),
            bi_directional: false,
        });
        terrain.admit_waypoint_from_map_for_test(&crate::system::map_loader::MapWaypoint {
            id: 2,
            name: "ScriptActionPathEnd".to_string(),
            location: crate::system::map_loader::Coord3D::new(start_x + 10.0, 15.0, 0.0),
            path_label1: "ScriptActionPath".to_string(),
            path_label2: String::new(),
            path_label3: String::new(),
            bi_directional: false,
        });
        terrain.admit_waypoint_link_for_test(1, 2);
    }

    #[test]
    fn script_action_exact_world_waypoint_chain_uses_owner_world_with_same_name_foreign_active() {
        let owner = new_world_services();
        let foreign = new_world_services();
        seed_waypoint_chain(&owner, 20.0);
        seed_waypoint_chain(&foreign, 220.0);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        let observed = with_world_services(&foreign, || {
            port.waypoint_chain_by_name("ScriptActionPathStart", 8)
        });

        assert_eq!(observed.len(), 2);
        assert_eq!(observed[0].x, 20.0);
        assert_eq!(observed[1].x, 30.0);
    }

    #[test]
    fn script_action_exact_world_waypoint_chain_empty_owner_never_uses_foreign_active_world() {
        let owner = new_world_services();
        let foreign = new_world_services();
        seed_waypoint_chain(&foreign, 220.0);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        let observed = with_world_services(&foreign, || {
            port.waypoint_chain_by_name("ScriptActionPathStart", 8)
        });

        assert!(observed.is_empty());
    }

    #[test]
    fn script_action_exact_world_closest_waypoint_uses_owner_world_with_foreign_active() {
        let owner = new_world_services();
        let foreign = new_world_services();
        seed_waypoint_chain(&owner, 20.0);
        seed_waypoint_chain(&foreign, 220.0);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        let observed = with_world_services(&foreign, || {
            port.closest_waypoint_on_path(&Coord3D::new(24.0, 5.0, 0.0), "ScriptActionPath")
        })
        .expect("owner closest waypoint");

        assert_eq!(observed.x, 20.0);
    }

    #[test]
    fn script_action_exact_world_closest_waypoint_empty_owner_never_uses_foreign_active_world() {
        let owner = new_world_services();
        let foreign = new_world_services();
        seed_waypoint_chain(&foreign, 220.0);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        let observed = with_world_services(&foreign, || {
            port.closest_waypoint_on_path(&Coord3D::new(224.0, 5.0, 0.0), "ScriptActionPath")
        });

        assert_eq!(observed, None);
    }

    #[derive(Debug, Default)]
    struct RecordingFx {
        positions: Mutex<Vec<(FXListId, Coord3D)>>,
    }

    impl FXListManagerInterface for RecordingFx {
        fn do_fx_pos(&self, fx_list: FXListId, position: &Coord3D, _matrix: Option<&glam::Mat4>) {
            self.positions.lock().unwrap().push((fx_list, *position));
        }

        fn do_fx_obj(&self, _fx_list: FXListId, _object_id: crate::common::ThingId) {}

        fn do_fx_for_object(&self, _fx_list: FXListId, _object: &crate::object::Object) {}

        fn do_fx_for_host_objects(
            &self,
            _fx_list: FXListId,
            _primary: &crate::helpers::HostFxObjectPose,
            _secondary: Option<&crate::helpers::HostFxObjectPose>,
        ) {
        }
    }

    #[test]
    fn script_action_exact_world_fx_uses_owner_world_manager_with_foreign_active() {
        let owner = new_world_services();
        let foreign = new_world_services();
        let owner_fx = Arc::new(RecordingFx::default());
        let foreign_fx = Arc::new(RecordingFx::default());
        crate::helpers::register_fx_list_manager_on(&owner, owner_fx.clone());
        crate::helpers::register_fx_list_manager_on(&foreign, foreign_fx.clone());

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        let pos = Coord3D::new(7.0, 8.0, 9.0);
        assert!(with_world_services(&foreign, || {
            port.do_fx_at_position("ScriptActionFx", &pos)
        }));

        let owner_positions = owner_fx.positions.lock().unwrap();
        assert_eq!(owner_positions.len(), 1);
        assert_eq!(owner_positions[0].1, pos);
        assert!(foreign_fx.positions.lock().unwrap().is_empty());
    }

    #[test]
    fn script_action_exact_world_fx_empty_owner_never_uses_foreign_active_manager() {
        let owner = new_world_services();
        let foreign = new_world_services();
        let foreign_fx = Arc::new(RecordingFx::default());
        crate::helpers::register_fx_list_manager_on(&foreign, foreign_fx.clone());

        let port = ClientVisualHandle::new(Arc::clone(&owner)).script_action_port();
        let pos = Coord3D::new(7.0, 8.0, 9.0);
        assert!(!with_world_services(&foreign, || {
            port.do_fx_at_position("ScriptActionFx", &pos)
        }));
        assert!(foreign_fx.positions.lock().unwrap().is_empty());
    }

    fn admit_observer_object(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        object: &Arc<RwLock<crate::object::Object>>,
    ) {
        with_world_services(world, || {
            crate::helpers::TheGameLogic::register_object(Arc::clone(object)).unwrap();
        });
    }

    fn prepare_observer_roster(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        members: &[ObjectID],
    ) {
        let player = crate::player::Player::new_for_world(1, world);
        world
            .players()
            .write()
            .unwrap()
            .add_player(Arc::new(RwLock::new(player)));
        world.players().write().unwrap().set_local_player_index(1);
        let prototype = world
            .team_factory()
            .lock()
            .unwrap()
            .init_team_owned("ObserverRoster".into(), "Owner".into(), false, None, Some(1))
            .unwrap();
        {
            let players = world.players().read().unwrap();
            let player = players.get_player(1).unwrap();
            player.write().unwrap().add_team_to_list(prototype);
        }
        let team = world
            .team_factory()
            .lock()
            .unwrap()
            .restore_owned_team_instance("ObserverRoster", 77, Some(1))
            .unwrap();
        team.write().unwrap().restore_owned_members(members);
    }

    fn observer_kind_object(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        id: ObjectID,
        kinds: &[KindOf],
    ) {
        let mut template = DefaultThingTemplate::new(format!("ObserverKindObject{id}").into());
        for kind in kinds {
            template.add_kind_of(*kind);
        }
        let object = Arc::new(RwLock::new(crate::object::Object::new_raw(
            Arc::new(template),
            id,
            crate::common::ObjectStatusMaskType::none(),
            None,
        )));
        admit_observer_object(world, &object);
    }

    fn prepare_observer_scan_world(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        display_name: &str,
        foreign_shape: bool,
    ) {
        const FIRST: ObjectID = 0x00B5_0001;
        const SECOND: ObjectID = 0x00B5_0002;
        prepare_observer_roster(world, &[FIRST, SECOND]);
        if let Some(player) = world.players().read().unwrap().get_player(1).cloned() {
            let mut player = player.write().unwrap();
            player.set_display_name(display_name);
            player.set_player_type(crate::player::PlayerType::Human, false);
        }
        if foreign_shape {
            observer_kind_object(world, FIRST, &[KindOf::Score, KindOf::Structure]);
            observer_kind_object(world, SECOND, &[KindOf::Score, KindOf::Structure]);
        } else {
            observer_kind_object(world, FIRST, &[KindOf::Score]);
            observer_kind_object(world, SECOND, &[KindOf::Score, KindOf::Structure]);
        }
    }

    #[test]
    fn control_bar_observer_roster_uses_owner_world_with_same_id_foreign_active() {
        let owner = new_world_services();
        let foreign = new_world_services();
        prepare_observer_scan_world(&owner, "OwnerObserverPlayer", false);
        prepare_observer_scan_world(&foreign, "ForeignObserverPlayer", true);
        owner
            .game_logic_mutex()
            .lock()
            .unwrap()
            .set_game_mode(crate::system::game_logic::GAME_LAN);
        foreign
            .game_logic_mutex()
            .lock()
            .unwrap()
            .set_game_mode(crate::system::game_logic::GAME_SINGLE_PLAYER);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let scan = with_world_services(&foreign, || port.control_bar_observer_roster_scan())
            .expect("owner observer scan");
        let player = scan
            .players
            .iter()
            .find(|player| player.index == 1)
            .expect("owner player");

        assert!(scan.multiplayer);
        assert_eq!(player.display_name, "OwnerObserverPlayer");
        assert_eq!(player.num_units, 1);
        assert_eq!(player.num_buildings, 1);
    }

    #[test]
    fn control_bar_observer_roster_empty_owner_never_uses_foreign_active_world() {
        let owner = new_world_services();
        let foreign = new_world_services();
        prepare_observer_scan_world(&foreign, "ForeignObserverPlayer", true);
        foreign
            .game_logic_mutex()
            .lock()
            .unwrap()
            .set_game_mode(crate::system::game_logic::GAME_LAN);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let scan = with_world_services(&foreign, || port.control_bar_observer_roster_scan())
            .expect("empty owner scan is authoritative");

        assert!(scan.players.is_empty());
        assert!(!scan.multiplayer);
    }

}
