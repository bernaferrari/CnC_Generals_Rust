//! Native FX executes one receiving operation at each original nugget boundary.
use super::*;
use game_client::fx_list::{
    FxObservation, FxRayRequest, FxSource, FxTracerRequest, GameClientFxRuntime, ParticleSpawn,
};
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::ini_fx_list::{
    CameraShakeType, FXList, FXListStore, ParticleSystemEffect,
};
use game_engine::common::random_value::RandomState;

#[derive(Default)]
pub(crate) struct HostFxState {
    pub(super) baseline: Option<FXListStore>,
    pub(super) catalog: Option<FXListStore>,
    #[cfg(test)]
    pub(crate) observer: Option<crate::game_logic::observed_fx::FxObserver>,
}

impl std::fmt::Debug for HostFxState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostFxState")
            .field("catalog_admitted", &self.catalog.is_some())
            .finish_non_exhaustive()
    }
}
pub(crate) struct HostFxBorrow<'a, 's> {
    pub(crate) world: &'a mut crate::game_logic::GameLogic,
    pub(crate) effects: &'a mut crate::game_logic::ScriptPresentationEffects<'s>,
}
impl crate::game_logic::GameLogic {
    pub(crate) fn seed_fx_random(&mut self, seed: u32) {
        self.view.session_view.client_random.seed_random(seed);
        self.view.session_view.audio_random.seed_random(seed);
    }

    /// App/content admission hands the selected immutable catalog to one
    /// session. Fixtures use this same receiver without process registrations.
    #[cfg(test)]
    pub(crate) fn admit_fx_catalog(&mut self, catalog: FXListStore) {
        self.view.session_view.fx.catalog = Some(catalog);
    }
    /// Receiving-session FX catalog admission (ObjectFxBorrow reads only
    /// `session_view.fx.catalog`). Like weapon snapshots, admission precedes
    /// object creation so live objects never straddle two catalogs.
    pub fn admit_receiving_fx_catalog(
        &mut self,
        catalog: FXListStore,
    ) -> Result<(), String> {
        if !self.objects.registered_is_empty() {
            return Err("FX catalog admission requires an empty receiving world".into());
        }
        self.admit_fx_baseline(catalog);
        Ok(())
    }
    pub(crate) fn fx_baseline(&self) -> Option<&FXListStore> {
        self.view.session_view.fx.baseline.as_ref()
    }
    /// Admit application FX definitions before this session creates objects.
    pub fn admit_fx_source(&mut self, source: &str) -> Result<usize, String> {
        if !self.objects.registered_is_empty() {
            return Err("FX content admission requires an empty receiving world".into());
        }
        let mut catalog = self.fx_baseline().cloned().unwrap_or_default();
        let count = catalog
            .apply_source(source)
            .map_err(|error| error.to_string())?;
        self.admit_fx_baseline(catalog);
        Ok(count)
    }
    /// Inspect ordered authored Sound nuggets in this session's effective list.
    pub fn fx_list_sound_names(&self, name: &str) -> Vec<String> {
        self.view.session_view
            .fx
            .catalog
            .as_ref()
            .map_or_else(Vec::new, |catalog| catalog.sound_names(name))
    }
    pub(crate) fn has_receiving_fx_list(&self, name: &str) -> bool {
        self.view.session_view.fx.catalog.as_ref()
            .is_some_and(|catalog| catalog.find_fx_list(name).is_some())
    }

    /// Resolve an audio request using only this session's effective FX lists.
    pub fn resolve_owned_audio_event_names(&self, event_type: &str) -> Vec<String> {
        super::resolve_audio_event_names_with(event_type, |name| self.fx_list_sound_names(name))
    }
    pub(crate) fn admit_fx_baseline(&mut self, baseline: FXListStore) {
        self.view.session_view.fx.catalog = Some(baseline.clone());
        self.view.session_view.fx.baseline = Some(baseline);
    }
    pub(crate) fn admit_fx_companion_sources(&mut self, sources: &[String]) -> Result<(), String> {
        let mut catalog = self.view.session_view.fx.baseline.clone().unwrap_or_default();
        for source in sources {
            catalog
                .apply_source(source)
                .map_err(|error| error.to_string())?;
        }
        self.view.session_view.fx.catalog = Some(catalog);
        Ok(())
    }
    pub(crate) fn reset_fx_definitions(&mut self) {
        self.view.session_view.fx.catalog = self.view.session_view.fx.baseline.clone();
    }
}
impl HostFxBorrow<'_, '_> {
    fn view(&mut self) -> Result<&mut (dyn crate::game_logic::NativeViewEffects + '_), String> {
        match self.effects.view.as_deref_mut() {
            Some(view) => Ok(view),
            None => Err("FX requires receiving native view".into()),
        }
    }
    fn template(
        &self,
        name: &str,
    ) -> Result<std::sync::Arc<game_engine::common::thing::ThingTemplate>, String> {
        self.world
            .definitions.object_content.receiving_module_content
            .as_ref()
            // Use the same versioned catalog as object FX. Building a detached
            // factory here copies the entire map's templates for every tracer.
            .and_then(|content| content.shared_compatibility_templates().get(name).cloned())
            .ok_or_else(|| format!("receiving FX Drawable template '{name}' unavailable"))
    }
}
impl GameClientFxRuntime for HostFxBorrow<'_, '_> {
    fn find_list(&mut self, name: &str) -> Option<std::sync::Arc<FXList>> {
        self.world
            .view.session_view
            .fx
            .catalog
            .as_ref()?
            .find_fx_list(name)
            .cloned()
    }
    fn observe(&mut self, source: FxSource) -> FxObservation {
        match source {
            FxSource::Position {
                primary,
                matrix,
                secondary,
                speed,
                radius,
            } => FxObservation {
                primary,
                matrix,
                secondary,
                speed,
                radius,
                object: None,
                secondary_object: None,
            },
            FxSource::Objects { primary, secondary } => {
                let player = self.world.local_player_id();
                let object = self
                    .world
                    .host_object(crate::game_logic::ObjectId(primary))
                    .map(|object| {
                        crate::game_logic::GameLogic::observe_host_fx_object(
                            object,
                            player,
                            self.world.services.world_services.shroud(),
                        )
                    });
                let secondary_object = secondary
                    .and_then(|id| self.world.host_object(crate::game_logic::ObjectId(id)))
                    .map(|object| {
                        crate::game_logic::GameLogic::observe_host_fx_object(
                            object,
                            player,
                            self.world.services.world_services.shroud(),
                        )
                    });
                let secondary = secondary_object.map(|pose| pose.position);
                FxObservation {
                    primary: object.map(|object| object.position),
                    matrix: object.map(|object| object.transform),
                    secondary,
                    speed: 0.,
                    radius: 0.,
                    object,
                    secondary_object,
                }
            }
        }
    }
    fn visible(&mut self, input: &FxObservation) -> bool {
        if let Some(object) = input.object {
            return !object.is_shrouded;
        }
        let (Some(player), Some(position)) = (self.world.local_player_id(), input.primary) else {
            return false;
        };
        self.world
            .services.world_services
            .shroud()
            .lock()
            .map(|shroud| {
                matches!(
                    shroud.get_shroud_state(player, &position),
                    generals_sim::shroud::ShroudState::Visible
                )
            })
            .unwrap_or(false)
    }
    fn random_real(&mut self, low: f32, high: f32) -> f32 {
        self.world.view.session_view.client_random.next_real(low, high)
    }
    fn random_u32(&mut self) -> u32 {
        self.world.view.session_view.client_random.next_u32()
    }
    fn frame(&self) -> u32 {
        self.world.timing.frame
    }
    fn sound(&mut self, name: &str, input: &FxObservation) -> Result<(), String> {
        if name.is_empty() || name == "NoSound" {
            return Ok(());
        }
        #[cfg(test)]
        if crate::game_logic::observed_fx::observe(
            self.world.view.session_view.fx.observer.as_ref(),
            name,
            input,
        ) {
            return Ok(());
        }
        let player = input
            .object
            .map(|object| object.player_index)
            .filter(|player| *player >= 0);
        let Some(audio) = self.effects.audio.as_deref_mut() else {
            self.world.queued_audio_events.push_fx_sound(
                name,
                input.primary.map(|position| Vec3::new(position.x, position.z, position.y)),
                player,
            );
            return Ok(());
        };
        let shroud_clear = self.world.local_player_id().zip(input.primary).map(
            |(local_player, position)| {
                self.world.receiving_audio_cell_shroud_clear(
                    local_player as i32,
                    Vec3::new(position.x, position.z, position.y),
                )
            },
        );
        let locality = self
            .world
            .receiving_audio_locality_for_player(player.unwrap_or(-1))
            .with_position_shroud_clear(shroud_clear);
        let mut selection = FxAudioSelection {
            logic: &self.world.timing.logic_random,
            audio: &mut self.world.view.session_view.audio_random,
        };
        audio.submit_fx_sound(
            name,
            input.primary.as_ref(),
            player,
            &locality,
            &mut selection,
            self.world.queued_audio_events.policy(),
        )
    }
    fn particles(
        &mut self,
        effect: &ParticleSystemEffect<AsciiString>,
        input: &FxObservation,
        basis: Option<glam::Mat3>,
    ) -> Result<(), String> {
        let Some(primary) = input.primary else {
            return Ok(());
        };
        let world = &mut *self.world;
        let random = &mut world.view.session_view.client_random;
        let terrain = world.services.world_services.terrain();
        let grid = &world.pathfinding_system.grid;
        let view = self
            .effects
            .view
            .as_deref_mut()
            .ok_or("particle FX requires receiving native view")?;
        let manager = view
            .particle_systems_mut()
            .ok_or("particle FX requires receiving namespace")?;
        manager
            .admit_effective_definitions()
            .map_err(|error| error.to_string())?;
        game_client::fx_list::spawn_particle_effect(
            effect,
            ParticleSpawn {
                position: primary,
                basis,
                object: input.object.map(|object| object.id),
                radius: input.radius,
            },
            manager,
            &mut |low, high| random.next_real(low, high),
            &mut |position| {
                let terrain = crate::read_or_recover(terrain);
                // Particle positions use C++ Z-up. Main pathfinding is Y-up.
                let point = glam::Vec3::new(position.x, position.z, position.y);
                Some(grid.destination_surface(&terrain, point).1)
            },
        );
        Ok(())
    }
    fn light(&mut self, pulse: game_client::fx_list::DisplayLightPulse) -> Result<(), String> {
        self.view()?.create_light_pulse(pulse).map(|_| ())
    }
    fn shake(
        &mut self,
        position: glam::Vec3,
        kind: CameraShakeType,
    ) {
        let view = &mut self.world.view.session_view;
        let target = view.target;
        let rules = view.camera.shake_policy.current();
        view.impulse.enqueue_with_rules(
            Vec3::new(position.x, position.z, position.y),
            target,
            kind,
            &rules,
            &mut |low, high| view.client_random.next_real(low, high),
        );
    }
    fn scorch(&mut self, position: glam::Vec3, radius: f32, kind: i32) {
        if let Some(terrain) = self.effects.terrain.as_deref_mut() {
            terrain.add_scorch([position.x, position.y, position.z], radius, kind);
        }
    }
    fn tracer(&mut self, request: &FxTracerRequest<'_>) -> Result<(), String> {
        let template = self.template(request.template)?;
        self.view()?.spawn_tracer(&template, request)
    }
    fn ray(&mut self, request: &FxRayRequest<'_>) -> Result<(), String> {
        let template = self.template(request.template)?;
        self.view()?.create_ray(&template, request)
    }
    fn bones(
        &mut self,
        object: u32,
        name: &str,
        start: i32,
        limit: usize,
    ) -> Result<Vec<glam::Mat4>, String> {
        let player = self
            .world
            .local_player_id()
            .ok_or("FX bone query has no receiving local player")?;
        let source = self
            .world
            .current_native_slave_source(crate::game_logic::ObjectId(object), player)
            .map_err(str::to_string)?;
        self.view()?
            .current_client_bone_transforms(&source, name, start, limit)
    }
}
pub(super) use crate::game_logic::SessionAudioSelection as FxAudioSelection;
