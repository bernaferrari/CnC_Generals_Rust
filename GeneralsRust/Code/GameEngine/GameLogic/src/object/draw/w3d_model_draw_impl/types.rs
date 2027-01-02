pub(crate) use game_engine::common::thing::draw_module_data::AnimMode;
pub(crate) use game_engine::common::thing::draw_module_data::HideShowSubObjInfo;
pub(crate) use game_engine::common::thing::draw_module_data::ModelConditionInfo;
pub(crate) use game_engine::common::thing::draw_module_data::ParticleSysBoneInfo;
pub(crate) use game_engine::common::thing::draw_module_data::PristineBoneInfo;

#[derive(Debug, Clone, PartialEq)]
struct ParticleSysTracker {
    id: u32,
    bone_index: i32,
    bone_name: AsciiString,
    installed_row: Option<usize>,
}

pub(crate) type PristineBoneLookupHook =
    std::sync::Arc<dyn Fn(&str, Real, i32, &str) -> Option<(i32, Matrix3D)> + Send + Sync>;

/// Register a W3D backend that can pose a state model and return a bone.
/// `frame == -1` means last clip frame. `None` unregisters.
pub fn register_pristine_bone_lookup_hook_in(
    services: &crate::system::engine_stores::WorldServices,
    hook: Option<PristineBoneLookupHook>,
) {
    services.set_pristine_bone_lookup_hook(hook);
}

pub(crate) type SubObjectNameHook = std::sync::Arc<dyn Fn(&str) -> Vec<String> + Send + Sync>;

/// Register a W3D backend that lists HLOD child mesh names for a model.
/// `None` unregisters. Headlight hiding uses this; it is not a save field.
pub fn register_sub_object_name_hook_in(
    services: &crate::system::engine_stores::WorldServices,
    hook: Option<SubObjectNameHook>,
) {
    services.set_sub_object_name_hook(hook);
}

pub fn has_sub_object_name_hook_in(
    services: &crate::system::engine_stores::WorldServices,
) -> bool {
    services.has_sub_object_name_hook()
}

pub(crate) type ModelBoundsHook =
    std::sync::Arc<dyn Fn(&str) -> Option<([f32; 3], [f32; 3])> + Send + Sync>;

pub fn register_model_bounds_hook_in(
    services: &crate::system::engine_stores::WorldServices,
    hook: Option<ModelBoundsHook>,
) {
    services.set_model_obj_bounds_hook(hook);
}

pub fn has_model_bounds_hook_in(
    services: &crate::system::engine_stores::WorldServices,
) -> bool {
    services.has_model_obj_bounds_hook()
}
