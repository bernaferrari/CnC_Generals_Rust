//! GPUI settings edit an instance-owned draft. Both presentations read the
//! same OptionsMenu.cpp preferences and publish through the same Apply path.
use super::{
    CnCGameEngine, GameState, MenuAction, MenuChoice, MenuChoices, MenuControl, MenuScreen,
    MenuSlider, OptionsArea, OptionsLayout, OptionsRow, OptionsSection, PlayOptions, WindowManager,
};
use game_client::gui::{
    callbacks::{NativeOptionsValues, OptionsMenu, ProjectedWindowSize, right_click_orders},
    window_manager::CameraOptionsInputContext,
};

const LAYOUT: &str = "optionsmenu.wnd";
const PREFIX: &str = "OptionsMenu.wnd:";

pub(super) struct Draft {
    values: NativeOptionsValues,
    modes: Vec<(i32, i32)>,
    window: Option<ProjectedWindowSize>,
    default_scroll: i32,
    previous_detail: usize,
    advanced: Option<NativeOptionsValues>,
    in_match: bool,
    mods: Option<crate::config::mod_selection::ModSelection>,
}

impl Draft {
    fn reset(&mut self) {
        // OptionsMenu.cpp setDefaults leaves the replay cameras, anchor
        // preferences and anti-aliasing alone.
        let v = &mut self.values;
        v.base.language_filter = true;
        v.send_delay = false;
        v.base.alternate_mouse = true;
        v.base.retaliation = true;
        v.base.double_click_attack_move = false;
        v.base.scroll_speed = self.default_scroll;
        v.base.music_volume = 60;
        v.base.sfx_volume = 55;
        v.base.voice_volume = 70;
        v.base.gamma_slider = 50;
        v.texture_resolution = 2;
        v.particle_cap = 5000;
        v.use_shadow_volumes = true;
        v.use_shadow_decals = true;
        v.use_cloud_map = true;
        v.use_light_map = true;
        v.show_soft_water_edge = true;
        v.extra_animations = true;
        v.no_dynamic_lod = false;
        v.unlock_fps = false;
        v.heat_effects = true;
        v.building_occlusion = true;
        v.show_props = true;
        if self.window.is_some() || !self.in_match {
            v.base.detail_index = OptionsMenu::recommended_detail();
            let default = if self.window.is_some() {
                (1280, 800)
            } else {
                (800, 600)
            };
            if let Some(&mode) = self
                .modes
                .iter()
                .find(|&&mode| mode == default)
                .or(self.modes.first())
            {
                v.base.resolution = mode;
            }
        }
    }

    fn select(&mut self, id: &str, index: usize) {
        if self.advanced.is_some() || (self.in_match && self.window.is_none()) {
            return;
        }
        match id {
            "ComboBoxMod" if !self.in_match => {
                if let Some(mods) = self.mods.as_mut() { mods.choose(index); }
            }
            "ComboBoxDetail" if index < 4 => {
                if index == 3 {
                    self.previous_detail = self.values.base.detail_index;
                    self.advanced = Some(self.values.clone());
                }
                self.values.base.detail_index = index;
            }
            "ComboBoxResolution" => {
                if let Some(&mode) = self.modes.get(index) {
                    self.values.base.resolution = mode;
                }
            }
            _ => {}
        }
    }

    fn adjust(&mut self, id: &str, value: i32) {
        let v = &mut self.values;
        match (self.advanced.is_some(), id) {
            (false, "SliderGamma") => v.base.gamma_slider = value.clamp(0, 100),
            (false, "SliderMusicVolume") => v.base.music_volume = value.clamp(0, 100),
            (false, "SliderSFXVolume") => v.base.sfx_volume = value.clamp(0, 100),
            (false, "SliderVoiceVolume") => v.base.voice_volume = value.clamp(0, 100),
            (false, "SliderScrollSpeed") => v.base.scroll_speed = value.clamp(0, 100),
            (true, "LowResSlider") => v.texture_resolution = value.clamp(0, 2),
            (true, "ParticleCapSlider") => v.particle_cap = value.clamp(100, 10000),
            _ => {}
        }
    }

    fn toggle(&mut self, id: &str) {
        let v = &mut self.values;
        let checked = match (self.advanced.is_some(), id) {
            (false, "CheckAlternateMouse") => &mut v.base.alternate_mouse,
            (false, "Retaliation") => &mut v.base.retaliation,
            (false, "CheckDoubleClickAttackMove") => &mut v.base.double_click_attack_move,
            #[cfg(feature = "network")]
            (false, "CheckSendDelay") if !self.in_match => &mut v.send_delay,
            (true, "Check3DShadows") => &mut v.use_shadow_volumes,
            (true, "Check2DShadows") => &mut v.use_shadow_decals,
            (true, "CheckCloudShadows") => &mut v.use_cloud_map,
            (true, "CheckGroundLighting") => &mut v.use_light_map,
            (true, "CheckSmoothWater") => &mut v.show_soft_water_edge,
            (true, "CheckBehindBuilding") => &mut v.building_occlusion,
            (true, "CheckShowProps") => &mut v.show_props,
            (true, "CheckExtraAnimations") => &mut v.extra_animations,
            (true, "CheckNoDynamicLOD") => &mut v.no_dynamic_lod,
            (true, "CheckHeatEffects") => &mut v.heat_effects,
            _ => return,
        };
        *checked = !*checked;
    }

    fn screen(&self, manager: &WindowManager) -> MenuScreen {
        let local = |key: &str, fallback: &str| {
            let text = manager.fetch_game_text(key);
            if text.is_empty() || text.starts_with("MISSING:") || text == key {
                fallback.to_owned()
            } else {
                text.replace('&', "")
            }
        };
        let mut controls = Vec::new();
        let mut sections = Vec::<OptionsSection>::new();
        let mut row = |area: OptionsArea, caption: Option<String>, control: MenuControl| {
            if sections.last().is_none_or(|s| s.area != area) {
                sections.push(OptionsSection {
                    area,
                    heading: manager.fetch_game_text(area.heading_key()),
                    rows: vec![],
                });
            }
            if let Some(section) = sections.last_mut() {
                section.rows.push(OptionsRow {
                    index: controls.len(),
                    compact: matches!(control, MenuControl::Action { checkbox: true, .. }),
                    caption,
                    hint: None,
                });
            }
            controls.push(control);
        };
        let slider = |id: &str, text: String, min, max, value: i32| {
            MenuControl::Slider(MenuSlider {
                name: format!("{PREFIX}{id}"),
                text,
                min,
                max,
                value: value.clamp(min, max),
                enabled: true,
            })
        };
        let button = |id: &str, text: String, selected: Option<bool>| MenuControl::Action {
            action: MenuAction::Press(format!("{PREFIX}{id}")),
            text,
            selected,
            enabled: true,
            alternate: None,
            checkbox: selected.is_some(),
        };
        let v = &self.values;
        let advanced = self.advanced.is_some();
        if advanced {
            let area = OptionsArea::Advanced;
            row(
                area,
                None,
                slider(
                    "LowResSlider",
                    local("GUI:LowResSlider", "Texture resolution"),
                    0,
                    2,
                    v.texture_resolution,
                ),
            );
            row(
                area,
                None,
                slider(
                    "ParticleCapSlider",
                    local("GUI:ParticleCap", "Particle limit"),
                    100,
                    10000,
                    v.particle_cap,
                ),
            );
            for (id, key, value) in [
                ("Check3DShadows", "Shadows3D", v.use_shadow_volumes),
                ("Check2DShadows", "Shadows2D", v.use_shadow_decals),
                ("CheckCloudShadows", "CloudShadows", v.use_cloud_map),
                ("CheckGroundLighting", "GroundLighting", v.use_light_map),
                ("CheckSmoothWater", "SmoothWater", v.show_soft_water_edge),
                (
                    "CheckBehindBuilding",
                    "BehindBuilding",
                    v.building_occlusion,
                ),
                ("CheckShowProps", "ShowProps", v.show_props),
                (
                    "CheckExtraAnimations",
                    "ExtraAnimations",
                    v.extra_animations,
                ),
                ("CheckNoDynamicLOD", "NoDynamicLOD", v.no_dynamic_lod),
                ("CheckHeatEffects", "HeatEffects", v.heat_effects),
            ] {
                row(
                    area,
                    None,
                    button(id, local(&format!("GUI:{key}"), key), Some(value)),
                );
            }
        } else {
            let b = &v.base;
            let choice = |id: &str, labels: Vec<String>, selected: usize| {
                let current_text = labels.get(selected).cloned().unwrap_or_default();
                MenuControl::Choices(MenuChoices {
                    name: format!("{PREFIX}{id}"),
                    caption: None,
                    current_text,
                    enabled: !labels.is_empty() && (self.window.is_some() || !self.in_match),
                    selected: (selected < labels.len()).then_some(selected),
                    items: labels
                        .into_iter()
                        .map(|text| MenuChoice {
                            text,
                            enabled: true,
                            swatch_rgb: None,
                            icon_name: None,
                            icon: None,
                        })
                        .collect(),
                })
            };
            let resolution = self
                .modes
                .iter()
                .position(|&mode| mode == b.resolution)
                .unwrap_or(0);
            row(
                OptionsArea::Display,
                Some(local("GUI:Resolution", "Resolution")),
                choice(
                    "ComboBoxResolution",
                    self.modes
                        .iter()
                        .map(|(w, h)| format!("{w} × {h}"))
                        .collect(),
                    resolution,
                ),
            );
            row(
                OptionsArea::Display,
                Some(local("GUI:Detail", "Detail")),
                choice(
                    "ComboBoxDetail",
                    ["High", "Medium", "Low", "Custom"]
                        .iter()
                        .map(|s| local(&format!("GUI:{s}"), s))
                        .collect(),
                    b.detail_index,
                ),
            );
            row(
                OptionsArea::Display,
                None,
                slider(
                    "SliderGamma",
                    local("GUI:GammaAdjustment", "Gamma"),
                    0,
                    100,
                    b.gamma_slider,
                ),
            );
            for (id, key, fallback, value) in [
                (
                    "SliderMusicVolume",
                    "GUI:MusicVolume",
                    "Music",
                    b.music_volume,
                ),
                (
                    "SliderSFXVolume",
                    "GUI:SFXVolume",
                    "Sound effects",
                    b.sfx_volume,
                ),
                (
                    "SliderVoiceVolume",
                    "GUI:VoiceVolume",
                    "Voice",
                    b.voice_volume,
                ),
            ] {
                row(
                    OptionsArea::Audio,
                    None,
                    slider(id, local(key, fallback), 0, 100, value),
                );
            }
            row(
                OptionsArea::Controls,
                None,
                slider(
                    "SliderScrollSpeed",
                    local("GUI:ScrollSpeed", "Scroll speed"),
                    0,
                    100,
                    b.scroll_speed,
                ),
            );
            row(
                OptionsArea::Controls,
                None,
                button(
                    "CheckAlternateMouse",
                    "Right-click orders".into(),
                    Some(b.alternate_mouse),
                ),
            );
            row(
                OptionsArea::Controls,
                None,
                button(
                    "CheckDoubleClickAttackMove",
                    local("GUI:DoubleClickAttackMove", "Double-click attack move"),
                    Some(b.double_click_attack_move),
                ),
            );
            row(
                OptionsArea::Controls,
                None,
                button(
                    "Retaliation",
                    local("GUI:RetaliationTitle", "Retaliation"),
                    Some(b.retaliation),
                ),
            );
            #[cfg(feature = "network")]
            if !self.in_match {
                row(
                    OptionsArea::Network,
                    None,
                    button(
                        "CheckSendDelay",
                        local("GUI:SendDelay", "Send delay"),
                        Some(v.send_delay),
                    ),
                );
            }
        }
        if !advanced && !self.in_match && let Some(mods) = &self.mods {
            let index = controls.len();
            controls.push(MenuControl::Choices(MenuChoices {
                name: format!("{PREFIX}ComboBoxMod"),
                current_text: mods.labels()[mods.selected].clone(),
                selected: Some(mods.selected),
                enabled: true,
                caption: None,
                items: mods.labels().into_iter().map(|text| MenuChoice {
                    text, enabled: true, swatch_rgb: None, icon_name: None, icon: None,
                }).collect(),
            }));
            sections.push(OptionsSection {
                area: OptionsArea::Mods,
                heading: "MODS".into(),
                rows: vec![OptionsRow {
                    index, caption: Some("Game on next launch".into()), compact: false,
                    hint: Some(mods.hint()),
                }],
            });
        }
        let first = controls.len();
        controls.push(button(
            if advanced {
                "ButtonAdvanceBack"
            } else {
                "ButtonBack"
            },
            local("GUI:Cancel", "Cancel"),
            None,
        ));
        if !advanced {
            controls.push(button(
                "ButtonDefaults",
                local("GUI:Defaults", "Defaults"),
                None,
            ));
        }
        controls.push(button(
            if advanced {
                "ButtonAdvanceAccept"
            } else {
                "ButtonAccept"
            },
            local("GUI:Accept", "Accept"),
            None,
        ));
        let layout = OptionsLayout {
            title: if advanced {
                local("GUI:AdvanceDisplayOptions", "Advanced display")
            } else {
                local("GUI:Options", "Options")
            },
            sections,
            footer: (first..controls.len()).collect(),
            version: None,
            build_shortcuts: None,
        };
        MenuScreen {
            layout: LAYOUT.into(),
            controls,
            options: Some(layout),
            shell_backdrop: None,
            shell_logo: None,
            campaign_emblems: Default::default(),
            frame_art: None,
            button_art: None,
            elapsed_seconds: None,
            save_mode: None,
            continue_save: None,
            current_save: None,
            save_error: None,
            capacity_warning: None,
        }
    }
}

impl CnCGameEngine {
    pub(super) fn open_native_options(&mut self) -> Result<(), String> {
        let Some(host) = self.application.gpui_menu.as_mut() else {
            return Ok(());
        };
        self.clock.render_limit.cancel();
        host.pending_modern_camera = host.modern_camera;
        host.draft = host.play.clone();
        let window = host.projected_window;
        let mut input = CameraOptionsInputContext::new(
            self.control.ui_manager.options_preferences_mut(),
            self.game_logic.camera_input_rules(),
        );
        input.modern_camera = Some(host.modern_camera);
        input.projected_window = window;
        let observation = input.open_observation();
        let (values, modes) = self.with_receiving_menu_effects_and_ui(|ui, _, effects| {
            OptionsMenu::open_native(&observation, ui.options_preferences_mut(), effects)
        })?;
        let in_match = self.get_state() != GameState::Menu;
        if let Some(host) = self.application.gpui_menu.as_mut() {
            host.native_options = Some(Draft {
                previous_detail: values.base.detail_index,
                values,
                modes,
                window,
                in_match,
                mods: host.user_data_root.as_deref().filter(|_| !in_match)
                    .map(crate::config::mod_selection::ModSelection::open),
                default_scroll: (observation.default_scroll_factor * 100.) as i32,
                advanced: None,
            });
        }
        Ok(())
    }

    pub(super) fn native_options_screen(&self) -> Option<MenuScreen> {
        let draft = self.application.gpui_menu.as_ref()?.native_options.as_ref()?;
        Some(
            self.control.game_client
                .window_manager_owner_ref()
                .with_manager_ref(|m| draft.screen(m)),
        )
    }

    pub(super) fn handle_native_options(
        &mut self,
        layout: &str,
        action: &MenuAction,
    ) -> Result<bool, String> {
        let Some(host) = self
            .application.gpui_menu
            .as_mut()
            .filter(|h| h.in_process_mode && !h.classic_buttons)
        else {
            return Ok(false);
        };
        if host.native_options.is_none() {
            if matches!(layout, "quitmenu.wnd" | "quitnosave.wnd")
                && matches!(action,MenuAction::Press(name) if matches!(name.as_str(), "QuitMenu.wnd:ButtonOptions" | "QuitNoSave.wnd:ButtonOptions"))
            {
                self.open_native_options()?;
                return Ok(true);
            }
            return Ok(false);
        }
        if layout != LAYOUT {
            return Ok(true);
        }
        let Some(draft) = host.native_options.as_mut() else {
            return Ok(false);
        };
        match action {
            MenuAction::Select { name, index } if name.starts_with("GPUI:") => {
                if draft.advanced.is_none() {
                    let previous = host.pending_modern_camera;
                    host.select_option(name, *index, &mut self.clock.render_limit.pending);
                    if previous != host.pending_modern_camera {
                        let right = right_click_orders(
                            self.control.ui_manager.options_preferences_mut(),
                            host.pending_modern_camera,
                        );
                        if let Some(draft) = host.native_options.as_mut() {
                            draft.values.base.alternate_mouse = right;
                        }
                    }
                }
            }
            MenuAction::Select { name, index } => {
                if let Some(id) = name.strip_prefix(PREFIX) {
                    draft.select(id, *index);
                }
            }
            MenuAction::SetSlider { name, value } => {
                if let Some(id) = name.strip_prefix(PREFIX) {
                    draft.adjust(id, *value);
                }
            }
            MenuAction::Press(name) => {
                match (draft.advanced.is_some(), name.strip_prefix(PREFIX)) {
                    (true, Some("ButtonAdvanceBack")) => {
                        if let Some(previous) = draft.advanced.take() {
                            draft.values = previous;
                            draft.values.base.detail_index = draft.previous_detail;
                        }
                    }
                    (true, Some("ButtonAdvanceAccept")) => draft.advanced = None,
                    (false, Some("ButtonDefaults")) => {
                        draft.reset();
                        host.pending_modern_camera = true;
                        host.draft = PlayOptions::default();
                        self.clock.render_limit.pending = super::super::render_limit::DEFAULT_RATE;
                    }
                    (false, Some("ButtonBack")) => {
                        host.native_options = None;
                        host.pending_modern_camera = host.modern_camera;
                        host.draft = host.play.clone();
                        self.clock.render_limit.cancel();
                    }
                    (false, Some("ButtonAccept")) => {
                        if let Some(mods) = &draft.mods { mods.save()?; }
                        let modern = host.pending_modern_camera;
                        let values = draft.values.clone();
                        let window = draft.window;
                        self.with_receiving_menu_effects_and_ui(move |ui, terrain, effects| {
                            OptionsMenu::accept_native(
                                values,
                                window,
                                modern,
                                ui.options_preferences_mut(),
                                terrain,
                                effects,
                            )
                        })?;
                        self.accept_gameplay_options()?;
                        if let Some(host) = self.application.gpui_menu.as_mut() {
                            host.native_options = None;
                        }
                    }
                    (_, Some(id)) => draft.toggle(id),
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(true)
    }

    pub(super) fn accept_gameplay_options(&mut self) -> Result<(), String> {
        if let Some(host) = self.application.gpui_menu.as_mut()
            && let Some(display) = host.projected_window
            && let Some(size) = game_client::gui::callbacks::ProjectedWindowSize::saved(
                self.control.ui_manager.options_preferences_mut(),
            )
            && size != display.current
        {
            host.requested_window_size = Some(size);
        }
        if let Some(host) = self.application.gpui_menu.as_mut() {
            let restore_limit = host.modern_camera && !host.pending_modern_camera;
            host.modern_camera = host.pending_modern_camera;
            if !host.modern_camera || host.draft.value("ModernPlanning") == 0 {
                host.freeze = false;
                host.fork_prompt = false;
            }
            let prefs = self.control.ui_manager.options_preferences_mut();
            host.draft.save(prefs);
            if !prefs.write() {
                return Err("Cannot save gameplay settings".to_string());
            }
            host.play = host.draft.clone();
            if restore_limit {
                self.restore_legacy_camera_height_limit();
            }
        }
        self.clock.render_limit
            .accept()
            .map_err(|err| format!("Cannot save frame rate limit: {err}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_settings_keep_custom_changes_local_and_limit_input_to_the_active_page() {
        let manager = WindowManager::new();
        let mut draft = Draft {
            window: Some(ProjectedWindowSize {
                current: (960, 600),
                limit: (1920, 1080),
            }),
            values: NativeOptionsValues {
                base: Default::default(),
                use_shadow_volumes: true,
                use_shadow_decals: true,
                use_cloud_map: true,
                use_light_map: true,
                show_soft_water_edge: true,
                extra_animations: true,
                no_dynamic_lod: false,
                unlock_fps: false,
                heat_effects: true,
                building_occlusion: true,
                show_props: true,
                send_delay: false,
                texture_resolution: 2,
                particle_cap: 5000,
            },
            modes: vec![(960, 600), (1280, 800)],
            default_scroll: 50,
            in_match: true,
            mods: None,
            previous_detail: 1,
            advanced: None,
        };
        draft.select("ComboBoxResolution", 1);
        draft.select("ComboBoxResolution", 12);
        draft.adjust("SliderMusicVolume", 19);
        draft.select("ComboBoxDetail", 3);
        draft.adjust("SliderMusicVolume", 55);
        draft.adjust("ParticleCapSlider", 99999);
        draft.toggle("Check3DShadows");
        assert_eq!(draft.values.base.resolution, (1280, 800));
        assert_eq!(draft.values.base.music_volume, 19);
        assert_eq!(draft.values.particle_cap, 10000);
        assert!(!draft.values.use_shadow_volumes);
        assert!(draft.advanced.as_ref().unwrap().use_shadow_volumes);
        let screen = draft.screen(&manager);
        assert_eq!(
            screen.options.unwrap().sections[0].area,
            OptionsArea::Advanced
        );
        assert!(manager.get_window_list().is_empty());
    }
}
