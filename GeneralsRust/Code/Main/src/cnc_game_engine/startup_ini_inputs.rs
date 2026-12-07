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

/// Captured startup INI texts keyed by the exact virtual path literals the
/// worker chain requests. Immutable after capture; safe to share across the
/// catalog lanes and the CRC thread.
pub(super) struct StartupIniInputs {
    entries: HashMap<String, Result<Option<String>, String>>,
}

impl StartupIniInputs {
    /// Extract each requested path once through the chain's existing
    /// loose-file-first then archive resolver. Extraction errors are stored
    /// per path instead of propagated so consumers observe them at the same
    /// sequence point as the serial chain.
    pub(super) fn capture(
        paths: &[String],
        mut extract: impl FnMut(&str) -> Result<Option<String>, String>,
    ) -> Self {
        let mut entries = HashMap::with_capacity(paths.len());
        for path in paths {
            // The first capture wins; duplicate requests across the catalog
            // and CRC path lists resolve to the same bytes the serial chain
            // would have read twice.
            entries
                .entry(path.clone())
                .or_insert_with(|| extract(path));
        }
        Self { entries }
    }

    /// `Some` when this path was captured; the payload mirrors the original
    /// extraction result, including a retained error.
    pub(super) fn lookup(&self, path: &str) -> Option<Result<Option<String>, String>> {
        self.entries.get(path).cloned()
    }
}

/// Every catalog and CRC virtual path the startup worker can request, in
/// deterministic first-use order. `Data/INI/Default/Object.ini` is captured
/// for completeness although the CRC feed substitutes the frozen object
/// source snapshot for it.
pub(super) fn startup_ini_input_paths(command_map_language_path: String) -> Vec<String> {
    fn push(paths: &mut Vec<String>, path: &str) {
        if !paths.iter().any(|existing| existing == path) {
            paths.push(path.to_owned());
        }
    }
    let mut paths: Vec<String> = Vec::new();
    // Catalog parse order in the worker chain (C++ GameEngine.cpp init table).
    for path in [
        "Data/INI/Default/Science.ini",
        "Data/INI/Science.ini",
        "Data/INI/Rank.ini",
        "Data/INI/Default/PlayerTemplate.ini",
        "Data/INI/PlayerTemplate.ini",
        "Data/INI/Default/FXList.ini",
        "Data/INI/FXList.ini",
        "Data/INI/Weapon.ini",
        "Data/INI/Default/SpecialPower.ini",
        "Data/INI/SpecialPower.ini",
        "Data/INI/DamageFX.ini",
        "Data/INI/Default/Locomotor.ini",
        "Data/INI/Locomotor.ini",
        "Data/INI/Default/Upgrade.ini",
        "Data/INI/Upgrade.ini",
        "Data/INI/Default/AIData.ini",
        "Data/INI/AIData.ini",
        "Data/INI/Default/CommandButton.ini",
        "Data/INI/CommandButton.ini",
        "Data/INI/Default/CommandSet.ini",
        "Data/INI/CommandSet.ini",
    ] {
        push(&mut paths, path);
    }
    push(&mut paths, &command_map_language_path);
    for path in [
        "Data/INI/CommandMap.ini",
        "Data/INI/CommandMapDebug.ini",
        "Data/INI/CommandMapDemo.ini",
    ] {
        push(&mut paths, path);
    }
    // Init-table CRC feed order (ini_crc_boot::GAME_ENGINE_INI_CRC_PATHS).
    for path in super::ini_crc_boot::GAME_ENGINE_INI_CRC_PATHS {
        push(&mut paths, path);
    }
    #[cfg(any(debug_assertions, feature = "internal"))]
    push(&mut paths, "Data/INI/GameDataDebug.ini");
    paths
}
