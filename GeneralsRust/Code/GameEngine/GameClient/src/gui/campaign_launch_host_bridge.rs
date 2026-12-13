//! Typed single-player campaign-launch delivery for AuthorityOnly Main.
//!
//! C++ uses one GlobalData/GameInfo path from the shell into GameLogic.  Rust's
//! retail GameClient shell and Main authority are deliberately separate, so a
//! campaign or Challenge launch must carry its exact selection across that
//! boundary instead of letting Main guess from a stale HUD faction.

/// Immutable shell selection that belongs to exactly one queued `MSG_NEW_GAME`.
///
/// `player_template_*` is deliberately opaque to this bridge: Main validates
/// the template only to derive a base faction today.  The active GameLogic
/// PlayerTemplate binding is a separate authority seam, rather than silently
/// treating a General template as an ordinary Team.
pub use game_engine::common::message_stream::ClientCampaignLaunch as HostCampaignLaunchDescriptor;

/// Immutable facts borrowed from the driving native world for one UI operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuWorldFacts {
    pub script_engine_available: bool,
    pub chat: Option<crate::gui::callbacks::ingame_callbacks::ChatWorldFacts>,
    pub game_mode: i32,
    pub client_frame: u32,
    pub logic_frame: u32,
    pub in_game: bool,
    pub in_shell_game: bool,
}

impl Default for MenuWorldFacts {
    fn default() -> Self {
        Self {
            script_engine_available: false,
            chat: None,
            game_mode: 0,
            client_frame: 0,
            logic_frame: 0,
            in_game: false,
            in_shell_game: false,
        }
    }
}

/// Effective authored Shell settings admitted by this client after INI loading.
/// Runtime map selection is carried by the message, never writable GlobalData.
#[derive(Clone, Debug)]
pub struct ShellMapSettings {
    pub initial_file: String,
    pub enabled: bool,
    pub map: String,
}
impl Default for ShellMapSettings {
    fn default() -> Self {
        Self {
            initial_file: String::new(),
            enabled: true,
            map: String::new(),
        }
    }
}

/// The advanced campaign state owned by this score screen's save request.
#[derive(Debug)]
pub struct CampaignCheckpoint {
    pub next_map: String,
    pub description: String,
    pub state: game_engine::System::CampaignManagerXferState,
}

/// A source lifecycle action, delivered after the current UI loans end.
#[derive(Clone, Copy, Debug)]
pub enum MenuLaunchSource {
    MainMenu,
    ChallengeMenu,
    ScoreScreen,
}

#[derive(Debug)]
pub enum MenuHostRequest {
    ClearSelection {
        player_id: u32,
    },
    AcknowledgePopup {
        generation: usize,
    },
    StartCampaign {
        descriptor: HostCampaignLaunchDescriptor,
        clear_previous: bool,
        source: MenuLaunchSource,
    },
    SaveCampaignCheckpoint(CampaignCheckpoint),
    SeedLogic(u32),
    Quit,
    SignalUiInteract(&'static str),
    SetDifficulty(i32),
    ResetPlacement,
    SetCursorVisibility(bool),
}

/// WND state needed after the game authority completes an action.
#[derive(Debug)]
pub enum WndMenuCompletion {
    CampaignLaunch {
        layout: Option<std::rc::Weak<std::cell::RefCell<crate::gui::WindowLayout>>>,
    },
    CampaignCheckpoint {
        parent: std::rc::Weak<std::cell::RefCell<crate::gui::GameWindow>>,
    },
}

#[derive(Debug)]
pub struct QueuedMenuHostRequest {
    action: MenuHostRequest,
    wnd_completion: Option<WndMenuCompletion>,
}

impl QueuedMenuHostRequest {
    pub(crate) fn from_wnd_campaign_launch(
        descriptor: HostCampaignLaunchDescriptor,
        clear_previous: bool,
        layout: Option<std::rc::Weak<std::cell::RefCell<crate::gui::WindowLayout>>>,
    ) -> Self {
        Self {
            action: MenuHostRequest::StartCampaign {
                descriptor,
                clear_previous,
                source: MenuLaunchSource::MainMenu,
            },
            wnd_completion: Some(WndMenuCompletion::CampaignLaunch { layout }),
        }
    }

    pub(crate) fn from_wnd_campaign_checkpoint(
        checkpoint: CampaignCheckpoint,
        parent: std::rc::Weak<std::cell::RefCell<crate::gui::GameWindow>>,
    ) -> Self {
        Self {
            action: MenuHostRequest::SaveCampaignCheckpoint(checkpoint),
            wnd_completion: Some(WndMenuCompletion::CampaignCheckpoint { parent }),
        }
    }

    pub fn into_parts(self) -> (MenuHostRequest, Option<WndMenuCompletion>) {
        (self.action, self.wnd_completion)
    }
}

/// Receiving-client transport only. Campaign runtime state stays in CampaignManager.
#[derive(Default)]
pub struct MenuHostMailbox {
    /// The hosting window can own its splash and reset cover before a shell exists.
    pub(crate) host_presents_startup: bool,
    requests: Vec<QueuedMenuHostRequest>,
    pub(crate) options: crate::gui::options_host_bridge::HostOptionsBridge,
    shell_map: ShellMapSettings,
    shell_map_configured: bool,
}
impl MenuHostMailbox {
    pub fn configure_shell_map(&mut self, settings: ShellMapSettings) {
        self.shell_map = settings;
        self.shell_map_configured = true;
    }
    pub fn shell_map_is_configured(&self) -> bool {
        self.shell_map_configured
    }
    pub fn shell_map_settings(&self) -> &ShellMapSettings {
        &self.shell_map
    }

    pub fn request(&mut self, request: MenuHostRequest) {
        self.requests.push(QueuedMenuHostRequest {
            action: request,
            wnd_completion: None,
        });
    }
    pub(crate) fn request_from_wnd(&mut self, request: QueuedMenuHostRequest) {
        self.requests.push(request);
    }
    pub fn take_requests(&mut self) -> Vec<QueuedMenuHostRequest> {
        std::mem::take(&mut self.requests)
    }
    pub fn has_requests(&self) -> bool {
        !self.requests.is_empty()
    }
    pub fn has_lifecycle_request(&self) -> bool {
        self.requests.iter().any(|request| {
            matches!(
                request.action,
                MenuHostRequest::StartCampaign { .. }
                    | MenuHostRequest::SeedLogic(_)
                    | MenuHostRequest::Quit
            )
        })
    }
    pub fn has_campaign_start(&self) -> bool {
        self.requests.iter().any(|request| {
            matches!(
                request.action,
                MenuHostRequest::StartCampaign {
                    source: MenuLaunchSource::MainMenu,
                    ..
                }
            )
        })
    }
    pub fn clear_pending(&mut self) {
        self.requests.clear();
    }
    pub fn campaign_message(
        descriptor: HostCampaignLaunchDescriptor,
    ) -> crate::message_stream::GameMessage {
        let mut message = crate::message_stream::GameMessage::new(
            crate::message_stream::GameMessageType::NewGame,
        );
        message.append_integer_argument(descriptor.game_mode_code);
        message.append_integer_argument(descriptor.difficulty_code);
        message.append_integer_argument(descriptor.rank_points);
        if let Some(fps) = descriptor.max_fps {
            message.append_integer_argument(fps);
        }
        message.set_campaign_launch(descriptor);
        message
    }
}
