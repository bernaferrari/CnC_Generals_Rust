//! Short forms of the simulation calls that many tests need to set up a match.
use gamelogic::team::{Team, TeamFactory, TeamPrototype};
use game_engine::common::{ascii_string::AsciiString, dict::Dict};
use generals_sim::{
    GameLogicResult,
    scripting::{
        driver::ScriptExecutionDriver,
        interpreter::ScriptInterpreter,
        program::{Script, ScriptAction},
        receiving_program::ReceivingScriptProgram,
    },
};
use std::sync::{Arc, RwLock};

/// Team admission without the creation scripts, which a test delivers itself when it needs them.
pub(crate) trait TeamFactoryFixture {
    fn init_team(
        &mut self,
        name: AsciiString,
        owner: AsciiString,
        singleton: bool,
        dict: Option<&Dict>,
    ) -> Option<Arc<TeamPrototype>> {
        self.init_team_owned(name, owner, singleton, dict, None)
    }
    fn init_team_owned(
        &mut self,
        name: AsciiString,
        owner: AsciiString,
        singleton: bool,
        dict: Option<&Dict>,
        controller: Option<u32>,
    ) -> Option<Arc<TeamPrototype>>;
    fn create_inactive_team(&mut self, name: &str) -> Option<Arc<RwLock<Team>>>;
    fn create_team(&mut self, name: &str) -> Option<Arc<RwLock<Team>>> {
        let team = self.create_inactive_team(name)?;
        team.write().unwrap().set_active();
        Some(team)
    }
    fn find_team(&mut self, name: &str) -> Option<Arc<RwLock<Team>>>;
    fn prototype_names(&self) -> Vec<String>;
}

impl TeamFactoryFixture for TeamFactory {
    fn init_team_owned(
        &mut self,
        name: AsciiString,
        owner: AsciiString,
        singleton: bool,
        dict: Option<&Dict>,
        controller: Option<u32>,
    ) -> Option<Arc<TeamPrototype>> {
        self.init_team_owned_with_effects(name, owner, singleton, dict, controller)
            .map(|(prototype, _)| prototype)
    }
    fn create_inactive_team(&mut self, name: &str) -> Option<Arc<RwLock<Team>>> {
        self.create_inactive_team_with_owned_effects(name)
            .map(|(team, _)| team)
    }
    fn find_team(&mut self, name: &str) -> Option<Arc<RwLock<Team>>> {
        self.find_team_with_owned_effects(name).map(|(team, _)| team)
    }
    fn prototype_names(&self) -> Vec<String> {
        self.list_team_prototypes()
            .iter()
            .map(|prototype| prototype.get_name().to_string())
            .collect()
    }
}

/// Runs single parts of a script frame against the world behind `driver`.
pub(crate) trait InterpreterFixture {
    fn execute_action(
        &self,
        action: &ScriptAction,
        team: Option<u32>,
        frame: u32,
        driver: &mut dyn ScriptExecutionDriver,
    ) -> GameLogicResult<()>;
    fn advance_frame_on(
        &self,
        frame: u32,
        driver: &mut dyn ScriptExecutionDriver,
    ) -> GameLogicResult<()>;
    fn evaluate_script(
        &self,
        script: &mut Script,
        team: Option<u32>,
        player: Option<&str>,
        frame: u32,
        driver: &mut dyn ScriptExecutionDriver,
    ) -> bool;
}

impl InterpreterFixture for ScriptInterpreter {
    fn execute_action(
        &self,
        action: &ScriptAction,
        team: Option<u32>,
        frame: u32,
        driver: &mut dyn ScriptExecutionDriver,
    ) -> GameLogicResult<()> {
        ReceivingScriptProgram::new(self, driver).execute_team_actions(action, team, frame)
    }
    fn advance_frame_on(
        &self,
        frame: u32,
        driver: &mut dyn ScriptExecutionDriver,
    ) -> GameLogicResult<()> {
        self.advance_frame(frame, &mut ReceivingScriptProgram::new(self, driver))
            .map(|_| ())
    }
    fn evaluate_script(
        &self,
        script: &mut Script,
        team: Option<u32>,
        player: Option<&str>,
        frame: u32,
        driver: &mut dyn ScriptExecutionDriver,
    ) -> bool {
        self.evaluate_call_conditions(
            script,
            team,
            player,
            frame,
            &mut ReceivingScriptProgram::new(self, driver),
        )
        .unwrap()
    }
}
