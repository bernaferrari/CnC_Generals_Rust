#[cfg(test)]
mod radius_cursor_port_tests {
    use super::*;
    use crate::commands::selection::{ObjectInfo, ObjectKind, ObjectLookup, SelectionType};
    use crate::common::{DefaultThingTemplate, KindOf};
    use crate::system::engine_stores::{new_world_services, with_world_services};

    fn add_roster_player(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        index: crate::player::PlayerIndex,
        color: Color,
    ) {
        let mut player = crate::player::Player::new_for_world(index, world);
        player.set_colors(color, color);
        world
            .players()
            .write()
            .unwrap()
            .add_player(Arc::new(RwLock::new(player)));
    }

    fn owned_object(id: ObjectID, controller: UnsignedInt) -> Arc<RwLock<crate::object::Object>> {
        let mut template = DefaultThingTemplate::new("RadiusCursorPortObject".into());
        template.add_kind_of(KindOf::AlwaysVisible);
        let object = Arc::new(RwLock::new(crate::object::Object::new_raw(
            Arc::new(template),
            id,
            crate::common::ObjectStatusMaskType::none(),
            None,
        )));
        let team = Arc::new(RwLock::new(crate::team::Team::new(
            format!("RadiusCursorPortTeam{id}").into(),
            id.wrapping_add(1),
        )));
        team.write()
            .unwrap()
            .set_controlling_player_id(Some(controller));
        object.write().unwrap().set_team(Some(team)).unwrap();
        object
    }

    fn admit_object(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        object: &Arc<RwLock<crate::object::Object>>,
    ) {
        with_world_services(world, || {
            crate::helpers::TheGameLogic::register_object(Arc::clone(object)).unwrap();
        });
    }

    fn controlled_test_object(id: ObjectID, controller: UnsignedInt) -> crate::object::Object {
        let mut object = crate::object::Object::new_test(id, 100.0);
        let team = Arc::new(RwLock::new(crate::team::Team::new(
            format!("PendingValidationTeam{id}").into(),
            id.wrapping_add(1),
        )));
        team.write()
            .unwrap()
            .set_controlling_player_id(Some(controller));
        object.set_team(Some(team)).unwrap();
        object
    }

    fn weapon_validation_source(
        id: ObjectID,
        controller: UnsignedInt,
        armed: bool,
    ) -> Arc<RwLock<crate::object::Object>> {
        let mut object = controlled_test_object(id, controller);
        if armed {
            let mut template = crate::weapon::WeaponTemplate::new(format!("PendingWeapon{id}"));
            template.primary_damage = 10.0;
            template.attack_range = 100.0;
            let mut set = crate::weapon::WeaponTemplateSet::new();
            set.set_weapon_template(crate::weapon::WeaponSlotType::Primary, Arc::new(template));
            object.weapon_set.add_weapon_template_set(set);
            object
                .refresh_weapon_set()
                .expect("install pending-validation weapon");
        }
        Arc::new(RwLock::new(object))
    }

    struct PendingReadyPowerModule {
        power_type: crate::object::special_power_types::SpecialPowerType,
        template: crate::object::special_power_template::SpecialPowerTemplate,
    }

    impl crate::modules::SpecialPowerModuleInterface for PendingReadyPowerModule {
        fn activate(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            Ok(())
        }
        fn can_activate(&self) -> bool {
            true
        }
        fn get_power_type(&self) -> u32 {
            self.power_type as u32
        }
        fn get_ready_frame(&self) -> u32 {
            0
        }
        fn is_ready(&self) -> bool {
            true
        }
        fn get_special_power_template(&self) -> Option<Arc<dyn std::any::Any>> {
            None
        }
        fn is_module_for_power(
            &self,
            template: &crate::object::special_power_template::SpecialPowerTemplate,
        ) -> bool {
            template.get_special_power_type() == self.power_type
        }
        fn get_power_name(&self) -> String {
            self.template.get_name().to_string()
        }
        fn get_percent_ready(&self) -> f32 {
            1.0
        }
        fn pause_countdown(&mut self, _pause: bool) {}
        fn mark_special_power_triggered(&mut self, _location: Option<&Coord3D>) {}
    }

    struct PendingReadyPowerBehavior {
        module: PendingReadyPowerModule,
    }

    impl crate::modules::BehaviorModuleInterface for PendingReadyPowerBehavior {
        fn get_special_power(
            &mut self,
        ) -> Option<&mut dyn crate::modules::SpecialPowerModuleInterface> {
            Some(&mut self.module)
        }
        fn get_special_power_module_interface(
            &mut self,
        ) -> Option<&mut dyn crate::modules::SpecialPowerModuleInterface> {
            Some(&mut self.module)
        }
        fn get_special_power_module_interface_const(
            &self,
        ) -> Option<&dyn crate::modules::SpecialPowerModuleInterface> {
            Some(&self.module)
        }
    }

    fn special_power_validation_source(
        id: ObjectID,
        controller: UnsignedInt,
        power_type: crate::object::special_power_types::SpecialPowerType,
        ready: bool,
    ) -> (
        Arc<RwLock<crate::object::Object>>,
        crate::object::special_power_template::SpecialPowerTemplate,
    ) {
        let mut object = controlled_test_object(id, controller);
        let template = crate::object::special_power_template::SpecialPowerTemplate::new(
            format!("PendingValidationPower{power_type:?}"),
            9_700,
        )
        .with_power_type(power_type);
        if ready {
            object.set_special_power_available(power_type, true);
            let behavior: Arc<Mutex<dyn crate::modules::BehaviorModuleInterface>> =
                Arc::new(Mutex::new(PendingReadyPowerBehavior {
                    module: PendingReadyPowerModule {
                        power_type,
                        template: template.clone(),
                    },
                }));
            object.push_behavior_module_for_test(behavior);
        }
        (Arc::new(RwLock::new(object)), template)
    }

    fn cash_hack_target_object(id: ObjectID) -> Arc<RwLock<crate::object::Object>> {
        let mut template = DefaultThingTemplate::new(format!("PendingValidationTarget{id}"));
        template.add_kind_of(KindOf::AlwaysVisible);
        template.add_kind_of(KindOf::Structure);
        template.add_kind_of(KindOf::Capturable);
        template.add_kind_of(KindOf::CashGenerator);
        let mut object = crate::object::Object::new_test(id, 100.0);
        object.set_template_for_test(Arc::new(template));
        let team = Arc::new(RwLock::new(crate::team::Team::new(
            format!("PendingValidationTargetTeam{id}").into(),
            id.wrapping_add(2),
        )));
        object.set_team(Some(team)).unwrap();
        Arc::new(RwLock::new(object))
    }

    fn mark_enemy_relationship(
        source: &Arc<RwLock<crate::object::Object>>,
        target: &Arc<RwLock<crate::object::Object>>,
    ) {
        let (Some(source_team), Some(target_team)) = (
            source.read().unwrap().get_team(),
            target.read().unwrap().get_team(),
        ) else {
            panic!("validation objects must have teams");
        };
        let target_team_id = target_team.read().unwrap().get_id();
        source_team
            .write()
            .unwrap()
            .set_override_team_relationship(target_team_id, Relationship::Enemies);
    }

    #[test]
    fn pending_target_validation_weapon_position_uses_owner_world_with_same_id_foreign_active() {
        const SOURCE_ID: ObjectID = 0x00A7_C590;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(&owner, &weapon_validation_source(SOURCE_ID, 1, true));
        admit_object(&foreign, &weapon_validation_source(SOURCE_ID, 1, false));
        let selection = HashSet::from([SOURCE_ID]);
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();

        let valid = with_world_services(&foreign, || {
            port.pending_fire_weapon_can_target_position(
                Some(1),
                &selection,
                &Coord3D::ZERO,
                None,
                crate::weapon::WeaponSlotType::Primary,
            )
        });
        assert!(valid);
    }

    #[test]
    fn pending_target_validation_weapon_object_uses_owner_world_with_same_id_foreign_active() {
        const SOURCE_ID: ObjectID = 0x00A7_C596;
        const TARGET_ID: ObjectID = 0x00A7_C597;
        let owner = new_world_services();
        let foreign = new_world_services();
        let owner_source = weapon_validation_source(SOURCE_ID, 1, true);
        let foreign_source = weapon_validation_source(SOURCE_ID, 1, false);
        let owner_target = cash_hack_target_object(TARGET_ID);
        mark_enemy_relationship(&owner_source, &owner_target);
        admit_object(&owner, &owner_source);
        admit_object(&owner, &owner_target);
        admit_object(&foreign, &foreign_source);
        admit_object(&foreign, &cash_hack_target_object(TARGET_ID));
        let selection = HashSet::from([SOURCE_ID]);
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();

        let valid = with_world_services(&foreign, || {
            port.pending_fire_weapon_can_target_object(
                Some(1),
                &selection,
                TARGET_ID,
                crate::weapon::WeaponSlotType::Primary,
            )
        });
        assert!(valid);
    }

    #[test]
    fn pending_target_validation_special_power_object_uses_owner_world_with_same_id_foreign_active()
    {
        const SOURCE_ID: ObjectID = 0x00A7_C591;
        const TARGET_ID: ObjectID = 0x00A7_C592;
        let owner = new_world_services();
        let foreign = new_world_services();
        let power_type = crate::object::special_power_types::SpecialPowerType::CashHack;
        let (owner_source, template) =
            special_power_validation_source(SOURCE_ID, 1, power_type, true);
        let (foreign_source, _) = special_power_validation_source(SOURCE_ID, 1, power_type, false);
        owner
            .special_power_store()
            .write()
            .unwrap()
            .add_template(template.clone());
        let owner_target = cash_hack_target_object(TARGET_ID);
        mark_enemy_relationship(&owner_source, &owner_target);
        admit_object(&owner, &owner_source);
        admit_object(&owner, &owner_target);
        admit_object(&foreign, &foreign_source);
        admit_object(&foreign, &cash_hack_target_object(TARGET_ID));
        let selection = HashSet::from([SOURCE_ID]);
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let valid = with_world_services(&foreign, || {
            port.pending_special_power_can_target_object(
                Some(1),
                &selection,
                TARGET_ID,
                template.get_id(),
                INVALID_ID,
                0,
            )
        });
        assert_eq!(valid, Some(true));
    }

    #[test]
    fn pending_target_validation_special_power_position_uses_owner_world_with_same_id_foreign_active()
     {
        const SOURCE_ID: ObjectID = 0x00A7_C593;
        let owner = new_world_services();
        let foreign = new_world_services();
        let power_type = crate::object::special_power_types::SpecialPowerType::SpySatellite;
        let (owner_source, template) =
            special_power_validation_source(SOURCE_ID, 1, power_type, true);
        let (foreign_source, _) = special_power_validation_source(SOURCE_ID, 1, power_type, false);
        owner
            .special_power_store()
            .write()
            .unwrap()
            .add_template(template.clone());
        admit_object(&owner, &owner_source);
        admit_object(&foreign, &foreign_source);
        let selection = HashSet::from([SOURCE_ID]);
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();

        let valid = with_world_services(&foreign, || {
            port.pending_special_power_can_target_position(
                Some(1),
                &selection,
                &Coord3D::ZERO,
                template.get_id(),
                INVALID_ID,
                None,
                0,
            )
        });
        assert_eq!(valid, Some(true));
    }

    #[test]
    fn pending_target_validation_special_power_object_empty_owner_world_fails_closed() {
        const SOURCE_ID: ObjectID = 0x00A7_C594;
        const TARGET_ID: ObjectID = 0x00A7_C595;
        let owner = new_world_services();
        let foreign = new_world_services();
        let power_type = crate::object::special_power_types::SpecialPowerType::CashHack;
        let (foreign_source, template) =
            special_power_validation_source(SOURCE_ID, 1, power_type, true);
        owner
            .special_power_store()
            .write()
            .unwrap()
            .add_template(template.clone());
        let foreign_target = cash_hack_target_object(TARGET_ID);
        mark_enemy_relationship(&foreign_source, &foreign_target);
        admit_object(&foreign, &foreign_source);
        admit_object(&foreign, &foreign_target);
        let selection = HashSet::from([SOURCE_ID]);
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();

        let valid = with_world_services(&foreign, || {
            port.pending_special_power_can_target_object(
                Some(1),
                &selection,
                TARGET_ID,
                template.get_id(),
                INVALID_ID,
                0,
            )
        });
        assert_eq!(valid, Some(false));
    }

    #[test]
    fn owner_facts_use_the_port_world_with_same_id_in_a_foreign_world() {
        const OBJECT_ID: ObjectID = 0x00A7_C501;
        let owner = new_world_services();
        let foreign = new_world_services();
        let owner_color = Color::new(0x11, 0x22, 0x33, 0xff);
        let foreign_color = Color::new(0xdd, 0xcc, 0xbb, 0xff);
        add_roster_player(&owner, 1, owner_color);
        add_roster_player(&foreign, 1, foreign_color);

        admit_object(&owner, &owned_object(OBJECT_ID, 1));
        admit_object(&foreign, &owned_object(OBJECT_ID, 1));

        let port = ClientVisualHandle::new(Arc::clone(&owner)).radius_cursor_port();
        let facts = with_world_services(&foreign, || {
            port.owner_facts(OBJECT_ID)
                .expect("owner object controller facts")
        });
        assert_eq!(facts.player_index, 1);
        assert_eq!(facts.player_color, owner_color);
    }

    fn selectable_owned_object(
        id: ObjectID,
        controller: UnsignedInt,
        position: Coord3D,
    ) -> Arc<RwLock<crate::object::Object>> {
        cycling_object(
            id,
            controller,
            position,
            &[KindOf::AlwaysVisible, KindOf::Selectable],
        )
    }

    fn cycling_object(
        id: ObjectID,
        controller: UnsignedInt,
        position: Coord3D,
        kinds: &[KindOf],
    ) -> Arc<RwLock<crate::object::Object>> {
        let mut template = DefaultThingTemplate::new(format!("ExactSelectionObject{id}").into());
        for kind in kinds {
            template.add_kind_of(*kind);
        }
        let object = Arc::new(RwLock::new(crate::object::Object::new_raw(
            Arc::new(template),
            id,
            crate::common::ObjectStatusMaskType::none(),
            None,
        )));
        let team = Arc::new(RwLock::new(crate::team::Team::new(
            format!("ExactSelectionTeam{id}").into(),
            id.wrapping_add(1),
        )));
        team.write()
            .unwrap()
            .set_controlling_player_id(Some(controller));
        {
            let mut guard = object.write().unwrap();
            guard.set_team(Some(team)).unwrap();
            guard.set_position(&position).unwrap();
        }
        object
    }

    #[test]
    fn selection_region_mutation_uses_the_port_world_with_same_id_in_a_foreign_world() {
        const OBJECT_ID: ObjectID = 0x00A7_C506;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(
            &owner,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(10.0, 10.0, 0.0)),
        );
        admit_object(
            &foreign,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(100.0, 100.0, 0.0)),
        );
        owner.selection().write().unwrap().initialize_player(1);
        foreign.selection().write().unwrap().initialize_player(1);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let changed = with_world_services(&foreign, || {
            port.select_in_region(
                1,
                crate::common::IRegion2D::new(
                    crate::common::ICoord2D::new(0, 0),
                    crate::common::ICoord2D::new(20, 20),
                ),
                SelectionType::Replace,
            )
        });
        assert_eq!(changed, Some(true));
        assert_eq!(port.selected_objects(1), Some(vec![OBJECT_ID]));
        assert!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects()
                .is_empty()
        );
    }

    #[test]
    fn selection_port_fail_closed_when_player_selection_is_uninitialized() {
        let owner = new_world_services();
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        assert_eq!(port.selected_objects(1), None);
        assert_eq!(port.clear_selection(1), None);
        assert_eq!(
            port.select_objects(1, vec![1], SelectionType::Replace),
            None
        );
    }

    #[test]
    fn player_hotkey_squad_port_uses_owner_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C509;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_roster_player(&owner, 1, Color::rgb(10, 20, 30));
        add_roster_player(&foreign, 1, Color::rgb(40, 50, 60));
        admit_object(
            &owner,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(10.0, 10.0, 0.0)),
        );
        admit_object(&foreign, &owned_object(OBJECT_ID, 1));
        owner.session_flags().in_update_frame_plus_one.store(32, std::sync::atomic::Ordering::Relaxed);
        foreign.session_flags().in_update_frame_plus_one.store(72, std::sync::atomic::Ordering::Relaxed);

        let foreign_port = ClientVisualHandle::new(Arc::clone(&foreign)).selection_port();
        assert_eq!(foreign_port.create_player_hotkey_squad(1, 2, &[OBJECT_ID]), Some(()));
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let created = with_world_services(&foreign, || {
            assert_eq!(port.logic_frame(), 31);
            port.create_player_hotkey_squad(1, 2, &[OBJECT_ID, OBJECT_ID + 1])
        });
        assert_eq!(created, Some(()));
        assert_eq!(
            with_world_services(&foreign, || port.player_hotkey_squad_live_objects(1, 2)),
            Some(vec![OBJECT_ID]),
            "foreign same-ID object is not selectable; accidental foreign resolution fails this"
        );
        let owner_player_before_select = owner.players().read().unwrap().get_player(1).unwrap().clone();
        assert_eq!(
            owner_player_before_select
                .read()
                .unwrap()
                .get_hotkey_squad_const(2)
                .expect("owner hotkey squad")
                .get_object_ids()
                .as_slice(),
            &[OBJECT_ID],
            "C++ processCreateTeamGameMessage must reject IDs missing from the owner world"
        );

        let processed = with_world_services(&foreign, || {
            port.process_player_hotkey_squad_selection(1, 2, false)
        });
        assert_eq!(processed, Some(()));
        let owner_player = owner.players().read().unwrap().get_player(1).unwrap().clone();
        let foreign_player = foreign.players().read().unwrap().get_player(1).unwrap().clone();
        assert_eq!(owner_player.read().unwrap().get_current_selection_ids(), vec![OBJECT_ID]);
        assert!(foreign_player.read().unwrap().get_current_selection_ids().is_empty());
    }

    #[test]
    fn player_hotkey_squad_port_empty_owner_world_never_uses_foreign_active_world() {
        const OBJECT_ID: ObjectID = 0x00A7_C50A;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_roster_player(&owner, 1, Color::rgb(10, 20, 30));
        add_roster_player(&foreign, 1, Color::rgb(40, 50, 60));
        admit_object(
            &foreign,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(100.0, 100.0, 0.0)),
        );
        let foreign_port = ClientVisualHandle::new(Arc::clone(&foreign)).selection_port();
        assert_eq!(foreign_port.create_player_hotkey_squad(1, 3, &[OBJECT_ID]), Some(()));
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        assert_eq!(port.create_player_hotkey_squad(1, 3, &[OBJECT_ID]), Some(()));
        assert_eq!(
            with_world_services(&foreign, || port.player_hotkey_squad_live_objects(1, 3)),
            Some(Vec::new())
        );
        assert_eq!(
            with_world_services(&foreign, || port.process_player_hotkey_squad_selection(1, 3, true)),
            Some(())
        );
        let owner_player = owner.players().read().unwrap().get_player(1).unwrap().clone();
        let foreign_player = foreign.players().read().unwrap().get_player(1).unwrap().clone();
        assert!(owner_player.read().unwrap().get_current_selection_ids().is_empty());
        assert!(foreign_player.read().unwrap().get_current_selection_ids().is_empty());
    }

    #[test]
    fn control_group_helpers_use_the_port_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C507;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(
            &owner,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(10.0, 10.0, 0.0)),
        );
        admit_object(
            &foreign,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(100.0, 100.0, 0.0)),
        );
        owner.selection().write().unwrap().initialize_player(1);
        foreign.selection().write().unwrap().initialize_player(1);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let added = with_world_services(&foreign, || {
            port.add_object_to_control_group(1, 3, OBJECT_ID)
        });
        assert_eq!(added, Some(()));
        assert_eq!(port.control_group_objects(1, 3), Some(vec![OBJECT_ID]));
        assert!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_control_group_objects(3)
                .is_empty()
        );

        // Mirror InGameUI::select_control_group's narrow ID operations. Even
        // with the foreign world active, both the group read and replacement
        // selection mutation stay in the owner world.
        let changed = with_world_services(&foreign, || {
            let ids = port.control_group_objects(1, 3)?;
            port.select_objects(1, ids, SelectionType::Replace)
        });
        assert_eq!(changed, Some(true));
        assert_eq!(port.selected_objects(1), Some(vec![OBJECT_ID]));
        assert!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects()
                .is_empty()
        );
    }

    #[test]
    fn selection_info_uses_owner_world_facts_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C508;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(
            &owner,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(10.0, 10.0, 0.0)),
        );
        admit_object(
            &foreign,
            &selectable_owned_object(OBJECT_ID, 2, Coord3D::new(100.0, 100.0, 0.0)),
        );
        owner.selection().write().unwrap().initialize_player(1);
        foreign.selection().write().unwrap().initialize_player(1);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let info = with_world_services(&foreign, || {
            port.selection_info_for_new_selection(1, &[OBJECT_ID])
        })
        .expect("owner-world selection info");
        assert_eq!(info.new_count_mine, 1);
        assert_eq!(info.new_count_civilians, 0);
        assert_eq!(info.new_count_enemies, 0);
    }

    #[test]
    fn selection_info_fail_closed_without_foreign_initialized_player_fallback() {
        let owner = new_world_services();
        let foreign = new_world_services();
        foreign.selection().write().unwrap().initialize_player(1);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        assert!(port.selection_info(1).is_none());
        assert!(port.selection_info_for_new_selection(1, &[1]).is_none());
        assert!(with_world_services(&foreign, || port.selection_info(1)).is_none());
    }

    fn voice_move_object(
        id: ObjectID,
        controller: UnsignedInt,
        event_name: &str,
    ) -> Arc<RwLock<crate::object::Object>> {
        let mut template = DefaultThingTemplate::new(format!("ExactVoiceObject{id}").into());
        template.add_kind_of(KindOf::AlwaysVisible);
        template.set_per_unit_sound(
            "VoiceMove",
            crate::common::audio::AudioEventRts::with_event_name(event_name),
        );
        let object = Arc::new(RwLock::new(crate::object::Object::new_raw(
            Arc::new(template),
            id,
            crate::common::ObjectStatusMaskType::none(),
            None,
        )));
        let team = Arc::new(RwLock::new(crate::team::Team::new(
            format!("ExactVoiceTeam{id}").into(),
            id.wrapping_add(1),
        )));
        team.write()
            .unwrap()
            .set_controlling_player_id(Some(controller));
        object.write().unwrap().set_team(Some(team)).unwrap();
        object
    }

    #[test]
    fn voice_response_uses_the_port_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C509;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(&owner, &voice_move_object(OBJECT_ID, 1, "OwnerVoiceMove"));
        admit_object(
            &foreign,
            &voice_move_object(OBJECT_ID, 1, "ForeignVoiceMove"),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let response = with_world_services(&foreign, || {
            port.voice_response_event(
                &[OBJECT_ID],
                ClientVoiceCommand::Move,
                None,
                false,
                false,
                false,
            )
        });
        assert_eq!(
            response,
            Some(("OwnerVoiceMove".to_string(), OBJECT_ID)),
            "the exact owner object must supply the voice template"
        );
    }

    #[test]
    fn voice_response_empty_owner_world_is_authoritative_with_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C50A;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(
            &foreign,
            &voice_move_object(OBJECT_ID, 1, "ForeignVoiceMove"),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        assert!(
            with_world_services(&foreign, || {
                port.voice_response_event(
                    &[OBJECT_ID],
                    ClientVoiceCommand::Move,
                    None,
                    false,
                    false,
                    false,
                )
            })
            .is_none()
        );
    }

    #[test]
    fn pending_target_relationship_uses_owner_world_team_facts_with_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C50B;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_roster_player(&owner, 1, Color::new(1, 1, 1, 255));
        add_roster_player(&owner, 2, Color::new(2, 2, 2, 255));
        add_roster_player(&foreign, 1, Color::new(3, 3, 3, 255));
        add_roster_player(&foreign, 2, Color::new(4, 4, 4, 255));
        if let Some(player) = owner.players().read().unwrap().get_player(1) {
            player
                .write()
                .unwrap()
                .set_player_relationship_by_index(2, crate::common::Relationship::Enemies);
        }

        admit_object(&owner, &owned_object(OBJECT_ID, 2));
        admit_object(&foreign, &owned_object(OBJECT_ID, 2));

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let relationship = with_world_services(&foreign, || {
            port.player_relationship_to_object(1, OBJECT_ID)
        });
        assert_eq!(relationship, Some(crate::common::Relationship::Enemies));
    }

    #[test]
    fn pending_target_relationship_empty_owner_world_fails_closed_with_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C50C;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_roster_player(&foreign, 1, Color::new(3, 3, 3, 255));
        add_roster_player(&foreign, 2, Color::new(4, 4, 4, 255));
        admit_object(&foreign, &owned_object(OBJECT_ID, 2));

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        assert!(
            with_world_services(&foreign, || {
                port.player_relationship_to_object(1, OBJECT_ID)
            })
            .is_none()
        );
    }

    struct SelectedLookup {
        id: ObjectID,
    }

    impl ObjectLookup for SelectedLookup {
        fn get_object_info(&self, id: ObjectID) -> Option<ObjectInfo> {
            (id == self.id).then(|| ObjectInfo {
                id,
                drawable_id: None,
                position: Coord3D::new(0.0, 0.0, 0.0),
                owner_id: 1,
                kind: ObjectKind::Vehicle,
                is_alive: true,
                is_selectable: true,
                is_controllable: true,
                is_crate: false,
                is_garrisonable_building: false,
            })
        }

        fn get_objects_in_region(&self, _: &crate::common::IRegion2D) -> Vec<ObjectID> {
            vec![self.id]
        }

        fn get_all_objects(&self) -> Vec<ObjectID> {
            vec![self.id]
        }

        fn get_object_position(&self, id: ObjectID) -> Option<Coord3D> {
            (id == self.id).then(|| Coord3D::new(0.0, 0.0, 0.0))
        }

        fn is_object_alive(&self, id: ObjectID) -> bool {
            id == self.id
        }

        fn is_object_visible_to_player(&self, _: Int, object_id: ObjectID) -> bool {
            object_id == self.id
        }

        fn is_object_detected_by_player(&self, _: Int, object_id: ObjectID) -> bool {
            object_id == self.id
        }

        fn get_object_owner(&self, id: ObjectID) -> Option<Int> {
            (id == self.id).then_some(1)
        }

        fn get_object_kind(&self, id: ObjectID) -> Option<ObjectKind> {
            (id == self.id).then_some(ObjectKind::Vehicle)
        }

        fn can_player_control(&self, player_id: Int, object_id: ObjectID) -> bool {
            player_id == 1 && object_id == self.id
        }

        fn player_relationship_to_object(
            &self,
            player_id: Int,
            object_id: ObjectID,
        ) -> crate::common::Relationship {
            if player_id == 1 && object_id == self.id {
                crate::common::Relationship::Allies
            } else {
                crate::common::Relationship::Neutral
            }
        }

        fn set_object_selected(&self, _: ObjectID, _: bool) {}
    }

    #[test]
    fn first_selection_uses_the_port_world_with_a_foreign_world_active() {
        const OWNER_OBJECT: ObjectID = 0x00A7_C502;
        const FOREIGN_OBJECT: ObjectID = 0x00A7_C503;
        let owner = new_world_services();
        let foreign = new_world_services();

        for (world, id) in [(&owner, OWNER_OBJECT), (&foreign, FOREIGN_OBJECT)] {
            let mut selection = world.selection().write().unwrap();
            selection.set_object_lookup(Arc::new(SelectedLookup { id }));
            selection.initialize_player(1);
            assert!(
                selection
                    .get_player_selection(1)
                    .unwrap()
                    .select_objects(vec![id], SelectionType::Replace)
            );
        }

        let port = ClientVisualHandle::new(Arc::clone(&owner)).radius_cursor_port();
        let selected = with_world_services(&foreign, || port.first_selected_object(1));
        assert_eq!(selected, Some(OWNER_OBJECT));
    }

    #[derive(Debug)]
    struct GuardRangeAi;

    impl crate::modules::AIUpdateInterface for GuardRangeAi {
        fn update(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            Ok(())
        }

        fn is_moving(&self) -> bool {
            false
        }

        fn is_idle(&self) -> bool {
            true
        }

        fn set_movement_target(&mut self, _target: &Coord3D) -> Result<(), String> {
            Ok(())
        }
    }

    fn core_guard_object(
        id: ObjectID,
        runtime: &Arc<crate::system::engine_stores::EngineStores>,
    ) -> Arc<RwLock<crate::object::Object>> {
        let object = owned_object(id, 1);
        {
            let mut guard = object.write().unwrap();
            guard.set_vision_range(100.0);
            guard.set_ai_update_interface(Some(Arc::new(std::sync::Mutex::new(GuardRangeAi))));
            guard.bind_pathfinding_owner(runtime).unwrap();
        }
        runtime
            .services()
            .object_registry()
            .register_object(id, &object);
        object
    }

    #[test]
    fn guard_radius_uses_the_objects_owning_core_ai_with_a_foreign_world_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C504;
        let owner = Arc::new(crate::system::engine_stores::EngineStores::new_for_world());
        let foreign = Arc::new(crate::system::engine_stores::EngineStores::new_for_world());
        owner.ai().write().unwrap().update_ai_data(|data| {
            data.guard_inner_modifier_ai = 2.0;
        });
        foreign.ai().write().unwrap().update_ai_data(|data| {
            data.guard_inner_modifier_ai = 7.0;
        });
        core_guard_object(OBJECT_ID, &owner);
        core_guard_object(OBJECT_ID, &foreign);

        let port = ClientVisualHandle::new(Arc::clone(owner.services())).radius_cursor_port();
        let radius = crate::system::engine_stores::with_active_stores(&foreign, || {
            port.guard_radius(OBJECT_ID)
        });
        assert_eq!(radius, Some(200.0));
    }

    #[test]
    fn guard_radius_without_a_core_runtime_fails_closed_for_host_worlds() {
        const OBJECT_ID: ObjectID = 0x00A7_C505;
        let owner = new_world_services();
        admit_object(&owner, &owned_object(OBJECT_ID, 1));

        let port = ClientVisualHandle::new(Arc::clone(&owner)).radius_cursor_port();
        assert_eq!(port.guard_radius(OBJECT_ID), None);
    }

    const SHORTCUT_TEMPLATE_ID: UnsignedInt = 0x5A01;
    const SHORTCUT_POWER_TYPE: crate::object::special_power_types::SpecialPowerType =
        crate::object::special_power_types::SpecialPowerType::CarpetBomb;

    fn shortcut_template() -> Arc<crate::object::special_power_template::SpecialPowerTemplate> {
        Arc::new(
            crate::object::special_power_template::SpecialPowerTemplate::new(
                "RadiusCursorShortcutPower".into(),
                SHORTCUT_TEMPLATE_ID,
            )
            .with_power_type(SHORTCUT_POWER_TYPE)
            .with_shortcut_power(true),
        )
    }

    fn prepare_shortcut_world(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        members: &[ObjectID],
    ) -> Arc<crate::object::special_power_template::SpecialPowerTemplate> {
        add_roster_player(world, 1, Color::default());
        world.players().write().unwrap().set_local_player_index(1);
        let template = shortcut_template();
        world
            .special_power_store()
            .write()
            .unwrap()
            .add_template((*template).clone());
        let prototype = world
            .team_factory()
            .lock()
            .unwrap()
            .init_team_owned(
                "ShortcutRoster".into(),
                "Owner".into(),
                false,
                None,
                Some(1),
            )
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
            .restore_owned_team_instance("ShortcutRoster", 77, Some(1))
            .unwrap();
        team.write().unwrap().restore_owned_members(members);
        template
    }

    fn shortcut_object(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        id: ObjectID,
        template: &Arc<crate::object::special_power_template::SpecialPowerTemplate>,
        ready_frame: UnsignedInt,
        script_only: bool,
        status: crate::common::ObjectStatusMaskType,
    ) -> Arc<RwLock<crate::object::Object>> {
        let mut thing = DefaultThingTemplate::new(format!("ShortcutObject{id}").into());
        thing.add_kind_of(KindOf::AlwaysVisible);
        let object = Arc::new(RwLock::new(crate::object::Object::new_raw(
            Arc::new(thing),
            id,
            status,
            None,
        )));
        {
            let mut guard = object.write().unwrap();
            guard.set_special_power_available(SHORTCUT_POWER_TYPE, true);
            let mut data = crate::object::special_power_module::SpecialPowerModuleData::default();
            data.special_power_template = Some(Arc::clone(template));
            data.scripted_special_power_only = script_only;
            let mut module = crate::object::special_power_module::SpecialPowerModule::new(id, data);
            module.set_ready_frame(ready_frame);
            let module: Arc<std::sync::Mutex<dyn crate::modules::BehaviorModuleInterface>> =
                Arc::new(std::sync::Mutex::new(module));
            guard.push_behavior_module_for_test(module);
        }
        admit_object(world, &object);
        object
    }

    #[test]
    fn most_ready_shortcut_object_uses_exact_world_roster_order_for_ready_objects() {
        const ROSTER_FIRST: ObjectID = 200;
        const ROSTER_SECOND: ObjectID = 100;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_roster_player(&foreign, 1, Color::default());
        let template = prepare_shortcut_world(&owner, &[ROSTER_FIRST, ROSTER_SECOND]);
        shortcut_object(
            &owner,
            ROSTER_FIRST,
            &template,
            0,
            false,
            crate::common::ObjectStatusMaskType::empty(),
        );
        shortcut_object(
            &owner,
            ROSTER_SECOND,
            &template,
            0,
            false,
            crate::common::ObjectStatusMaskType::empty(),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).radius_cursor_port();
        let selected = with_world_services(&foreign, || {
            port.most_ready_shortcut_object(SHORTCUT_TEMPLATE_ID)
        });
        assert_eq!(selected, Some(ROSTER_FIRST));
    }

    #[test]
    fn most_ready_shortcut_object_applies_script_only_disabled_and_status_filters() {
        const SCRIPT_ONLY: ObjectID = 300;
        const UNDER_CONSTRUCTION: ObjectID = 310;
        const SOLD: ObjectID = 320;
        const DISABLED: ObjectID = 400;
        const FUTURE_READY: ObjectID = 500;
        let owner = new_world_services();
        let template = prepare_shortcut_world(
            &owner,
            &[
                SCRIPT_ONLY,
                UNDER_CONSTRUCTION,
                SOLD,
                DISABLED,
                FUTURE_READY,
            ],
        );
        shortcut_object(
            &owner,
            SCRIPT_ONLY,
            &template,
            0,
            true,
            crate::common::ObjectStatusMaskType::empty(),
        );
        shortcut_object(
            &owner,
            UNDER_CONSTRUCTION,
            &template,
            0,
            false,
            crate::common::ObjectStatusMaskType::UNDER_CONSTRUCTION,
        );
        shortcut_object(
            &owner,
            SOLD,
            &template,
            0,
            false,
            crate::common::ObjectStatusMaskType::SOLD,
        );
        let disabled = shortcut_object(
            &owner,
            DISABLED,
            &template,
            0,
            false,
            crate::common::ObjectStatusMaskType::empty(),
        );
        disabled
            .write()
            .unwrap()
            .set_disabled(crate::common::DisabledType::DisabledScriptDisabled);
        shortcut_object(
            &owner,
            FUTURE_READY,
            &template,
            50,
            false,
            crate::common::ObjectStatusMaskType::empty(),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).radius_cursor_port();
        assert_eq!(
            port.most_ready_shortcut_object(SHORTCUT_TEMPLATE_ID),
            Some(FUTURE_READY)
        );
    }

    #[test]
    fn selection_queries_use_owner_world_facts_with_same_id_foreign_active() {
        const SEED: ObjectID = 0x00A7_C520;
        const MATCH: ObjectID = 0x00A7_C521;
        let owner = new_world_services();
        let foreign = new_world_services();

        fn query_object(
            id: ObjectID,
            controller: UnsignedInt,
            template_name: &str,
            infantry: bool,
        ) -> Arc<RwLock<crate::object::Object>> {
            let mut template = DefaultThingTemplate::new(template_name.into());
            template.add_kind_of(KindOf::AlwaysVisible);
            template.add_kind_of(KindOf::Selectable);
            if infantry {
                template.add_kind_of(KindOf::Infantry);
            }
            let object = Arc::new(RwLock::new(crate::object::Object::new_raw(
                Arc::new(template),
                id,
                crate::common::ObjectStatusMaskType::none(),
                None,
            )));
            let team = Arc::new(RwLock::new(crate::team::Team::new(
                format!("SelectionQueryTeam{id}{controller}").into(),
                id.wrapping_add(controller),
            )));
            team.write()
                .unwrap()
                .set_controlling_player_id(Some(controller));
            object.write().unwrap().set_team(Some(team)).unwrap();
            object
        }

        admit_object(&owner, &query_object(SEED, 1, "OwnerTank", true));
        admit_object(&owner, &query_object(MATCH, 1, "OwnerTank", true));
        admit_object(&foreign, &query_object(SEED, 2, "ForeignTank", false));
        admit_object(&foreign, &query_object(MATCH, 2, "ForeignTank", false));
        owner.selection().write().unwrap().initialize_player(1);
        foreign.selection().write().unwrap().initialize_player(1);
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();

        let (select_all, matching, controllable, any_infantry, all_infantry) =
            with_world_services(&foreign, || {
                assert_eq!(
                    port.select_objects(1, vec![SEED], SelectionType::Replace),
                    Some(true)
                );
                (
                    port.select_all_unit_ids(1, 0, 0, None),
                    port.matching_units_for_current_selection(1, None),
                    port.selected_objects_controllable(1),
                    port.selected_objects_kind_of(1, KindOf::Infantry, false),
                    port.selected_objects_kind_of(1, KindOf::Infantry, true),
                )
            });

        assert_eq!(select_all, Some(vec![MATCH]));
        let matching = matching.expect("matching result");
        assert!(matching.has_local_seed);
        assert_eq!(matching.object_ids, vec![MATCH]);
        assert_eq!(controllable, Some(true));
        assert_eq!(any_infantry, Some(true));
        assert_eq!(all_infantry, Some(true));
        assert!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects()
                .is_empty()
        );
    }

    #[test]
    fn selection_cycling_unit_uses_owner_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C540;
        let owner = new_world_services();
        let foreign = new_world_services();
        let owner_position = Coord3D::new(10.0, 20.0, 0.0);
        admit_object(
            &owner,
            &selectable_owned_object(OBJECT_ID, 1, owner_position),
        );
        admit_object(
            &foreign,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(100.0, 200.0, 0.0)),
        );
        owner.selection().write().unwrap().initialize_player(1);
        foreign.selection().write().unwrap().initialize_player(1);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let target = with_world_services(&foreign, || port.select_cycled_unit(1, true))
            .expect("owner-world cycle target");
        assert_eq!(target.object_id, OBJECT_ID);
        assert_eq!(target.position, owner_position);
        assert_eq!(port.selected_objects(1), Some(vec![OBJECT_ID]));
        assert!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects()
                .is_empty()
        );
    }

    #[test]
    fn selection_cycling_worker_uses_owner_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C541;
        let owner = new_world_services();
        let foreign = new_world_services();
        let owner_position = Coord3D::new(30.0, 40.0, 0.0);
        let kinds = [KindOf::AlwaysVisible, KindOf::Selectable, KindOf::Dozer];
        admit_object(
            &owner,
            &cycling_object(OBJECT_ID, 1, owner_position, &kinds),
        );
        admit_object(
            &foreign,
            &cycling_object(OBJECT_ID, 1, Coord3D::new(300.0, 400.0, 0.0), &kinds),
        );
        owner.selection().write().unwrap().initialize_player(1);
        foreign.selection().write().unwrap().initialize_player(1);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let target = with_world_services(&foreign, || port.select_cycled_worker(1, true))
            .expect("owner-world worker cycle target");
        assert_eq!(target.object_id, OBJECT_ID);
        assert_eq!(target.position, owner_position);
        assert_eq!(port.selected_objects(1), Some(vec![OBJECT_ID]));
        assert!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects()
                .is_empty()
        );
    }

    #[test]
    fn selection_cycling_empty_owner_world_never_uses_foreign_active_world() {
        const OBJECT_ID: ObjectID = 0x00A7_C542;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(
            &foreign,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(100.0, 100.0, 0.0)),
        );
        owner.selection().write().unwrap().initialize_player(1);
        foreign.selection().write().unwrap().initialize_player(1);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let (unit, worker) = with_world_services(&foreign, || {
            (
                port.select_cycled_unit(1, true),
                port.select_cycled_worker(1, true),
            )
        });
        assert_eq!(unit, None);
        assert_eq!(worker, None);
        assert_eq!(port.selected_objects(1), Some(Vec::new()));
        assert!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects()
                .is_empty()
        );
    }

    #[test]
    fn selection_cycling_next_and_prev_preserve_existing_roster_direction() {
        const FIRST: ObjectID = 0x00A7_C543;
        const SECOND: ObjectID = 0x00A7_C544;
        const THIRD: ObjectID = 0x00A7_C545;
        let owner = new_world_services();
        for id in [FIRST, SECOND, THIRD] {
            admit_object(
                &owner,
                &selectable_owned_object(id, 1, Coord3D::new(id as f32, 0.0, 0.0)),
            );
        }
        owner.selection().write().unwrap().initialize_player(1);
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();

        assert_eq!(
            port.select_cycled_unit(1, true)
                .map(|target| target.object_id),
            Some(THIRD)
        );
        assert_eq!(
            port.select_cycled_unit(1, true)
                .map(|target| target.object_id),
            Some(SECOND)
        );
        assert_eq!(
            port.select_cycled_unit(1, false)
                .map(|target| target.object_id),
            Some(THIRD)
        );
    }

    #[test]
    fn selection_cycling_worker_previous_preserves_cpp_mobile_requirement() {
        const OBJECT_ID: ObjectID = 0x00A7_C546;
        let owner = new_world_services();
        admit_object(
            &owner,
            &cycling_object(
                OBJECT_ID,
                1,
                Coord3D::new(50.0, 60.0, 0.0),
                &[
                    KindOf::AlwaysVisible,
                    KindOf::Selectable,
                    KindOf::Dozer,
                    KindOf::Immobile,
                ],
            ),
        );
        owner.selection().write().unwrap().initialize_player(1);
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();

        assert_eq!(
            port.select_cycled_worker(1, true)
                .map(|target| target.object_id),
            Some(OBJECT_ID)
        );
        assert_eq!(port.clear_selection(1), Some(()));
        assert_eq!(port.select_cycled_worker(1, false), None);
    }

    #[test]
    fn selection_idle_worker_uses_owner_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C550;
        let owner = new_world_services();
        let foreign = new_world_services();
        let owner_position = Coord3D::new(11.0, 21.0, 0.0);
        admit_object(
            &owner,
            &selectable_owned_object(OBJECT_ID, 1, owner_position),
        );
        admit_object(
            &foreign,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(111.0, 221.0, 0.0)),
        );
        owner.selection().write().unwrap().initialize_player(1);
        foreign.selection().write().unwrap().initialize_player(1);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let target =
            with_world_services(&foreign, || port.select_next_idle_worker(1, &[OBJECT_ID]))
                .expect("owner-world idle-worker target");
        assert_eq!(target.object_id, OBJECT_ID);
        assert_eq!(target.position, owner_position);
        assert_eq!(port.selected_objects(1), Some(vec![OBJECT_ID]));
        assert!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects()
                .is_empty()
        );
    }

    #[test]
    fn selection_idle_worker_empty_owner_world_never_uses_foreign_active_world() {
        const OBJECT_ID: ObjectID = 0x00A7_C551;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(
            &foreign,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(100.0, 100.0, 0.0)),
        );
        owner.selection().write().unwrap().initialize_player(1);
        foreign.selection().write().unwrap().initialize_player(1);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        assert!(
            with_world_services(&foreign, || {
                port.select_next_idle_worker(1, &[OBJECT_ID])
            })
            .is_none()
        );
        assert_eq!(port.selected_objects(1), Some(Vec::new()));
        assert!(
            foreign
                .selection()
                .read()
                .unwrap()
                .get_player_selection_ref(1)
                .unwrap()
                .get_selected_objects()
                .is_empty()
        );
    }

    #[test]
    fn selection_idle_worker_cycles_in_ui_list_order_and_selects_container() {
        const FIRST: ObjectID = 0x00A7_C552;
        const SECOND: ObjectID = 0x00A7_C553;
        const CONTAINER: ObjectID = 0x00A7_C554;
        let owner = new_world_services();
        let kinds = [KindOf::AlwaysVisible, KindOf::Selectable, KindOf::Dozer];
        let first = cycling_object(FIRST, 1, Coord3D::new(10.0, 0.0, 0.0), &kinds);
        let second = cycling_object(SECOND, 1, Coord3D::new(20.0, 0.0, 0.0), &kinds);
        let container = selectable_owned_object(CONTAINER, 1, Coord3D::new(30.0, 0.0, 0.0));
        admit_object(&owner, &first);
        admit_object(&owner, &second);
        admit_object(&owner, &container);
        second
            .write()
            .unwrap()
            .set_contained_by(Some(CONTAINER))
            .unwrap();
        owner.selection().write().unwrap().initialize_player(1);
        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let idle = [SECOND, FIRST];

        // C++ starts at the first idle-list entry for an empty/unrelated selection.
        let target = port
            .select_next_idle_worker(1, &idle)
            .expect("first idle target");
        assert_eq!(target.object_id, CONTAINER);
        assert_eq!(target.position, Coord3D::new(30.0, 0.0, 0.0));
        assert_eq!(port.selected_objects(1), Some(vec![CONTAINER]));

        // The container selection is not the worker's cycle identity, so the
        // next click restarts at the idle-list head exactly as the C++ scan does.
        let target = port
            .select_next_idle_worker(1, &idle)
            .expect("container restart target");
        assert_eq!(target.object_id, CONTAINER);

        // Selecting the worker identity itself advances one entry in UI list order.
        assert_eq!(
            port.select_objects(1, vec![SECOND], SelectionType::Replace),
            Some(true)
        );
        let target = port
            .select_next_idle_worker(1, &idle)
            .expect("advanced idle target");
        assert_eq!(target.object_id, FIRST);
        assert_eq!(target.position, Coord3D::new(10.0, 0.0, 0.0));
        assert_eq!(port.selected_objects(1), Some(vec![FIRST]));
    }

    #[test]
    fn selection_object_facts_use_owner_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_C530;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(
            &owner,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(10.0, 20.0, 0.0)),
        );
        admit_object(
            &foreign,
            &selectable_owned_object(OBJECT_ID, 2, Coord3D::new(100.0, 200.0, 0.0)),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let facts = with_world_services(&foreign, || port.selection_object_facts(1));
        let fact = facts
            .iter()
            .find(|fact| fact.object_id == OBJECT_ID)
            .expect("owner-world selection fact");
        assert_eq!(fact.position, Coord3D::new(10.0, 20.0, 0.0));
        assert_eq!(fact.controlling_player_id, Some(1));
        assert!(fact.locally_controlled);
        assert!(fact.selectable);
        assert!(fact.kind_selectable);
        assert!(!fact.hidden_for_player);
        assert_eq!(
            fact.template_name,
            format!("ExactSelectionObject{OBJECT_ID}")
        );
    }

    #[test]
    fn selection_object_facts_empty_owner_world_never_uses_foreign_active_world() {
        const OBJECT_ID: ObjectID = 0x00A7_C531;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(
            &foreign,
            &selectable_owned_object(OBJECT_ID, 1, Coord3D::new(100.0, 100.0, 0.0)),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let facts = with_world_services(&foreign, || port.selection_object_facts(1));
        assert!(facts.is_empty());
    }

    #[derive(Debug)]
    struct ActionAdmissionContain {
        admission: crate::modules::ContainAdmissionTarget,
        valid: bool,
        objects: Vec<ObjectID>,
    }

    impl crate::modules::ContainModuleInterface for ActionAdmissionContain {
        fn can_contain(&self, _object_id: ObjectID) -> bool {
            self.valid
        }
        fn contain_object(&mut self, object_id: ObjectID) -> Result<(), String> {
            self.objects.push(object_id);
            Ok(())
        }
        fn release_object(&mut self, object_id: ObjectID) -> Result<(), String> {
            self.objects.retain(|id| *id != object_id);
            Ok(())
        }
        fn get_contained_objects(&self) -> std::borrow::Cow<'_, [ObjectID]> {
            std::borrow::Cow::Borrowed(&self.objects)
        }
        fn get_contained_count(&self) -> usize {
            self.objects.len()
        }
        fn get_max_capacity(&self) -> usize {
            1
        }
        fn admission_target(&self) -> crate::modules::ContainAdmissionTarget {
            self.admission
        }
        fn is_valid_container_for_with_owner(
            &self,
            _passenger: &crate::object::Object,
            _owner: &crate::object::Object,
            _check_capacity: bool,
        ) -> bool {
            self.valid
        }
        fn is_passenger_allowed_to_fire(&self, _id: Option<ObjectID>) -> bool {
            self.valid
        }
    }

    fn install_action_contain(
        object: &Arc<RwLock<crate::object::Object>>,
        admission: crate::modules::ContainAdmissionTarget,
        valid: bool,
    ) {
        let contain: Arc<Mutex<dyn crate::modules::ContainModuleInterface>> =
            Arc::new(Mutex::new(ActionAdmissionContain {
                admission,
                valid,
                objects: Vec::new(),
            }));
        object.write().unwrap().set_contain(Some(contain));
    }

    fn action_passenger_object(id: ObjectID, controller: UnsignedInt) -> Arc<RwLock<crate::object::Object>> {
        let object = cycling_object(
            id,
            controller,
            Coord3D::new(1.0, 1.0, 0.0),
            &[KindOf::AlwaysVisible, KindOf::Infantry],
        );
        let mut template = DefaultThingTemplate::new(format!("ExactActionPassenger{id}").into());
        template.add_kind_of(KindOf::AlwaysVisible);
        template.add_kind_of(KindOf::Infantry);
        template
            .parse_object_fields_from_ini(&std::collections::HashMap::from([(
                "TransportSlotCount".to_string(),
                "1".to_string(),
            )]))
            .expect("passenger transport slots parse");
        object
            .write()
            .unwrap()
            .set_template_for_test(Arc::new(template));
        object
    }

    fn action_container_world(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        target_id: ObjectID,
        child_id: ObjectID,
        passenger_id: ObjectID,
        child_valid: bool,
    ) {
        let passenger = action_passenger_object(passenger_id, 1);
        let target = cycling_object(
            target_id,
            1,
            Coord3D::new(5.0, 5.0, 0.0),
            &[KindOf::AlwaysVisible, KindOf::Vehicle],
        );
        let child = cycling_object(
            child_id,
            1,
            Coord3D::new(6.0, 6.0, 0.0),
            &[KindOf::AlwaysVisible, KindOf::Vehicle],
        );
        install_action_contain(
            &target,
            crate::modules::ContainAdmissionTarget::ActiveFirstChild(child_id),
            false,
        );
        install_action_contain(
            &child,
            crate::modules::ContainAdmissionTarget::LiteralOwner,
            child_valid,
        );
        child
            .write()
            .unwrap()
            .set_contained_by(Some(target_id))
            .unwrap();
        admit_object(world, &passenger);
        admit_object(world, &target);
        admit_object(world, &child);
    }

    #[test]
    fn context_action_enter_admission_child_uses_owner_world_with_same_id_foreign_active() {
        const PASSENGER_ID: ObjectID = 0x00C7_B001;
        const TARGET_ID: ObjectID = 0x00C7_B002;
        const CHILD_ID: ObjectID = 0x00C7_B003;
        let owner = new_world_services();
        let foreign = new_world_services();
        action_container_world(&owner, TARGET_ID, CHILD_ID, PASSENGER_ID, true);
        action_container_world(&foreign, TARGET_ID, CHILD_ID, PASSENGER_ID, false);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([PASSENGER_ID]);
        let observed = with_world_services(&foreign, || {
            port.selection_can_enter_target(Some(1), &selection, TARGET_ID)
        });
        assert!(observed);
    }

    #[test]
    fn context_action_enter_admission_child_empty_owner_world_never_uses_foreign_active_world() {
        const PASSENGER_ID: ObjectID = 0x00C7_B101;
        const TARGET_ID: ObjectID = 0x00C7_B102;
        const CHILD_ID: ObjectID = 0x00C7_B103;
        let owner = new_world_services();
        let foreign = new_world_services();
        action_container_world(&foreign, TARGET_ID, CHILD_ID, PASSENGER_ID, true);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([PASSENGER_ID]);
        let observed = with_world_services(&foreign, || {
            port.selection_can_enter_target(Some(1), &selection, TARGET_ID)
        });
        assert!(!observed);
    }

    #[derive(Debug)]
    struct ExactCollisionProbe;

    impl crate::object::collide::CollideModule for ExactCollisionProbe {
        fn on_collide(
            &mut self,
            _other: Option<&dyn crate::object::collide::GameObject>,
            _loc: &crate::object::collide::Coord3D,
            _normal: &crate::object::collide::Coord3D,
        ) -> Result<(), crate::object::collide::CollisionError> {
            Ok(())
        }
        fn would_like_to_collide_with(&self, other: &dyn crate::object::collide::GameObject) -> bool {
            other.get_position().x < 50.0
        }
        fn is_hijacked_vehicle_crate_collide(&self) -> bool {
            true
        }
        fn is_sabotage_building_crate_collide(&self) -> bool {
            true
        }
        fn is_car_bomb_crate_collide(&self) -> bool {
            true
        }
    }

    fn action_collision_world(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        source_id: ObjectID,
        target_id: ObjectID,
        target_x: f32,
    ) {
        let source = cycling_object(
            source_id,
            1,
            Coord3D::new(1.0, 1.0, 0.0),
            &[KindOf::AlwaysVisible],
        );
        let target = cycling_object(
            target_id,
            2,
            Coord3D::new(target_x, 1.0, 0.0),
            &[KindOf::AlwaysVisible, KindOf::Vehicle],
        );
        mark_enemy_relationship(&source, &target);
        admit_object(world, &source);
        admit_object(world, &target);
        world
            .logic_managers()
            .collision_manager
            .register_collide_module(source_id, Box::new(ExactCollisionProbe))
            .expect("register exact collision probe");
    }

    #[test]
    fn context_action_collision_leaf_checks_use_owner_world_with_same_id_foreign_active() {
        const SOURCE_ID: ObjectID = 0x00C7_B201;
        const TARGET_ID: ObjectID = 0x00C7_B202;
        let owner = new_world_services();
        let foreign = new_world_services();
        action_collision_world(&owner, SOURCE_ID, TARGET_ID, 10.0);
        action_collision_world(&foreign, SOURCE_ID, TARGET_ID, 110.0);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let (hijack, sabotage, carbomb) = with_world_services(&foreign, || {
            (
                port.selection_can_hijack_target(Some(1), &selection, TARGET_ID),
                port.selection_can_sabotage_target(Some(1), &selection, TARGET_ID),
                port.selection_can_convert_to_carbomb_target(Some(1), &selection, TARGET_ID),
            )
        });
        assert!(hijack);
        assert!(sabotage);
        assert!(carbomb);
    }

    #[test]
    fn context_action_collision_leaf_checks_empty_owner_world_never_use_foreign_active_world() {
        const SOURCE_ID: ObjectID = 0x00C7_B301;
        const TARGET_ID: ObjectID = 0x00C7_B302;
        let owner = new_world_services();
        let foreign = new_world_services();
        action_collision_world(&foreign, SOURCE_ID, TARGET_ID, 10.0);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let (hijack, sabotage, carbomb) = with_world_services(&foreign, || {
            (
                port.selection_can_hijack_target(Some(1), &selection, TARGET_ID),
                port.selection_can_sabotage_target(Some(1), &selection, TARGET_ID),
                port.selection_can_convert_to_carbomb_target(Some(1), &selection, TARGET_ID),
            )
        });
        assert!(!hijack);
        assert!(!sabotage);
        assert!(!carbomb);
    }

    struct ExactOverridePowerUpdate {
        active: bool,
    }

    impl crate::modules::SpecialPowerUpdateInterface for ExactOverridePowerUpdate {
        fn initiate_intent_to_do_special_power(
            &mut self,
            _special_power_template: &SpecialPowerTemplate,
            _target_obj: Option<ObjectID>,
            _target_pos: Option<&Coord3D>,
            _waypoint: Option<&crate::object::special_power_module::Waypoint>,
            _command_options: crate::modules::SpecialPowerCommandOptions,
        ) -> bool {
            false
        }

        fn is_special_ability(&self) -> bool {
            false
        }

        fn is_special_power(&self) -> bool {
            true
        }

        fn is_active(&self) -> bool {
            self.active
        }

        fn get_command_option(&self) -> crate::modules::SpecialPowerCommandOptions {
            crate::modules::SpecialPowerCommandOptions::NONE
        }

        fn does_special_power_have_overridable_destination_active(&self) -> bool {
            self.active
        }

        fn does_special_power_have_overridable_destination(&self) -> bool {
            true
        }

        fn set_special_power_overridable_destination(&mut self, _location: &Coord3D) {}

        fn is_power_currently_in_use(
            &self,
            _command: Option<&crate::command_button::CommandButton>,
        ) -> bool {
            self.active
        }
    }

    struct ExactOverridePowerBehavior {
        update: ExactOverridePowerUpdate,
    }

    impl crate::modules::BehaviorModuleInterface for ExactOverridePowerBehavior {
        fn get_special_power_update_interface(
            &mut self,
        ) -> Option<&mut dyn crate::modules::SpecialPowerUpdateInterface> {
            Some(&mut self.update)
        }
    }

    fn override_power_source(
        id: ObjectID,
        controller: UnsignedInt,
        active: bool,
    ) -> Arc<RwLock<crate::object::Object>> {
        let mut object = controlled_test_object(id, controller);
        let behavior: Arc<Mutex<dyn crate::modules::BehaviorModuleInterface>> =
            Arc::new(Mutex::new(ExactOverridePowerBehavior {
                update: ExactOverridePowerUpdate { active },
            }));
        object.push_behavior_module_for_test(behavior);
        Arc::new(RwLock::new(object))
    }

    #[test]
    fn selection_attack_exact_world_override_power_uses_owner_world_with_same_id_foreign_active() {
        const SOURCE_ID: ObjectID = 0x00C7_D401;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(&owner, &override_power_source(SOURCE_ID, 1, true));
        admit_object(&foreign, &override_power_source(SOURCE_ID, 1, false));

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let observed = with_world_services(&foreign, || {
            port.selection_can_override_special_power_destination(Some(1), &selection, 0)
        });
        assert!(observed);
    }

    #[test]
    fn selection_attack_exact_world_override_power_empty_owner_world_never_uses_foreign_active_world()
     {
        const SOURCE_ID: ObjectID = 0x00C7_D501;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(&foreign, &override_power_source(SOURCE_ID, 1, true));

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let observed = with_world_services(&foreign, || {
            port.selection_can_override_special_power_destination(Some(1), &selection, 0)
        });
        assert!(!observed);
    }

    fn attack_selection_world(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        source_id: ObjectID,
        target_id: ObjectID,
        armed: bool,
    ) {
        let source = weapon_validation_source(source_id, 1, armed);
        let mut source_template =
            DefaultThingTemplate::new(format!("ExactAttackSelectionSource{source_id}").into());
        source_template.add_kind_of(KindOf::CanAttack);
        source
            .write()
            .unwrap()
            .set_template_for_test(Arc::new(source_template));
        let target = cash_hack_target_object(target_id);
        if armed {
            mark_enemy_relationship(&source, &target);
        }
        admit_object(world, &source);
        admit_object(world, &target);
    }

    #[test]
    fn selection_attack_exact_world_result_uses_owner_world_with_same_id_foreign_active() {
        const SOURCE_ID: ObjectID = 0x00C7_D001;
        const TARGET_ID: ObjectID = 0x00C7_D002;
        let owner = new_world_services();
        let foreign = new_world_services();
        attack_selection_world(&owner, SOURCE_ID, TARGET_ID, true);
        attack_selection_world(&foreign, SOURCE_ID, TARGET_ID, false);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let observed = with_world_services(&foreign, || {
            port.selection_attack_result(Some(1), &selection, TARGET_ID)
        });
        assert_eq!(observed, crate::attack::CanAttackResult::Possible);
    }

    #[test]
    fn selection_attack_exact_world_result_empty_owner_world_never_uses_foreign_active_world() {
        const SOURCE_ID: ObjectID = 0x00C7_D101;
        const TARGET_ID: ObjectID = 0x00C7_D102;
        let owner = new_world_services();
        let foreign = new_world_services();
        attack_selection_world(&foreign, SOURCE_ID, TARGET_ID, true);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let observed = with_world_services(&foreign, || {
            port.selection_attack_result(Some(1), &selection, TARGET_ID)
        });
        assert_eq!(observed, crate::attack::CanAttackResult::NotPossible);
    }

    #[test]
    fn selection_attack_exact_world_force_object_uses_owner_world_with_same_id_foreign_active() {
        const SOURCE_ID: ObjectID = 0x00C7_D201;
        const TARGET_ID: ObjectID = 0x00C7_D202;
        let owner = new_world_services();
        let foreign = new_world_services();
        attack_selection_world(&owner, SOURCE_ID, TARGET_ID, true);
        attack_selection_world(&foreign, SOURCE_ID, TARGET_ID, false);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let observed = with_world_services(&foreign, || {
            port.selection_force_attack_object_result(Some(1), &selection, TARGET_ID)
        });
        assert_eq!(observed, crate::attack::CanAttackResult::Possible);
    }

    #[test]
    fn selection_attack_exact_world_force_object_empty_owner_world_never_uses_foreign_active_world()
    {
        const SOURCE_ID: ObjectID = 0x00C7_D301;
        const TARGET_ID: ObjectID = 0x00C7_D302;
        let owner = new_world_services();
        let foreign = new_world_services();
        attack_selection_world(&foreign, SOURCE_ID, TARGET_ID, true);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let observed = with_world_services(&foreign, || {
            port.selection_force_attack_object_result(Some(1), &selection, TARGET_ID)
        });
        assert_eq!(observed, crate::attack::CanAttackResult::NotPossible);
    }

    #[test]
    fn selection_attack_exact_world_force_position_uses_owner_world_with_same_id_foreign_active() {
        const SOURCE_ID: ObjectID = 0x00C7_D601;
        const TARGET_ID: ObjectID = 0x00C7_D602;
        let owner = new_world_services();
        let foreign = new_world_services();
        attack_selection_world(&owner, SOURCE_ID, TARGET_ID, true);
        attack_selection_world(&foreign, SOURCE_ID, TARGET_ID, false);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let pos = Coord3D::new(10.0, 0.0, 0.0);
        let observed = with_world_services(&foreign, || {
            port.selection_force_attack_position_result(Some(1), &selection, &pos)
        });
        assert_eq!(observed, crate::attack::CanAttackResult::Possible);
    }

    #[test]
    fn selection_attack_exact_world_force_position_empty_owner_world_never_uses_foreign_active_world()
    {
        const SOURCE_ID: ObjectID = 0x00C7_D701;
        const TARGET_ID: ObjectID = 0x00C7_D702;
        let owner = new_world_services();
        let foreign = new_world_services();
        attack_selection_world(&foreign, SOURCE_ID, TARGET_ID, true);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let pos = Coord3D::new(10.0, 0.0, 0.0);
        let observed = with_world_services(&foreign, || {
            port.selection_force_attack_position_result(Some(1), &selection, &pos)
        });
        assert_eq!(observed, crate::attack::CanAttackResult::NotPossible);
    }

    fn contained_force_position_world(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        source_id: ObjectID,
        container_id: ObjectID,
        passenger_fire_allowed: bool,
    ) {
        let source = weapon_validation_source(source_id, 1, true);
        let mut source_template =
            DefaultThingTemplate::new(format!("ExactContainedForceSource{source_id}").into());
        source_template.add_kind_of(KindOf::CanAttack);
        source
            .write()
            .unwrap()
            .set_template_for_test(Arc::new(source_template));
        source
            .write()
            .unwrap()
            .set_contained_by(Some(container_id))
            .unwrap();
        let container = Arc::new(RwLock::new(controlled_test_object(container_id, 1)));
        install_action_contain(
            &container,
            crate::modules::ContainAdmissionTarget::LiteralOwner,
            passenger_fire_allowed,
        );
        admit_object(world, &container);
        admit_object(world, &source);
    }

    #[test]
    fn selection_attack_exact_world_force_position_contained_fire_rule_uses_owner_world() {
        const SOURCE_ID: ObjectID = 0x00C7_D801;
        const CONTAINER_ID: ObjectID = 0x00C7_D802;
        let owner = new_world_services();
        let foreign = new_world_services();
        contained_force_position_world(&owner, SOURCE_ID, CONTAINER_ID, true);
        contained_force_position_world(&foreign, SOURCE_ID, CONTAINER_ID, false);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let pos = Coord3D::new(10.0, 0.0, 0.0);
        let observed = with_world_services(&foreign, || {
            port.selection_force_attack_position_result(Some(1), &selection, &pos)
        });
        assert_eq!(observed, crate::attack::CanAttackResult::Possible);
    }

    #[test]
    fn selection_attack_exact_world_force_position_contained_fire_rule_empty_owner_fails_closed()
    {
        const SOURCE_ID: ObjectID = 0x00C7_D901;
        const CONTAINER_ID: ObjectID = 0x00C7_D902;
        let owner = new_world_services();
        let foreign = new_world_services();
        contained_force_position_world(&foreign, SOURCE_ID, CONTAINER_ID, true);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let pos = Coord3D::new(10.0, 0.0, 0.0);
        let observed = with_world_services(&foreign, || {
            port.selection_force_attack_position_result(Some(1), &selection, &pos)
        });
        assert_eq!(observed, crate::attack::CanAttackResult::NotPossible);
    }

    fn context_action_crate_object(
        id: ObjectID,
        pos: Coord3D,
    ) -> Arc<RwLock<crate::object::Object>> {
        cycling_object(id, 0, pos, &[KindOf::AlwaysVisible, KindOf::Crate])
    }

    #[test]
    fn context_action_crate_pickup_uses_owner_world_with_same_id_foreign_active() {
        const SOURCE_ID: ObjectID = 0x00C7_A001;
        const TARGET_ID: ObjectID = 0x00C7_A002;
        let owner_pos = Coord3D::new(31.0, 32.0, 3.0);
        let foreign_pos = Coord3D::new(131.0, 132.0, 13.0);
        let owner = new_world_services();
        let foreign = new_world_services();

        admit_object(
            &owner,
            &cycling_object(
                SOURCE_ID,
                1,
                Coord3D::new(10.0, 10.0, 0.0),
                &[KindOf::AlwaysVisible],
            ),
        );
        admit_object(&owner, &context_action_crate_object(TARGET_ID, owner_pos));
        admit_object(
            &foreign,
            &cycling_object(
                SOURCE_ID,
                1,
                Coord3D::new(110.0, 110.0, 0.0),
                &[KindOf::AlwaysVisible],
            ),
        );
        admit_object(
            &foreign,
            &context_action_crate_object(TARGET_ID, foreign_pos),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let observed = with_world_services(&foreign, || {
            port.selection_pickup_crate_position(Some(1), &selection, TARGET_ID)
        });

        assert_eq!(observed, Some(owner_pos));
    }

    #[test]
    fn context_action_crate_pickup_empty_owner_world_never_uses_foreign_active_world() {
        const SOURCE_ID: ObjectID = 0x00C7_A101;
        const TARGET_ID: ObjectID = 0x00C7_A102;
        let owner = new_world_services();
        let foreign = new_world_services();

        admit_object(
            &foreign,
            &cycling_object(
                SOURCE_ID,
                1,
                Coord3D::new(110.0, 110.0, 0.0),
                &[KindOf::AlwaysVisible],
            ),
        );
        admit_object(
            &foreign,
            &context_action_crate_object(TARGET_ID, Coord3D::new(131.0, 132.0, 13.0)),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).selection_port();
        let selection = HashSet::from([SOURCE_ID]);
        let observed = with_world_services(&foreign, || {
            port.selection_pickup_crate_position(Some(1), &selection, TARGET_ID)
        });

        assert_eq!(observed, None);
    }

    fn named_template_object(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        id: ObjectID,
        template_name: &str,
    ) {
        {
            let mut factory_guard = world.common().thing_factory.lock();
            if factory_guard.is_none() {
                *factory_guard = Some(
                    game_engine::common::thing::thing_factory::ThingFactory::new(),
                );
            }
            if let Some(factory) = factory_guard.as_mut() {
                if factory.find_template(template_name, false).is_none() {
                    factory.new_template(template_name);
                }
            }
        }
        let object = Arc::new(RwLock::new(crate::object::Object::new_raw(
            Arc::new(DefaultThingTemplate::new(template_name.into())),
            id,
            crate::common::ObjectStatusMaskType::none(),
            None,
        )));
        admit_object(world, &object);
    }

    #[test]
    fn placement_port_uses_owner_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_D001;
        let owner = new_world_services();
        let foreign = new_world_services();
        named_template_object(&owner, OBJECT_ID, "OwnerPlacementTemplate");
        named_template_object(&foreign, OBJECT_ID, "ForeignPlacementTemplate");

        let port = ClientVisualHandle::new(Arc::clone(&owner)).placement_port();
        let object = with_world_services(&foreign, || port.find_object_by_id(OBJECT_ID))
            .expect("owner placement object");
        assert_eq!(
            object.read().unwrap().get_template().get_name().as_str(),
            "OwnerPlacementTemplate"
        );
        assert!(with_world_services(&foreign, || port.find_template("OwnerPlacementTemplate")).is_some());
        assert!(with_world_services(&foreign, || port.find_template("ForeignPlacementTemplate")).is_none());
    }

    #[test]
    fn placement_port_empty_owner_never_uses_foreign_active_world() {
        const OBJECT_ID: ObjectID = 0x00A7_D002;
        let owner = new_world_services();
        let foreign = new_world_services();
        named_template_object(&foreign, OBJECT_ID, "ForeignPlacementTemplate");

        let port = ClientVisualHandle::new(Arc::clone(&owner)).placement_port();
        assert!(with_world_services(&foreign, || port.find_object_by_id(OBJECT_ID)).is_none());
        assert!(with_world_services(&foreign, || port.find_template("ForeignPlacementTemplate")).is_none());
    }

    #[test]
    fn control_bar_roster_template_query_uses_owner_world_with_same_id_foreign_active() {
        const ROSTER_FIRST: ObjectID = 0x00C8_A001;
        const ROSTER_SECOND: ObjectID = 0x00C8_A002;
        let owner = new_world_services();
        let foreign = new_world_services();
        prepare_shortcut_world(&owner, &[ROSTER_FIRST, ROSTER_SECOND]);
        prepare_shortcut_world(&foreign, &[ROSTER_SECOND, ROSTER_FIRST]);
        named_template_object(&owner, ROSTER_FIRST, "ControlBarOwnerTemplate");
        named_template_object(&owner, ROSTER_SECOND, "ControlBarOwnerTemplate");
        named_template_object(&foreign, ROSTER_FIRST, "ControlBarOwnerTemplate");
        named_template_object(&foreign, ROSTER_SECOND, "ControlBarOwnerTemplate");

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (has_template, ids) = with_world_services(&foreign, || {
            (
                port.local_player_has_object_template("ControlBarOwnerTemplate"),
                port.local_player_object_ids_with_template("ControlBarOwnerTemplate"),
            )
        });

        assert_eq!(has_template, Some(true));
        assert_eq!(ids, Some(vec![ROSTER_FIRST, ROSTER_SECOND]));
    }

    #[test]
    fn control_bar_roster_shortcut_power_uses_owner_world_with_same_id_foreign_active() {
        const ROSTER_FIRST: ObjectID = 0x00C8_A101;
        const ROSTER_SECOND: ObjectID = 0x00C8_A102;
        let owner = new_world_services();
        let foreign = new_world_services();
        let owner_template = prepare_shortcut_world(&owner, &[ROSTER_FIRST, ROSTER_SECOND]);
        let foreign_template = prepare_shortcut_world(&foreign, &[ROSTER_SECOND, ROSTER_FIRST]);
        for (world, template) in [(&owner, owner_template), (&foreign, foreign_template)] {
            shortcut_object(
                world,
                ROSTER_FIRST,
                &template,
                0,
                false,
                crate::common::ObjectStatusMaskType::empty(),
            );
            shortcut_object(
                world,
                ROSTER_SECOND,
                &template,
                0,
                false,
                crate::common::ObjectStatusMaskType::empty(),
            );
        }

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (has_power, most_ready) = with_world_services(&foreign, || {
            (
                port.has_any_shortcut_special_power(),
                port.most_ready_shortcut_object(SHORTCUT_POWER_TYPE),
            )
        });

        assert_eq!(has_power, Some(true));
        assert_eq!(most_ready, Some(ROSTER_FIRST));
    }

    #[test]
    fn control_bar_roster_ready_scan_uses_owner_logic_frame_for_order_and_count() {
        const FUTURE_FIRST: ObjectID = 0x00C8_A301;
        const READY_SECOND: ObjectID = 0x00C8_A302;
        let owner = new_world_services();
        let foreign = new_world_services();
        let owner_template = prepare_shortcut_world(&owner, &[FUTURE_FIRST, READY_SECOND]);
        prepare_shortcut_world(&foreign, &[READY_SECOND, FUTURE_FIRST]);
        owner
            .session_flags()
            .in_update_frame_plus_one
            .store(11, std::sync::atomic::Ordering::Relaxed);
        shortcut_object(
            &owner,
            FUTURE_FIRST,
            &owner_template,
            50,
            false,
            crate::common::ObjectStatusMaskType::empty(),
        );
        shortcut_object(
            &owner,
            READY_SECOND,
            &owner_template,
            5,
            false,
            crate::common::ObjectStatusMaskType::empty(),
        );

        assert_eq!(owner.logic_frame(), 10);
        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (most_ready, ready_count) = with_world_services(&foreign, || {
            (
                port.most_ready_shortcut_object(SHORTCUT_POWER_TYPE),
                port.count_ready_shortcut_special_powers(SHORTCUT_POWER_TYPE),
            )
        });
        assert_eq!(most_ready, Some(READY_SECOND));
        assert_eq!(ready_count, Some(1));
    }

    #[test]
    fn control_bar_roster_empty_owner_never_uses_foreign_active_world() {
        const FOREIGN_TEMPLATE_OBJECT: ObjectID = 0x00C8_A201;
        const FOREIGN_POWER_OBJECT: ObjectID = 0x00C8_A202;
        let owner = new_world_services();
        let foreign = new_world_services();
        prepare_shortcut_world(&owner, &[]);
        named_template_object(&owner, 0x00C8_A299, "ControlBarOwnerTemplate");
        let foreign_template = prepare_shortcut_world(
            &foreign,
            &[FOREIGN_TEMPLATE_OBJECT, FOREIGN_POWER_OBJECT],
        );
        named_template_object(&foreign, FOREIGN_TEMPLATE_OBJECT, "ControlBarOwnerTemplate");
        shortcut_object(
            &foreign,
            FOREIGN_POWER_OBJECT,
            &foreign_template,
            0,
            false,
            crate::common::ObjectStatusMaskType::empty(),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (has_template, ids, has_power, most_ready) = with_world_services(&foreign, || {
            (
                port.local_player_has_object_template("ControlBarOwnerTemplate"),
                port.local_player_object_ids_with_template("ControlBarOwnerTemplate"),
                port.has_any_shortcut_special_power(),
                port.most_ready_shortcut_object(SHORTCUT_POWER_TYPE),
            )
        });

        assert_eq!(has_template, Some(false));
        assert_eq!(ids, Some(Vec::new()));
        assert_eq!(has_power, Some(false));
        assert_eq!(most_ready, None);
    }

    fn install_control_bar_fact_player(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        side: &str,
        shortcut_count: i32,
        shortcut_window: &str,
        rank: i32,
        extra_points: i32,
        owned_science: Option<crate::common::science::ScienceType>,
    ) {
        let mut player = crate::player::Player::new_for_world(1, world);
        let mut template = crate::player::PlayerTemplate::new(format!("{side}Template"));
        template.side = side.to_string();
        template.purchase_science_command_set_rank1 = "PurchaseRank1Set".into();
        template.purchase_science_command_set_rank3 = "PurchaseRank3Set".into();
        template.purchase_science_command_set_rank8 = "PurchaseRank8Set".into();
        template.special_power_shortcut_button_count = shortcut_count;
        template.special_power_shortcut_win_name = shortcut_window.into();
        player.init(Arc::new(template));
        player.set_rank_level(rank, 10);
        player.add_science_purchase_points(extra_points);
        if let Some(science) = owned_science {
            player.add_science(science);
        }
        world
            .players()
            .write()
            .unwrap()
            .add_player(Arc::new(RwLock::new(player)));
        world.players().write().unwrap().set_local_player_index(1);
    }

    fn install_purchase_button(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        id: u32,
        command_name: &str,
    ) -> crate::common::science::ScienceType {
        let science = crate::common::NameKeyGenerator::name_to_key(command_name)
            as crate::common::science::ScienceType;
        with_world_services(world, || {
            for set in ["PurchaseRank1Set", "PurchaseRank3Set", "PurchaseRank8Set"] {
                let mut button = crate::command_button::CommandButton::new(
                    id,
                    command_name.to_string(),
                    String::new(),
                    crate::common::Money::default(),
                )
                .with_command_type(crate::commands::command::CommandType::PurchaseScience);
                button.add_science_requirement(science);
                crate::control_bar::install_test_command_button(button, set, 0).unwrap();
            }
        });
        let root_name = format!("{command_name}RootScience");
        let root_science = crate::common::NameKeyGenerator::name_to_key(&root_name)
            as crate::common::science::ScienceType;
        let root_info = game_engine::common::rts::science::ScienceInfo::new(root_science, &root_name);
        world.common().ini.rts_science.write().add_science(root_info);
        if let Some(player) = world.players().read().unwrap().get_player(1).cloned() {
            player
                .write()
                .unwrap()
                .add_science_impl_for_world(root_science, Some(world), 0);
        }
        let mut info = game_engine::common::rts::science::ScienceInfo::new(science, command_name);
        info.science_purchase_point_cost = 1;
        info.prereq_sciences = vec![root_science];
        world.common().ini.rts_science.write().add_science(info);
        science
    }

    #[test]
    fn control_bar_roster_player_facts_use_owner_world_with_foreign_active() {
        let owner = new_world_services();
        let foreign = new_world_services();
        install_control_bar_fact_player(&owner, "OwnerSide", 5, "OwnerShortcut.wnd", 2, 4, Some(611));
        install_control_bar_fact_player(&foreign, "ForeignSide", 2, "ForeignShortcut.wnd", 1, 0, Some(622));

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (side, layout, rank, owner_science, foreign_science) = with_world_services(&foreign, || {
            (
                port.local_player_side_name(),
                port.local_shortcut_layout(),
                port.local_player_rank_experience(),
                port.player_or_local_has_science(1, 611),
                port.player_or_local_has_science(1, 622),
            )
        });

        assert_eq!(side.as_deref(), Some("OwnerSide"));
        assert_eq!(layout, Some((5, "OwnerShortcut.wnd".to_string())));
        let rank = rank.expect("owner rank facts");
        assert_eq!(rank.rank_level, 2);
        assert!(rank.science_purchase_points >= 4);
        assert_eq!(owner_science, Some(true));
        assert_eq!(foreign_science, Some(false));
    }

    #[test]
    fn control_bar_roster_purchase_science_rows_use_owner_catalog_and_player() {
        let owner = new_world_services();
        let foreign = new_world_services();
        install_control_bar_fact_player(&owner, "OwnerSide", 5, "OwnerShortcut.wnd", 2, 4, None);
        install_control_bar_fact_player(&foreign, "ForeignSide", 2, "ForeignShortcut.wnd", 1, 0, None);
        let owner_science = install_purchase_button(&owner, 901, "OwnerPurchasePower");
        install_purchase_button(&foreign, 902, "ForeignPurchasePower");

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let presentation = with_world_services(&foreign, || port.purchase_science_presentation())
            .expect("owner purchase-science presentation");

        assert_eq!(presentation.rank1_buttons.len(), 4);
        assert_eq!(presentation.rank1_buttons[0].command_name, "OwnerPurchasePower");
        assert_eq!(presentation.rank1_buttons[0].science_type, owner_science);
        assert!(presentation.rank1_buttons[0].is_enabled);
        assert!(!presentation.rank1_buttons[0].is_hidden);
        assert!(!presentation.rank1_buttons[0].is_purchased);
        assert!(presentation.available_points >= 4);
    }

    #[test]
    fn control_bar_roster_player_facts_empty_owner_never_use_foreign_active_world() {
        let owner = new_world_services();
        let foreign = new_world_services();
        install_control_bar_fact_player(&foreign, "ForeignSide", 2, "ForeignShortcut.wnd", 1, 3, Some(622));
        install_purchase_button(&foreign, 902, "ForeignPurchasePower");

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (side, layout, rank, science, presentation) = with_world_services(&foreign, || {
            (
                port.local_player_side_name(),
                port.local_shortcut_layout(),
                port.local_player_rank_experience(),
                port.player_or_local_has_science(1, 622),
                port.purchase_science_presentation(),
            )
        });

        assert_eq!(side, None);
        assert_eq!(layout, None);
        assert_eq!(rank, None);
        assert_eq!(science, None);
        assert_eq!(presentation, None);
    }

    #[test]
    fn control_bar_roster_world_scalar_facts_use_owner_world_with_foreign_active() {
        let owner = new_world_services();
        let foreign = new_world_services();
        owner
            .session_flags()
            .in_update_frame_plus_one
            .store(32, std::sync::atomic::Ordering::Relaxed);
        foreign
            .session_flags()
            .in_update_frame_plus_one
            .store(72, std::sync::atomic::Ordering::Relaxed);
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
        owner.scripts().initialize_engine(&owner).unwrap();
        foreign.scripts().initialize_engine(&foreign).unwrap();
        owner
            .scripts()
            .engine()
            .read()
            .unwrap()
            .as_ref()
            .expect("owner script engine")
            .start_end_game_timer();

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (frame, mode, replay, multiplayer, ending) = with_world_services(&foreign, || {
            (
                port.logic_frame(),
                port.game_mode(),
                port.is_replay_game(),
                port.is_multiplayer_game(),
                port.script_is_game_ending(),
            )
        });

        assert_eq!(frame, 31);
        assert_eq!(mode, Some(crate::system::game_logic::GAME_LAN));
        assert_eq!(replay, Some(false));
        assert_eq!(multiplayer, Some(true));
        assert!(ending);
    }

    #[test]
    fn control_bar_roster_world_scalar_facts_empty_owner_never_use_foreign_active_world() {
        let owner = new_world_services();
        let foreign = new_world_services();
        foreign
            .session_flags()
            .in_update_frame_plus_one
            .store(72, std::sync::atomic::Ordering::Relaxed);
        foreign
            .game_logic_mutex()
            .lock()
            .unwrap()
            .set_game_mode(crate::system::game_logic::GAME_LAN);
        foreign.scripts().initialize_engine(&foreign).unwrap();
        foreign
            .scripts()
            .engine()
            .read()
            .unwrap()
            .as_ref()
            .expect("foreign script engine")
            .start_end_game_timer();

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (frame, mode, multiplayer, ending) = with_world_services(&foreign, || {
            (
                port.logic_frame(),
                port.game_mode(),
                port.is_multiplayer_game(),
                port.script_is_game_ending(),
            )
        });

        assert_eq!(frame, 0);
        assert_eq!(mode, Some(crate::system::game_logic::GAME_NONE));
        assert_eq!(multiplayer, Some(false));
        assert!(!ending);
    }

    fn control_bar_scan_test_object(
        id: ObjectID,
        controller: UnsignedInt,
        command_set: &str,
    ) -> Arc<RwLock<crate::object::Object>> {
        let object = owned_object(id, controller);
        object
            .write()
            .unwrap()
            .set_command_set_string_override(&AsciiString::from(command_set));
        object
    }

    #[test]
    fn control_bar_object_scan_uses_owner_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_D001;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_roster_player(&owner, 1, Color::default());
        add_roster_player(&foreign, 1, Color::default());
        owner.players().write().unwrap().set_local_player_index(1);
        foreign.players().write().unwrap().set_local_player_index(1);
        admit_object(
            &owner,
            &control_bar_scan_test_object(OBJECT_ID, 1, "OwnerControlBarCommandSet"),
        );
        admit_object(
            &foreign,
            &control_bar_scan_test_object(OBJECT_ID, 1, "ForeignControlBarCommandSet"),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (scan, command_sets) = with_world_services(&foreign, || {
            (
                port.control_bar_object_scan(OBJECT_ID),
                port.control_bar_command_set_scans(&[OBJECT_ID]),
            )
        });
        let scan = scan.expect("owner object scan");
        assert_eq!(scan.command_set_name, "OwnerControlBarCommandSet");
        assert!(scan.locally_controlled);
        assert_eq!(command_sets.len(), 1);
        assert_eq!(command_sets[0].command_set_name, "OwnerControlBarCommandSet");
    }

    #[test]
    fn control_bar_object_scan_empty_owner_never_uses_foreign_active_world() {
        const OBJECT_ID: ObjectID = 0x00A7_D002;
        let owner = new_world_services();
        let foreign = new_world_services();
        admit_object(
            &foreign,
            &control_bar_scan_test_object(OBJECT_ID, 1, "ForeignControlBarCommandSet"),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (scan, command_sets) = with_world_services(&foreign, || {
            (
                port.control_bar_object_scan(OBJECT_ID),
                port.control_bar_command_set_scans(&[OBJECT_ID]),
            )
        });
        assert!(scan.is_none());
        assert!(command_sets.is_empty());
    }

    fn control_bar_production_test_object(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        id: ObjectID,
        template_name: &str,
    ) -> Arc<RwLock<crate::object::Object>> {
        let object = owned_object(id, 1);
        {
            let data = game_engine::common::thing::module::ModuleDataHandle::new(
                crate::object::behavior::production_update::ProductionUpdateModuleData::default(),
            );
            let mut module = crate::object::behavior::production_update::ProductionUpdate::new(
                Arc::clone(&object),
                data,
            )
            .expect("production update module");
            assert!(module.queue_production(
                crate::object::behavior::production_update::ProductionQueueEntry {
                    template_name: template_name.to_string(),
                    build_time: 30,
                    cost: 700,
                },
            ));
            let module: Arc<Mutex<dyn crate::modules::BehaviorModuleInterface>> =
                Arc::new(Mutex::new(module));
            object.write().unwrap().push_behavior_module_for_test(module);
        }
        admit_object(world, &object);
        object
    }

    #[test]
    fn control_bar_production_scan_uses_owner_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_D003;
        let owner = new_world_services();
        let foreign = new_world_services();
        control_bar_production_test_object(&owner, OBJECT_ID, "OwnerQueuedUnit");
        control_bar_production_test_object(&foreign, OBJECT_ID, "ForeignQueuedUnit");

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let scan = with_world_services(&foreign, || port.control_bar_production_scan(OBJECT_ID))
            .expect("owner production scan");
        assert!(scan.has_production_interface);
        assert_eq!(scan.queue_size, 1);
        assert_eq!(scan.entries.len(), 1);
        assert_eq!(scan.entries[0].template_name, "OwnerQueuedUnit");
    }

    #[test]
    fn control_bar_production_scan_empty_owner_never_uses_foreign_active_world() {
        const OBJECT_ID: ObjectID = 0x00A7_D004;
        let owner = new_world_services();
        let foreign = new_world_services();
        control_bar_production_test_object(&foreign, OBJECT_ID, "ForeignQueuedUnit");

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        assert!(with_world_services(&foreign, || port
            .control_bar_production_scan(OBJECT_ID))
        .is_none());
    }

    fn control_bar_named_object(
        id: ObjectID,
        template_name: &str,
    ) -> Arc<RwLock<crate::object::Object>> {
        Arc::new(RwLock::new(crate::object::Object::new_raw(
            Arc::new(DefaultThingTemplate::new(template_name.into())),
            id,
            crate::common::ObjectStatusMaskType::none(),
            None,
        )))
    }

    fn control_bar_install_single_occupant_contain(
        container: &Arc<RwLock<crate::object::Object>>,
        occupant: ObjectID,
    ) {
        let contain: Arc<Mutex<dyn crate::modules::ContainModuleInterface>> =
            Arc::new(Mutex::new(ActionAdmissionContain {
                admission: crate::modules::ContainAdmissionTarget::LiteralOwner,
                valid: true,
                objects: vec![occupant],
            }));
        container.write().unwrap().set_contain(Some(contain));
    }

    fn control_bar_container_world(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        container_id: ObjectID,
        occupant_id: ObjectID,
        occupant_template: &str,
    ) {
        let occupant = control_bar_named_object(occupant_id, occupant_template);
        admit_object(world, &occupant);
        let container = control_bar_named_object(container_id, "ExactControlBarContainer");
        control_bar_install_single_occupant_contain(&container, occupant_id);
        admit_object(world, &container);
    }

    #[test]
    fn control_bar_inventory_scan_uses_owner_world_with_same_id_foreign_active() {
        const CONTAINER: ObjectID = 0x00A7_D021;
        const OCCUPANT: ObjectID = 0x00A7_D022;
        let owner = new_world_services();
        let foreign = new_world_services();
        control_bar_container_world(&owner, CONTAINER, OCCUPANT, "OwnerInventoryOccupant");
        control_bar_container_world(&foreign, CONTAINER, OCCUPANT, "ForeignInventoryOccupant");

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (scan, occupants) = with_world_services(&foreign, || {
            (
                port.control_bar_object_scan(CONTAINER),
                port.control_bar_contained_occupants(CONTAINER),
            )
        });
        let scan = scan.expect("owner container scan");
        let contain = scan.contain.expect("owner contain scan");
        assert_eq!(contain.max_capacity, 1);
        assert_eq!(contain.contained_object_ids, vec![OCCUPANT]);
        let occupants = occupants.expect("owner occupant scans");
        assert_eq!(occupants.len(), 1);
        assert_eq!(occupants[0].object_id, OCCUPANT);
        assert_eq!(occupants[0].template_name, "OwnerInventoryOccupant");
    }

    #[test]
    fn control_bar_inventory_scan_empty_owner_never_uses_foreign_active_world() {
        const CONTAINER: ObjectID = 0x00A7_D023;
        const OCCUPANT: ObjectID = 0x00A7_D024;
        let owner = new_world_services();
        let foreign = new_world_services();
        control_bar_container_world(&foreign, CONTAINER, OCCUPANT, "ForeignInventoryOccupant");

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let (scan, occupants) = with_world_services(&foreign, || {
            (
                port.control_bar_object_scan(CONTAINER),
                port.control_bar_contained_occupants(CONTAINER),
            )
        });
        assert!(scan.is_none());
        assert!(occupants.is_none());
    }

    fn control_bar_portrait_upgrade_input() -> ClientControlBarUpgradeInput {
        ClientControlBarUpgradeInput {
            name: "Upgrade_ControlBarPortraitProbe".to_string(),
            upgrade_type: crate::upgrade::UpgradeType::Object,
            cost: 0,
            mask_bits: 1u128 << 77,
        }
    }

    fn control_bar_portrait_upgrade_template(
        input: &ClientControlBarUpgradeInput,
    ) -> crate::upgrade::UpgradeTemplate {
        let mut template = crate::upgrade::UpgradeTemplate::new(AsciiString::from(input.name.as_str()));
        template.set_upgrade_type(input.upgrade_type);
        template.set_cost(input.cost);
        template.friend_set_upgrade_mask(crate::upgrade::UpgradeMask::from_bits_retain(input.mask_bits));
        template
    }

    #[test]
    fn control_bar_portrait_upgrade_uses_owner_world_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_D025;
        let owner = new_world_services();
        let foreign = new_world_services();
        let input = control_bar_portrait_upgrade_input();
        let template = control_bar_portrait_upgrade_template(&input);
        let owner_object = control_bar_scan_test_object(OBJECT_ID, 1, "OwnerPortraitSet");
        with_world_services(&owner, || {
            owner_object.write().unwrap().give_upgrade(&template);
        });
        admit_object(&owner, &owner_object);
        admit_object(
            &foreign,
            &control_bar_scan_test_object(OBJECT_ID, 1, "ForeignPortraitSet"),
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let complete = with_world_services(&foreign, || {
            port.control_bar_portrait_upgrade_complete(OBJECT_ID, &input)
        });
        assert_eq!(complete, Some(true));
    }

    #[test]
    fn control_bar_portrait_upgrade_empty_owner_never_uses_foreign_active_world() {
        const OBJECT_ID: ObjectID = 0x00A7_D026;
        let owner = new_world_services();
        let foreign = new_world_services();
        let input = control_bar_portrait_upgrade_input();
        let template = control_bar_portrait_upgrade_template(&input);
        let foreign_object = control_bar_scan_test_object(OBJECT_ID, 1, "ForeignPortraitSet");
        with_world_services(&foreign, || {
            foreign_object.write().unwrap().give_upgrade(&template);
        });
        admit_object(&foreign, &foreign_object);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let complete = with_world_services(&foreign, || {
            port.control_bar_portrait_upgrade_complete(OBJECT_ID, &input)
        });
        assert_eq!(complete, None);
    }

    fn control_bar_availability_input(
        command_type: crate::commands::command::CommandType,
    ) -> ClientControlBarCommandInput {
        ClientControlBarCommandInput {
            command_type,
            gui_command: String::new(),
            options: 0,
            weapon_slot: crate::weapon::WeaponSlotType::Primary,
            sciences: Vec::new(),
            upgrade_name: String::new(),
            upgrade: None,
            special_power: String::new(),
            object_template_name: String::new(),
            purchase_cost: Vec::new(),
        }
    }

    fn control_bar_availability_object(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        id: ObjectID,
        script_disabled: bool,
    ) {
        let object = owned_object(id, 1);
        if script_disabled {
            object.write().unwrap().set_script_status(
                crate::common::ObjectScriptStatusBit::ScriptDisabled,
                true,
            );
        }
        admit_object(world, &object);
    }

    #[test]
    fn control_bar_command_availability_uses_owner_object_with_same_id_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_D011;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_roster_player(&owner, 1, Color::default());
        add_roster_player(&foreign, 1, Color::default());
        control_bar_availability_object(&owner, OBJECT_ID, false);
        control_bar_availability_object(&foreign, OBJECT_ID, true);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let input = control_bar_availability_input(crate::commands::command::CommandType::DoStop);
        let result = with_world_services(&foreign, || {
            port.control_bar_command_availability(OBJECT_ID, 1, &[OBJECT_ID], &input)
        })
        .expect("owner availability");
        assert_eq!(
            result.availability,
            ClientControlBarCommandAvailability::Available
        );
    }

    #[test]
    fn control_bar_command_availability_hides_owner_script_disabled_with_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_D012;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_roster_player(&owner, 1, Color::default());
        add_roster_player(&foreign, 1, Color::default());
        control_bar_availability_object(&owner, OBJECT_ID, true);
        control_bar_availability_object(&foreign, OBJECT_ID, false);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let input = control_bar_availability_input(crate::commands::command::CommandType::DoStop);
        let result = with_world_services(&foreign, || {
            port.control_bar_command_availability(OBJECT_ID, 1, &[OBJECT_ID], &input)
        })
        .expect("owner availability");
        assert_eq!(
            result.availability,
            ClientControlBarCommandAvailability::Hidden
        );
    }

    fn control_bar_seed_upgrade_definition(
        world: &Arc<crate::system::engine_stores::WorldServices>,
        name: &str,
        cost: u32,
    ) {
        let source = format!("Upgrade {name}\nType = PLAYER\nBuildCost = {cost}\nBuildTime = 1\nEnd\n");
        let mut ini = game_engine::common::ini::INI::new();
        ini.with_inline_source(&source, |ini| {
            ini.read_line()?;
            world
                .common()
                .system
                .upgrade_center_lifetime
                .write()
                .unwrap()
                .parse_upgrade_definition(ini)
        })
        .expect("seed owner upgrade definition");
    }

    #[test]
    fn control_bar_command_availability_upgrade_money_uses_owner_player_with_foreign_active() {
        const OBJECT_ID: ObjectID = 0x00A7_D013;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_roster_player(&owner, 1, Color::default());
        add_roster_player(&foreign, 1, Color::default());
        for (world, money) in [(&owner, 100), (&foreign, 100)] {
            let player = world.players().read().unwrap().get_player(1).unwrap().clone();
            player.write().unwrap().get_money_mut().set_money(money);
        }
        control_bar_seed_upgrade_definition(&owner, "Upgrade_OwnerMoneyProbe", 100);
        control_bar_seed_upgrade_definition(&foreign, "Upgrade_OwnerMoneyProbe", 10_000);
        control_bar_availability_object(&owner, OBJECT_ID, false);
        control_bar_availability_object(&foreign, OBJECT_ID, false);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let mut input = control_bar_availability_input(
            crate::commands::command::CommandType::QueueUpgrade,
        );
        input.gui_command = "PLAYER_UPGRADE".to_string();
        input.upgrade_name = "Upgrade_OwnerMoneyProbe".to_string();
        let result = with_world_services(&foreign, || {
            port.control_bar_command_availability(OBJECT_ID, 1, &[OBJECT_ID], &input)
        })
        .expect("owner availability");
        assert_eq!(
            result.availability,
            ClientControlBarCommandAvailability::Available
        );
    }

    #[test]
    fn control_bar_command_availability_shortcut_redirect_uses_owner_roster_with_foreign_active() {
        const POWER_OBJECT: ObjectID = 0x00A7_D015;
        const SELECTED_OBJECT: ObjectID = 0x00A7_D016;
        let owner = new_world_services();
        let foreign = new_world_services();
        let owner_template = prepare_shortcut_world(&owner, &[POWER_OBJECT]);
        let foreign_template = prepare_shortcut_world(&foreign, &[POWER_OBJECT]);
        shortcut_object(
            &owner,
            POWER_OBJECT,
            &owner_template,
            0,
            false,
            crate::common::ObjectStatusMaskType::empty(),
        );
        let foreign_object = shortcut_object(
            &foreign,
            POWER_OBJECT,
            &foreign_template,
            0,
            false,
            crate::common::ObjectStatusMaskType::empty(),
        );
        foreign_object.write().unwrap().set_script_status(
            crate::common::ObjectScriptStatusBit::ScriptDisabled,
            true,
        );

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let mut input = control_bar_availability_input(
            crate::commands::command::CommandType::DoSpecialPower,
        );
        input.gui_command = "SPECIAL_POWER_FROM_SHORTCUT".to_string();
        input.special_power = "RadiusCursorShortcutPower".to_string();
        let result = with_world_services(&foreign, || {
            port.control_bar_command_availability(SELECTED_OBJECT, 1, &[SELECTED_OBJECT], &input)
        })
        .expect("owner shortcut availability");
        assert_eq!(
            result.availability,
            ClientControlBarCommandAvailability::Available,
            "C++ redirects shortcut buttons to the local player's most-ready owner-world object"
        );
    }

    #[test]
    fn control_bar_command_availability_empty_owner_never_uses_foreign_active_world() {
        const OBJECT_ID: ObjectID = 0x00A7_D014;
        let owner = new_world_services();
        let foreign = new_world_services();
        add_roster_player(&foreign, 1, Color::default());
        control_bar_availability_object(&foreign, OBJECT_ID, false);

        let port = ClientVisualHandle::new(Arc::clone(&owner)).control_bar_roster_port();
        let input = control_bar_availability_input(crate::commands::command::CommandType::DoStop);
        assert!(with_world_services(&foreign, || {
            port.control_bar_command_availability(OBJECT_ID, 1, &[OBJECT_ID], &input)
        })
        .is_none());
    }
}
