//! `ThingTemplate` constructors, property getters, KindOf queries, and audio getters.
use super::*;

/// Full-width KindOf mask from named flags (bits >= 64 stay set).
fn kindof_mask_from(flags: crate::common::system::kind_of::KindOfMask) -> u128 {
    flags.bits()
}

impl ThingTemplate {
    pub fn get_fence_width(&self) -> Real {
        self.fence_width
    }

    pub fn get_fence_x_offset(&self) -> Real {
        self.fence_x_offset
    }

    /// C++ `ThingTemplate::getRawTransportSlotCount` — the parsed
    /// `TransportSlotCount` INI field.
    pub fn get_raw_transport_slot_count(&self) -> UnsignedByte {
        self.transport_slot_count
    }

    pub fn new() -> Self {
        let link = Arc::new(RwLock::new(None));
        Self::with_override_link(TemplateOverrideLink::Compatibility(link))
    }

    /// Receiving versions are selected by their catalog, without a compatible
    /// factory's independently mutable override-link allocation.
    pub(in super::super) fn new_receiving() -> Self {
        Self::with_override_link(TemplateOverrideLink::Frozen)
    }

    fn with_override_link(next_override: TemplateOverrideLink) -> Self {
        Self {
            template_id: 0,
            name_string: AsciiString::new(),
            next_thing_template: None,
            detached_next: None,
            next_override,
            is_override: false,
            reskinned_from: None,

            display_name: UnicodeString::new(),
            display_color: Color::white(),
            editor_sorting: EditorSortingType::None,

            geometry_info: GeometryInfo::new(GeometryType::Sphere, false, 1.0, 1.0, 1.0),
            asset_scale: 1.0,
            instance_scale_fuzziness: 0.0,

            audioarray: AudioArray::new(),
            per_unit_sounds: HashMap::new(),
            per_unit_fx: HashMap::new(),

            behavior_module_info: ModuleInfo::new(),
            draw_module_info: ModuleInfo::new(),
            client_update_module_info: ModuleInfo::new(),

            prereq_info: Vec::new(),
            build_variations: Vec::new(),
            build_cost: 0,
            build_time: 1.0,
            refund_value: 0,
            buildable: BuildableStatus::Yes,
            build_completion: BuildCompletionType::AppearsAtRallyPoint,
            is_build_facility: BuildFacilityFlag::new(false),
            is_prerequisite: false,
            is_forbidden: false,

            kindof: 0,
            default_owning_side: AsciiString::new(),
            command_set_string: AsciiString::new(),
            skill_point_values: [USE_EXP_VALUE_FOR_SKILL_VALUE; LEVEL_COUNT],
            experience_values: [0; LEVEL_COUNT],
            experience_required: [0; LEVEL_COUNT],
            is_trainable: false,
            enter_guard: false,
            hijack_guard: false,

            selected_portrait_image: None,
            button_image: None,

            selected_portrait_image_name: AsciiString::new(),
            button_image_name: AsciiString::new(),
            upgrade_cameo_upgrade_names: [
                AsciiString::new(),
                AsciiString::new(),
                AsciiString::new(),
                AsciiString::new(),
                AsciiString::new(),
            ],

            shadow_type: ShadowType::None,
            shadow_size_x: 0.0,
            shadow_size_y: 0.0,
            shadow_offset_x: 0.0,
            shadow_offset_y: 0.0,
            shadow_texture_name: AsciiString::new(),
            occlusion_delay: global_data::read().default_occlusion_delay,

            radar_priority: RadarPriorityType::Invalid,
            transport_slot_count: 0,
            fence_width: 0.0,
            fence_x_offset: 0.0,
            is_bridge: false,
            vision_range: 0.0,
            shroud_clearing_range: -1.0,
            shroud_reveal_to_all_range: -1.0,
            placement_view_angle: 0.0,
            factory_exit_width: 0.0,
            factory_extra_bib_width: 0.0,

            energy_production: 0,
            energy_bonus: 0,

            weapon_template_sets: Vec::new(),
            weapon_template_set_finder: SparseMatchFinder::new(),
            armor_template_sets: Vec::new(),
            armor_template_set_finder: SparseMatchFinder::new(),
            threat_value: 0,
            max_simultaneous_of_type: 0,
            max_simultaneous_link_key: 0,
            max_simultaneous_determined_by_superweapon_restriction: false,
            crusher_level: 0,
            crushable_level: 255,
            structure_rubble_height: 0,

            armor_copied_from_default: false,
            weapons_copied_from_default: false,
            module_parsing_mode: ModuleParseMode::Normal,
            module_being_replaced_name: AsciiString::new(),
            module_being_replaced_tag: AsciiString::new(),
            locomotor_sets: HashMap::new(),

            #[cfg(feature = "load_test_assets")]
            lta_name: AsciiString::new(),
        }
    }

    // Getters
    pub fn get_template_id(&self) -> UnsignedShort {
        self.template_id
    }
    pub fn get_name(&self) -> &AsciiString {
        &self.name_string
    }
    pub fn get_display_name(&self) -> &UnicodeString {
        &self.display_name
    }
    /// C++ ThingTemplate::getSelectedPortraitImage().
    pub fn get_selected_portrait_image(&self) -> Option<&Image> {
        self.selected_portrait_image.as_ref()
    }

    /// C++ ThingTemplate::getButtonImage().
    pub fn get_button_image(&self) -> Option<&Image> {
        self.button_image.as_ref()
    }

    /// C++ `ThingTemplate::getUpgradeCameoName(n)`.
    pub fn get_upgrade_cameo_name(&self, n: usize) -> AsciiString {
        self.upgrade_cameo_upgrade_names
            .get(n)
            .cloned()
            .unwrap_or_default()
    }

    /// Authored `UpgradeCameo1..5` slots in C++ declaration order.
    pub fn upgrade_cameo_names(&self) -> [AsciiString; MAX_UPGRADE_CAMEO_UPGRADES] {
        self.upgrade_cameo_upgrade_names.clone()
    }

    /// Number of production prerequisites attached to this template.
    pub fn get_prereq_count(&self) -> usize {
        self.prereq_info.len()
    }

    /// Access a prerequisite by index.
    pub fn get_prereq(&self, index: usize) -> Option<&ProductionPrerequisite> {
        self.prereq_info.get(index)
    }

    /// Access all prerequisites for this template.
    pub fn get_prereqs(&self) -> &[ProductionPrerequisite] {
        &self.prereq_info
    }

    /// Optional rubble height (0 means use default from global data).
    pub fn structure_rubble_height(&self) -> Option<u8> {
        if self.structure_rubble_height == 0 {
            None
        } else {
            Some(self.structure_rubble_height)
        }
    }

    pub fn get_display_color(&self) -> Color {
        self.display_color
    }
    pub fn get_editor_sorting(&self) -> EditorSortingType {
        self.editor_sorting
    }
    pub fn get_template_geometry_info(&self) -> &GeometryInfo {
        &self.geometry_info
    }
    /// C++ `ThingTemplate::getShadowSizeX`.
    pub fn get_shadow_size_x(&self) -> Real {
        self.shadow_size_x
    }
    /// C++ `ThingTemplate::getShadowSizeY`.
    pub fn get_shadow_size_y(&self) -> Real {
        self.shadow_size_y
    }
    /// C++ `ThingTemplate::getShadowType`.
    pub fn get_shadow_type(&self) -> ShadowType {
        self.shadow_type
    }
    /// C++ `ThingTemplate::getShadowOffsetX`.
    pub fn get_shadow_offset_x(&self) -> Real {
        self.shadow_offset_x
    }
    /// C++ `ThingTemplate::getShadowOffsetY`.
    pub fn get_shadow_offset_y(&self) -> Real {
        self.shadow_offset_y
    }
    /// C++ `ThingTemplate::getShadowTextureName`.
    pub fn get_shadow_texture_name(&self) -> &AsciiString {
        &self.shadow_texture_name
    }

    pub fn calc_vision_range(&self) -> Real {
        // C++ ThingTemplate.h:405 friend_calcVisionRange — raw field, no geometry fallback.
        self.vision_range
    }

    pub fn calc_shroud_clearing_range(&self) -> Real {
        if self.shroud_clearing_range >= 0.0 {
            self.shroud_clearing_range
        } else {
            self.calc_vision_range()
        }
    }

    pub fn get_shroud_reveal_to_all_range(&self) -> Real {
        self.shroud_reveal_to_all_range
    }

    pub fn get_threat_value(&self) -> UnsignedShort {
        self.threat_value
    }

    /// Returns the crushing power rating for this template.
    /// C++ Reference: ThingTemplate.h getCrusherLevel()
    pub fn get_crusher_level(&self) -> UnsignedByte {
        self.crusher_level
    }

    /// Returns the vulnerability to being crushed for this template.
    /// C++ Reference: ThingTemplate.h getCrushableLevel()
    pub fn get_crushable_level(&self) -> UnsignedByte {
        self.crushable_level
    }

    pub fn get_asset_scale(&self) -> Real {
        self.asset_scale
    }
    pub fn get_instance_scale_fuzziness(&self) -> Real {
        self.instance_scale_fuzziness
    }

    pub fn get_behavior_module_info(&self) -> &ModuleInfo {
        &self.behavior_module_info
    }

    /// Returns descriptors for behavior modules defined on this template.
    pub fn behavior_module_descriptors(&self) -> Vec<ModuleDescriptor> {
        self.behavior_module_info.descriptors()
    }
    pub fn get_draw_module_info(&self) -> &ModuleInfo {
        &self.draw_module_info
    }

    pub fn add_draw_module_info(
        &mut self,
        name: AsciiString,
        module_tag: AsciiString,
        data: ModuleDataHandle,
        interface_mask: ModuleInterfaceType,
    ) {
        self.draw_module_info.add_module_info(
            name,
            module_tag,
            data,
            interface_mask.0 as i32,
            false,
            false,
        );
    }

    /// Returns descriptors for draw modules defined on this template.
    pub fn draw_module_descriptors(&self) -> Vec<ModuleDescriptor> {
        self.draw_module_info.descriptors()
    }
    pub fn get_client_update_module_info(&self) -> &ModuleInfo {
        &self.client_update_module_info
    }

    pub fn add_client_update_module_info(
        &mut self,
        name: AsciiString,
        module_tag: AsciiString,
        data: ModuleDataHandle,
        interface_mask: ModuleInterfaceType,
    ) {
        self.client_update_module_info.add_module_info(
            name,
            module_tag,
            data,
            interface_mask.0 as i32,
            false,
            false,
        );
    }

    /// Returns the grouped descriptors for admission into a receiving catalog.
    pub fn module_descriptors(&self) -> ModuleDescriptorSet {
        ModuleDescriptorSet {
            behavior: self.behavior_module_info.descriptors(),
            draw: self.draw_module_info.descriptors(),
            client_update: self.client_update_module_info.descriptors(),
        }
    }

    /// Returns descriptors for client-update modules defined on this template.
    pub fn client_update_module_descriptors(&self) -> Vec<ModuleDescriptor> {
        self.client_update_module_info.descriptors()
    }

    /// Returns descriptors for the requested module type.
    pub fn module_descriptors_for_type(&self, module_type: ModuleType) -> Vec<ModuleDescriptor> {
        self.module_descriptors().for_type(module_type).to_vec()
    }

    pub fn get_build_variations(&self) -> &Vec<AsciiString> {
        &self.build_variations
    }
    pub fn get_build_cost(&self) -> UnsignedShort {
        self.build_cost
    }
    pub fn get_build_time(&self) -> Real {
        self.build_time
    }
    pub fn get_refund_value(&self) -> UnsignedShort {
        self.refund_value
    }
    pub fn get_buildable(&self) -> BuildableStatus {
        self.buildable
    }
    pub fn get_max_simultaneous_of_type(&self) -> u16 {
        self.max_simultaneous_of_type
    }
    pub fn get_max_simultaneous_link_key(&self) -> NameKeyType {
        self.max_simultaneous_link_key
    }

    /// ThingTemplate.h line 520: `UnsignedInt getOcclusionDelay() const`
    pub fn get_occlusion_delay(&self) -> u32 {
        self.occlusion_delay
    }

    pub fn set_occlusion_delay(&mut self, delay: u32) {
        self.occlusion_delay = delay;
    }
    pub fn get_build_completion(&self) -> BuildCompletionType {
        self.build_completion
    }

    pub fn is_build_facility(&self) -> bool {
        self.is_build_facility.get()
    }

    /// Marks this template as a build facility (C++ `ThingTemplate.cpp:1264`
    /// `const_cast<ThingTemplate*>(tmpls[j])->m_isBuildFacility = true`).
    pub fn mark_as_build_facility(&self) {
        self.is_build_facility.set(true);
    }

    /// Get energy production/consumption value
    ///
    /// # C++ Reference
    /// ThingTemplate.h line 525: `Int getEnergyProduction() const`
    ///
    /// Returns:
    /// - Positive values: Building produces power (e.g., power plant = +5)
    /// - Negative values: Building consumes power (e.g., barracks = -1)
    /// - Zero: Building is power-neutral
    pub fn get_energy_production(&self) -> i32 {
        self.energy_production
    }

    /// Get energy bonus value from upgrades
    ///
    /// # C++ Reference
    /// ThingTemplate.h line 526: `Int getEnergyBonus() const`
    ///
    /// This is the extra energy production gained from upgrades.
    /// For example, the American "Control Rods" upgrade to the Cold Fusion
    /// Reactor grants +3 bonus energy production.
    pub fn get_energy_bonus(&self) -> i32 {
        self.energy_bonus
    }

    /// C++ `ThingTemplate.h:374-377` `isKindOf(KindOfType t)` / `KindOf.h:158-161`
    /// `TEST_KINDOFMASK`: `t` is a sequential KindOfType bit index, not a mask.
    /// Values in `0..128` are treated as indices (`1 << t`). Larger values cannot be
    /// KindOfType indices and keep historical mask-AND behavior.
    pub fn is_kind_of(&self, kind: impl Into<u128>) -> bool {
        let kind = kind.into();
        if kind < 128 {
            (self.kindof & (1u128 << kind)) != 0
        } else {
            (self.kindof & kind) != 0
        }
    }

    /// Mask intersection. Use this when the argument is `KindOfMask::bits()`, not a
    /// KindOfType index. C++ `isKindOf` never takes a mask; this is the Rust split.
    pub fn is_kind_of_mask(&self, mask: impl Into<u128>) -> bool {
        (self.kindof & mask.into()) != 0
    }

    pub fn is_kind_of_multi(&self, must_be_set: &u64, must_be_clear: &u64) -> bool {
        let must_be_set = *must_be_set as u128;
        let must_be_clear = *must_be_clear as u128;
        (self.kindof & must_be_set) == must_be_set && (self.kindof & must_be_clear) == 0
    }

    pub fn is_any_kind_of(&self, any_kind_of: &u64) -> bool {
        self.is_any_kind_of_bits(*any_kind_of as u128)
    }

    pub fn is_any_kind_of_bits(&self, any_kind_of: u128) -> bool {
        (self.kindof & any_kind_of) != 0
    }

    pub fn get_kindof_mask(&self) -> u64 {
        self.kindof as u64
    }

    /// Full-width KindOf bits (`KindOfMask::bits()`), including positions >= 64.
    pub fn get_kindof_bits(&self) -> u128 {
        self.kindof
    }

    /// C++ ThingTemplate::getPlacementViewAngle().
    pub fn get_placement_view_angle(&self) -> Real {
        self.placement_view_angle
    }

    /// C++ ThingTemplate::getFactoryExitWidth().
    pub fn get_factory_exit_width(&self) -> Real {
        self.factory_exit_width
    }

    /// C++ ThingTemplate::getFactoryExtraBibWidth().
    pub fn get_factory_extra_bib_width(&self) -> Real {
        self.factory_extra_bib_width
    }

    pub fn get_default_owning_side(&self) -> &AsciiString {
        &self.default_owning_side
    }
    pub fn get_command_set_string(&self) -> &AsciiString {
        &self.command_set_string
    }

    pub fn get_skill_point_value(&self, level: usize) -> i32 {
        let Some(&value) = self.skill_point_values.get(level) else {
            return 0;
        };
        if value == USE_EXP_VALUE_FOR_SKILL_VALUE {
            self.get_experience_value(level)
        } else {
            value
        }
    }

    pub fn get_experience_value(&self, level: usize) -> i32 {
        self.experience_values.get(level).copied().unwrap_or(0)
    }
    pub fn get_experience_required(&self, level: usize) -> i32 {
        self.experience_required.get(level).copied().unwrap_or(0)
    }
    pub fn is_trainable(&self) -> bool {
        self.is_trainable
    }
    /// C++ `ThingTemplate::isBridge()`.
    pub fn is_bridge(&self) -> bool {
        self.is_bridge
    }

    /// C++ ThingTemplate.cpp:384-409 KindOf masks used when clearing default modules.
    pub(super) fn gps_scrambler_inherit_flags(&self) -> (bool, bool, bool) {
        use crate::common::system::kind_of::KindOfMask;
        let immune_mask = kindof_mask_from(
            KindOfMask::AIRCRAFT
                | KindOfMask::SHRUBBERY
                | KindOfMask::OPTIMIZED_TREE
                | KindOfMask::STRUCTURE
                | KindOfMask::DRAWABLE_ONLY
                | KindOfMask::MOB_NEXUS
                | KindOfMask::IGNORED_IN_GUI
                | KindOfMask::CLEARED_BY_BUILD
                | KindOfMask::DEFENSIVE_WALL
                | KindOfMask::BALLISTIC_MISSILE
                | KindOfMask::SUPPLY_SOURCE
                | KindOfMask::BOAT
                | KindOfMask::INERT
                | KindOfMask::BRIDGE
                | KindOfMask::LANDMARK_BRIDGE
                | KindOfMask::BRIDGE_TOWER,
        );
        let candidate_mask = kindof_mask_from(
            KindOfMask::SCORE
                | KindOfMask::VEHICLE
                | KindOfMask::INFANTRY
                | KindOfMask::PORTABLE_STRUCTURE,
        );
        (
            self.is_trainable(),
            self.is_any_kind_of_bits(immune_mask),
            self.is_any_kind_of_bits(candidate_mask),
        )
    }
    pub fn is_enter_guard(&self) -> bool {
        self.enter_guard
    }
    pub fn is_hijack_guard(&self) -> bool {
        self.hijack_guard
    }

    // Audio getters
    pub fn get_voice_select(&self) -> Option<&AudioEventRts> {
        self.audioarray.get(ThingTemplateAudioType::VoiceSelect)
    }

    pub fn get_voice_move(&self) -> Option<&AudioEventRts> {
        self.audioarray.get(ThingTemplateAudioType::VoiceMove)
    }

    pub fn get_voice_enter(&self) -> Option<&AudioEventRts> {
        self.audioarray.get(ThingTemplateAudioType::VoiceEnter)
    }

    pub fn get_voice_garrison(&self) -> Option<&AudioEventRts> {
        self.audioarray.get(ThingTemplateAudioType::VoiceGarrison)
    }

    pub fn get_voice_guard(&self) -> Option<&AudioEventRts> {
        self.audioarray.get(ThingTemplateAudioType::VoiceGuard)
    }

    pub fn get_voice_attack(&self) -> Option<&AudioEventRts> {
        self.audioarray.get(ThingTemplateAudioType::VoiceAttack)
    }

    pub fn get_voice_attack_special(&self) -> Option<&AudioEventRts> {
        self.audioarray
            .get(ThingTemplateAudioType::VoiceAttackSpecial)
    }

    pub fn get_voice_attack_air(&self) -> Option<&AudioEventRts> {
        self.audioarray.get(ThingTemplateAudioType::VoiceAttackAir)
    }

    pub fn get_voice_created(&self) -> Option<&AudioEventRts> {
        self.audioarray.get(ThingTemplateAudioType::VoiceCreated)
    }

    pub fn get_voice_task_complete(&self) -> Option<&AudioEventRts> {
        self.audioarray
            .get(ThingTemplateAudioType::VoiceTaskComplete)
    }

    pub fn get_sound_move_start(&self) -> Option<&AudioEventRts> {
        self.audioarray.get(ThingTemplateAudioType::SoundMoveStart)
    }

    pub fn get_sound_move_start_damaged(&self) -> Option<&AudioEventRts> {
        self.audioarray
            .get(ThingTemplateAudioType::SoundMoveStartDamaged)
    }

    pub fn get_sound_move_loop(&self) -> Option<&AudioEventRts> {
        self.audioarray.get(ThingTemplateAudioType::SoundMoveLoop)
    }

    pub fn get_sound_move_loop_damaged(&self) -> Option<&AudioEventRts> {
        self.audioarray
            .get(ThingTemplateAudioType::SoundMoveLoopDamaged)
    }

    pub fn get_sound_ambient(&self) -> Option<&AudioEventRts> {
        self.audioarray.get(ThingTemplateAudioType::SoundAmbient)
    }

    pub fn get_sound_ambient_damaged(&self) -> Option<&AudioEventRts> {
        self.audioarray
            .get(ThingTemplateAudioType::SoundAmbientDamaged)
    }

    pub fn get_sound_ambient_really_damaged(&self) -> Option<&AudioEventRts> {
        self.audioarray
            .get(ThingTemplateAudioType::SoundAmbientReallyDamaged)
    }

    pub fn get_sound_ambient_rubble(&self) -> Option<&AudioEventRts> {
        self.audioarray
            .get(ThingTemplateAudioType::SoundAmbientRubble)
    }

    /// C++ `ThingTemplate::getVoiceFear` / `TTAUDIO_voiceFear`.
    pub fn get_voice_fear(&self) -> Option<&AudioEventRts> {
        self.audioarray.get(ThingTemplateAudioType::VoiceFear)
    }

    /// C++ `ThingTemplate::getVoiceDefect` / `TTAUDIO_voiceDefect`.
    pub fn get_voice_defect(&self) -> Option<&AudioEventRts> {
        self.audioarray.get(ThingTemplateAudioType::VoiceDefect)
    }

    /// C++ `ThingTemplate::getSoundOnDamaged` / `TTAUDIO_soundOnDamaged`.
    pub fn get_sound_on_damaged(&self) -> Option<&AudioEventRts> {
        self.audioarray.get(ThingTemplateAudioType::SoundOnDamaged)
    }

    /// C++ `ThingTemplate::getSoundOnReallyDamaged` / `TTAUDIO_soundOnReallyDamaged`.
    pub fn get_sound_on_really_damaged(&self) -> Option<&AudioEventRts> {
        self.audioarray
            .get(ThingTemplateAudioType::SoundOnReallyDamaged)
    }

    /// C++ `ThingTemplate::getSoundEnter` / `TTAUDIO_soundEnter`.
    pub fn get_sound_enter(&self) -> Option<&AudioEventRts> {
        self.audioarray.get(ThingTemplateAudioType::SoundEnter)
    }

    /// C++ `ThingTemplate::getSoundExit` / `TTAUDIO_soundExit`.
    pub fn get_sound_exit(&self) -> Option<&AudioEventRts> {
        self.audioarray.get(ThingTemplateAudioType::SoundExit)
    }

    /// C++ `ThingTemplate::getSoundFalling` / `TTAUDIO_soundFalling`.
    pub fn get_sound_falling(&self) -> Option<&AudioEventRts> {
        self.audioarray.get(ThingTemplateAudioType::SoundFalling)
    }

    pub fn audio_event(&self, audio_type: ThingTemplateAudioType) -> Option<&AudioEventRts> {
        self.audioarray.get(audio_type)
    }

    pub fn get_per_unit_sound(&self, sound_name: &AsciiString) -> Option<&AudioEventRts> {
        self.per_unit_sounds.get(sound_name)
    }

    pub fn get_per_unit_fx(
        &self,
        fx_name: &AsciiString,
    ) -> Option<&Arc<crate::common::ini::ini_fx_list::FXList>> {
        self.per_unit_fx.get(fx_name).and_then(|fx| fx.as_ref())
    }
}
