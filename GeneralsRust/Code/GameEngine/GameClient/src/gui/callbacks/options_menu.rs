//! Options screen values: reading them from the saved profile and committing
//! them on Accept (OptionsMenu.cpp).

use crate::gui::options_host_bridge::{
    HostOptionsBridge, HostOptionsRequest, SystemAudioVolumes, TerrainLodEffect,
};
use crate::gui::ui_effects::UiEffects;
use game_engine::common::audio::game_audio::{
    get_global_audio_manager, initialize_global_audio_manager,
};
use game_engine::common::global_data as runtime_global_data;
use game_engine::common::user_preferences::UserPreferences;

/// `GUI:Custom` in the detail list. Only Custom writes the advanced settings.
const CUSTOM_DETAIL: usize = 3;

/// The macOS host changes its content size in logical points. This is
/// independent of the fullscreen 4:3 backbuffer modes.
#[derive(Clone, Copy, Debug)]
pub struct ProjectedWindowSize {
    pub current: (i32, i32),
    pub limit: (i32, i32),
}

impl ProjectedWindowSize {
    const KEY: &'static str = "WindowResolution";

    pub fn saved(preferences: &UserPreferences) -> Option<(i32, i32)> {
        let mut parts = preferences.get_string(Self::KEY)?.split_whitespace();
        let w = parts.next()?.parse().ok()?;
        let h = parts.next()?.parse().ok()?;
        (parts.next().is_none() && w >= 860 && h >= 600).then_some((w, h))
    }

    fn populate(self, modes: &mut Vec<(i32, i32)>) {
        modes.extend([
            (860, 600), (960, 600), (1024, 768), (1152, 720), (1280, 720),
            (1280, 800), (1366, 768), (1440, 900), (1600, 900), (1680, 1050),
            (1920, 1080), (1920, 1200), (2560, 1440), (2560, 1600), (3840, 2160),
        ].into_iter().filter(|&(w, h)| w <= self.limit.0 && h <= self.limit.1));
        // Preserve a hand-resized or externally provided size verbatim.
        modes.push(self.current);
        modes.sort_unstable();
        modes.dedup();
    }
}

/// Immutable observation at native ShowOptions, never a mutable input authority.
#[derive(Clone, Copy, Debug)]
pub struct OptionsCameraInputObservation {
    pub(crate) right_click_orders: Option<bool>,
    pub(crate) projected_window: Option<ProjectedWindowSize>,
    pub scroll_factor: f32,
    pub default_scroll_factor: f32,
    pub save_camera: bool,
    pub use_camera: bool,
}
impl OptionsCameraInputObservation {
    pub fn observe(
        rules: game_engine::common::ini::ini_game_data::CameraInputRules,
        preferences: &UserPreferences,
        window: Option<ProjectedWindowSize>,
    ) -> Self {
        // A fresh draft starts from the saved control style.
        let modern = preferences.get_bool_or("ModernCamera", true);
        Self {
            projected_window: window,
            right_click_orders: Some(right_click_orders(preferences, modern)),
            scroll_factor: rules.keyboard_scroll_factor(preferences),
            default_scroll_factor: rules.keyboard_default_scroll_factor,
            save_camera: preferences.save_camera_in_replays(),
            use_camera: preferences.use_camera_in_replays(),
        }
    }
}
/// Editable values of the Options screen.
#[derive(Clone, Debug)]
pub struct NativeOptionsValues {
    pub base: HostOptionsApply,
    pub use_shadow_volumes: bool,
    pub use_shadow_decals: bool,
    pub use_cloud_map: bool,
    pub use_light_map: bool,
    pub show_soft_water_edge: bool,
    pub extra_animations: bool,
    pub no_dynamic_lod: bool,
    pub unlock_fps: bool,
    pub heat_effects: bool,
    pub building_occlusion: bool,
    pub show_props: bool,
    pub send_delay: bool,
    pub texture_resolution: i32,
    pub particle_cap: i32,
}

/// The basic page, applied through C++ `saveOptions` (OptionsMenu.cpp:1047-1264).
#[derive(Debug, Clone)]
pub struct HostOptionsApply {
    pub resolution: (i32, i32),
    pub music_volume: i32,
    pub sfx_volume: i32,
    pub voice_volume: i32,
    pub gamma_slider: i32,
    pub scroll_speed: i32,
    pub alternate_mouse: bool,
    pub retaliation: bool,
    pub double_click_attack_move: bool,
    pub language_filter: bool,
    pub save_camera: bool,
    pub use_camera: bool,
    pub draw_anchor: bool,
    pub move_anchor: bool,
    pub anti_aliasing: i32,
    pub detail_index: usize,
}

impl Default for HostOptionsApply {
    fn default() -> Self {
        Self {
            resolution: (1024, 768),
            music_volume: 60,
            sfx_volume: 55,
            voice_volume: 70,
            gamma_slider: 50,
            scroll_speed: 50,
            alternate_mouse: false,
            retaliation: true,
            double_click_attack_move: false,
            language_filter: true,
            save_camera: true,
            use_camera: true,
            draw_anchor: true,
            move_anchor: true,
            anti_aliasing: 0,
            detail_index: 1,
        }
    }
}

fn publish_host_option(effects: &mut UiEffects<'_>, request: HostOptionsRequest) {
    if let Some(host) = effects.menu_host.as_deref_mut() {
        host.options.publish(request);
    }
}

fn set_yes_no(pref: &mut UserPreferences, key: &str, value: bool) {
    pref.set_string(key, if value { "yes" } else { "no" }.to_string());
}

fn set_yes_no_title(pref: &mut UserPreferences, key: &str, value: bool) {
    pref.set_string(key, if value { "Yes" } else { "No" }.to_string());
}

/// The display cannot change size while a match is running.
fn in_active_match(effects: &UiEffects<'_>) -> bool {
    effects
        .menu_world
        .is_some_and(|world| world.in_game && !world.in_shell_game)
}

fn detail_index_from_name(value: &str) -> usize {
    match value.trim().to_ascii_lowercase().as_str() {
        "high" => 0,
        "medium" => 1,
        "low" => 2,
        "custom" => 3,
        _ => 1,
    }
}

fn detail_name_from_index(index: usize) -> &'static str {
    match index {
        0 => "High",
        1 => "Medium",
        2 => "Low",
        3 => "Custom",
        _ => "Medium",
    }
}

fn slider_to_gamma(slider_value: i32) -> f32 {
    if slider_value < 50 {
        if slider_value <= 0 {
            0.6
        } else {
            1.0 - (0.4 * (50 - slider_value) as f32 / 50.0)
        }
    } else if slider_value > 50 {
        1.0 + (1.0 * (slider_value - 50) as f32 / 50.0)
    } else {
        1.0
    }
}

fn current_relative_2d_volume() -> f32 {
    let manager = get_global_audio_manager().unwrap_or_else(initialize_global_audio_manager);
    let Ok(guard) = manager.lock() else {
        return 0.0;
    };
    guard.get_audio_settings().relative_2d_volume
}

fn split_sfx_volume_for_relative(
    sfx_volume: i32,
    relative_2d_volume: f32,
) -> (i32, i32, f32, f32) {
    let base_volume = sfx_volume.clamp(0, 100) as f32 / 100.0;
    let relative_2d_volume = relative_2d_volume.clamp(-1.0, 1.0);
    let mut sound_2d_volume = base_volume;
    let mut sound_3d_volume = base_volume;
    if relative_2d_volume < 0.0 {
        sound_2d_volume *= 1.0 + relative_2d_volume;
    } else {
        sound_3d_volume *= 1.0 - relative_2d_volume;
    }

    (
        (sound_2d_volume * 100.0) as i32,
        (sound_3d_volume * 100.0) as i32,
        sound_2d_volume,
        sound_3d_volume,
    )
}

fn resolution_modes(window: Option<ProjectedWindowSize>) -> Vec<(i32, i32)> {
    let mut modes = Vec::new();
    if let Some(window) = window {
        window.populate(&mut modes);
        return modes;
    }
    // C++ enumerates TheDisplay->getDisplayModeCount (4:3, 800x600 or larger).
    for index in 0..crate::display::display_fx::display_mode_count() {
        if let Some((w, h, _)) = crate::display::display_fx::display_mode_description(index) {
            modes.push((w as i32, h as i32));
        }
    }
    if let Ok(global) = runtime_global_data::read_safe() {
        let current = (global.writable.x_resolution, global.writable.y_resolution);
        if current.0 > 0 && current.1 > 0 && !modes.contains(&current) {
            modes.push(current);
            modes.sort_unstable();
        }
    }
    modes
}

// OptionsMenu.cpp reads the installed preferences over the live defaults.
fn read_options(
    window: Option<ProjectedWindowSize>,
    observation: &OptionsCameraInputObservation,
    pref: &UserPreferences,
    effects: &UiEffects<'_>,
) -> NativeOptionsValues {
    let global = runtime_global_data::read();

    let alternate_mouse = observation.right_click_orders
        .unwrap_or_else(|| pref.get_bool_or("UseAlternateMouse", global.controls.use_alternate_mouse));
    let retaliation = pref.get_bool_or("Retaliation", global.controls.client_retaliation_mode_enabled);
    let double_click_attack_move =
        pref.get_bool_or("UseDoubleClickAttackMove", global.controls.double_click_attack_move);
    let language_filter = pref.get_bool_or("LanguageFilter", global.developer.language_filter_pref);
    let send_delay = pref.get_bool_or("SendDelay", global.connections.firewall_send_delay);
    let save_camera = observation.save_camera;
    let use_camera = observation.use_camera;
    let draw_anchor = game_engine::common::user_preferences::scroll_anchor_pref_enabled(
        pref.get_string("DrawScrollAnchor")
            .map(|value| value.as_str()),
        effects.ui().get_draw_rmb_scroll_anchor(),
    );
    let move_anchor = game_engine::common::user_preferences::scroll_anchor_pref_enabled(
        pref.get_string("MoveScrollAnchor")
            .map(|value| value.as_str()),
        effects.ui().get_move_rmb_scroll_anchor(),
    );

    let music_volume = pref
        .get_int("MusicVolume")
        .unwrap_or((global.audio.music_volume_factor * 100.0) as i32);
    let sfx_2d_volume = pref
        .get_int("SFXVolume")
        .unwrap_or((global.audio.sfx_volume_factor * 100.0) as i32);
    let sfx_3d_volume = pref.get_int_or("SFX3DVolume", sfx_2d_volume);
    let sfx_volume = sfx_2d_volume.max(sfx_3d_volume);
    let voice_volume = pref
        .get_int("VoiceVolume")
        .unwrap_or((global.audio.voice_volume_factor * 100.0) as i32);
    let gamma = pref.get_int_or("Gamma", 50);
    let scroll_speed = (observation.scroll_factor * 100.0) as i32;
    let anti_aliasing = pref
        .get_int_or("AntiAliasing", global.display.anti_alias_box_value)
        .clamp(0, 2) as usize;
    // First-open LOD applies settings through the same runtime owner.
    // End the observation before that mutation, then observe its results.
    drop(global);
    // C++ OptionsMenu first-open: if static LOD is UNKNOWN, find+set.
    game_engine::common::game_lod::ensure_static_lod_applied();
    let detail_name = pref.get_string_or(
        "StaticGameLOD",
        &game_engine::common::game_lod::get_static_lod(),
    );
    let detail_name = if detail_name.eq_ignore_ascii_case("Unknown") {
        game_engine::common::game_lod::recommended_static_lod()
    } else {
        detail_name
    };
    let detail_index = detail_index_from_name(&detail_name);

    let global = runtime_global_data::read();
    let texture_reduction = pref
        .get_int("TextureReduction")
        .unwrap_or(global.display.texture_reduction_factor)
        .clamp(0, 2);
    let texture_resolution = 2 - texture_reduction;
    let particle_cap = pref
        .get_int("MaxParticleCount")
        .unwrap_or(global.particles.max_particle_count)
        .max(100);

    let use_shadow_volumes =
        pref.get_bool_or("UseShadowVolumes", global.writable.use_shadow_volumes);
    let use_shadow_decals =
        pref.get_bool_or("UseShadowDecals", global.writable.use_shadow_decals);
    let use_cloud_map = pref.get_bool_or("UseCloudMap", global.terrain.use_cloud_map);
    let use_light_map = pref.get_bool_or("UseLightMap", global.terrain.use_light_map);
    let show_soft_water_edge =
        pref.get_bool_or("ShowSoftWaterEdge", global.water.show_soft_water_edge);
    let extra_animations = pref
        .get_bool("ExtraAnimations")
        .unwrap_or(!global.terrain.use_draw_module_lod);
    let no_dynamic_lod = !pref
        .get_bool("DynamicLOD")
        .unwrap_or(global.writable.enable_dynamic_lod);
    let unlock_fps = !pref
        .get_bool("FPSLimit")
        .unwrap_or(global.writable.use_fps_limit);
    let heat_effects = pref.get_bool_or("HeatEffects", global.terrain.use_heat_effects);
    let building_occlusion =
        pref.get_bool_or("BuildingOcclusion", global.display.enable_behind_building_markers);
    let show_props = pref.get_bool_or("ShowTrees", global.terrain.use_trees);

    drop(global);

    let resolution_pref = pref.get_string_or("Resolution", "");
    let resolution = {
        let mut parts = resolution_pref.split_whitespace();
        match (parts.next(), parts.next()) {
            (Some(width), Some(height)) => {
                match (width.parse::<i32>(), height.parse::<i32>()) {
                    (Ok(width), Ok(height)) => (width, height),
                    _ => {
                        let global = runtime_global_data::read();
                        (global.writable.x_resolution, global.writable.y_resolution)
                    }
                }
            }
            _ => {
                let global = runtime_global_data::read();
                (global.writable.x_resolution, global.writable.y_resolution)
            }
        }
    };
    let resolution = window.map_or(resolution, |window| window.current);
    NativeOptionsValues {
        base: HostOptionsApply {
            resolution, music_volume, sfx_volume, voice_volume, gamma_slider: gamma, scroll_speed,
            alternate_mouse, retaliation, double_click_attack_move, language_filter,
            save_camera, use_camera, draw_anchor, move_anchor, anti_aliasing: anti_aliasing as i32, detail_index,
        },
        use_shadow_volumes, use_shadow_decals, use_cloud_map, use_light_map, show_soft_water_edge,
        extra_animations, no_dynamic_lod, unlock_fps, heat_effects,
        building_occlusion, show_props, send_delay, texture_resolution, particle_cap,
    }
}


pub fn open_options(
    observation: &OptionsCameraInputObservation,
    preferences: &UserPreferences,
    effects: &mut UiEffects<'_>,
) -> (NativeOptionsValues, Vec<(i32, i32)>) {
    let window = observation.projected_window;
    let values = read_options(window, observation, preferences, effects);
    apply_scroll_anchors(values.base.draw_anchor, values.base.move_anchor, effects);
    (values, resolution_modes(window))
}

/// C++ applies the two scroll-anchor boxes as soon as they are clicked.
pub fn apply_scroll_anchors(draw: bool, moves: bool, effects: &mut UiEffects<'_>) {
    effects.ui_mut().set_draw_rmb_scroll_anchor(draw);
    effects.ui_mut().set_move_rmb_scroll_anchor(moves);
    publish_host_option(effects, HostOptionsRequest::DrawRmbScrollAnchor { enabled: draw });
    publish_host_option(effects, HostOptionsRequest::MoveRmbScrollAnchor { enabled: moves });
}

pub fn accept_options(
    values: NativeOptionsValues,
    projected_window: Option<ProjectedWindowSize>,
    modern: bool,
    preferences: &mut UserPreferences,
    terrain: &mut dyn FnMut(TerrainLodEffect),
    effects: &mut UiEffects<'_>,
) {
    preferences.set_bool("ModernCamera", modern);
    set_yes_no(preferences, "SendDelay", values.send_delay);
    if values.base.detail_index == CUSTOM_DETAIL {
        preferences.set_int("TextureReduction", 2 - values.texture_resolution);
        preferences.set_int("MaxParticleCount", values.particle_cap);
        for (key, value) in [
            ("UseShadowVolumes", values.use_shadow_volumes),
            ("UseShadowDecals", values.use_shadow_decals),
            ("UseCloudMap", values.use_cloud_map),
            ("UseLightMap", values.use_light_map),
            ("ShowSoftWaterEdge", values.show_soft_water_edge),
            ("ExtraAnimations", values.extra_animations),
            ("DynamicLOD", !values.no_dynamic_lod),
            ("HeatEffects", values.heat_effects),
            ("BuildingOcclusion", values.building_occlusion),
            ("ShowTrees", values.show_props),
        ] {
            set_yes_no(preferences, key, value);
        }
    }
    apply_options(values.base, projected_window, modern, preferences, Some(terrain), effects);
}

pub fn recommended_detail() -> usize {
    detail_index_from_name(&game_engine::common::game_lod::recommended_static_lod())
}

/// C++ `saveOptions`: write the profile, then apply it to the running client.
/// Settings on the advanced page are read back from `pref`.
pub fn apply_options(
    values: HostOptionsApply,
    window: Option<ProjectedWindowSize>,
    modern: bool,
    pref: &mut UserPreferences,
    mut terrain_lod: Option<&mut dyn FnMut(TerrainLodEffect)>,
    effects: &mut UiEffects<'_>,
) {
    let (old_resolution, windowed) = {
        let global = runtime_global_data::read();
        (
            (global.writable.x_resolution, global.writable.y_resolution),
            global.writable.windowed,
        )
    };
    let changes_display = window.is_none() && !in_active_match(effects);
    let resolution = if changes_display { values.resolution } else { old_resolution };
    if window.is_some() {
        let (width, height) = values.resolution;
        pref.set_string(ProjectedWindowSize::KEY, format!("{width} {height}"));
    }
    if changes_display {
        pref.set_string("Resolution", format!("{} {}", resolution.0, resolution.1));
    }

    let music_volume = values.music_volume.clamp(0, 100);
    let voice_volume = values.voice_volume.clamp(0, 100);
    let sfx_volume = values.sfx_volume.clamp(0, 100);
    let (sfx_2d_volume, sfx_3d_volume, sfx_2d_factor, sfx_3d_factor) =
        split_sfx_volume_for_relative(sfx_volume, current_relative_2d_volume());
    let gamma_slider = values.gamma_slider.clamp(0, 100);
    let detail_index = values.detail_index;
    let detail_name = detail_name_from_index(detail_index);
    let send_delay = pref.get_bool_or("SendDelay", false);

    pref.set_int("AntiAliasing", values.anti_aliasing);
    pref.set_string("StaticGameLOD", detail_name.to_string());
    pref.set_int("ScrollFactor", values.scroll_speed);
    pref.set_int("MusicVolume", music_volume);
    pref.set_int("SFXVolume", sfx_2d_volume);
    pref.set_int("SFX3DVolume", sfx_3d_volume);
    pref.set_int("VoiceVolume", voice_volume);
    pref.set_int("Gamma", gamma_slider);
    pref.set_string(
        "LanguageFilter",
        if values.language_filter { "true" } else { "false" }.to_string(),
    );
    set_yes_no(pref, "SendDelay", send_delay);
    // The two control styles each remember their own order button.
    set_yes_no(pref, order_button_key(modern), values.alternate_mouse);
    set_yes_no(pref, "Retaliation", values.retaliation);
    set_yes_no(pref, "UseDoubleClickAttackMove", values.double_click_attack_move);
    set_yes_no(pref, "SaveCameraInReplays", values.save_camera);
    set_yes_no(pref, "UseCameraInReplays", values.use_camera);
    set_yes_no_title(pref, "DrawScrollAnchor", values.draw_anchor);
    set_yes_no_title(pref, "MoveScrollAnchor", values.move_anchor);

    let display_gamma = slider_to_gamma(gamma_slider);
    let mut texture_reduction = None;
    {
        let mut global = runtime_global_data::write();
        global.controls.client_retaliation_mode_enabled = values.retaliation;
        global.controls.double_click_attack_move = values.double_click_attack_move;
        global.developer.language_filter_pref = values.language_filter;
        global.connections.firewall_send_delay = send_delay;
        global.display.display_gamma = display_gamma;
        global.display.anti_alias_box_value = values.anti_aliasing;
        global.audio.music_volume_factor = music_volume as f32 / 100.0;
        global.audio.sfx_volume_factor = sfx_volume as f32 / 100.0;
        global.audio.voice_volume_factor = voice_volume as f32 / 100.0;
        global.writable.x_resolution = resolution.0;
        global.writable.y_resolution = resolution.1;
        // C++ writes the advanced settings only for Custom detail, and never
        // writes FPSLimit.
        if detail_index == CUSTOM_DETAIL {
            let global = &mut *global;
            for (key, live) in [
                ("UseShadowVolumes", &mut global.writable.use_shadow_volumes),
                ("UseShadowDecals", &mut global.writable.use_shadow_decals),
                ("UseCloudMap", &mut global.terrain.use_cloud_map),
                ("UseLightMap", &mut global.terrain.use_light_map),
                ("ShowSoftWaterEdge", &mut global.water.show_soft_water_edge),
                ("DynamicLOD", &mut global.writable.enable_dynamic_lod),
                ("HeatEffects", &mut global.terrain.use_heat_effects),
                ("BuildingOcclusion", &mut global.display.enable_behind_building_markers),
                ("ShowTrees", &mut global.terrain.use_trees),
            ] {
                *live = pref.get_bool_or(key, *live);
                set_yes_no(pref, key, *live);
            }
            let extra_animations =
                pref.get_bool_or("ExtraAnimations", !global.terrain.use_draw_module_lod);
            global.terrain.use_draw_module_lod = !extra_animations;
            set_yes_no(pref, "ExtraAnimations", extra_animations);
            let particles = pref
                .get_int("MaxParticleCount")
                .unwrap_or(global.particles.max_particle_count)
                .max(100);
            global.particles.max_particle_count = particles;
            pref.set_int("MaxParticleCount", particles);
            let reduction = pref
                .get_int("TextureReduction")
                .unwrap_or(global.display.texture_reduction_factor)
                .clamp(0, 2);
            pref.set_int("TextureReduction", reduction);
            texture_reduction = Some(reduction);
        }
    }
    if !pref.write() {
        log::warn!("Failed to save game options to {:?}", pref.configured_path());
    }

    apply_scroll_anchors(values.draw_anchor, values.move_anchor, effects);
    commit_alternate_mouse_setting(
        values.alternate_mouse,
        effects.menu_host.as_deref_mut().map(|host| &mut host.options),
    );
    let _ = crate::core::script_action_handler::set_script_display_gamma(
        effects.script_display(),
        display_gamma,
        0.0,
        1.0,
    );
    if let Some(reduction) = texture_reduction {
        // The host's hook applies the target to its own renderer and terrain.
        // Without one only the definitions change.
        if let Some(receive) = terrain_lod.as_deref_mut() {
            receive(TerrainLodEffect::TextureReduction(reduction));
        } else {
            let _ = crate::core::game_client::store_lod_texture_reduction(reduction);
        }
    }
    apply_static_detail(detail_name, terrain_lod, effects);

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
    if resolution != old_resolution {
        // C++ OptionsMenu.cpp:1062 `if (TheDisplay->setDisplayMode(...))`.
        let (display, mouse) = effects.script_display_and_mouse();
        let _ = crate::core::script_action_handler::apply_script_display_mode(
            display,
            resolution.0.max(0) as u32,
            resolution.1.max(0) as u32,
            32,
            windowed,
            mouse,
        );
    }
}

fn apply_static_detail(
    detail_name: &str,
    terrain_lod: Option<&mut dyn FnMut(TerrainLodEffect)>,
    effects: &mut UiEffects<'_>,
) {
    use game_engine::common::game_lod::{self, SessionStaticLodResult};
    if effects.menu_host.is_none() {
        game_lod::set_static_lod_from_string(detail_name);
    } else if let Some(receive) = terrain_lod {
        game_lod::set_static_lod_from_string_for_session_with(detail_name, |result| {
            receive(TerrainLodEffect::StaticDetail(result))
        });
    } else if let Some(result) = game_lod::set_static_lod_from_string_for_session(detail_name) {
        let request = match result {
            SessionStaticLodResult::Apply { level, rules, use_trees } => {
                HostOptionsRequest::TerrainTrackRules { selected_level: level, rules, use_trees }
            }
            SessionStaticLodResult::MarkerOnly { level, use_trees } => {
                HostOptionsRequest::StaticLodMarkerOnly { level, use_trees }
            }
        };
        publish_host_option(effects, request);
    }
}

/// C++ has one writable GlobalData object. Rust's live consumers span a
/// parsed-INI copy and a runtime options copy, so commit this setting to both,
/// then hand it to the host that owns world input.
pub fn commit_alternate_mouse_setting(
    alternate_mouse: bool,
    host: Option<&mut HostOptionsBridge>,
) {
    if let Some(data) = game_engine::common::ini::get_global_data() {
        data.write().controls.use_alternate_mouse = alternate_mouse;
    }
    runtime_global_data::write().controls.use_alternate_mouse = alternate_mouse;
    if let Some(host) = host {
        host.publish(HostOptionsRequest::AlternateMouse { enabled: alternate_mouse });
    }
}

fn order_button_key(modern: bool) -> &'static str {
    if modern { "ModernRightClickOrders" } else { "UseAlternateMouse" }
}

/// Right-click orders are the Modern default. Reading a saved camera must
/// not change this local preference or modify an original profile.
pub fn right_click_orders(preferences: &UserPreferences, modern: bool) -> bool {
    preferences.get_bool_or(order_button_key(modern), modern)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::campaign_launch_host_bridge::MenuHostMailbox;

    #[test]
    fn right_click_orders_keep_modern_and_original_preferences_independent() {
        let mut preferences = UserPreferences::new();
        assert!(right_click_orders(&preferences, true));
        assert!(!right_click_orders(&preferences, false));
        preferences.set_bool("UseAlternateMouse", true);
        preferences.set_bool("ModernRightClickOrders", false);
        assert!(!right_click_orders(&preferences, true));
        assert!(right_click_orders(&preferences, false));
    }

    #[test]
    fn options_sfx_slider_splits_2d_and_3d_volume_like_cpp() {
        for (relative, expected_2d, expected_3d) in
            [(-0.25, 60, 80), (0.0, 80, 80), (0.25, 80, 60), (2.0, 80, 0)]
        {
            let (volume_2d, volume_3d, factor_2d, factor_3d) =
                split_sfx_volume_for_relative(80, relative);
            assert_eq!((volume_2d, volume_3d), (expected_2d, expected_3d));
            assert!((factor_2d - expected_2d as f32 / 100.0).abs() < 0.001);
            assert!((factor_3d - expected_3d as f32 / 100.0).abs() < 0.001);
        }
    }

    #[test]
    fn scroll_anchors_reach_the_client_and_its_host() {
        crate::test_support::ensure_ambient_host();
        crate::test_support::with_receiving_ui(|ui| {
            let mut messages = Vec::new();
            let mut mailbox = MenuHostMailbox::default();
            let mut effects = UiEffects::new(&mut messages);
            effects.menu_host = Some(&mut mailbox);
            effects.ui = Some(ui);
            for (draw, moves) in [(true, false), (false, true)] {
                apply_scroll_anchors(draw, moves, &mut effects);
                assert_eq!(effects.ui().get_draw_rmb_scroll_anchor(), draw);
                assert_eq!(effects.ui().get_move_rmb_scroll_anchor(), moves);
                assert_eq!(
                    effects.menu_host.as_deref_mut().unwrap().options.take_requests(),
                    vec![
                        HostOptionsRequest::DrawRmbScrollAnchor { enabled: draw },
                        HostOptionsRequest::MoveRmbScrollAnchor { enabled: moves },
                    ]
                );
            }
        });
    }

    #[test]
    fn alternate_mouse_reaches_both_global_copies_and_the_host() {
        crate::test_support::ensure_ambient_host();
        runtime_global_data::with_global_data_restored(|| {
            let ini_global = game_engine::common::ini::ini_game_data::ensure_global_data();
            let before = ini_global.read().controls.use_alternate_mouse;
            let mut host = HostOptionsBridge::default();
            for enabled in [true, false] {
                commit_alternate_mouse_setting(enabled, Some(&mut host));
                assert_eq!(ini_global.read().controls.use_alternate_mouse, enabled);
                assert_eq!(runtime_global_data::read().controls.use_alternate_mouse, enabled);
                assert_eq!(
                    host.take_requests(),
                    vec![HostOptionsRequest::AlternateMouse { enabled }]
                );
            }
            ini_global.write().controls.use_alternate_mouse = before;
        });
    }
}
