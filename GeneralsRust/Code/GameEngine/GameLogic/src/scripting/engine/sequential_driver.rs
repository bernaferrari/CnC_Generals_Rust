/// Team and host-snapshot facts retained across one sequential instruction.
struct StandaloneActors<'a> {
    engine: &'a ScriptEngine,
    team: Option<Arc<RwLock<crate::team::Team>>>,
    projected_object: Option<ScriptObjectStatus>,
}

impl<'engine> StandaloneActors<'engine> {
    fn resolve(engine: &'engine ScriptEngine, object: Option<u32>, team: Option<TeamID>) -> Self {
        Self {
            engine,
            team: team.and_then(|id| engine.standalone_team_by_id(id)),
            projected_object: object.and_then(|id| {
                let host = engine.host_query().host_script_query_object_by_id(id)?;
                let dead = host.effectively_dead || !host.alive;
                Some(ScriptObjectStatus {
                    // The host snapshot does not say whether the object has an AI.
                    has_ai: true,
                    idle: host.idle || dead,
                    effectively_dead: dead,
                })
            }),
        }
    }
}

impl StandaloneSequentialActors for StandaloneActors<'_> {
    fn object_exists(&self) -> bool {
        false
    }

    fn team_exists(&self) -> bool {
        self.team.is_some()
    }

    fn object_status(&self) -> Option<ScriptObjectStatus> {
        None
    }

    fn projected_object_status(&self) -> Option<ScriptObjectStatus> {
        self.projected_object
    }

    fn team_status(&self) -> Option<ScriptTeamStatus> {
        let name = crate::read_or_recover(self.team.as_ref()?).get_name().to_string();
        let (idle, dead) = self.engine.host_query().host_team_sequential_status(&name);
        Some(ScriptTeamStatus { has_group: true, idle, dead })
    }

    fn team_idle_after_action(&self) -> bool {
        // A standalone team runs one instruction per frame.
        false
    }

    fn current_skirmish_player(&self) -> Option<String> {
        let id = self.team.as_ref()?.read().ok()?.get_controlling_player_id()?;
        let player = self
            .engine
            .players
            .read()
            .ok()?
            .get_player(id as i32)
            .cloned()?;
        let player = player.read().ok()?;
        if !player.is_skirmish_ai() {
            return None;
        }
        self.engine
            .common
            .name_key_namespace
            .lock()
            .ok()?
            .key_to_name(player.get_player_name_key())
    }
}

#[cfg(test)]
impl ScriptEngine {
    #[cfg(test)]
    fn evaluate_sequential_scripts_canonical_for_test(&self) -> GameLogicResult<()> {
        let mut driver = CanonicalScriptExecutionDriver;
        let context = ScriptContext::at_frame(self.owning_logic_frame());
        self.with_script_program(context, &mut driver, |runtime, frame, program| {
            runtime.advance_sequences(frame, program)
        })
    }

    #[cfg(test)]
    fn sequential_script_count(&self) -> usize {
        self.runtime.sequential().len()
    }
}
