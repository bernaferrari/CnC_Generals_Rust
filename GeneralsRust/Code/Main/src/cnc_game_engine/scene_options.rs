//! Presentation preferences. Keep the game camera and input in window points.
use game_engine::common::user_preferences::UserPreferences;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SceneOptions {
    pub quality: i32,
    pub grass: bool,
    pub particles: i32,
    pub aa: i32,
    pub occlusion: i32,
    pub bloom: i32,
    scale: i32,
}

impl SceneOptions {
    fn from_values(quality: i32, read: impl Fn(&str) -> i32) -> Self {
        let quality = match quality {
            0 | 2 => quality,
            _ => 1,
        };
        let level = |key, max| {
            let value = read(key);
            if (0..=max).contains(&value) {
                value
            } else {
                -1
            }
        };
        let grass = match level("SceneGrass", 1) {
            -1 => quality != 0,
            value => value == 1,
        };
        let particles = match level("ParticleEffects", 2) {
            -1 if quality == 0 => 1,
            -1 => 2,
            value => value,
        };
        Self {
            quality,
            grass,
            particles,
            aa: level("SceneAA", 2),
            occlusion: level("SceneOcclusion", 3),
            bloom: level("SceneBloom", 3),
            scale: read("SceneScale"),
        }
    }

    fn saved(prefs: &UserPreferences) -> Self {
        // Classic options use the authored detail labels. A custom profile may
        // also contain independent overrides written by the native host.
        // Without a choice the recommended detail of this machine counts.
        let current = game_engine::common::game_lod::get_static_lod();
        let quality = match prefs.get_string("StaticGameLOD").or(Some(&current)) {
            Some(lod) if lod.eq_ignore_ascii_case("low") => 0,
            Some(lod) if lod.eq_ignore_ascii_case("medium") => 1,
            Some(lod) if lod.eq_ignore_ascii_case("high") => 2,
            _ => prefs.get_int_or("SceneQuality", 1),
        };
        Self::from_values(quality, |key| prefs.get_int_or(key, -1))
    }

    #[cfg(any(gpui_menu_native, test))]
    pub(super) fn surface(self, size: (u32, u32), portable: bool) -> (u32, u32) {
        let short = size.0.min(size.1);
        let percent = match self.scale {
            70 | 75 | 85 | 100 => self.scale as u32,
            _ if self.quality == 0 => 75,
            _ if self.quality == 1 && short >= 1440 => 85,
            _ => 100,
        };
        // Keep low resolution windows legible. Cap automatic portable transfers
        // at 1080p on the short axis. An explicit percentage always wins.
        let mut target = ((short * percent + 50) / 100).max(720).min(short);
        if portable && !matches!(self.scale, 70 | 75 | 85 | 100) && self.quality < 2 {
            target = target.min(1080);
        }
        let scaled = |axis: u32| {
            let denom = u64::from(short.max(1));
            ((u64::from(axis) * u64::from(target) + denom / 2) / denom).max(1) as u32
        };
        (scaled(size.0), scaled(size.1))
    }
}

impl super::CnCGameEngine {
    pub(super) fn scene_options(&self) -> SceneOptions {
        #[cfg(gpui_menu_native)]
        if let Some(host) = self.application.gpui_menu.as_ref().filter(|host| host.in_process_mode) {
            return SceneOptions::from_values(host.play_value("SceneQuality"), |key| {
                host.play_value(key)
            });
        }
        SceneOptions::saved(self.control.ui_manager.options_preferences())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_tiers_obey_classic_detail_and_individual_overrides() {
        let mut p = UserPreferences::new();
        let balanced = SceneOptions::saved(&p);
        assert!(balanced.grass);
        assert_eq!(balanced.surface((3840, 2160), false), (3264, 1836));
        assert_eq!(balanced.surface((3840, 2160), true), (1920, 1080));
        p.set_string("StaticGameLOD", "Low".into());
        let light = SceneOptions::saved(&p);
        assert!(!light.grass);
        assert_eq!(light.particles, 1);
        assert_eq!(light.surface((1920, 1080), false), (1440, 810));
        assert_eq!(light.surface((800, 600), false), (800, 600));
        p.set_int("SceneGrass", 1);
        p.set_int("SceneScale", 42);
        assert_eq!(
            SceneOptions::saved(&p).surface((3840, 2160), true),
            (1920, 1080)
        );
        p.set_int("SceneScale", 100);
        p.set_int("SceneAA", 42);
        let custom = SceneOptions::saved(&p);
        assert!(custom.grass);
        assert_eq!(custom.aa, -1);
        assert_eq!(custom.surface((3840, 2160), true), (3840, 2160));
        p.set_string("StaticGameLOD", "High".into());
        assert_eq!(SceneOptions::saved(&p).quality, 2);
    }
}
