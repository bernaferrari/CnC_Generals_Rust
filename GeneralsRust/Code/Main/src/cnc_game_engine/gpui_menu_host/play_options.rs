//! In-process options. Only Accept publishes a draft to the profile.
use super::{
    CAMERA_STYLE, GpuiMenuHost, MenuChoice, MenuChoices, MenuControl, OptionsArea, OptionsRow,
    OptionsSection, RENDER_LIMIT,
};
use crate::gpui_menu::options_style::BuildShortcuts;
use game_engine::common::user_preferences::UserPreferences;

use game_client::gui::control_bar::control_bar::NativeHudPosition;

impl GpuiMenuHost {
    pub(in crate::cnc_game_engine) fn cycle_build_grid(&mut self) {
        let index = match self.play.value("ModernBuildGrid") { 0 => 2, 2 => 1, _ => 0 };
        self.play.select("ModernBuildGrid", index);
        self.draft.select("ModernBuildGrid", index);
    }
}

impl super::super::CnCGameEngine {
    pub(in crate::cnc_game_engine) fn sync_hud_position(&mut self) {
        if !self.control.control_bar.native_hud() || !matches!(self.transition.current_state,
            super::super::GameState::InGame | super::super::GameState::Paused) {
            return;
        }
        let position = if self.presentation_or_boot_in_replay_game() {
            NativeHudPosition::Bottom
        } else {
            match self.application.gpui_menu.as_ref().map(|host| host.play_value("HudPosition")) {
                Some(1) => NativeHudPosition::Right,
                Some(2) => NativeHudPosition::Left,
                _ => NativeHudPosition::Bottom,
            }
        };
        self.control.control_bar.set_native_position(position);
        self.control.control_bar.sync_native_viewport(self.game_logic.displayed_camera_mut());
    }

    pub(in crate::cnc_game_engine) fn side_hud(&self) -> bool {
        self.control.control_bar.native_side()
    }

    pub(in crate::cnc_game_engine) fn left_hud(&self) -> bool {
        self.control.control_bar.native_left()
    }
}

const PLAY_PREFIX: &str = "GPUI:Play:";

// Saved names predate the accessibility page. Only the input scheme should
// depend on the camera mode, even for profiles written by older builds.
pub(in crate::cnc_game_engine) fn independent_of_camera(key: &str) -> bool {
    matches!(key, "ModernText" | "ModernContrast" | "ModernCaptions" | "ModernHealth"
        | "ModernMotion" | "ModernShake" | "ModernCursor")
}

impl GpuiMenuHost {
    /// Pace accepted replies on wall time so fast-forward and high refresh
    /// rates cannot make them chatter. Suppressed clicks never extend the gap.
    pub(in crate::cnc_game_engine) fn allow_unit_response(
        &mut self,
        epoch: u64,
        event: &str,
        now: std::time::Instant,
    ) -> bool {
        let seconds = self.play.value("UnitChatter") as u64;
        if seconds == 0 || !self.in_process_mode {
            self.last_response = None;
            return true;
        }
        if let Some((world, last, line)) = &self.last_response
            && *world == epoch
        {
            let repeat = if line.eq_ignore_ascii_case(event) { 2 } else { 1 };
            if now.saturating_duration_since(*last).as_secs() < seconds * repeat {
                return false;
            }
        }
        self.last_response = Some((epoch, now, event.to_owned()));
        true
    }

    pub(in crate::cnc_game_engine) fn planning_key(&self) -> char {
        self.play.assigned(b'p')
    }

    pub(in crate::cnc_game_engine) fn active_build_shortcuts(&self) -> BuildShortcuts {
        self.play.build_shortcuts()
    }

    /// Apply a GPUI-only choice to this host's draft. The separate menu
    /// window exposes the renderer cap but has no in-match control settings.
    pub(super) fn select_option(
        &mut self,
        name: &str,
        index: usize,
        pending_rate: &mut u32,
    ) -> bool {
        if name == RENDER_LIMIT {
            let Some(&rate) = super::super::render_limit::RATES.get(index) else {
                return false;
            };
            *pending_rate = rate;
            return true;
        }
        if !self.in_process_mode {
            return false;
        }
        if name == CAMERA_STYLE {
            let Some(&modern) = [true, false].get(index) else {
                return false;
            };
            self.pending_modern_camera = modern;
            return true;
        }
        let Some(key) = name.strip_prefix(PLAY_PREFIX) else {
            return false;
        };
        // A change of control style or key layout can hide subsequent
        // requests already queued by the previous frame.
        if key == "HudPosition" && !self.hud_enabled
            || !self.pending_modern_camera && !independent_of_camera(key) && (key.starts_with("Modern") || key.starts_with("Letter"))
            || key.starts_with("Letter") && self.draft.value("ModernKeys") != 0
        {
            return false;
        }
        self.draft.select(key, index)
    }
}

#[derive(Clone, Copy)]
struct Choice {
    key: &'static str,
    title: &'static str,
    values: &'static [i32],
    labels: &'static [&'static str],
}
const SPEED: &[i32] = &[100, 50, 75, 125, 150, 200];
const PERCENT: &[&str] = &["100%", "50%", "75%", "125%", "150%", "200%"];
const SETTINGS: &[Choice] = &[
    Choice {
        key: "SceneQuality",
        title: "World detail",
        values: &[1, 0, 2],
        labels: &["Balanced", "Light", "High"],
    },
    Choice {
        key: "SceneScale",
        title: "World resolution",
        values: &[0, 70, 75, 85, 100],
        labels: &["Automatic", "70%", "75%", "85%", "Native"],
    },
    Choice {
        key: "ParticleEffects",
        title: "Particle effects",
        values: &[-1, 2, 1, 0],
        labels: &["Preset", "Enhanced", "Gentle", "Original"],
    },
    Choice {
        key: "SceneGrass",
        title: "3D grass",
        values: &[-1, 1, 0],
        labels: &["Preset", "On", "Off"],
    },
    Choice {
        key: "SceneAA",
        title: "Anti-aliasing",
        values: &[-1, 0, 1, 2],
        labels: &["Preset", "Off", "FXAA", "Temporal"],
    },
    Choice {
        key: "SceneOcclusion",
        title: "Ambient occlusion",
        values: &[-1, 0, 1, 2, 3],
        labels: &["Preset", "Off", "Low", "Medium", "High"],
    },
    Choice {
        key: "SceneBloom",
        title: "Bloom",
        values: &[-1, 0, 1, 2, 3],
        labels: &["Preset", "Off", "Low", "Medium", "High"],
    },
    Choice {
        key: "HudPosition",
        title: "HUD position",
        values: &[0, 1, 2],
        labels: &["Bottom", "Right", "Left"],
    },
    Choice {
        key: "UnitChatter",
        title: "Unit chatter",
        values: &[3, 8, 0],
        labels: &["Balanced", "Quiet", "Classic"],
    },
    Choice {
        key: "BattleMix",
        title: "Battle mix",
        values: &[0, 1, 2],
        labels: &["Original", "Balanced", "Night"],
    },
    Choice {
        key: "AutosaveMinutes",
        title: "Autosave interval",
        values: &[0, 1, 5, 10, 15, 20, 30, 60],
        labels: &[
            "Off",
            "1 minute",
            "5 minutes",
            "10 minutes",
            "15 minutes",
            "20 minutes",
            "30 minutes",
            "60 minutes",
        ],
    },
    Choice {
        key: "AutosaveSlots",
        title: "Autosaves to keep",
        values: &[3, 1, 2, 4, 5, 6, 7, 8, 9, 10],
        labels: &["3", "1", "2", "4", "5", "6", "7", "8", "9", "10"],
    },
    Choice {
        key: "ModernAttackMove",
        title: "Default ground order",
        values: &[0, 1],
        labels: &["Move", "Attack-move"],
    },
    Choice {
        key: "ModernCursor",
        title: "Pointer highlight",
        values: &[0, 1, 2],
        labels: &["Off", "Ring", "Large ring"],
    },
    Choice {
        key: "ModernCaptions",
        title: "Cinematic captions",
        values: &[0, 1, 2],
        labels: &["Original", "High contrast", "Large high contrast"],
    },
    Choice {
        key: "ModernSpeed",
        title: "Single-player speed",
        values: &[100, 50, 75, 125, 150, 200],
        labels: PERCENT,
    },
    Choice {
        key: "ModernPlanning",
        title: "Tactical pause",
        values: &[0, 1],
        labels: &["Off", "Allow orders while paused"],
    },
    Choice {
        key: "ModernDamage",
        title: "Offscreen damage alerts",
        values: &[1, 2, 0],
        labels: &["Radar preview", "Arrow only", "Off"],
    },
    Choice {
        key: "ModernHealth",
        title: "Health bars",
        values: &[0, 1, 2, 3],
        labels: &[
            "Selection and hover",
            "Include damaged units",
            "Always",
            "Hover only",
        ],
    },
    Choice {
        key: "ModernText",
        title: "Battlefield text",
        values: &[0, 1, 2],
        labels: &["Standard", "Large", "Larger"],
    },
    Choice {
        key: "ModernContrast",
        title: "Team contrast",
        values: &[0, 1],
        labels: &["Player colors", "Blue and orange"],
    },
    Choice {
        key: "ModernMotion",
        title: "Motion effects",
        values: &[0, 1],
        labels: &["Full", "Reduced"],
    },
    Choice {
        key: "ModernShake",
        title: "Camera shake",
        values: &[100, 75, 50, 25, 0],
        labels: &["100%", "75%", "50%", "25%", "Off"],
    },
    Choice {
        key: "ModernEdges",
        title: "Fullscreen edge scrolling",
        values: &[0, 50, 100, 150, 200],
        labels: &["Off", "Slow", "Normal", "Fast", "Very fast"],
    },
    Choice {
        key: "ModernWheel",
        title: "Mouse wheel zoom",
        values: SPEED,
        labels: PERCENT,
    },
    Choice {
        key: "ModernTouch",
        title: "Trackpad pan and zoom",
        values: SPEED,
        labels: PERCENT,
    },
    Choice {
        key: "ModernBuildGrid",
        title: "Building grid",
        values: &[0, 1, 2],
        labels: &["Off", "Guides", "Snap"],
    },
    Choice {
        key: "ModernPlanReserve",
        title: "Blueprint cash reserve",
        values: &[0, 500, 1000, 2000, 5000],
        labels: &["Off", "$500", "$1,000", "$2,000", "$5,000"],
    },
    Choice {
        key: "ModernDoubleClick",
        title: "Double-click selection",
        values: &[0, 1, 2],
        labels: &["On screen", "Nearby", "Entire map"],
    },
    Choice {
        key: "ModernDrag",
        title: "Drag threshold",
        values: &[5, 3, 7, 10],
        labels: &["5 points", "3 points", "7 points", "10 points"],
    },
    Choice {
        key: "ModernTips",
        title: "Contextual tips",
        values: &[0, 1],
        labels: &["Off", "Once per session"],
    },
    Choice {
        key: "ModernKeys",
        title: "Keyboard layout",
        values: &[0, 1, 2],
        labels: &[
            "Classic shortcuts",
            "Grid · QWERTYU / ASDFGHJ",
            "WASD · swap with arrows",
        ],
    },
];
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PlayOptions {
    indices: [usize; SETTINGS.len()],
    letters: [u8; 26],
}
impl Default for PlayOptions {
    fn default() -> Self {
        Self {
            indices: std::array::from_fn(|index| {
                let choice = &SETTINGS[index];
                let default = match choice.key {
                    "AutosaveMinutes" => 5,
                    _ => return 0,
                };
                choice.values.iter().position(|v| *v == default).expect("registered default")
            }),
            letters: *b"abcdefghijklmnopqrstuvwxyz",
        }
    }
}
impl PlayOptions {
    pub(super) fn read(p: &UserPreferences) -> Self {
        let mut result = Self::default();
        for (i, s) in SETTINGS.iter().enumerate() {
            result.indices[i] = s
                .values
                .iter()
                .position(|v| Some(*v) == p.get_int(s.key))
                .unwrap_or(result.indices[i]);
        }
        if let Some(keys) = p.get_string("ModernLetterKeys") {
            let mut sorted = keys.as_bytes().to_vec();
            sorted.sort_unstable();
            if sorted == result.letters {
                result.letters.copy_from_slice(keys.as_bytes());
            }
        }
        result
    }
    pub(super) fn save(&self, p: &mut UserPreferences) {
        for (i, s) in SETTINGS.iter().enumerate() {
            p.set_int(s.key, s.values[self.indices[i]]);
        }
        p.set_string(
            "ModernLetterKeys",
            String::from_utf8_lossy(&self.letters).into_owned(),
        );
    }
    pub(super) fn value(&self, key: &str) -> i32 {
        let i = SETTINGS
            .iter()
            .position(|s| s.key == key)
            .expect("registered play option");
        SETTINGS[i].values[self.indices[i]]
    }
    pub(super) fn select(&mut self, key: &str, index: usize) -> bool {
        if let Some(i) = SETTINGS
            .iter()
            .position(|s| s.key == key && index < s.values.len())
        {
            self.indices[i] = index;
            return true;
        }
        if let Some(old) = key
            .strip_prefix("Letter")
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&i| i < 26 && index < 26)
            && let Some(other) = self.letters.iter().position(|&k| k == b'a' + index as u8)
        {
            self.letters.swap(old, other);
            return true;
        }
        false
    }
    // The incoming key map is inverted at dispatch. The displayed shortcut
    // is the physical letter assigned to the original command.
    fn assigned(&self, original: u8) -> char {
        let key = if self.value("ModernKeys") == 0 {
            self.letters[usize::from(original - b'a')]
        } else {
            original
        };
        char::from(key.to_ascii_uppercase())
    }

    pub(super) fn build_shortcuts(&self) -> BuildShortcuts {
        BuildShortcuts {
            copy: self.assigned(b'q'),
            rotate: self.assigned(b'r'),
            grid: self.value("ModernKeys") == 1,
            wasd: self.value("ModernKeys") == 2,
            pause: self.assigned(b'p'),
            planning: self.value("ModernPlanning") == 1,
            attack_move: self.value("ModernAttackMove") == 1,
        }
    }

    pub(super) fn mapped(&self, key: &str) -> Option<&'static str> {
        let [letter] = key.as_bytes() else {
            return None;
        };
        let i = self
            .letters
            .iter()
            .position(|b| b.eq_ignore_ascii_case(letter))?;
        "abcdefghijklmnopqrstuvwxyz".get(i..i + 1)
    }
    pub(super) fn project(
        &self,
        controls: &mut Vec<MenuControl>,
        sections: &mut Vec<OptionsSection>,
        modern: bool,
        native_hud: bool,
    ) {
        let mut row = |key: &str,
                       title: String,
                       labels: Vec<String>,
                       selected: usize,
                       hint: Option<String>| {
            let index = controls.len();
            let items = labels
                .into_iter()
                .map(|text| MenuChoice {
                    text,
                    enabled: true,
                    swatch_rgb: None,
                    icon_name: None,
                    icon: None,
                })
                .collect::<Vec<_>>();
            controls.push(MenuControl::Choices(MenuChoices {
                name: format!("{PLAY_PREFIX}{key}"),
                current_text: items[selected].text.clone(),
                selected: Some(selected),
                enabled: true,
                caption: None,
                items,
            }));
            OptionsRow {
                index,
                caption: Some(title),
                compact: true,
                hint,
            }
        };
        let mut rows = Vec::new();
        let mut accessibility = Vec::new();
        for (i, s) in SETTINGS.iter().enumerate() {
            if !modern && s.key.starts_with("Modern") && !independent_of_camera(s.key) {
                continue;
            }
            if matches!(s.key, "HudPosition" | "ModernBuildGrid" | "ModernPlanReserve") && !native_hud {
                continue;
            }
            if matches!(s.key, "SceneQuality" | "SceneScale" | "ParticleEffects" | "SceneGrass" | "SceneAA" | "SceneOcclusion" | "SceneBloom" | "HudPosition") {
                if let Some(display) = sections.iter_mut().find(|section| section.area == OptionsArea::Display) {
                    let hint = match (s.key, self.value(s.key)) {
                        ("SceneQuality", _) => "Sets defaults for the world, lighting and effects. Individual choices override this preset.",
                        ("SceneScale", _) => "Scale the 3D scene while keeping the native HUD sharp. Automatic follows world detail and window size.",
                        ("ParticleEffects", -1) => "Light uses gentler effects. Balanced and High use enhanced effects.",
                        ("SceneGrass", -1) => "Light keeps painted grass. Balanced adds nearby blades. High extends the meadow.",
                        ("SceneGrass", _) => "Turn off individual blades to save GPU time. Ground textures, tracks and scorch marks stay visible.",
                        ("SceneAA", -1) => "Light uses FXAA. Balanced and High use temporal smoothing.",
                        ("SceneAA", _) => "FXAA smooths one frame. Temporal combines frames to reduce shimmer in motion.",
                        ("SceneOcclusion", -1) => "Light skips ambient occlusion. Balanced and High add contact shading.",
                        ("SceneOcclusion", _) => "Darken corners and contact points using scene depth.",
                        ("SceneBloom", -1) => "Light skips bloom. Balanced and High add a soft glow to highlights.",
                        ("SceneBloom", _) => "Soften bright highlights using a smaller blur texture.",
                        ("HudPosition", _) => "Dock the radar and commands along the bottom or either side of the battlefield.",
                        (_, 0) => "Use the original images for smoke, fire, spray and ground effects.",
                        (_, 1) => "Keep the soft edges with less movement inside each effect.",
                        _ => "Animate smoke, flames, water and ground effects.",
                    };
                    let mut choice = row(s.key, s.title.into(),
                        s.labels.iter().map(|x| x.to_string()).collect(), self.indices[i], Some(hint.into()));
                    choice.compact = false;
                    display.rows.push(choice);
                }
                continue;
            }
            if matches!(s.key, "UnitChatter" | "BattleMix") {
                if let Some(audio) = sections.iter_mut().find(|section| section.area == OptionsArea::Audio) {
                    let hint = match (s.key, self.value(s.key)) {
                        ("BattleMix", 1) => "Soften nearby repeats and leave room for alerts.",
                        ("BattleMix", 2) => "Soften nearby repeats and reduce loud peaks for quieter play.",
                        ("BattleMix", _) => "Use the original balance for battlefield sounds.",
                        (_, 0) => "Units respond at the original frequency.",
                        (_, 8) => "At least 8 seconds between replies. Alerts are unchanged.",
                        _ => "At least 3 seconds between replies. Alerts are unchanged.",
                    };
                    let mut choice = row(s.key, s.title.into(),
                        s.labels.iter().map(|x| x.to_string()).collect(), self.indices[i], Some(hint.into()));
                    choice.compact = false;
                    audio.rows.push(choice);
                }
                continue;
            }
            let destination = if matches!(
                s.key,
                "ModernDamage"
                    | "ModernCursor"
                    | "ModernCaptions"
                    | "ModernHealth"
                    | "ModernText"
                    | "ModernContrast"
                    | "ModernMotion"
                    | "ModernShake"
            ) {
                &mut accessibility
            } else {
                &mut rows
            };
            destination.push(row(
                s.key,
                if s.key == "ModernPlanning" {
                    format!("{} · {}", s.title, self.assigned(b'p'))
                } else {
                    s.title.into()
                },
                s.labels.iter().map(|x| x.to_string()).collect(),
                self.indices[i],
                None,
            ));
        }
        sections.push(OptionsSection {
            area: OptionsArea::Play,
            heading: "GAMEPLAY".into(),
            rows,
        });
        if !accessibility.is_empty() {
            sections.push(OptionsSection {
                area: OptionsArea::Access,
                heading: "ACCESSIBILITY".into(),
                rows: accessibility,
            });
        }
        if modern && self.value("ModernKeys") == 0 {
            let mut bindings = [0; 26];
            for (original, &assigned) in self.letters.iter().enumerate() {
                bindings[usize::from(assigned - b'a')] = original;
            }
            let rows = self
                .letters
                .iter()
                .enumerate()
                .map(|(i, &assigned)| {
                    let labels = bindings
                        .iter()
                        .enumerate()
                        .map(|(j, &other)| {
                            let letter = char::from(b'A' + j as u8);
                            if i == other {
                                letter.to_string()
                            } else {
                                format!(
                                    "{letter}   ·   swap with {}",
                                    char::from(b'A' + other as u8)
                                )
                            }
                        })
                        .collect();
                    let key = char::from(b'A' + i as u8);
                    row(
                        &format!("Letter{i}"),
                        crate::gpui_menu::options_style::binding_caption(key),
                        labels,
                        usize::from(assigned - b'a'),
                        None,
                    )
                })
                .collect();
            sections.push(OptionsSection {
                area: OptionsArea::Keys,
                heading: "KEY BINDINGS".into(),
                rows,
            });
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn host_choices_need_no_windows_and_reject_hidden_or_stale_options() {
        let mut host = GpuiMenuHost::default();
        let mut rate = 60;
        assert!(host.select_option(RENDER_LIMIT, 8, &mut rate));
        assert_eq!(rate, 120);
        assert!(!host.select_option(RENDER_LIMIT, usize::MAX, &mut rate));
        assert_eq!(rate, 120);
        assert!(!host.select_option(CAMERA_STYLE, 0, &mut rate));
        host.in_process_mode = true;
        assert!(host.select_option("GPUI:Play:AutosaveMinutes", 2, &mut rate));
        assert!(host.select_option("GPUI:Play:ModernText", 2, &mut rate));
        assert!(!host.select_option("GPUI:Play:ModernKeys", 1, &mut rate));
        assert!(host.select_option(CAMERA_STYLE, 0, &mut rate));
        assert!(host.select_option("GPUI:Play:ModernText", 2, &mut rate));
        assert!(host.select_option("GPUI:Play:ModernKeys", 1, &mut rate));
        assert!(!host.select_option("GPUI:Play:Letter0", 5, &mut rate));
        assert!(!host.select_option("GPUI:Play:Unknown", 0, &mut rate));
        assert_eq!(host.draft.value("ModernText"), 2);
        assert_eq!(host.draft.value("AutosaveMinutes"), 5);
        assert_eq!(host.play, PlayOptions::default());
    }

    #[test]
    fn particle_styles_are_display_preferences_independent_of_controls() {
        for modern in [true, false] {
            let mut host = GpuiMenuHost::new_in_process(None, None);
            host.pending_modern_camera = modern;
            assert!(host.select_option("GPUI:Play:ParticleEffects", 3, &mut 60));
            assert_eq!(host.draft.value("ParticleEffects"), 0);
            assert_eq!(host.play.value("ParticleEffects"), -1);
            let mut profile = UserPreferences::new();
            for (key, index) in [("SceneQuality", 1), ("SceneScale", 3)] {
                assert!(host.select_option(&format!("GPUI:Play:{key}"), index, &mut 60));
            }
            for (key, index) in [("SceneAA", 3), ("SceneOcclusion", 1), ("SceneBloom", 4)] {
                assert_eq!(host.play.value(key), -1);
                assert!(host.select_option(&format!("GPUI:Play:{key}"), index, &mut 60));
            }
            assert!(host.select_option("GPUI:Play:SceneGrass", 2, &mut 60));
            assert_eq!(host.play.value("SceneGrass"), -1);
            host.draft.save(&mut profile);
            let loaded = PlayOptions::read(&profile);
            assert_eq!(loaded.value("SceneQuality"), 0);
            assert_eq!(loaded.value("SceneScale"), 85);
            assert_eq!(loaded.value("SceneGrass"), 0);
            assert_eq!(loaded.value("SceneAA"), 2);
            assert_eq!(loaded.value("SceneOcclusion"), 0);
            assert_eq!(loaded.value("SceneBloom"), 3);
            let mut controls = Vec::new();
            let mut sections = vec![OptionsSection {
                area: OptionsArea::Display, heading: "DISPLAY".into(), rows: vec![],
            }];
            host.draft.project(&mut controls, &mut sections, modern, true);
            let grass = sections[0].rows.iter().find(|row| row.caption.as_deref() == Some("3D grass")).unwrap();
            let MenuControl::Choices(choice) = &controls[grass.index] else { panic!("missing grass picker") };
            assert_eq!(choice.current_text, "Off");
            let row = sections[0].rows.iter().find(|r| r.caption.as_deref() == Some("Particle effects")).unwrap();
            assert_eq!(sections[0].rows[0].caption.as_deref(), Some("World detail"));
            let access = sections.iter().find(|s| s.area == OptionsArea::Access).unwrap();
            assert!(access.rows.iter().any(|r| r.caption.as_deref() == Some("Motion effects")));
            for key in ["ModernShake", "ModernMotion", "ModernContrast", "ModernHealth", "ModernCaptions"] {
                assert!(host.select_option(&format!("GPUI:Play:{key}"), 1, &mut 60));
            }
            let MenuControl::Choices(choices) = &controls[row.index] else { panic!("missing picker") };
            assert_eq!(choices.current_text, "Original");
        }
    }

    #[test]
    fn hud_position_is_gpui_only_and_round_trips_without_changing_orders() {
        let mut host = GpuiMenuHost::new_in_process(None, Some("wnd"));
        let mut profile = UserPreferences::new();
        for modern in [false, true] {
            host.pending_modern_camera = modern;
            for native in [false, true] {
                host.hud_enabled = native;
                let mut controls = Vec::new();
                let mut sections = vec![OptionsSection {
                    area: OptionsArea::Display, heading: "Display".into(), rows: vec![],
                }];
                host.draft.project(&mut controls, &mut sections, modern, native);
                assert_eq!(sections[0].rows.iter().any(|row|
                    row.caption.as_deref() == Some("HUD position")), native);
                for position in [1, 2, 0] {
                    assert_eq!(host.select_option("GPUI:Play:HudPosition", position, &mut 60), native);
                    if native {
                        host.draft.save(&mut profile);
                        assert_eq!(PlayOptions::read(&profile).value("HudPosition"), position as i32);
                    }
                    assert_eq!(host.play.value("HudPosition"), 0);
                    assert_eq!(host.pending_modern_camera, modern);
                }
                assert!(!host.select_option("GPUI:Play:HudPosition", 3, &mut 60));
            }
        }
        profile.set_int("HudPosition", -1);
        assert_eq!(PlayOptions::read(&profile).value("HudPosition"), 0);
    }

    #[test]
    fn chatter_is_in_audio_with_either_control_style() {
        use crate::game_logic::{AudioEventRequest, audio_dispatch_impl::UnitVoiceSlot};
        for modern in [true, false] {
            let mut controls = Vec::new();
            let mut sections = vec![OptionsSection {
                area: OptionsArea::Audio,
                heading: "AUDIO".into(),
                rows: vec![],
            }];
            PlayOptions::default().project(&mut controls, &mut sections, modern, true);
            assert_eq!(sections[0].rows.len(), 2);
            assert_eq!(sections[0].rows[1].caption.as_deref(), Some("Battle mix"));
            let row = &sections[0].rows[0];
            assert_eq!(row.caption.as_deref(), Some("Unit chatter"));
            let MenuControl::Choices(choices) = &controls[row.index] else { panic!("missing picker") };
            assert_eq!(choices.current_text, "Balanced");
            assert_eq!(choices.items.len(), 3);
        }
        let paced = |slot| AudioEventRequest::new("Voice").with_unit_response(slot).unit_response;
        assert!(paced(UnitVoiceSlot::Select) && paced(UnitVoiceSlot::Move));
        assert!(!paced(UnitVoiceSlot::Created) && !paced(UnitVoiceSlot::TaskComplete));
        assert!(!AudioEventRequest::new("MissionDialogue").unit_response);
    }

    #[test]
    fn unit_replies_are_paced_per_match_without_starving_rapid_clicks() {
        use std::time::{Duration, Instant};
        let mut host = GpuiMenuHost::new_in_process(None, None);
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        assert!(host.allow_unit_response(1, "select", at(0)));
        assert!(!host.allow_unit_response(1, "move", at(2)));
        assert!(host.allow_unit_response(1, "move", at(3)));
        assert!(!host.allow_unit_response(1, "MOVE", at(6)));
        assert!(host.allow_unit_response(1, "move", at(9)));
        assert!(host.allow_unit_response(2, "move", at(9)));
        assert!(host.select_option("GPUI:Play:UnitChatter", 1, &mut 60));
        assert_eq!(host.play.value("UnitChatter"), 3);
        let mut prefs = UserPreferences::new();
        host.draft.save(&mut prefs);
        host.read_play_options(&prefs);
        assert!(!host.allow_unit_response(2, "select", at(16)));
        assert!(host.allow_unit_response(2, "select", at(17)));
        assert!(host.play.select("UnitChatter", 2));
        assert!(host.allow_unit_response(2, "select", at(17)));
    }

    #[test]
    fn shortcut_guide_uses_draft_but_live_pause_uses_accepted_binding() {
        let mut host = GpuiMenuHost::default();
        assert!(host.draft.select("Letter15", 16));
        assert!(host.draft.select("Letter17", 23));
        let keys = host.draft.build_shortcuts();
        assert_eq!((keys.copy, keys.rotate, keys.grid), ('P', 'X', false));
        assert_eq!(keys.pause, 'Q');
        assert_eq!(host.draft.mapped("x"), Some("r"));
        assert_eq!(host.planning_key(), 'P');
        assert_eq!(host.active_build_shortcuts().copy_chord(), "Q");
        host.play = host.draft.clone();
        assert_eq!(host.planning_key(), 'Q');
        assert_eq!(host.active_build_shortcuts().copy_chord(), "P");
        assert!(host.draft.select("ModernKeys", 1));
        let keys = host.draft.build_shortcuts();
        assert_eq!((keys.copy, keys.rotate, keys.grid), ('Q', 'R', true));
        assert_eq!(keys.pause, 'P');
        assert!(host.draft.select("ModernKeys", 2));
        assert!(host.draft.select("ModernPlanning", 1));
        assert!(host.draft.select("ModernAttackMove", 1));
        let keys = host.draft.build_shortcuts();
        assert!(keys.wasd && !keys.grid && keys.planning && keys.attack_move);
    }

    #[test]
    fn modern_build_grid_is_opt_in_and_cycles_without_writing_the_profile() {
        let mut host = GpuiMenuHost::default();
        let mut prefs = UserPreferences::new();
        assert_eq!(host.play.value("ModernBuildGrid"), 0);
        for next in [2, 1, 0, 2] {
            host.cycle_build_grid();
            assert_eq!(host.play.value("ModernBuildGrid"), next);
            assert_eq!(host.draft.value("ModernBuildGrid"), next);
            assert_eq!(prefs.get_int("ModernBuildGrid"), None);
        }
        host.draft.save(&mut prefs);
        assert_eq!(PlayOptions::read(&prefs).value("ModernBuildGrid"), 2);
    }

    #[test]
    fn play_options_swap_without_conflicts_and_round_trip() {
        let mut p = UserPreferences::new();
        let mut opts = PlayOptions::default();
        assert_eq!(opts.value("ModernShake"), 100);
        assert!(opts.select("ModernShake", 2));
        assert_eq!(opts.value("ModernShake"), 50);
        assert!(opts.select("Letter0", 18));
        assert_eq!(opts.mapped("s"), Some("a"));
        assert_eq!(opts.mapped("a"), Some("s"));
        assert!(!opts.select("Letter26", 4));
        assert!(!opts.select("ModernWheel", 100));
        assert_eq!(opts.value("ModernDoubleClick"), 0);
        assert!(opts.select("ModernDoubleClick", 1));
        assert!(!opts.select("ModernDoubleClick", 3));
        assert!(opts.select("AutosaveMinutes", 2));
        opts.save(&mut p);
        assert_eq!(p.get_int("AutosaveMinutes"), Some(5));
        assert_eq!(PlayOptions::read(&p), opts);
        p.set_string("ModernLetterKeys", "a".repeat(26));
        assert_eq!(PlayOptions::read(&p).mapped("a"), Some("a"));
    }
}
