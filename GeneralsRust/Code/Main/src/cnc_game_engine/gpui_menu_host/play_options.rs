//! In-process options. Only Accept publishes a draft to the profile.
use super::{MenuChoice, MenuChoices, MenuControl, OptionsArea, OptionsRow, OptionsSection};
use game_engine::common::user_preferences::UserPreferences;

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
        title: "Tactical pause · P",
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
                name: format!("GPUI:Play:{key}"),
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
                s.title.into(),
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
