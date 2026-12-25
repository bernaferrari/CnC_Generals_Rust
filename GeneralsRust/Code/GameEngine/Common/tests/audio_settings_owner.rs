//! Audio settings and Options preferences belong to their receiving instance.
use game_engine::common::{
    audio::game_audio::{AudioManager, get_global_audio_manager},
    ini::{
        INI,
        ini_audio_settings::{AudioSettings, get_audio_settings},
    },
    user_preferences::UserPreferences,
};
use generals_game_domain::audio::AudioAffect;

fn admit(settings: &mut AudioSettings, prefs: &UserPreferences, root: &str) {
    let source = format!(
        r#"
AudioSettings
 AudioRoot = {root}
 Relative2DVolume = -20
 DefaultSoundVolume = 80
 Default3DSoundVolume = 70
 DefaultSpeechVolume = 60
 DefaultMusicVolume = 50
End
AudioEvent Unrelated
 Sounds = NotAdmitted
End
"#
    );
    INI::new()
        .with_inline_source(&source, |ini| {
            ini.parse_current_file_into_audio_settings(settings, prefs)
        })
        .unwrap();
}

