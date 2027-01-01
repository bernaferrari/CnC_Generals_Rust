//! Inverted client-to-world port traits using only `GameDomain` and
//! `Presentation` types.
//!
//! Concrete world adapters in `gamelogic` (`ClientVisualHandle` and the narrow
//! `Client*Port` wrappers) implement these traits so presentation and UI code
//! can migrate off direct `gamelogic` dependencies incrementally.

use generals_game_domain::primitives::{
    Color, Coord3D, IRegion2D, Int, ObjectID, PlayerIndex, Real, ScienceType, SelectionType,
    UnsignedInt,
};

use crate::client_dto::{
    ClientControlBarCommandSetScan, ClientControlBarObserverRosterScan,
    ClientControlBarProductionScan, ClientDrawableAttachmentPose, ClientPlayerRankExperience,
    ClientPurchaseSciencePresentation, ClientSelectionCycleTarget, ObserverAudioViewState,
    PlayerOwnershipFacts,
};
use crate::draw::{DrawWheelInfo, ModelDrawState};
use crate::fx::HostFxObjectPose;
use crate::laser_update::LaserDrawableObservation;

/// Session-level logic queries and mutations matching `TheGameLogic` operations
/// consumed by `GameClient`.
pub trait ClientSessionStatePort {
    fn logic_frame(&self) -> UnsignedInt;
    fn get_game_mode(&self) -> Int;
    fn is_in_game(&self) -> bool;
    fn is_in_multiplayer_game(&self) -> bool;
    fn is_in_replay_game(&self) -> bool;
    fn is_in_skirmish_game(&self) -> bool;
    fn is_game_paused(&self) -> bool;
    fn set_game_paused(&self, paused: bool, pause_music: bool);
    fn is_loading_map(&self) -> bool;
    fn is_intro_movie_playing(&self) -> bool;
    fn set_intro_movie_playing(&self, playing: bool);
    fn is_input_enabled(&self) -> bool;
    fn set_input_enabled(&self, enabled: bool);
    fn get_draw_icon_ui(&self) -> bool;
    fn set_draw_icon_ui(&self, enabled: bool);
    fn get_show_behind_building_markers(&self) -> bool;
    fn set_show_behind_building_markers(&self, enabled: bool);
    fn get_rank_points_to_add_at_game_start(&self) -> Int;
    fn clear_game_data(&self) -> Result<(), String>;
    fn prepare_new_game(&self, game_mode: Int, difficulty: Int, rank_points: Int);
}

/// Pure selection, control-group, hotkey-squad, and unit-cycling operations
/// matching `gamelogic::helpers::ClientSelectionPort`.
pub trait ClientSelectionStatePort {
    fn selected_objects(&self, player_id: Int) -> Option<Vec<ObjectID>>;
    fn initialize_player(&self, player_id: Int) -> Option<()>;
    fn select_objects(
        &self,
        player_id: Int,
        object_ids: Vec<ObjectID>,
        selection_type: SelectionType,
    ) -> Option<bool>;
    fn select_in_region(
        &self,
        player_id: Int,
        region: IRegion2D,
        selection_type: SelectionType,
    ) -> Option<bool>;
    fn clear_selection(&self, player_id: Int) -> Option<()>;
    fn create_control_group(&self, player_id: Int, group: usize) -> Option<bool>;
    fn select_control_group(&self, player_id: Int, group: usize, add: bool) -> Option<bool>;
    fn control_group_objects(&self, player_id: Int, group: usize) -> Option<Vec<ObjectID>>;
    fn add_object_to_control_group(
        &self,
        player_id: Int,
        group: usize,
        object_id: ObjectID,
    ) -> Option<()>;
    fn logic_frame(&self) -> UnsignedInt;
    fn create_player_hotkey_squad(
        &self,
        player_id: Int,
        group: Int,
        object_ids: &[ObjectID],
    ) -> Option<()>;
    fn process_player_hotkey_squad_selection(
        &self,
        player_id: Int,
        group: Int,
        add: bool,
    ) -> Option<()>;
    fn player_hotkey_squad_live_objects(
        &self,
        player_id: Int,
        group: Int,
    ) -> Option<Vec<ObjectID>>;
    fn select_next_idle_worker(
        &self,
        player_id: Int,
        idle_worker_ids: &[ObjectID],
    ) -> Option<ClientSelectionCycleTarget>;
    fn select_cycled_unit(&self, player_id: Int, next: bool) -> Option<ClientSelectionCycleTarget>;
    fn select_cycled_worker(
        &self,
        player_id: Int,
        next: bool,
    ) -> Option<ClientSelectionCycleTarget>;
    fn object_position(&self, object_id: ObjectID) -> Option<Coord3D>;
    fn object_uses_airborne_locomotor(&self, object_id: ObjectID) -> Option<bool>;
    fn object_is_prisoner_target(&self, object_id: ObjectID) -> Option<bool>;
}

/// Pure control-bar roster, rank, science, production, and observer queries
/// matching `gamelogic::helpers::ClientControlBarRosterPort`.
pub trait ClientControlBarRosterQueryPort {
    fn local_player_index(&self) -> Option<PlayerIndex>;
    fn logic_frame(&self) -> UnsignedInt;
    fn take_cameo_flash_requests(&self) -> Vec<(String, i32)>;
    fn game_mode(&self) -> Option<Int>;
    fn is_replay_game(&self) -> Option<bool>;
    fn is_multiplayer_game(&self) -> Option<bool>;
    fn script_is_game_ending(&self) -> bool;
    fn local_player_is_active(&self) -> Option<bool>;
    fn local_shortcut_command_set(&self) -> Option<String>;
    fn local_player_side_name(&self) -> Option<String>;
    fn local_shortcut_layout(&self) -> Option<(usize, String)>;
    fn local_player_rank_experience(&self) -> Option<ClientPlayerRankExperience>;
    fn purchase_science_presentation(&self) -> Option<ClientPurchaseSciencePresentation>;
    fn player_or_local_has_science(
        &self,
        player_index: PlayerIndex,
        science: ScienceType,
    ) -> Option<bool>;
    fn local_player_has_science(&self, science: ScienceType) -> Option<bool>;
    fn local_player_has_completed_upgrade_mask(&self, mask_bits: u128) -> Option<bool>;
    fn has_any_shortcut_special_power(&self) -> Option<bool>;
    fn local_player_has_object_template(&self, template_name: &str) -> Option<bool>;
    fn local_player_object_ids_with_template(&self, template_name: &str) -> Option<Vec<ObjectID>>;
    fn control_bar_object_exists(&self, id: ObjectID) -> bool;
    fn control_bar_command_set_scans(
        &self,
        object_ids: &[ObjectID],
    ) -> Vec<ClientControlBarCommandSetScan>;
    fn control_bar_production_scan(&self, id: ObjectID) -> Option<ClientControlBarProductionScan>;
    fn control_bar_cancel_production(&self, id: ObjectID, production_id: UnsignedInt) -> bool;
    fn control_bar_observer_roster_scan(&self) -> Option<ClientControlBarObserverRosterScan>;
}

/// Local/observer player status queries matching
/// `gamelogic::helpers::ClientPlayerStatusPort`.
pub trait ClientPlayerStatusQueryPort {
    fn player_money_and_power(&self, index: PlayerIndex) -> Option<(i32, i32, i32)>;
    fn local_money_and_power(&self) -> Option<(i32, i32, i32)>;
    fn local_science_purchase_points(&self) -> Option<i32>;
    fn local_player_is_observer(&self) -> Option<bool>;
    fn local_player_index(&self) -> Option<PlayerIndex>;
    fn player_color(&self, index: PlayerIndex) -> Option<Color>;
    fn local_indicator_color(&self, night: bool) -> Option<Color>;
}

/// Observer look-at target access matching
/// `gamelogic::helpers::ClientObserverTargetPort`.
pub trait ClientObserverTargetStatePort {
    fn observer_look_at(&self) -> Option<i32>;
    fn set_observer_look_at(&self, target: Option<i32>);
}

/// Observer audio view pose access matching
/// `gamelogic::helpers::ClientObserverAudioViewPort`.
pub trait ClientObserverAudioViewStatePort {
    fn observer_audio_view(&self) -> Option<ObserverAudioViewState>;
    fn set_observer_audio_view(&self, state: ObserverAudioViewState);
}

/// Radius-cursor lookup queries matching
/// `gamelogic::helpers::ClientRadiusCursorPort`.
pub trait ClientRadiusCursorQueryPort {
    fn first_selected_object(&self, player_id: Int) -> Option<ObjectID>;
    fn most_ready_shortcut_object(&self, power_id: UnsignedInt) -> Option<ObjectID>;
    fn owner_facts(&self, id: ObjectID) -> Option<PlayerOwnershipFacts>;
    fn primary_damage_radius(&self, id: ObjectID) -> Option<Real>;
    fn scatter_radius(&self, id: ObjectID) -> Option<Real>;
    fn continue_attack_range(&self, id: ObjectID) -> Option<Real>;
    fn guard_radius(&self, id: ObjectID) -> Option<Real>;
    fn special_power_radius(&self, power_id: UnsignedInt) -> Option<Real>;
}

/// Pure object FX pose queries matching the DTO portion of
/// `gamelogic::helpers::ClientObjectFxPort`.
pub trait ClientObjectFxPosePort {
    fn host_fx_object_pose(&self, id: ObjectID) -> Option<HostFxObjectPose>;
    fn local_player_index(&self) -> PlayerIndex;
}

/// Pure build-placement validation queries matching
/// `gamelogic::helpers::ClientPlacementPort`.
pub trait ClientPlacementQueryPort {
    fn validate_placement(
        &self,
        position: &Coord3D,
        template_name: &str,
        angle: f32,
        player_id: ObjectID,
        builder_id: Option<ObjectID>,
    ) -> Result<(), String>;
}

/// Read-only script-engine state queries matching `TheScriptEngine` operations
/// consumed by `GameClient`.
pub trait ClientScriptStatePort {
    fn is_game_ending(&self) -> bool;
    fn is_time_frozen_debug(&self) -> bool;
    fn is_time_frozen_script(&self) -> bool;
    fn is_time_frozen(&self) -> bool;
    fn get_global_difficulty(&self) -> Int;
}

/// Read-only victory-condition queries matching `TheVictoryConditions`
/// operations consumed by `GameClient`.
pub trait ClientVictoryConditionsPort {
    fn is_local_allied_victory(&self) -> bool;
    fn is_single_alliance_remaining(&self) -> bool;
    fn is_local_allied_defeat(&self) -> bool;
    fn is_local_defeat(&self) -> bool;
}

/// Combined UI callback port satisfied by `ClientVisualHandle` and test mocks.
pub trait ClientUiCallbackPort:
    ClientSessionStatePort + ClientScriptStatePort + ClientVictoryConditionsPort + Send + Sync
{
}

impl<T> ClientUiCallbackPort for T where
    T: ClientSessionStatePort + ClientScriptStatePort + ClientVictoryConditionsPort + Send + Sync
{
}

/// Drawable and visual queries/updates matching the `TheGameClient` surface
/// consumed by `GameClient` drawable and particle modules.
pub trait ClientDrawableVisualPort {
    fn set_object_wheel_info(&self, object_id: ObjectID, info: DrawWheelInfo);
    fn object_model_draws(&self, object_id: ObjectID) -> Vec<ModelDrawState>;
    fn drawable_attachment_pose(
        &self,
        id: u32,
        local_player_index: i32,
    ) -> Option<ClientDrawableAttachmentPose>;
    fn laser_drawable_observation(
        &self,
        id: u32,
        bone: &str,
    ) -> Result<Option<LaserDrawableObservation>, String>;
    fn set_drawable_position(&self, id: u32, position: &Coord3D);
    fn object_drawable_id(&self, id: ObjectID) -> Option<u32>;
    fn destroy_drawable(&self, id: u32);
}
