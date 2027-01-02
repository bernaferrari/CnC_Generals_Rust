//! The credits roll and its soundtrack (CreditsMenu.cpp).
use crate::credits::CreditsManager;
use crate::gui::ui_effects::UiEffects;

// Keep the original file untouched, including localized text, columns,
 // colors, spacing and scroll timing. Restore the parser’s initial style.
fn with_port_credit(source: &str) -> String {
    let mut lines = source.lines();
    let mut result = String::with_capacity(source.len() + 200);
    for line in lines.by_ref() {
        result.push_str(line);
        result.push('\n');
        if line.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("Credits") {
            result.push_str(concat!(
                "Style = MINORTITLE\nText = \"Rewritten in Rust in 2026 by\"\n",
                "Style = TITLE\nText = \"Bernardo Ferrari\"\nBlank\nBlank\n",
                "Text = \"Original Game Credits\"\nBlank\nStyle = NORMAL\n"
            ));
            for entry in lines {
                result.push_str(entry);
                result.push('\n');
            }
            break;
        }
    }
    result
}

pub(crate) fn load_roll(effects: &mut UiEffects<'_>) -> CreditsManager {
    const PATH: &str = "Data/INI/Credits.ini";
    let mut credits = CreditsManager::new();
    let loaded = effects.with_manager(|manager, _| {
        let source = manager.read_ui_definition(PATH)?.or_else(|| std::fs::read_to_string(PATH).ok());
        if let Some(content) = source {
            credits.load_content(&with_port_credit(&content), |key| manager.fetch_game_text(key));
        } else if let Err(err) = credits.load_from_path(PATH) {
            credits.load_content(&with_port_credit("Credits\nEnd"), str::to_owned);
            return Err(err);
        }
        Ok::<_, String>(())
    });
    if let Err(error) = loaded {
        log::warn!("credits load failed: {error}");
    }
    credits.init();
    credits
}

pub fn open_roll(effects: &mut UiEffects<'_>) -> CreditsManager {
    // The native roll is opaque. Tearing down the background here would send
    // Menu -> Loading -> Menu and discard this roll as it starts.
    let roll = load_roll(effects);
    start_credits_music(effects);
    roll
}

pub fn close_roll(effects: &mut UiEffects<'_>) {
    stop_credits_music(effects);
}

#[test]
fn port_credit_precedes_untouched_retail_lines() {
    let original = "ScrollRate = 2\nStyle = COLUMN\nText = CREDITS:Team\nText = Name\nEnd\n";
    let text = with_port_credit(&format!("; data\n Credits ; staff\n{original}"));
    assert!(text.ends_with(original));
    assert!(text.find("Rewritten in Rust in 2026 by").unwrap() < text.find("Bernardo Ferrari").unwrap());
    assert!(text.find("Bernardo Ferrari").unwrap() < text.find("Original Game Credits").unwrap());
    assert!(text.find("Original Game Credits").unwrap() < text.find("CREDITS:Team").unwrap());
}

/// C++ CreditsMenuInit: `removeAudioEvent(AHSV_StopTheMusicFade)`, then the
/// fading "Credits" track, in this client's menu audio service.
pub(crate) fn start_credits_music(effects: &mut UiEffects<'_>) {
    if effects.has_menu_audio() {
        effects.stop_the_music_fade();
        effects.play_fading_menu_audio("Credits");
    }
}
/// C++ CreditsMenuShutdown: `removeAudioEvent(AHSV_StopTheMusicFade)`.
pub(crate) fn stop_credits_music(effects: &mut UiEffects<'_>) {
    if effects.has_menu_audio() {
        effects.stop_the_music_fade();
    }
}

#[cfg(test)]
mod credits_music_tests {
    use super::*;
    use crate::gui::menu_audio::{MenuAudioEffects, MenuAudioHandle, MenuAudioStop};

    #[derive(Default)]
    struct Recorder(Vec<String>);
    impl MenuAudioEffects for Recorder {
        fn is_bound(&self) -> bool {
            true
        }
        fn play(&mut self, name: &str) -> Option<MenuAudioHandle> {
            self.0.push(format!("play {name}"));
            None
        }
        fn play_fading(&mut self, name: &str) -> Option<MenuAudioHandle> {
            self.0.push(format!("fade-in {name}"));
            None
        }
        fn stop(&mut self, _: MenuAudioHandle) -> MenuAudioStop {
            MenuAudioStop::NotOwned
        }
        fn pump(&mut self) {}
        fn stop_the_music_fade(&mut self) {
            self.0.push("stop-music-fade".into());
        }
        fn set_system_volume(&mut self, _: f32, _: generals_game_domain::audio::AudioAffect) {}
    }

    #[test]
    fn credits_music_without_a_client_audio_service_plays_nowhere() {
        crate::test_support::ensure_ambient_host();
        let mut messages = Vec::new();
        let mut effects = UiEffects::new(&mut messages);
        start_credits_music(&mut effects);
        stop_credits_music(&mut effects);
    }
}
