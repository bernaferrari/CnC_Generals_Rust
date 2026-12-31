// Keep the archived field names and order independent of runtime ownership.
generals_sim::flat_snapshot! {
    PresentationFrame, "PresentationFrame", {
        #[serde(skip)]
        hud_definitions: HudDefinitions => hud.hud_definitions if gpui_menu_native,
        #[serde(skip)]
        hud_templates: std::sync::Arc<std::collections::HashMap<String, HudTemplate>> => hud.hud_templates if gpui_menu_native,
        #[serde(skip)]
        asset_owner: PresentationAssetOwner => scene.asset_owner,
        #[serde(skip)]
        use_shadow_decals: bool => scene.use_shadow_decals,
        #[serde(skip)]
        occluded_luminance: Option<f32> => scene.occluded_luminance,
        #[serde(skip)]
        camera_attachment: Option<Result<crate::game_logic::NativeSlaveSource, &'static str>> => scene.camera_attachment if feature = "game_client",
        #[serde(skip)]
        hide_object_health: bool => scene.hide_object_health,
        #[serde(skip)]
        health_bars: HealthBars => scene.health_bars,
        #[serde(skip)]
        high_contrast: bool => scene.high_contrast,
        #[serde(skip)]
        render_memo: super::render_memo::RenderMemo => scene.render_memo,
        #[serde(skip)]
        dynamic_lights: Vec<game_client::fx_list::DisplayDynamicLight> => dynamic_lights if feature = "game_client",
        frame: LogicFrame => frame,
        #[serde(skip)]
        control_bar_overrides: generals_sim::command::ControlBarOverrides => hud.control_bar_overrides,
        #[serde(skip)]
        command_definitions: Option<game_engine::common::ini::command_definitions::CommandDefinitions> => hud.command_definitions,
        #[serde(skip)]
        control_bar_bridge: FrameControlBarBridge => hud.control_bar_bridge,
        #[serde(skip)]
        disable_audio_receipts: Vec<crate::game_logic::host_disable_timers_log::HostDisableAudioEvent> => audio.disable_audio_receipts,
        #[serde(skip)]
        money_audio_receipts: Vec<crate::game_logic::host_economy_log::HostMoneyAudioEvent> => audio.money_audio_receipts,
        money_audio_event_names: [String; 2] => audio.money_audio_event_names,
        #[serde(skip)]
        native_ghost_scale_sources: std::collections::HashMap<
                ObjectId,
                crate::game_logic::game_logic::world_objects::fog_ghosts::HostGhostScaleSource,
            > => scene.native_ghost_scale_sources,
        #[serde(skip)]
        w3d_ghost_scene: Option<game_client::render_bridge::FrozenGhostSceneFrame> => scene.w3d_ghost_scene if feature = "game_client",
        total_play_time_seconds: f32 => match_info.total_play_time_seconds,
        ai_difficulty: crate::ai::AIDifficulty => match_info.ai_difficulty,
        game_mode: crate::game_logic::GameMode => match_info.game_mode,
        objects: FrameObjects => objects,
        #[serde(skip)]
        object_poses: std::collections::HashMap<ObjectId, super::FrozenObjectPose> => poses.object_poses,
        #[serde(skip)]
        direct_host_drawables: Vec<PresentationDirectHostDrawable> => poses.direct_host_drawables,
        #[serde(skip)]
        surface_motion: super::terrain_motion::SurfaceMotion => poses.surface_motion if feature = "game_client",
        #[serde(skip)]
        host_physics_visuals: physics_visual_host::FrozenHostPhysicsVisuals => poses.host_physics_visuals if feature = "game_client",
        #[serde(skip)]
        receiving_science_player: Option<
                std::sync::Arc<generals_presentation::draw::ReceivingSciencePlayer>,
            > => local.receiving_science_player,
        local_player_id: u32 => local.player_id,
        #[serde(skip)]
        local_beacon_button_enabled: Option<bool> => local.beacon_button_enabled if feature = "game_client",
        local_team: Team => local.team,
        local_team_base_position: Option<Vec3> => local.team_base_position,
        players: Vec<PresentationPlayerInfo> => players,
        local_supplies: u32 => local.supplies,
        #[serde(default)]
        local_earned: u32 => local.earned if gpui_menu_native,
        #[serde(default)]
        local_groups: [Vec<crate::game_logic::ObjectId>; 10] => local.groups if gpui_menu_native,
        local_power: i32 => local.power,
        local_power_produced: i32 => local.power_produced,
        local_power_consumed: i32 => local.power_consumed,
        local_color_rgb: (u8, u8, u8) => local.color_rgb,
        local_is_alive: bool => local.is_alive,
        local_radar_count: i32 => local.radar_count,
        local_radar_disabled: bool => local.radar_disabled,
        local_cash_bounty_percent: f32 => local.cash_bounty_percent,
        local_rank_level: u32 => local.rank_level,
        local_skill_points: i32 => local.skill_points,
        local_science_purchase_points: i32 => local.science_purchase_points,
        local_rank_progress_percent: i32 => local.rank_progress_percent,
        local_unlocked_sciences: Vec<String> => local.unlocked_sciences,
        #[serde(skip)]
        purchase_science: [Vec<generals_presentation::command::ScienceButtonState>; 3] => commands.purchase_science,
        #[serde(skip)]
        selected_players: std::collections::HashMap<
                u32,
                game_client::gui::control_bar::control_bar::SelectedPlayerFacts,
            > => commands.selected_players if feature = "game_client",
        #[serde(skip)]
        receiving_shortcuts: game_client::gui::control_bar::ReceivingShortcutSnapshot => commands.receiving_shortcuts if feature = "game_client",
        #[serde(skip)]
        selected_portraits: game_engine::common::fast_hash::FxHashMap<ObjectId, Option<String>> => commands.selected_portraits if feature = "game_client",
        #[serde(skip)]
        selected_production_images: std::collections::HashMap<String, String> => commands.selected_production_images if feature = "game_client",
        #[serde(skip)]
        inventory_occupants: std::collections::HashMap<u32, generals_presentation::hud::StructureInventoryOccupant> => commands.inventory_occupants,
        #[serde(skip)]
        disabled_only_underpowered: std::collections::HashSet<u32> => commands.disabled_only_underpowered,
        superweapon_timers: Vec<PresentationSuperweaponTimer> => indicators.superweapon_timers,
        #[serde(default)]
        notices: super::notices::MatchNotices => messages.notices,
        can_make_cameos: Vec<PresentationCanMakeCameo> => commands.can_make_cameos,
        #[serde(default)]
        builders_queue: bool => commands.builders_queue,
        can_make_producer_id: Option<u32> => commands.can_make_producer_id,
        #[serde(default)]
        restrict_a: PresentationRestrictA => commands.restrict_a,
        #[serde(skip)]
        selected_restrict_a: std::collections::HashMap<ObjectId, PresentationRestrictA> => commands.selected_restrict_a,
        local_queued_upgrades: Vec<String> => local.queued_upgrades,
        local_completed_upgrades: Vec<String> => local.completed_upgrades,
        selected: Vec<ObjectId> => selected,
        events: Vec<PresentationEvent> => events,
        match_over: bool => match_info.match_over,
        victory_label: Option<String> => match_info.victory_label,
        defeated_player_ids: Vec<u32> => match_info.defeated_player_ids,
        alliance_events: Vec<crate::game_logic::AllianceNotification> => match_info.alliance_events,
        #[serde(skip)]
        victory_summary: Option<crate::game_logic::VictorySummary> => match_info.victory_summary,
        beacons: Vec<Vec3> => messages.beacons,
        new_beacons: Vec<Vec3> => messages.new_beacons,
        script_messages: Vec<String> => messages.script_messages,
        new_script_messages: Vec<String> => messages.new_script_messages,
        cinematic_letterbox: bool => captions.cinematic_letterbox,
        cinematic_text: Option<String> => captions.cinematic_text,
        cinematic_text_remaining_ms: Option<i32> => captions.cinematic_text_remaining_ms,
        #[serde(default)]
        cinematic_font: Option<String> => captions.cinematic_font,
        military_caption: Option<String> => captions.military_caption,
        military_caption_remaining_ms: Option<i32> => captions.military_caption_remaining_ms,
        radar_ui_enabled: bool => indicators.radar_ui_enabled,
        radar_forced: bool => indicators.radar_forced,
        objectives: Vec<generals_presentation::ObjectiveDisplay> => messages.objectives,
        pending_movie: Option<String> => messages.pending_movie,
        pending_radar_movie: Option<String> => messages.pending_radar_movie,
        pending_music_stop: bool => messages.pending_music_stop,
        pending_popup_messages: Vec<PresentationPopupMessage> => messages.pending_popup_messages,
        script_time_frozen: bool => timing.script_time_frozen,
        script_camera_time_frozen: bool => timing.script_camera_time_frozen,
        time_frozen_for_simulation: bool => timing.time_frozen_for_simulation,
        visual_speed_multiplier: f32 => timing.visual_speed_multiplier,
        script_default_camera_max_height: f32 => camera.script_default_camera_max_height,
        script_default_camera_pitch: f32 => camera.script_default_camera_pitch,
        script_fps_limit: Option<i32> => timing.script_fps_limit,
        view_guardband: Option<(f32, f32)> => camera.view_guardband,
        camera_focus: Option<[f32; 3]> => camera.focus,
        camera_focus_previous_target: Option<[f32; 3]> => camera.focus_previous_target,
        camera_follow_position: Option<[f32; 3]> => camera.follow_position,
        #[serde(skip)]
        camera_follow_object_id: Option<ObjectId> => camera_follow_object_id,
        #[serde(skip)]
        camera_follow_facts: Option<follow::FollowTargetFacts> => camera.follow_facts,
        camera_bw_mode: Option<(bool, i32)> => camera.bw_mode,
        camera_shakers: Vec<([f32; 3], f32, f32, f32)> => camera.shakers,
        camera_motion_blur_count: usize => camera.motion_blur_count,
        camera_motion_blur: Vec<crate::game_logic::mission_scripts::CameraMotionBlurRequest> => camera.motion_blur,
        camera_zoom: Option<(f32, f32)> => camera.zoom,
        camera_zoom_reset: bool => camera.zoom_reset,
        #[serde(default)]
        camera_zoom_reset_duration: f32 => camera.zoom_reset_duration,
        #[serde(default)]
        camera_zoom_reset_ease: (f32, f32) => camera.zoom_reset_ease,
        #[serde(default)]
        camera_zoom_ease: (f32, f32) => camera.zoom_ease,
        camera_pitch: Option<(f32, f32)> => camera.pitch,
        #[serde(default)]
        camera_pitch_ease: (f32, f32) => camera.pitch_ease,
        camera_rotate: Option<(f32, f32)> => camera.rotate,
        #[serde(default)]
        camera_rotate_ease: (f32, f32) => camera.rotate_ease,
        camera_look_toward: Option<[f32; 3]> => look_toward.position,
        #[serde(default)]
        camera_look_toward_duration: f32 => look_toward.duration,
        #[serde(default)]
        camera_look_toward_ease: (f32, f32) => look_toward.ease,
        #[serde(default)]
        camera_look_toward_reverse_rotation: bool => look_toward.reverse_rotation,
        #[serde(default)]
        camera_tether_play: Option<f32> => camera.tether_play,
        camera_slave_enable: Option<(String, String)> => camera.slave_enable,
        camera_slave_disable: bool => camera.slave_disable,
        named_timers: Vec<(String, String, bool)> => indicators.named_timers,
        cameo_flash: Vec<(String, i32)> => indicators.cameo_flash,
        screen_shakes: Vec<i32> => camera.screen_shakes,
        script_skybox_enabled: bool => effects.script_skybox_enabled,
        superweapon_display_enabled: bool => indicators.superweapon_display_enabled,
        named_timer_display_shown: bool => indicators.named_timer_display_shown,
        superweapon_hidden_objects: Vec<u32> => indicators.superweapon_hidden_objects,
        #[serde(skip)]
        eva_delivery: crate::game_logic::host_eva_log::EvaDelivery => eva.delivery,
        #[serde(skip)]
        eva_context: game_client::eva::EvaFrameContext => eva.context if feature = "game_client",
        eva_low_power_count: u32 => eva.low_power_count,
        eva_insufficient_funds_count: u32 => eva.insufficient_funds_count,
        eva_base_under_attack_count: u32 => eva.base_under_attack_count,
        eva_ally_under_attack_count: u32 => eva.ally_under_attack_count,
        fow_shell_bypass: bool => fow_shell_bypass,
        in_replay_game: bool => match_info.in_replay_game,
        logic_steps_run: u32 => timing.logic_steps_run,
        logic_steps_budget_hit: bool => timing.logic_steps_budget_hit,
        logic_steps_accumulated_seconds: f32 => timing.logic_steps_accumulated_seconds,
        known_template_names: std::sync::Arc<Vec<String>> => hud.known_template_names,
        #[serde(skip)]
        airborne: Option<generals_sim::environment::atmosphere::Atmosphere> => effects.airborne if feature = "game_client",
        #[serde(skip)]
        nuclear_bursts: Vec<game_client::effects::particle_renderer::NuclearBurst> => effects.nuclear_bursts if feature = "game_client",
        fow_grid: PresentationFowGrid => visibility.fow_grid,
        #[serde(default)]
        projected_shroud: ProjectedShroudSnapshot => visibility.projected_shroud,
        particle_systems: Vec<PresentationParticleSystem> => effects.particle_systems,
        laser_beams: Vec<PresentationLaserBeam> => effects.laser_beams,
        #[serde(default)]
        scene_lines: Vec<PresentationSceneLine> => effects.scene_lines,
        #[serde(default)]
        camera_fade: PresentationCameraFade => camera.fade,
        projectile_streams: Vec<PresentationProjectileStream> => effects.projectile_streams,
        projectiles: Vec<PresentationProjectile> => effects.projectiles,
        floating_texts: Vec<PresentationFloatingText> => effects.floating_texts,
        world_anims: Vec<PresentationWorldAnim> => effects.world_anims,
        world_env: PresentationWorldEnv => world_env,
        #[serde(default)]
        gameworld_overlay_stamped: usize => publication.overlay_stamped,
        #[serde(default)]
        gameworld_appended: usize => publication.appended,
        #[serde(default)]
        gameworld_rebuilt: usize => publication.rebuilt,
        #[serde(default)]
        gameworld_primary_objects: bool => publication.primary_objects,
        #[serde(default)]
        fx_sound_names: std::collections::BTreeMap<String, Vec<String>> => audio.fx_sound_names,
    }
    |saved| Self {
        hud: HudAssets {
            #[cfg(gpui_menu_native)]
            hud_definitions: saved.hud_definitions,
            #[cfg(gpui_menu_native)]
            hud_templates: saved.hud_templates,
            control_bar_overrides: saved.control_bar_overrides,
            command_definitions: saved.command_definitions,
            control_bar_bridge: saved.control_bar_bridge,
            known_template_names: saved.known_template_names,
        },
        scene: SceneSettings {
            asset_owner: saved.asset_owner,
            use_shadow_decals: saved.use_shadow_decals,
            occluded_luminance: saved.occluded_luminance,
            #[cfg(feature = "game_client")]
            camera_attachment: saved.camera_attachment,
            hide_object_health: saved.hide_object_health,
            health_bars: saved.health_bars,
            high_contrast: saved.high_contrast,
            render_memo: saved.render_memo,
            native_ghost_scale_sources: saved.native_ghost_scale_sources,
            #[cfg(feature = "game_client")]
            w3d_ghost_scene: saved.w3d_ghost_scene,
        },
        #[cfg(feature = "game_client")]
        dynamic_lights: saved.dynamic_lights,
        frame: saved.frame,
        audio: FrameAudio {
            disable_audio_receipts: saved.disable_audio_receipts,
            money_audio_receipts: saved.money_audio_receipts,
            money_audio_event_names: saved.money_audio_event_names,
            fx_sound_names: saved.fx_sound_names,
        },
        match_info: PublishedSession {
            total_play_time_seconds: saved.total_play_time_seconds,
            ai_difficulty: saved.ai_difficulty,
            game_mode: saved.game_mode,
            match_over: saved.match_over,
            victory_label: saved.victory_label,
            defeated_player_ids: saved.defeated_player_ids,
            alliance_events: saved.alliance_events,
            victory_summary: saved.victory_summary,
            in_replay_game: saved.in_replay_game,
        },
        objects: saved.objects,
        poses: FramePoses {
            object_poses: saved.object_poses,
            direct_host_drawables: saved.direct_host_drawables,
            #[cfg(feature = "game_client")]
            surface_motion: saved.surface_motion,
            #[cfg(feature = "game_client")]
            host_physics_visuals: saved.host_physics_visuals,
        },
        local: LocalPlayerView {
            receiving_science_player: saved.receiving_science_player,
            player_id: saved.local_player_id,
            #[cfg(feature = "game_client")]
            beacon_button_enabled: saved.local_beacon_button_enabled,
            team: saved.local_team,
            team_base_position: saved.local_team_base_position,
            supplies: saved.local_supplies,
            #[cfg(gpui_menu_native)]
            earned: saved.local_earned,
            #[cfg(gpui_menu_native)]
            groups: saved.local_groups,
            power: saved.local_power,
            power_produced: saved.local_power_produced,
            power_consumed: saved.local_power_consumed,
            color_rgb: saved.local_color_rgb,
            is_alive: saved.local_is_alive,
            radar_count: saved.local_radar_count,
            radar_disabled: saved.local_radar_disabled,
            cash_bounty_percent: saved.local_cash_bounty_percent,
            rank_level: saved.local_rank_level,
            skill_points: saved.local_skill_points,
            science_purchase_points: saved.local_science_purchase_points,
            rank_progress_percent: saved.local_rank_progress_percent,
            unlocked_sciences: saved.local_unlocked_sciences,
            queued_upgrades: saved.local_queued_upgrades,
            completed_upgrades: saved.local_completed_upgrades,
        },
        players: saved.players,
        commands: SelectionCommands {
            purchase_science: saved.purchase_science,
            #[cfg(feature = "game_client")]
            selected_players: saved.selected_players,
            #[cfg(feature = "game_client")]
            receiving_shortcuts: saved.receiving_shortcuts,
            #[cfg(feature = "game_client")]
            selected_portraits: saved.selected_portraits,
            #[cfg(feature = "game_client")]
            selected_production_images: saved.selected_production_images,
            inventory_occupants: saved.inventory_occupants,
            disabled_only_underpowered: saved.disabled_only_underpowered,
            can_make_cameos: saved.can_make_cameos,
            builders_queue: saved.builders_queue,
            can_make_producer_id: saved.can_make_producer_id,
            restrict_a: saved.restrict_a,
            selected_restrict_a: saved.selected_restrict_a,
        },
        indicators: HudIndicators {
            superweapon_timers: saved.superweapon_timers,
            radar_ui_enabled: saved.radar_ui_enabled,
            radar_forced: saved.radar_forced,
            named_timers: saved.named_timers,
            cameo_flash: saved.cameo_flash,
            superweapon_display_enabled: saved.superweapon_display_enabled,
            named_timer_display_shown: saved.named_timer_display_shown,
            superweapon_hidden_objects: saved.superweapon_hidden_objects,
        },
        messages: MissionMessages {
            notices: saved.notices,
            beacons: saved.beacons,
            new_beacons: saved.new_beacons,
            script_messages: saved.script_messages,
            script_message_end: None,
            radar_message_end: None,
            new_script_messages: saved.new_script_messages,
            objectives: saved.objectives,
            pending_movie: saved.pending_movie,
            pending_radar_movie: saved.pending_radar_movie,
            pending_music_stop: saved.pending_music_stop,
            pending_popup_messages: saved.pending_popup_messages,
        },
        selected: saved.selected,
        events: saved.events,
        captions: FrameCaptions {
            cinematic_letterbox: saved.cinematic_letterbox,
            cinematic_text: saved.cinematic_text,
            cinematic_text_remaining_ms: saved.cinematic_text_remaining_ms,
            cinematic_font: saved.cinematic_font,
            military_caption: saved.military_caption,
            military_caption_remaining_ms: saved.military_caption_remaining_ms,
        },
        timing: FrameTimingInfo {
            script_time_frozen: saved.script_time_frozen,
            script_camera_time_frozen: saved.script_camera_time_frozen,
            time_frozen_for_simulation: saved.time_frozen_for_simulation,
            visual_speed_multiplier: saved.visual_speed_multiplier,
            script_fps_limit: saved.script_fps_limit,
            logic_steps_run: saved.logic_steps_run,
            logic_steps_budget_hit: saved.logic_steps_budget_hit,
            logic_steps_accumulated_seconds: saved.logic_steps_accumulated_seconds,
        },
        camera: CameraDirectives {
            script_default_camera_max_height: saved.script_default_camera_max_height,
            script_default_camera_pitch: saved.script_default_camera_pitch,
            view_guardband: saved.view_guardband,
            focus: saved.camera_focus,
            focus_previous_target: saved.camera_focus_previous_target,
            follow_position: saved.camera_follow_position,
            follow_facts: saved.camera_follow_facts,
            bw_mode: saved.camera_bw_mode,
            shakers: saved.camera_shakers,
            motion_blur_count: saved.camera_motion_blur_count,
            motion_blur: saved.camera_motion_blur,
            zoom: saved.camera_zoom,
            zoom_reset: saved.camera_zoom_reset,
            zoom_reset_duration: saved.camera_zoom_reset_duration,
            zoom_reset_ease: saved.camera_zoom_reset_ease,
            zoom_ease: saved.camera_zoom_ease,
            pitch: saved.camera_pitch,
            pitch_ease: saved.camera_pitch_ease,
            rotate: saved.camera_rotate,
            rotate_ease: saved.camera_rotate_ease,
            tether_play: saved.camera_tether_play,
            slave_enable: saved.camera_slave_enable,
            slave_disable: saved.camera_slave_disable,
            screen_shakes: saved.screen_shakes,
            fade: saved.camera_fade,
        },
        camera_follow_object_id: saved.camera_follow_object_id,
        look_toward: CameraLookToward {
            position: saved.camera_look_toward,
            duration: saved.camera_look_toward_duration,
            ease: saved.camera_look_toward_ease,
            reverse_rotation: saved.camera_look_toward_reverse_rotation,
        },
        effects: FrameEffects {
            script_skybox_enabled: saved.script_skybox_enabled,
            #[cfg(feature = "game_client")]
            airborne: saved.airborne,
            #[cfg(feature = "game_client")]
            nuclear_bursts: saved.nuclear_bursts,
            particle_systems: saved.particle_systems,
            laser_beams: saved.laser_beams,
            scene_lines: saved.scene_lines,
            projectile_streams: saved.projectile_streams,
            projectiles: saved.projectiles,
            floating_texts: saved.floating_texts,
            world_anims: saved.world_anims,
        },
        eva: EvaAnnouncements {
            delivery: saved.eva_delivery,
            #[cfg(feature = "game_client")]
            context: saved.eva_context,
            low_power_count: saved.eva_low_power_count,
            insufficient_funds_count: saved.eva_insufficient_funds_count,
            base_under_attack_count: saved.eva_base_under_attack_count,
            ally_under_attack_count: saved.eva_ally_under_attack_count,
        },
        fow_shell_bypass: saved.fow_shell_bypass,
        visibility: FrameVisibility {
            fow_grid: saved.fow_grid,
            projected_shroud: saved.projected_shroud,
        },
        world_env: saved.world_env,
        // An archive has no live owner or pending native callbacks.
        publication: std::sync::Arc::new(ScenePublication {
            radar_owner: std::sync::Arc::new(()),
            overlay_stamped: saved.gameworld_overlay_stamped,
            appended: saved.gameworld_appended,
            rebuilt: saved.gameworld_rebuilt,
            primary_objects: saved.gameworld_primary_objects,
        }),
    }
}
