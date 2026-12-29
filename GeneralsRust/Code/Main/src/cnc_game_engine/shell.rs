#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;

#[cfg(feature = "game_client")]
use crate::lock_or_recover;

#[cfg(feature = "game_client")]
#[path = "shell/saved_load_screen.rs"]
pub(super) mod saved_load_screen;

/// A startup request selects one entry point. Shell maps are optional.
pub(super) enum StartupTarget {
    Menu(Option<String>),
    Map(String),
    Replay(String),
}

/// The provisional world and the worker must apply exactly the same camera rules.
#[derive(Clone, Copy)]
pub(super) struct StartupCameraRules {
    pub(super) rules: game_engine::common::ini::ini_game_data::CameraContentRules,
    pub(super) clip: game_engine::common::ini::ini_game_data::CameraClipRules,
    pub(super) shake: game_engine::common::ini::ini_game_data::CameraShakeRules,
    pub(super) movement: game_engine::common::ini::ini_game_data::CameraMovementRules,
    pub(super) input: game_engine::common::ini::ini_game_data::CameraInputRules,
}

impl StartupCameraRules {
    pub(super) fn admit(self, game_logic: &mut GameLogic) -> std::result::Result<(), String> {
        game_logic.admit_camera_application_clip(self.clip);
        game_logic.admit_camera_application_movement(self.movement);
        game_logic.admit_camera_application_input(self.input);
        game_logic.admit_camera_application_shake(self.shake)?;
        game_logic.admit_camera_application_rules(self.rules)
    }
}

/// Content captured by the driving application before the worker starts.
pub(super) struct StartupDefinitions {
    pub(super) simulation: super::startup_definition_source::StartupSimulationRules,
    pub(super) objects: Arc<super::object_ini_boot::ObjectSourceSnapshot>,
    pub(super) camera: StartupCameraRules,
    pub(super) creation_lists:
        Arc<generals_sim::object_creation_list::ObjectCreationListDefinitions>,
    pub(super) terrain: Arc<game_engine::common::ini::ini_terrain::TerrainTypes>,
    pub(super) armor: Arc<generals_sim::armor::ArmorDefinitions>,
}

include!("shell/menu_and_loading_overlay.rs");
include!("shell/shell_map_and_camera.rs");
include!("shell/startup_worker.rs");
include!("shell/startup_admission.rs");
