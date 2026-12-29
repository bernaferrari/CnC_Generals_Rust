//! Synchronous ScriptEngine special-power event visits on the receiving owner.
use super::{GameLogic, ObjectId, ScriptExecution, ScriptPresentationEffects};
use generals_sim::scripting::events::PlayerEventKind;

impl GameLogic {
    pub fn notify_script_engine_special_power_event(
        &self,
        source_object: ObjectId,
        power: &crate::command_system::SpecialPowerType,
        triggered: bool,
        completed: bool,
    ) {
        self.notify_script_engine_special_power_event_with_recipient(
            source_object,
            power,
            triggered,
            completed,
            None,
        )
    }
    pub(crate) fn notify_script_engine_special_power_event_with_recipient(
        &self,
        source_object: ObjectId,
        power: &crate::command_system::SpecialPowerType,
        triggered: bool,
        completed: bool,
        recipient: Option<ScriptExecution<'_>>,
    ) {
        if !triggered && !completed {
            return;
        }
        let player = self
            .host_object(source_object)
            .and_then(|object| self.player_owner_for_host_object(object))
            .unwrap_or(0);
        let name =
            generals_sim::command::special_power_ini_template_name(
                power,
            );
        self.notify_receiving_special_power_event(
            player as usize,
            name,
            source_object.0,
            triggered,
            completed,
            recipient,
        );
    }
    fn notify_receiving_special_power_event(
        &self,
        player: usize,
        power: &str,
        source: u32,
        triggered: bool,
        completed: bool,
        recipient: Option<ScriptExecution<'_>>,
    ) {
        // The already-supplied operation loan wins while the World field is out.
        // Ordinary/scriptless calls may use only this World's existing owner.
        let Some(interpreter) = recipient
            .map(ScriptExecution::interpreter)
            .or_else(|| self.script_interpreter())
        else {
            return;
        };
        let events = interpreter.events();
        if triggered {
            events.record_player_event(PlayerEventKind::PowerTriggered, player, power, source);
        }
        if completed {
            events.record_player_event(PlayerEventKind::PowerCompleted, player, power, source);
        }
    }
    /// Transfer completion responsibility before launch or placement.
    /// A shooter with a completion module notifies now; its projectile must not.
    pub(super) fn bind_weapon_projectile_completion(
        &mut self,
        shooter: ObjectId,
        projectile: ObjectId,
        effects: &ScriptPresentationEffects<'_>,
    ) {
        use super::native_die_definition::NativeDieKind;
        let shooter_has_completion = self
            .objects
            .get(&shooter)
            .and_then(|object| object.get_template().modules.native_die_declarations.as_deref())
            .is_some_and(|modules| {
                modules
                    .iter()
                    .any(|module| matches!(&module.kind, NativeDieKind::Completion { .. }))
            });
        let creator = if shooter_has_completion {
            self.maybe_notify_special_power_completion(shooter, effects);
            generals_game_domain::primitives::INVALID_ID
        } else {
            shooter.0
        };
        let Some(actor) = self.objects.get_mut(&projectile) else {
            return;
        };
        let power = actor
            .get_template()
            .modules.native_die_declarations
            .as_deref()
            .and_then(|modules| {
                modules.iter().find_map(|module| match &module.kind {
                    NativeDieKind::Completion { power } => Some(power),
                    _ => None,
                })
            })
            .filter(|power| !power.is_empty())
            .cloned();
        if let Some(power) = power {
            actor.set_special_power_completion(power, creator);
        }
    }

    pub(crate) fn maybe_notify_special_power_completion(
        &mut self,
        id: ObjectId,
        effects: &ScriptPresentationEffects<'_>,
    ) {
        let Some(object) = self.objects.get(&id) else {
            return;
        };
        let Some(data) = object.life.death_effects.special_power_completion.as_ref() else {
            return;
        };
        if !data.creator_set || data.creator_id == generals_game_domain::primitives::INVALID_ID {
            return;
        }
        let power = data.special_power_name.clone();
        let creator = data.creator_id;
        let player = self.player_owner_for_host_object(object).unwrap_or(0);
        // CPP SpecialPowerCompletionDie45: this exact onDie visit, before the
        // next authored callback. The existing log stays diagnostic only.
        self.notify_receiving_special_power_event(
            player as usize,
            &power,
            creator,
            false,
            true,
            effects.script_events,
        );
        self.special_ops.tactical_powers.special_power_completion_log
            .record_notify(&power, creator);
    }
}
