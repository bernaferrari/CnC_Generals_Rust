////////////////////////////////////////////////////////////////////////////////
//																			//
//  (c) 2001-2003 Electronic Arts Inc.										//
//																			//
////////////////////////////////////////////////////////////////////////////////

//! Thing templates are a 'roadmap' to creating things
//! Contains all the data needed to construct objects and drawables

use crate::common::bit_flags::{
    ArmorSetBitFlags, BitFlags, WeaponSetBitFlags, create_armor_set_flags, create_weapon_set_flags,
};
use crate::common::ini::INI;
use crate::common::ini::ini_mapped_image::{Image, get_mapped_image_collection};

mod accessors;
mod equipment_and_locomotor;
mod ini_parse;
mod lifecycle;
mod module_fields;
mod module_info;
mod object_fields;
mod receiving_candidate;
mod template_sets;
mod types;

#[cfg(test)]
use ini_parse::{parse_build_completion, parse_buildable_status, parse_editor_sorting, parse_shadow_type};
#[cfg(test)]
use module_fields::lookup_module_interface_mask;
pub use module_info::{
    CopiedModulePolicy, ModuleDescriptor, ModuleDescriptorSet, ModuleInfo, ModuleInfoEntry,
    ModuleNugget,
};
use module_info::ModuleParseMode;
use object_fields::{
    CPP_OBJECT_FIELDS, has_object_field, is_cpp_object_field, is_module_object_field,
    is_module_operation_field, object_properties_in_declaration_order, property_base_key,
    property_repeat_index,
};
pub use receiving_candidate::{
    AdmittedReceivingTemplate, ReceivingTemplateCandidate, ReceivingTemplateKind,
    ReceivingTemplateSummary,
};
pub use template_sets::{ArmorTemplateSet, WeaponSetDefinition, WeaponTemplateSet};
pub(crate) use template_sets::{
    parse_bool_field, parse_u32_field, split_weapon_condition_tokens,
};
use template_sets::{
    apply_flag_tokens, collect_indexed_subblocks, collect_named_subblock_fields,
    indexed_subblock_field_order, parse_command_source_mask, parse_kindof_mask,
    parse_slot_prefixed_value,
};
pub use types::{
    AudioArray, BuildCompletionType, BuildableStatus, EditorSortingType, LEVEL_COUNT,
    MAX_UPGRADE_CAMEO_UPGRADES, PerUnitFxMap, PerUnitSoundMap, RadarPriorityType, ShadowType,
    ThingTemplateAudioType, WEAPON_SLOT_COUNT,
};
use types::{USE_EXP_VALUE_FOR_SKILL_VALUE, object_audio_field_type};

use crate::common::thing::module::{BaseModuleData, CapturedModuleData};
use crate::common::thing::module_factory::{
    ModuleFactory, ReceivingModuleError, get_module_factory,
};
use crate::common::thing::sparse_match_finder::{
    SparseBitSet, SparseMatchCandidate, SparseMatchFinder,
};
use crate::common::{audio::AudioEventRts, global_data, name_key_generator::NameKeyGenerator, rts::{AsciiString, Color, NameKeyType, ProductionPrerequisite, Real, SCIENCE_INVALID, UnicodeString, UnsignedByte, UnsignedShort, get_science_store}, system::{Overridable, geometry::{GeometryInfo, GeometryType}}, thing::module::{ModuleData, ModuleDataHandle, ModuleInterfaceType, ModuleType}};
use parking_lot::RwLock;
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Weak},
};

#[path = "object_ini_fields.rs"]
mod object_ini_fields;
pub use object_ini_fields::{ObjectIniField, ObjectIniFields};

#[cfg(test)]
#[path = "builtin_module_mask_lookup_tests.rs"]
mod builtin_module_mask_lookup_tests;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

/// ReceivingModuleContent owns base/current versions directly. Only detached
/// compatibility factories need a mutable C++ Overridable link. Cloning a real
/// compatibility template must still share that link with its existing readers.
#[derive(Debug, Clone)]
enum TemplateOverrideLink {
    Frozen,
    Compatibility(Arc<RwLock<Option<Arc<ThingTemplate>>>>),
}

/// Interior-mutable build-facility flag matching C++ `ThingTemplate::resolveNames`
/// (`ThingTemplate.cpp:1263-1264`), which marks referenced master templates via
/// `const_cast<ThingTemplate*>(tmpls[j])->m_isBuildFacility = true`.
/// Cloning copies the current value into an independent flag so forks/overrides
/// never leak mutations across worlds.
#[derive(Debug)]
struct BuildFacilityFlag(std::sync::atomic::AtomicBool);

impl BuildFacilityFlag {
    fn new(value: bool) -> Self {
        Self(std::sync::atomic::AtomicBool::new(value))
    }

    fn get(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Acquire)
    }

    fn set(&self, value: bool) {
        self.0.store(value, std::sync::atomic::Ordering::Release);
    }
}

impl Clone for BuildFacilityFlag {
    fn clone(&self) -> Self {
        Self::new(self.get())
    }
}

// Thing template - contains all data needed to create things
#[derive(Debug, Clone)]
pub struct ThingTemplate {
    // Identification
    template_id: UnsignedShort,
    name_string: AsciiString,
    next_thing_template: Option<Arc<ThingTemplate>>,
    detached_next: Option<(
        Weak<super::thing_factory::DetachedTemplateView>,
        AsciiString,
    )>,
    next_override: TemplateOverrideLink,
    is_override: bool,
    reskinned_from: Option<Arc<ThingTemplate>>,

    // Display properties
    display_name: UnicodeString,
    display_color: Color,
    editor_sorting: EditorSortingType,

    // Physical properties
    geometry_info: GeometryInfo,
    asset_scale: Real,
    instance_scale_fuzziness: Real,

    // Audio
    audioarray: AudioArray,
    per_unit_sounds: PerUnitSoundMap,
    per_unit_fx: PerUnitFxMap,

    // Module information
    behavior_module_info: ModuleInfo,
    draw_module_info: ModuleInfo,
    client_update_module_info: ModuleInfo,

    // Build and prerequisite data
    prereq_info: Vec<ProductionPrerequisite>,
    build_variations: Vec<AsciiString>,
    build_cost: UnsignedShort,
    build_time: Real,
    refund_value: UnsignedShort,
    buildable: BuildableStatus,
    build_completion: BuildCompletionType,
    is_build_facility: BuildFacilityFlag,
    is_prerequisite: bool,
    is_forbidden: bool,

    // Gameplay properties
    kindof: u128, // KindOfMask.bits() full width so bits >= 64 survive
    default_owning_side: AsciiString,
    command_set_string: AsciiString,
    skill_point_values: [i32; LEVEL_COUNT],
    experience_values: [i32; LEVEL_COUNT],
    experience_required: [i32; LEVEL_COUNT],
    is_trainable: bool,
    enter_guard: bool,
    hijack_guard: bool,

    // Visual properties
    selected_portrait_image: Option<Image>,
    button_image: Option<Image>,

    selected_portrait_image_name: AsciiString,
    button_image_name: AsciiString,
    upgrade_cameo_upgrade_names: [AsciiString; MAX_UPGRADE_CAMEO_UPGRADES],

    // Shadow properties
    shadow_type: ShadowType,
    shadow_size_x: Real,
    shadow_size_y: Real,
    shadow_offset_x: Real,
    shadow_offset_y: Real,
    shadow_texture_name: AsciiString,
    occlusion_delay: u32,

    // Tactical properties
    radar_priority: RadarPriorityType,
    transport_slot_count: UnsignedByte,
    fence_width: Real,
    fence_x_offset: Real,
    is_bridge: bool,
    vision_range: Real,
    shroud_clearing_range: Real,
    shroud_reveal_to_all_range: Real,
    placement_view_angle: Real,
    factory_exit_width: Real,
    factory_extra_bib_width: Real,

    // Energy and resources
    energy_production: i32,
    energy_bonus: i32,

    // Combat properties
    weapon_template_sets: Vec<WeaponTemplateSet>,
    weapon_template_set_finder: SparseMatchFinder<WeaponTemplateSet, WeaponSetBitFlags>,
    armor_template_sets: Vec<ArmorTemplateSet>,
    armor_template_set_finder: SparseMatchFinder<ArmorTemplateSet, ArmorSetBitFlags>,
    threat_value: UnsignedShort,
    max_simultaneous_of_type: UnsignedShort,
    max_simultaneous_link_key: NameKeyType,
    max_simultaneous_determined_by_superweapon_restriction: bool,
    crusher_level: UnsignedByte,
    crushable_level: UnsignedByte,
    structure_rubble_height: UnsignedByte,

    armor_copied_from_default: bool,
    weapons_copied_from_default: bool,
    module_parsing_mode: ModuleParseMode,
    module_being_replaced_name: AsciiString,
    module_being_replaced_tag: AsciiString,
    /// Top-level `Locomotor = SET_NORMAL Foo` entries (C++ AIUpdateModuleData).
    locomotor_sets: HashMap<String, Vec<AsciiString>>,

    #[cfg(feature = "load_test_assets")]
    lta_name: AsciiString,
}

#[cfg(test)]
#[path = "module_declaration_order_tests.rs"]
mod module_declaration_order_tests;

#[cfg(test)]
#[path = "module_operation_order_tests.rs"]
mod module_operation_order_tests;

#[cfg(test)]
#[path = "thing_template/frozen_override_tests.rs"]
mod frozen_override_tests;

#[cfg(test)]
mod locomotor_parse_policy_owner_tests;
