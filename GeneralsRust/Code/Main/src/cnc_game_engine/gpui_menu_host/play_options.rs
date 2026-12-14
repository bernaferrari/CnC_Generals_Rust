//! In-process options. Only Accept publishes a draft to the profile.
use super::{
    CAMERA_STYLE, GpuiMenuHost, MenuChoice, MenuChoices, MenuControl, OptionsArea, OptionsRow,
    OptionsSection, RENDER_LIMIT,
};
use crate::gpui_menu::options_style::BuildShortcuts;
use game_engine::common::user_preferences::UserPreferences;

const PLAY_PREFIX: &str = "GPUI:Play:";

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
        if !self.pending_modern_camera && key != "UnitChatter" && !key.starts_with("Autosave")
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
        key: "UnitChatter",
        title: "Unit chatter",
        values: &[3, 8, 0],
        labels: &["Balanced", "Quiet", "Classic"],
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
        values: &[1, 0],
        labels: &["On", "Off"],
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
            indices: [0; SETTINGS.len()],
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
                .unwrap_or(0);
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
            String::from_utf8(self.letters.to_vec()).unwrap(),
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
        {
            let other = self
                .letters
                .iter()
                .position(|&k| k == b'a' + index as u8)
                .unwrap();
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
            if !modern && s.key.starts_with("Modern") {
                continue;
            }
            if s.key == "UnitChatter" {
                if let Some(audio) = sections.iter_mut().find(|section| section.area == OptionsArea::Audio) {
                    let hint = match self.value(s.key) {
                        0 => "Units respond at the original frequency.",
                        8 => "At least 8 seconds between replies. Alerts are unchanged.",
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
                        format!("Original {key} shortcuts"),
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
        assert!(!host.select_option("GPUI:Play:ModernText", 2, &mut rate));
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
    fn chatter_is_in_audio_with_either_control_style() {
        use crate::game_logic::{AudioEventRequest, audio_dispatch_impl::UnitVoiceSlot};
        for modern in [true, false] {
            let mut controls = Vec::new();
            let mut sections = vec![OptionsSection {
                area: OptionsArea::Audio,
                heading: "AUDIO".into(),
                rows: vec![],
            }];
            PlayOptions::default().project(&mut controls, &mut sections, modern);
            assert_eq!(sections[0].rows.len(), 1);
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
        assert_eq!(host.draft.mapped("x"), Some("r"));
        assert_eq!(host.planning_key(), 'P');
        host.play = host.draft.clone();
        assert_eq!(host.planning_key(), 'Q');
        assert!(host.draft.select("ModernKeys", 1));
        let keys = host.draft.build_shortcuts();
        assert_eq!((keys.copy, keys.rotate, keys.grid), ('Q', 'R', true));
    }

    #[test]
    fn play_options_swap_without_conflicts_and_round_trip() {
        let mut p = UserPreferences::new();
        let mut opts = PlayOptions::default();
        assert!(opts.select("Letter0", 18));
        assert_eq!(opts.mapped("s"), Some("a"));
        assert_eq!(opts.mapped("a"), Some("s"));
        assert!(!opts.select("Letter26", 4));
        assert!(!opts.select("ModernWheel", 100));
        assert!(opts.select("AutosaveMinutes", 2));
        opts.save(&mut p);
        assert_eq!(p.get_int("AutosaveMinutes"), Some(5));
        assert_eq!(PlayOptions::read(&p), opts);
        p.set_string("ModernLetterKeys", "a".repeat(26));
        assert_eq!(PlayOptions::read(&p).mapped("a"), Some("a"));
    }
}
