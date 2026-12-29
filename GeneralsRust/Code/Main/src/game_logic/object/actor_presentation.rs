//! Per-object sound, appearance and visual synchronization.
use super::*;

/// Active movement, ambient, firing and passenger sound timing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SoundPlayback {
    /// C++ `AIInternalMoveToState::m_ambientPlayingHandle` event name.
    #[serde(default)]
    pub move_loop_audio: Option<String>,
    /// C++ `Drawable::m_ambientSound` event name currently playing.
    #[serde(default)]
    pub ambient_audio: Option<String>,
    /// C++ `Drawable::m_ambientSoundEnabledFromScript` (ctor true).
    #[serde(default = "default_true")]
    pub ambient_sound_enabled_from_script: bool,
    /// C++ FiringTracker::m_frameToStopLoopingSound.
    #[serde(default)]
    pub fire_sound_loop_until_frame: u32,
    /// Active looping FireSound name while until_frame is live.
    #[serde(default)]
    pub fire_sound_loop_name: String,
    /// C++ `OpenContain::m_lastLoadSoundFrame` — last frame EnterSound played.
    #[serde(default)]
    pub last_load_sound_frame: u32,
    /// C++ `OpenContain::m_lastUnloadSoundFrame` — last frame ExitSound played.
    #[serde(default)]
    pub last_unload_sound_frame: u32,
}

impl Default for SoundPlayback {
    fn default() -> Self {
        Self {
            move_loop_audio: None,
            ambient_audio: None,
            ambient_sound_enabled_from_script: true,
            fire_sound_loop_until_frame: 0,
            fire_sound_loop_name: String::new(),
            last_load_sound_frame: 0,
            last_unload_sound_frame: 0,
        }
    }
}

/// Model visibility, decals, timing and authored display overrides.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DrawableAppearance {
    /// C++ DebrisDrawInterface::setModelName override for OCL CreateDebris.
    /// This state belongs to the spawned Object; it never mutates the shared
    /// GenericDebris template.
    #[serde(default)]
    pub(crate) debris_draw: Option<visual::DebrisChunk>,
    /// C++ `TheKey_objectWeather` (`Object.cpp:3595-3605`): 0 follow map,
    /// 1 force clear `MODELCONDITION_SNOW`, 2 force set.
    #[serde(default)]
    pub object_weather: i32,
    /// C++ `TheKey_objectTime` (`Object.cpp:3583-3592`): 0 follow map,
    /// 1 force clear `MODELCONDITION_NIGHT`, 2 force set.
    #[serde(default)]
    pub object_time: i32,
    /// C++ `Object::m_safeOcclusionFrame`. RTS3DScene only adds a score-unit
    /// to potential occludees when this frame is in the past (`W3DScene.cpp:474`).
    #[serde(default)]
    pub safe_occlusion_frame: u32,
    /// C++ `Drawable::flashAsSelected` selection-flash envelope continuation.
    #[serde(default)]
    pub selection_flash: generals_sim::selection_flash::SelectionFlashState,
    /// C++ `Drawable` script flash (`m_flashCount` / `m_flashColor`).
    #[serde(default)]
    pub script_flash: generals_sim::script_flash::ScriptFlashState,
    /// C++ Drawable::setDrawableHidden (hijack ride-hide / contain).
    #[serde(default)]
    pub drawable_hidden: bool,
    /// Visual properties for rendering
    pub show_health_bar: bool,
    pub team_color: [f32; 4],
    /// C++ `Drawable` terrain-decal type, size, opacity, and fade continuation.
    #[serde(default)]
    pub terrain_decal: generals_sim::terrain_decal::TerrainDecalState,
    /// C++ SubObjectsUpgrade show/hide (Bombload / BombWing peels).
    #[serde(default)]
    pub sub_object_visibility: crate::game_logic::host_sub_objects_upgrade::HostSubObjectVisibility,
    /// Optional short-lived cheer/animation timer
    pub cheer_timer: f32,
    /// C++ AICMD_GO_PRONE residual duration (seconds).
    #[serde(default)]
    pub prone_timer: f32,
    /// The picture a script asked to show above the object.
    #[serde(default)]
    pub emoticon: Rare<EmoticonState>,
    /// C++ Object custom indicator color (`NAMED_CUSTOM_COLOR`).
    /// Packed GameMakeColor `(a<<24)|(r<<16)|(g<<8)|b`. None = house color.
    #[serde(default)]
    pub custom_indicator_color: Option<u32>,
    /// C++ Ambush CreateObject FadeIn (STEALTHED until FadeTime).
    #[serde(default)]
    pub ambush_fade_in: bool,
    /// C++ RadiusDecalUpdate (SW delivery decal).
    #[serde(default)]
    pub radius_decal_update:
        Option<Box<crate::game_logic::host_radius_decal_update::HostRadiusDecalUpdateData>>,
    /// C++ Object `m_healthBoxOffset` (SpawnBehavior averages spawn positions).
    #[serde(default)]
    pub health_box_offset: [f32; 3],
    /// CamoNetting StealthUpdate FriendlyOpacity (0.5 cloaked / 1.0 revealed).
    #[serde(default = "default_one_f32")]
    pub camo_friendly_opacity: f32,
    /// CamoNetting StealthLook (host of Drawable::setStealthLook).
    /// C++ `StealthLookType` / `HostCamoStealthLook` ordinals:
    /// 0=None, 1=VisibleFriendly, 2=DisguisedEnemy, 3=VisibleDetected,
    /// 4=VisibleFriendlyDetected, 5=Invisible.
    #[serde(default)]
    pub camo_stealth_look: u8,
    /// Pending direct opacity write, admitted once by the receiving Drawable.
    pub(crate) pending_second_material_pass: Option<f32>,
    /// C++ `Drawable::fadeIn` / `fadeOut` (0 none, 1 in, 2 out).
    #[serde(default)]
    pub drawable_fade_mode: u8,
    /// Logic frame when the current Drawable fade started.
    #[serde(default)]
    pub drawable_fade_start_frame: u32,
    /// C++ `m_timeToFade` (logic frames).
    #[serde(default)]
    pub drawable_fade_frames: u32,
    /// C++ `Drawable::m_explicitOpacity` (script/fade channel).
    #[serde(default = "default_one_f32")]
    pub drawable_explicit_opacity: f32,
    /// Absolute C++ `Drawable::m_instanceScale`, initialized from template asset scale.
    #[serde(default = "default_one_f32")]
    pub drawable_instance_scale: f32,
    /// C++ `Drawable::m_tintStatus`.
    #[serde(default)]
    pub drawable_tint_status: u32,
    /// Drawing values carried from one save file to the next. The game itself never reads them.
    #[serde(default)]
    pub saved_drawable: Rare<SavedDrawableState>,
}

impl DrawableAppearance {
    pub(super) fn new(
        team: Team,
        is_fs_fake: bool,
        authors_horde_update: bool,
        initial_drawable_scale: f32,
        safe_occlusion_frame: u32,
    ) -> Self {
        Self {
            debris_draw: None,
            object_weather: 0,
            object_time: 0,
            ambush_fade_in: false,
            radius_decal_update: None,
            selection_flash: Default::default(),
            script_flash: Default::default(),
            drawable_hidden: false,
            show_health_bar: true, // Show health bars by default
            team_color: team.get_color(),
            terrain_decal: generals_sim::terrain_decal::TerrainDecalState {
                decal_type: if is_fs_fake {
                    crate::game_logic::host_battlemaster::TERRAIN_DECAL_SHADOW_TEXTURE
                } else {
                    generals_sim::terrain_decal::TERRAIN_DECAL_NONE
                },
                opacity: if is_fs_fake { 1.0 } else { 0.0 },
                ..Default::default()
            },
            sub_object_visibility: crate::game_logic::host_battlemaster::horde_flag_visibility(
                authors_horde_update,
            ),
            cheer_timer: 0.0,
            prone_timer: 0.0,
            emoticon: Default::default(),
            custom_indicator_color: None,
            health_box_offset: [0.0, 0.0, 0.0],
            camo_friendly_opacity: 1.0,
            camo_stealth_look: 0,
            pending_second_material_pass: None,
            drawable_fade_mode: 0,
            drawable_fade_start_frame: 0,
            drawable_fade_frames: 0,
            drawable_explicit_opacity: 1.0,
            drawable_instance_scale: initial_drawable_scale,
            drawable_tint_status: 0,
            saved_drawable: Default::default(),
            safe_occlusion_frame,
        }
    }
}

/// Motion sampling and revisions consumed when publishing a frame.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DrawPublication {
    /// Foot position, stationary ticks and measured speed after collision resolution.
    /// Animation observation only, deliberately reset on load.
    #[serde(skip)]
    pub(crate) gait_sample: Option<GaitSample>,
    /// C++ `Object::getDrawable() != NULL`. Cleared when the receiving Drawable
    /// is retired while the Object still lives; weapon muzzle FX (Weapon.cpp:889)
    /// must not run without it. FireOCL stays independent of this flag.
    #[serde(skip, default = "default_true")]
    pub has_drawable: bool,
    #[serde(skip)]
    pub visual_draw_state_revision: u64,
    /// Runtime setter notification sequence, owned by this admitted Object.
    /// Equal-value setters still notify, matching Thing::reactToTransformChange.
    #[serde(skip)]
    pub(super) native_pose_revision: u64,
    #[serde(skip)]
    pub pending_weapon_visual_capture:
        Option<Box<crate::game_logic::PendingWeaponVisualDispatchCapture>>,
}

impl Default for DrawPublication {
    fn default() -> Self {
        Self {
            gait_sample: None,
            has_drawable: true,
            visual_draw_state_revision: 1,
            native_pose_revision: 1,
            pending_weapon_visual_capture: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_object_json_restores_components_and_resets_transient_draw_state() {
        let mut actor = Object::new(ThingTemplate::new("Ranger"), ObjectId(7), Team::USA);
        actor.motion.physics.motive_force_expires = 83;
        actor.orders.is_recruitable = false;
        actor.armament.firing.max_shots_to_fire = 2;
        actor.armament.firing.last_fire_frame = 42;
        actor.display.appearance.drawable_explicit_opacity = 0.5;
        actor.display.visuals.has_drawable = false;
        actor.display.visuals.visual_draw_state_revision = 11;

        let mut json = serde_json::to_value(&actor).unwrap();
        assert_eq!(json["motive_force_expires"], 83);
        assert_eq!(json["is_recruitable"], false);
        assert_eq!(json["max_shots_to_fire"], 2);
        assert_eq!(json["last_fire_frame"], 42);
        assert_eq!(json["drawable_explicit_opacity"], 0.5);
        assert!(json.get("has_drawable").is_none());
        assert!(json.get("visual_draw_state_revision").is_none());

        // These optional fields were absent from earlier records.
        let fields = json.as_object_mut().unwrap();
        fields.remove("is_recruitable");
        fields.remove("max_shots_to_fire");
        let restored: Object = serde_json::from_value(json).unwrap();
        assert_eq!(restored.motion.physics.motive_force_expires, 83);
        assert!(restored.orders.is_recruitable);
        assert_eq!(restored.armament.firing.max_shots_to_fire, -1);
        assert_eq!(restored.armament.firing.last_fire_frame, 42);
        assert_eq!(restored.display.appearance.drawable_explicit_opacity, 0.5);
        assert!(restored.display.visuals.has_drawable);
        assert_eq!(restored.display.visuals.visual_draw_state_revision, 0);

        // The transport can use model conditions above bit 63. Exercise
        // the JSON stream directly because Value only stores u64 integers.
        actor.rider_change.model_condition_mask = (1_u128 << 100) | 7;
        let encoded = serde_json::to_string(&actor).unwrap();
        let restored: Object = serde_json::from_str(&encoded).unwrap();
        assert_eq!(
            restored.rider_change.model_condition_mask,
            actor.rider_change.model_condition_mask
        );
    }
}
