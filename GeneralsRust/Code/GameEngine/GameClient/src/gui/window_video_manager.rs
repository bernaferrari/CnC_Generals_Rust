//! Window video manager (matches WindowVideoManager.cpp).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use crate::video_buffer::{SoftwareVideoBuffer, VideoBufferHandle, VideoBufferType};
use crate::video_player::VideoPlayerInterface;
#[cfg(test)]
use crate::video_player::get_video_player;
use crate::video_stream::VideoStreamInterface;

use super::game_window::GameWindow;

pub fn with_window_video_manager<R>(
    manager: &mut WindowVideoManager,
    f: impl FnOnce(&mut WindowVideoManager) -> R,
) -> R {
    f(manager)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowVideoPlayType {
    Once,
    Loop,
    ShowLastFrame,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowVideoState {
    Start,
    Stop,
    Pause,
    Play,
    Hidden,
}

/// Snapshot of an active window movie used by blocking load-screen preludes.
/// The manager intentionally keeps movie ownership private; callers only need
/// the authored frame boundary, never a mutable stream handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowMovieProgress {
    pub frame_index: i32,
    pub frame_count: i32,
    pub frame_ready: bool,
}

pub struct WindowVideo {
    play_type: WindowVideoPlayType,
    window: Option<Weak<RefCell<GameWindow>>>,
    video_buffer: Option<VideoBufferHandle>,
    video_stream: Option<Box<dyn VideoStreamInterface>>,
    movie_name: String,
    state: WindowVideoState,
}

impl Default for WindowVideo {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowVideo {
    pub fn new() -> Self {
        Self {
            play_type: WindowVideoPlayType::Once,
            window: None,
            video_buffer: None,
            video_stream: None,
            movie_name: String::new(),
            state: WindowVideoState::Stop,
        }
    }

    pub fn init(
        &mut self,
        window: Rc<RefCell<GameWindow>>,
        movie_name: String,
        play_type: WindowVideoPlayType,
        video_buffer: VideoBufferHandle,
        video_stream: Box<dyn VideoStreamInterface>,
    ) {
        self.window = Some(Rc::downgrade(&window));
        self.movie_name = movie_name;
        self.play_type = play_type;
        self.video_buffer = Some(video_buffer.clone());
        self.video_stream = Some(video_stream);
        self.state = WindowVideoState::Play;
        window.borrow_mut().set_video_buffer(Some(video_buffer));
    }

    pub fn set_window_state(&mut self, state: WindowVideoState) {
        self.state = state;
        if let Some(window) = self.window.as_ref().and_then(|w| w.upgrade()) {
            match self.state {
                WindowVideoState::Stop => window.borrow_mut().set_video_buffer(None),
                WindowVideoState::Play | WindowVideoState::Pause => window
                    .borrow_mut()
                    .set_video_buffer(self.video_buffer.clone()),
                WindowVideoState::Start | WindowVideoState::Hidden => {}
            }
        }
    }

    pub fn play_type(&self) -> WindowVideoPlayType {
        self.play_type
    }

    pub fn state(&self) -> WindowVideoState {
        self.state
    }

    pub fn movie_name(&self) -> &str {
        &self.movie_name
    }

    pub fn window(&self) -> Option<Rc<RefCell<GameWindow>>> {
        self.window.as_ref().and_then(|w| w.upgrade())
    }

    pub fn video_stream_mut(&mut self) -> Option<&mut (dyn VideoStreamInterface + 'static)> {
        self.video_stream.as_deref_mut()
    }

    pub fn video_stream(&self) -> Option<&(dyn VideoStreamInterface + 'static)> {
        self.video_stream.as_deref()
    }

    pub fn video_buffer(&self) -> Option<VideoBufferHandle> {
        self.video_buffer.clone()
    }
}

impl Drop for WindowVideo {
    fn drop(&mut self) {
        if let Some(window) = self.window.as_ref().and_then(|w| w.upgrade()) {
            window.borrow_mut().set_video_buffer(None);
        }
        if let Some(stream) = self.video_stream.take() {
            stream.close();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LoadMovieLayer {
    Background,
    Left,
    Right,
    Versus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum VideoTarget {
    Window(usize),
    Loading(LoadMovieLayer),
}

pub struct WindowVideoManager {
    playing_videos: HashMap<VideoTarget, WindowVideo>,
    host_loading: bool,
    stop_all_movies: bool,
    pause_all_movies: bool,
    objective_movie_index: u8,
    residual_action: ResidualWindowVideoAction,
    video_player_slot: Option<crate::video_player::VideoPlayerHandle>,
}

impl Default for WindowVideoManager {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowVideoManager {
    pub fn new() -> Self {
        Self {
            playing_videos: HashMap::new(),
            host_loading: false,
            stop_all_movies: false,
            pause_all_movies: false,
            objective_movie_index: 0,
            residual_action: ResidualWindowVideoAction::None,
            video_player_slot: None,
        }
    }

    pub fn init(&mut self) {
        self.playing_videos.clear();
        self.objective_movie_index = 0;
        self.stop_all_movies = false;
        self.pause_all_movies = false;
    }

    #[cfg(test)]
    pub fn set_global_flags_for_tests(&mut self, stop_all_movies: bool, pause_all_movies: bool) {
        self.stop_all_movies = stop_all_movies;
        self.pause_all_movies = pause_all_movies;
    }

    #[cfg(test)]
    pub fn global_flags_for_tests(&self) -> (bool, bool) {
        (self.stop_all_movies, self.pause_all_movies)
    }

    pub fn reset(&mut self) {
        self.host_loading = false;
        self.playing_videos.clear();
        self.objective_movie_index = 0;
        self.stop_all_movies = false;
        self.pause_all_movies = false;
    }

    pub fn update(&mut self) {
        self.update_with_visibility(true);
    }
    /// InGameUI.cpp:1594 advances its streams even when the HUD is not drawn.
    pub fn update_in_game_movies(&mut self) {
        self.update_with_visibility(false);
    }
    fn update_with_visibility(&mut self, observe_window_visibility: bool) {
        // C++ parity: when global stop/pause toggles are active, update short-circuits.
        if self.stop_all_movies || self.pause_all_movies {
            return;
        }

        let keys: Vec<_> = self.playing_videos.keys().cloned().collect();
        let mut remove_keys = Vec::new();
        for key in keys {
            let Some(win_video) = self.playing_videos.get_mut(&key) else {
                continue;
            };
            let window_hidden = match key {
                VideoTarget::Loading(_) => false,
                VideoTarget::Window(_) => {
                    let Some(window) = win_video.window() else {
                        win_video.set_window_state(WindowVideoState::Stop);
                        remove_keys.push(key);
                        continue;
                    };
                    let hidden = window.borrow().is_hidden();
                    hidden
                }
            };
            if observe_window_visibility
                && win_video.state() == WindowVideoState::Hidden
                && !window_hidden
            {
                win_video.set_window_state(WindowVideoState::Play);
            }

            if observe_window_visibility
                && win_video.state() == WindowVideoState::Play
                && window_hidden
            {
                win_video.set_window_state(WindowVideoState::Hidden);
            }

            if win_video.state() != WindowVideoState::Play {
                continue;
            }

            let Some(buffer_handle) = win_video.video_buffer() else {
                win_video.set_window_state(WindowVideoState::Stop);
                remove_keys.push(key);
                continue;
            };
            let play_type = win_video.play_type();
            let Some(stream) = win_video.video_stream_mut() else {
                win_video.set_window_state(WindowVideoState::Stop);
                remove_keys.push(key);
                continue;
            };

            let ready = stream.is_frame_ready();
            if ready {
                stream.frame_decompress();
                if !stream.has_decode_failed() {
                    let mut buffer = buffer_handle.lock();
                    stream.frame_render(&mut *buffer);
                    stream.frame_next();
                }
            }
            if stream.has_decode_failed() {
                win_video.set_window_state(WindowVideoState::Stop);
                remove_keys.push(key);
                continue;
            }
            if ready {
                if stream.frame_index() == 0 {
                    match play_type {
                        WindowVideoPlayType::Once => {
                            win_video.set_window_state(WindowVideoState::Stop);
                            // WindowVideoManager.cpp:216 retains ordinary stopped
                            // entries until reset; InGameUI.cpp:1605 closes its
                            // own completed radar stream immediately.
                            if !observe_window_visibility {
                                if let Some(stream) = win_video.video_stream.take() {
                                    stream.finish();
                                }
                                remove_keys.push(key);
                            }
                        }
                        WindowVideoPlayType::ShowLastFrame => {
                            win_video.set_window_state(WindowVideoState::Pause)
                        }
                        WindowVideoPlayType::Loop => {}
                    }
                }
            }
        }

        if !remove_keys.is_empty() {
            remove_keys.sort_unstable();
            remove_keys.dedup();
            for key in remove_keys {
                self.playing_videos.remove(&key);
            }
        }
    }

    pub fn play_movie(
        &mut self,
        window: Rc<RefCell<GameWindow>>,
        movie_name: String,
        play_type: WindowVideoPlayType,
    ) -> bool {
        self.stop_and_remove_movie(&window);

        let Some(mut video) = self.open_movie(movie_name, play_type) else {
            return false;
        };
        video.window = Some(Rc::downgrade(&window));
        window.borrow_mut().set_video_buffer(video.video_buffer());
        self.playing_videos.insert(window_key(&window), video);
        true
    }

    fn open_movie(
        &mut self,
        movie_name: String,
        play_type: WindowVideoPlayType,
    ) -> Option<WindowVideo> {
        let stream = self.open_stream(movie_name.clone())?;
        let buffer = VideoBufferHandle::new(SoftwareVideoBuffer::new(VideoBufferType::X8R8G8B8));
        if !buffer.lock().allocate(stream.width().max(1) as u32, stream.height().max(1) as u32) {
            return None;
        }
        self.pause_all_movies = false;
        self.stop_all_movies = false;
        Some(WindowVideo {
            window: None,
            movie_name,
            play_type,
            video_buffer: Some(buffer),
            video_stream: Some(stream),
            state: WindowVideoState::Play,
        })
    }

    pub(crate) fn begin_host_loading(&mut self) {
        self.host_loading = true;
    }

    pub(crate) fn host_loading(&self) -> bool {
        self.host_loading
    }

    pub(crate) fn play_host_load_movie(
        &mut self,
        layer: LoadMovieLayer,
        name: &str,
        play_type: WindowVideoPlayType,
    ) -> bool {
        let target = VideoTarget::Loading(layer);
        self.playing_videos.remove(&target);
        let Some(video) = self.open_movie(name.to_owned(), play_type) else {
            return false;
        };
        self.playing_videos.insert(target, video);
        true
    }

    pub fn load_frame(&self, layer: LoadMovieLayer) -> Option<(u32, u32, Vec<u8>)> {
        let video = self.playing_videos.get(&VideoTarget::Loading(layer))?;
        let frame = super::game_window::read_video_frame(&video.video_buffer()?)?;
        Some((frame.width, frame.height, frame.data))
    }

    pub fn pause_movie(&mut self, window: &Rc<RefCell<GameWindow>>) {
        if let Some(win_video) = self.playing_videos.get_mut(&window_key(window)) {
            win_video.set_window_state(WindowVideoState::Pause);
        }
    }

    pub fn hide_movie(&mut self, window: &Rc<RefCell<GameWindow>>) {
        if let Some(win_video) = self.playing_videos.get_mut(&window_key(window)) {
            win_video.set_window_state(WindowVideoState::Hidden);
        }
    }

    pub fn resume_movie(&mut self, window: &Rc<RefCell<GameWindow>>) {
        if let Some(win_video) = self.playing_videos.get_mut(&window_key(window)) {
            win_video.set_window_state(WindowVideoState::Play);
        }
        self.pause_all_movies = false;
        self.stop_all_movies = false;
    }

    pub fn stop_movie(&mut self, window: &Rc<RefCell<GameWindow>>) {
        if let Some(win_video) = self.playing_videos.get_mut(&window_key(window)) {
            win_video.set_window_state(WindowVideoState::Stop);
        }
    }

    pub fn stop_and_remove_movie(&mut self, window: &Rc<RefCell<GameWindow>>) {
        if let Some(mut win_video) = self.playing_videos.remove(&window_key(window)) {
            win_video.set_window_state(WindowVideoState::Stop);
        }
    }

    pub fn stop_all_movies(&mut self) {
        for win_video in self.playing_videos.values_mut() {
            win_video.set_window_state(WindowVideoState::Stop);
        }
        self.stop_all_movies = true;
        self.pause_all_movies = false;
    }

    pub fn pause_all_movies(&mut self) {
        for win_video in self.playing_videos.values_mut() {
            win_video.set_window_state(WindowVideoState::Pause);
        }
        self.pause_all_movies = true;
        self.stop_all_movies = false;
    }

    pub fn resume_all_movies(&mut self) {
        for win_video in self.playing_videos.values_mut() {
            win_video.set_window_state(WindowVideoState::Play);
        }
        self.stop_all_movies = false;
        self.pause_all_movies = false;
    }

    pub fn get_win_state(&self, window: &Rc<RefCell<GameWindow>>) -> WindowVideoState {
        self.playing_videos
            .get(&window_key(window))
            .map(|video| video.state())
            .unwrap_or(WindowVideoState::Stop)
    }

    pub fn is_movie_playing(&self, movie_name: &str) -> bool {
        let key = movie_name.trim();
        if key.is_empty() {
            return false;
        }

        self.playing_videos.values().any(|video| {
            video.movie_name().eq_ignore_ascii_case(key)
                && !matches!(video.state(), WindowVideoState::Stop)
        })
    }

    /// Read an active movie's source-frame position without exposing its
    /// decoder.  A missing result means the one-shot movie has completed (or
    /// was otherwise stopped/removed), which is the terminal signal used by
    /// the load-screen prelude driver.
    pub fn movie_progress(&self, movie_name: &str) -> Option<WindowMovieProgress> {
        let key = movie_name.trim();
        if key.is_empty() {
            return None;
        }

        self.playing_videos.values().find_map(|video| {
            if !video.movie_name().eq_ignore_ascii_case(key)
                || matches!(video.state(), WindowVideoState::Stop)
            {
                return None;
            }
            let stream = video.video_stream()?;
            if stream.has_decode_failed() {
                return None;
            }
            Some(WindowMovieProgress {
                frame_index: stream.frame_index(),
                frame_count: stream.frame_count(),
                frame_ready: stream.is_frame_ready(),
            })
        })
    }
}

fn window_key(window: &Rc<RefCell<GameWindow>>) -> VideoTarget {
    VideoTarget::Window(Rc::as_ptr(window) as usize)
}

impl WindowVideoManager {
    fn open_stream(&self, movie_name: String) -> Option<Box<dyn VideoStreamInterface>> {
        if let Some(slot) = self.video_player_slot.as_ref() {
            return slot.lock().ok()?.as_mut()?.open(movie_name);
        }
        #[cfg(test)]
        if let Some(slot) = get_video_player() {
            return slot.lock().ok()?.as_mut()?.open(movie_name);
        }
        log::warn!("window video skipped (no receiving video provider): {}", movie_name);
        None
    }

    pub fn bind_video_player_slot(&mut self, slot: crate::video_player::VideoPlayerHandle) {
        self.video_player_slot = Some(slot);
    }
}

/// Residual: last WindowVideoManager action requested by residual peels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ResidualWindowVideoAction {
    None = 0,
    Init = 1,
    Reset = 2,
    PauseAll = 3,
    ResumeAll = 4,
    StopAll = 5,
    Update = 6,
}

/// Diagnostics belong to the same receiving manager as their stream observations.
fn residual_wv_action_store(manager: &mut WindowVideoManager, action: ResidualWindowVideoAction) {
    manager.residual_action = action;
}
pub fn residual_window_video_last_action(
    manager: &WindowVideoManager,
) -> ResidualWindowVideoAction {
    manager.residual_action
}
pub fn residual_window_video_stop_all(manager: &WindowVideoManager) -> bool {
    manager.stop_all_movies
}
pub fn residual_window_video_pause_all(manager: &WindowVideoManager) -> bool {
    manager.pause_all_movies
}
pub fn residual_window_video_playing_count(manager: &WindowVideoManager) -> usize {
    manager.playing_videos.len()
}

/// Residual: init window video manager without movies.
pub fn simulate_window_video_init(manager: &mut WindowVideoManager) -> bool {
    with_window_video_manager(manager, |manager| {
        manager.init();
        residual_wv_action_store(manager, ResidualWindowVideoAction::Init);
        residual_window_video_playing_count(manager) == 0
            && !residual_window_video_stop_all(manager)
            && !residual_window_video_pause_all(manager)
    })
}

/// Residual: reset window video manager residual.
pub fn simulate_window_video_reset(manager: &mut WindowVideoManager) -> bool {
    with_window_video_manager(manager, |manager| {
        manager.reset();
        residual_wv_action_store(manager, ResidualWindowVideoAction::Reset);
        residual_window_video_playing_count(manager) == 0
    })
}

/// Residual: pause all movies residual (global flag).
pub fn simulate_window_video_pause_all(manager: &mut WindowVideoManager) -> bool {
    with_window_video_manager(manager, |manager| {
        manager.pause_all_movies();
        residual_wv_action_store(manager, ResidualWindowVideoAction::PauseAll);
        residual_window_video_pause_all(manager)
    })
}

/// Residual: resume all movies residual.
pub fn simulate_window_video_resume_all(manager: &mut WindowVideoManager) -> bool {
    with_window_video_manager(manager, |manager| {
        manager.resume_all_movies();
        residual_wv_action_store(manager, ResidualWindowVideoAction::ResumeAll);
        !residual_window_video_pause_all(manager)
    })
}

/// Residual: stop all movies residual.
pub fn simulate_window_video_stop_all(manager: &mut WindowVideoManager) -> bool {
    with_window_video_manager(manager, |manager| {
        manager.stop_all_movies();
        residual_wv_action_store(manager, ResidualWindowVideoAction::StopAll);
        residual_window_video_stop_all(manager)
    })
}

/// Residual: update window video manager residual.
pub fn simulate_window_video_update(manager: &mut WindowVideoManager) -> bool {
    with_window_video_manager(manager, |manager| {
        manager.update();
        residual_wv_action_store(manager, ResidualWindowVideoAction::Update);
        true
    })
}

/// Residual play-type names residual.
pub const WINDOW_VIDEO_PLAY_TYPE_NAMES: &[&str] = &["Once", "Loop", "ShowLastFrame"];

/// Residual state names residual.
pub const WINDOW_VIDEO_STATE_NAMES: &[&str] = &["Start", "Stop", "Pause", "Play", "Hidden"];

/// Residual: init + pause + resume + stop composite.
pub fn simulate_window_video_prepare_control_cycle(manager: &mut WindowVideoManager) -> bool {
    if !simulate_window_video_init(manager) {
        return false;
    }
    if !simulate_window_video_pause_all(manager) {
        return false;
    }
    if !simulate_window_video_resume_all(manager) {
        return false;
    }
    if !simulate_window_video_stop_all(manager) {
        return false;
    }
    if !simulate_window_video_update(manager) {
        return false;
    }
    residual_window_video_stop_all(manager) && residual_window_video_playing_count(manager) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_window() -> Rc<RefCell<GameWindow>> {
        Rc::new(RefCell::new(GameWindow::new()))
    }

    struct ClientStreamProbe { updates: std::sync::Arc<std::sync::atomic::AtomicUsize>, closes: std::sync::Arc<std::sync::atomic::AtomicUsize> }
    impl Drop for ClientStreamProbe { fn drop(&mut self) { self.closes.fetch_add(1, std::sync::atomic::Ordering::SeqCst); } }
    impl VideoStreamInterface for ClientStreamProbe {
        fn next(&self) -> Option<&dyn VideoStreamInterface> { None }
        fn next_mut(&mut self) -> Option<&mut dyn VideoStreamInterface> { None }
        fn update(&mut self) { self.updates.fetch_add(1, std::sync::atomic::Ordering::SeqCst); }
        fn close(self: Box<Self>) { drop(self); }
        fn is_frame_ready(&self) -> bool { true }
        fn frame_decompress(&mut self) {}
        fn frame_render(&mut self, _buffer: &mut dyn crate::video_buffer::VideoBuffer) {}
        fn frame_next(&mut self) {}
        fn frame_index(&self) -> i32 { 0 }
        fn frame_count(&self) -> i32 { 1 }
        fn frame_goto(&mut self, _index: i32) {}
        fn height(&self) -> i32 { 4 }
        fn width(&self) -> i32 { 4 }
    }
    struct ClientProviderProbe { updates: std::sync::Arc<std::sync::atomic::AtomicUsize>, closes: std::sync::Arc<std::sync::atomic::AtomicUsize> }
    impl crate::video_player::VideoStreamProvider for ClientProviderProbe {
        fn file_extension(&self) -> &str {
            "bik"
        }

        fn open(&self, _title: &str, _path: &std::path::Path) -> Option<Box<dyn VideoStreamInterface>> {
            Some(Box::new(ClientStreamProbe { updates: self.updates.clone(), closes: self.closes.clone() }))
        }
    }

    #[test]
    fn bound_window_video_and_subsystem_lifecycles_are_client_local() {
        use crate::system::SubsystemInterface;
        use crate::video_player::{Video, VideoPlayer, VideoPlayerHandle, VideoSearchPaths, VideoPlayerInterface};
        use std::sync::atomic::{AtomicUsize, Ordering};

        crate::test_support::ensure_ambient_host();
        let root = std::env::temp_dir().join(format!("bound-window-video-{}", std::process::id()));
        let mod_root = root.join("mod");
        let path = mod_root.join("Data/Movies/CLIP.BIK");
        std::fs::create_dir_all(path.parent().unwrap()).expect("fixture directory");
        std::fs::write(&path, b"fixture").expect("fixture path");
        let movie = "ClientMovie".to_string();
        let search_paths = VideoSearchPaths::new(Some(mod_root), root.join("install"), "English");
        let updates_a = std::sync::Arc::new(AtomicUsize::new(0));
        let closes_a = std::sync::Arc::new(AtomicUsize::new(0));
        let updates_b = std::sync::Arc::new(AtomicUsize::new(0));
        let closes_b = std::sync::Arc::new(AtomicUsize::new(0));
        let make_slot = |updates, closes| {
            let mut player = VideoPlayer::new();
            player.set_search_paths(search_paths.clone());
            player.add_video(Video::new("CLIP".into(), "ClientMovie".into(), String::new()));
            player.register_video_stream_provider(Box::new(ClientProviderProbe { updates, closes }));
            std::sync::Arc::new(std::sync::Mutex::new(Some(player))) as VideoPlayerHandle
        };
        let slot_a = make_slot(updates_a.clone(), closes_a.clone());
        let slot_b = make_slot(updates_b.clone(), closes_b.clone());
        let mut manager_a = WindowVideoManager::new();
        let mut manager_b = WindowVideoManager::new();
        manager_a.bind_video_player_slot(slot_a.clone());
        manager_b.bind_video_player_slot(slot_b.clone());
        let window_a = make_window();
        let window_b = make_window();
        assert!(manager_a.play_movie(window_a, movie.clone(), WindowVideoPlayType::Loop));
        assert!(manager_b.play_movie(window_b, movie, WindowVideoPlayType::Loop));

        let mut subsystem_a = crate::core::subsystems::VideoPlayerSubsystem::new(slot_a, search_paths.clone());
        let mut subsystem_b = crate::core::subsystems::VideoPlayerSubsystem::new(slot_b, search_paths);
        subsystem_a.update().unwrap();
        manager_b.reset();
        subsystem_b.reset().unwrap();
        assert_eq!(updates_a.load(Ordering::SeqCst), 1);
        assert_eq!(updates_b.load(Ordering::SeqCst), 0);
        assert_eq!(closes_a.load(Ordering::SeqCst), 0);
        assert_eq!(closes_b.load(Ordering::SeqCst), 1);
        manager_a.reset();
        subsystem_a.reset().unwrap();
        assert_eq!(closes_a.load(Ordering::SeqCst), 1);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn real_binki_window_loop_wraps_while_show_last_frame_holds() {
        use crate::bink::bink_fixture;
        use crate::video_player::{Video, VideoPlayer, VideoSearchPaths};
        use std::time::Duration;
        use crate::ClientInstant as Instant;

        crate::test_support::ensure_ambient_host();
        let root = std::env::temp_dir().join(format!("bink_window_wrap_{}", std::process::id()));
        let mod_root = root.join("mod");
        let path = mod_root.join("Data/Movies/CLIP.BIK");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bink_fixture::two_frames()).unwrap();
        let mut player = VideoPlayer::new();
        player.set_search_paths(VideoSearchPaths::new(
            Some(mod_root),
            root.join("install"),
            "English",
        ));
        player.init();
        player.add_video(Video::new("CLIP".into(), "Movie".into(), String::new()));
        let player = std::sync::Arc::new(std::sync::Mutex::new(Some(player)));
        let mut manager = WindowVideoManager::new();
        manager.bind_video_player_slot(player.clone());
        let loop_window = make_window();
        let hold_window = make_window();
        assert!(manager.play_movie(
            loop_window.clone(),
            "Movie".into(),
            WindowVideoPlayType::Loop,
        ));
        assert!(manager.play_movie(
            hold_window.clone(),
            "Movie".into(),
            WindowVideoPlayType::ShowLastFrame,
        ));

        let first_pixel = |window: &Rc<RefCell<GameWindow>>| {
            let buffer = window.borrow().video_buffer().unwrap();
            let mut guard = buffer.lock();
            let pixel = guard.lock().unwrap()[..4].to_vec();
            guard.unlock();
            pixel
        };
        for loop_pixel in [[96, 96, 96, 255], [110, 110, 110, 255], [96, 96, 96, 255]] {
            let deadline = Instant::now() + Duration::from_secs(1);
            loop {
                player.lock().unwrap().as_mut().unwrap().update();
                manager.update();
                if first_pixel(&loop_window) == loop_pixel {
                    break;
                }
                assert!(Instant::now() < deadline, "loop timed out at {loop_pixel:?}");
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        assert_eq!(manager.get_win_state(&loop_window), WindowVideoState::Play);
        assert_eq!(manager.get_win_state(&hold_window), WindowVideoState::Pause);
        assert_eq!(first_pixel(&hold_window), [110, 110, 110, 255]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stop_movie_keeps_entry_and_sets_stop_state() {
        crate::test_support::ensure_ambient_host();
        let manager = &mut WindowVideoManager::new();
        let window = make_window();
        let mut manager = WindowVideoManager::new();
        let mut video = WindowVideo::new();
        video.movie_name = "TestMovie".to_string();
        video.state = WindowVideoState::Play;
        manager.playing_videos.insert(window_key(&window), video);

        assert!(manager.is_movie_playing("testmovie"));

        manager.stop_movie(&window);

        assert_eq!(manager.playing_videos.len(), 1);
        assert_eq!(manager.get_win_state(&window), WindowVideoState::Stop);
        assert!(!manager.is_movie_playing("TestMovie"));
    }

    #[test]
    fn stop_all_movies_marks_entries_stopped_without_removal() {
        crate::test_support::ensure_ambient_host();
        let manager = &mut WindowVideoManager::new();
        let window_a = make_window();
        let window_b = make_window();
        let mut manager = WindowVideoManager::new();
        let mut video_a = WindowVideo::new();
        video_a.state = WindowVideoState::Play;
        video_a.movie_name = "A".to_string();
        manager
            .playing_videos
            .insert(window_key(&window_a), video_a);
        let mut video_b = WindowVideo::new();
        video_b.state = WindowVideoState::Hidden;
        video_b.movie_name = "B".to_string();
        manager
            .playing_videos
            .insert(window_key(&window_b), video_b);

        manager.stop_all_movies();

        assert_eq!(manager.playing_videos.len(), 2);
        assert!(manager.stop_all_movies);
        assert!(!manager.pause_all_movies);
        assert_eq!(manager.get_win_state(&window_a), WindowVideoState::Stop);
        assert_eq!(manager.get_win_state(&window_b), WindowVideoState::Stop);
    }

    #[test]
    fn resume_all_movies_restores_play_state_for_stopped_entries() {
        crate::test_support::ensure_ambient_host();
        let manager = &mut WindowVideoManager::new();
        let window = make_window();
        let mut manager = WindowVideoManager::new();
        let mut video = WindowVideo::new();
        video.state = WindowVideoState::Stop;
        manager.playing_videos.insert(window_key(&window), video);
        manager.stop_all_movies = true;

        manager.resume_all_movies();

        assert_eq!(manager.get_win_state(&window), WindowVideoState::Play);
        assert!(!manager.stop_all_movies);
        assert!(!manager.pause_all_movies);
    }

    #[test]
    fn update_returns_early_when_pause_all_movies_is_set() {
        crate::test_support::ensure_ambient_host();
        let manager = &mut WindowVideoManager::new();
        let window = make_window();
        let mut manager = WindowVideoManager::new();
        manager.pause_all_movies = true;

        let mut video = WindowVideo::new();
        video.window = Some(Rc::downgrade(&window));
        video.state = WindowVideoState::Hidden;
        manager.playing_videos.insert(window_key(&window), video);

        manager.update();

        assert_eq!(manager.get_win_state(&window), WindowVideoState::Hidden);
        assert_eq!(manager.playing_videos.len(), 1);
    }

    #[test]
    fn update_does_not_hide_paused_window_when_window_is_hidden() {
        crate::test_support::ensure_ambient_host();
        let manager = &mut WindowVideoManager::new();
        let window = make_window();
        window
            .borrow_mut()
            .hide_without_manager_side_effects(true)
            .expect("window hidden flag should be set");

        let mut manager = WindowVideoManager::new();
        let mut video = WindowVideo::new();
        video.window = Some(Rc::downgrade(&window));
        video.state = WindowVideoState::Pause;
        manager.playing_videos.insert(window_key(&window), video);

        manager.update();

        assert_eq!(manager.get_win_state(&window), WindowVideoState::Pause);
    }

    #[test]
    fn update_resumes_hidden_video_when_window_becomes_visible() {
        crate::test_support::ensure_ambient_host();
        let manager = &mut WindowVideoManager::new();
        let window = make_window();

        let mut manager = WindowVideoManager::new();
        let mut video = WindowVideo::new();
        video.window = Some(Rc::downgrade(&window));
        video.state = WindowVideoState::Hidden;
        video.play_type = WindowVideoPlayType::Loop;
        let buffer = VideoBufferHandle::new(SoftwareVideoBuffer::new(VideoBufferType::X8R8G8B8));
        assert!(buffer.lock().allocate(2, 2));
        video.video_buffer = Some(buffer);
        video.video_stream = Some(Box::new(crate::video_stream::VideoStream::new()));
        manager.playing_videos.insert(window_key(&window), video);

        manager.update();

        assert_eq!(manager.get_win_state(&window), WindowVideoState::Play);
    }
}

/// C++ load-screen loops have distinct inactive behavior for campaign and Challenge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoadMovieAction {
    Present,
    AdvanceHidden,
    Skip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoadMovieStep {
    Waiting,
    Skipped,
    Complete,
    Advanced {
        frame_index: i32,
        completed: bool,
        presented: bool,
    },
}

impl WindowVideoManager {
    pub(crate) fn hold_load_movie(&mut self, name: &str) {
        if let Some(video) = self
            .playing_videos
            .values_mut()
            .find(|video| video.movie_name.eq_ignore_ascii_case(name))
        {
            // The load-screen driver advances this stream explicitly. Generic
            // window updates must not consume a second frame between its steps.
            video.state = WindowVideoState::Pause;
        }
    }

    pub(crate) fn finish_load_movie(&mut self, name: &str, discard: bool, completed: bool) {
        let key = self
            .playing_videos
            .iter()
            .find_map(|(key, video)| video.movie_name.eq_ignore_ascii_case(name).then_some(*key));
        if let Some(key) = key {
            if discard {
                if let Some(mut video) = self.playing_videos.remove(&key) {
                    if completed {
                        if let Some(stream) = video.video_stream.take() {
                            stream.finish();
                        }
                    }
                }
            } else if let Some(video) = self.playing_videos.get_mut(&key) {
                if !completed {
                    if let Some(stream) = video.video_stream.as_mut() {
                        stream.cancel_audio();
                    }
                }
                video.state = WindowVideoState::Pause;
            }
        }
    }

    /// One iteration of LoadScreen.cpp's movie loop, for the selected stream only.
    /// Readiness is checked once, before focus-dependent work. The final frame is
    /// the loop boundary (`frameIndex < frameCount - 1`), not a wrap back to zero.
    pub(crate) fn advance_load_movie(
        &mut self,
        name: &str,
        action: LoadMovieAction,
    ) -> LoadMovieStep {
        let Some(video) = self
            .playing_videos
            .values_mut()
            .find(|video| video.movie_name.eq_ignore_ascii_case(name))
        else {
            return LoadMovieStep::Complete;
        };
        let Some(stream) = video.video_stream.as_mut() else {
            return LoadMovieStep::Complete;
        };
        if stream.has_decode_failed()
            || stream.frame_index() >= stream.frame_count().saturating_sub(1)
        {
            return LoadMovieStep::Complete;
        }
        if !stream.is_frame_ready() {
            return LoadMovieStep::Waiting;
        }
        match action {
            LoadMovieAction::Skip => return LoadMovieStep::Skipped,
            LoadMovieAction::Present => {
                let Some(buffer) = &video.video_buffer else {
                    return LoadMovieStep::Complete;
                };
                stream.frame_decompress();
                if stream.has_decode_failed() {
                    return LoadMovieStep::Complete;
                }
                stream.frame_render(&mut *buffer.lock());
                stream.frame_next();
            }
            LoadMovieAction::AdvanceHidden => {
                stream.frame_next();
                stream.frame_decompress();
            }
        }
        if stream.has_decode_failed() {
            return LoadMovieStep::Complete;
        }
        LoadMovieStep::Advanced {
            frame_index: stream.frame_index(),
            completed: stream.frame_index() >= stream.frame_count().saturating_sub(1),
            presented: action == LoadMovieAction::Present,
        }
    }
}

#[cfg(test)]
pub(crate) mod load_movie_tests {
    use super::*;
    use crate::video_buffer::VideoBuffer;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    };

    struct TraceStream {
        frame: i32,
        ready: Arc<AtomicBool>,
        trace: Arc<Mutex<Vec<(&'static str, i32)>>>,
    }
    impl VideoStreamInterface for TraceStream {
        fn next(&self) -> Option<&dyn VideoStreamInterface> {
            None
        }
        fn next_mut(&mut self) -> Option<&mut dyn VideoStreamInterface> {
            None
        }
        fn update(&mut self) {
            panic!("the owner must step frames explicitly");
        }
        fn close(self: Box<Self>) {
            self.trace.lock().unwrap().push(("close", self.frame));
        }
        fn is_frame_ready(&self) -> bool {
            self.ready.load(Ordering::SeqCst)
        }
        fn frame_decompress(&mut self) {
            self.trace.lock().unwrap().push(("decompress", self.frame));
        }
        fn frame_render(&mut self, _: &mut dyn VideoBuffer) {
            self.trace.lock().unwrap().push(("render", self.frame));
        }
        fn frame_next(&mut self) {
            self.trace.lock().unwrap().push(("next", self.frame));
            self.frame = (self.frame + 1) % 3;
        }
        fn frame_index(&self) -> i32 {
            self.frame
        }
        fn frame_count(&self) -> i32 {
            3
        }
        fn frame_goto(&mut self, index: i32) {
            self.frame = index;
        }
        fn height(&self) -> i32 {
            1
        }
        fn width(&self) -> i32 {
            1
        }
    }

    pub(crate) fn insert(
        manager: &mut WindowVideoManager,
        key: usize,
        name: &str,
    ) -> (Arc<AtomicBool>, Arc<Mutex<Vec<(&'static str, i32)>>>) {
        let ready = Arc::new(AtomicBool::new(true));
        let trace = Arc::new(Mutex::new(Vec::new()));
        let mut video = WindowVideo::new();
        video.movie_name = name.into();
        video.state = WindowVideoState::Play;
        video.video_buffer = Some(VideoBufferHandle::new(SoftwareVideoBuffer::new(
            VideoBufferType::X8R8G8B8,
        )));
        video.video_stream = Some(Box::new(TraceStream {
            frame: 0,
            ready: ready.clone(),
            trace: trace.clone(),
        }));
        manager.playing_videos.insert(VideoTarget::Window(key), video);
        (ready, trace)
    }

    #[test]
    fn windowless_layers_advance_portraits_once_while_the_background_is_held() {
        crate::test_support::ensure_ambient_host();
        let mut manager = WindowVideoManager::new();
        manager.begin_host_loading();
        let (_, background) = insert(&mut manager, 1, "Background");
        let (_, portrait) = insert(&mut manager, 2, "Portrait");
        for (id, layer) in [(1, LoadMovieLayer::Background), (2, LoadMovieLayer::Left)] {
            let video = manager.playing_videos.remove(&VideoTarget::Window(id)).unwrap();
            assert!(video.video_buffer().unwrap().lock().allocate(1, 1));
            manager.playing_videos.insert(VideoTarget::Loading(layer), video);
        }
        manager.hold_load_movie("Background");
        manager.update();
        assert!(background.lock().unwrap().is_empty());
        assert_eq!(*portrait.lock().unwrap(), [("decompress", 0), ("render", 0), ("next", 0)]);
        assert_eq!(manager.load_frame(LoadMovieLayer::Left).unwrap().2.len(), 4);
        assert!(manager.load_frame(LoadMovieLayer::Right).is_none());
        manager.reset();
        assert!(manager.playing_videos.is_empty());
        assert!(!manager.host_loading());
    }

    #[test]
    fn load_movie_single_player_waits_then_skips_without_decoding_after_focus_loss() {
        crate::test_support::ensure_ambient_host();
        let manager = &mut WindowVideoManager::new();
        let mut manager = WindowVideoManager::new();
        let (ready, trace) = insert(&mut manager, 1, "Campaign");
        manager.hold_load_movie("Campaign");
        assert_eq!(manager.playing_videos[&VideoTarget::Window(1)].state, WindowVideoState::Pause);
        ready.store(false, Ordering::SeqCst);
        assert_eq!(
            manager.advance_load_movie("Campaign", LoadMovieAction::Skip),
            LoadMovieStep::Waiting
        );
        assert!(trace.lock().unwrap().is_empty());
        ready.store(true, Ordering::SeqCst);
        assert_eq!(
            manager.advance_load_movie("Campaign", LoadMovieAction::Present),
            LoadMovieStep::Advanced {
                frame_index: 1,
                completed: false,
                presented: true,
            }
        );
        trace.lock().unwrap().clear();
        assert_eq!(
            manager.advance_load_movie("Campaign", LoadMovieAction::Skip),
            LoadMovieStep::Skipped
        );
        assert!(trace.lock().unwrap().is_empty());
        manager.finish_load_movie("Campaign", true, false);
        assert_eq!(*trace.lock().unwrap(), vec![("close", 1)]);
        assert!(!manager.is_movie_playing("Campaign"));
    }

    #[test]
    fn challenge_portraits_advance_without_advancing_the_held_background_twice() {
        crate::test_support::ensure_ambient_host();
        let mut manager = WindowVideoManager::new();
        let (_, background) = insert(&mut manager, 1, "Challenge");
        let (_, portrait) = insert(&mut manager, 2, "Portrait");
        let windows = [GameWindow::new(), GameWindow::new()].map(|window| Rc::new(RefCell::new(window)));
        for (i, window) in windows.iter().enumerate() {
            window.borrow_mut().clear_status(crate::gui::WindowStatus::HIDDEN);
            manager.playing_videos.get_mut(&VideoTarget::Window(i + 1)).unwrap().window = Some(Rc::downgrade(window));
        }
        manager.hold_load_movie("Challenge");
        manager.advance_load_movie("Challenge", LoadMovieAction::Present);
        manager.update();
        let expected = [("decompress", 0), ("render", 0), ("next", 0)];
        assert_eq!(*background.lock().unwrap(), expected);
        assert_eq!(*portrait.lock().unwrap(), expected);
    }

    #[test]
    fn load_movie_challenge_preserves_inactive_decoder_order_and_final_frame_boundary() {
        crate::test_support::ensure_ambient_host();
        let manager = &mut WindowVideoManager::new();
        let mut manager = WindowVideoManager::new();
        let (_, selected) = insert(&mut manager, 1, "Challenge");
        let (_, unrelated) = insert(&mut manager, 2, "Portrait");
        assert_eq!(
            manager.advance_load_movie("Challenge", LoadMovieAction::Present),
            LoadMovieStep::Advanced {
                frame_index: 1,
                completed: false,
                presented: true,
            }
        );
        assert_eq!(
            *selected.lock().unwrap(),
            vec![("decompress", 0), ("render", 0), ("next", 0)]
        );
        selected.lock().unwrap().clear();
        assert_eq!(
            manager.advance_load_movie("Challenge", LoadMovieAction::AdvanceHidden),
            LoadMovieStep::Advanced {
                frame_index: 2,
                completed: true,
                presented: false,
            }
        );
        assert_eq!(
            *selected.lock().unwrap(),
            vec![("next", 1), ("decompress", 2)]
        );
        assert!(unrelated.lock().unwrap().is_empty());
        selected.lock().unwrap().clear();
        assert_eq!(
            manager.advance_load_movie("Challenge", LoadMovieAction::Present),
            LoadMovieStep::Complete
        );
        assert!(
            selected.lock().unwrap().is_empty(),
            "the original loop excludes its final frame"
        );
        manager.finish_load_movie("Challenge", false, true);
        assert!(manager.movie_progress("Challenge").is_some());
        assert_eq!(manager.playing_videos[&VideoTarget::Window(1)].state, WindowVideoState::Pause);
    }
}

/// Resolve the receiving client's authored radar window at the operation boundary.
pub fn play_radar_movie_for_owner(
    owner: &crate::gui::window_manager::WindowManagerOwner,
    videos: &mut WindowVideoManager,
    name: &str,
) -> bool {
    let window = owner.with_manager(|wm| wm.find_window_by_name("ControlBar.wnd:LeftHUD"));
    window
        .is_some_and(|window| videos.play_movie(window, name.to_owned(), WindowVideoPlayType::Once))
}

impl WindowVideoManager {
    pub(crate) fn advance_objective_movie(
        &mut self,
        owner: &crate::gui::window_manager::WindowManagerOwner,
    ) -> bool {
        let next = if self.objective_movie_index >= 6 {
            1
        } else {
            self.objective_movie_index + 1
        };
        self.play_objective_movie(owner, next)
    }
    pub(crate) fn play_objective_movie(
        &mut self,
        owner: &crate::gui::window_manager::WindowManagerOwner,
        index: u8,
    ) -> bool {
        self.objective_movie_index = index;
        play_radar_movie_for_owner(owner, self, &format!("DemoObjective{index:02}"))
    }
    pub(crate) fn toggle_cameo_movie(
        &mut self,
        owner: &crate::gui::window_manager::WindowManagerOwner,
    ) -> bool {
        let target = owner.with_manager(|wm| wm.find_window_by_name("ControlBar.wnd:RightHUD"));
        let Some(target) = target else {
            return false;
        };
        if self.is_movie_playing("CameoMovie") {
            self.stop_and_remove_movie(&target);
            true
        } else {
            self.play_movie(target, "CameoMovie".into(), WindowVideoPlayType::Loop)
        }
    }
}

#[cfg(test)]
mod receiving_video_diagnostics_tests {
    use super::*;
    #[test]
    fn peer_diagnostics_and_reset_do_not_change_owner() {
        crate::test_support::ensure_ambient_host();
        let mut owner = WindowVideoManager::new();
        assert!(simulate_window_video_pause_all(&mut owner));
        {
            let mut peer = WindowVideoManager::new();
            assert!(simulate_window_video_reset(&mut peer));
            assert_eq!(
                residual_window_video_last_action(&peer),
                ResidualWindowVideoAction::Reset
            );
        }
        assert!(residual_window_video_pause_all(&owner));
        assert_eq!(
            residual_window_video_last_action(&owner),
            ResidualWindowVideoAction::PauseAll
        );
    }
}

/// Independent C++ owners grouped under their receiving client, never mirrors.
/// ChallengeMenu.cpp:74, LoadScreen.cpp:1019, ControlBar.cpp:1228;
/// InGameUI.cpp:1594 advances its own radar/cameo streams independently.
#[derive(Default)]
pub struct ClientWindowVideos {
    pub loading: WindowVideoManager,
    pub challenge: WindowVideoManager,
    pub control_bar: WindowVideoManager,
    pub in_game: WindowVideoManager,
}
impl ClientWindowVideos {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn bind_video_player_slot(&mut self, slot: crate::video_player::VideoPlayerHandle) {
        self.loading.bind_video_player_slot(slot.clone());
        self.challenge.bind_video_player_slot(slot.clone());
        self.control_bar.bind_video_player_slot(slot.clone());
        self.in_game.bind_video_player_slot(slot);
    }
    pub fn reset(&mut self) {
        self.loading.reset();
        self.challenge.reset();
        self.control_bar.reset();
        self.in_game.reset();
    }
}
pub fn stop_radar_movie_for_owner(
    owner: &crate::gui::window_manager::WindowManagerOwner,
    videos: &mut WindowVideoManager,
) {
    let target = owner.with_manager(|wm| wm.find_window_by_name("ControlBar.wnd:LeftHUD"));
    if let Some(target) = target {
        videos.stop_and_remove_movie(&target);
    }
}
#[cfg(test)]
mod client_video_domain_tests {
    use super::*;
    #[test]
    fn loading_and_challenge_resets_do_not_touch_gameplay_movies() {
        crate::test_support::ensure_ambient_host();
        let mut videos = ClientWindowVideos::new();
        videos.in_game.pause_all_movies();
        videos.control_bar.stop_all_movies();
        videos.loading.init();
        videos.challenge.reset();
        assert!(videos.in_game.pause_all_movies);
        assert!(videos.control_bar.stop_all_movies);
        assert!(!videos.loading.pause_all_movies);
        assert!(!videos.challenge.stop_all_movies);
    }
}
