/// A physical location in the authored grid or a player-specific shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeCommandSlot {
    Grid(usize),
    Shortcut(usize),
}

#[derive(Clone, Debug)]
pub struct NativeCommand {
    pub slot: NativeCommandSlot,
    pub button: CommandButton,
    pub availability: CommandAvailability,
    pub ready_percent: Option<u8>,
    pub count: i32,
    pub enabled: bool,
    source: Option<u32>,
}

impl ControlBar {
    /// Same logical-pixel geometry for GPUI drawing and the camera. The
    /// separate status strip occupies another 34 points above the grid.
    pub fn native_grid_height(width: f32) -> f32 {
        (width * 0.14).clamp(90., 174.).round()
    }

    /// Logical height shared by command buttons, radar, overlays and camera.
    pub fn native_panel_height(&self, width: f32) -> f32 {
        if self.native_hud && self.control_bar_stage == ControlBarStage::Low {
            (width * 0.09).clamp(84., 112.).round()
        } else {
            Self::native_grid_height(width)
        }
    }

    /// Full-height GPUI sidebar width in logical pixels. A cap relative to
    /// window width preserves battlefield space in narrow or tall windows.
    pub fn native_side_width(&self, width: f32, height: f32) -> f32 {
        let density = if self.control_bar_stage == ControlBarStage::Low { 0.84 } else { 1. };
        (width * 0.32).min(((height * 0.255).clamp(176., 480.) * density).max(156.)).round()
    }

    /// Compact GPUI layout keeps every command, including the two queue rows.
    pub fn toggle_native_density(
        &mut self,
        viewport: &mut dyn crate::gui::callbacks::control_bar_callbacks::ControlBarViewport,
    ) {
        if !self.native_hud || self.control_bar_stage == ControlBarStage::Hidden {
            return;
        }
        self.control_bar_stage = if self.control_bar_stage == ControlBarStage::Low {
            ControlBarStage::Default
        } else {
            ControlBarStage::Low
        };
        self.sync_native_viewport(viewport);
        self.mark_ui_dirty();
    }

    pub fn sync_native_viewport(
        &self,
        viewport: &mut dyn crate::gui::callbacks::control_bar_callbacks::ControlBarViewport,
    ) {
        if !self.native_hud {
            return;
        }
        let (width, height) = viewport.display_size();
        let visible = self.control_bar_stage != ControlBarStage::Hidden;
        // GPUI side panels float over the world. The gap between the
        // command deck and the portrait needs a real camera ray.
        let bottom = if visible && !self.native_side() {
            self.native_panel_height(width as f32) as i32 + 34
        } else {
            0
        };
        viewport.set_native_rect(
            0,
            (width as i32).max(1),
            (height as i32 - bottom).max(1),
        );
    }

    pub(crate) fn set_native_bar_visible(
        &mut self,
        visible: bool,
        viewport: &mut dyn crate::gui::callbacks::control_bar_callbacks::ControlBarViewport,
    ) {
        self.control_bar_stage = if visible {
            ControlBarStage::Default
        } else {
            ControlBarStage::Hidden
        };
        self.sync_native_viewport(viewport);
        self.mark_ui_dirty();
    }

    /// Release only the authored HUD layouts. Retain unrelated modal,
    /// mission and shell windows owned by this client.
    pub fn retire_hud_windows(
        &mut self,
        manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        self.discard_pending_command_clicks();
        self.delete_build_tooltip_layout_owned(manager);
        self.hide_special_power_shortcut(manager);
        self.shortcut_animation.reset();
        let hud_root = |name: &str| {
            let layout = name.split(':').next().unwrap_or_default();
            !layout.is_empty()
                && [
                    "ControlBar.wnd",
                    "ReplayControl.wnd",
                    "GeneralsExpPoints.wnd",
                    self.special_power_shortcut_layout.as_str(),
                ]
                .iter()
                .any(|known| layout.eq_ignore_ascii_case(known))
        };
        let roots: Vec<_> = manager
            .get_window_list()
            .iter()
            .filter(|window| hud_root(window.borrow().get_name()))
            .cloned()
            .collect();
        let mut layouts = Vec::new();
        for root in roots {
            let layout = root.borrow().get_layout();
            if let Some(layout) = layout {
                if !layouts
                    .iter()
                    .any(|other| std::rc::Rc::ptr_eq(other, &layout))
                {
                    layouts.push(layout);
                }
            } else {
                // Standalone fallback gadgets have no owning WindowLayout.
                let _ = manager.destroy_window(root);
            }
        }
        for layout in layouts {
            manager.destroy_layout(&layout, effects);
        }
        manager.flush_destroy_queue(effects);
        self.special_power_shortcut_count = 0;
        self.special_power_shortcuts.clear();
        self.special_power_shortcut_layout.clear();
        self.science_layout_loaded = false;
        self.mark_ui_dirty();
    }

    /// Resolve against the same receiving definitions and evaluated states as
    /// the command callbacks. Gaps in the authored command set are intentional.
    pub fn native_command(&self, slot: NativeCommandSlot) -> Option<NativeCommand> {
        if !self.native_hud
            || self.observer_mode
            || self.get_control_bar_stage() == ControlBarStage::Hidden
        {
            return None;
        }
        match slot {
            NativeCommandSlot::Grid(i) => {
                let context = &self.context;
                let mut button = context.available_commands.get(i)?.clone();
                if i >= 14
                    || button.button_hidden
                    || button.command_name.is_empty()
                    || context.selected_objects.is_empty()
                {
                    return None;
                }
                let state = self.button_states.get(&button.command_name)?;
                if !state.visible || state.availability == CommandAvailability::Hidden {
                    return None;
                }
                (
                    button.presentation_can_make_status,
                    button.presentation_build_cost,
                ) = self.presentation_quote(&button.object);
                if let Some(count) = self.command_button_flash_counts.get(&button.command_name) {
                    button.flash_count = *count;
                }
                if button.command_type == CommandType::Exit
                    || button
                        .command_name
                        .eq_ignore_ascii_case("Command_StructureExit")
                {
                    button.exit_object_id = Some((*context.contain_data.get(i)?)?);
                }
                Some(NativeCommand {
                    slot,
                    button,
                    availability: state.availability,
                    count: 1,
                    ready_percent: (state.availability == CommandAvailability::NotReady)
                        .then_some(state.progress.clamp(0., 100.) as u8),
                    enabled: state.enabled
                        && matches!(
                            state.availability,
                            CommandAvailability::Available | CommandAvailability::Active
                        ),
                    source: context.selected_objects.first().copied(),
                })
            }
            NativeCommandSlot::Shortcut(i) => {
                let snapshot = self.receiving_shortcuts.as_ref()?;
                if !snapshot.player_active
                    || i >= snapshot.button_count.min(MAX_SPECIAL_POWER_SHORTCUTS)
                    || !(snapshot.has_any_power
                        || snapshot.entries.iter().any(|entry| entry.selects_objects))
                {
                    return None;
                }
                let entry = snapshot.entries.get(i)?;
                if entry.availability == CommandAvailability::Hidden {
                    return None;
                }
                let definitions = &self.receiving_upgrade_actions.as_deref()?.buttons;
                let mut button = Self::command_from_definition(
                    definitions.find_command_button_resolved(&entry.command_name)?,
                );
                if let Some(purchase) = entry
                    .ranked_purchase_command
                    .as_deref()
                    .and_then(|name| definitions.find_command_button_resolved(name))
                {
                    button.button_image.clone_from(&purchase.button_image);
                    if !purchase.conflicting_label.is_empty() {
                        button.text_label.clone_from(&purchase.conflicting_label);
                    }
                    if !purchase.descriptive_text.is_empty() {
                        button
                            .descriptive_text
                            .clone_from(&purchase.descriptive_text);
                    }
                }
                Some(NativeCommand {
                    slot,
                    button,
                    availability: entry.availability,
                    ready_percent: entry.inverse_clock_percent,
                    count: entry.ready_count,
                    enabled: matches!(
                        entry.availability,
                        CommandAvailability::Available | CommandAvailability::Active
                    ),
                    source: entry.source_object_id,
                })
            }
        }
    }

    pub fn native_commands(&self) -> impl Iterator<Item = NativeCommand> + '_ {
        (0..14)
            .map(NativeCommandSlot::Grid)
            .chain(
                (0..self
                    .receiving_shortcuts
                    .as_ref()
                    .map_or(0, |s| s.entries.len().min(MAX_SPECIAL_POWER_SHORTCUTS)))
                    .map(NativeCommandSlot::Shortcut),
            )
            .filter_map(|slot| self.native_command(slot))
    }

    /// A click must still address the same command and object after a tick.
    /// Only Main's receiving command bridge may execute GPUI commands.
    pub fn activate_native_command(
        &self,
        shown: &NativeCommand,
        player_id: u32,
        ui: &mut crate::core::subsystems::InGameUISubsystem,
    ) -> bool {
        if !shown.enabled || !super::host_control_bar_bridge_enabled(ui) {
            return false;
        }
        let Some(current) = self.native_command(shown.slot) else {
            return false;
        };
        if !current.enabled
            || current.button.command_name != shown.button.command_name
            || current.source != shown.source
            || current.button.exit_object_id != shown.button.exit_object_id
        {
            return false;
        }
        let shortcut;
        let context = match shown.slot {
            NativeCommandSlot::Grid(_) => {
                if self.context.player_id != player_id {
                    return false;
                }
                &self.context
            }
            NativeCommandSlot::Shortcut(_) => {
                shortcut = ControlBarContext {
                    player_id,
                    selected_objects: current.source.into_iter().collect(),
                    ..Default::default()
                };
                &shortcut
            }
        };
        self.execute_command(
            &current.button,
            CommandSourceType::FromUser,
            context,
            &mut Vec::new(),
            ui,
            super::HostControlBarInputProvenance::InjectedOrUnknown,
        )
        .is_ok()
    }
}

#[cfg(test)]
mod native_grid_tests {
    use super::*;

    #[test]
    fn switching_hud_retires_only_bar_promotion_and_shortcut_roots() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let mut bar = ControlBar::new();
        bar.special_power_shortcut_layout = "MyPowers.wnd".into();
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            owner.with_manager(|manager| {
                for name in [
                    "ControlBar.wnd:ControlBarParent",
                    "GeneralsExpPoints.wnd:GenExpParent",
                    "MyPowers.wnd:GenPowersShortcutBarParent",
                    "ReplayControl.wnd:ParentReplayControl",
                    "Mission.wnd:Notice",
                ] {
                    let root = manager.create_window(None, 0, 0, 64, 64, effects).unwrap();
                    root.borrow_mut().set_name(name);
                }
                bar.retire_hud_windows(manager, effects);
                assert_eq!(manager.window_count(), 1);
                assert!(manager.find_window_by_name("Mission.wnd:Notice").is_some());
                bar.set_native_hud(true);
                bar.init(manager, effects).unwrap();
                assert_eq!(manager.window_count(), 1);
            });
        });
    }

    #[test]
    fn native_grid_side_panels_preserve_the_whole_playable_viewport() {
        struct View;
        impl crate::gui::callbacks::control_bar_callbacks::ControlBarViewport for View {
            fn display_size(&self) -> (u32, u32) { (1280, 800) }
            fn set_height_px(&mut self, _: i32) { panic!("missing viewport origin"); }
            fn set_native_rect(&mut self, x: i32, width: i32, height: i32) {
                assert_eq!((x, width, height), (0, 1280, 800));
            }
        }
        crate::test_support::ensure_ambient_host();
        let mut bar = ControlBar::new();
        bar.set_native_hud(true);
        for side in [NativeHudPosition::Left, NativeHudPosition::Right] {
            bar.set_native_position(side);
            bar.set_native_bar_visible(true, &mut View);
            bar.sync_native_viewport(&mut View);
            bar.toggle_native_density(&mut View);
        }
    }

    #[test]
    fn native_grid_compact_density_keeps_the_camera_and_bar_in_sync_on_resize() {
        struct View(u32, u32, i32);
        impl crate::gui::callbacks::control_bar_callbacks::ControlBarViewport for View {
            fn display_size(&self) -> (u32, u32) {
                (self.0, self.1)
            }
            fn set_height_px(&mut self, height: i32) {
                self.2 = height;
            }
        }
        crate::test_support::ensure_ambient_host();
        let mut bar = ControlBar::new();
        let mut viewport = View(1280, 720, 720);
        bar.toggle_native_density(&mut viewport);
        assert_eq!(viewport.2, 720);
        bar.set_native_hud(true);
        bar.set_native_bar_visible(true, &mut viewport);
        assert_eq!(viewport.2, 720 - 174 - 34);
        bar.toggle_native_density(&mut viewport);
        for (width, height) in [(640, 480), (1280, 720), (3840, 2160)] {
            viewport = View(width, height, height as i32);
            bar.sync_native_viewport(&mut viewport);
            let actual = bar.native_panel_height(width as f32);
            assert!(actual < ControlBar::native_grid_height(width as f32));
            assert_eq!(viewport.2, height as i32 - actual as i32 - 34);
        }
        bar.toggle_native_density(&mut viewport);
        assert_eq!(viewport.2, 2160 - 174 - 34);
        bar.set_native_bar_visible(false, &mut viewport);
        bar.toggle_native_density(&mut viewport);
        assert_eq!(viewport.2, 2160);
    }

    #[test]
    fn native_grid_dispatches_the_visible_producer_and_rejects_a_stale_click() {
        use crate::gui::control_bar::{HostControlBarRequest, take_host_control_bar_requests};
        crate::test_support::ensure_ambient_host();
        let mut ui = crate::core::subsystems::InGameUISubsystem::default();
        ui.admit_native_control_bar_transport();
        let mut bar = ControlBar::new();
        bar.set_native_hud(true);
        bar.context.player_id = 7;
        bar.context.selected_objects = vec![41, 42];
        bar.context.available_commands.push(CommandButton {
            command_name: "Command_Builder".into(),
            command_type: CommandType::QueueUnitCreate,
            object: "Builder".into(),
            ..Default::default()
        });
        let state = bar
            .button_states
            .entry("Command_Builder".into())
            .or_default();
        state.visible = true;
        state.enabled = true;
        state.availability = CommandAvailability::Available;
        let shown = bar.native_command(NativeCommandSlot::Grid(0)).unwrap();
        assert!(bar.activate_native_command(&shown, 7, &mut ui));
        assert_eq!(
            take_host_control_bar_requests(&mut ui),
            vec![HostControlBarRequest::Production {
                command_name: "Command_Builder".into(),
                template_name: "Builder".into(),
                producer_ids: vec![41, 42],
                player_id: 7,
                source: CommandSourceType::FromUser,
            }]
        );
        bar.context.selected_objects = vec![43];
        assert!(!bar.activate_native_command(&shown, 7, &mut ui));
        assert!(take_host_control_bar_requests(&mut ui).is_empty());
    }

    #[test]
    fn native_grid_preserves_authored_holes_disables_and_cooldowns() {
        crate::test_support::ensure_ambient_host();
        let mut bar = ControlBar::new();
        bar.set_native_hud(true);
        bar.context.selected_objects.push(24);
        bar.context.available_commands = vec![
            ControlBar::hidden_slot_button(),
            CommandButton {
                command_name: "Command_Test".into(),
                button_hidden: false,
                ..Default::default()
            },
        ];
        let mut state = ButtonState::default();
        state.visible = true;
        state.enabled = false;
        state.availability = CommandAvailability::NotReady;
        state.progress = 46.;
        bar.button_states.insert("Command_Test".into(), state);
        let commands = bar.native_commands().collect::<Vec<_>>();
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].slot, NativeCommandSlot::Grid(1));
        assert!(!commands[0].enabled);
        assert_eq!(commands[0].ready_percent, Some(46));
        bar.button_states
            .get_mut("Command_Test")
            .unwrap()
            .availability = CommandAvailability::Hidden;
        assert!(bar.native_commands().next().is_none());
        bar.set_native_hud(false);
        assert!(bar.native_commands().next().is_none());
    }
}
