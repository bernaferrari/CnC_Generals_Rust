#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_resolves_mob_members_once_and_keeps_the_lead_unit() {
        let ids = [9, 7, 11, 7, 9, 12].map(ObjectId).to_vec();
        let result = unique_selection_ids(ids, |id| {
            if matches!(id.0, 9 | 11) { ObjectId(1) } else { id }
        });
        assert_eq!(result, [ObjectId(1), ObjectId(7), ObjectId(12)]);
        let solo = unique_selection_ids(vec![ObjectId(9)], |_| ObjectId(1));
        assert_eq!(solo, [ObjectId(1)]);
    }

    #[test]
    fn selection_detaches_only_changed_units_and_preserves_published_indexes() {
        use crate::presentation_frame::PresentationFrame;
        use std::sync::Arc;

        let mut world = GameLogic::new();
        let mut unit = ThingTemplate::new("SelectionUnit");
        unit.add_kind_of(KindOf::Selectable).add_kind_of(KindOf::Infantry).set_health(100.);
        world.definitions.templates.insert(unit.name.clone(), unit);
        let ids: Vec<_> = (0..64)
            .map(|i| world.create_object("SelectionUnit", Team::USA, Vec3::X * i as f32).unwrap())
            .collect();
        let base = Arc::new(PresentationFrame::try_build_from_logic(&mut world, 0).unwrap());
        let representatives = base.objects.model_representatives();
        assert!(!representatives.is_empty());
        assert!(!base.objects.by_id(ids[8]).unwrap().selected);

        let mut selected = base.clone();
        PresentationFrame::mirror_selection(&mut selected, vec![ids[8], ids[3]]);
        assert_eq!(selected.selected, [ids[8], ids[3]]);
        assert_eq!(representatives.as_ptr(), selected.objects.model_representatives().as_ptr());
        for (original, next) in base.objects.iter().zip(&selected.objects) {
            let changed = next.id == ids[8] || next.id == ids[3];
            assert_eq!(next.selected, changed);
            assert!(!original.selected);
            assert_eq!(original.shares_payload_with(next), !changed);
        }

        let before_order_change = selected.clone();
        PresentationFrame::mirror_selection(&mut selected, vec![ids[3], ids[8]]);
        assert_eq!(selected.selected[0], ids[3]);
        assert_eq!(before_order_change.objects.as_ptr(), selected.objects.as_ptr());
        let repeated = selected.clone();
        PresentationFrame::mirror_selection(&mut selected, vec![ids[3], ids[8]]);
        assert!(Arc::ptr_eq(&repeated, &selected));
        PresentationFrame::mirror_selection(&mut selected, Vec::new());
        assert!(selected.objects.iter().all(|row| !row.selected));
        assert!(repeated.objects.by_id(ids[8]).unwrap().selected);
        assert!(selected.objects[0].shares_payload_with(&base.objects[0]));
    }

    #[test]
    fn named_view_command_center_moves_only_receiving_world_and_requires_owned_structure() {
        use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
        use glam::Vec3;

        fn world(position: Vec3) -> GameLogic {
            let mut world = GameLogic::new();
            let mut map = game_engine::map_data::MapData::new();
            map.width = 128;
            map.height = 128;
            map.heightmap = vec![0; 128 * 128];
            map.boundaries = vec![glam::IVec2::new(128, 128)];
            world.services.world_services.terrain().write().unwrap().map_state_mut().admit_geometry(map).unwrap();
            world.get_players_mut().insert(0, Player::new(0, Team::USA, "local", true));
            world.get_players_mut().insert(1, Player::new(1, Team::USA, "other", false));
            assert!(world.select_local_player(Some(0)));
            let mut center = ThingTemplate::new("TestCameraCenter");
            center.add_kind_of(KindOf::CommandCenter).add_kind_of(KindOf::Structure).set_health(1000.0);
            world.definitions.templates.insert("TestCameraCenter".into(), center);
            let own = world.create_object_for_player("TestCameraCenter", 0, position).unwrap();
            let foreign = world.create_object_for_player("TestCameraCenter", 1, Vec3::new(200., 0., 200.)).unwrap();
            assert_ne!(own, foreign);
            world.get_player_mut(0).unwrap().selected_objects = vec![foreign];
            world.view.session_view.target = Vec3::new(640., 0., 640.);
            world.view.session_view.camera.native_camera.initialize_map(0., 300., 37.5, 0.);
            world.view.session_view.camera.native_camera.set_height(200., 100., 300.);
            world.commit_native_camera_with_effects(&mut Default::default()).unwrap();
            world
        }

        let mut owner = world(Vec3::new(850., 0., 850.));
        let peer = world(Vec3::new(350., 0., 350.));
        assert_eq!(owner.get_player(0).unwrap().selected_objects, peer.get_player(0).unwrap().selected_objects);
        let peer_target = peer.view.session_view.target;
        let peer_view = peer.view.session_view.camera.view_matrix;
        let old_view = owner.view.session_view.camera.view_matrix;
        assert!(execute_named_view_command_center(&mut owner, &mut Default::default()));
        assert!((owner.view.session_view.target.x - 850.).abs() < 0.1);
        assert!((owner.view.session_view.target.z - 850.).abs() < 0.1);
        assert_ne!(owner.view.session_view.camera.view_matrix, old_view);
        assert_eq!(peer.view.session_view.target, peer_target);
        assert_eq!(peer.view.session_view.camera.view_matrix, peer_view);
        let foreign = owner.get_player(0).unwrap().selected_objects[0];
        owner.view.session_view.target = Vec3::new(640., 0., 640.);
        let command = crate::command_system::GameCommand {
            command_type: crate::command_system::command_type_from_button_name("Command_ViewCommandCenter").unwrap(),
            player_id: 0,
            command_id: 0,
            timestamp: game_engine::common::clock::wall_time(),
            selected_units: vec![foreign],
            modifier_keys: Default::default(),
        };
        assert!(matches!(
            crate::command_executor::CommandExecutor::new(&mut owner, 0).execute_command(command),
            Ok(crate::command_system::CommandResult::Success)
        ));
        assert!((owner.view.session_view.target.x - 850.).abs() < 0.1);
        assert_eq!(peer.view.session_view.target, peer_target);

        let mut no_owned = world(Vec3::new(850., 0., 850.));
        no_owned.get_players_mut().insert(2, Player::new(2, Team::USA, "empty", true));
        assert!(no_owned.select_local_player(Some(2)));
        let before = no_owned.view.session_view.target;
        assert!(!execute_named_view_command_center(&mut no_owned, &mut Default::default()));
        assert_eq!(no_owned.view.session_view.target, before);
    }

    #[test]
    fn attack_objects_position_weapon_uses_click_location_and_keeps_shot_budget() {
        let click = glam::Vec3::new(41.0, 0.0, -23.0);
        let command = resolve_pending_weapon_command(
            PendingWeaponCommand {
                weapon_slot: crate::command_system::WeaponSlot::Primary,
                max_shots_to_fire: 1,
                // C++ CommandOption::ATTACK_OBJECTS_POSITION.
                options: 0x0000_1000,
            },
            click,
            Some(crate::game_logic::ObjectId(77)),
        );

        assert_eq!(
            command,
            crate::command_system::CommandType::DoWeapon {
                weapon_slot: crate::command_system::WeaponSlot::Primary,
                max_shots_to_fire: 1,
                target: crate::command_system::WeaponTarget::Location(click),
            }
        );
    }

    #[test]
    fn no_target_special_powers_do_not_invent_need_pos() {
        use crate::command_system::SpecialPowerType as P;
        const NEED_POS: u32 = 0x0000_0020;
        for power in [
            P::CiaIntelligence,
            P::CommunicationsDownload,
            P::DetonateDirtyNuke,
            P::BurtonRemoteCharges,
            P::DemoKellRemoteCharges,
            P::BaikonurRocket,
            P::BattlePlanBombardment,
            P::BattlePlanHoldTheLine,
            P::BattlePlanSearchAndDestroy,
        ] {
            assert_eq!(
                special_power_pending_options(&power),
                0,
                "{power:?} leftover can_do_special_power is no-option"
            );
        }
        assert_eq!(
            special_power_pending_options(&P::SpySatellite) & NEED_POS,
            NEED_POS
        );
        assert_eq!(
            special_power_pending_options(&P::ParticleCannon) & NEED_POS,
            NEED_POS
        );
    }

    #[test]
    fn retail_combat_drop_keeps_object_click_precedence_over_its_position_option() {
        let click = glam::Vec3::new(41.0, 0.0, -23.0);
        let target_id = crate::game_logic::ObjectId(77);
        // Parsed Command_CombatDrop: enemy | neutral | ally | position |
        // multi-select | context command.
        let retail = PendingCombatDropCommand {
            options: 0x0000_0327,
        };

        assert_eq!(
            resolve_pending_combat_drop_command(retail.clone(), click, Some(target_id)),
            Some(crate::command_system::CommandType::CombatDrop {
                target: crate::command_system::DropTarget::Object(target_id),
            })
        );
        assert_eq!(
            resolve_pending_combat_drop_command(retail, click, None),
            Some(crate::command_system::CommandType::CombatDrop {
                target: crate::command_system::DropTarget::Location(click),
            })
        );
    }

    #[test]
    fn combat_drop_without_a_parsed_target_mode_fails_closed() {
        assert_eq!(
            resolve_pending_combat_drop_command(
                PendingCombatDropCommand { options: 0 },
                glam::Vec3::ZERO,
                Some(crate::game_logic::ObjectId(77)),
            ),
            None
        );
    }

    #[test]
    fn selected_satellite_uses_its_own_timer_in_a_multi_power_command_center() {
        use crate::command_system::SpecialPowerType;
        let module = |name: &str, ready: bool| generals_presentation::SpecialPowerModulePresentationState {
            template_name: name.into(),
            ready,
            percent_ready: if ready { 1. } else { 0. },
            in_use: false,
            detonate_without_charges: false,
        };
        for ready in [true, false] {
            let modules = [
                module("SuperweaponDaisyCutter", !ready),
                module("SpecialPowerSpySatellite", ready),
            ];
            let (power, selected) = selected_module_for_button(&SpecialPowerType::SpySatellite, &modules).unwrap();
            assert_eq!(power, SpecialPowerType::SpySatellite);
            assert_eq!(selected.ready, ready);
            assert!(selected_module_for_button(&SpecialPowerType::SpySatellite, &modules[..1]).is_none());
        }
    }

    #[test]
    fn retail_superweapon_button_family_keeps_exact_parsed_variant_and_cursor() {
        use crate::command_system::{
            SpecialPowerType as Power, special_power_type_from_template_name,
        };

        let supw_particle =
            special_power_type_from_template_name("SupW_SuperweaponParticleUplinkCannon")
                .expect("retail SupW particle power");
        let laser_particle = special_power_type_from_template_name("Lazr_LaserCannon")
            .expect("retail Lazr particle power");
        let supw_neutron = special_power_type_from_template_name("SupW_SuperweaponNeutronMissile")
            .expect("retail SupW neutron power");

        // The shared visual button must return the exact selected module enum,
        // not its baseline representative.  That is what the command executor
        // uses to locate and spend the matching parsed module timer.
        assert_eq!(
            exact_parsed_structure_power_for_button(&Power::ParticleCannon, supw_particle.clone()),
            Some(supw_particle.clone())
        );
        assert_eq!(
            exact_parsed_structure_power_for_button(&Power::NuclearMissile, supw_neutron.clone()),
            Some(supw_neutron.clone())
        );

        assert!(parsed_structure_superweapon_matches_button(
            &Power::ParticleCannon,
            &laser_particle
        ));
        assert!(parsed_structure_superweapon_matches_button(
            &Power::NuclearMissile,
            &supw_neutron
        ));
        assert!(
            !parsed_structure_superweapon_matches_button(&Power::ParticleCannon, &supw_neutron),
            "a ready neutron missile must not satisfy a Particle Uplink button"
        );
        assert_eq!(
            exact_parsed_structure_power_for_button(&Power::ParticleCannon, supw_neutron.clone()),
            None,
            "a named Particle button must not fall through to an unrelated ready neutron module"
        );

        assert_eq!(
            CnCGameEngine::radius_cursor_type_for_special_power(&supw_particle),
            "PARTICLECANNON"
        );
        assert_eq!(
            CnCGameEngine::radius_cursor_type_for_special_power(&laser_particle),
            "PARTICLECANNON"
        );
        assert_eq!(
            CnCGameEngine::radius_cursor_type_for_special_power(&supw_neutron),
            "NUCLEARMISSILE"
        );
    }

    #[test]
    fn max_selection_warning_substitutes_count_not_raw_key() {
        // C++ SelectionXlat.cpp:283-290 / InGameUI.cpp:120-127
        // TheGameText->fetch("GUI:MaxSelectionSize").format(count)
        assert_eq!(
            format_max_selection_size_message("You may only select %d units.", 25),
            "You may only select 25 units."
        );
        let msg = format_max_selection_size_message("MISSING: 'GUI:MaxSelectionSize'", 25);
        assert!(
            !msg.starts_with("GUI:MaxSelectionSize"),
            "live warning must not show the raw GameText key, got {msg:?}"
        );
        assert!(
            msg.contains("25"),
            "localized warning must include the cap, got {msg:?}"
        );
    }

    #[test]
    fn all_cheer_sound_uses_retail_misc_audio_event() {
        // Retail MiscAudio.ini: AllCheerSound = UI_AllCheerSound, read from
        // the cheering engine's own MiscAudio.
        let world = gamelogic::system::engine_stores::new_world_services();
        world.common().ini.asset_defs.write().misc_audio.all_cheer_sound =
            game_engine::common::ini::ini_misc_audio::AudioEventRTS::from_event_name(
                "UI_AllCheerSound".to_string(),
            );
        let audio = gamelogic::helpers::TheAudio::of(&world);
        play_all_cheer_sound(&audio);
        assert_eq!(audio.misc_audio().all_cheer_sound.get_event_name(), "UI_AllCheerSound");
        let peer = gamelogic::system::engine_stores::new_world_services();
        assert_ne!(
            gamelogic::helpers::TheAudio::of(&peer).misc_audio().all_cheer_sound.get_event_name(),
            "UI_AllCheerSound",
            "a peer engine without that MiscAudio.ini does not see it"
        );
    }

    #[test]
    fn command_button_unit_specific_sound_resolves_from_receiving_catalog() {
        // Two instances author the same button name with different sounds;
        // each resolves only its own catalog.
        let a = game_engine::common::common_services::CommonServices::new();
        let b = game_engine::common::common_services::CommonServices::new();
        for (services, sound) in [(&a, "BlackLotusVoiceModeBuilding"), (&b, "PeerVoice")] {
            services
                .ini
                .ui_defs
                .write()
                .control_bar
                .new_command_button("Command_BlackLotusHackBuilding".to_string())
                .unit_specific_sound =
                game_engine::common::ini::ini_misc_audio::AudioEventRTS::from_event_name(
                    sound.to_string(),
                );
        }
        let da = game_engine::common::ini::command_definitions::CommandDefinitions::from_common(&a);
        let db = game_engine::common::ini::command_definitions::CommandDefinitions::from_common(&b);
        assert_eq!(
            named_command_unit_specific_sound(&da, "Command_BlackLotusHackBuilding").as_deref(),
            Some("BlackLotusVoiceModeBuilding")
        );
        assert_eq!(
            named_command_unit_specific_sound(&db, "Command_BlackLotusHackBuilding").as_deref(),
            Some("PeerVoice")
        );
        let empty = game_engine::common::ini::command_definitions::CommandDefinitions::from_common(&game_engine::common::common_services::CommonServices::new());
        assert_eq!(named_command_unit_specific_sound(&empty, "Command_BlackLotusHackBuilding"), None);
    }

    #[test]
    fn radius_cursor_attack_ground_is_not_table_zero() {
        assert_eq!(
            receiving_special_radius_for_type(
                &crate::game_logic::GameLogic::new(),
                "OFFENSIVE_SPECIALPOWER"
            ),
            0.0
        );
    }
}

#[cfg(test)]
mod modern_production_tests {
    use super::distribute_training;
    use crate::game_logic::ObjectId;

    #[test]
    fn modern_production_assigns_five_total_in_shortest_queue_order() {
        let (a, b, c) = (ObjectId(4), ObjectId(7), ObjectId(8));
        let lanes = [(a, 2, false), (b, 0, false), (c, 0, true)];
        assert_eq!(distribute_training(lanes.into_iter(), 1), [(b, 1)]);
        assert_eq!(distribute_training(lanes.into_iter(), 5), [(b, 2), (a, 1), (b, 1), (a, 1)]);
        assert_eq!(distribute_training([(a, 8, false), (b, 9, false), (c, 7, true)].into_iter(), 5),
            [(a, 1), (c, 2)]);
        assert!(distribute_training(std::iter::empty(), 5).is_empty());
    }
}
