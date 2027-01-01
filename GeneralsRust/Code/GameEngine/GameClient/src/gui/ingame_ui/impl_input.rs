// Mouse/keyboard input, cursors, and command/mouseover hints.
// Split from `gui/ingame_ui.rs` dump. Included by `ingame_ui/mod.rs`.

impl InGameUI {
    pub fn handle_mouse_input(
        &mut self,
        mouse: &MouseState,
        keyboard: &KeyboardState,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Result<()> {
        if let Some(world) = ui.state.logic_world() {
            self.bind_logic_world(&world);
        }
        if !self.enabled {
            return Ok(());
        }

        let mouse_pos = Vec2::new(mouse.position().0, mouse.position().1);
        let left_button = mouse.button_state(MouseButton::Left);
        let right_button = mouse.button_state(MouseButton::Right);
        let add_to_selection = keyboard.is_ctrl_pressed() || keyboard.is_shift_pressed();

        // Check if clicking on minimap
        if self.minimap.contains_point(mouse_pos) {
            if left_button.just_pressed() {
                // Click on minimap - move camera
                let world_pos = self.minimap.minimap_to_world(mouse_pos);
                log::debug!("Minimap click at world position: {:?}", world_pos);
                with_tactical_view(|view| {
                    view.look_at(&Point3::new(world_pos.x, world_pos.y, 0.0));
                });
            }
            return Ok(());
        }

        if self.handle_pending_special_power(mouse_pos, left_button, right_button, ui)? {
            return Ok(());
        }

        // Handle selection box
        match left_button {
            ButtonState::JustPressed => {
                // Start selection box
                self.selection.selection_box.start_at(mouse_pos);

                // Check for double-click
                if self.selection.selection_state.detect_double_click(mouse_pos) {
                    log::debug!("Double-click detected at {:?}", mouse_pos);
                    if let Some(clicked_id) = self.pick_object_at_screen(mouse_pos) {
                        self.select_similar_units(clicked_id, add_to_selection, ui)?;
                    }
                }
            }
            ButtonState::Pressed => {
                // Update selection box
                if self.selection.selection_box.active {
                    self.selection.selection_box.update(mouse_pos, ui);
                }
            }
            ButtonState::JustReleased
                // Finish selection box
                if self.selection.selection_box.active => {
                    if self.selection.selection_box.is_significant() {
                        // Perform box selection
                        let rect = self.selection.selection_box.get_rect();
                        log::debug!("Selection box: {:?}", rect);
                        let selection_type = if add_to_selection {
                            SelectionType::Add
                        } else {
                            SelectionType::Replace
                        };
                        self.perform_box_selection(rect, selection_type, ui)?;
                    } else {
                        // Single click selection
                        let selection_type = if keyboard.is_ctrl_pressed() {
                            SelectionType::Toggle
                        } else if keyboard.is_shift_pressed() {
                            SelectionType::Add
                        } else {
                            SelectionType::Replace
                        };
                        self.perform_click_selection(mouse_pos, selection_type, ui)?;
                    }
                    self.selection.selection_box.finish();
                }
            _ => {}
        }

        // Handle building placement
        if self.placement.placement_preview.is_some() {
            if let Some(world_pos) = self.screen_to_world(mouse_pos) {
                let placement_port = self.bound_placement_port();
                if let Some(preview) = self.placement.placement_preview.as_mut() {
                    preview.position = Vec3::new(world_pos.x, world_pos.y, world_pos.z);
                    // C++ InGameUI.cpp:1450-1466 passes the pending place source
                    // object as builderObject so CLEAR_PATH tests the quick path
                    // from that builder.
                    let placement_builder_id = if self.placement.pending_place_icon_source != 0 {
                        Some(self.placement.pending_place_icon_source)
                    } else {
                        None
                    };
                    preview.is_legal = if let Some(port) = placement_port {
                        generals_presentation::client_ports::ClientPlacementQueryPort::validate_placement(
                            &port,
                            &world_pos,
                            &preview.template_name,
                            preview.rotation,
                            self.player_id as ObjectID,
                            placement_builder_id,
                        )
                        .is_ok()
                    } else {
                        FoundationValidator::new_strict()
                            .validate_placement(
                                &world_pos,
                                &preview.template_name,
                                preview.rotation,
                                self.player_id as ObjectID,
                                placement_builder_id,
                            )
                            .is_ok()
                    };
                    ui.set_placement_angle(preview.rotation);
                }
            }

            if ui.is_placement_anchored() {
                if let Some(preview) = self.placement.placement_preview.as_ref() {
                    if let Some(template) =
                        game_engine::common::thing::template_lookup::find_template_or_initialize(
                            &preview.template_name,
                        )
                    {
                        if KindOf::Barrier
                            .cpp_bit()
                            .is_some_and(|bit| template.is_kind_of(bit))
                        {
                            if let Some((start, _)) = ui.get_placement_points() {
                                let current =
                                    MsgICoord2D::new(mouse_pos.x as i32, mouse_pos.y as i32);
                                let dx = (current.x - start.x) as f32;
                                let dy = (current.y - start.y) as f32;
                                if (dx * dx + dy * dy).sqrt() >= PLACEMENT_DRAG_DISTANCE {
                                    ui.set_placement_end(Some(current));
                                }
                            }
                        }
                    }
                }
            }

            if mouse.button_state(MouseButton::Left).just_pressed() {
                let (is_legal, template_name, rotation) = match self.placement.placement_preview.as_ref() {
                    Some(preview) => (
                        preview.is_legal,
                        preview.template_name.clone(),
                        preview.rotation,
                    ),
                    None => (false, String::new(), 0.0),
                };

                if is_legal {
                    let template = match game_engine::common::thing::template_lookup::find_template_or_initialize(&template_name) {
                        Some(template) => template,
                        None => return Ok(()),
                    };
                    let build_id = template.get_template_id() as u32;
                    let is_line_build = KindOf::LineBuild
                        .cpp_bit()
                        .is_some_and(|bit| template.is_kind_of(bit));

                    if is_line_build {
                        let start = MsgICoord2D::new(mouse_pos.x as i32, mouse_pos.y as i32);
                        if !ui.is_placement_anchored() {
                            ui.set_placement_start(Some(start));
                            return Ok(());
                        }
                        ui.set_placement_end(Some(start.clone()));
                        if let Some((start, end)) = ui.get_placement_points() {
                            let dx = (end.x - start.x) as f32;
                            let dy = (end.y - start.y) as f32;
                            if (dx * dx + dy * dy).sqrt() < PLACEMENT_DRAG_DISTANCE {
                                return Ok(());
                            }
                            let Some(start_world) =
                                self.screen_to_world(Vec2::new(start.x as f32, start.y as f32))
                            else {
                                return Ok(());
                            };
                            let Some(end_world) =
                                self.screen_to_world(Vec2::new(end.x as f32, end.y as f32))
                            else {
                                return Ok(());
                            };
                            let _ = append_message_to_stream(GameMessageType::DozerConstructLine(
                                build_id,
                                MsgCoord3D::new(start_world.x, start_world.y, start_world.z),
                                MsgCoord3D::new(end_world.x, end_world.y, end_world.z),
                                rotation,
                            ));
                        }
                    } else if let Some(world_pos) = self.screen_to_world(mouse_pos) {
                        let _ = append_message_to_stream(GameMessageType::DozerConstruct(
                            build_id,
                            MsgCoord3D::new(world_pos.x, world_pos.y, world_pos.z),
                            rotation,
                        ));
                    }

                    ui.place_build_available(None, None);
                    ui.set_placement_start(None);
                    self.placement.placement_preview = None;
                }
            }
        }

        Ok(())
    }

    fn handle_pending_special_power(
        &mut self,
        mouse_pos: Vec2,
        left_button: ButtonState,
        right_button: ButtonState,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Result<bool> {
        let Some(pending) = ui.get_pending_special_power() else {
            return Ok(false);
        };

        if right_button.just_pressed() {
            ui.clear_pending_special_power();
            return Ok(true);
        }

        if !left_button.just_pressed() {
            return Ok(true);
        }

        let options = SpecialPowerCommandOption::from_bits_truncate(pending.options);
        let mut issued = false;

        if options.intersects(
            SpecialPowerCommandOption::NEED_TARGET_ENEMY_OBJECT
                | SpecialPowerCommandOption::NEED_TARGET_NEUTRAL_OBJECT
                | SpecialPowerCommandOption::NEED_TARGET_ALLY_OBJECT
                | SpecialPowerCommandOption::NEED_TARGET_PRISONER,
        ) {
            if let Some(target_id) = self.pick_object_at_screen(mouse_pos) {
                if self.is_valid_special_power_target(
                    pending.source_object_id,
                    pending.power_id,
                    target_id,
                    pending.options,
                ) {
                    let _ = append_message_to_stream(GameMessageType::DoSpecialPowerAtObject(
                        pending.power_id,
                        target_id,
                        pending.options,
                        pending.source_object_id,
                    ));
                    issued = true;
                }
            }
        }

        if !issued
            && options.intersects(
                SpecialPowerCommandOption::NEED_TARGET_POS
                    | SpecialPowerCommandOption::ATTACK_OBJECTS_POSITION,
            )
        {
            if let Some(world_pos) = self.screen_to_world(mouse_pos) {
                let _ = append_message_to_stream(GameMessageType::DoSpecialPowerAtLocation(
                    pending.power_id,
                    MsgCoord3D::new(world_pos.x, world_pos.y, world_pos.z),
                    0.0,
                    0,
                    pending.options,
                    pending.source_object_id,
                ));
                issued = true;
            }
        }

        if issued {
            let reselection_required = {
                let shortcut = match get_special_power_store() {
                    Some(sp_arc) => sp_arc
                        .read()
                        .find_special_power_template_by_id(pending.power_id)
                        .map(|template| template.is_shortcut_power())
                        .unwrap_or(false),
                    None => false,
                };
                shortcut
                    && self.source_has_overridable_special_power_destination(pending.source_object_id)
            };
            if reselection_required {
                let _ = append_message_to_stream(GameMessageType::CreateSelectedGroupNoSound(
                    true,
                    vec![pending.source_object_id],
                ));
            }
            ui.clear_pending_special_power();
        } else if options.intersects(
            SpecialPowerCommandOption::NEED_TARGET_ENEMY_OBJECT
                | SpecialPowerCommandOption::NEED_TARGET_NEUTRAL_OBJECT
                | SpecialPowerCommandOption::NEED_TARGET_ALLY_OBJECT
                | SpecialPowerCommandOption::NEED_TARGET_PRISONER
                | SpecialPowerCommandOption::NEED_TARGET_POS
                | SpecialPowerCommandOption::ATTACK_OBJECTS_POSITION,
        ) {
            let _ = append_message_to_stream(GameMessageType::DoInvalidHint);
        }

        Ok(true)
    }

    fn source_has_overridable_special_power_destination(&self, source_object_id: ObjectID) -> bool {
        // Wave 971: host empty dual-world → presentation special-power ready residual.
        // Full overridable-destination module walk requires dual-world; ready residual is
        // the host-safe approximation for pending SP destination override UI.
        if dual_world_registry_unavailable() {
            // Wave 1088/1091: SP override-destination source residual fail-closed on
            // destroyed/sold/disabled/UC/unselectable/masked (matches is_valid SP source).
            return self.selection.presentation_unit_catalog.iter().any(|u| {
                u.object_id == source_object_id
                    && u.special_power_ready
                    && !u.destroyed
                    && !u.sold
                    && !u.disabled
                    && !u.under_construction
                    && !u.unselectable
                    && !u.masked
            });
        }

        if source_object_id == 0 {
            return false;
        }
        let Some(source_obj) = OBJECT_REGISTRY.get_object(source_object_id) else {
            return false;
        };
        let Ok(source_guard) = source_obj.read() else {
            return false;
        };
        if source_guard.is_effectively_dead() {
            return false;
        }

        for mut behavior_arc in source_guard.get_behavior_modules() {
            let Ok(mut behavior_lock) = behavior_arc.access() else {
                continue;
            };
            let Some(update) = behavior_lock.get_special_power_update_interface() else {
                continue;
            };
            if update.does_special_power_have_overridable_destination_active()
                || update.does_special_power_have_overridable_destination()
            {
                return true;
            }
        }

        false
    }

    fn is_valid_special_power_target(
        &self,
        source_object_id: ObjectID,
        power_id: u32,
        target_id: ObjectID,
        options_bits: u32,
    ) -> bool {
        // Wave 971: host empty dual-world → presentation catalog residual.
        if dual_world_registry_unavailable() {
            let options = SpecialPowerCommandOption::from_bits_truncate(options_bits);
            let needs_object = options.intersects(
                SpecialPowerCommandOption::NEED_TARGET_ENEMY_OBJECT
                    | SpecialPowerCommandOption::NEED_TARGET_NEUTRAL_OBJECT
                    | SpecialPowerCommandOption::NEED_TARGET_ALLY_OBJECT
                    | SpecialPowerCommandOption::NEED_TARGET_PRISONER,
            );
            if !needs_object {
                return true;
            }
            let Some(source) = self
                .selection.presentation_unit_catalog
                .iter()
                .find(|u| u.object_id == source_object_id)
            else {
                return false;
            };
            if !source.special_power_ready {
                return false;
            }
            // Wave 1038: source must be alive/usable residual.
            // Wave 1066: disabled source residual fail-closed (C++ disabled modules).
            // Wave 1067: under-construction source residual fail-closed.
            // Wave 1091: unselectable/masked source residual fail-closed.
            if source.destroyed
                || source.sold
                || source.disabled
                || source.under_construction
                || source.unselectable
                || source.masked
            {
                return false;
            }
            let Some(target) = self
                .selection.presentation_unit_catalog
                .iter()
                .find(|u| u.object_id == target_id)
            else {
                return false;
            };
            // Wave 1038: C++ target legality residual — skip dead/sold/unselectable/masked/stealthed.
            // Wave 1071: disabled target residual fail-closed for SP object targeting.
            if target.destroyed
                || target.sold
                || target.unselectable
                || target.masked
                || target.disabled
            {
                return false;
            }
            // Enemy/neutral effectively stealthed targets fail closed (SelectionInfo parity).
            if target.effectively_stealthed {
                let local = crate::presentation_translator_residual::translator_local_team_name();
                if local.is_empty() || target.team_name != local {
                    return false;
                }
            }
            // Wave 1065: FOW fogged/black non-local SP targets fail-closed.
            {
                let local = crate::presentation_translator_residual::translator_local_team_name();
                let fogged = matches!(
                    target.shroud_status,
                    ObjectShroudStatus::PartialClear
                        | ObjectShroudStatus::Fogged
                        | ObjectShroudStatus::Shrouded
                );
                if fogged && (local.is_empty() || target.team_name != local) {
                    return false;
                }
            }
            // Relationship residual from team names (fail-open when Neutral options present).
            // Wave 1045: disguised targets present apparent team to non-allied casters
            // (C++ InGameUI disguise residual; allies of real owner still see true team).
            let target_team = if target.disguised && source.team_name != target.team_name {
                target
                    .disguise_as_team
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(target.team_name.as_str())
            } else {
                target.team_name.as_str()
            };
            let same_team = source.team_name == target_team;
            if options.contains(SpecialPowerCommandOption::NEED_TARGET_ENEMY_OBJECT)
                && !options.contains(SpecialPowerCommandOption::NEED_TARGET_ALLY_OBJECT)
                && same_team
            {
                return false;
            }
            if options.contains(SpecialPowerCommandOption::NEED_TARGET_ALLY_OBJECT)
                && !options.contains(SpecialPowerCommandOption::NEED_TARGET_ENEMY_OBJECT)
                && !same_team
            {
                return false;
            }
            // Wave 989: ALLOW_SURRENDER is off in retail ZH (no CAN_SURRENDER/PRISON KindOf).
            // Prisoner-required SP targeting residual is fail-closed on host empty dual-world.
            if options.contains(SpecialPowerCommandOption::NEED_TARGET_PRISONER) {
                let _ = target;
                return false;
            }
            let _ = power_id;
            return true;
        }

        let options = SpecialPowerCommandOption::from_bits_truncate(options_bits);
        let needs_object = options.intersects(
            SpecialPowerCommandOption::NEED_TARGET_ENEMY_OBJECT
                | SpecialPowerCommandOption::NEED_TARGET_NEUTRAL_OBJECT
                | SpecialPowerCommandOption::NEED_TARGET_ALLY_OBJECT
                | SpecialPowerCommandOption::NEED_TARGET_PRISONER,
        );
        if !needs_object {
            return true;
        }

        let target = OBJECT_REGISTRY.get_object(target_id);
        let Some(target) = target else {
            return false;
        };
        let Ok(target_guard) = target.read() else {
            return false;
        };
        if target_guard.is_effectively_dead() {
            return false;
        }

        let Some(source_obj) = OBJECT_REGISTRY.get_object(source_object_id) else {
            return false;
        };
        let Ok(source_guard) = source_obj.read() else {
            return false;
        };
        if source_guard.is_effectively_dead() {
            return false;
        }

        let Some(__sp) = get_special_power_store() else {
            return false;
        };
        let store = __sp.read();
        let Some(template) = store.find_special_power_template_by_id(power_id) else {
            return false;
        };

        ActionManager::can_do_special_power_at_object(
            &source_guard,
            &target_guard,
            CommandSourceType::FromPlayer,
            template,
            options_bits,
            false,
        )
    }

    /// Perform box selection
    pub fn set_mouse_cursor(&mut self, cursor: MouseCursor) {
        self.pointer.current_cursor = cursor;
        if self.pointer.mouse_mode == MouseMode::GuiCommand
            && cursor != MouseCursor::Arrow
            && cursor != MouseCursor::Scroll
        {
            self.pointer.mouse_mode_cursor = cursor;
        }
    }

    pub fn get_mouse_cursor(&self) -> MouseCursor {
        self.pointer.current_cursor
    }

    pub fn set_mouse_mode(&mut self, mode: MouseMode) {
        self.pointer.mouse_mode = mode;
        if mode != MouseMode::GuiCommand {
            self.pointer.mouse_mode_cursor = MouseCursor::Arrow;
        }
    }

    // ── Scroll / select state ────────────────────────────────────────────
    // C++: InGameUI::setScrolling() (InGameUI.cpp:2787)
    // C++: InGameUI::setSelecting() (InGameUI.cpp:2824)

    pub fn set_scrolling(&mut self, scrolling: bool) {
        if self.pointer.is_scrolling == scrolling {
            return;
        }
        if scrolling {
            // C++ InGameUI.cpp:2796-2801 capture + SCROLL + break camera locks.
            self.set_mouse_cursor(MouseCursor::Scroll);
            with_tactical_view(|view| {
                view.set_camera_lock(None);
                view.set_camera_lock_drawable(None);
            });
        } else {
            self.set_mouse_cursor(MouseCursor::Arrow);
        }
        self.pointer.is_scrolling = scrolling;
        if !scrolling {
            self.pointer.scroll_amount_x = 0.0;
            self.pointer.scroll_amount_y = 0.0;
        }
    }

    pub fn is_scrolling(&self) -> bool {
        self.pointer.is_scrolling
    }

    pub fn set_selecting(&mut self, selecting: bool) {
        if self.pointer.is_selecting == selecting {
            return;
        }
        self.pointer.is_selecting = selecting;
    }

    pub fn is_selecting(&self) -> bool {
        self.pointer.is_selecting
    }

    pub fn set_scroll_amount(&mut self, x: f32, y: f32) {
        self.pointer.scroll_amount_x = x;
        self.pointer.scroll_amount_y = y;
    }

    pub fn set_moused_over_drawable_id(&mut self, id: u32) {
        self.pointer.moused_over_drawable_id = id;
    }

    pub fn get_moused_over_drawable_id(&self) -> u32 {
        self.pointer.moused_over_drawable_id
    }

    pub fn set_recorder_playback_active(&mut self, active: bool) {
        self.recorder_playback_active = active;
    }

    pub fn set_look_at_mouse_moved_recently(&mut self, moved_recently: bool) {
        self.pointer.look_at_mouse_moved_recently = moved_recently;
    }

    // ── Hint system ──────────────────────────────────────────────────────
    // C++: InGameUI::createMoveHint() (InGameUI.cpp:2141)
    // C++: InGameUI::createAttackHint() (InGameUI.cpp:2176)
    // C++: InGameUI::expireHint() (InGameUI.cpp:3812)

    /// C++ `InGameUI::setInputEnabled` (InGameUI.cpp:3382-3409).
    /// `!enable` always cancels rubber-band select. Modes clear only on the
    /// `wasEnabled && !enable` edge so pause cannot leave Ctrl/Alt/Shift/numpad
    /// camera stuck after the key is released while input is disabled.
    pub fn set_input_enabled(&mut self, enabled: bool) {
        self.set_input_enabled_and_clear_modes(enabled);
    }

    pub fn set_input_enabled_and_clear_modes(&mut self, enabled: bool) {
        if !enabled {
            self.set_selecting(false);
        }

        let was_enabled = self.enabled;
        self.enabled = enabled;

        if Self::should_clear_modes_on_input_disable(was_enabled, enabled) {
            self.modes.force_attack_mode = false;
            self.modes.force_move_to_mode = false;
            self.modes.waypoint_mode = false;
            self.modes.prefer_selection_mode = false;
            self.camera.rotating_left = false;
            self.camera.rotating_right = false;
            self.camera.zooming_in = false;
            self.camera.zooming_out = false;
        }
    }

    /// C++ `InGameUI.cpp:3391` — falling edge of `m_inputEnabled`.
    pub(crate) fn should_clear_modes_on_input_disable(was_enabled: bool, enable: bool) -> bool {
        was_enabled && !enable
    }

    /// C++ `InGameUI::triggerDoubleClickAttackMoveGuardHint` (InGameUI.cpp:1314-1318).
    pub fn trigger_double_click_attack_move_guard_hint(
        &mut self,
        input: &InGameUiInputContext<'_>,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) {
        let pos = Self::mouse_screen_to_terrain_for_guard_hint(input.mouse_position);
        Self::arm_double_click_attack_move_guard_hint(
            &mut self.modes.double_click_attack_move_guard_timer,
            &mut self.placement.guard_hint_stashed_position,
            pos,
        );
        ui.trigger_double_click_attack_move_guard_hint((pos.x, pos.y, pos.z));
        // createCommandHint (InGameUI.cpp:2526-2534) holds these after the trigger;
        // arm them here so leftover handleRadiusCursor has a decal to fade.
        self.set_mouse_cursor(MouseCursor::ForceAttackGround);
        self.set_radius_cursor(RadiusCursorType::GuardArea, pos, 1.0, input, ui);
    }

    fn mouse_screen_to_terrain_for_guard_hint(mouse_position: (i32, i32)) -> Coord3D {
        let screen = IPoint2::new(mouse_position.0, mouse_position.1);
        with_tactical_view_ref(|view| {
            view.screen_to_terrain(&screen)
                .ok()
                .map(|point| Coord3D::new(point.x, point.y, point.z))
        })
        .unwrap_or(Coord3D::new(0.0, 0.0, 0.0))
    }

    /// C++ `InGameUI.cpp:1316` — timer is hard-coded to 11 frames.
    pub(crate) fn arm_double_click_attack_move_guard_hint(
        timer: &mut u32,
        stash: &mut Coord3D,
        pos: Coord3D,
    ) {
        Self::arm_double_click_attack_move_guard_timer(timer);
        *stash = pos;
    }

    pub fn arm_double_click_attack_move_guard_timer(timer: &mut u32) {
        *timer = DOUBLE_CLICK_ATTACK_MOVE_GUARD_HINT_FRAMES;
    }

    fn ignored_gui_slaver_id_for_object(object: &Object) -> Option<ObjectID> {
        // Wave 273/1000/1007: empty dual-world cannot resolve Object modules;
        // peel slaver via presentation translator catalog (global residual).
        if dual_world_registry_unavailable() {
            let entry =
                crate::presentation_translator_residual::translator_catalog_entry(object.get_id())?;
            let ignored = entry
                .kind_names
                .iter()
                .any(|k| k == "IgnoredInGui" || k.eq_ignore_ascii_case("ignoredingui"));
            if !ignored {
                return None;
            }
            return entry.slaver_object_id;
        }

        if !object.is_kind_of(KindOf::IgnoredInGui) {
            return None;
        }

        for mut behavior in object.get_behavior_modules() {
            let Ok(mut behavior) = behavior.access() else {
                continue;
            };
            let Some(slaved) = behavior.get_slaved_update_interface() else {
                continue;
            };
            let Some(slaver_id) = slaved.slaver_id() else {
                continue;
            };
            if OBJECT_REGISTRY.get_object(slaver_id).is_some() {
                return Some(slaver_id);
            }
        }
        None
    }

    fn mouseover_drawable_id_for_object(drawable_id: u32, object: &Object) -> u32 {
        Self::ignored_gui_slaver_id_for_object(object).unwrap_or(drawable_id)
    }

    fn mouseover_drawable_id_for_lookup(&self, drawable_id: u32, object: Option<&Object>) -> u32 {
        // Wave 1000: dual-world mouseover remaps IgnoredInGui via presentation catalog.
        if dual_world_registry_unavailable() {
            let Some(entry) = self
                .selection.presentation_unit_catalog
                .iter()
                .find(|u| u.object_id == drawable_id)
            else {
                return Self::INVALID_DRAWABLE_ID;
            };
            // Wave 1088: mouseover lookup residual fail-closed on destroyed/sold/masked
            // before IgnoredInGui→slaver remap (matches create_mouseover_hint peels).
            if entry.destroyed || entry.sold || entry.masked {
                return Self::INVALID_DRAWABLE_ID;
            }
            let ignored = entry
                .kind_names
                .iter()
                .any(|k| k == "IgnoredInGui" || k.eq_ignore_ascii_case("ignoredingui"));
            if ignored {
                return entry.slaver_object_id.unwrap_or(drawable_id);
            }
            return drawable_id;
        }
        object
            .map(|object| Self::mouseover_drawable_id_for_object(drawable_id, object))
            .unwrap_or(Self::INVALID_DRAWABLE_ID)
    }

    fn apparent_disguise_for_object(object: &Object) -> Option<DisguiseIdentity> {
        if !object.is_kind_of(KindOf::Disguiser) {
            return None;
        }
        let local_player = player_list().read().ok()?.get_local_player().cloned()?;
        let local_team = {
            let local_player = local_player.read().ok()?;
            if !local_player.is_player_active() {
                return None;
            }
            local_player.get_default_team()?
        };
        let real_player = object.get_controlling_player()?;
        let real_player = real_player.read().ok()?;
        let local_team = local_team.read().ok()?;
        if real_player.get_relationship_with_team(&local_team) == Relationship::Allies {
            return None;
        }

        object.disguise_identity()
    }

    fn mouseover_cursor_update_allowed(
        recorder_playback_active: bool,
        look_at_mouse_moved_recently: bool,
    ) -> bool {
        !recorder_playback_active || look_at_mouse_moved_recently
    }

    fn is_left_hud_window_name(name: &str) -> bool {
        name.eq_ignore_ascii_case("ControlBar.wnd:LeftHUD")
            || name.eq_ignore_ascii_case("LeftHUD")
            || name.ends_with(":LeftHUD")
    }

    fn window_chain_blocks_world_input(mut window: Option<Rc<RefCell<GameWindow>>>) -> bool {
        while let Some(current) = window {
            let guard = current.borrow();
            if Self::is_left_hud_window_name(guard.get_name()) {
                return false;
            }

            if !guard.get_status().contains(WindowStatus::SEE_THRU) {
                return true;
            }

            window = guard.get_parent();
        }

        false
    }

    fn cursor_is_under_opaque_window(input: &InGameUiInputContext<'_>) -> bool {
        let (x, y) = input.mouse_position;
        Self::window_chain_blocks_world_input(input.manager.get_window_under_cursor(x, y, false))
    }

    /// Port of C++ InGameUI::createMouseoverHint() (InGameUI.cpp:2217-2494).
    ///
    /// Handles mouse-over drawable/location hints. Updates the moused-over
    /// drawable ID and sets the cursor to SELECTING for selectable+controlled
    /// drawables, or ARROW otherwise.
    /// C++ `InGameUI::createMouseoverHint` — player-name suffix, disguise,
    /// warehouse value, prop suppression, and garrison color.

    /// Wave 968: host mouseover cursor/tooltip residual without OBJECT_REGISTRY.
    fn create_mouseover_hint_from_presentation(
        &mut self,
        drawable_id: Option<u32>,
        is_location_hint: bool,
        input: &InGameUiInputContext<'_>,
        mouse: &mut crate::input::Mouse,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) {
        if self.pointer.is_scrolling || self.pointer.is_selecting {
            return;
        }
        if Self::cursor_is_under_opaque_window(input) {
            self.set_mouse_cursor(MouseCursor::Arrow);
            return;
        }

        self.pointer.moused_over_drawable_id = Self::apply_catalog_mouseover_tooltip(
            &self.selection.presentation_unit_catalog,
            drawable_id,
            is_location_hint,
            ui,
            mouse,
            None,
        );

        if self.pointer.mouse_mode == MouseMode::Default
            && !self.pointer.is_scrolling
            && !self.pointer.is_selecting
            && self.get_select_count() == 0
            && Self::mouseover_cursor_update_allowed(
                self.recorder_playback_active,
                self.pointer.look_at_mouse_moved_recently,
            )
        {
            if self.pointer.moused_over_drawable_id != Self::INVALID_DRAWABLE_ID {
                let can_select = self
                    .selection.presentation_unit_catalog
                    .iter()
                    .find(|u| u.object_id == self.pointer.moused_over_drawable_id)
                    .map(|u| {
                        u.selectable
                            && !self.selection.presentation_local_team_name.is_empty()
                            && u.team_name == self.selection.presentation_local_team_name
                    })
                    .unwrap_or(false);
                if can_select {
                    self.set_mouse_cursor(MouseCursor::Selecting);
                } else {
                    self.set_mouse_cursor(MouseCursor::Arrow);
                }
            } else {
                self.set_mouse_cursor(MouseCursor::Arrow);
            }
        } else if self.pointer.mouse_mode != MouseMode::Default && self.pointer.mouse_mode != MouseMode::BuildPlace
        {
            self.set_mouse_cursor(self.pointer.mouse_mode_cursor);
        }
        ui.set_moused_over_drawable_id(self.pointer.moused_over_drawable_id);
    }

    /// Live host / leftover presentation catalog tooltip (InGameUI.cpp:2256-2459).
    pub fn apply_catalog_mouseover_tooltip(
        catalog: &[PresentationUnitCatalogEntry],
        drawable_id: Option<u32>,
        is_location_hint: bool,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
        mouse: &mut crate::input::Mouse,
        receiving: Option<&crate::gui::ingame_ui::ReceivingMouseoverFacts>,
    ) -> u32 {
        let old_id = ui.get_moused_over_drawable_id();
        let mut moused_over = Self::INVALID_DRAWABLE_ID;
        if is_location_hint {
            mouse.set_cursor_tooltip(String::new(), None, None, None);
        } else if let Some(draw_id) = drawable_id {
            mouse.set_cursor_tooltip(String::new(), None, None, None);
            if draw_id != Self::INVALID_DRAWABLE_ID {
                if let Some(entry) = catalog.iter().find(|u| u.object_id == draw_id).cloned() {
                    if !(entry.destroyed || entry.sold || entry.unselectable || entry.masked) {
                        let local = if receiving.is_none() {
                            crate::presentation_translator_residual::translator_local_team_name()
                        } else {
                            String::new()
                        };
                        let entry_friendly = receiving
                            .map(|facts| facts.object(draw_id).visible_friendly)
                            .unwrap_or_else(|| !local.is_empty() && entry.team_name == local);
                        let stealthed_hidden = entry.effectively_stealthed && !entry_friendly;
                        let fogged = matches!(
                            entry.shroud_status,
                            ObjectShroudStatus::PartialClear
                                | ObjectShroudStatus::Fogged
                                | ObjectShroudStatus::Shrouded
                        );
                        let fogged_hidden = fogged && !entry_friendly;
                        if !stealthed_hidden && !fogged_hidden {
                            let ignored = entry.kind_names.iter().any(|k| {
                                k == "IgnoredInGui" || k.eq_ignore_ascii_case("ignoredingui")
                            });
                            moused_over = if ignored {
                                entry.slaver_object_id.unwrap_or(draw_id)
                            } else {
                                draw_id
                            };
                            let tip_entry = if ignored {
                                catalog
                                    .iter()
                                    .find(|u| Some(u.object_id) == entry.slaver_object_id)
                                    .cloned()
                                    .unwrap_or_else(|| entry.clone())
                            } else {
                                entry.clone()
                            };
                            let tip_local = receiving
                                .map(|facts| facts.object(tip_entry.object_id).visible_friendly)
                                .unwrap_or_else(|| {
                                    !local.is_empty() && tip_entry.team_name == local
                                });
                            let tip_fogged = matches!(
                                tip_entry.shroud_status,
                                ObjectShroudStatus::PartialClear
                                    | ObjectShroudStatus::Fogged
                                    | ObjectShroudStatus::Shrouded
                            );
                            if tip_entry.destroyed
                                || tip_entry.sold
                                || tip_entry.unselectable
                                || tip_entry.masked
                                || (tip_entry.effectively_stealthed && !tip_local)
                                || (tip_fogged && !tip_local)
                            {
                                moused_over = Self::INVALID_DRAWABLE_ID;
                            } else {
                                // Wave 1042: C++ InGameUI disguise tooltip residual
                                let tip_name = if tip_entry.disguised && !tip_local {
                                    tip_entry
                                        .disguise_as_template
                                        .clone()
                                        .filter(|s| !s.is_empty())
                                        .unwrap_or_else(|| tip_entry.template_name.clone())
                                } else {
                                    tip_entry.template_name.clone()
                                };
                                if let Some(mut tooltip) = if let Some(facts) = receiving {
                                    let observation = facts.object(tip_entry.object_id);
                                    let display_name =
                                        observation.display_names.get(&tip_name).expect(
                                            "native hover admission validates apparent template",
                                        );
                                    Self::mouseover_tooltip_text(
                                        &tip_entry.template_name,
                                        display_name,
                                    )
                                } else {
                                    Self::mouseover_tooltip_for_templates(
                                        &tip_name,
                                        &tip_entry.template_name,
                                    )
                                } {
                                    Self::append_warehouse_tooltip(
                                        &mut tooltip,
                                        tip_entry.warehouse_cash_value,
                                    );
                                    if let Some(facts) = receiving {
                                        let observation = facts.object(tip_entry.object_id);
                                        let color =
                                            observation.player.as_ref().map(|player| player.color);
                                        if let Some(player) =
                                            observation.player.as_ref().filter(|player| {
                                                facts.multiplayer && player.playable_side
                                            })
                                        {
                                            tooltip =
                                                format!("{}\n{}", tooltip, player.display_name);
                                        }
                                        mouse.set_cursor_tooltip(tooltip, Some(-1), color, None);
                                    } else {
                                        if let Some(player) =
                                            player_list().read().ok().and_then(|list| {
                                                list.find_player_by_name(&tip_entry.team_name)
                                            })
                                        {
                                            if let Ok(player_guard) = player.read() {
                                                tooltip =
                                                    Self::mouseover_tooltip_with_player_suffix(
                                                        &tooltip,
                                                        &player_guard,
                                                        Self::mouseover_tooltip_is_multiplayer(),
                                                    );
                                                let color = [
                                                    player_guard.get_player_color().r,
                                                    player_guard.get_player_color().g,
                                                    player_guard.get_player_color().b,
                                                    player_guard.get_player_color().a,
                                                ];
                                                mouse.set_cursor_tooltip(
                                                    tooltip,
                                                    Some(-1),
                                                    Some(color),
                                                    None,
                                                );
                                            }
                                        } else {
                                            mouse.set_cursor_tooltip(tooltip, Some(-1), None, None);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if old_id != moused_over {
            mouse.reset_tooltip_delay();
        }
        ui.set_moused_over_drawable_id(moused_over);
        moused_over
    }

    pub fn create_mouseover_hint(
        &mut self,
        drawable_id: Option<u32>,
        is_location_hint: bool,
        input: &InGameUiInputContext<'_>,
        mouse: &mut crate::input::Mouse,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) {
        // Wave 968: host empty dual-world → presentation catalog residual path.
        if dual_world_registry_unavailable() {
            self.create_mouseover_hint_from_presentation(
                drawable_id,
                is_location_hint,
                input,
                mouse,
                ui,
            );
            return;
        }

        // Phase 1: Early exit guards
        // C++: if (m_isScrolling || m_isSelecting) return;
        if self.pointer.is_scrolling || self.pointer.is_selecting {
            return;
        }

        if Self::cursor_is_under_opaque_window(input) {
            self.set_mouse_cursor(MouseCursor::Arrow);
            return;
        }

        // Phase 2: Update moused_over_drawable_id
        // C++: InGameUI.cpp:2254-2454 — extensive tooltip/drawable logic
        let old_id = self.pointer.moused_over_drawable_id;
        if is_location_hint {
            // C++: else branch (MSG_MOUSEOVER_LOCATION_HINT) — line 2451-2454
            self.pointer.moused_over_drawable_id = Self::INVALID_DRAWABLE_ID;
        } else if let Some(draw_id) = drawable_id {
            mouse.set_cursor_tooltip(String::new(), None, None, None);
            if draw_id == Self::INVALID_DRAWABLE_ID {
                self.pointer.moused_over_drawable_id = Self::INVALID_DRAWABLE_ID;
            } else {
                self.pointer.moused_over_drawable_id = Self::INVALID_DRAWABLE_ID;
                if let Some(obj) = OBJECT_REGISTRY.get_object(draw_id) {
                    if let Ok(guard) = obj.read() {
                        self.pointer.moused_over_drawable_id =
                            self.mouseover_drawable_id_for_lookup(draw_id, Some(&guard));

                        // C++: TheMouse->setCursorTooltip(displayName, -1, playerColor, widthMult)
                        // Deferred C++ behavior: multiplayer player suffix.
                        let visible = Self::mouseover_tooltip_visible_for_shroud(
                            guard.get_shrouded_status(self.player_id as i32),
                        );
                        if visible {
                            let disguise = Self::apparent_disguise_for_object(&guard);
                            let real_template = guard.get_template_name();
                            let template_name = disguise.as_ref().map_or(real_template, |identity| {
                                identity.template_name.as_str()
                            });
                            let disguise_player = disguise.as_ref().map(|identity| identity.player_index);
                            if let Some(player) =
                                Self::mouseover_tooltip_player_for_object(&guard, disguise_player)
                            {
                                if let Some(mut display_name) =
                                    Self::mouseover_tooltip_for_templates(
                                        template_name,
                                        real_template,
                                    )
                                {
                                    if let Some(boxes) =
                                        Self::supply_warehouse_boxes_for_object(&guard)
                                    {
                                        let base_value = global_data::read_safe()
                                            .map(|data| data.economy.base_value_per_supply_box)
                                            .unwrap_or(100);
                                        Self::append_warehouse_tooltip(
                                            &mut display_name,
                                            Some(boxes.wrapping_mul(base_value)),
                                        );
                                    }
                                    if let Ok(player_guard) = player.read() {
                                        display_name = Self::mouseover_tooltip_with_player_suffix(
                                            &display_name,
                                            &player_guard,
                                            Self::mouseover_tooltip_is_multiplayer(),
                                        );
                                        let indicator =
                                            Self::mouseover_tooltip_color_for_object(&guard, disguise_player);
                                        mouse.set_cursor_tooltip(
                                            display_name,
                                            Some(-1),
                                            Some(indicator),
                                            None,
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        } else {
            self.pointer.moused_over_drawable_id = Self::INVALID_DRAWABLE_ID;
        }

        // C++: TheMouse->resetTooltipDelay() when ID changes
        if old_id != self.pointer.moused_over_drawable_id {
            mouse.reset_tooltip_delay();
        }

        // Phase 3: Cursor assignment
        // C++: InGameUI.cpp:2462-2493
        if self.pointer.mouse_mode == MouseMode::Default
            && !self.pointer.is_scrolling
            && !self.pointer.is_selecting
            && self.get_select_count() == 0
            && Self::mouseover_cursor_update_allowed(
                self.recorder_playback_active,
                self.pointer.look_at_mouse_moved_recently,
            )
        {
            if self.pointer.moused_over_drawable_id != Self::INVALID_DRAWABLE_ID {
                // C++: CanSelectDrawable(draw, FALSE) and obj->isLocallyControlled()
                let can_select = match OBJECT_REGISTRY.get_object(self.pointer.moused_over_drawable_id) {
                    Some(obj_ref) => obj_ref
                        .read()
                        .map(|g| g.is_selectable() && g.is_locally_controlled())
                        .unwrap_or(false),
                    None => false,
                };
                if can_select {
                    self.set_mouse_cursor(MouseCursor::Selecting);
                } else {
                    self.set_mouse_cursor(MouseCursor::Arrow);
                }
            } else {
                self.set_mouse_cursor(MouseCursor::Arrow);
            }
        } else if self.pointer.mouse_mode != MouseMode::Default && self.pointer.mouse_mode != MouseMode::BuildPlace
        {
            self.set_mouse_cursor(self.pointer.mouse_mode_cursor);
        }
        ui.set_moused_over_drawable_id(self.pointer.moused_over_drawable_id);
    }
}
