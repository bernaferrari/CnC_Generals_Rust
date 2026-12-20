#![allow(missing_docs)]

//! Message Stream Implementation
//!
//! The MessageStream contains an ordered list of messages which can have one or more
//! prioritized message handler functions ("translators") attached to it.

use super::game_message::*;
use log::{debug, error, info, warn};
use std::collections::LinkedList;
use std::sync::{Arc, RwLock};

/// Immutable, receiving-world facts used by point and marquee selection.
/// Main builds this view in HostObjectStore registration order; GameClient
/// never resolves gameplay objects through a process-wide registry.
#[derive(Debug, Clone, PartialEq)]
pub struct TranslatorPickObjectFact {
    pub object_id: u32,
    pub position: [f32; 3],
    pub locally_controlled: bool,
    pub selectable: bool,
    pub force_attackable: bool,
    pub mine: bool,
    pub shrubbery: bool,
    pub destroyed: bool,
    pub effectively_dead: bool,
    pub unselectable: bool,
    pub masked: bool,
    pub hidden_for_local_player: bool,
    pub structure: bool,
    pub garrisonable: bool,
    pub crate_object: bool,
    pub always_selectable: bool,
    pub infantry: bool,
    pub vehicle: bool,
    pub aircraft: bool,
    /// Object template name for C++ `similarUnitSelection` template matching.
    pub template_name: String,
    /// C++ `object->isContained()` — contained riders never mass-select.
    pub contained: bool,
    /// C++ `object->isOffMap()` — off-map objects never mass-select.
    pub off_map: bool,
    /// C++ `OBJECT_STATUS_IS_CARBOMB` for the car-bomb matching override.
    pub car_bomb: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TranslatorPickDrawableFact {
    pub object_id: u32,
    pub center: [f32; 3],
    pub radius: f32,
}

/// Receiving display camera values needed by pick and marquee queries.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TranslatorPickCamera {
    pub view_matrix: [f32; 16],
    pub projection_matrix: [f32; 16],
    pub camera_position: [f32; 3],
    pub viewport_origin: [i32; 2],
    pub viewport_size: [i32; 2],
}

/// Ordered immutable snapshot of the receiving world's selectable objects.
/// `Some(empty)` is authoritative and must not fall back to any ambient source.
#[derive(Debug, Clone, PartialEq)]
pub struct TranslatorPickObjectView {
    pub local_player_index: i32,
    pub objects: Vec<TranslatorPickObjectFact>,
    pub native_drawables: Vec<TranslatorPickDrawableFact>,
    pub camera: Option<TranslatorPickCamera>,
}

impl TranslatorPickObjectView {
    pub fn get(&self, object_id: u32) -> Option<&TranslatorPickObjectFact> {
        self.objects
            .iter()
            .find(|object| object.object_id == object_id)
    }
}

/// What to do with a GameMessage after a translator has handled it
#[derive(Debug, Clone, PartialEq)]
pub enum GameMessageDisposition {
    /// Continue processing this message through other translators
    KeepMessage,
    /// Destroy this message immediately and don't hand it to any other translators
    DestroyMessage,
}

/// Append sink for survivors of `propagateMessages` (was process COMMAND_LIST_APPEND_FN).
pub type CommandListAppendFn = dyn Fn(Vec<GameMessage>) + Send + Sync + 'static;

#[inline]
fn read_or_recover<T: ?Sized>(lock: &std::sync::RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Register the live `TheCommandList::appendMessageList` sink.
/// C++ `MessageStream::propagateMessages` (MessageStream.cpp:1086) transfers
/// survivors to `TheCommandList` after every translator pass.
pub fn register_command_list_append(append_fn: impl Fn(Vec<GameMessage>) + Send + Sync + 'static) {
    let services = crate::common::common_services::common_services();
    let mut slot = services.command_list_append.lock();
    *slot = Some(Box::new(append_fn));
}

fn deliver_surviving_messages_to_command_list(messages: &[GameMessage]) {
    if messages.is_empty() {
        return;
    }
    let services = crate::common::common_services::common_services();
    let slot = services.command_list_append.lock();
    if let Some(append_fn) = slot.as_ref() {
        append_fn(messages.to_vec());
    }
}

/// A source translator's synchronous operation on its receiving presentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayInputAction {
    IsMoviePlaying,
    StopMovie,
    StopRadarMovie,
    NextObjectiveMovie,
    PlayObjectiveMovie(u8),
    ToggleCameoMovie,
    ToggleLetterbox,
    ToggleMovieCapture,
    ToggleDebug(DisplayDebugKind),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayDebugKind {
    Statistics,
    Particles,
    Audio,
}

/// CommandXlat graphics commands whose marker flag belongs to GameLogic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsMetaAction {
    ToggleBehindBuildings,
    ToggleLowerDetails,
}

/// Synchronous UI operations execute with the receiving manager and callback
/// effects before the translator advances; they are never end-of-frame queues.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiInputAction {
    GraphicsMeta(GraphicsMetaAction),
    DemoMilitarySubtitle,
    ToggleDiplomacy { immediate: bool },
    ToggleControlBar,
    ToggleQuitMenu,
    ToggleShellTopVisibility,
    ActivateHotKey(u32),
}

/// Original camera values observed at a synchronous input boundary.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CameraLocation {
    pub position: [f32; 3],
    pub angle: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub valid: bool,
}
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CameraInputObservation {
    pub width: i32,
    pub height: i32,
    pub location: CameraLocation,
    pub movement_finished: bool,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CameraInputAction {
    Observe,
    SetMouseLock(bool),
    ClearTracking,
    Scroll { x: f32, y: f32 },
    Rotate(f32),
    Pitch(f32),
    ZoomIn,
    ZoomOut,
    ResetPose,
    SetLocation(CameraLocation),
}

/// Rank/science operations that must run on the world receiving this input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceivingRankScienceAction {
    AddPurchasePoint,
    GrantAllSciences,
    GiveRank,
    TakeRank,
    /// An authored script's absolute rank target.
    SetRank(u32),
    AddSkillPoints(i32),
}
/// Immediate presentation callbacks from the receiving native player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceivingRankScienceUi {
    ScienceAdded,
    RankChanged { purchase_points: i32 },
    PurchasePointsChanged { purchase_points: i32 },
}


/// One native window input operation requested by the WindowTranslator.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WindowInputDispatch {
    RankScience(ReceivingRankScienceAction),
    Camera(CameraInputAction),
    OpaqueWindowAtScreen {
        x: i32,
        y: i32,
    },
    Display(DisplayInputAction),
    Ui(UiInputAction),
    Mouse {
        message: u32,
        x: i32,
        y: i32,
        data: u32,
        delta: Option<(i32, i32)>,
    },
    Key {
        key: u8,
        state: u8,
    },
}

/// Result returned by the receiving WindowManager for one input operation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WindowInputDispatchResult {
    RankScienceAccepted,
    Camera(CameraInputObservation),
    OpaqueWindow(bool),
    Display(bool),
    Ui(bool),
    NotUsed,
    Used,
}

/// Position in the translator-major source pass. It owns no message/window/world loan.
#[derive(Debug)]
pub struct PropagationCursor {
    translator_index: usize,
    message_index: usize,
}
impl PropagationCursor {
    /// Source clearGameData removed the old queue, but the translator pass remains active.
    pub fn after_world_reset(mut self) -> Self {
        self.message_index = 0;
        self
    }
}
pub enum PropagationProgress {
    Complete(Vec<GameMessage>),
    HostBoundary(PropagationCursor),
}

/// Borrowed receiver context supplied by the driving GameClient for one stream pass.
pub type WindowInputDispatchFn<'a> = dyn FnMut(
        WindowInputDispatch,
        &mut Vec<GameMessage>,
        &mut dyn std::any::Any,
    ) -> Option<WindowInputDispatchResult>
    + 'a;

/// Read-only facts from the client driving this input operation.
/// A fresh standalone stream starts at frame zero with an inactive Shell.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TranslatorClientObservation {
    pub frame: u32,
    pub logic_frame: u32,
    pub game_mode: i32,
    pub shell_active: bool,
    /// Hosted Main uses the supplied mode, not the active Core world.
    pub native_hosted: bool,
    /// Session lighting values supplied by the receiving client owner.
    /// Integer encoding is the Common INI TimeOfDay discriminant.
    pub time_of_day: i32,
    pub weather_is_snowy: bool,
    pub force_models_to_follow_time_of_day: bool,
    pub force_models_to_follow_weather: bool,
}

/// Trait for game message translators
pub trait GameMessageTranslator: Send + Sync {
    /// Observe the receiving selection translator's control group, if present.
    fn control_group_for_object(&self, _object_id: u32) -> Option<Option<u8>> {
        None
    }

    fn requires_receiving_camera_context(&self) -> bool {
        false
    }
    /// Stateful GUI translators require an explicit synchronous receiving driver.
    fn requires_receiving_window_context(&self) -> bool {
        false
    }
    /// Translate a game message and return what to do with it
    fn translate_game_message(&mut self, msg: &GameMessage) -> GameMessageDisposition;

    /// Translate with a receiving window operation and the translator-pass-local emission sink.
    fn translate_game_message_with_context(
        &mut self,
        msg: &GameMessage,
        _client: TranslatorClientObservation,
        _dispatch_window_input: &mut WindowInputDispatchFn<'_>,
        _emitted_messages: &mut Vec<GameMessage>,
        _pick_view: Option<&TranslatorPickObjectView>,
        _client_ui: &mut dyn std::any::Any,
        _drawable_owner: Option<&mut dyn std::any::Any>,
    ) -> GameMessageDisposition {
        self.translate_game_message(msg)
    }

    /// Optional synchronous receiving speaker loan for callbacks that need to
    /// enqueue EVA feedback on the driving match's advisor.
    fn translate_game_message_with_receiving_eva(
        &mut self,
        msg: &GameMessage,
        client: TranslatorClientObservation,
        dispatch_window_input: &mut WindowInputDispatchFn<'_>,
        emitted_messages: &mut Vec<GameMessage>,
        pick_view: Option<&TranslatorPickObjectView>,
        client_ui: &mut dyn std::any::Any,
        drawable_owner: Option<&mut dyn std::any::Any>,
        _eva: Option<&mut dyn ReceivingEvaFeedback>,
    ) -> GameMessageDisposition {
        self.translate_game_message_with_context(
            msg,
            client,
            dispatch_window_input,
            emitted_messages,
            pick_view,
            client_ui,
            drawable_owner,
        )
    }

    /// Translate with the driving world's optional game-specific recipient.
    fn translate_game_message_with_receiving_world(
        &mut self,
        msg: &GameMessage,
        client: TranslatorClientObservation,
        dispatch: &mut WindowInputDispatchFn<'_>,
        emitted: &mut Vec<GameMessage>,
        pick_view: Option<&TranslatorPickObjectView>,
        client_ui: &mut dyn std::any::Any,
        drawable_owner: Option<&mut dyn std::any::Any>,
        eva: Option<&mut dyn ReceivingEvaFeedback>,
        _world: Option<&dyn std::any::Any>,
        _command_map: Option<&dyn std::any::Any>,
    ) -> GameMessageDisposition {
        self.translate_game_message_with_receiving_eva(
            msg, client, dispatch, emitted, pick_view, client_ui, drawable_owner, eva,
        )
    }
}

/// Narrow synchronous feedback requested by native placement confirmation.
pub trait ReceivingEvaFeedback {
    fn request_insufficient_funds(&mut self);
}

/// Internal translator data structure
struct TranslatorData {
    id: TranslatorID,
    translator: Arc<RwLock<dyn GameMessageTranslator>>,
    priority: u32,
}

impl std::fmt::Debug for TranslatorData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TranslatorData")
            .field("id", &self.id)
            .field("priority", &self.priority)
            .field("translator_type", &"GameMessageTranslator")
            .finish()
    }
}

impl TranslatorData {
    fn new(
        id: TranslatorID,
        translator: Arc<RwLock<dyn GameMessageTranslator>>,
        priority: u32,
    ) -> Self {
        Self {
            id,
            translator,
            priority,
        }
    }
}

/// Base functionality for message lists
pub trait SubsystemInterface {
    /// Initialize the subsystem
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>>;

    /// Reset the subsystem
    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>>;

    /// Update the subsystem (called each frame)
    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>>;
}

/// Base class for game message lists
pub struct GameMessageList {
    messages: LinkedList<GameMessage>,
}

impl GameMessageList {
    pub fn new() -> Self {
        Self {
            messages: LinkedList::new(),
        }
    }

    /// Get the first message in the list
    pub fn get_first_message(&self) -> Option<&GameMessage> {
        self.messages.front()
    }

    /// Add message to end of the list
    pub fn append_message(&mut self, msg: GameMessage) {
        debug!("Appending message: {}", msg.get_command_as_string());
        self.messages.push_back(msg);
    }

    /// Insert a message at `index` (0-based), shifting later messages back.
    /// C++ GameMessageList::insertMessage (MessageStream.cpp:721-740) splices
    /// the message into the linked list immediately after its anchor.
    pub fn insert_message_at(&mut self, msg: GameMessage, index: usize) {
        debug!("Inserting message: {}", msg.get_command_as_string());
        if index >= self.messages.len() {
            self.messages.push_back(msg);
            return;
        }
        let mut msg = Some(msg);
        let mut new_list = LinkedList::new();
        for (i, existing) in self.messages.split_off(0).into_iter().enumerate() {
            if i == index {
                if let Some(msg) = msg.take() {
                    new_list.push_back(msg);
                }
            }
            new_list.push_back(existing);
        }
        self.messages = new_list;
    }

    /// Insert message after a specific message
    pub fn insert_message(
        &mut self,
        msg: GameMessage,
        _after_msg: Option<&GameMessage>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        debug!("Inserting message: {}", msg.get_command_as_string());

        // For simplicity, we'll just append to the end for now
        // A full implementation would need to track message positions
        self.messages.push_back(msg);
        Ok(())
    }

    /// Remove a specific message from the list
    pub fn remove_message(&mut self, msg_to_remove: &GameMessage) -> bool {
        let mut new_list = LinkedList::new();
        let mut removed = false;

        while let Some(msg) = self.messages.pop_front() {
            if !removed && std::ptr::eq(&msg, msg_to_remove) {
                debug!("Removed message: {}", msg_to_remove.get_command_as_string());
                removed = true;
            } else {
                new_list.push_back(msg);
            }
        }

        self.messages = new_list;
        removed
    }

    /// Remove the message at `index` (0-based). Returns true if a message was removed.
    pub fn remove_message_at(&mut self, index: usize) -> bool {
        if index >= self.messages.len() {
            return false;
        }
        let mut new_list = LinkedList::new();
        for (i, msg) in self.messages.split_off(0).into_iter().enumerate() {
            if i != index {
                new_list.push_back(msg);
            }
        }
        self.messages = new_list;
        true
    }

    /// Check if the list contains a message of the specified type
    pub fn contains_message_of_type(&self, message_type: &GameMessageType) -> bool {
        self.messages.iter().any(|msg| {
            // Compare discriminants for enum equality
            std::mem::discriminant(msg.get_type()) == std::mem::discriminant(message_type)
        })
    }

    /// Get the number of messages in the list
    pub fn message_count(&self) -> usize {
        self.messages.len()
    }

    /// Clear all messages
    pub fn clear(&mut self) {
        debug!("Clearing {} messages from list", self.messages.len());
        self.messages.clear();
    }

    /// Get an iterator over all messages
    pub fn iter(&self) -> std::collections::linked_list::Iter<'_, GameMessage> {
        self.messages.iter()
    }

    /// Get a mutable iterator over all messages
    pub fn iter_mut(&mut self) -> std::collections::linked_list::IterMut<'_, GameMessage> {
        self.messages.iter_mut()
    }

    /// Take all messages and return them, leaving the list empty
    pub fn take_all_messages(&mut self) -> LinkedList<GameMessage> {
        std::mem::replace(&mut self.messages, LinkedList::new())
    }
}

impl Default for GameMessageList {
    fn default() -> Self {
        Self::new()
    }
}

impl SubsystemInterface for GameMessageList {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        debug!("Initializing GameMessageList");
        Ok(())
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        debug!("Resetting GameMessageList");
        self.clear();
        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        // Base implementation does nothing
        Ok(())
    }
}

/// The main MessageStream that processes messages through translators
pub struct MessageStream {
    base: GameMessageList,
    translators: Vec<TranslatorData>,
    next_translator_id: TranslatorID,
}

impl MessageStream {
    pub fn new() -> Self {
        Self {
            base: GameMessageList::new(),
            translators: Vec::new(),
            next_translator_id: 1,
        }
    }
    /// Query translator-owned group membership without publishing another registry.
    pub fn control_group_for_object(&self, object_id: u32) -> Option<Option<u8>> {
        self.translators.iter().find_map(|entry| {
            read_or_recover(&entry.translator)
                .control_group_for_object(object_id)
        })
    }


    /// Append a message of the specified type to the end of the stream
    pub fn append_message(&mut self, message_type: GameMessageType) -> &mut GameMessage {
        let msg = GameMessage::new(message_type);
        self.base.append_message(msg);
        // Return a reference to the last message
        self.base
            .messages
            .back_mut()
            .expect("append_message pushed a message")
    }

    /// Append a message materialized by a synchronous receiving callback.
    pub fn append_message_value(&mut self, message: GameMessage) {
        self.base.append_message(message);
    }

    /// Insert a message after another message
    pub fn insert_message(
        &mut self,
        message_type: GameMessageType,
        after_msg: Option<&GameMessage>,
    ) -> Result<&mut GameMessage, Box<dyn std::error::Error>> {
        let msg = GameMessage::new(message_type);
        self.base.insert_message(msg, after_msg)?;
        // Return a reference to the last message (simplified)
        self.base
            .messages
            .back_mut()
            .ok_or_else(|| "message stream empty after insert_message".into())
    }

    /// Propagate messages through all attached translators.
    ///
    /// C++ `MessageStream::propagateMessages` (MessageStream.cpp:1054-1092):
    /// outer loop over translators, inner loop over the live message list.
    /// A message appended during a translator's pass is seen by later iterations
    /// of that same pass. Survivors transfer to TheCommandList and the stream
    /// is then cleared.
    pub fn propagate_messages(&mut self) -> Result<Vec<GameMessage>, Box<dyn std::error::Error>> {
        for entry in &self.translators {
            let translator = entry.translator.read().map_err(|error| {
                std::io::Error::other(format!("translator lock poisoned: {error}"))
            })?;
            if translator.requires_receiving_window_context() {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput,
                    "GUI message propagation requires the receiving window dispatcher; use propagate_messages_with_context").into());
            }
        }

        let mut no_window_dispatch =
            |_: WindowInputDispatch, _: &mut Vec<GameMessage>, _: &mut dyn std::any::Any| None;
        self.propagate_messages_with_context(&mut no_window_dispatch, &mut ())
    }

    /// Propagate using the driving client's synchronous window dispatcher.
    pub fn propagate_messages_with_context(
        &mut self,
        dispatch_window_input: &mut WindowInputDispatchFn<'_>,
        client_ui: &mut dyn std::any::Any,
    ) -> Result<Vec<GameMessage>, Box<dyn std::error::Error>> {
        match self.propagate_messages_until_host_boundary(
            dispatch_window_input,
            None,
            &mut || false,
            &mut || Some(TranslatorClientObservation::default()),
            client_ui,
            None,
            None,
        )? {
            PropagationProgress::Complete(messages) => Ok(messages),
            PropagationProgress::HostBoundary(_) => {
                unreachable!("generic propagation does not request a host boundary")
            }
        }
    }

    pub fn propagate_messages_until_host_boundary(
        &mut self,
        dispatch_window_input: &mut WindowInputDispatchFn<'_>,
        cursor: Option<PropagationCursor>,
        should_yield: &mut dyn FnMut() -> bool,
        observe_client: &mut dyn FnMut() -> Option<TranslatorClientObservation>,
        client_ui: &mut dyn std::any::Any,
        mut drawable_owner: Option<&mut dyn std::any::Any>,
        pick_view: Option<&TranslatorPickObjectView>,
    ) -> Result<PropagationProgress, Box<dyn std::error::Error>> {
        self.propagate_messages_until_host_boundary_with_receiving_eva(
            dispatch_window_input,
            cursor,
            should_yield,
            observe_client,
            client_ui,
            drawable_owner,
            pick_view,
            None,
            None,
            None,
        )
    }

    pub fn propagate_messages_until_host_boundary_with_receiving_eva(
        &mut self,
        dispatch_window_input: &mut WindowInputDispatchFn<'_>,
        cursor: Option<PropagationCursor>,
        should_yield: &mut dyn FnMut() -> bool,
        observe_client: &mut dyn FnMut() -> Option<TranslatorClientObservation>,
        client_ui: &mut dyn std::any::Any,
        mut drawable_owner: Option<&mut dyn std::any::Any>,
        pick_view: Option<&TranslatorPickObjectView>,
        mut eva: Option<&mut dyn ReceivingEvaFeedback>,
        world: Option<&dyn std::any::Any>,
        command_map: Option<&dyn std::any::Any>,
    ) -> Result<PropagationProgress, Box<dyn std::error::Error>> {
        // A missing standalone camera is a configuration error before any
        // translator can mutate its UI or consume input. Native-hosted clients
        // do not register the classic camera translator.
        for entry in &self.translators {
            let translator = entry.translator.read().map_err(|error| {
                std::io::Error::other(format!("translator lock poisoned: {error}"))
            })?;
            if translator.requires_receiving_camera_context() {
                let observed = dispatch_window_input(
                    WindowInputDispatch::Camera(CameraInputAction::Observe),
                    &mut Vec::new(),
                    client_ui,
                );
                if !matches!(observed, Some(WindowInputDispatchResult::Camera(_))) {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "standalone camera translation requires its receiving View",
                    )
                    .into());
                }
                break;
            }
        }

        debug!(
            "Propagating {} messages through {} translators",
            self.base.message_count(),
            self.translators.len()
        );

        // Sort translators by priority (lower priority = higher precedence)
        if cursor.is_none() {
            self.translators.sort_by_key(|t| t.priority);
        }
        let mut translator_idx = cursor.as_ref().map_or(0, |cursor| cursor.translator_index);
        let mut resume_index = cursor.map_or(0, |cursor| cursor.message_index);
        while translator_idx < self.translators.len() {
            let translator = self.translators[translator_idx].translator.clone();
            let translator_id = self.translators[translator_idx].id;
            let mut idx = std::mem::take(&mut resume_index);
            while idx < self.base.message_count() {
                let Some(message) = self.base.messages.iter().nth(idx).cloned() else {
                    break;
                };
                let client = observe_client().ok_or_else(|| {
                    std::io::Error::new(
                        std::io::ErrorKind::WouldBlock,
                        "message translation requires its released receiving Shell",
                    )
                })?;
                let mut emitted = Vec::new();
                let disposition = match translator.write() {
                    Ok(mut translator) => translator.translate_game_message_with_receiving_world(
                        &message,
                        client,
                        dispatch_window_input,
                        &mut emitted,
                        pick_view,
                        client_ui,
                        drawable_owner.as_deref_mut(),
                        eva.as_mut()
                            .map(|receiver| &mut **receiver as &mut dyn ReceivingEvaFeedback),
                        world,
                        command_map,
                    ),
                    Err(e) => {
                        error!("Failed to acquire translator lock: {}", e);
                        GameMessageDisposition::KeepMessage
                    }
                };

                if !emitted.is_empty() {
                    // C++ MetaEvent.cpp:578-596 synthesizes mouse clicks with
                    // insertMessage, splicing them immediately after the raw
                    // button-up; every other emission uses appendMessage (list
                    // tail) and later iterations of this pass see them there.
                    let mut insert_at = idx + 1;
                    for new_message in emitted {
                        if matches!(
                            new_message.get_type(),
                            GameMessageType::MouseLeftClick(..)
                                | GameMessageType::MouseLeftDoubleClick(..)
                                | GameMessageType::MouseMiddleClick(..)
                                | GameMessageType::MouseMiddleDoubleClick(..)
                                | GameMessageType::MouseRightClick(..)
                                | GameMessageType::MouseRightDoubleClick(..)
                        ) {
                            self.base.insert_message_at(new_message, insert_at);
                            insert_at += 1;
                        } else {
                            self.base.append_message(new_message);
                        }
                    }
                }

                match disposition {
                    GameMessageDisposition::KeepMessage => {
                        debug!(
                            "Translator {} kept message: {}",
                            translator_id,
                            message.get_command_as_string()
                        );
                        idx += 1;
                    }
                    GameMessageDisposition::DestroyMessage => {
                        debug!(
                            "Translator {} destroyed message: {}",
                            translator_id,
                            message.get_command_as_string()
                        );
                        let _ = self.base.remove_message_at(idx);
                    }
                }
                if should_yield() {
                    return Ok(PropagationProgress::HostBoundary(PropagationCursor {
                        translator_index: translator_idx,
                        message_index: idx,
                    }));
                }
            }
            translator_idx += 1;
        }

        let completed_messages: Vec<GameMessage> =
            self.base.take_all_messages().into_iter().collect();
        deliver_surviving_messages_to_command_list(&completed_messages);

        debug!(
            "Propagation complete. {} messages remaining",
            completed_messages.len()
        );
        Ok(PropagationProgress::Complete(completed_messages))
    }

    /// Attach a translator to the stream at the specified priority
    /// Lower priority values are executed first
    pub fn attach_translator(
        &mut self,
        translator: Arc<RwLock<dyn GameMessageTranslator>>,
        priority: u32,
    ) -> TranslatorID {
        let id = self.next_translator_id;
        self.next_translator_id += 1;

        let translator_data = TranslatorData::new(id, translator, priority);
        self.translators.push(translator_data);

        info!(
            "Attached translator with ID {} at priority {}",
            id, priority
        );
        id
    }

    /// Find a translator by ID
    pub fn find_translator(
        &self,
        id: TranslatorID,
    ) -> Option<Arc<RwLock<dyn GameMessageTranslator>>> {
        self.translators
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.translator.clone())
    }

    /// Remove a translator by ID
    pub fn remove_translator(&mut self, id: TranslatorID) -> bool {
        let initial_len = self.translators.len();
        self.translators.retain(|t| t.id != id);
        let removed = self.translators.len() < initial_len;

        if removed {
            info!("Removed translator with ID {}", id);
        } else {
            warn!("Attempted to remove non-existent translator with ID {}", id);
        }

        removed
    }

    /// Get the number of attached translators
    pub fn translator_count(&self) -> usize {
        self.translators.len()
    }

    /// Get the number of messages currently in the stream
    pub fn message_count(&self) -> usize {
        self.base.message_count()
    }

    /// Check if the stream contains a message of the specified type
    pub fn contains_message_of_type(&self, message_type: &GameMessageType) -> bool {
        self.base.contains_message_of_type(message_type)
    }

    /// Clear all messages from the stream
    pub fn clear_messages(&mut self) {
        self.base.clear();
    }

    /// Get access to the underlying message list
    pub fn get_messages(&self) -> &GameMessageList {
        &self.base
    }
}

impl Default for MessageStream {
    fn default() -> Self {
        Self::new()
    }
}

impl SubsystemInterface for MessageStream {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        info!("Initializing MessageStream");
        self.base.init()
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        info!("Resetting MessageStream");
        self.base.reset()?;
        self.translators.clear();
        self.next_translator_id = 1;
        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        // C++ MessageStream::update is empty; propagate is owned by GameEngine::update.
        Ok(())
    }
}

/// This application's message stream (C++ `TheMessageStream`): owned by the
/// application channels every `CommonServices` bag of one game shares, so
/// each game instance has its own stream.
pub fn get_message_stream() -> Arc<RwLock<MessageStream>> {
    Arc::clone(&crate::common::common_services::common_services().application.message_stream)
}

/// Convenience function to append a message to the global stream
pub fn append_message_to_stream(
    message_type: GameMessageType,
) -> Result<(), Box<dyn std::error::Error>> {
    let stream_arc = get_message_stream();
    let mut stream = stream_arc
        .write()
        .map_err(|_| "Failed to acquire message stream lock")?;
    stream.append_message(message_type);
    Ok(())
}

/// Convenience function to check if the global stream contains a message type
pub fn stream_contains_message_type(
    message_type: &GameMessageType,
) -> Result<bool, Box<dyn std::error::Error>> {
    let stream_arc = get_message_stream();
    let stream = stream_arc
        .read()
        .map_err(|_| "Failed to acquire message stream lock")?;
    Ok(stream.contains_message_of_type(message_type))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TestTranslator {
        id: String,
        call_count: AtomicUsize,
        should_destroy: bool,
    }

    impl TestTranslator {
        fn new(id: &str, should_destroy: bool) -> Self {
            Self {
                id: id.to_string(),
                call_count: AtomicUsize::new(0),
                should_destroy,
            }
        }

        fn get_call_count(&self) -> usize {
            self.call_count.load(Ordering::SeqCst)
        }
    }

    impl GameMessageTranslator for TestTranslator {
        fn translate_game_message(&mut self, _msg: &GameMessage) -> GameMessageDisposition {
            self.call_count.fetch_add(1, Ordering::SeqCst);
            if self.should_destroy {
                GameMessageDisposition::DestroyMessage
            } else {
                GameMessageDisposition::KeepMessage
            }
        }
    }

    #[test]
    fn test_game_message_list() {
        let mut list = GameMessageList::new();

        assert_eq!(list.message_count(), 0);
        assert!(list.get_first_message().is_none());

        let msg = GameMessage::new(GameMessageType::Invalid);
        list.append_message(msg);

        assert_eq!(list.message_count(), 1);
        assert!(list.get_first_message().is_some());

        assert!(list.contains_message_of_type(&GameMessageType::Invalid));
        assert!(!list.contains_message_of_type(&GameMessageType::NewGame));

        list.clear();
        assert_eq!(list.message_count(), 0);
    }

    #[test]
    fn test_message_stream_basic() {
        let mut stream = MessageStream::new();

        assert_eq!(stream.message_count(), 0);
        assert_eq!(stream.translator_count(), 0);

        stream.append_message(GameMessageType::Invalid);
        assert_eq!(stream.message_count(), 1);

        stream.clear_messages();
        assert_eq!(stream.message_count(), 0);
    }

    #[test]
    fn test_translator_attachment() {
        let mut stream = MessageStream::new();

        let translator1 = Arc::new(RwLock::new(TestTranslator::new("test1", false)));
        let translator2 = Arc::new(RwLock::new(TestTranslator::new("test2", true)));

        let id1 = stream.attach_translator(translator1.clone(), 10);
        let id2 = stream.attach_translator(translator2.clone(), 5);

        assert_eq!(stream.translator_count(), 2);
        assert_ne!(id1, id2);

        assert!(stream.find_translator(id1).is_some());
        assert!(stream.find_translator(id2).is_some());
        assert!(stream.find_translator(999).is_none());

        assert!(stream.remove_translator(id1));
        assert_eq!(stream.translator_count(), 1);
        assert!(!stream.remove_translator(id1)); // Already removed
    }

    #[test]
    fn test_message_propagation() {
        let mut stream = MessageStream::new();

        let translator1 = Arc::new(RwLock::new(TestTranslator::new("keeper", false)));
        let translator2 = Arc::new(RwLock::new(TestTranslator::new("destroyer", true)));

        // Attach in reverse priority order to test sorting
        stream.attach_translator(translator2.clone(), 20); // Higher priority, runs later
        stream.attach_translator(translator1.clone(), 10); // Lower priority, runs first

        // Add some messages
        stream.append_message(GameMessageType::Invalid);
        stream.append_message(GameMessageType::NewGame);

        assert_eq!(stream.message_count(), 2);

        // Propagate messages
        let completed_messages = stream.propagate_messages().unwrap();

        // Both translators should have been called for each message
        assert_eq!(translator1.read().unwrap().get_call_count(), 2);
        assert_eq!(translator2.read().unwrap().get_call_count(), 2);

        // Since translator2 destroys messages, no messages should remain
        assert_eq!(completed_messages.len(), 0);
    }

    #[test]
    fn test_message_propagation_keep() {
        let mut stream = MessageStream::new();

        let translator1 = Arc::new(RwLock::new(TestTranslator::new("keeper1", false)));
        let translator2 = Arc::new(RwLock::new(TestTranslator::new("keeper2", false)));

        stream.attach_translator(translator1.clone(), 10);
        stream.attach_translator(translator2.clone(), 20);

        stream.append_message(GameMessageType::Invalid);

        let completed_messages = stream.propagate_messages().unwrap();

        // Both translators should have been called
        assert_eq!(translator1.read().unwrap().get_call_count(), 1);
        assert_eq!(translator2.read().unwrap().get_call_count(), 1);

        // Message should be kept
        assert_eq!(completed_messages.len(), 1);
    }

    #[test]
    fn test_subsystem_interface() {
        let mut stream = MessageStream::new();

        assert!(stream.init().is_ok());
        assert!(stream.update().is_ok());
        assert!(stream.reset().is_ok());

        // After reset, translators should be cleared
        assert_eq!(stream.translator_count(), 0);
        assert_eq!(stream.message_count(), 0);
    }

    #[test]
    fn test_global_message_stream() {
        // Test that we can get the global stream
        let stream1 = get_message_stream();
        let stream2 = get_message_stream();

        // Both should point to the same instance
        assert!(Arc::ptr_eq(&stream1, &stream2));

        // Test convenience functions
        assert!(append_message_to_stream(GameMessageType::Invalid).is_ok());
        assert!(stream_contains_message_type(&GameMessageType::Invalid).unwrap());
        assert!(!stream_contains_message_type(&GameMessageType::NewGame).unwrap());
    }
    #[test]
    fn meta_demo_instant_quit_appends_to_stream_like_winmain() {
        // hq-x14su / C++ WinMain.cpp:361,373 append MSG_META_DEMO_INSTANT_QUIT.
        // Platform push_message maps MetaInstantQuit -> MetaDemoInstantQuit via
        // append_message_to_stream; this proves the stream receives it.
        let stream = get_message_stream();
        {
            let mut guard = stream.write().unwrap();
            *guard = MessageStream::new();
        }
        assert!(append_message_to_stream(GameMessageType::MetaDemoInstantQuit).is_ok());
        assert!(
            stream_contains_message_type(&GameMessageType::MetaDemoInstantQuit).unwrap(),
            "close/session-end must deliver MetaDemoInstantQuit onto the stream"
        );
    }


    #[test]
    fn test_message_insertion() {
        let mut stream = MessageStream::new();

        stream.append_message(GameMessageType::Invalid);

        // Test inserting after a message
        let result = stream.insert_message(GameMessageType::NewGame, None);
        assert!(result.is_ok());
        assert_eq!(stream.message_count(), 2);
    }

    #[test]
    fn test_priority_ordering() {
        let mut stream = MessageStream::new();

        let high_priority = Arc::new(RwLock::new(TestTranslator::new("high", false)));
        let low_priority = Arc::new(RwLock::new(TestTranslator::new("low", false)));
        let medium_priority = Arc::new(RwLock::new(TestTranslator::new("medium", false)));

        // Attach in random order
        stream.attach_translator(medium_priority.clone(), 50);
        stream.attach_translator(high_priority.clone(), 10); // Should run first
        stream.attach_translator(low_priority.clone(), 100); // Should run last

        stream.append_message(GameMessageType::Invalid);
        let _result = stream.propagate_messages().unwrap();

        // All should have been called exactly once
        assert_eq!(high_priority.read().unwrap().get_call_count(), 1);
        assert_eq!(medium_priority.read().unwrap().get_call_count(), 1);
        assert_eq!(low_priority.read().unwrap().get_call_count(), 1);
    }

    struct EmittingTranslator {
        emit_on: GameMessageType,
        emitted: GameMessageType,
        seen: Vec<GameMessageType>,
    }

    impl GameMessageTranslator for EmittingTranslator {
        fn translate_game_message(&mut self, _msg: &GameMessage) -> GameMessageDisposition {
            panic!("emitting translator requires its receiving sink")
        }
        fn translate_game_message_with_context(
            &mut self,
            msg: &GameMessage,
            _client: TranslatorClientObservation,
            _dispatch: &mut WindowInputDispatchFn<'_>,
            emitted: &mut Vec<GameMessage>,
            _pick_view: Option<&TranslatorPickObjectView>,
            _ui: &mut dyn std::any::Any,
            _drawable_owner: Option<&mut dyn std::any::Any>,
        ) -> GameMessageDisposition {
            self.seen.push(msg.get_type().clone());
            if std::mem::discriminant(msg.get_type()) == std::mem::discriminant(&self.emit_on) {
                emitted.push(GameMessage::new(self.emitted.clone()));
            }
            GameMessageDisposition::KeepMessage
        }
    }

    /// C++ MessageStream.cpp:1059-1081 — translator-outer, message-inner.
    /// A message appended during translator A's pass is seen by later iterations
    /// of that same pass, then by translator B.
    #[test]
    fn propagate_is_translator_major_and_same_pass_sees_appended() {
        let mut stream = MessageStream::new();
        let first = Arc::new(RwLock::new(EmittingTranslator {
            emit_on: GameMessageType::Invalid,
            emitted: GameMessageType::NewGame,
            seen: Vec::new(),
        }));
        let second = Arc::new(RwLock::new(EmittingTranslator {
            emit_on: GameMessageType::ClearGameData,
            emitted: GameMessageType::ClearGameData,
            seen: Vec::new(),
        }));
        stream.attach_translator(first.clone(), 10);
        stream.attach_translator(second.clone(), 20);
        stream.append_message(GameMessageType::Invalid);

        let survivors = stream.propagate_messages().unwrap();
        assert_eq!(survivors.len(), 2);

        let first_seen = first.read().unwrap().seen.clone();
        let second_seen = second.read().unwrap().seen.clone();
        assert_eq!(
            first_seen,
            vec![GameMessageType::Invalid, GameMessageType::NewGame],
            "same translator pass must see messages it appended (MessageStream.cpp:1062-1081)"
        );
        assert_eq!(
            second_seen,
            vec![GameMessageType::Invalid, GameMessageType::NewGame],
            "later translators must see survivors including same-pass appends"
        );
    }

    #[test]
    fn menu_owner_host_yield_releases_message_and_reset_discards_old_tail() {
        if matches!(
            crate::test_process::run_bounded(
                module_path!(),
                "menu_owner_host_yield_releases_message_and_reset_discards_old_tail"
            ),
            crate::test_process::TestProcess::ParentVerified
        ) {
            return;
        }
        let mut stream = MessageStream::new();
        let first = Arc::new(RwLock::new(EmittingTranslator {
            emit_on: GameMessageType::Invalid,
            emitted: GameMessageType::NewGame,
            seen: Vec::new(),
        }));
        let second = Arc::new(RwLock::new(EmittingTranslator {
            emit_on: GameMessageType::ClearGameData,
            emitted: GameMessageType::ClearGameData,
            seen: Vec::new(),
        }));
        // The second translator must not emit during this regression test.
        second.write().unwrap().emit_on = GameMessageType::LogicCRC(99);
        stream.attach_translator(first.clone(), 10);
        stream.attach_translator(second.clone(), 20);
        stream.append_message(GameMessageType::Invalid);
        stream.append_message(GameMessageType::LogicCRC(7));
        let cursor = match stream
            .propagate_messages_until_host_boundary(
                &mut |_, _, _| None,
                None,
                &mut || true,
                &mut || Some(TranslatorClientObservation::default()),
                &mut (),
                None,
                None,
            )
            .unwrap()
        {
            PropagationProgress::HostBoundary(cursor) => cursor,
            PropagationProgress::Complete(_) => {
                panic!("source message must yield before the old tail")
            }
        };
        assert_eq!(first.read().unwrap().seen, vec![GameMessageType::Invalid]);
        assert!(second.read().unwrap().seen.is_empty());
        stream.clear_messages();
        stream.append_message(GameMessageType::ClearGameData);
        let complete = stream
            .propagate_messages_until_host_boundary(
                &mut |_, _, _| None,
                Some(cursor.after_world_reset()),
                &mut || false,
                &mut || Some(TranslatorClientObservation::default()),
                &mut (),
                None,
                None,
            )
            .unwrap();
        let PropagationProgress::Complete(messages) = complete else {
            panic!("resumed source pass did not finish");
        };
        assert_eq!(messages.len(), 1);
        assert_eq!(
            first.read().unwrap().seen,
            vec![GameMessageType::Invalid, GameMessageType::ClearGameData]
        );
        assert_eq!(
            second.read().unwrap().seen,
            vec![GameMessageType::ClearGameData]
        );
    }

    #[test]
    fn propagate_delivers_survivors_to_registered_command_list() {
        if matches!(
            crate::test_process::run_bounded(
                module_path!(),
                "propagate_delivers_survivors_to_registered_command_list"
            ),
            crate::test_process::TestProcess::ParentVerified
        ) {
            return;
        }
        use std::sync::Mutex;
        struct DeliveredSlot(Mutex<Vec<GameMessageType>>);
        impl std::ops::Deref for DeliveredSlot {
            type Target = Mutex<Vec<GameMessageType>>;
            fn deref(&self) -> &Self::Target { &self.0 }
        }
        static DELIVERED: DeliveredSlot = DeliveredSlot(Mutex::new(Vec::new()));
        {
            let mut delivered = DELIVERED.0.lock().unwrap();
            delivered.clear();
        }
        register_command_list_append(|messages| {
            DELIVERED
                .lock()
                .unwrap()
                .extend(messages.into_iter().map(|m| m.get_type().clone()));
        });

        let mut stream = MessageStream::new();
        stream.append_message(GameMessageType::Invalid);
        let _ = stream.propagate_messages().unwrap();

        let delivered = DELIVERED.0.lock().unwrap().clone();
        assert_eq!(delivered, vec![GameMessageType::Invalid]);
        register_command_list_append(|_| {});
    }
}
