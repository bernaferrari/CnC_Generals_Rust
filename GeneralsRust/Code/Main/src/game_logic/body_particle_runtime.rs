//! Per-operation Body particle updates using the receiving world.
use crate::game_logic::combat_particles::CombatParticleRegistryMainExt;
/// Shared synchronous Body auto-particle replacement used by the native view
/// operation and low-level Body callbacks that do not otherwise need a view.
pub(crate) fn update_body_auto_particles(
    particles: &mut crate::game_logic::combat_particles::CombatParticleHost,
    object: &crate::game_logic::Object,
    body_state: generals_sim::object::BodyDamageType,
    frame: u32,
    player: Option<u32>,
    shroud: &std::sync::Mutex<generals_sim::shroud::ShroudManager>,
    particle_owner: &mut dyn crate::game_logic::combat_particles::ReceivingParticlePoseAccess,
    random: &mut game_engine::common::random_value::RandomState,
    source: Option<&crate::game_logic::NativeSlaveSource>,
) {
    let position = object.get_position();
    // NativeVisualState is emitted before Object::rebuild_model_condition_bits
    // to preserve ActiveBody's Drawable callback boundary. Supply its target
    // damage-state bits when resolving the model's FIRE/SMOKE bones.
    let visual_state = if !object.status.under_construction || object.status.destroyed {
        body_state
    } else {
        generals_sim::object::BodyDamageType::Pristine
    };
    let model_bits = generals_sim::object::body::apply_body_damage_model_bits(
        object.model_condition_bits,
        visual_state,
    );
    let model = object
        .thing()
        .template
        .model_name_for_conditions(model_bits);
    let scale = object.thing().template.asset_scale;
    let yaw = object.get_orientation();
    let aflame = object.has_object_status_bit("AFLAME")
        || object
            .condition.damage.fire_spread
            .as_ref()
            .is_some_and(|spread| spread.is_aflame());
    let mut receiving_source = source.cloned();
    if receiving_source.is_none() {
        log::error!(
            "receiving Body particle Draw source unavailable for {:?}",
            object.id
        );
    }
    if let Some(source) = &mut receiving_source {
        source.condition_bits =
            generals_sim::object::body::apply_body_damage_model_bits(
                source.condition_bits,
                visual_state,
            );
    }
    let pose = match receiving_source.as_ref() {
        Some(source) => {
            crate::game_logic::combat_particles::BodyAutoParticlePose::with_receiving_source(
                &model,
                scale,
                yaw,
                crate::game_logic::GameLogic::host_fx_visibility_for(player, shroud, object.id.0),
                source,
            )
        }
        None => crate::game_logic::combat_particles::BodyAutoParticlePose::with_visibility(
            &model,
            scale,
            yaw,
            crate::game_logic::GameLogic::host_fx_visibility_for(player, shroud, object.id.0),
        ),
    };
    particles.replace_body_auto_particles(
        object.id,
        position,
        frame,
        aflame,
        pose,
        particle_owner,
        random,
    );
}

/// Short synchronous host-only lease used by Body callbacks when no native
/// view is compiled. It mutates the same receiving registry as the view path.
#[cfg(not(feature = "game_client"))]
pub(crate) struct HeadlessBodyParticleUpdate<'a> {
    pub particles: &'a mut crate::game_logic::combat_particles::CombatParticleHost,
    pub random: &'a mut game_engine::common::random_value::RandomState,
    pub player: Option<u32>,
    pub services: &'a std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
    pub frame: u32,
    pub source: Option<crate::game_logic::NativeSlaveSource>,
    pub pristine_bones: Option<&'a dyn crate::assets::pristine_bones::PristineBoneAssets>,
}

#[cfg(not(feature = "game_client"))]
impl<'a> HeadlessBodyParticleUpdate<'a> {
    /// Keep the particle and audio sinks bound to the receiving world through
    /// every synchronous damage callback, including callbacks after a yield.
    pub(super) fn into_receiver(
        mut self,
        audio: &'a mut crate::game_logic::SessionAudio,
        random: &'a game_engine::common::random_value::SessionRandom,
        damage_fx: &'a game_engine::common::ini::ini_damage_fx::DamageFXStore,
    ) -> impl FnMut(
        &mut crate::game_logic::Object,
        crate::game_logic::object::BodyStateFx,
        Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
    ) + 'a {
        move |object, effect, source| {
            crate::game_logic::GameLogic::execute_body_state_fx_without_view_with_particles(
                object, effect, source, audio, random, damage_fx, &mut self,
            );
        }
    }

    pub(crate) fn update(
        &mut self,
        object: &crate::game_logic::Object,
        body_state: generals_sim::object::BodyDamageType,
    ) {
        let mut effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: self.pristine_bones,
            ..Default::default()
        };
        update_body_auto_particles(
            self.particles,
            object,
            body_state,
            self.frame,
            self.player,
            self.services.shroud(),
            &mut effects,
            self.random,
            self.source.as_ref(),
        );
    }
}
