//! Shared unit and integration fixture for the direct drawable update.
use super::{PresentationDrawPhysics, PresentationDrawableSync, PresentationModuleAdmission};

pub(crate) fn presentation_drawable_sync_for_test(
    object_id: u32,
    host_epoch: u64,
    visual_template_name: &str,
    resident: bool,
    destroyed: bool,
    position: [f32; 3],
    orientation: f32,
) -> PresentationDrawableSync {
    PresentationDrawableSync {
        receiving_science_player: None,
        module_admission: PresentationModuleAdmission::Compatibility,
        draw_indicator_color: [255; 3],
        draw_physics: PresentationDrawPhysics::default(),
        draw_velocity_magnitude_squared: 0.0,
        draw_logic_frame: 0,
        object_id,
        ambient_audio_locality: None,
        host_epoch,
        resident,
        visual_template_name: visual_template_name.to_string(),
        template_name: "UnderlyingTemplate".to_string(),
        position,
        orientation,
        float_yaw: 0.0,
        float_pitch: 0.0,
        destroyed,
        model_condition_bits: 0,
        body_damage_state: 0,
        kind_names: std::sync::Arc::new(Vec::new()),
        team_color: [1.0, 1.0, 1.0, 1.0],
        effectively_stealthed: false,
        scene_hidden_by_stealth: false,
        health_current: 0.0,
        health_max: 0.0,
        selected: false,
        veterancy_level: 0,
        under_construction: false,
        construction_percent: 0.0,
        sold: false,
        ammo_pip_total: 0,
        ammo_pip_full: 0,
        occupant_count: 0,
        max_garrison: 0,
        disabled: false,
        is_carbomb: false,
        bomb_type: 0,
        bomb_timer_seconds: 0,
        weapon_bonus_enthusiastic: false,
        weapon_bonus_subliminal: false,
        show_healing: false,
        healing_icon_type: 0,
        garrisoned_ids: Vec::new(),
        emoticon_name: String::new(),
        emoticon_frames_left: 0,
        formation_id: 0,
        caption: String::new(),
        hotkey_group: -1,
        draw_module_names: std::sync::Arc::new(Vec::new()),
        health_box_width: 0.0,
        health_box_z_offset: 0.0,
    }
}

/// A healthy unselected unit, before the first icon pass.
pub(crate) fn overlay_subject() -> PresentationDrawableSync {
    PresentationDrawableSync {
        health_current: 1.0,
        health_max: 1.0,
        ..presentation_drawable_sync_for_test(42, 1, "Overlay", true, false, [0.0; 3], 0.0)
    }
}
