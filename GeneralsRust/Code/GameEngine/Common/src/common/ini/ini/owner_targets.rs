//! Operation-scoped owner targets, admission flags, and line-CRC accessors on `INI`.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use crate::common::crc::WordCrc;

use super::block_parsers::{consume_block_with_nesting, parse_named_property_block};
use super::{INI, INIResult, IniInput, armor_definitions};

impl INI {
    /// Skip an unrelated top-level definition while parsing a mixed source
    /// into one explicit content owner.
    pub fn skip_current_definition(&mut self) -> INIResult<()> {
        let is_object = self.get_line_tokens().first().is_some_and(|kind| {
            ["Object", "ObjectReskin", "ChildObject"]
                .iter()
                .any(|candidate| kind.eq_ignore_ascii_case(candidate))
        });
        if is_object {
            let _ = crate::common::thing::thing_factory::consume_ini_properties(self);
            Ok(())
        } else {
            consume_block_with_nesting(self).map(|_| ())
        }
    }

    /// Create a new INI reader
    /// Resolve an authored name in this receiving parse's namespace.
    /// Standalone INI entry points preserve their existing compatibility registry.
    pub fn name_to_key(&mut self, name: &str) -> crate::common::name_key_generator::NameKeyType {
        match self.name_key_namespace.as_mut() {
            Some(keys) => keys.name_to_key(name),
            None => crate::common::name_key_generator::NameKeyGenerator::name_to_key(name),
        }
    }

    /// Immutable facts supplied by this exact receiving catalog. Some(empty)
    /// remains authoritative; None selects only the standalone compatibility path.
    pub fn receiving_science_names(
        &self,
    ) -> Option<&crate::common::rts::science::ScienceNameFacts> {
        self.receiving_science_names.as_deref()
    }

    /// Supply the immutable science catalog belonging to this parse owner.
    /// An INI parse that fills `common`'s stores.
    pub fn for_common(common: Arc<crate::common::common_services::CommonServices>) -> Self {
        let mut ini = Self::new();
        ini.receiving_common = Some(common);
        ini
    }

    pub fn set_receiving_common(
        &mut self,
        common: Option<Arc<crate::common::common_services::CommonServices>>,
    ) {
        self.receiving_common = common;
    }

    /// The CommonServices this parse fills, if any.
    pub fn receiving_common(&self) -> Option<&Arc<crate::common::common_services::CommonServices>> {
        self.receiving_common.as_ref()
    }

    pub fn set_receiving_science_names(
        &mut self,
        sciences: Arc<crate::common::rts::science::ScienceNameFacts>,
    ) {
        self.receiving_science_names = Some(sciences);
    }

    pub(crate) fn with_receiving_science_names<T>(
        &mut self,
        sciences: Arc<crate::common::rts::science::ScienceNameFacts>,
        run: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = self.receiving_science_names.replace(sciences);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(self)));
        self.receiving_science_names = previous;
        match result {
            Ok(result) => result,
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }

    pub(crate) fn with_name_key_namespace<T>(
        &mut self,
        keys: crate::common::name_key_generator::NameKeyNamespace,
        run: impl FnOnce(&mut Self) -> T,
    ) -> (crate::common::name_key_generator::NameKeyNamespace, T) {
        let previous = self.name_key_namespace.replace(keys);
        let result = run(self);
        let keys = self
            .name_key_namespace
            .take()
            .expect("parse retains its owned name namespace");
        self.name_key_namespace = previous;
        (keys, result)
    }

    /// The receiving content producer has already validated and committed these
    /// Object blocks. Consume their grammar without re-parsing ModuleData or
    /// publishing a compatibility factory/override registry.
    /// The driving map decoder retained these definitions for its receiving
    /// particle owner. Still parse the block, but never publish a peer overlay.
    pub fn set_particle_definitions_admitted(&mut self) {
        self.particle_definitions_admitted = true;
    }

    pub fn set_object_definitions_admitted(&mut self) {
        self.object_definitions_admitted = true;
    }

    pub fn set_action_definitions_admitted(&mut self) {
        self.action_definitions_admitted = true;
    }

    pub fn set_science_definitions_admitted(&mut self) {
        self.science_definitions_admitted = true;
    }

    /// The receiving world has applied its map and solo locomotor overrides.
    pub fn set_locomotor_definitions_admitted(&mut self) {
        self.locomotor_definitions_admitted = true;
    }

    pub fn set_player_templates_admitted(&mut self) {
        self.player_templates_admitted = true;
    }

    /// Bind AIData parsing in this INI operation to an explicit engine store.
    /// This does not publish or mutate Common's active-store selector.
    pub fn set_ai_data_store_target(
        &mut self,
        store: Arc<RwLock<super::super::ini_ai_data::AIDataStore>>,
    ) {
        self.ai_data_store_target = Some(store);
    }

    /// Transfer an AIData draft into this parser for one ordered operation.
    pub fn set_owned_ai_data_store_target(
        &mut self,
        store: super::super::ini_ai_data::AIDataStore,
    ) {
        self.owned_ai_data_store_target = Some(store);
    }

    pub fn take_owned_ai_data_store_target(
        &mut self,
    ) -> Option<super::super::ini_ai_data::AIDataStore> {
        self.owned_ai_data_store_target.take()
    }

    /// Keep ChallengeMode parsing state on this individual INI operation.
    pub(crate) fn set_challenge_generals_target(
        &mut self,
        target: super::super::ini_challenge_generals::ChallengeGenerals,
    ) {
        self.challenge_generals_target = Some(target);
    }

    pub(crate) fn take_challenge_generals_target(
        &mut self,
    ) -> Option<super::super::ini_challenge_generals::ChallengeGenerals> {
        self.challenge_generals_target.take()
    }

    pub fn set_armor_definitions_target(&mut self, target: armor_definitions::ArmorDefinitions) {
        self.armor_definitions_target = Some(target);
    }
    pub fn take_armor_definitions_target(&mut self) -> Option<armor_definitions::ArmorDefinitions> {
        self.armor_definitions_target.take()
    }

    /// Bind Terrain blocks to an owned definition draft for this parser only.
    /// No mutable registry or borrowed owner is published or retained externally.
    pub fn set_terrain_types_target(&mut self, target: super::super::ini_terrain::TerrainTypes) {
        self.terrain_types_target = Some(target);
    }
    pub fn take_terrain_types_target(&mut self) -> Option<super::super::ini_terrain::TerrainTypes> {
        self.terrain_types_target.take()
    }

    /// Bind Road and Bridge blocks to this operation's receiving draft.
    pub fn set_terrain_roads_target(
        &mut self,
        target: super::super::ini_road::TerrainRoadCollection,
    ) {
        self.terrain_roads_target = Some(target);
    }
    pub fn take_terrain_roads_target(
        &mut self,
    ) -> Option<super::super::ini_road::TerrainRoadCollection> {
        self.terrain_roads_target.take()
    }

    /// Transfer one receiving definition draft through this parse operation.
    /// The allocator and authored override order stay on this single value.
    pub fn set_owned_upgrade_center_target(
        &mut self,
        center: crate::common::system::upgrade::UpgradeCenter,
    ) {
        self.owned_upgrade_center_target = Some(center);
    }
    pub fn take_owned_upgrade_center_target(
        &mut self,
    ) -> Option<crate::common::system::upgrade::UpgradeCenter> {
        self.owned_upgrade_center_target.take()
    }

    /// Bind or transfer the definitions parsed by this individual INI owner.
    pub fn set_water_definitions(&mut self, definitions: super::super::ini_water::WaterDefinitions) {
        self.water_definitions = Some(definitions);
    }
    pub fn water_definitions(&self) -> Option<&super::super::ini_water::WaterDefinitions> {
        self.water_definitions.as_ref()
    }
    pub fn take_water_definitions(&mut self) -> Option<super::super::ini_water::WaterDefinitions> {
        self.water_definitions.take()
    }

    /// Bind `Upgrade` block parsing in this INI operation to an explicit
    /// UpgradeCenter (e.g. the engine-lifetime center at engine boot). This
    /// does not publish or mutate Common's active-center selector.
    pub fn set_upgrade_center_target(
        &mut self,
        center: Arc<RwLock<crate::common::system::upgrade::UpgradeCenter>>,
    ) {
        self.upgrade_center_target = Some(center);
    }

    /// The UpgradeCenter `Upgrade` blocks parse into: the explicit target,
    /// else the active center (C++ `TheUpgradeCenter`).
    pub fn upgrade_center_target(
        &self,
    ) -> Arc<RwLock<crate::common::system::upgrade::UpgradeCenter>> {
        self.upgrade_center_target
            .as_ref()
            .map(Arc::clone)
            .unwrap_or_else(crate::common::system::upgrade::get_upgrade_center)
    }

    /// Opt this INI instance into corrupt-block skipping (see the field doc).
    pub fn set_tolerant_blocks(&mut self, tolerant: bool) {
        self.tolerant_blocks = tolerant;
    }

    /// Attach the driving load's accumulator, including any previous sources.
    pub fn set_line_crc(&mut self, crc: WordCrc) {
        self.line_crc = Some(crc);
    }

    /// Detach the accumulator to finish or resume it on another parser.
    pub fn take_line_crc(&mut self) -> Option<WordCrc> {
        self.line_crc.take()
    }

    /// Snapshot the attached accumulator without consuming or detaching it.
    ///
    /// Boot-time INI identity diagnostics need the running digest between
    /// sources while the same accumulator continues through later sources.
    pub fn line_crc_digest(&self) -> Option<u32> {
        self.line_crc.as_ref().map(WordCrc::digest)
    }

    /// Byte length of the currently prepared source, when it is knowable.
    ///
    /// This is a diagnostic snapshot only. It performs no source read or
    /// normalization; byte-input length is exact, while file-input length is
    /// queried from filesystem metadata. The method returns `None` outside a
    /// prepared `with_*_source` operation or if file metadata is unavailable.
    pub fn prepared_source_byte_len(&self) -> Option<usize> {
        match self.file.as_ref()? {
            IniInput::File(reader) => reader
                .get_ref()
                .metadata()
                .ok()
                .and_then(|metadata| usize::try_from(metadata.len()).ok()),
            IniInput::Bytes(reader) => Some(reader.get_ref().len()),
        }
    }

    /// Move completed script-label blocks to the driving engine, in source order.
    /// Completed blocks remain available even if a later block fails to parse.
    pub fn take_script_template_definitions(
        &mut self,
    ) -> Vec<super::super::ini_script::ScriptTemplateDefinition> {
        std::mem::take(&mut self.script_template_definitions)
    }

    /// Parse selected text through an input owned by this INI operation.
    /// External loose-file and archive policy does not apply to these bytes.
    pub(crate) fn receiving_command_names(&self) -> Option<&std::collections::HashSet<String>> {
        self.receiving_command_names.as_deref()
    }
    pub(crate) fn with_receiving_command_names<T>(
        &mut self,
        names: Arc<std::collections::HashSet<String>>,
        f: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = self.receiving_command_names.replace(names);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self)));
        self.receiving_command_names = previous;
        match result {
            Ok(value) => value,
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }
    /// Same strict named-field reader, without publishing a process definition.
    pub fn read_receiving_named_properties(
        &mut self,
    ) -> INIResult<(String, HashMap<String, String>)> {
        parse_named_property_block(self)
    }

    pub fn receiving_special_power_definitions(
        &self,
    ) -> Option<&crate::common::rts::special_power::SpecialPowerStore> {
        self.receiving_special_powers.as_deref()
    }
    pub(crate) fn with_receiving_special_power_definitions<T>(
        &mut self,
        powers: Option<Arc<crate::common::rts::special_power::SpecialPowerStore>>,
        f: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = std::mem::replace(&mut self.receiving_special_powers, powers);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self)));
        self.receiving_special_powers = previous;
        match result {
            Ok(value) => value,
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }
}
