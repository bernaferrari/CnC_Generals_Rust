//! Main lends the receiving client's manager only at the original particle
//! callbacks. GameClient validates and owns the native receipt implementation.
use super::*;

#[cfg(feature = "game_client")]
pub use game_client::effects::particle_manager::ParticleBindingAccess;
#[cfg(feature = "game_client")]
use game_client::effects::particle_manager::{
    ParticleSystemManager, ParticleSystemOwner, ParticleSystemRestoreReceipt,
};

/// Without GameClient, only the canonical simulation registry is present.
#[cfg(not(feature = "game_client"))]
pub trait ParticleBindingAccess {}
#[cfg(not(feature = "game_client"))]
impl ParticleBindingAccess for () {}
#[cfg(not(feature = "game_client"))]
impl<T: ParticleBindingAccess + ?Sized> ParticleBindingAccess for Option<&mut T> {}

/// Crate-private receiving pose capability. Keep NativeSlaveSource out of the
/// public particle binding API; only admitted Main presentation paths need it.
pub(crate) trait ReceivingParticlePoseAccess: ParticleBindingAccess {
    fn skips_host_state_particles(
        &mut self,
        _identity: &crate::assets::LiveDrawPlaybackIdentity,
        _module_tag: &str,
        _has_transition: bool,
    ) -> bool {
        false
    }
    /// Receiving live bones for one already admitted Draw source. None means
    /// this adapter has no native installed-pose capability.
    fn current_bone_transforms(
        &mut self,
        _source: &crate::game_logic::NativeSlaveSource,
        _bone: &str,
        _start: i32,
        _limit: usize,
    ) -> Result<Option<Vec<glam::Mat4>>, String> {
        Ok(None)
    }
    /// Immutable receiving asset pose for a bone when no installed pose is
    /// available (headless mode or a genuine current-pose bone miss).
    fn pristine_bone_transforms(
        &mut self,
        _source: &crate::game_logic::NativeSlaveSource,
        _bone: &str,
        _start: i32,
        _limit: usize,
    ) -> Result<Option<Vec<glam::Mat4>>, String> {
        Ok(None)
    }
    fn receiving_local_player_id(&self) -> Option<u32> {
        None
    }
    /// Whether this adapter can supply named bone poses (`current_bone_transforms`
    /// or `pristine_bone_transforms`). When false, named-bone ParticleSysBone
    /// entries are guaranteed no-ops and do not need per-frame resolution.
    fn has_bone_pose_capability(&self) -> bool {
        true
    }
    /// Whether this adapter holds a live client view whose transition-skipping
    /// state can vary independently of `Object::model_condition_bits`.
    fn has_client_view(&self) -> bool {
        true
    }
}
impl ParticleBindingAccess for crate::game_logic::ScriptPresentationEffects<'_> {
    #[cfg(feature = "game_client")]
    fn particle_systems_mut(&mut self) -> Option<&mut game_client::effects::ParticleSystemManager> {
        self.particle_systems_mut()
    }
}
impl ReceivingParticlePoseAccess for () {
    fn has_bone_pose_capability(&self) -> bool {
        false
    }
    fn has_client_view(&self) -> bool {
        false
    }
}
impl ReceivingParticlePoseAccess for crate::game_logic::ScriptPresentationEffects<'_> {
    fn skips_host_state_particles(
        &mut self,
        identity: &crate::assets::LiveDrawPlaybackIdentity,
        module_tag: &str,
        has_transition: bool,
    ) -> bool {
        self.view.as_deref_mut().is_some_and(|view| {
            view.skips_host_state_particles(identity, module_tag, has_transition)
        })
    }

    fn current_bone_transforms(
        &mut self,
        source: &crate::game_logic::NativeSlaveSource,
        bone: &str,
        start: i32,
        limit: usize,
    ) -> Result<Option<Vec<glam::Mat4>>, String> {
        #[cfg(feature = "game_client")]
        {
            self.view
                .as_deref_mut()
                .map(|view| view.current_client_bone_transforms(source, bone, start, limit))
                .transpose()
        }
        #[cfg(not(feature = "game_client"))]
        {
            let _ = (source, bone, start, limit);
            Ok(None)
        }
    }
    fn pristine_bone_transforms(
        &mut self,
        source: &crate::game_logic::NativeSlaveSource,
        bone: &str,
        start: i32,
        limit: usize,
    ) -> Result<Option<Vec<glam::Mat4>>, String> {
        self.pristine_bones
            .map(|assets| assets.pristine_bone_transforms(source, bone, start, limit))
            .transpose()
    }
    fn receiving_local_player_id(&self) -> Option<u32> {
        self.view.as_ref().map(|view| view.local_player_id())
    }
    fn has_bone_pose_capability(&self) -> bool {
        self.view.is_some() || self.pristine_bones.is_some()
    }
    fn has_client_view(&self) -> bool {
        self.view.is_some()
    }
}
#[cfg(feature = "game_client")]
impl ParticleBindingAccess for crate::game_logic::host_fx_list_dispatch::ObjectFxServices<'_, '_> {
    fn particle_systems_mut(&mut self) -> Option<&mut game_client::effects::ParticleSystemManager> {
        self.particle_systems_mut()
    }
}

/// Split the host wrapper into its disjoint registry/receipt halves and run
/// one core operation with the receipt adapter. This helper is intentionally
/// crate-private: the sink never escapes the synchronous operation.
pub(super) fn with_receipt_sink<P, R>(
    host: &mut CombatParticleHost,
    particle_owner: &mut P,
    operation: impl FnOnce(&mut CombatParticleRegistry, &mut dyn CombatParticleReceiptSink) -> R,
) -> R
where
    P: ParticleBindingAccess + ?Sized,
{
    #[cfg(feature = "game_client")]
    {
        let mut sink = host.receipts.sink(particle_owner);
        operation(&mut host.registry, &mut sink)
    }
    #[cfg(not(feature = "game_client"))]
    {
        let _ = particle_owner;
        operation(&mut host.registry, &mut ())
    }
}

impl CombatParticleHost {
    /// BeaconClientUpdate.cpp:72–96 tints the white fallback on the very
    /// system it just attached. Keep one receiving loan across all three steps.
    pub(crate) fn attach_beacon_smoke(
        &mut self,
        object: ObjectId,
        position: Vec3,
        frame: u32,
        color: generals_game_domain::primitives::Color,
        is_shrouded: bool,
        owner: &mut dyn ParticleBindingAccess,
    ) -> Option<u32> {
        use game_engine::common::thing::beacon_client_update::resolve_beacon_smoke_template_with_lookup;

        #[cfg(feature = "game_client")]
        let mut manager = owner.particle_systems_mut();
        #[cfg(feature = "game_client")]
        let exists = |name: &str| {
            manager
                .as_deref()
                .is_some_and(|m| m.find_template(name).is_some())
        };
        #[cfg(not(feature = "game_client"))]
        let exists = |_: &str| false;
        let (template, tint) = resolve_beacon_smoke_template_with_lookup(color, exists)
            .unwrap_or_else(|| {
                (
                    format!("BeaconSmoke{:02X}{:02X}{:02X}", color.r, color.g, color.b),
                    Some(color),
                )
            });
        #[cfg(feature = "game_client")]
        let owner = &mut manager;
        #[cfg(not(feature = "game_client"))]
        let _ = tint;
        let id = self.attach_named_to_object_with_visibility(
            object,
            position,
            frame,
            &template,
            is_shrouded,
            owner,
        )?;
        #[cfg(feature = "game_client")]
        if let Some(tint) = tint {
            self.receipts.tint_beacon_smoke(id, tint, owner);
        }
        Some(id)
    }
}

#[cfg(feature = "game_client")]
impl CombatParticleHost {
    pub(crate) fn set_emp_spark_delay(
        &self,
        host_id: u32,
        delay: u32,
        owner: &mut dyn ParticleBindingAccess,
    ) {
        self.receipts.set_initial_delay(host_id, delay, owner);
    }

    pub(crate) fn can_clear_with_client_manager(&self, manager: &ParticleSystemManager) -> bool {
        self.receipts.accepts(manager)
    }

    pub(crate) fn clear_with_client_manager_checked(
        &mut self,
        manager: &mut ParticleSystemManager,
    ) -> Result<(), String> {
        self.receipts
            .clear_with_manager(&mut self.registry, manager)
    }

    #[cfg(test)]
    fn clear_with_client_manager(&mut self, manager: &mut ParticleSystemManager) {
        let _ = self.clear_with_client_manager_checked(manager);
    }

    #[cfg(test)]
    fn deactivate_with_client_manager(&mut self, id: u32, manager: &mut ParticleSystemManager) {
        self.receipts.deactivate(&mut self.registry, id, manager);
    }

    pub(crate) fn adopt_loaded_client_systems(
        &mut self,
        manager: &ParticleSystemManager,
        receipt: &ParticleSystemRestoreReceipt,
    ) -> Result<usize, String> {
        self.receipts
            .adopt_loaded(&mut self.registry, manager, receipt)
    }

    /// Receipt from actual per-system attachment resolution, after initial delay
    /// and wind. This stops host emission observations, never deletes/drains the
    /// Client system early; its manager retains the exact source lifetime.
    pub(crate) fn admit_client_object_attachment_lost(
        &mut self,
        manager: &ParticleSystemOwner,
        client_id: u32,
        object_id: u32,
    ) -> bool {
        let Some(host_id) = self.receipts.host_id(manager, client_id) else {
            return false;
        };
        let Some(entry) = self.registry.get_mut(host_id) else {
            return false;
        };
        if !entry
            .attachment
            .as_ref()
            .is_some_and(|value| value.owner.0 == object_id)
        {
            return false;
        }
        entry.attachment = None;
        self.registry.retire_system(host_id);
        // Retain the namespace receipt while Client particles drain; clear/reset
        // still owns that real resource and cannot acquire a peer's numeric ID.
        true
    }
}

#[cfg(all(test, feature = "game_client"))]
#[path = "combat_particle_bindings_tests.rs"]
mod tests;
