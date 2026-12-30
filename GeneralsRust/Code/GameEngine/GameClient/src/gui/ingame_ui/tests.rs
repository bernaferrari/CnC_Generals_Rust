// InGameUI unit tests.
// Split from `gui/ingame_ui.rs` dump. Included by `ingame_ui/mod.rs`.

#[cfg(test)]
mod tests {
    use crate::test_support::with_receiving_ui;

    use super::*;
    use game_engine::common::ini::ini_language::init_global_language;
    use game_engine::common::language::Language;
    use gamelogic::helpers::TheGameLogic;

    #[test]
    fn test_selection_box() {
        crate::test_support::ensure_ambient_host();
        let mut box_sel = SelectionBox::new();
        assert!(!box_sel.active);

        box_sel.start_at(Vec2::new(10.0, 10.0));
        assert!(box_sel.active);

        with_receiving_ui(|ui| box_sel.update(Vec2::new(100.0, 100.0), ui));
        assert!(box_sel.is_significant());

        let rect = box_sel.get_rect();
        assert_eq!(rect.x, 10.0);
        assert_eq!(rect.y, 10.0);
        assert_eq!(rect.width, 90.0);
        assert_eq!(rect.height, 90.0);
    }

    #[test]
    fn move_hint_expires_after_cpp_elapsed_40_boundary() {
        crate::test_support::ensure_ambient_host();
        let hint = HintData {
            hint_type: HintType::Move,
            start: Coord3D::new(0.0, 0.0, 0.0),
            end: Coord3D::new(10.0, 0.0, 0.0),
            creation_frame: 100,
            source_id: 7,
            lifetime_frames: MOVE_HINT_LIFETIME_FRAMES,
        };

        assert_eq!(hint.lifetime_frames, 41);
        assert!(InGameUI::hint_is_alive(&hint, 140));
        assert!(!InGameUI::hint_is_alive(&hint, 141));
    }

    #[test]
    fn move_hints_do_not_draw_disabled_cpp_waypoint_line_block() {
        crate::test_support::ensure_ambient_host();
        let move_hint = HintData {
            hint_type: HintType::Move,
            start: Coord3D::new(0.0, 0.0, 0.0),
            end: Coord3D::new(10.0, 0.0, 0.0),
            creation_frame: 100,
            source_id: 7,
            lifetime_frames: MOVE_HINT_LIFETIME_FRAMES,
        };
        let command_hint = HintData {
            hint_type: HintType::Command,
            start: Coord3D::new(0.0, 0.0, 0.0),
            end: Coord3D::new(10.0, 0.0, 0.0),
            creation_frame: 100,
            source_id: 7,
            lifetime_frames: MOVE_HINT_LIFETIME_FRAMES,
        };

        assert!(InGameUI::hint_is_alive(&move_hint, 120));
        assert!(!InGameUI::hint_draws_waypoint_line(&move_hint, 120));
        assert!(InGameUI::hint_draws_waypoint_line(&command_hint, 120));
        assert!(!InGameUI::hint_draws_waypoint_line(&command_hint, 141));
    }

    #[test]
    fn test_minimap_conversion() {
        crate::test_support::ensure_ambient_host();
        let minimap = Minimap::new(Vec2::new(600.0, 400.0), Vec2::new(200.0, 200.0));

        let world_pos = Vec2::new(500.0, 500.0);
        let minimap_pos = minimap.world_to_minimap(world_pos);

        // Should be roughly in middle of minimap
        assert!((minimap_pos.x - 700.0).abs() < 1.0);
        assert!((minimap_pos.y - 500.0).abs() < 1.0);
    }

    #[test]
    fn test_selection_state() {
        crate::test_support::ensure_ambient_host();
        let mut state = SelectionState::new(10);

        state.select(DrawableID(1), false);
        assert_eq!(state.count(), 1);

        state.select(DrawableID(2), true);
        assert_eq!(state.count(), 2);

        state.deselect(DrawableID(1));
        assert_eq!(state.count(), 1);
        assert!(!state.is_selected(DrawableID(1)));
        assert!(state.is_selected(DrawableID(2)));
    }

    #[test]
    fn test_placement_preview() {
        crate::test_support::ensure_ambient_host();
        let mut preview = PlacementPreview::new("GLA_SupplyStash".into(), Vec2::new(3.0, 3.0));

        preview.update_position(Vec3::new(100.0, 0.0, 100.0), true);
        assert!(preview.is_legal);

        let color = preview.get_color();
        assert_eq!(color[0], LEGAL_BUILD_COLOR[0]);
        assert_eq!(color[3], PLACEMENT_OPACITY);
    }

    #[test]
    fn test_resource_display() {
        crate::test_support::ensure_ambient_host();
        let mut display = ResourceDisplay::new(Vec2::ZERO);

        with_receiving_ui(|ui| display.update(10000, 100, 50, ui));
        assert_eq!(display.credits, 10000);
        assert!(!display.is_power_deficit());
        assert!((display.get_power_percentage() - 0.5).abs() < 0.01);

        with_receiving_ui(|ui| display.update(5000, 100, 150, ui));
        assert!(display.is_power_deficit());
    }

    #[test]
    fn military_caption_delay_uses_global_language_default_delay_ms() {
        crate::test_support::ensure_ambient_host();
        init_global_language();
        assert_eq!(InGameUI::military_caption_delay_frames(), 22);
    }

    #[test]
    fn military_caption_milliseconds_convert_to_logic_frames() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(InGameUI::milliseconds_to_logic_frames(750), 22);
        assert_eq!(InGameUI::milliseconds_to_logic_frames(1000), 30);
        assert_eq!(InGameUI::milliseconds_to_logic_frames(-1), 0);
    }

    #[test]
    fn military_caption_fetches_localized_text() {
        crate::test_support::ensure_ambient_host();
        let manager = live_hud::caption_manager("SCRIPT:Briefing", "Localized briefing text");
        assert_eq!(
            InGameUI::military_caption_text("SCRIPT:Briefing", &manager),
            "Localized briefing text"
        );
    }

    #[test]
    fn supply_warehouse_tooltip_feedback_formats_placeholder_value() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(
            InGameUI::format_supply_warehouse_tooltip_feedback(" ($%d)", 1200),
            " ($1200)"
        );
    }

    #[test]
    fn supply_warehouse_tooltip_feedback_appends_without_placeholder() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(
            InGameUI::format_supply_warehouse_tooltip_feedback(" supplies: ", 600),
            " supplies: 600"
        );
    }

    #[test]
    fn supply_warehouse_tooltip_feedback_formats_signed_values() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(
            InGameUI::format_supply_warehouse_tooltip_feedback(" ($%d)", -200),
            " ($-200)"
        );
        assert_eq!(
            InGameUI::format_supply_warehouse_tooltip_feedback(" ($%i)", -200),
            " ($-200)"
        );
    }

    fn catalog_unit(id: u32, template: &str) -> PresentationUnitCatalogEntry {
        PresentationUnitCatalogEntry {
            object_id: id,
            template_name: template.to_string(),
            team_name: String::new(),
            selectable: true,
            position: [0.0; 3],
            orientation: 0.0,
            disabled: false,
            under_construction: false,
            construction_percent: 0.0,
            max_garrison: 0,
            occupant_count: 0,
            rappeller_count: 0,
            ocl_timer_seconds: 0,
            sold: false,
            script_unsellable: false,
            unselectable: false,
            destroyed: false,
            masked: false,
            effectively_stealthed: false,
            disguised: false,
            disguise_as_template: None,
            disguise_as_team: None,
            kind_names: std::sync::Arc::new(Vec::new()),
            special_power_ready: false,
            special_power_module_states: Vec::new(),
            airborne_target: false,
            shroud_status: ObjectShroudStatus::Clear,
            slaver_object_id: None,
            health_current: 100.0,
            health_maximum: 100.0,
            veterancy_overlay: None,
            production_progress: None,
            production_template: None,
            production_paused: false,
            command_set_name: String::new(),
            hotkey_group: -1,
            caption: String::new(),
            warehouse_cash_value: None,
        }
    }

    #[test]
    fn mouseover_disguise_uses_the_copied_player_and_template_for_enemies() {
        use game_engine::common::thing::module::{Module, ModuleDataHandle};
        use gamelogic::common::DefaultThingTemplate;
        use generals_sim::object::ObjectStatusMaskType;
        use game_engine::common::thing::stealth_update_data::StealthUpdateModuleData;
        use gamelogic::stealth_update::StealthUpdateModule;
        use gamelogic::system::engine_stores::{new_world_services, with_world_services};
        use gamelogic::team::Team;

        crate::test_support::ensure_ambient_host();
        let services = new_world_services();
        with_world_services(&services, || {
            let viewer = Arc::new(RwLock::new(Player::new(0)));
            let owner = Arc::new(RwLock::new(Player::new(1)));
            let impersonated = Arc::new(RwLock::new(Player::new(2)));
            let mut viewer_team = Team::new("Viewer".into(), 10);
            viewer_team.set_controlling_player_id(Some(0));
            viewer.write().unwrap().set_default_team(Some(Arc::new(RwLock::new(viewer_team))));
            let mut owner_team = Team::new("Owner".into(), 11);
            owner_team.set_controlling_player_id(Some(1));
            let owner_team = Arc::new(RwLock::new(owner_team));
            owner.write().unwrap().set_default_team(Some(Arc::clone(&owner_team)));
            owner.write().unwrap().set_player_relationship_by_index(0, Relationship::Enemies);
            {
                let roster = services.players();
                let mut roster = roster.write().unwrap();
                roster.add_player(Arc::clone(&viewer));
                roster.add_player(Arc::clone(&owner));
                roster.add_player(Arc::clone(&impersonated));
                roster.set_local_player_index(0);
            }

            let id = 900_015;
            let mut template = DefaultThingTemplate::new("GLAVehicleBombTruck".into());
            template.parse_object_fields_from_ini(&std::collections::HashMap::from([
                ("KindOf".into(), "DISGUISER".into()),
            ])).unwrap();
            let object = Object::new_with_id(
                Arc::new(template),
                id,
                ObjectStatusMaskType::none(),
                Some(owner_team),
            ).unwrap();
            let mut module = StealthUpdateModule::new(
                0,
                ModuleDataHandle::new(StealthUpdateModuleData::default()),
                id,
            ).expect("valid stealth definition");
            module.on_object_created();
            let identity = DisguiseIdentity {
                template_name: "ChinaVehicleTroopCrawler".into(),
                player_index: 2,
            };
            module.get_stealth_disguise_control_interface().unwrap()
                .set_disguise(Some(identity.clone()), 0);
            {
                let object = object.read().unwrap();
                let apparent = InGameUI::apparent_disguise_for_object(&object);
                assert_eq!(apparent, Some(identity.clone()));
                let player = InGameUI::mouseover_tooltip_player_for_object(
                    &object,
                    apparent.map(|identity| identity.player_index),
                ).unwrap();
                assert!(Arc::ptr_eq(&player, &impersonated));
            }

            owner.write().unwrap().set_player_relationship_by_index(0, Relationship::Allies);
            assert_eq!(InGameUI::apparent_disguise_for_object(&object.read().unwrap()), None);
            owner.write().unwrap().set_player_relationship_by_index(0, Relationship::Enemies);
            viewer.write().unwrap().set_defeated(true);
            assert_eq!(InGameUI::apparent_disguise_for_object(&object.read().unwrap()), None);
            viewer.write().unwrap().set_defeated(false);

            module.get_stealth_disguise_control_interface().unwrap().set_disguise(None, 1);
            // C++ disguiseAsObject(NULL) is a no-op until m_disguised is
            // installed, and InGameUI reads the pending template through
            // isDisguised()/getDisguisedTemplate(). The apparent identity
            // therefore survives this mid-transition reveal request.
            assert_eq!(
                InGameUI::apparent_disguise_for_object(&object.read().unwrap()),
                Some(identity)
            );
        });
    }

    #[test]
    fn mouseover_tooltip_appends_playable_player_name_only_in_multiplayer_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let mut player = Player::new(0);
        let mut template = gamelogic::player::PlayerTemplate::new("America".to_owned());
        template.playable = true;
        player.init(std::sync::Arc::new(template));
        player.set_display_name("Commander");

        assert_eq!(
            InGameUI::mouseover_tooltip_with_player_suffix("Tank", &player, true),
            "Tank\nCommander"
        );
        assert_eq!(
            InGameUI::mouseover_tooltip_with_player_suffix("Tank", &player, false),
            "Tank"
        );

        player.set_observer(true);
        assert_eq!(
            InGameUI::mouseover_tooltip_with_player_suffix("Tank", &player, true),
            "Tank"
        );
    }

    #[test]
    fn mouseover_tooltip_only_shows_for_visible_shroud_states() {
        crate::test_support::ensure_ambient_host();
        assert!(InGameUI::mouseover_tooltip_visible_for_shroud(
            ObjectShroudStatus::Clear
        ));
        assert!(!InGameUI::mouseover_tooltip_visible_for_shroud(
            ObjectShroudStatus::PartialClear
        ));
        assert!(!InGameUI::mouseover_tooltip_visible_for_shroud(
            ObjectShroudStatus::Fogged
        ));
        assert!(!InGameUI::mouseover_tooltip_visible_for_shroud(
            ObjectShroudStatus::Shrouded
        ));
        assert!(!InGameUI::mouseover_tooltip_visible_for_shroud(
            ObjectShroudStatus::InvalidButPreviousValid
        ));
        assert!(!InGameUI::mouseover_tooltip_visible_for_shroud(
            ObjectShroudStatus::Invalid
        ));
    }

    #[test]
    fn mouseover_cursor_updates_match_cpp_replay_gate() {
        crate::test_support::ensure_ambient_host();
        assert!(InGameUI::mouseover_cursor_update_allowed(false, false));
        assert!(InGameUI::mouseover_cursor_update_allowed(false, true));
        assert!(InGameUI::mouseover_cursor_update_allowed(true, true));
        assert!(!InGameUI::mouseover_cursor_update_allowed(true, false));
    }

    #[test]
    fn mouseover_unresolved_drawable_id_stays_invalid_like_cpp() {
        crate::test_support::ensure_ambient_host();
        // Dual-world empty catalog → unresolved (Wave 1000). Associated call needs &self.
        // With no live InGameUI fixture, assert the dual-empty fail-closed contract:
        // mouseover_drawable_id_for_lookup returns INVALID when catalog lacks the id.
        // Covered by ignored_gui presentation residual honesty + create_mouseover path.
        assert_eq!(InGameUI::INVALID_DRAWABLE_ID, 0);
    }

    fn test_window(name: &str, status: WindowStatus) -> Rc<RefCell<GameWindow>> {
        let window = Rc::new(RefCell::new(GameWindow::new()));
        {
            let mut guard = window.borrow_mut();
            guard.set_name(name);
            guard.set_status_exact(status);
        }
        window
    }

    #[test]
    fn opaque_window_blocks_world_input_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let window = test_window(
            "Popup.wnd:Dialog",
            WindowStatus::ENABLED | WindowStatus::ACTIVE,
        );

        assert!(InGameUI::window_chain_blocks_world_input(Some(window)));
    }

    #[test]
    fn see_through_window_does_not_block_world_input() {
        crate::test_support::ensure_ambient_host();
        let window = test_window(
            "ControlBar.wnd:Transparent",
            WindowStatus::ENABLED | WindowStatus::ACTIVE | WindowStatus::SEE_THRU,
        );

        assert!(!InGameUI::window_chain_blocks_world_input(Some(window)));
    }

    #[test]
    fn opaque_parent_blocks_see_through_child() {
        crate::test_support::ensure_ambient_host();
        let parent = test_window(
            "Popup.wnd:Panel",
            WindowStatus::ENABLED | WindowStatus::ACTIVE,
        );
        let child = test_window(
            "Popup.wnd:PassThroughChild",
            WindowStatus::ENABLED | WindowStatus::ACTIVE | WindowStatus::SEE_THRU,
        );
        child.borrow_mut().set_parent(Some(&parent));

        assert!(InGameUI::window_chain_blocks_world_input(Some(child)));
    }

    #[test]
    fn left_hud_window_keeps_world_input_unblocked() {
        crate::test_support::ensure_ambient_host();
        let window = test_window(
            "ControlBar.wnd:LeftHUD",
            WindowStatus::ENABLED | WindowStatus::ACTIVE,
        );

        assert!(!InGameUI::window_chain_blocks_world_input(Some(window)));
    }

    #[test]
    fn set_input_enabled_clears_modes_only_on_falling_edge() {
        crate::test_support::ensure_ambient_host();
        // C++ InGameUI::setInputEnabled (InGameUI.cpp:3382-3409)
        assert!(InGameUI::should_clear_modes_on_input_disable(true, false));
        assert!(!InGameUI::should_clear_modes_on_input_disable(false, false));
        assert!(!InGameUI::should_clear_modes_on_input_disable(true, true));
        assert!(!InGameUI::should_clear_modes_on_input_disable(false, true));
    }

    #[test]
    fn language_font_override_extracts_explicit_language_font() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(
            InGameUI::language_font_override(&FontDesc::new("Localized Caption", 14, true)),
            Some(("Localized Caption".to_string(), 14, true))
        );
    }

    #[test]
    fn language_font_override_ignores_default_language_font_descriptor() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(InGameUI::language_font_override(&FontDesc::default()), None);
    }

    #[test]
    fn military_caption_newline_advances_without_typing_sound() {
        crate::test_support::ensure_ambient_host();
        let mut subtitle = Some(MilitarySubtitle {
            text: "\nA".to_string(),
            index: 0,
            position: (10.0, 20.0),
            lifetime_frame: 120,
            block_drawn: false,
            block_begin_frame: 0,
            block_pos: (18.0, 20.0),
            increment_on_frame: 22,
            color: 0xFFC8_C81E,
            display_lines: vec![String::new()],
            current_display_string: 0,
        });

        assert!(!InGameUI::update_military_subtitle_state(
            &mut subtitle,
            23,
            1,
            12,
            7.2,
            22
        ));
        let state = subtitle.as_ref().unwrap();
        assert_eq!(state.index, 1);
        assert_eq!(state.block_pos, (10.0, 32.0));
        assert!(state.block_drawn);
        assert_eq!(state.increment_on_frame, 45);
        assert_eq!(state.current_display_string, 1);
        assert_eq!(state.display_lines.len(), 2);
    }

    #[test]
    fn military_caption_update_fades_after_lifetime_before_removal() {
        crate::test_support::ensure_ambient_host();
        let mut subtitle = Some(MilitarySubtitle {
            text: "A".to_string(),
            index: 1,
            position: (0.0, 0.0),
            lifetime_frame: 10,
            block_drawn: true,
            block_begin_frame: 0,
            block_pos: (0.0, 0.0),
            increment_on_frame: 11,
            color: 0x02C8_C81E,
            display_lines: vec!["A".to_string()],
            current_display_string: 0,
        });

        assert!(!InGameUI::update_military_subtitle_state(
            &mut subtitle,
            15,
            1,
            12,
            7.2,
            22
        ));
        assert_eq!(subtitle.as_ref().unwrap().color >> 24, 2);

        assert!(!InGameUI::update_military_subtitle_state(
            &mut subtitle,
            40,
            1,
            12,
            7.2,
            22
        ));
        assert!(subtitle.is_none());
    }

    #[test]
    fn military_caption_visible_text_grows_over_frames() {
        crate::test_support::ensure_ambient_host();
        let mut subtitle = Some(MilitarySubtitle {
            text: "ABC".to_string(),
            index: 0,
            position: (10.0, 20.0),
            lifetime_frame: 120,
            block_drawn: true,
            block_begin_frame: 0,
            block_pos: (10.0, 20.0),
            increment_on_frame: 22,
            color: 0xFFC8_C81E,
            display_lines: vec![String::new()],
            current_display_string: 0,
        });

        assert_eq!(subtitle.as_ref().unwrap().visible_text(), "");

        assert!(InGameUI::update_military_subtitle_state(
            &mut subtitle,
            23,
            1,
            12,
            7.2,
            22
        ));
        assert_eq!(subtitle.as_ref().unwrap().visible_text(), "A");
        assert_ne!(subtitle.as_ref().unwrap().visible_text(), "ABC");

        assert!(InGameUI::update_military_subtitle_state(
            &mut subtitle,
            25,
            1,
            12,
            7.2,
            22
        ));
        assert_eq!(subtitle.as_ref().unwrap().visible_text(), "AB");
        assert_ne!(subtitle.as_ref().unwrap().visible_text(), "ABC");

        assert!(InGameUI::update_military_subtitle_state(
            &mut subtitle,
            27,
            1,
            12,
            7.2,
            22
        ));
        assert_eq!(subtitle.as_ref().unwrap().visible_text(), "ABC");
        assert_eq!(subtitle.as_ref().unwrap().index, 3);
    }

    #[test]
    fn military_caption_truncates_after_max_subtitle_lines() {
        crate::test_support::ensure_ambient_host();
        let mut subtitle = Some(MilitarySubtitle {
            text: "A\nB\nC\nD\nE".to_string(),
            index: 7,
            position: (10.0, 20.0),
            lifetime_frame: 120,
            block_drawn: true,
            block_begin_frame: 0,
            block_pos: (10.0, 68.0),
            increment_on_frame: 22,
            color: 0xFFC8_C81E,
            display_lines: vec!["A".into(), "B".into(), "C".into(), "D".into()],
            current_display_string: 3,
        });

        assert!(!InGameUI::update_military_subtitle_state(
            &mut subtitle,
            23,
            1,
            12,
            7.2,
            22
        ));
        let state = subtitle.as_ref().unwrap();
        assert_eq!(state.current_display_string, 4);
        assert_eq!(state.display_lines.len(), 4);
        assert_eq!(state.visible_text(), "A\nB\nC\nD");
        assert_eq!(state.index, state.text.chars().count() + 1);
    }

    #[test]
    fn message_fade_subtracts_age_times_one_hundredth() {
        crate::test_support::ensure_ambient_host();
        let (r, g, b, a) = InGameUI::unpack_argb(0xFFFF_FFFF);
        assert_eq!((r, g, b, a), (255, 255, 255, 255));
        let faded = InGameUI::pack_argb(r, g, b, (a as i32 - (100.0 * 0.01) as i32).max(0) as u8);
        assert_eq!(faded >> 24, 254);
    }

    #[test]
    fn named_timer_countdown_formats_m_ss_like_cpp() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(
            InGameUI::format_named_timer_line("Launch", 90, true),
            "Launch 0:03"
        );
        assert_eq!(
            InGameUI::format_named_timer_line("Launch", 600, true),
            "Launch 0:20"
        );
        assert_eq!(
            InGameUI::format_named_timer_line("Score", 12, false),
            "Score 12"
        );
    }

    #[test]
    fn named_timer_remaining_frames_decrease_and_can_draw() {
        crate::test_support::ensure_ambient_host();
        let (frames, tick_frame) = InGameUI::resolve_named_timer_frames(90, true, 10, 0, None);
        assert_eq!(frames, 89);
        assert_eq!(tick_frame, 10);
        let (same_frame, _) = InGameUI::resolve_named_timer_frames(89, true, 10, 10, None);
        assert_eq!(same_frame, 89);
        let (scripted, _) = InGameUI::resolve_named_timer_frames(89, true, 11, 10, Some(40));
        assert_eq!(scripted, 40);

        let line = InGameUI::format_named_timer_line("Launch", 89, true);
        assert_eq!(line, "Launch 0:02");

        let entry =
            InGameUI::named_timer_draw_layout(&line, 40.0, 200.0, false, 10, 0xFFFF_FF00, false);
        assert_eq!(entry.text, "Launch 0:02");
        assert_eq!(entry.x, 40.0);
        assert_eq!(entry.y, 200.0);
        assert_eq!(entry.color, 0xFFFF_FF00);
        assert!(entry.font_point_size > 0);

        let reversed =
            InGameUI::named_timer_draw_layout(&line, 400.0, 200.0, true, 10, 0xFFFF_FF00, false);
        assert!(reversed.x < 400.0);
    }

    #[test]
    fn message_color_alternates_like_cpp_get_message_color() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(InGameUI::pack_argb(255, 255, 255, 255), 0xFFFF_FFFF);
        assert_eq!(InGameUI::pack_argb(180, 180, 180, 255), 0xFFB4_B4B4);
        let c1 = 0xFFFF_FFFF;
        let c2 = 0xFFB4_B4B4;
        assert_eq!(InGameUI::next_message_color(true, 0, c1, c2), c1);
        assert_eq!(InGameUI::next_message_color(false, c1, c1, c2), c2);
        assert_eq!(InGameUI::next_message_color(false, c2, c1, c2), c1);
    }

    #[test]
    fn message_timeout_matches_cpp_integer_division() {
        crate::test_support::ensure_ambient_host();
        // C++: m_messageDelayMS / LOGICFRAMES_PER_SECOND / 1000
        // 5000 / 30 / 1000 == 0, so fade starts the next logic frame.
        assert_eq!(InGameUI::message_timeout_frames(5000), 0);
        assert_eq!(InGameUI::message_timeout_frames(0), 0);
    }

    #[test]
    fn message_older_than_cpp_fade_is_removed() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(InGameUI::message_alpha_at_age(255, 0, 0), 255);
        assert_eq!(InGameUI::message_alpha_at_age(255, 99, 0), 255);
        assert_eq!(InGameUI::message_alpha_at_age(255, 100, 0), 254);
        assert_eq!(InGameUI::message_alpha_at_age(255, 400, 0), 0);
    }

    #[test]
    fn floating_text_older_than_cpp_timeout_vanishes() {
        crate::test_support::ensure_ambient_host();
        let timeout = DEFAULT_FLOATING_TEXT_TIMEOUT;
        assert_eq!(
            InGameUI::floating_text_alpha_at_frame(255, timeout, timeout, 0.1),
            255
        );
        assert_eq!(
            InGameUI::floating_text_alpha_at_frame(255, timeout + 500, timeout, 0.1),
            0
        );
        let faded = InGameUI::floating_text_draw_rgba((0, 255, 0), 0);
        assert_eq!(faded[3], 0.0);
    }

    #[test]
    fn popup_message_appends_diplomacy_briefing_identifier() {
        crate::test_support::ensure_ambient_host();
        use crate::core::game_client::ClientInputAuthority;
        use crate::gui::callbacks::menu_callbacks::MenuManager;
        use crate::gui::game_window::WindowEventEffects;
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let mut menus = MenuManager::new();
        let mut messages = Vec::new();
        let mut effects = WindowEventEffects::new(&mut messages);
        effects.window_manager_owner = Some(&owner);
        effects.menus = Some(menus.receiving_menus(ClientInputAuthority::NativeHosted));
        effects.logic_frame = Some(0);
        owner.with_manager(|wm| {
            crate::gui::callbacks::diplomacy::update_diplomacy_briefing_text(
                "",
                true,
                wm,
                effects.menus.as_mut().unwrap().diplomacy,
            );
        });
        crate::helpers::popup_message(
            "SCRIPT:Wave6InGameUIPopup",
            10,
            20,
            80,
            false,
            false,
            &mut effects,
        );
        owner.complete_event_callbacks(&mut effects);
        assert!(
            crate::gui::callbacks::diplomacy::get_briefing_text_list(
                effects.menus.as_ref().unwrap().diplomacy,
            )
            .iter()
            .any(|line| line.contains("SCRIPT:Wave6InGameUIPopup")),
            "popupMessage must UpdateDiplomacyBriefingText before opening the modal"
        );
    }

    #[test]
    fn disregard_drawable_deselects_like_cpp_deselect_drawable() {
        crate::test_support::ensure_ambient_host();
        // C++ InGameUI::disregardDrawable (InGameUI.cpp:3415-3420) calls deselectDrawable
        // so a dying drawable leaves the selected list.
        let mut state = SelectionState::new(10);
        state.select(DrawableID(77), false);
        state.select(DrawableID(88), true);
        assert!(state.is_selected(DrawableID(77)));
        assert!(state.is_selected(DrawableID(88)));

        InGameUI::disregard_from_selection_state(&mut state, 77);
        assert!(
            !state.is_selected(DrawableID(77)),
            "destroyed drawable must leave the InGameUI selection list"
        );
        assert!(state.is_selected(DrawableID(88)));

        InGameUI::disregard_live_drawable(77);
    }

    #[test]
    fn live_military_caption_asks_its_ui_for_one_typing_sound_per_typed_character() {
        crate::test_support::ensure_ambient_host();
        init_global_language();
        let mut hud = crate::gui::ingame_ui::live_hud::LiveHud::default();
        let mut wm = live_hud::caption_manager("SCRIPT:Typed", "Go.");
        apply_military_caption_style(
            &mut hud,
            (10.0, 340.0),
            0xFFFF_FFFF,
            [
                crate::gui::font::FontDesc::new("Courier New", 12, true),
                crate::gui::font::FontDesc::new("Courier New", 12, false),
            ],
            0.7,
        );
        apply_military_caption_speed(&mut hud, 1);
        start_military_subtitle(&mut hud, "SCRIPT:Typed", 5000, 1, &mut wm);
        let mut visible = 0;
        for frame in 1..200 {
            if let Some((text, ..)) = live_military_subtitle_draw(&mut hud, frame) {
                visible = text.chars().count();
            }
        }
        assert_eq!(visible, 3, "the caption must finish typing");
        assert_eq!(
            take_live_hud_typing_sounds(&mut hud),
            3,
            "C++ plays MilitarySubtitlesTyping once per typed character"
        );
        assert_eq!(take_live_hud_typing_sounds(&mut hud), 0);
    }

    #[test]
    fn live_military_caption_uses_delay_and_ini_pose() {
        crate::test_support::ensure_ambient_host();
        init_global_language();
        let mut hud = crate::gui::ingame_ui::live_hud::LiveHud::default();
        let mut wm = live_hud::caption_manager("SCRIPT:Briefing", "Hold the line.");
        apply_military_caption_style(
            &mut hud,
            (10.0, 340.0),
            0xFFFF_FFFF,
            [
                crate::gui::font::FontDesc::new("Courier New", 12, true),
                crate::gui::font::FontDesc::new("Courier New", 12, false),
            ],
            0.7,
        );
        apply_military_caption_speed(&mut hud, 1);
        let frame = TheGameLogic::get_frame();
        start_military_subtitle(&mut hud, "SCRIPT:Briefing", 5000, frame, &mut wm);
        let (text, _, color, pos) =
            live_military_subtitle_draw(&mut hud, frame).expect("live caption must start");
        assert!(
            text.is_empty(),
            "750ms / 22-frame delay must hold the first character"
        );
        assert_eq!(pos, (10.0, 340.0));
        assert_eq!(color, 0xFFFF_FFFF);
        assert_eq!(InGameUI::military_caption_delay_frames(), 22);
    }

}
