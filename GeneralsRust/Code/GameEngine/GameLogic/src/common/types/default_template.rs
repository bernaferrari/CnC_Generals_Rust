// DefaultThingTemplate
//
// Split from `types.rs` for module-size parity.
// Observable behavior is unchanged.

/// Default thing template implementation
#[derive(Debug, Clone)]
pub struct DefaultThingTemplate {
    name: AsciiString,
    geometry_info: GeometryInfo,
    vision_range: Real,
    shroud_clearing_range: Real,
    kind_of_flags: Vec<KindOf>,
    build_cost: Int,
    build_time: Real,
    /// C++ ThingTemplate::m_factoryExitWidth (default 0.0, ThingTemplate.cpp:1004).
    factory_exit_width: Real,
    /// C++ ThingTemplate::m_factoryExtraBibWidth (default 0.0, ThingTemplate.cpp:1005).
    factory_extra_bib_width: Real,
    experience_required: [Int; 4],
    is_trainable: bool,
    threat_value: UnsignedInt,
    crusher_level: u32,
    crushable_level: u32,
    transport_slot_count: UnsignedByte,
    shroud_reveal_to_all_range: Real,
    occlusion_delay: u32,
    max_health: Real,
    energy_production: Int,
    energy_bonus: Int,
    command_set_string: AsciiString,
    armor_template_sets: Vec<ArmorTemplateSet>,

    // --- Audio: per-unit sounds / FX (key = condition name) ---
    per_unit_sounds: HashMap<String, crate::common::audio::AudioEventRts>,
    per_unit_fx: HashMap<String, crate::common::audio::AudioEventRts>,

    // --- Audio: voice events (TTAUDIO_voice*) ---
    voice_select: crate::common::audio::AudioEventRts,
    voice_group_select: crate::common::audio::AudioEventRts,
    voice_move: crate::common::audio::AudioEventRts,
    voice_attack: crate::common::audio::AudioEventRts,
    voice_enter: crate::common::audio::AudioEventRts,
    voice_fear: crate::common::audio::AudioEventRts,
    voice_select_elite: crate::common::audio::AudioEventRts,
    voice_created: crate::common::audio::AudioEventRts,
    voice_task_unable: crate::common::audio::AudioEventRts,
    voice_task_complete: crate::common::audio::AudioEventRts,
    voice_meet_enemy: crate::common::audio::AudioEventRts,
    voice_garrison: crate::common::audio::AudioEventRts,
    voice_defect: crate::common::audio::AudioEventRts,
    voice_attack_special: crate::common::audio::AudioEventRts,
    voice_attack_air: crate::common::audio::AudioEventRts,
    voice_guard: crate::common::audio::AudioEventRts,

    // --- Audio: sound events (TTAUDIO_sound*) ---
    sound_move_start: crate::common::audio::AudioEventRts,
    sound_move_start_damaged: crate::common::audio::AudioEventRts,
    sound_move_loop: crate::common::audio::AudioEventRts,
    sound_move_loop_damaged: crate::common::audio::AudioEventRts,
    sound_ambient: crate::common::audio::AudioEventRts,
    sound_ambient_damaged: crate::common::audio::AudioEventRts,
    sound_ambient_really_damaged: crate::common::audio::AudioEventRts,
    sound_ambient_rubble: crate::common::audio::AudioEventRts,
    sound_stealth_on: crate::common::audio::AudioEventRts,
    sound_stealth_off: crate::common::audio::AudioEventRts,
    sound_created: crate::common::audio::AudioEventRts,
    sound_on_damaged: crate::common::audio::AudioEventRts,
    sound_on_really_damaged: crate::common::audio::AudioEventRts,
    sound_enter: crate::common::audio::AudioEventRts,
    sound_exit: crate::common::audio::AudioEventRts,
    sound_promoted_veteran: crate::common::audio::AudioEventRts,
    sound_promoted_elite: crate::common::audio::AudioEventRts,
    sound_promoted_hero: crate::common::audio::AudioEventRts,
    sound_falling: crate::common::audio::AudioEventRts,
}

impl DefaultThingTemplate {
    pub fn new(name: String) -> Self {
        let audio_default = crate::common::audio::AudioEventRts::default;
        Self {
            name: AsciiString::from(&name),
            geometry_info: GeometryInfo::default(),
            vision_range: 100.0,
            shroud_clearing_range: -1.0,
            kind_of_flags: Vec::new(),
            build_cost: 0,
            build_time: 0.0,
            factory_exit_width: 0.0,
            factory_extra_bib_width: 0.0,
            experience_required: [0; 4],
            is_trainable: false,
            threat_value: 0,
            crusher_level: 0,
            crushable_level: 255,
            transport_slot_count: 0,
            shroud_reveal_to_all_range: 0.0,
            occlusion_delay: global_data::read().default_occlusion_delay,
            max_health: 100.0,
            energy_production: 0,
            energy_bonus: 0,
            command_set_string: AsciiString::new(),
            armor_template_sets: Vec::new(),
            per_unit_sounds: HashMap::new(),
            per_unit_fx: HashMap::new(),
            // Voice events
            voice_select: audio_default(),
            voice_group_select: audio_default(),
            voice_move: audio_default(),
            voice_attack: audio_default(),
            voice_enter: audio_default(),
            voice_fear: audio_default(),
            voice_select_elite: audio_default(),
            voice_created: audio_default(),
            voice_task_unable: audio_default(),
            voice_task_complete: audio_default(),
            voice_meet_enemy: audio_default(),
            voice_garrison: audio_default(),
            voice_defect: audio_default(),
            voice_attack_special: audio_default(),
            voice_attack_air: audio_default(),
            voice_guard: audio_default(),
            // Sound events
            sound_move_start: audio_default(),
            sound_move_start_damaged: audio_default(),
            sound_move_loop: audio_default(),
            sound_move_loop_damaged: audio_default(),
            sound_ambient: audio_default(),
            sound_ambient_damaged: audio_default(),
            sound_ambient_really_damaged: audio_default(),
            sound_ambient_rubble: audio_default(),
            sound_stealth_on: audio_default(),
            sound_stealth_off: audio_default(),
            sound_created: audio_default(),
            sound_on_damaged: audio_default(),
            sound_on_really_damaged: audio_default(),
            sound_enter: audio_default(),
            sound_exit: audio_default(),
            sound_promoted_veteran: audio_default(),
            sound_promoted_elite: audio_default(),
            sound_promoted_hero: audio_default(),
            sound_falling: audio_default(),
        }
    }

    pub fn set_max_health(&mut self, max_health: Real) {
        self.max_health = max_health.max(0.0);
    }

    pub fn set_build_time(&mut self, build_time: Real) {
        self.build_time = build_time.max(0.0);
    }

    pub fn set_threat_value(&mut self, threat_value: UnsignedInt) {
        self.threat_value = threat_value;
    }

    pub fn set_crusher_level(&mut self, crusher_level: u32) {
        self.crusher_level = crusher_level.min(u8::MAX as u32);
    }

    pub fn set_crushable_level(&mut self, crushable_level: u32) {
        self.crushable_level = crushable_level.min(u8::MAX as u32);
    }

    pub fn set_shroud_reveal_to_all_range(&mut self, range: Real) {
        self.shroud_reveal_to_all_range = range.max(0.0);
    }

    pub fn set_occlusion_delay(&mut self, delay: u32) {
        self.occlusion_delay = delay;
    }

    pub fn set_energy_production(&mut self, energy: Int) {
        self.energy_production = energy;
    }

    pub fn set_energy_bonus(&mut self, bonus: Int) {
        self.energy_bonus = bonus;
    }

    pub fn add_armor_template_set(&mut self, set: ArmorTemplateSet) {
        self.armor_template_sets.push(set);
    }

    /// Add a KINDOF flag used by OCL LIKE_EXISTING structure flattening tests.
    pub fn add_kind_of(&mut self, kind: KindOf) {
        if !self.kind_of_flags.contains(&kind) {
            self.kind_of_flags.push(kind);
        }
    }

    pub fn set_per_unit_sound(
        &mut self,
        name: impl Into<String>,
        sound: crate::common::audio::AudioEventRts,
    ) {
        self.per_unit_sounds.insert(name.into(), sound);
    }

    pub fn set_per_unit_fx(
        &mut self,
        name: impl Into<String>,
        fx: crate::common::audio::AudioEventRts,
    ) {
        self.per_unit_fx.insert(name.into(), fx);
    }

    pub fn set_voice_attack(&mut self, sound: crate::common::audio::AudioEventRts) {
        self.voice_attack = sound;
    }

    pub fn set_voice_attack_special(&mut self, sound: crate::common::audio::AudioEventRts) {
        self.voice_attack_special = sound;
    }

    pub fn set_voice_attack_air(&mut self, sound: crate::common::audio::AudioEventRts) {
        self.voice_attack_air = sound;
    }

    /// Helper: set a voice field from an INI string value.
    fn set_voice_from_ini(&mut self, field: &str, value: &str) {
        let audio = crate::common::audio::AudioEventRts::new(value);
        match field {
            "VoiceSelect" => self.voice_select = audio,
            "VoiceGroupSelect" => self.voice_group_select = audio,
            "VoiceMove" => self.voice_move = audio,
            "VoiceAttack" => self.voice_attack = audio,
            "VoiceEnter" => self.voice_enter = audio,
            "VoiceFear" => self.voice_fear = audio,
            "VoiceSelectElite" => self.voice_select_elite = audio,
            "VoiceCreated" => self.voice_created = audio,
            "VoiceTaskUnable" => self.voice_task_unable = audio,
            "VoiceTaskComplete" => self.voice_task_complete = audio,
            "VoiceMeetEnemy" => self.voice_meet_enemy = audio,
            "VoiceGarrison" => self.voice_garrison = audio,
            "VoiceDefect" => self.voice_defect = audio,
            "VoiceAttackSpecial" => self.voice_attack_special = audio,
            "VoiceAttackAir" => self.voice_attack_air = audio,
            "VoiceGuard" => self.voice_guard = audio,
            _ => {}
        }
    }

    /// Helper: set a sound field from an INI string value.
    fn set_sound_from_ini(&mut self, field: &str, value: &str) {
        let audio = crate::common::audio::AudioEventRts::new(value);
        match field {
            "SoundMoveStart" => self.sound_move_start = audio,
            "SoundMoveStartDamaged" => self.sound_move_start_damaged = audio,
            "SoundMoveLoop" => self.sound_move_loop = audio,
            "SoundMoveLoopDamaged" => self.sound_move_loop_damaged = audio,
            "SoundAmbient" => self.sound_ambient = audio,
            "SoundAmbientDamaged" => self.sound_ambient_damaged = audio,
            "SoundAmbientReallyDamaged" => self.sound_ambient_really_damaged = audio,
            "SoundAmbientRubble" => self.sound_ambient_rubble = audio,
            "SoundStealthOn" => self.sound_stealth_on = audio,
            "SoundStealthOff" => self.sound_stealth_off = audio,
            "SoundCreated" => self.sound_created = audio,
            "SoundOnDamaged" => self.sound_on_damaged = audio,
            "SoundOnReallyDamaged" => self.sound_on_really_damaged = audio,
            "SoundEnter" => self.sound_enter = audio,
            "SoundExit" => self.sound_exit = audio,
            "SoundPromotedVeteran" => self.sound_promoted_veteran = audio,
            "SoundPromotedElite" => self.sound_promoted_elite = audio,
            "SoundPromotedHero" => self.sound_promoted_hero = audio,
            "SoundFallingFromPlane" => self.sound_falling = audio,
            _ => {}
        }
    }

    pub fn set_command_set_string(&mut self, command_set: AsciiString) {
        self.command_set_string = command_set;
    }

    fn kind_of_mask(&self) -> KindOfMaskType {
        let mut mask: KindOfMaskType = KIND_OF_MASK_NONE;
        for &kind in ALL_KIND_OF {
            if self.is_kind_of(kind) {
                mask |= kind.cpp_mask();
            }
        }
        mask
    }

    pub fn find_armor_template_set(&self, flags: &ArmorSetBitFlags) -> Option<&ArmorTemplateSet> {
        // C++ SparseMatchFinder.h:99-143 — most matching yes-bits, then fewest extras.
        let mut best: Option<&ArmorTemplateSet> = None;
        let mut best_yes_match = 0usize;
        let mut best_yes_extraneous = usize::MAX;
        for set in &self.armor_template_sets {
            let yes_flags = set.types();
            let yes_match = flags.count_intersection(yes_flags);
            let yes_extraneous = flags.count_inverse_intersection(yes_flags);
            if yes_match > best_yes_match
                || (yes_match >= best_yes_match && yes_extraneous < best_yes_extraneous)
            {
                best = Some(set);
                best_yes_match = yes_match;
                best_yes_extraneous = yes_extraneous;
            }
        }
        best
    }

    /// Apply parsed INI key=value properties to this template.
    ///
    /// This is the GameLogic-side equivalent of `parse_object_fields_from_ini`
    /// in the Common crate ThingTemplate.  It handles fields that are specific
    /// to the GameLogic layer (KindOf, MaxHealth, Armor, etc.) and delegates
    /// the rest to the Common-layer parsing.
    ///
    /// C++ Reference: ThingTemplate::s_objectFieldParseTable (ThingTemplate.cpp:90-229)
    pub fn parse_object_fields_from_ini(
        &mut self,
        properties: &std::collections::HashMap<String, String>,
    ) -> Result<(), String> {
        // Parse into a candidate so callers never observe a partially updated
        // template when one field fails, matching C++ initialization failure.
        let mut parsed = self.clone();
        parsed.parse_object_fields_from_ini_in_place(properties)?;
        *self = parsed;
        Ok(())
    }

    fn parse_object_fields_from_ini_in_place(
        &mut self,
        properties: &std::collections::HashMap<String, String>,
    ) -> Result<(), String> {
        for (key, value) in properties {
            let trimmed = value.trim();
            match key.as_str() {
                // --- Vision / shroud ---
                "VisionRange" => {
                    self.vision_range = parse_ini_real(key, trimmed)?;
                }
                "ShroudClearingRange" => {
                    self.shroud_clearing_range = parse_ini_real(key, trimmed)?;
                }
                "ShroudRevealToAllRange" => {
                    self.shroud_reveal_to_all_range = parse_ini_real(key, trimmed)?;
                }

                // --- Build ---
                "BuildCost" => {
                    self.build_cost = parse_ini_int(key, trimmed)?;
                }
                "BuildTime" => {
                    self.build_time = parse_ini_real(key, trimmed)?;
                }
                // C++ ThingTemplate.cpp:106-107 — factory exit rectangle width
                // and extra bib clearance, both plain INI reals.
                "FactoryExitWidth" => {
                    self.factory_exit_width = parse_ini_real(key, trimmed)?;
                }
                "FactoryExtraBibWidth" => {
                    self.factory_extra_bib_width = parse_ini_real(key, trimmed)?;
                }
                "ExperienceRequired" => {
                    let values = trimmed.split_ascii_whitespace().collect::<Vec<_>>();
                    if values.len() < self.experience_required.len() {
                        return Err(format!(
                            "Invalid {key}: expected {} integer entries, got {}",
                            self.experience_required.len(),
                            values.len()
                        ));
                    }
                    for (slot, value) in self.experience_required.iter_mut().zip(values) {
                        *slot = parse_ini_int(key, value)?;
                    }
                }
                "IsTrainable" => {
                    self.is_trainable = game_engine::common::ini::INI::parse_bool(trimmed)
                        .map_err(|_| format!("Invalid {key} boolean: {trimmed}"))?;
                }

                // --- Combat ---
                "ThreatValue" => {
                    self.threat_value = parse_ini_bounded_unsigned(key, trimmed, u16::MAX as i32)?;
                }
                "TransportSlotCount" => {
                    self.transport_slot_count =
                        parse_ini_bounded_unsigned(key, trimmed, u8::MAX as i32)? as UnsignedByte;
                }

                // --- Occlusion ---
                "OcclusionDelay" => {
                    self.occlusion_delay = trimmed
                        .parse::<u32>()
                        .map_err(|_| format!("Invalid {key} value: {trimmed}"))?;
                }

                // --- Energy ---
                "EnergyProduction" => {
                    self.energy_production = parse_ini_int(key, trimmed)?;
                }
                "EnergyBonus" => {
                    self.energy_bonus = parse_ini_int(key, trimmed)?;
                }

                // --- Command set ---
                "CommandSet" => {
                    self.command_set_string = AsciiString::from(trimmed);
                }

                // --- KindOf ---
                "KindOf" => {
                    // Parse KindOf flags. C++ INI accepts whitespace-separated lists;
                    // existing Rust data also allowed pipe separators.
                    // C++ uses KindOfMaskType::parseFromINI
                    self.kind_of_flags.clear();
                    for token in trimmed.split(|c: char| c == '|' || c.is_ascii_whitespace()) {
                        let t = token.trim();
                        if t.is_empty() {
                            continue;
                        }
                        if let Some(kind) = kindof_from_name(t) {
                            self.kind_of_flags.push(kind);
                        }
                    }
                }

                // --- Voice events (C++ TTAUDIO_voice*) ---
                // Parsed via INI::parseDynamicAudioEventRTS in C++
                key @ "VoiceSelect"
                | key @ "VoiceGroupSelect"
                | key @ "VoiceMove"
                | key @ "VoiceAttack"
                | key @ "VoiceEnter"
                | key @ "VoiceFear"
                | key @ "VoiceSelectElite"
                | key @ "VoiceCreated"
                | key @ "VoiceTaskUnable"
                | key @ "VoiceTaskComplete"
                | key @ "VoiceMeetEnemy"
                | key @ "VoiceGarrison"
                | key @ "VoiceDefect"
                | key @ "VoiceAttackSpecial"
                | key @ "VoiceAttackAir"
                | key @ "VoiceGuard" => {
                    self.set_voice_from_ini(key, trimmed);
                }

                // --- Sound events (C++ TTAUDIO_sound*) ---
                // Parsed via INI::parseDynamicAudioEventRTS in C++
                key @ "SoundMoveStart"
                | key @ "SoundMoveStartDamaged"
                | key @ "SoundMoveLoop"
                | key @ "SoundMoveLoopDamaged"
                | key @ "SoundAmbient"
                | key @ "SoundAmbientDamaged"
                | key @ "SoundAmbientReallyDamaged"
                | key @ "SoundAmbientRubble"
                | key @ "SoundStealthOn"
                | key @ "SoundStealthOff"
                | key @ "SoundCreated"
                | key @ "SoundOnDamaged"
                | key @ "SoundOnReallyDamaged"
                | key @ "SoundEnter"
                | key @ "SoundExit"
                | key @ "SoundPromotedVeteran"
                | key @ "SoundPromotedElite"
                | key @ "SoundPromotedHero"
                | key @ "SoundFallingFromPlane" => {
                    self.set_sound_from_ini(key, trimmed);
                }

                // --- ArmorSet sub-blocks are handled separately ---
                // --- UnitSpecificSounds / UnitSpecificFX sub-blocks are handled separately ---

                // Everything else is silently ignored
                _ => {}
            }
        }
        Ok(())
    }
}

fn parse_ini_int(key: &str, value: &str) -> Result<Int, String> {
    game_engine::common::ini::parse_decimal_integer_prefix(value)
        .ok_or_else(|| format!("Invalid {key} integer: {value}"))
}

fn parse_ini_bounded_unsigned(key: &str, value: &str, max: Int) -> Result<UnsignedInt, String> {
    let parsed = parse_ini_int(key, value)?;
    if !(0..=max).contains(&parsed) {
        return Err(format!("Invalid {key} value: {value}"));
    }
    Ok(parsed as UnsignedInt)
}

fn parse_ini_real(key: &str, value: &str) -> Result<Real, String> {
    value
        .parse::<Real>()
        .map_err(|_| format!("Invalid {key} real: {value}"))
}

impl Default for DefaultThingTemplate {
    fn default() -> Self {
        Self::new("DefaultThing".to_string())
    }
}

impl ThingTemplate for DefaultThingTemplate {
    fn get_name(&self) -> &AsciiString {
        &self.name
    }

    fn get_template_geometry_info(&self) -> GeometryInfo {
        self.geometry_info.clone()
    }

    fn calc_vision_range(&self) -> Real {
        self.vision_range
    }

    fn calc_shroud_clearing_range(&self) -> Real {
        self.shroud_clearing_range
    }

    fn get_command_set_string(&self) -> &AsciiString {
        &self.command_set_string
    }

    fn get_per_unit_sound(&self, name: &str) -> Option<crate::common::audio::AudioEventRts> {
        self.per_unit_sounds.get(name).cloned()
    }

    fn get_voice_attack(&self) -> crate::common::audio::AudioEventRts {
        self.voice_attack.clone()
    }

    fn get_voice_attack_special(&self) -> crate::common::audio::AudioEventRts {
        self.voice_attack_special.clone()
    }

    fn get_voice_attack_air(&self) -> crate::common::audio::AudioEventRts {
        self.voice_attack_air.clone()
    }

    fn is_kind_of(&self, kind: KindOf) -> bool {
        self.kind_of_flags.contains(&kind)
    }

    fn weapon_template_sets(&self) -> &[EngineWeaponTemplateSet] {
        &[]
    }

    fn find_armor_template_set(&self, flags: &ArmorSetBitFlags) -> Option<&ArmorTemplateSet> {
        DefaultThingTemplate::find_armor_template_set(self, flags)
    }

    fn get_build_cost(&self) -> Int {
        self.build_cost
    }

    fn get_experience_required(&self, level: usize) -> Int {
        self.experience_required.get(level).copied().unwrap_or(0)
    }

    fn is_trainable(&self) -> bool {
        self.is_trainable
    }

    fn get_occlusion_delay(&self) -> u32 {
        self.occlusion_delay
    }

    fn calc_cost_to_build(&self, player: Option<&dyn std::any::Any>) -> Int {
        // C++ ThingTemplate.cpp:1506-1509 `if (!player) return 0;` — a playerless
        // quote is zero, not the sticker price; callers must pass the player to
        // see faction/KindOf/handicap modifiers.
        let Some(player) = player.and_then(|p| p.downcast_ref::<crate::player::Player>()) else {
            return 0;
        };

        let mut mods =
            generals_sim::production::build_cost::PlayerBuildModifiers::default();
        mods.production_cost_change_percent =
            player.get_production_cost_change_percent(self.get_name().as_str());
        mods.handicap_cost_multiplier =
            player.get_handicap().get_cost_multiplier_for_template(self);
        mods.production_cost_change_by_kind =
            player.get_production_cost_change_based_on_kind_of(self.kind_of_mask());

        // CPP calcCostToBuild has no GlobalData dependency; only build time
        // needs the power/factory rules. Cost reads the borrowed Player alone.
        let calc = generals_sim::production::build_cost::BuildCostCalculator::new();
        calc.calc_cost_to_build(self.get_build_cost(), &mods)
    }

    fn calc_time_to_build(&self, player: Option<&dyn std::any::Any>) -> Int {
        let Some(player) = player.and_then(|p| p.downcast_ref::<crate::player::Player>()) else {
            return (self.get_build_time() * crate::common::LOGICFRAMES_PER_SECOND as f32).round()
                as Int;
        };

        let mut mods =
            generals_sim::production::build_cost::PlayerBuildModifiers::default();
        mods.production_time_change_percent =
            player.get_production_time_change_percent(self.get_name().as_str());
        mods.handicap_time_multiplier = player
            .get_handicap()
            .get_build_time_multiplier_for_template(self);
        mods.energy_supply_ratio = player.get_energy().supply_ratio();
        mods.production_cost_change_by_kind =
            player.get_production_cost_change_based_on_kind_of(self.kind_of_mask());
        #[cfg(any(debug_assertions, feature = "internal", feature = "allow_debug_cheats"))]
        {
            mods.builds_instantly = player.builds_instantly();
        }

        let global_mods =
            crate::object::production::module_build_rules();
        let calc =
            generals_sim::production::build_cost::BuildCostCalculator::with_modifiers(
                global_mods,
            );
        // C++ ThingTemplate.cpp:1557-1572 multiple-factory speed-up: count the
        // build facility template for rally-point production instead of the
        // previous unconditional `None` context.
        let facility_context = crate::helpers::TheThingFactory::build_facility_context_for(
            self.get_name().as_str(),
            player,
        );
        calc.calc_time_to_build(self.get_build_time(), &mods, facility_context.as_ref()) as Int
    }

    fn get_build_time(&self) -> Real {
        self.build_time
    }

    fn get_factory_exit_width(&self) -> Real {
        self.factory_exit_width
    }

    fn get_factory_extra_bib_width(&self) -> Real {
        self.factory_extra_bib_width
    }

    fn get_threat_value(&self) -> UnsignedInt {
        self.threat_value
    }

    fn get_crusher_level(&self) -> u32 {
        self.crusher_level
    }

    fn get_crushable_level(&self) -> u32 {
        self.crushable_level
    }

    fn get_raw_transport_slot_count(&self) -> UnsignedByte {
        self.transport_slot_count
    }

    fn get_shroud_reveal_to_all_range(&self) -> Real {
        self.shroud_reveal_to_all_range
    }

    fn get_max_health(&self) -> Real {
        self.max_health
    }

    fn get_energy_production(&self) -> Int {
        self.energy_production
    }

    fn get_energy_bonus(&self) -> Int {
        self.energy_bonus
    }

    fn get_per_unit_fx(&self, name: &str) -> Option<crate::common::audio::AudioEventRts> {
        self.per_unit_fx.get(name).cloned()
    }

    // --- Voice events ---
    fn get_voice_select(&self) -> crate::common::audio::AudioEventRts {
        self.voice_select.clone()
    }

    fn get_voice_group_select(&self) -> crate::common::audio::AudioEventRts {
        self.voice_group_select.clone()
    }

    fn get_voice_move(&self) -> crate::common::audio::AudioEventRts {
        self.voice_move.clone()
    }

    fn get_voice_enter(&self) -> crate::common::audio::AudioEventRts {
        self.voice_enter.clone()
    }

    fn get_voice_fear(&self) -> crate::common::audio::AudioEventRts {
        self.voice_fear.clone()
    }

    fn get_voice_select_elite(&self) -> crate::common::audio::AudioEventRts {
        self.voice_select_elite.clone()
    }

    fn get_voice_created(&self) -> crate::common::audio::AudioEventRts {
        self.voice_created.clone()
    }

    fn get_voice_task_unable(&self) -> crate::common::audio::AudioEventRts {
        self.voice_task_unable.clone()
    }

    fn get_voice_task_complete(&self) -> crate::common::audio::AudioEventRts {
        self.voice_task_complete.clone()
    }

    fn get_voice_meet_enemy(&self) -> crate::common::audio::AudioEventRts {
        self.voice_meet_enemy.clone()
    }

    fn get_voice_garrison(&self) -> crate::common::audio::AudioEventRts {
        self.voice_garrison.clone()
    }

    fn get_voice_defect(&self) -> crate::common::audio::AudioEventRts {
        self.voice_defect.clone()
    }

    fn get_voice_guard(&self) -> crate::common::audio::AudioEventRts {
        self.voice_guard.clone()
    }

    // --- Sound events ---
    fn get_sound_move_start(&self) -> crate::common::audio::AudioEventRts {
        self.sound_move_start.clone()
    }

    fn get_sound_move_start_damaged(&self) -> crate::common::audio::AudioEventRts {
        self.sound_move_start_damaged.clone()
    }

    fn get_sound_move_loop(&self) -> crate::common::audio::AudioEventRts {
        self.sound_move_loop.clone()
    }

    fn get_sound_move_loop_damaged(&self) -> crate::common::audio::AudioEventRts {
        self.sound_move_loop_damaged.clone()
    }

    fn get_sound_stealth_on(&self) -> crate::common::audio::AudioEventRts {
        self.sound_stealth_on.clone()
    }

    fn get_sound_stealth_off(&self) -> crate::common::audio::AudioEventRts {
        self.sound_stealth_off.clone()
    }

    fn get_sound_created(&self) -> crate::common::audio::AudioEventRts {
        self.sound_created.clone()
    }

    fn get_sound_on_damaged(&self) -> crate::common::audio::AudioEventRts {
        self.sound_on_damaged.clone()
    }

    fn get_sound_on_really_damaged(&self) -> crate::common::audio::AudioEventRts {
        self.sound_on_really_damaged.clone()
    }

    fn get_sound_enter(&self) -> crate::common::audio::AudioEventRts {
        self.sound_enter.clone()
    }

    fn get_sound_exit(&self) -> crate::common::audio::AudioEventRts {
        self.sound_exit.clone()
    }

    fn get_sound_promoted_veteran(&self) -> crate::common::audio::AudioEventRts {
        self.sound_promoted_veteran.clone()
    }

    fn get_sound_promoted_elite(&self) -> crate::common::audio::AudioEventRts {
        self.sound_promoted_elite.clone()
    }

    fn get_sound_promoted_hero(&self) -> crate::common::audio::AudioEventRts {
        self.sound_promoted_hero.clone()
    }

    fn get_sound_falling(&self) -> crate::common::audio::AudioEventRts {
        self.sound_falling.clone()
    }
}

#[cfg(test)]
mod default_template_parse_tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn malformed_experience_required_is_fallible_and_does_not_publish_partial_fields() {
        let mut template = DefaultThingTemplate::new("TemplateParseAtomicity".into());
        template.build_cost = 125;
        template.experience_required = [10, 20, 30, 40];
        let malformed = HashMap::from([
            ("BuildCost".to_string(), "900".to_string()),
            (
                "ExperienceRequired".to_string(),
                "0 nope 200 300".to_string(),
            ),
        ]);

        let error = template
            .parse_object_fields_from_ini(&malformed)
            .expect_err("malformed C++ scanInt token must reject the template");

        assert!(error.contains("ExperienceRequired"));
        assert_eq!(template.build_cost, 125);
        assert_eq!(template.experience_required, [10, 20, 30, 40]);

        for (key, value) in [
            ("ThreatValue", "-1"),
            ("ThreatValue", "65536"),
            ("ThreatValue", "2147483648"),
            ("TransportSlotCount", "-1"),
            ("TransportSlotCount", "256"),
            ("TransportSlotCount", "2147483648"),
        ] {
            let invalid = HashMap::from([(key.to_string(), value.to_string())]);
            assert!(
                template.parse_object_fields_from_ini(&invalid).is_err(),
                "{key} must reject {value}"
            );
        }

        let missing = HashMap::from([("ExperienceRequired".to_string(), "1 2 3".to_string())]);
        assert!(template.parse_object_fields_from_ini(&missing).is_err());

        let valid = HashMap::from([
            (
                "ExperienceRequired".to_string(),
                "+1tail -2suffix 3 4 ignored-fifth".to_string(),
            ),
            ("ThreatValue".to_string(), "+42tail".to_string()),
            ("TransportSlotCount".to_string(), "255suffix".to_string()),
        ]);
        template.parse_object_fields_from_ini(&valid).unwrap();
        assert_eq!(template.experience_required, [1, -2, 3, 4]);
        assert_eq!(template.threat_value, 42);
        assert_eq!(template.transport_slot_count, 255);
    }
}
