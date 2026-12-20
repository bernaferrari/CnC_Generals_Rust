pub use game_engine::common::thing::draw_module_data::{
    AnimMode, HideShowSubObjInfo, ModelConditionInfo, ParticleSysBoneInfo, PristineBoneInfo,
    TurretInfo, W3DAnimationInfo, WeaponBarrelInfo,
};

#[derive(Debug, Clone, PartialEq)]
struct ParticleSysTracker {
    id: u32,
    bone_index: i32,
    bone_name: AsciiString,
    installed_row: Option<usize>,
}

/// Runtime validation helpers that read `WorldServices`'s pristine-bone hook.
pub(crate) trait ModelConditionInfoRuntimeExt {
    fn validate_runtime_caches(&mut self, extra_public_bones: &[AsciiString]);
    fn validate_runtime_caches_scaled(&mut self, extra_public_bones: &[AsciiString], scale: Real);
}

impl ModelConditionInfoRuntimeExt for ModelConditionInfo {
    fn validate_runtime_caches(&mut self, extra_public_bones: &[AsciiString]) {
        self.validate_runtime_caches_scaled(extra_public_bones, 1.0);
    }

    fn validate_runtime_caches_scaled(&mut self, extra_public_bones: &[AsciiString], scale: Real) {
        self.validate_runtime_caches_scaled_with_lookup(
            extra_public_bones,
            scale,
            &mut lookup_pristine_bone,
        );
    }
}

pub type PristineBoneLookupHook =
    std::sync::Arc<dyn Fn(&str, Real, i32, &str) -> Option<(i32, Matrix3D)> + Send + Sync>;

/// Register a W3D backend that can pose a state model and return a bone.
/// `frame == -1` means last clip frame. `None` unregisters.
pub fn register_pristine_bone_lookup_hook_in(
    services: &crate::system::engine_stores::WorldServices,
    hook: Option<PristineBoneLookupHook>,
) {
    services.set_pristine_bone_lookup_hook(hook);
}

pub fn register_pristine_bone_lookup_hook(hook: Option<PristineBoneLookupHook>) {
    let services = crate::system::engine_stores::active_services();
    register_pristine_bone_lookup_hook_in(&services, hook);
}

pub type SubObjectNameHook = std::sync::Arc<dyn Fn(&str) -> Vec<String> + Send + Sync>;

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

pub fn register_sub_object_name_hook(hook: Option<SubObjectNameHook>) {
    let services = crate::system::engine_stores::active_services();
    register_sub_object_name_hook_in(&services, hook);
}

pub(crate) fn lookup_sub_object_names(model: &str) -> Vec<String> {
    let Some(services) = crate::system::engine_stores::try_active_services() else {
        return Vec::new();
    };
    let Some(hook) = services.sub_object_name_hook() else {
        return Vec::new();
    };
    hook(model)
}

pub type ModelBoundsHook =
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

pub(crate) fn lookup_model_obj_bounds(model: &str) -> Option<([f32; 3], [f32; 3])> {
    let services = crate::system::engine_stores::try_active_services()?;
    let hook = services.model_obj_bounds_hook()?;
    hook(model)
}

fn lookup_pristine_bone(
    model: &str,
    scale: Real,
    frame: i32,
    bone_name: &str,
) -> Option<(i32, Matrix3D)> {
    let services = crate::system::engine_stores::try_active_services()?;
    let hook = services.pristine_bone_lookup_hook()?;
    hook(model, scale, frame, bone_name)
}
