// FX list, particle systems, scorch/tree/animation hooks
//
// Split from `helpers.rs` for module-size parity.
// Observable behavior is unchanged.

pub(crate) fn get_fx_list_manager() -> Option<Arc<dyn FXListManagerInterface>> {
    let services = crate::system::engine_stores::try_active_services()?;
    fx_list_manager_on(&services)
}

/// Read the FX manager bound to the receiving world without publishing it.
pub(crate) fn fx_list_manager_on(
    services: &crate::system::engine_stores::WorldServices,
) -> Option<Arc<dyn FXListManagerInterface>> {
    services.fx_list_manager().lock().clone()
}

pub(crate) use generals_presentation::fx::HostFxObjectPose;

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

/// Look up a host object pose published by the live host.
pub fn host_fx_object_pose(id: ObjectID) -> Option<HostFxObjectPose> {
    with_host_fx_poses_mut(|map| map.get(&id).copied()).flatten()
}

/// Particle system manager bridge to the client-side implementation.
pub(crate) struct TheParticleSystemManager;

fn get_particle_system_manager() -> Option<Arc<dyn ParticleSystemManagerInterface>> {
    let services = crate::system::engine_stores::try_active_services()?;
    lock_or_recover(services.particle_system_manager()).clone()
}

pub(crate) type ScorchHook = Arc<dyn Fn(&Coord3D, Real, i32) + Send + Sync>;

#[derive(Clone, Debug)]
pub(crate) struct TerrainTreeRegistration {
    pub(crate) drawable_id: u32,
    pub(crate) location: Coord3D,
    pub(crate) scale: Real,
    pub(crate) angle: Real,
    pub(crate) random_scale_amount: Real,
    pub(crate) module_data: W3DTreeDrawModuleData,
}

#[derive(Clone, Debug)]
pub(crate) enum TerrainTreeEvent {
    Add(TerrainTreeRegistration),
    Remove(u32),
}

/// C++ `W3DGameClient::notifyTerrainObjectMoved` → `unitMoved` payload
/// (hoisted to `generals_presentation::client_dto`).
pub(crate) use generals_presentation::client_dto::AnimationMetadata;
pub(crate) use generals_presentation::client_dto::TerrainUnitMovedInfo;

pub(crate) type TerrainUnitMovedHook = Arc<dyn Fn(TerrainUnitMovedInfo) + Send + Sync>;
pub(crate) type TerrainTreeHook = Arc<dyn Fn(TerrainTreeEvent) + Send + Sync>;

pub(crate) type AnimationMetadataHook = Arc<dyn Fn(&str) -> Option<AnimationMetadata> + Send + Sync>;

fn get_terrain_tree_hook() -> Option<TerrainTreeHook> {
    let services = crate::system::engine_stores::try_active_services()?;
    services.terrain_tree_hook().lock().clone()
}

fn get_animation_metadata_hook() -> Option<AnimationMetadataHook> {
    let services = crate::system::engine_stores::try_active_services()?;
    services.animation_metadata_hook().lock().clone()
}

impl TheParticleSystemManager {
    pub(crate) fn get() -> Option<&'static Self> {
        static MGR: OnceLock<TheParticleSystemManager> = OnceLock::new();
        Some(MGR.get_or_init(|| TheParticleSystemManager))
    }

    pub(crate) fn create_particle_system(&self, template: Option<&str>) -> Option<u32> {
        let manager = get_particle_system_manager()?;
        let name = template?;
        let template_id = manager.find_template(name)?;
        manager.create_particle_system(template_id)
    }

    pub(crate) fn set_particle_system_position(&self, id: u32, position: &Coord3D) {
        if let Some(manager) = get_particle_system_manager() {
            manager.set_particle_system_position(id, position);
        }
    }

    pub(crate) fn attach_particle_system_to_object(&self, id: u32, object_id: ObjectID) {
        if let Some(manager) = get_particle_system_manager() {
            manager.attach_particle_system_to_object(id, object_id);
        }
    }

    pub(crate) fn attach_particle_system_to_drawable(&self, id: u32, drawable_id: ObjectID) {
        if let Some(manager) = get_particle_system_manager() {
            manager.attach_particle_system_to_drawable(id, drawable_id);
        }
    }

    pub(crate) fn set_particle_system_transform(&self, id: u32, transform: &Matrix3D) {
        if let Some(manager) = get_particle_system_manager() {
            manager.set_particle_system_transform(id, transform);
        }
    }

    pub(crate) fn destroy_particle_system(&self, id: u32) {
        if let Some(manager) = get_particle_system_manager() {
            manager.destroy_particle_system(id);
        }
    }

    pub(crate) fn start_particle_system(&self, id: u32) {
        if let Some(manager) = get_particle_system_manager() {
            manager.start_particle_system(id);
        }
    }

    pub(crate) fn stop_particle_system(&self, id: u32) {
        if let Some(manager) = get_particle_system_manager() {
            manager.stop_particle_system(id);
        }
    }

    pub(crate) fn set_particle_system_saveable(&self, id: u32, saveable: bool) {
        if let Some(manager) = get_particle_system_manager() {
            manager.set_particle_system_saveable(id, saveable);
        }
    }

    pub(crate) fn rotate_particle_system_local_transform_z(&self, id: u32, angle: Real) {
        if let Some(manager) = get_particle_system_manager() {
            manager.rotate_particle_system_local_transform_z(id, angle);
        }
    }

    pub(crate) fn set_particle_system_skip_parent_xfrm(&self, id: u32, enable: bool) {
        if let Some(manager) = get_particle_system_manager() {
            manager.set_particle_system_skip_parent_xfrm(id, enable);
        }
    }

    pub(crate) fn set_particle_system_velocity_multiplier(&self, id: u32, multiplier: &Coord3D) {
        if let Some(manager) = get_particle_system_manager() {
            manager.set_particle_system_velocity_multiplier(id, multiplier);
        }
    }

    pub(crate) fn set_particle_system_burst_count_multiplier(&self, id: u32, multiplier: Real) {
        if let Some(manager) = get_particle_system_manager() {
            manager.set_particle_system_burst_count_multiplier(id, multiplier);
        }
    }

    pub(crate) fn set_particle_system_size_multiplier(&self, id: u32, multiplier: Real) {
        if let Some(manager) = get_particle_system_manager() {
            manager.set_particle_system_size_multiplier(id, multiplier);
        }
    }

    pub(crate) fn trigger_particle_system(&self, id: u32) {
        if let Some(manager) = get_particle_system_manager() {
            manager.trigger_particle_system(id);
        }
    }

    pub(crate) fn find_particle_system(&self, id: u32) -> Option<Box<dyn std::any::Any>> {
        let manager = get_particle_system_manager()?;
        manager.find_particle_system(id)
    }
}

