//! C++ ScriptEngine::init camera, multimedia, and compatibility action definitions.

use super::*;

pub(super) const DEFINITIONS: &[(usize, Definition)] = &[
    // 7: PLAY_SOUND_EFFECT
    (
        7,
        Definition::new(
            "Multimedia_/Sound Effect/Play sound effect.",
            &[ParameterType::Sound],
            &["Play ", "."],
        ),
    ),
    // 11: PLAY_SOUND_EFFECT_AT
    (
        11,
        Definition::new(
            "Multimedia_/Sound Effect/Play sound effect at waypoint.",
            &[ParameterType::Sound, ParameterType::Waypoint],
            &["Play ", " at ", "."],
        ),
    ),
    // 14: MOVE_CAMERA_TO
    (
        14,
        Definition::new(
            "Camera_/Move/Move the camera to a location.",
            &[
                ParameterType::Waypoint,
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Real,
            ],
            &[
                "Move camera to ",
                " in ",
                " seconds, camera shutter ",
                " seconds, ease-in ",
                " seconds, ease-out ",
                " seconds.",
            ],
        ),
    ),
    // 17: MOVE_CAMERA_ALONG_WAYPOINT_PATH
    (
        17,
        Definition::new(
            "Camera_/Move/Move along a waypoint path.",
            &[
                ParameterType::Waypoint,
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Real,
            ],
            &[
                "Move along path starting with ",
                " in ",
                " seconds, camera shutter ",
                " seconds, ease-in ",
                " seconds, ease-out ",
                " seconds.",
            ],
        ),
    ),
    // 18: ROTATE_CAMERA
    (
        18,
        Definition::new(
            "Camera_/Rotate/ Rotate around the current viewpoint.",
            &[
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Real,
            ],
            &[
                "Rotate ",
                " times, taking ",
                " seconds, ease-in ",
                " seconds, ease-out ",
                " seconds.",
            ],
        ),
    ),
    // 19: RESET_CAMERA
    (
        19,
        Definition::new(
            "Camera_/Move/ Reset to the default view.",
            &[
                ParameterType::Waypoint,
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Real,
            ],
            &[
                "Reset to ",
                ", taking ",
                " seconds, ease-in ",
                " seconds, ease-out ",
                " seconds.",
            ],
        ),
    ),
    // 21: CAMERA_MOD_FREEZE_TIME
    (
        21,
        Definition::new(
            "Camera_/Move/Modify/ Freeze time during the camera movement.",
            &[],
            &["Freeze time during the camera movement."],
        ),
    ),
    // 22: SET_VISUAL_SPEED_MULTIPLIER
    (
        22,
        Definition::new(
            "{Compatibility}_/Multimedia/Modify visual game time.",
            &[ParameterType::Int],
            &[
                "Make visual time ",
                " time normal (1=normal, 2 = twice as fast, ...).",
            ],
        ),
    ),
    // 24: SUSPEND_BACKGROUND_SOUNDS
    (
        24,
        Definition::new(
            "Multimedia_/All Sounds/Suspend all sounds.",
            &[],
            &["Suspend background sounds."],
        ),
    ),
    // 25: RESUME_BACKGROUND_SOUNDS
    (
        25,
        Definition::new(
            "Multimedia_/All Sounds/Resume all sounds.",
            &[],
            &["Resume background sounds."],
        ),
    ),
    // 26: CAMERA_MOD_SET_FINAL_ZOOM
    (
        26,
        Definition::new(
            "Camera_/Move/Modify/Set Final zoom for camera movement.",
            &[
                ParameterType::Real,
                ParameterType::Percent,
                ParameterType::Percent,
            ],
            &[
                "Adjust zoom to ",
                " (1.0==max height, 0.0==in the ground) ",
                " ease-in ",
                " ease-out.",
            ],
        ),
    ),
    // 27: CAMERA_MOD_SET_FINAL_PITCH
    (
        27,
        Definition::new(
            "Camera_/Move/Modify/Set Final pitch for camera movement.",
            &[
                ParameterType::Real,
                ParameterType::Percent,
                ParameterType::Percent,
            ],
            &[
                "Adjust pitch to ",
                " (1.0==default, 0.0==toward horizon, >1 = toward ground) ",
                " ease-in ",
                " ease-out.",
            ],
        ),
    ),
    // 28: CAMERA_MOD_FREEZE_ANGLE
    (
        28,
        Definition::new(
            "Camera_/Move/Modify/ Freeze camera angle during the camera movement.",
            &[],
            &["Freeze camera angle during the camera movement."],
        ),
    ),
    // 29: CAMERA_MOD_SET_FINAL_SPEED_MULTIPLIER
    (
        29,
        Definition::new(
            "{Compatibility}_/Camera/Modify/Final visual game time for camera movement.",
            &[ParameterType::Int],
            &[
                "Adjust game time to",
                " times normal (1=normal, 2 = twice as fast, ...).",
            ],
        ),
    ),
    // 30: CAMERA_MOD_SET_ROLLING_AVERAGE
    (
        30,
        Definition::new(
            "Camera_/Move/Modify/ Number of frames to average movements.",
            &[ParameterType::Int],
            &[
                "Average position and angle changes over",
                " frames. (1=no smoothing, 5 = very smooth)",
            ],
        ),
    ),
    // 31: CAMERA_MOD_FINAL_LOOK_TOWARD
    (
        31,
        Definition::new(
            "{Compatibility}_/Camera/Modify/Move/ Final camera look toward point.",
            &[ParameterType::Waypoint],
            &["Look toward", " at the end of the camera movement."],
        ),
    ),
    // 32: CAMERA_MOD_LOOK_TOWARD
    (
        32,
        Definition::new(
            "Camera_/Modify/Move/Camera look toward point while moving.",
            &[ParameterType::Waypoint],
            &["Look toward", " during the camera movement."],
        ),
    ),
    // 35: MOVE_CAMERA_TO_SELECTION
    (
        35,
        Definition::new(
            "Camera_/Move/Modify/ End movement at selected unit.",
            &[],
            &["End movement at selected unit."],
        ),
    ),
    // 68: CAMERA_MOVE_HOME
    (
        68,
        Definition::new(
            "Camera_/Move/Move the camera to the home position.",
            &[],
            &["The camera moves to the home base."],
        ),
    ),
    // 80: MOVIE_PLAY_FULLSCREEN
    (
        80,
        Definition::new(
            "Multimedia_/Movie/Play a movie in fullscreen mode.",
            &[ParameterType::Movie],
            &[" ", " plays fullscreen."],
        ),
    ),
    // 81: MOVIE_PLAY_RADAR
    (
        81,
        Definition::new(
            "Multimedia_/Movie/Play a movie in the radar.",
            &[ParameterType::Movie],
            &[" ", " plays in the radar window."],
        ),
    ),
    // 82: SOUND_PLAY_NAMED
    (
        82,
        Definition::new(
            "Multimedia_/Sound Effects/Play a sound as though coming from a specific unit.",
            &[ParameterType::TextString, ParameterType::Unit],
            &[" ", " plays as though coming from "],
        ),
    ),
    // 83: SPEECH_PLAY
    (
        83,
        Definition::new(
            "Multimedia_/Sound Effects/Play a speech file.",
            &[ParameterType::Dialog, ParameterType::Boolean],
            &[
                " ",
                " plays, allowing overlap ",
                " (true to allow, false to disallow).",
            ],
        ),
    ),
    // 97: SOUND_AMBIENT_PAUSE
    (
        97,
        Definition::new(
            "Multimedia_/SoundEffects/Pause the ambient sounds.",
            &[],
            &["Pause the ambient sounds."],
        ),
    ),
    // 98: SOUND_AMBIENT_RESUME
    (
        98,
        Definition::new(
            "Multimedia_/SoundEffects/Resume the ambient sounds.",
            &[],
            &["Resume the ambient sounds."],
        ),
    ),
    // 99: MUSIC_SET_TRACK
    (
        99,
        Definition::new(
            "Multimedia_/Music/Play a music track.",
            &[
                ParameterType::Music,
                ParameterType::Boolean,
                ParameterType::Boolean,
            ],
            &["Play ", " using fadeout (", ") and fadein (", ")."],
        ),
    ),
    // 114: SETUP_CAMERA
    (
        114,
        Definition::new(
            "Camera_/Adjust/Set up the camera.",
            &[
                ParameterType::Waypoint,
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Waypoint,
            ],
            &[
                "Position camera at ",
                ", zoom = ",
                "(0.0 to 1.0), pitch = ",
                "(1.0==default), looking towards ",
                ".",
            ],
        ),
    ),
    // 115: CAMERA_LETTERBOX_BEGIN
    (
        115,
        Definition::new(
            "Camera_/Letterbox/Start letterbox mode.",
            &[],
            &["Start letterbox mode (hide UI, add border)."],
        ),
    ),
    // 116: CAMERA_LETTERBOX_END
    (
        116,
        Definition::new(
            "Camera_/ End letterbox mode.",
            &[],
            &["End letterbox mode (show UI, remove border)."],
        ),
    ),
    // 117: ZOOM_CAMERA
    (
        117,
        Definition::new(
            "Camera_/Adjust/Change the camera zoom.",
            &[
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Real,
            ],
            &[
                "Change camera zoom to ",
                " in ",
                " seconds, ease-in ",
                " seconds, ease-out ",
                " seconds.",
            ],
        ),
    ),
    // 118: PITCH_CAMERA
    (
        118,
        Definition::new(
            "Camera_/Adjust/Change the camera pitch.",
            &[
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Real,
            ],
            &[
                "Change camera pitch to ",
                " in ",
                " seconds, ease-in ",
                " seconds, ease-out ",
                " seconds.",
            ],
        ),
    ),
    // 119: CAMERA_FOLLOW_NAMED
    (
        119,
        Definition::new(
            "Camera_/Move/Follow a specific unit.",
            &[ParameterType::Unit, ParameterType::Boolean],
            &[
                "Have the camera follow ",
                ".  Snap camera to object is ",
                ".",
            ],
        ),
    ),
    // 120: OVERSIZE_TERRAIN
    (
        120,
        Definition::new(
            "Camera_/Terrain/Oversize the terrain.",
            &[ParameterType::Int],
            &[
                "Oversize the terrain ",
                " tiles on each side [0 = reset to normal].",
            ],
        ),
    ),
    // 121: CAMERA_FADE_ADD
    (
        121,
        Definition::new(
            "Camera_/Fade Effects/Fade using an add blend to white.",
            &[
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Int,
                ParameterType::Int,
                ParameterType::Int,
            ],
            &[
                "Fade (0-1) from ",
                " to ",
                " adding toward white. Take ",
                " frames to increase, hold for ",
                " fames, and decrease ",
                " frames.",
            ],
        ),
    ),
    // 122: CAMERA_FADE_SUBTRACT
    (
        122,
        Definition::new(
            "Camera_/Fade Effects/Fade using a subtractive blend to black.",
            &[
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Int,
                ParameterType::Int,
                ParameterType::Int,
            ],
            &[
                "Fade (0-1) from ",
                " to ",
                " subtracting toward black. Take ",
                " frames to increase, hold for ",
                " fames, and decrease ",
                " frames.",
            ],
        ),
    ),
    // 123: CAMERA_FADE_SATURATE
    (
        123,
        Definition::new(
            "Camera_/Fade Effects/Fade using a saturate blend.",
            &[
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Int,
                ParameterType::Int,
                ParameterType::Int,
            ],
            &[
                "Fade (0.5-1) from ",
                " to ",
                " increasing saturation. Take ",
                " frames to increase, hold for ",
                " fames, and decrease ",
                " frames.",
            ],
        ),
    ),
    // 124: CAMERA_FADE_MULTIPLY
    (
        124,
        Definition::new(
            "Camera_/Fade Effects/Fade using a multiply blend to black.",
            &[
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Int,
                ParameterType::Int,
                ParameterType::Int,
            ],
            &[
                "Fade (1-0) from ",
                " to ",
                " multiplying toward black. Take ",
                " frames to increase, hold for ",
                " fames, and decrease ",
                " frames.",
            ],
        ),
    ),
    // 125: CAMERA_BW_MODE_BEGIN
    (
        125,
        Definition::new(
            "Camera_/Fade Effects/Start black & white mode.",
            &[ParameterType::Int],
            &["Frames to fade into black & white mode = "],
        ),
    ),
    // 126: CAMERA_BW_MODE_END
    // C++ leaves parameter 0 indeterminate; ScriptActions.cpp reads Int.
    (
        126,
        Definition::new(
            "Camera_/Fade Effects/End black & white mode.",
            &[ParameterType::Int],
            &["Frames to fade into color mode = "],
        ),
    ),
    // 127: DRAW_SKYBOX_BEGIN
    (
        127,
        Definition::new(
            "Camera_/Skybox/Start skybox mode.",
            &[],
            &["Start skybox mode (draw sky background)."],
        ),
    ),
    // 128: DRAW_SKYBOX_END
    (
        128,
        Definition::new(
            "Camera_/Skybox/End skybox mode.",
            &[],
            &["End skybox mode (draw black background)."],
        ),
    ),
    // 132: CAMERA_STOP_FOLLOW
    (
        132,
        Definition::new(
            "Camera_/Move/Stop following any units.",
            &[],
            &["Stop following any units."],
        ),
    ),
    // 133: CAMERA_MOTION_BLUR
    (
        133,
        Definition::new(
            "Camera_/Fade Effects/Motion blur zoom.",
            &[ParameterType::Boolean, ParameterType::Boolean],
            &[
                "Blur zoom, zoom in = ",
                " (true=zoom in, false = zoom out), saturate colors = ",
            ],
        ),
    ),
    // 134: CAMERA_MOTION_BLUR_JUMP
    (
        134,
        Definition::new(
            "Camera_/Fade Effects/Motion blur zoom with jump cut.",
            &[ParameterType::Waypoint, ParameterType::Boolean],
            &[
                "Blur zoom, zoom in at current location, zoom out at ",
                ", saturate colors = ",
            ],
        ),
    ),
    // 135: CAMERA_MOTION_BLUR_FOLLOW
    // C++ leaves parameter 0 indeterminate; ScriptActions.cpp reads Int.
    (
        135,
        Definition::new(
            "Camera_/Fade Effects/Start motion blur as the camera moves.",
            &[ParameterType::Int],
            &[
                "Start motion blur as the camera moves, amount= ",
                " (start with 30 and adjust up or down). ",
            ],
        ),
    ),
    // 136: CAMERA_MOTION_BLUR_END_FOLLOW
    (
        136,
        Definition::new(
            "Camera_/Fade Effects/End motion blur as the camera moves.",
            &[],
            &["End motion blur as the camera moves."],
        ),
    ),
    // 140: CAMERA_SET_AUDIBLE_DISTANCE
    (
        140,
        Definition::new(
            "Camera_/Sounds/Set the audible distance for camera-up shots.",
            &[ParameterType::Real],
            &["Set the audible range during camera-up shots to ", ""],
        ),
    ),
    // 144: MUSIC_SET_VOLUME
    (
        144,
        Definition::new(
            "Multimedia_/ Set the current music volume.",
            &[ParameterType::Real],
            &["Set the desired music volume to ", "%. (0-100)"],
        ),
    ),
    // 171: CAMERA_TETHER_NAMED
    (
        171,
        Definition::new(
            "Camera_/ Tether camera to a specific unit.",
            &[
                ParameterType::Unit,
                ParameterType::Boolean,
                ParameterType::Real,
            ],
            &[
                "Have the camera tethered to ",
                ".  Snap camera to object is ",
                ".  Amount of play is ",
                ".",
            ],
        ),
    ),
    // 172: CAMERA_STOP_TETHER_NAMED
    (
        172,
        Definition::new(
            "Camera_/ Stop tether to any units.",
            &[],
            &["Stop tether to any units."],
        ),
    ),
    // 173: CAMERA_SET_DEFAULT
    (
        173,
        Definition::new(
            "Camera_/ Set default camera.",
            &[
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Real,
            ],
            &[
                "Camera Pitch = ",
                "(0.0==default), angle = ",
                "(0.0 is N, 90.0 is W, etc), height = ",
                "(1.0==default).",
            ],
        ),
    ),
    // 181: CAMERA_LOOK_TOWARD_OBJECT
    (
        181,
        Definition::new(
            "Camera (R)_/ Rotate toward unit.",
            &[
                ParameterType::Unit,
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Real,
            ],
            &[
                "Rotate toward ",
                ", taking ",
                " seconds and holding ",
                " seconds, ease-in ",
                " seconds, ease-out ",
                " seconds.",
            ],
        ),
    ),
    // 206: CAMERA_LOOK_TOWARD_WAYPOINT
    (
        206,
        Definition::new(
            "Camera (R)_/ Rotate to look at a waypoint.",
            &[
                ParameterType::Waypoint,
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Boolean,
            ],
            &[
                "Rotate to look at ",
                ", taking ",
                " seconds, ease-in ",
                " seconds, ease-out ",
                " seconds, reverse rotation ",
                ".",
            ],
        ),
    ),
    // 210: SCREEN_SHAKE
    (
        210,
        Definition::new(
            "Camera_/ Shake Screen.",
            &[ParameterType::ShakeIntensity],
            &["The screen will shake with "],
        ),
    ),
    // 217: SOUND_DISABLE_TYPE
    (
        217,
        Definition::new(
            "Multimedia_/ Sound Events -- disable type.",
            &[ParameterType::Sound],
            &[" ", " is disabled."],
        ),
    ),
    // 218: SOUND_ENABLE_TYPE
    (
        218,
        Definition::new(
            "Multimedia_/ Sound Events -- enable type.",
            &[ParameterType::Sound],
            &[" ", " is enabled."],
        ),
    ),
    // 219: SOUND_ENABLE_ALL
    (
        219,
        Definition::new(
            "Multimedia_/ Sound Events -- enable all.",
            &[],
            &["Enable all sound events."],
        ),
    ),
    // 220: AUDIO_OVERRIDE_VOLUME_TYPE
    (
        220,
        Definition::new(
            "Multimedia_/ Sound Events -- override volume -- type.",
            &[ParameterType::Sound, ParameterType::Real],
            &[" ", " play at ", "% of full volume."],
        ),
    ),
    // 221: AUDIO_RESTORE_VOLUME_TYPE
    (
        221,
        Definition::new(
            "Multimedia_/ Sound Events -- restore volume -- type.",
            &[ParameterType::Sound],
            &[" ", " play at normal volume.", ""],
        ),
    ),
    // 222: AUDIO_RESTORE_VOLUME_ALL_TYPE
    (
        222,
        Definition::new(
            "Multimedia_/ Sound Events -- restore volume -- all.",
            &[],
            &["All sound events play at normal volume."],
        ),
    ),
    // 315: SOUND_SET_VOLUME
    (
        315,
        Definition::new(
            "Multimedia_/ Set the current sound volume.",
            &[ParameterType::Real],
            &["Set the desired sound volume to ", "%. (0-100)"],
        ),
    ),
    // 316: SPEECH_SET_VOLUME
    (
        316,
        Definition::new(
            "Multimedia_/ Set the current speech volume.",
            &[ParameterType::Real],
            &["Set the desired speech volume to ", "%. (0-100)"],
        ),
    ),
    // 320: SOUND_REMOVE_ALL_DISABLED
    (
        320,
        Definition::new(
            "Multimedia_/ Sound Events -- remove all disabled.",
            &[],
            &["Remove all disabled sound events."],
        ),
    ),
    // 321: SOUND_REMOVE_TYPE
    (
        321,
        Definition::new(
            "Multimedia_/ Sound Events -- remove type.",
            &[ParameterType::Sound],
            &[" ", " is removed."],
        ),
    ),
    // 330: CAMERA_ENABLE_SLAVE_MODE
    (
        330,
        Definition::new(
            "Camera_/Enable 3DSMax Camera Animation Playback mode.",
            &[ParameterType::TextString, ParameterType::TextString],
            &[
                "Enable 3DSMax Camera playback of animation with thing name ",
                " containing bone name ",
            ],
        ),
    ),
    // 331: CAMERA_DISABLE_SLAVE_MODE
    (
        331,
        Definition::new(
            "Camera_/Disable 3DSMax Camera Animation Playback mode.",
            &[],
            &["Disable camera playback mode."],
        ),
    ),
    // 332: CAMERA_ADD_SHAKER_AT
    (
        332,
        Definition::new(
            "Camera_/Add Camera Shaker Effect at.",
            &[
                ParameterType::Waypoint,
                ParameterType::Real,
                ParameterType::Real,
                ParameterType::Real,
            ],
            &[
                "Add Camera Shaker Effect at waypoint ",
                " with Amplitude ",
                " Duration (seconds) ",
                " Radius.",
            ],
        ),
    ),
    // 335: ENABLE_OBJECT_SOUND
    (
        335,
        Definition::new(
            "Multimedia_/Sound Effect/Enable object's ambient sound",
            &[ParameterType::Unit],
            &["Enable (or trigger) ", "'s ambient sound."],
        ),
    ),
    // 336: DISABLE_OBJECT_SOUND
    (
        336,
        Definition::new(
            "Multimedia_/Sound Effect/Disable object's ambient sound",
            &[ParameterType::Unit],
            &["Disable ", "'s ambient sound."],
        ),
    ),
];
