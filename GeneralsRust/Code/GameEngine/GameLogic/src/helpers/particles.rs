// FX list, particle systems, scorch/tree/animation hooks
//
// Split from `helpers.rs` for module-size parity.
// Observable behavior is unchanged.

/// FX list bridge to client-side effect manager (matching C++ TheFXList)
pub struct TheFXList;

pub fn register_fx_list_manager(manager: Arc<dyn FXListManagerInterface>) -> bool {
    register_fx_list_manager_for_active_world(|_| manager)
}

/// Install an FX manager into an explicitly supplied world.
pub fn register_fx_list_manager_on(
    services: &crate::system::engine_stores::WorldServices,
    manager: Arc<dyn FXListManagerInterface>,
) {
    *services.fx_list_manager().lock() = Some(manager);
}

/// Install an FX manager into the active world after constructing it from
/// that same world. Registration is the explicit binding point: the manager
/// may capture narrow world-owned ports, but it never resolves them per call.
pub fn register_fx_list_manager_for_active_world(
    make_manager: impl FnOnce(
        &Arc<crate::system::engine_stores::WorldServices>,
    ) -> Arc<dyn FXListManagerInterface>,
) -> bool {
    let Some(services) = crate::system::engine_stores::try_active_services() else {
        return false;
    };
    let manager = make_manager(&services);
    register_fx_list_manager_on(&services, manager);
    true
}

pub fn get_fx_list_manager() -> Option<Arc<dyn FXListManagerInterface>> {
    let services = crate::system::engine_stores::try_active_services()?;
    fx_list_manager_on(&services)
}

/// Read the FX manager bound to the receiving world without publishing it.
pub fn fx_list_manager_on(
    services: &crate::system::engine_stores::WorldServices,
) -> Option<Arc<dyn FXListManagerInterface>> {
    services.fx_list_manager().lock().clone()
}

impl TheFXList {
    pub fn get() -> Option<&'static Self> {
        static FXLIST: OnceLock<TheFXList> = OnceLock::new();
        Some(FXLIST.get_or_init(|| TheFXList))
    }

    pub fn do_fx_at_position(&self, fx_template: &str, pos: &Coord3D) {
        let Some(manager) = get_fx_list_manager() else {
            return;
        };
        let fx_id = NameKeyGenerator::name_to_key(fx_template) as FXListId;
        manager.do_fx_pos(fx_id, pos, None);
    }

    /// C++ `FXList::doFXPos` with drawable matrix / victim / radius.
    pub fn do_fx_at_position_ex(
        &self,
        fx_template: &str,
        pos: &Coord3D,
        secondary: Option<&Coord3D>,
        primary_speed: f32,
        override_radius: f32,
        matrix: Option<&Matrix3D>,
    ) {
        let Some(manager) = get_fx_list_manager() else {
            return;
        };
        let fx_id = NameKeyGenerator::name_to_key(fx_template) as FXListId;
        manager.do_fx_pos_ex(
            fx_id,
            pos,
            matrix,
            primary_speed,
            secondary,
            override_radius,
        );
    }

    /// C++ `FXList::doFXObj` — object form (orient + AttachToObject + FXListAtBonePos).
    pub fn do_fx_obj(
        &self,
        fx_template: &str,
        primary_id: ObjectID,
        secondary_id: Option<ObjectID>,
    ) {
        let Some(manager) = get_fx_list_manager() else {
            return;
        };
        let fx_id = NameKeyGenerator::name_to_key(fx_template) as FXListId;
        manager.do_fx_obj_with_source(fx_id, primary_id, secondary_id);
    }

    /// Object-form FX from the driving host's synchronous observations.
    pub fn do_fx_for_host_objects(
        &self,
        fx_template: &str,
        primary: &HostFxObjectPose,
        secondary: Option<&HostFxObjectPose>,
    ) {
        let Some(manager) = get_fx_list_manager() else {
            return;
        };
        let fx_id = NameKeyGenerator::name_to_key(fx_template) as FXListId;
        manager.do_fx_for_host_objects(fx_id, primary, secondary);
    }
}

pub use generals_presentation::fx::HostFxObjectPose;

pub(crate) type HostFxPoseMap = game_engine::common::fast_hash::FxHashMap<ObjectID, HostFxObjectPose>;

fn with_host_fx_poses_mut_on<R>(
    services: &crate::system::engine_stores::WorldServices,
    f: impl FnOnce(&mut HostFxPoseMap) -> R,
) -> R {
    let mut map = services.client_visuals().host_fx_poses.lock();
    f(&mut map)
}

fn with_host_fx_poses_mut<R>(f: impl FnOnce(&mut HostFxPoseMap) -> R) -> Option<R> {
    // The standalone adapter reads poses from its current world scope.
    let services = crate::system::engine_stores::try_active_services()?;
    Some(with_host_fx_poses_mut_on(&services, f))
}

/// Stamp a live host object's leftover-space pose for object-form FX.
/// Prefer [`set_host_fx_object_pose_on`] with the driving WorldServices.
pub fn set_host_fx_object_pose(pose: HostFxObjectPose) {
    let _ = with_host_fx_poses_mut(|map| map.insert(pose.id, pose));
}

/// hq-spb88j: write host-FX pose into the owning WorldServices without
/// requiring a whole-operation with_world_services publish.
pub fn set_host_fx_object_pose_on(
    services: &crate::system::engine_stores::WorldServices,
    pose: HostFxObjectPose,
) {
    with_host_fx_poses_mut_on(services, |map| {
        map.insert(pose.id, pose);
    });
}

/// Look up a host object pose published by the live host.
pub fn host_fx_object_pose(id: ObjectID) -> Option<HostFxObjectPose> {
    with_host_fx_poses_mut(|map| map.get(&id).copied()).flatten()
}

/// Drop a published host pose when the live object is gone.
pub fn remove_host_fx_object_pose(id: ObjectID) {
    let _ = with_host_fx_poses_mut(|map| {
        map.remove(&id);
    });
}

/// Particle system manager bridge to the client-side implementation.
pub struct TheParticleSystemManager;

pub fn register_particle_system_manager(manager: Arc<dyn ParticleSystemManagerInterface>) -> bool {
    let Some(services) = crate::system::engine_stores::try_active_services() else {
        return false;
    };
    *lock_or_recover(services.particle_system_manager()) = Some(manager);
    true
}

fn get_particle_system_manager() -> Option<Arc<dyn ParticleSystemManagerInterface>> {
    let services = crate::system::engine_stores::try_active_services()?;
    lock_or_recover(services.particle_system_manager()).clone()
}

pub type ScorchHook = Arc<dyn Fn(&Coord3D, Real, i32) + Send + Sync>;

#[derive(Clone, Debug)]
pub struct TerrainTreeRegistration {
    pub drawable_id: u32,
    pub location: Coord3D,
    pub scale: Real,
    pub angle: Real,
    pub random_scale_amount: Real,
    pub module_data: W3DTreeDrawModuleData,
}

#[derive(Clone, Debug)]
pub enum TerrainTreeEvent {
    Add(TerrainTreeRegistration),
    Remove(u32),
}

/// C++ `W3DGameClient::notifyTerrainObjectMoved` → `unitMoved` payload.
#[derive(Clone, Copy, Debug)]
pub struct TerrainUnitMovedInfo {
    pub object_id: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub dir_x: f32,
    pub dir_y: f32,
    pub major_radius: f32,
    pub minor_radius: f32,
    pub is_box: bool,
    pub crusher_level: i32,
    pub immobile: bool,
    pub frame: u32,
}

pub type TerrainUnitMovedHook = Arc<dyn Fn(TerrainUnitMovedInfo) + Send + Sync>;
pub type TerrainTreeHook = Arc<dyn Fn(TerrainTreeEvent) + Send + Sync>;
/// W3D clip metadata mirrored from the client asset layer. `num_frames` is
/// the real HAnimClass::Get_Num_Frames() of the clip; `duration_ms` is the
/// natural playback duration. Both come from the same chunk header.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnimationMetadata {
    pub duration_ms: Real,
    pub num_frames: i32,
}

pub type AnimationMetadataHook = Arc<dyn Fn(&str) -> Option<AnimationMetadata> + Send + Sync>;

pub fn register_scorch_hook(hook: ScorchHook) -> bool {
    let Some(services) = crate::system::engine_stores::try_active_services() else {
        return false;
    };
    *services.scorch_hook().lock() = Some(hook);
    true
}

fn get_scorch_hook() -> Option<ScorchHook> {
    let services = crate::system::engine_stores::try_active_services()?;
    services.scorch_hook().lock().clone()
}

pub fn register_terrain_tree_hook(hook: TerrainTreeHook) -> bool {
    let Some(services) = crate::system::engine_stores::try_active_services() else {
        return false;
    };
    *services.terrain_tree_hook().lock() = Some(hook);
    true
}

fn get_terrain_tree_hook() -> Option<TerrainTreeHook> {
    let services = crate::system::engine_stores::try_active_services()?;
    services.terrain_tree_hook().lock().clone()
}

pub fn register_terrain_unit_moved_hook(hook: TerrainUnitMovedHook) -> bool {
    let Some(services) = crate::system::engine_stores::try_active_services() else {
        return false;
    };
    *services.terrain_unit_moved_hook().lock() = Some(hook);
    true
}

fn get_terrain_unit_moved_hook() -> Option<TerrainUnitMovedHook> {
    let services = crate::system::engine_stores::try_active_services()?;
    services.terrain_unit_moved_hook().lock().clone()
}

pub fn register_animation_metadata_hook(hook: AnimationMetadataHook) -> bool {
    let Some(services) = crate::system::engine_stores::try_active_services() else {
        return false;
    };
    *services.animation_metadata_hook().lock() = Some(hook);
    true
}

fn get_animation_metadata_hook() -> Option<AnimationMetadataHook> {
    let services = crate::system::engine_stores::try_active_services()?;
    services.animation_metadata_hook().lock().clone()
}

impl TheParticleSystemManager {
    /// Capture the already-installed bridge for one synchronous owner operation.
    /// This is a borrow only; it creates no manager, allocation, or publication.
    pub(crate) fn borrowed_manager(&self) -> Option<Arc<dyn ParticleSystemManagerInterface>> {
        get_particle_system_manager()
    }

    pub fn get() -> Option<&'static Self> {
        static MGR: OnceLock<TheParticleSystemManager> = OnceLock::new();
        Some(MGR.get_or_init(|| TheParticleSystemManager))
    }

    pub fn create_particle_system(&self, template: Option<&str>) -> Option<u32> {
        let manager = get_particle_system_manager()?;
        let name = template?;
        let template_id = manager.find_template(name)?;
        manager.create_particle_system(template_id)
    }

    pub fn find_template(&self, template: &str) -> Option<u32> {
        let manager = get_particle_system_manager()?;
        manager.find_template(template)
    }

    pub fn create_attached_particle_system_id(
        &self,
        template: Option<&str>,
        object_id: ObjectID,
    ) -> Option<u32> {
        let manager = get_particle_system_manager()?;
        let name = template?;
        let template_id = manager.find_template(name)?;
        manager.create_attached_particle_system_id(template_id, object_id)
    }

    pub fn set_particle_system_position(&self, id: u32, position: &Coord3D) {
        if let Some(manager) = get_particle_system_manager() {
            manager.set_particle_system_position(id, position);
        }
    }

    pub fn get_particle_system_position(&self, id: u32) -> Option<Coord3D> {
        let manager = get_particle_system_manager()?;
        manager.get_particle_system_position(id)
    }

    pub fn attach_particle_system_to_object(&self, id: u32, object_id: ObjectID) {
        if let Some(manager) = get_particle_system_manager() {
            manager.attach_particle_system_to_object(id, object_id);
        }
    }

    pub fn attach_particle_system_to_drawable(&self, id: u32, drawable_id: ObjectID) {
        if let Some(manager) = get_particle_system_manager() {
            manager.attach_particle_system_to_drawable(id, drawable_id);
        }
    }

    pub fn set_particle_system_transform(&self, id: u32, transform: &Matrix3D) {
        if let Some(manager) = get_particle_system_manager() {
            manager.set_particle_system_transform(id, transform);
        }
    }

    pub fn destroy_particle_system(&self, id: u32) {
        if let Some(manager) = get_particle_system_manager() {
            manager.destroy_particle_system(id);
        }
    }

    pub fn destroy_attached_systems(&self, object_id: ObjectID) {
        if let Some(manager) = get_particle_system_manager() {
            manager.destroy_attached_systems(object_id);
        }
    }

    pub fn start_particle_system(&self, id: u32) {
        if let Some(manager) = get_particle_system_manager() {
            manager.start_particle_system(id);
        }
    }

    pub fn stop_particle_system(&self, id: u32) {
        if let Some(manager) = get_particle_system_manager() {
            manager.stop_particle_system(id);
        }
    }

    pub fn set_particle_system_saveable(&self, id: u32, saveable: bool) {
        if let Some(manager) = get_particle_system_manager() {
            manager.set_particle_system_saveable(id, saveable);
        }
    }

    pub fn rotate_particle_system_local_transform_z(&self, id: u32, angle: Real) {
        if let Some(manager) = get_particle_system_manager() {
            manager.rotate_particle_system_local_transform_z(id, angle);
        }
    }

    pub fn set_particle_system_skip_parent_xfrm(&self, id: u32, enable: bool) {
        if let Some(manager) = get_particle_system_manager() {
            manager.set_particle_system_skip_parent_xfrm(id, enable);
        }
    }

    pub fn tint_particle_system_all_colors(&self, id: u32, color: Color) {
        if let Some(manager) = get_particle_system_manager() {
            manager.tint_particle_system_all_colors(id, color);
        }
    }

    pub fn set_particle_system_velocity_multiplier(&self, id: u32, multiplier: &Coord3D) {
        if let Some(manager) = get_particle_system_manager() {
            manager.set_particle_system_velocity_multiplier(id, multiplier);
        }
    }

    pub fn set_particle_system_burst_count_multiplier(&self, id: u32, multiplier: Real) {
        if let Some(manager) = get_particle_system_manager() {
            manager.set_particle_system_burst_count_multiplier(id, multiplier);
        }
    }

    pub fn set_particle_system_size_multiplier(&self, id: u32, multiplier: Real) {
        if let Some(manager) = get_particle_system_manager() {
            manager.set_particle_system_size_multiplier(id, multiplier);
        }
    }

    pub fn trigger_particle_system(&self, id: u32) {
        if let Some(manager) = get_particle_system_manager() {
            manager.trigger_particle_system(id);
        }
    }

    /// C++ ParticleSystem::setSystemLifetime.
    pub fn set_system_lifetime(&self, id: u32, frames: u32) {
        if let Some(manager) = get_particle_system_manager() {
            manager.set_particle_system_lifetime(id, frames);
        }
    }

    /// C++ ParticleSystem::setLifetimeRange.
    pub fn set_particle_lifetime_range(&self, id: u32, min: f32, max: f32) {
        if let Some(manager) = get_particle_system_manager() {
            manager.set_particle_lifetime_range(id, min, max);
        }
    }

    /// C++ ParticleSystem::setInitialDelay.
    pub fn set_initial_delay(&self, id: u32, frames: u32) {
        if let Some(manager) = get_particle_system_manager() {
            manager.set_particle_system_initial_delay(id, frames);
        }
    }

    pub fn find_particle_system(&self, id: u32) -> Option<Box<dyn std::any::Any>> {
        let manager = get_particle_system_manager()?;
        manager.find_particle_system(id)
    }

    pub fn get_particle_system_emission_volume_type(&self, id: u32) -> Option<EmissionVolumeType> {
        let manager = get_particle_system_manager()?;
        manager.get_particle_system_emission_volume_type(id)
    }

    pub fn set_particle_system_emission_volume_sphere_radius(&self, id: u32, radius: Real) {
        if let Some(manager) = get_particle_system_manager() {
            manager.set_particle_system_emission_volume_sphere_radius(id, radius);
        }
    }

    pub fn set_particle_system_emission_volume_cylinder_radius(&self, id: u32, radius: Real) {
        if let Some(manager) = get_particle_system_manager() {
            manager.set_particle_system_emission_volume_cylinder_radius(id, radius);
        }
    }

}

/// C++ ObjectCreationList.cpp GenericObjectCreationNugget::doStuffToObj:
/// `TheParticleSystemManager->findTemplate(name)` + `createParticleSystem` +
/// `sys->attachToObject(obj)`.
///
/// Stable GameLogic-callable entry for OCL. Fail-closed: empty name, missing
/// manager, or unknown template returns `None` (never panics).
pub fn attach_particle_system_to_object(name: &str, object_id: ObjectID) -> Option<u32> {
    attach_particle_system_to_object_local(name, object_id, None, None)
}

/// C++ create + `setPosition` (local) + `attachToObject` + optional lifetime.
pub fn attach_particle_system_to_object_local(
    name: &str,
    object_id: ObjectID,
    local_pos: Option<&Coord3D>,
    lifetime_frames: Option<u32>,
) -> Option<u32> {
    attach_particle_system_to_object_local_oriented(
        name,
        object_id,
        local_pos,
        lifetime_frames,
        0.0,
    )
}

/// C++ `W3DModelDraw.cpp:2604-2611`: setPosition, rotateLocalTransformZ, attach.
pub fn attach_particle_system_to_object_local_oriented(
    name: &str,
    object_id: ObjectID,
    local_pos: Option<&Coord3D>,
    lifetime_frames: Option<u32>,
    local_z_rot: Real,
) -> Option<u32> {
    if name.is_empty() {
        return None;
    }
    let manager = get_particle_system_manager()?;
    let template_id = manager.find_template(name)?;
    let system_id = manager.create_particle_system(template_id)?;
    if let Some(pos) = local_pos {
        manager.set_particle_system_position(system_id, pos);
    }
    if local_z_rot != 0.0 {
        manager.rotate_particle_system_local_transform_z(system_id, local_z_rot);
    }
    manager.attach_particle_system_to_object(system_id, object_id);
    if let Some(frames) = lifetime_frames {
        manager.set_particle_system_lifetime(system_id, frames);
    }
    Some(system_id)
}
