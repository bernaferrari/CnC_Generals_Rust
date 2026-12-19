#[cfg(test)]
mod tests {
    #[test]
    fn authored_garrison_block_reads_inherited_and_derived_fields_once() {
        let mut first = GarrisonContainModuleData::default();
        let mut next = GarrisonContainModuleData::default();
        INI::new().with_inline_source(
            "AllowInsideKindOf = INFANTRY\nMobileGarrison = Yes\nHealObjects = Yes\nEnd\nMobileGarrison = No\nEnd",
            |ini| { first.parse_from_ini(ini)?; next.parse_from_ini(ini) },
        ).unwrap();
        assert_eq!(first.base.allow_inside_kind_of, KindOf::Infantry.cpp_mask());
        assert!(first.mobile_garrison);
        assert!(first.do_heal_objects);
        assert!(!next.mobile_garrison);
        assert!(!next.do_heal_objects);
    }

    use super::*;
    use crate::common::{DefaultThingTemplate, ObjectStatusMaskType, WeaponBonusConditionFlags};

    /// C++ GarrisonContain::xfer resolves m_originalTeam with TheTeamFactory
    /// of the owning engine. Two worlds take turns on ONE thread with the same
    /// team id: each garrison restores its own world's team.
    #[test]
    fn garrison_original_team_resolves_on_its_own_world_factory_when_worlds_take_turns() {
        use crate::system::engine_stores::{with_active_stores, EngineStores};
        let _lock = crate::test_sync::lock();
        let common = Arc::new(game_engine::common::common_services::CommonServices::new());
        game_engine::common::common_services::with_common_services(&common, || {
            let world_a = Arc::new(EngineStores::new_for_world());
            let world_b = Arc::new(EngineStores::new_for_world());
            const TEAM: crate::team::TeamID = 0x7A12;
            let build = |stores: &Arc<EngineStores>, tag: &str| {
                let prototype = crate::team::TeamPrototype::new(format!("GarrisonTeam{tag}").into());
                stores
                    .services()
                    .team_factory()
                    .lock()
                    .expect("world factory")
                    .create_team_on_prototype_with_id(&prototype, TEAM)
                    .expect("world team");
                let mut contain = crate::object::contain::bound_to_test_world(GarrisonContain::new(
                    Weak::new(),
                    ModuleDataHandle::new(ContainModuleDataAdapter::new(
                        GarrisonContainModuleData::default(),
                    )),
                )
                .expect("garrison constructs"));
                contain.base.bind_owning_world(&Arc::downgrade(stores.services()));
                contain
            };
            let mut garrison_a = build(&world_a, "A");
            let mut garrison_b = build(&world_b, "B");
            let mut state = HashMap::new();
            state.insert("original_team_id".to_string(), (TEAM as u32).to_le_bytes().to_vec());
            with_active_stores(&world_b, || garrison_a.load_state(&state)).expect("A loads under B");
            with_active_stores(&world_a, || garrison_b.load_state(&state)).expect("B loads under A");
            let original_name = |contain: &GarrisonContain| {
                contain
                    .original_team
                    .as_ref()
                    .and_then(|team| team.upgrade())
                    .map(|team| team.read().expect("team").get_name().to_string())
            };
            assert_eq!(original_name(&garrison_a).as_deref(), Some("GarrisonTeamA"));
            assert_eq!(original_name(&garrison_b).as_deref(), Some("GarrisonTeamB"));
        });
    }
    use crate::object::drawable::{DrawableExt, DrawableType};
    use crate::object::registry::OBJECT_REGISTRY;
    use crate::player::{Player, ThePlayerList};
    use std::io;

    struct RecordingXfer {
        bytes: Vec<u8>,
    }

    impl RecordingXfer {
        fn new() -> Self {
            Self { bytes: Vec::new() }
        }
    }


    #[test]
    fn test_garrison_module_data_defaults() {
        let data = GarrisonContainModuleData::default();
        assert!(!data.do_heal_objects);
        assert_eq!(data.frames_for_full_heal, 1.0);
        assert!(!data.mobile_garrison);
        assert!(!data.immune_to_clear_building_attacks);
        assert!(data.is_enclosing_container);
    }

    #[test]
    fn garrison_parse_from_config_preserves_cpp_fields() {
        let _lock = crate::test_sync::lock();

        let mut data = GarrisonContainModuleData::default();
        data.parse_from_config(
            "MobileGarrison = Yes\n\
             HealObjects = Yes\n\
             TimeForFullHeal = 2s\n\
             InitialRoster = GLAInfantryRebel 3\n\
             ImmuneToClearBuildingAttacks = Yes\n\
             IsEnclosingContainer = No\n\
             End\n",
        )
        .expect("garrison config parses");

        assert!(data.mobile_garrison);
        assert!(data.do_heal_objects);
        // C++ INI::parseDurationReal uses scanReal ("%f"): "2s" scans 2 ms, not seconds.
        assert!((data.frames_for_full_heal - 0.06).abs() < 0.001);
        assert_eq!(data.initial_roster.template_name, "GLAInfantryRebel");
        assert_eq!(data.initial_roster.count, 3);
        assert!(data.immune_to_clear_building_attacks);
        assert!(!data.is_enclosing_container);
    }

    #[test]
    fn test_garrison_point_data_default() {
        let point = GarrisonPointData::default();
        assert_eq!(point.object_id, INVALID_ID);
        assert_eq!(point.object_id, INVALID_ID);
        assert_eq!(point.target_id, INVALID_ID);
        assert_eq!(point.place_frame, 0);
        assert_eq!(point.last_effect_frame, 0);
        assert!(point.effect.is_none());
        assert!(point.effect_id.is_none());
    }


    #[test]
    fn test_garrison_point_condition_values() {
        assert_eq!(GarrisonPointCondition::Pristine as usize, 0);
        assert_eq!(GarrisonPointCondition::Damaged as usize, 1);
        assert_eq!(GarrisonPointCondition::ReallyDamaged as usize, 2);
    }

    #[test]
    fn test_max_garrison_points_constant() {
        assert_eq!(MAX_GARRISON_POINTS, 40);
    }

    #[test]
    fn test_max_garrison_point_conditions_constant() {
        assert_eq!(MAX_GARRISON_POINT_CONDITIONS, 3);
    }

    #[test]
    fn test_muzzle_flash_lifetime_constant() {
        // MUZZLE_FLASH_LIFETIME should be approximately 4 frames (30/7)
        assert_eq!(MUZZLE_FLASH_LIFETIME, 30 / 7);
        assert_eq!(MUZZLE_FLASH_LIFETIME, 4);
    }

    #[test]
    fn test_evac_disposition_variants() {
        let disp = EvacDisposition::Invalid;
        assert!(matches!(disp, EvacDisposition::Invalid));

        let disp = EvacDisposition::ToLeft;
        assert!(matches!(disp, EvacDisposition::ToLeft));
    }

    #[test]
    fn garrison_defaults_to_cpp_burst_evac_disposition() {
        let data = GarrisonContainModuleData::default();
        let contain = crate::object::contain::bound_to_test_world(GarrisonContain::new(Weak::new(), ModuleDataHandle::new(ContainModuleDataAdapter::new(data))).expect("garrison constructs"));

        assert!(matches!(
            contain.evac_disposition,
            EvacDisposition::BurstFromCenter
        ));
    }

    #[test]
    fn garrison_save_state_omits_station_garrison_state_like_cpp() {
        let data = GarrisonContainModuleData::default();
        let contain = crate::object::contain::bound_to_test_world(GarrisonContain::new(Weak::new(), ModuleDataHandle::new(ContainModuleDataAdapter::new(data))).expect("garrison constructs"));
        let state = contain.save_state().expect("garrison saves");

        assert!(!state.contains_key("station_garrison_points_initialized"));
        assert!(!state.contains_key("station_points"));
    }

    #[test]
    fn load_station_garrison_points_leaves_empty_list_without_station_bones_like_cpp() {
        let _lock = crate::test_sync::lock();
        reset_players();
        let owner = owned_object("StationlessGarrisonOwner", 96007, 0);
        let drawable = Arc::new(RwLock::new(Drawable::new(
            97007,
            96007,
            "StationlessGarrisonModel".to_string(),
            DrawableType::Static,
        )));
        owner
            .write()
            .expect("owner write")
            .set_drawable(Some(drawable));
        let data = GarrisonContainModuleData {
            is_enclosing_container: false,
            ..Default::default()
        };
        let mut contain =
            crate::object::contain::bound_to_test_world(GarrisonContain::new(Arc::downgrade(&owner), ModuleDataHandle::new(ContainModuleDataAdapter::new(data))).expect("garrison constructs"));

        contain
            .load_station_garrison_points()
            .expect("station point load succeeds");

        assert!(contain.station_garrison_points_initialized);
        assert!(
            contain.station_point_list.is_empty(),
            "C++ pushes only returned STATION bones and leaves the list empty when none exist"
        );
        cleanup_objects(&[96007]);
    }

    #[test]
    fn test_clear_building_attack_immunity() {
        let data = GarrisonContainModuleData {
            immune_to_clear_building_attacks: true,
            ..Default::default()
        };
        assert!(data.immune_to_clear_building_attacks);

        let data = GarrisonContainModuleData {
            immune_to_clear_building_attacks: false,
            ..Default::default()
        };
        assert!(!data.immune_to_clear_building_attacks);
    }

    pub(super) fn isolated_garrison_case(name: &str) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            matches!(
                crate::test_process::run_bounded(
                    name.strip_prefix("gamelogic::").unwrap_or(name),
                    "GENERALS_GARRISON_TRAIT_OWNER_CHILD",
                ),
                crate::test_process::TestProcess::Child
            )
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = name;
            true
        }
    }

    pub(super) fn authored_capacity_one(mobile: bool) -> GarrisonContainModuleData {
        let mut data = GarrisonContainModuleData::default();
        INI::new()
            .with_inline_source(
                &format!(
                    "ContainMax = 1\nMobileGarrison = {}\nEnd\n",
                    if mobile { "Yes" } else { "No" }
                ),
                |ini| data.parse_from_ini(ini),
            )
            .unwrap();
        assert_eq!(data.base.contain_max, 1);
        data
    }

    pub(super) fn reset_players() {
        let __player_list_arc = ThePlayerList();
        let mut list = __player_list_arc.write().expect("player list write");
        list.clear();
        list.add_player(Arc::new(RwLock::new(Player::new(0))));
    }

    pub(super) fn owned_object(name: &str, id: ObjectID, player_index: u32) -> Arc<RwLock<Object>> {
        let team = Arc::new(RwLock::new(Team::new(
            format!("{name}Team").into(),
            id + 10_000,
        )));
        team.write()
            .expect("team write")
            .set_controlling_player_id(Some(player_index));
        let template = super::garrison_query_tests::building_template(name);
        let object = Object::new_with_id(template, id, ObjectStatusMaskType::none(), Some(team))
            .expect("owned test object");
        {
            let guard = object.read().unwrap();
            assert!(guard.is_kind_of(KindOf::Structure));
            assert!(
                guard
                    .behavior_modules()
                    .iter()
                    .any(|module| module.name().as_str() == "ActiveBody")
            );
            assert_eq!(
                guard
                    .get_body_module()
                    .expect("actual authored garrison Body")
                    .lock()
                    .unwrap()
                    .get_health(),
                100.0
            );
        }
        object
    }

    pub(super) fn infantry(name: &str, id: ObjectID, player_index: u32) -> Arc<RwLock<Object>> {
        let team = Arc::new(RwLock::new(Team::new(
            format!("{name}Team").into(),
            id + 10_000,
        )));
        team.write()
            .expect("team write")
            .set_controlling_player_id(Some(player_index));
        let mut template = DefaultThingTemplate::new(name.to_string());
        let mut fields = HashMap::new();
        fields.insert("KindOf".to_string(), "INFANTRY".to_string());
        template
            .parse_object_fields_from_ini(&fields)
            .expect("valid template fixture");
        Object::new_with_id(
            Arc::new(template),
            id,
            ObjectStatusMaskType::none(),
            Some(team),
        )
        .expect("infantry test object")
    }

    pub(super) fn cleanup_objects(ids: &[ObjectID]) {

        for id in ids {
            OBJECT_REGISTRY.unregister_object(*id);
        }
        ThePlayerList().write().expect("player list write").clear();
    }

    #[test]
    fn trait_containment_uses_garrison_lifecycle_like_cpp() {
        if !isolated_garrison_case(concat!(
            module_path!(),
            "::trait_containment_uses_garrison_lifecycle_like_cpp"
        )) {
            return;
        }
        reset_players();
        let owner = owned_object("GarrisonOwner", 96001, 0);
        let passenger = infantry("GarrisonPassenger", 96002, 0);
        let mut contain =
            crate::object::contain::bound_to_test_world(GarrisonContain::new(Arc::downgrade(&owner), ModuleDataHandle::new(ContainModuleDataAdapter::new(authored_capacity_one(false))))
                .expect("garrison contain"));

        ContainModuleInterface::contain_object(&mut contain, 96002).expect("contain passenger");

        assert_eq!(ContainModuleInterface::get_contained_count(&contain), 1);
        assert_eq!(
            passenger.read().expect("passenger read").get_contained_by(),
            Some(96001)
        );
        assert!(
            passenger
                .read()
                .expect("passenger read")
                .is_disabled_by_type(DisabledType::Held)
        );
        assert!(
            passenger
                .read()
                .expect("passenger read")
                .get_weapon_bonus_condition()
                .contains(WeaponBonusConditionFlags::GARRISONED)
        );
        assert!(
            owner
                .read()
                .expect("owner read")
                .test_status(ObjectStatusTypes::CanAttack)
        );

        cleanup_objects(&[96001, 96002]);
    }

    #[test]
    fn trait_release_clears_last_garrison_occupant_state_like_cpp() {
        if !isolated_garrison_case(concat!(
            module_path!(),
            "::trait_release_clears_last_garrison_occupant_state_like_cpp"
        )) {
            return;
        }
        reset_players();
        let owner = owned_object("GarrisonReleaseOwner", 96003, 0);
        let passenger = infantry("GarrisonReleasePassenger", 96004, 0);
        let mut contain =
            crate::object::contain::bound_to_test_world(GarrisonContain::new(Arc::downgrade(&owner), ModuleDataHandle::new(ContainModuleDataAdapter::new(authored_capacity_one(false))))
                .expect("garrison contain"));

        ContainModuleInterface::contain_object(&mut contain, 96004).expect("contain passenger");
        contain.hide_garrisoned_state_from_non_allies = true;
        ContainModuleInterface::release_object(&mut contain, 96004).expect("release passenger");

        assert_eq!(ContainModuleInterface::get_contained_count(&contain), 0);
        assert_eq!(
            passenger.read().expect("passenger read").get_contained_by(),
            None
        );
        assert!(
            !passenger
                .read()
                .expect("passenger read")
                .is_disabled_by_type(DisabledType::Held)
        );
        assert!(
            !passenger
                .read()
                .expect("passenger read")
                .get_weapon_bonus_condition()
                .contains(WeaponBonusConditionFlags::GARRISONED)
        );
        assert!(
            !owner
                .read()
                .expect("owner read")
                .test_status(ObjectStatusTypes::CanAttack)
        );
        assert!(!contain.hide_garrisoned_state_from_non_allies);

        cleanup_objects(&[96003, 96004]);
    }

    #[test]
    fn mobile_garrison_moves_every_contained_object_like_cpp() {
        if !isolated_garrison_case(concat!(
            module_path!(),
            "::mobile_garrison_moves_every_contained_object_like_cpp"
        )) {
            return;
        }
        reset_players();
        let owner = owned_object("MobileGarrisonOwner", 96005, 0);
        let passenger = infantry("MobileGarrisonPassenger", 96006, 0);
        let data = authored_capacity_one(true);
        let mut contain =
            crate::object::contain::bound_to_test_world(GarrisonContain::new(Arc::downgrade(&owner), ModuleDataHandle::new(ContainModuleDataAdapter::new(data))).expect("mobile garrison contain"));

        ContainModuleInterface::contain_object(&mut contain, 96006).expect("contain passenger");
        let new_pos = Coord3D::new(123.0, 456.0, 7.0);
        owner
            .write()
            .expect("owner write")
            .set_position(&new_pos)
            .expect("set owner position");
        contain.move_objects_with_me().expect("move occupants");

        assert_eq!(
            *passenger.read().expect("passenger read").get_position(),
            new_pos
        );

        cleanup_objects(&[96005, 96006]);
    }
}
