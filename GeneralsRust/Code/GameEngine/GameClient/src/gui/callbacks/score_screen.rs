//! ScoreScreen.cpp callback port.

pub mod native;

use crate::cd_check::check_for_cd_at_game_start;
use crate::core::script_action_handler::{
    is_script_display_movie_playing, play_script_display_movie,
};
use crate::game_text::GameText;
use crate::gui::callbacks::popup_replay::popup_replay_update;
use crate::gui::campaign_launch_host_bridge::{
    CampaignCheckpoint, HostCampaignLaunchDescriptor, MenuHostRequest, MenuLaunchSource,
    QueuedMenuHostRequest,
};
use crate::gui::campaign_manager::{
    Campaign, CampaignManager, GameDifficulty as CampaignDifficulty,
};

use crate::gui::game_window::WindowEventEffects;
use crate::gui::get_skirmish_setup;
use crate::gui::menu_flags::{set_dont_show_main_menu, set_replay_was_pressed};
use crate::gui::shell::Shell;
use crate::gui::{
    GameWindow, WindowLayout, WindowMessage, WindowMsgData, WindowMsgHandled, WindowStatus,
    queue_shell_pop, queue_shell_shutdown_complete, show_shell_map_if_available,
    write_input_focus_response,
};
use crate::message_stream::{GameMessage, GameMessageType};
use game_engine::common::game_lod::prefers_low_res_movies;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::random_value::init_random_with_seed;
use game_engine::common::recorder::{RecorderMode, get_recorder};
use game_engine::common::rts::score_keeper::{KindOf, KindOfMaskType};
use game_engine::common::skirmish_battle_honors::{
    BATTLE_HONOR_AIR_WING, BATTLE_HONOR_APOCALYPSE, BATTLE_HONOR_BATTLE_TANK, BATTLE_HONOR_BLITZ5,
    BATTLE_HONOR_BLITZ10, BATTLE_HONOR_CAMPAIGN_CHINA, BATTLE_HONOR_CAMPAIGN_GLA,
    BATTLE_HONOR_CAMPAIGN_USA, BATTLE_HONOR_CHALLENGE_MODE, BATTLE_HONOR_LOYALTY_CHINA,
    BATTLE_HONOR_LOYALTY_GLA, BATTLE_HONOR_LOYALTY_USA, BATTLE_HONOR_STREAK, BH_CHALLENGE_MASK_1,
    BH_CHALLENGE_MASK_2, BH_CHALLENGE_MASK_3, BH_CHALLENGE_MASK_4, BH_CHALLENGE_MASK_5,
    BH_CHALLENGE_MASK_6, BH_CHALLENGE_MASK_7, SkirmishBattleHonors,
};
use crate::gui::skirmish_setup::{LobbySlot, SkirmishLobby, SlotState};
use game_engine::System::CHALLENGE_MAX_SLOTS;
use gamelogic::helpers::{TheGameLogic, TheScriptEngine, TheVictoryConditions};
use gamelogic::player::{Player, PlayerType, ThePlayerList};
use generals_game_domain::primitives::{GAME_INTERNET, GAME_LAN, GAME_SINGLE_PLAYER, GAME_SKIRMISH};
use std::cell::RefCell;
use std::rc::Rc;

const KEY_ESC: usize = 0x1B;
const KEY_STATE_UP: usize = 0x0001;
const MAX_SLOTS: i32 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum ScoreScreenType {
    #[default]
    SinglePlayer,
    Skirmish,
    Lan,
    Internet,
    Replay,
}

#[derive(Default)]
struct ScoreGather {
    total_money_earned: i32,
    total_money_spent: i32,
    total_units_destroyed: i32,
    total_units_built: i32,
    total_units_lost: i32,
    total_buildings_destroyed: i32,
    total_buildings_built: i32,
    total_buildings_lost: i32,
    side_icon: String,
}

impl ScoreScreenState {
    /// The lobby bound at ScoreScreenInit (owner-less unit fixtures resolve
    /// the test lobby instead).
    fn skirmish_lobby(
        &self,
    ) -> std::sync::Arc<std::sync::Mutex<crate::gui::skirmish_setup::SkirmishSetup>> {
        self.skirmish_setup
            .clone()
            .unwrap_or_else(|| get_skirmish_setup(None))
    }
}

#[derive(Default)]
pub struct ScoreScreenState {
    /// The receiving client's `TheSkirmishGameInfo`, bound at ScoreScreenInit.
    skirmish_setup: Option<std::sync::Arc<std::sync::Mutex<crate::gui::skirmish_setup::SkirmishSetup>>>,
    residual_action: u8,
    parent_id: i32,
    button_ok_id: i32,
    text_entry_chat_id: i32,
    button_emote_id: i32,
    listbox_chat_id: i32,
    listbox_academy_id: i32,
    static_text_academy_title_id: i32,
    chat_box_border_id: i32,
    button_continue_id: i32,
    button_buddies_id: i32,
    button_save_replay_id: i32,
    backdrop_id: i32,
    parent: Option<Rc<RefCell<GameWindow>>>,
    button_ok: Option<Rc<RefCell<GameWindow>>>,
    button_continue: Option<Rc<RefCell<GameWindow>>>,
    button_save_replay: Option<Rc<RefCell<GameWindow>>>,
    text_entry_chat: Option<Rc<RefCell<GameWindow>>>,
    button_emote: Option<Rc<RefCell<GameWindow>>>,
    chat_box_border: Option<Rc<RefCell<GameWindow>>>,
    button_buddies: Option<Rc<RefCell<GameWindow>>>,
    static_text_game_saved: Option<Rc<RefCell<GameWindow>>>,
    backdrop: Option<Rc<RefCell<GameWindow>>>,
    challenge_portrait: Option<Rc<RefCell<GameWindow>>>,
    challenge_remarks: Option<Rc<RefCell<GameWindow>>>,
    challenge_win_loss_text: Option<Rc<RefCell<GameWindow>>>,
    gadget_parent: Option<Rc<RefCell<GameWindow>>>,
    listbox_chat: Option<Rc<RefCell<GameWindow>>>,
    listbox_academy: Option<Rc<RefCell<GameWindow>>>,
    static_text_academy_title: Option<Rc<RefCell<GameWindow>>>,
    override_player_display_name: bool,
    pub(super) recorded_replay: Option<crate::gui::shell::replay_menu::ReplayMenuInputs>,
    can_save_replay: bool,
    need_finish_singleplayer_init: bool,
    waiting_for_mission_checkpoint: bool,
    button_is_finish_campaign: bool,
    pending_final_victory_movie: Option<String>,
    waiting_for_final_victory_movie: bool,
    blank_layout: Option<Rc<RefCell<WindowLayout>>>,
    popup_replay_layout: Option<Rc<RefCell<WindowLayout>>>,
    screen_type: ScoreScreenType,
    play_music: bool,
}

include!("score_screen/helpers_and_mode_init.rs");
include!("score_screen/campaign_finish.rs");
include!("score_screen/roster_and_population.rs");
include!("score_screen/battle_honors.rs");
include!("score_screen/academy_and_player_info.rs");
include!("score_screen/lifecycle.rs");
include!("score_screen/tests.rs");
include!("score_screen/residual_and_os_wnd.rs");
include!("score_screen/os_wnd_and_academy_tests.rs");
