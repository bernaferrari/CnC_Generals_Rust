//! Immutable startup INI text bundle captured once by the startup worker.
//!
//! The serial worker chain extracted each catalog text lazily and then
//! re-extracted the same bytes when feeding the init-table INI CRC. This
//! bundle performs every extraction once, up front, in the same
//! loose-file-first then archive order the chain already used. Per-path
//! results keep the missing-vs-empty distinction and retain extraction
//! errors so each consumer replays them at its original sequence point —
//! a fatal read error surfaces exactly where the serial chain raised it.

use std::collections::HashMap;

pub(super) const SCIENCE: [&str; 2] = ["Data/INI/Default/Science.ini", "Data/INI/Science.ini"];
pub(super) const PLAYER_TEMPLATES: [&str; 2] = [
    "Data/INI/Default/PlayerTemplate.ini",
    "Data/INI/PlayerTemplate.ini",
];
pub(super) const FX_LISTS: [&str; 2] = ["Data/INI/Default/FXList.ini", "Data/INI/FXList.ini"];
pub(super) const SPECIAL_POWERS: [&str; 2] = [
    "Data/INI/Default/SpecialPower.ini",
    "Data/INI/SpecialPower.ini",
];
pub(super) const LOCOMOTORS: [&str; 2] =
    ["Data/INI/Default/Locomotor.ini", "Data/INI/Locomotor.ini"];
pub(super) const UPGRADES: [&str; 2] = ["Data/INI/Default/Upgrade.ini", "Data/INI/Upgrade.ini"];
pub(super) const COMMAND_BUTTONS: [&str; 2] = [
    "Data/INI/Default/CommandButton.ini",
    "Data/INI/CommandButton.ini",
];
pub(super) const COMMAND_SETS: [&str; 2] =
    ["Data/INI/Default/CommandSet.ini", "Data/INI/CommandSet.ini"];

pub(super) fn command_map_paths(language_path: &str) -> [&str; 4] {
    [
        language_path,
        "Data/INI/CommandMap.ini",
        "Data/INI/CommandMapDebug.ini",
        "Data/INI/CommandMapDemo.ini",
    ]
}

pub(super) struct StartupIniInputs<'a> {
    entries: HashMap<&'a str, Result<Option<String>, String>>,
}

impl<'a> StartupIniInputs<'a> {
    /// Visit catalogs in startup order, then any additional CRC sources.
    /// Shared virtual paths (including misses and errors) are extracted once.
    pub(super) fn capture(
        language_path: &'a str,
        mut extract: impl FnMut(&str) -> Result<Option<String>, String>,
    ) -> Self {
        let mut entries = HashMap::new();
        let paths = SCIENCE
            .into_iter()
            .chain(["Data/INI/Rank.ini"])
            .chain(PLAYER_TEMPLATES)
            .chain(FX_LISTS)
            .chain(["Data/INI/Weapon.ini"])
            .chain(SPECIAL_POWERS)
            .chain(["Data/INI/DamageFX.ini"])
            .chain(LOCOMOTORS)
            .chain(UPGRADES)
            .chain(super::CnCGameEngine::startup_ai_data_ini_paths())
            .chain(COMMAND_BUTTONS)
            .chain(COMMAND_SETS)
            .chain(command_map_paths(language_path))
            .chain(
                super::ini_crc_boot::GAME_ENGINE_INI_CRC_PATHS
                    .iter()
                    .copied(),
            );
        #[cfg(any(debug_assertions, feature = "internal"))]
        let paths = paths.chain(["Data/INI/GameDataDebug.ini"]);
        for path in paths {
            entries.entry(path).or_insert_with(|| extract(path));
        }
        Self { entries }
    }

    pub(super) fn lookup(&self, path: &str) -> Option<Result<Option<String>, String>> {
        self.entries.get(path).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_inputs_extract_shared_paths_once_and_retain_failures() {
        let mut seen = std::collections::HashSet::new();
        let inputs = StartupIniInputs::capture("Data/INI/CommandMap.ini", |path| {
            assert!(seen.insert(path.to_owned()), "duplicate extraction: {path}");
            match path {
                "Data/INI/CommandMap.ini" => Err("unreadable".to_owned()),
                "Data/INI/Rank.ini" => Ok(Some(String::new())),
                _ => Ok(None),
            }
        });
        for path in super::super::ini_crc_boot::GAME_ENGINE_INI_CRC_PATHS {
            assert!(seen.contains(*path));
        }
        assert_eq!(
            inputs.lookup("Data/INI/CommandMap.ini"),
            Some(Err("unreadable".to_owned()))
        );
        assert_eq!(
            inputs.lookup("Data/INI/Rank.ini"),
            Some(Ok(Some(String::new())))
        );
        assert_eq!(inputs.lookup(COMMAND_BUTTONS[0]), Some(Ok(None)));
        assert_eq!(inputs.lookup("unknown"), None);
    }
}
