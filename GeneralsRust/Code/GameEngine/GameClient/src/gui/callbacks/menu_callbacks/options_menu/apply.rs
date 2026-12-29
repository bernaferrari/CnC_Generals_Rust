//! Commit accepted options from either the native host or classic controls.

use super::*;

impl OptionsMenu {
    pub(super) fn load_preferences(&self) -> UserPreferences {
        let mut preferences = UserPreferences::new();
        let _ = preferences.load(self.preferences_path.as_deref().unwrap_or("Options.ini"));
        preferences
    }

    pub(in super::super) fn apply_options(&mut self, effects: &mut WindowEventEffects<'_>) -> bool {
        let host = self.pending_host_apply.take();
        let mut preferences = self.load_preferences();
        self.apply_options_with_preferences(host, &mut preferences, None, None, effects)
    }
    pub(in super::super) fn apply_options_with_preferences(
        &mut self,
        host: Option<HostOptionsApply>,
        pref: &mut UserPreferences,
        owned_input: Option<OwnedOptionsInput>,
        mut terrain_lod: Option<&mut dyn FnMut(TerrainLodEffect)>,
        effects: &mut WindowEventEffects<'_>,
    ) -> bool {
        let owns_camera_preferences = owned_input.is_some();
        let (old_resolution, windowed, default_scroll, default_music, default_sfx, default_voice) = {
            let global = runtime_global_data::read();
            (
                (global.writable.x_resolution, global.writable.y_resolution),
                global.writable.windowed,
                (!owns_camera_preferences).then(|| (global.camera.keyboard_scroll_factor * 100.0) as i32),
                (global.audio.music_volume_factor * 100.0) as i32,
                (global.audio.sfx_volume_factor * 100.0) as i32,
                (global.audio.voice_volume_factor * 100.0) as i32,
            )
        };

        let detail_index = host
            .as_ref()
            .map(|h| h.detail_index)
            .or_else(|| {
                effects.with_manager(|receiving_manager, effects| {
                    Self::combo_selected_index(self.combo_detail_id, receiving_manager, effects)
                })
            })
            .unwrap_or(1);
        let anti_aliasing = host
            .as_ref()
            .map(|h| h.anti_aliasing)
            .or_else(|| {
                effects
                    .with_manager(|receiving_manager, effects| {
                        Self::combo_selected_index(
                            self.combo_anti_aliasing_id,
                            receiving_manager,
                            effects,
                        )
                    })
                    .map(|i| i as i32)
            })
            .unwrap_or_else(|| pref.get_int_or("AntiAliasing", 0));
        let in_active_match = Self::in_active_match(effects);
        // Only Accept writes a window size. Keep it out of the classic
        // adapter's change-and-confirm path, including while a match is paused.
        let resolution = if self.projected_window.is_some() {
            let selected = host.as_ref().map(|values| values.resolution).or_else(|| {
                let index = effects.with_manager(|manager, effects| {
                    Self::combo_selected_index(self.combo_resolution_id, manager, effects)
                })?;
                self.resolution_modes.get(index).copied()
            });
            if let Some((width, height)) = selected {
                pref.set_string(ProjectedWindowSize::KEY, format!("{width} {height}"));
            }
            old_resolution
        } else if in_active_match {
            old_resolution
        } else {
            host.as_ref()
                .map(|values| values.resolution)
                .or_else(|| {
                    let index = effects.with_manager(|manager, effects| {
                        Self::combo_selected_index(self.combo_resolution_id, manager, effects)
                    })?;
                    self.resolution_modes.get(index).copied()
                })
                .unwrap_or(old_resolution)
        };

        let alternate_mouse = host.as_ref().map(|h| h.alternate_mouse).unwrap_or_else(|| {
            effects.with_manager(|receiving_manager, effects| {
                Self::checkbox_value(self.check_alternate_mouse_id, receiving_manager, effects)
            })
        });
        let retaliation = host.as_ref().map(|h| h.retaliation).unwrap_or_else(|| {
            effects.with_manager(|receiving_manager, effects| {
                Self::checkbox_value(self.check_retaliation_id, receiving_manager, effects)
            })
        });
        let double_click_attack_move = host
            .as_ref()
            .map(|h| h.double_click_attack_move)
            .unwrap_or_else(|| {
                effects.with_manager(|receiving_manager, effects| {
                    Self::checkbox_value(
                        self.check_double_click_attack_move_id,
                        receiving_manager,
                        effects,
                    )
                })
            });
        let language_filter = host.as_ref().map(|h| h.language_filter).unwrap_or_else(|| {
            effects.with_manager(|receiving_manager, effects| {
                Self::checkbox_value(self.check_language_filter_id, receiving_manager, effects)
            })
        });
        let send_delay = if host.is_some() {
            pref.get_bool_or("SendDelay", false)
        } else {
            effects.with_manager(|receiving_manager, effects| {
                Self::checkbox_value(self.check_send_delay_id, receiving_manager, effects)
            })
        };
        let save_camera = host.as_ref().map(|h| h.save_camera).unwrap_or_else(|| {
            if owns_camera_preferences {
                pref.save_camera_in_replays()
            } else {
                effects.with_manager(|receiving_manager, effects| {
                    Self::checkbox_value(self.check_save_camera_id, receiving_manager, effects)
                })
            }
        });
        let use_camera = host.as_ref().map(|h| h.use_camera).unwrap_or_else(|| {
            if owns_camera_preferences {
                pref.use_camera_in_replays()
            } else {
                effects.with_manager(|receiving_manager, effects| {
                    Self::checkbox_value(self.check_use_camera_id, receiving_manager, effects)
                })
            }
        });
        let draw_anchor = host.as_ref().map(|h| h.draw_anchor).unwrap_or_else(|| {
            effects.with_manager(|receiving_manager, effects| {
                Self::checkbox_value(self.check_draw_anchor_id, receiving_manager, effects)
            })
        });
        let move_anchor = host.as_ref().map(|h| h.move_anchor).unwrap_or_else(|| {
            effects.with_manager(|receiving_manager, effects| {
                Self::checkbox_value(self.check_move_anchor_id, receiving_manager, effects)
            })
        });
        // Host Accept has no WND layout; C++ saveOptions reads checkboxes that
        // OptionsMenuInit populated from prefs/globals. Keep those current values.
        let host_apply = host.is_some();
        let current = runtime_global_data::read();
        let mut checked = |id| {
            effects.with_manager(|manager, effects| Self::checkbox_value(id, manager, effects))
        };
        let use_shadow_volumes = if host_apply {
            pref.get_bool_or("UseShadowVolumes", current.writable.use_shadow_volumes)
        } else {
            checked(self.check_3d_shadows_id)
        };
        let use_shadow_decals = if host_apply {
            pref.get_bool_or("UseShadowDecals", current.writable.use_shadow_decals)
        } else {
            checked(self.check_2d_shadows_id)
        };
        let use_cloud_map = if host_apply {
            pref.get_bool_or("UseCloudMap", current.terrain.use_cloud_map)
        } else {
            checked(self.check_cloud_shadows_id)
        };
        let use_light_map = if host_apply {
            pref.get_bool_or("UseLightMap", current.terrain.use_light_map)
        } else {
            checked(self.check_ground_lighting_id)
        };
        let show_soft_water_edge = if host_apply {
            pref.get_bool_or("ShowSoftWaterEdge", current.water.show_soft_water_edge)
        } else {
            checked(self.check_smooth_water_id)
        };
        let extra_animations = if host_apply {
            pref.get_bool("ExtraAnimations")
                .unwrap_or(!current.terrain.use_draw_module_lod)
        } else {
            checked(self.check_extra_animations_id)
        };
        let no_dynamic_lod = if host_apply {
            !pref
                .get_bool("DynamicLOD")
                .unwrap_or(current.writable.enable_dynamic_lod)
        } else {
            checked(self.check_no_dynamic_lod_id)
        };
        let unlock_fps = if host_apply {
            !pref
                .get_bool("FPSLimit")
                .unwrap_or(current.writable.use_fps_limit)
        } else {
            checked(self.check_unlock_fps_id)
        };
        let heat_effects = if host_apply {
            pref.get_bool_or("HeatEffects", current.terrain.use_heat_effects)
        } else {
            checked(self.check_heat_effects_id)
        };
        let building_occlusion = if host_apply {
            pref.get_bool_or("BuildingOcclusion", current.display.enable_behind_building_markers)
        } else {
            checked(self.check_building_occlusion_id)
        };
        let show_props = if host_apply {
            pref.get_bool_or("ShowTrees", current.terrain.use_trees)
        } else {
            checked(self.check_props_id)
        };
        drop(current);

        // C++ OptionsMenu.cpp:1168-1241 `if (val != -1)` — missing slider keeps pref.
        let scroll_speed = match owned_input {
            Some(input) => input.scroll,
            None => effects
                .with_manager(|receiving_manager, effects| {
                    Self::slider_value_opt(self.slider_scroll_speed_id, receiving_manager, effects)
                })
                .or_else(|| host.as_ref().map(|h| h.scroll_speed))
                .or_else(|| pref.get_int("ScrollFactor"))
                .or(default_scroll)
                .map(|value| value.clamp(0, 100)),
        };
        let music_volume = host
            .as_ref()
            .map(|h| h.music_volume)
            .or_else(|| {
                effects.with_manager(|manager, effects| {
                    Self::slider_value_opt(self.slider_music_volume_id, manager, effects)
                })
            })
            .unwrap_or_else(|| pref.get_int_or("MusicVolume", default_music))
            .clamp(0, 100);
        let sfx_volume = host
            .as_ref()
            .map(|h| h.sfx_volume)
            .or_else(|| {
                effects.with_manager(|manager, effects| {
                    Self::slider_value_opt(self.slider_sfx_volume_id, manager, effects)
                })
            })
            .unwrap_or_else(|| pref.get_int_or("SFXVolume", default_sfx))
            .clamp(0, 100);
        let voice_volume = host
            .as_ref()
            .map(|h| h.voice_volume)
            .or_else(|| {
                effects.with_manager(|manager, effects| {
                    Self::slider_value_opt(self.slider_voice_volume_id, manager, effects)
                })
            })
            .unwrap_or_else(|| pref.get_int_or("VoiceVolume", default_voice))
            .clamp(0, 100);
        let (sfx_2d_volume, sfx_3d_volume, sfx_2d_factor, sfx_3d_factor) =
            Self::split_sfx_volume_for_relative(sfx_volume, Self::current_relative_2d_volume());
        let gamma_slider = host
            .as_ref()
            .map(|h| h.gamma_slider)
            .or_else(|| {
                effects.with_manager(|manager, effects| {
                    Self::slider_value_opt(self.slider_gamma_id, manager, effects)
                })
            })
            .unwrap_or_else(|| pref.get_int_or("Gamma", 50))
            .clamp(0, 100);
        let texture_resolution = if host_apply {
            let reduction = pref
                .get_int("TextureReduction")
                .unwrap_or(runtime_global_data::read().display.texture_reduction_factor)
                .clamp(0, 2);
            2 - reduction
        } else {
            effects
                .with_manager(|receiving_manager, effects| {
                    Self::slider_value_opt(
                        self.slider_texture_resolution_id,
                        receiving_manager,
                        effects,
                    )
                })
                .unwrap_or(2)
                .clamp(0, 2)
        };
        let particle_cap = if host_apply {
            pref.get_int("MaxParticleCount")
                .unwrap_or(runtime_global_data::read().particles.max_particle_count)
                .max(100)
        } else {
            effects
                .with_manager(|receiving_manager, effects| {
                    Self::slider_value_opt(self.slider_particle_cap_id, receiving_manager, effects)
                })
                .unwrap_or(5000)
                .max(100)
        };
        let texture_reduction = 2 - texture_resolution;
        let detail_name = Self::detail_name_from_index(detail_index);

        if !in_active_match && self.projected_window.is_none() {
            pref.set_string("Resolution", format!("{} {}", resolution.0, resolution.1));
        }
        pref.set_int("AntiAliasing", anti_aliasing);
        pref.set_string("StaticGameLOD", detail_name.to_string());
        if let Some(scroll_speed) = scroll_speed {
            pref.set_int("ScrollFactor", scroll_speed);
        }
        pref.set_int("MusicVolume", music_volume);
        pref.set_int("SFXVolume", sfx_2d_volume);
        pref.set_int("SFX3DVolume", sfx_3d_volume);
        pref.set_int("VoiceVolume", voice_volume);
        pref.set_int("Gamma", gamma_slider);
        pref.set_string(
            "LanguageFilter",
            if language_filter { "true" } else { "false" }.to_string(),
        );
        Self::set_yes_no(pref, "SendDelay", send_delay);
        // The two control styles share a gadget, but each remembers its
        // own order button. The original WND host only writes the retail key.
        let modern = owned_input.is_some_and(|input| input.modern);
        Self::set_yes_no(pref, order_button_key(modern), alternate_mouse);
        Self::set_yes_no(pref, "Retaliation", retaliation);
        Self::set_yes_no(pref, "UseDoubleClickAttackMove", double_click_attack_move);
        Self::set_yes_no(pref, "SaveCameraInReplays", save_camera);
        Self::set_yes_no(pref, "UseCameraInReplays", use_camera);
        Self::set_yes_no_title(pref, "DrawScrollAnchor", draw_anchor);
        Self::set_yes_no_title(pref, "MoveScrollAnchor", move_anchor);
        // C++ saveOptions writes advanced LOD only when Detail == CUSTOMDETAIL.
        // FPSLimit is never written (`//Never write this out`).

        const CUSTOMDETAIL: usize = 3;
        if detail_index == CUSTOMDETAIL {
            pref.set_int("TextureReduction", texture_reduction);
            pref.set_int("MaxParticleCount", particle_cap);
            Self::set_yes_no(pref, "UseShadowVolumes", use_shadow_volumes);
            Self::set_yes_no(pref, "UseShadowDecals", use_shadow_decals);
            Self::set_yes_no(pref, "UseCloudMap", use_cloud_map);
            Self::set_yes_no(pref, "UseLightMap", use_light_map);
            Self::set_yes_no(pref, "ShowSoftWaterEdge", show_soft_water_edge);
            Self::set_yes_no(pref, "ExtraAnimations", extra_animations);
            Self::set_yes_no(pref, "DynamicLOD", !no_dynamic_lod);
            Self::set_yes_no(pref, "HeatEffects", heat_effects);
            Self::set_yes_no(pref, "BuildingOcclusion", building_occlusion);
            Self::set_yes_no(pref, "ShowTrees", show_props);
        }
        if let Some(firewall_behavior) = self.firewall_behavior_override {
            pref.set_string("FirewallBehavior", firewall_behavior.to_string());
        }
        if !pref.write() {
            log::warn!(
                "Failed to save game options to {:?}",
                pref.configured_path()
            );
        }
        self.firewall_behavior_override = None;

        effects.ui_mut().set_draw_rmb_scroll_anchor(draw_anchor);
        effects.ui_mut().set_move_rmb_scroll_anchor(move_anchor);
        publish_host_option(
            effects,
            HostOptionsRequest::DrawRmbScrollAnchor {
                enabled: draw_anchor,
            },
        );
        publish_host_option(
            effects,
            HostOptionsRequest::MoveRmbScrollAnchor {
                enabled: move_anchor,
            },
        );

        Self::commit_alternate_mouse_setting(
            alternate_mouse,
            effects
                .menu_host
                .as_deref_mut()
                .map(|host| &mut host.options),
        );
        let display_gamma = Self::slider_to_gamma(gamma_slider);
        {
            let mut global = runtime_global_data::write();
            global.controls.client_retaliation_mode_enabled = retaliation;
            global.controls.double_click_attack_move = double_click_attack_move;
            global.developer.language_filter_pref = language_filter;
            global.connections.firewall_send_delay = send_delay;
            if !owns_camera_preferences {
                global.camera.save_camera_in_replay = save_camera;
                global.camera.use_camera_in_replay = use_camera;
            }
            global.display.display_gamma = display_gamma;
            global.display.anti_alias_box_value = anti_aliasing;
            if !owns_camera_preferences {
                if let Some(scroll_speed) = scroll_speed {
                    global.camera.keyboard_scroll_factor = scroll_speed as f32 / 100.0;
                }
            }
            global.audio.music_volume_factor = music_volume as f32 / 100.0;
            global.audio.sfx_volume_factor = sfx_volume as f32 / 100.0;
            global.audio.voice_volume_factor = voice_volume as f32 / 100.0;
            global.writable.x_resolution = resolution.0;
            global.writable.y_resolution = resolution.1;
            if detail_index == CUSTOMDETAIL {
                global.terrain.use_cloud_map = use_cloud_map;
                global.terrain.use_light_map = use_light_map;
                global.water.show_soft_water_edge = show_soft_water_edge;
                global.terrain.use_draw_module_lod = !extra_animations;
                global.terrain.use_heat_effects = heat_effects;
                global.display.enable_behind_building_markers = building_occlusion;
                global.terrain.use_trees = show_props;
                global.particles.max_particle_count = particle_cap;
                global.writable.use_shadow_volumes = use_shadow_volumes;
                global.writable.use_shadow_decals = use_shadow_decals;
                global.writable.enable_dynamic_lod = !no_dynamic_lod;
            }
        }
        let _ = crate::core::script_action_handler::set_script_display_gamma(
            effects.script_display(),
            display_gamma,
            0.0,
            1.0,
        );

        if detail_index == CUSTOMDETAIL {
            // The native caller's hook applies the target to its own renderer
            // and terrain (`apply_lod_texture_reduction_to_session`); without
            // one only the definitions change.
            if let Some(receive) = terrain_lod.as_deref_mut() {
                receive(TerrainLodEffect::TextureReduction(texture_reduction));
            } else {
                let _ = crate::core::game_client::store_lod_texture_reduction(texture_reduction);
            }
        }

        if effects.menu_host.is_some() {
            if let Some(receive) = terrain_lod {
                game_engine::common::game_lod::set_static_lod_from_string_for_session_with(
                    detail_name,
                    |result| receive(TerrainLodEffect::StaticDetail(result)),
                );
            } else if let Some(result) =
                game_engine::common::game_lod::set_static_lod_from_string_for_session(detail_name)
            {
                match result {
                    game_engine::common::game_lod::SessionStaticLodResult::Apply {
                        level,
                        rules,
                        use_trees,
                    } => publish_host_option(
                        effects,
                        HostOptionsRequest::TerrainTrackRules {
                            selected_level: level,
                            rules,
                            use_trees,
                        },
                    ),
                    game_engine::common::game_lod::SessionStaticLodResult::MarkerOnly {
                        level,
                        use_trees,
                    } => publish_host_option(
                        effects,
                        HostOptionsRequest::StaticLodMarkerOnly { level, use_trees },
                    ),
                }
            }
        } else {
            game_engine::common::game_lod::set_static_lod_from_string(detail_name);
        }

        let volumes = SystemAudioVolumes {
            music: music_volume as f32 / 100.0,
            sound_2d: sfx_2d_factor,
            sound_3d: sfx_3d_factor,
            speech: voice_volume as f32 / 100.0,
        };
        if effects.menu_host.is_some() {
            publish_host_option(effects, HostOptionsRequest::AudioVolumes(volumes));
        } else if effects.has_menu_audio() {
            for (affect, volume) in volumes.settings() {
                effects.set_system_volume(volume, affect);
            }
        }
        {
            let header_templates = get_header_template_manager();
            let mut guard = match header_templates.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.header_notify_resolution_change();
        }

        let resolution_changed = resolution != old_resolution;
        if resolution_changed {
            let old_settings = DisplaySettings {
                x_res: old_resolution.0,
                y_res: old_resolution.1,
                bit_depth: 32,
                windowed,
            };
            let new_settings = DisplaySettings {
                x_res: resolution.0,
                y_res: resolution.1,
                bit_depth: 32,
                windowed,
            };
            // C++ OptionsMenu.cpp:1062 `if (TheDisplay->setDisplayMode(...))`.
            let (display, mouse) = effects.script_display_and_mouse();
            if !crate::core::script_action_handler::apply_script_display_mode(
                display,
                resolution.0.max(0) as u32,
                resolution.1.max(0) as u32,
                32,
                windowed,
                mouse,
            ) {
                return false;
            }
            effects.with_main_menu(|menu, _| {
                menu.set_pending_resolution_change(old_settings, new_settings)
            });
        }

        resolution_changed
    }

    /// C++ has one writable GlobalData object. Rust's live consumers span a
    /// parsed-INI residence and a runtime options residence, so commit this
    /// setting to both before a later LeftHUD callback snapshots it for Main.
    pub fn commit_alternate_mouse_setting(
        alternate_mouse: bool,
        host: Option<&mut crate::gui::options_host_bridge::HostOptionsBridge>,
    ) {
        if let Some(data) = game_engine::common::ini::get_global_data() {
            data.write().controls.use_alternate_mouse = alternate_mouse;
        }
        runtime_global_data::write().controls.use_alternate_mouse = alternate_mouse;
        if let Some(host) = host {
            host.publish(HostOptionsRequest::AlternateMouse {
                enabled: alternate_mouse,
            });
        }
        // Main is the physical-world input authority in an AuthorityOnly
        // match.  Keep the legacy residences above for standalone GameClient,
        // then deliver the same accepted setting through the bounded host
        // bridge when it is installed.
    }
}
