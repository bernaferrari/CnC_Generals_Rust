//! Movies shown by the mission loading screens: one background and, for a
//! Challenge, two portraits and the "versus" animation over it.
//!
//! The background is advanced one frame at a time by the prelude. The other
//! layers run on their own once started.

use crate::video_buffer::{SoftwareVideoBuffer, VideoBuffer, VideoBufferType};
use crate::video_player::VideoPlayerInterface;
use crate::video_stream::VideoStreamInterface;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadMovieLayer {
    Background,
    Left,
    Right,
    Versus,
}

impl LoadMovieLayer {
    pub const ALL: [Self; 4] = [Self::Background, Self::Left, Self::Right, Self::Versus];
}

/// What one background step does with the next frame.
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

struct LoadMovie {
    stream: Box<dyn VideoStreamInterface>,
    buffer: SoftwareVideoBuffer,
    running: bool,
}

impl LoadMovie {
    /// Decode the current frame and step past it. False when decoding failed.
    fn show_next_frame(&mut self) -> bool {
        self.stream.frame_decompress();
        if self.stream.has_decode_failed() {
            return false;
        }
        self.stream.frame_render(&mut self.buffer);
        self.stream.frame_next();
        !self.stream.has_decode_failed()
    }

    fn at_last_frame(&self) -> bool {
        self.stream.frame_index() >= self.stream.frame_count().saturating_sub(1)
    }

    fn rgba(&mut self) -> Option<(u32, u32, Vec<u8>)> {
        let (width, height) = (self.buffer.width(), self.buffer.height());
        let pitch = self.buffer.pitch() as usize;
        let row_bytes = width as usize * 4;
        if row_bytes == 0 || height == 0 || pitch < row_bytes {
            return None;
        }
        let pixels = self.buffer.lock()?;
        let mut rgba = Vec::with_capacity(row_bytes * height as usize);
        for row in pixels.chunks(pitch).take(height as usize) {
            for bgrx in row.get(..row_bytes)?.chunks_exact(4) {
                rgba.extend([bgrx[2], bgrx[1], bgrx[0], 255]);
            }
        }
        self.buffer.unlock();
        (rgba.len() == row_bytes * height as usize).then_some((width, height, rgba))
    }
}

#[derive(Default)]
pub struct LoadMovies {
    layers: [Option<LoadMovie>; 4],
    player: Option<crate::video_player::VideoPlayerHandle>,
}

impl LoadMovies {
    pub fn bind_video_player(&mut self, player: crate::video_player::VideoPlayerHandle) {
        self.player = Some(player);
    }

    pub fn reset(&mut self) {
        for movie in self.layers.iter_mut().filter_map(Option::take) {
            movie.stream.close();
        }
    }

    /// Open `name` on `layer`. The background waits for `advance`.
    pub(crate) fn play(&mut self, layer: LoadMovieLayer, name: &str) -> bool {
        if let Some(previous) = self.layers[layer as usize].take() {
            previous.stream.close();
        }
        if name.is_empty() {
            return false;
        }
        let Some(stream) = self.open(name) else {
            return false;
        };
        let mut buffer = SoftwareVideoBuffer::new(VideoBufferType::X8R8G8B8);
        if !buffer.allocate(stream.width().max(1) as u32, stream.height().max(1) as u32) {
            return false;
        }
        self.layers[layer as usize] = Some(LoadMovie {
            stream,
            buffer,
            running: layer != LoadMovieLayer::Background,
        });
        true
    }

    fn open(&self, name: &str) -> Option<Box<dyn VideoStreamInterface>> {
        let Some(player) = self.player.as_ref() else {
            log::warn!("loading movie skipped (no video player): {name}");
            return None;
        };
        player.lock().ok()?.as_mut()?.open(name.to_owned())
    }

    /// Step the portrait and versus layers. Each stops on its last frame.
    pub(crate) fn update(&mut self) {
        for slot in &mut self.layers {
            let Some(movie) = slot.as_mut().filter(|movie| movie.running) else {
                continue;
            };
            if !movie.stream.is_frame_ready() {
                continue;
            }
            if !movie.show_next_frame() {
                *slot = None;
            } else if movie.stream.frame_index() == 0 {
                movie.running = false;
            }
        }
    }

    /// One iteration of LoadScreen.cpp's background loop. Readiness is checked
    /// before focus-dependent work. The last frame ends the loop
    /// (`frameIndex < frameCount - 1`), not a wrap back to zero.
    pub(crate) fn advance_background(&mut self, action: LoadMovieAction) -> LoadMovieStep {
        let Some(movie) = self.layers[LoadMovieLayer::Background as usize].as_mut() else {
            return LoadMovieStep::Complete;
        };
        if movie.stream.has_decode_failed() || movie.at_last_frame() {
            return LoadMovieStep::Complete;
        }
        if !movie.stream.is_frame_ready() {
            return LoadMovieStep::Waiting;
        }
        let decoded = match action {
            LoadMovieAction::Skip => return LoadMovieStep::Skipped,
            LoadMovieAction::Present => movie.show_next_frame(),
            LoadMovieAction::AdvanceHidden => {
                movie.stream.frame_next();
                movie.stream.frame_decompress();
                !movie.stream.has_decode_failed()
            }
        };
        if !decoded {
            return LoadMovieStep::Complete;
        }
        LoadMovieStep::Advanced {
            frame_index: movie.stream.frame_index(),
            completed: movie.at_last_frame(),
            presented: action == LoadMovieAction::Present,
        }
    }

    /// End the background. A campaign discards it; a Challenge keeps the last
    /// frame behind its portraits.
    pub(crate) fn finish_background(&mut self, discard: bool, completed: bool) {
        let slot = &mut self.layers[LoadMovieLayer::Background as usize];
        if discard {
            match slot.take() {
                Some(movie) if completed => movie.stream.finish(),
                Some(movie) => movie.stream.close(),
                None => {}
            }
        } else if let Some(movie) = slot.as_mut().filter(|_| !completed) {
            movie.stream.cancel_audio();
        }
    }

    /// The layer's current picture as (width, height, RGBA).
    pub fn frame(&mut self, layer: LoadMovieLayer) -> Option<(u32, u32, Vec<u8>)> {
        self.layers[layer as usize].as_mut()?.rgba()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    type Trace = Arc<Mutex<Vec<(&'static str, i32)>>>;

    struct TraceStream {
        frame: i32,
        ready: Arc<AtomicBool>,
        trace: Trace,
    }

    impl TraceStream {
        fn record(&self, operation: &'static str) {
            self.trace.lock().unwrap().push((operation, self.frame));
        }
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
            self.record("close");
        }
        fn is_frame_ready(&self) -> bool {
            self.ready.load(Ordering::SeqCst)
        }
        fn frame_decompress(&mut self) {
            self.record("decompress");
        }
        fn frame_render(&mut self, _: &mut dyn VideoBuffer) {
            self.record("render");
        }
        fn frame_next(&mut self) {
            self.record("next");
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

    /// Put a three-frame movie on `layer` and return its readiness and trace.
    pub(crate) fn insert(movies: &mut LoadMovies, layer: LoadMovieLayer) -> (Arc<AtomicBool>, Trace) {
        let ready = Arc::new(AtomicBool::new(true));
        let trace = Trace::default();
        let mut buffer = SoftwareVideoBuffer::new(VideoBufferType::X8R8G8B8);
        assert!(buffer.allocate(1, 1));
        movies.layers[layer as usize] = Some(LoadMovie {
            stream: Box::new(TraceStream { frame: 0, ready: ready.clone(), trace: trace.clone() }),
            buffer,
            running: layer != LoadMovieLayer::Background,
        });
        (ready, trace)
    }

    #[test]
    fn portraits_advance_once_while_the_background_waits() {
        let mut movies = LoadMovies::default();
        let (_, background) = insert(&mut movies, LoadMovieLayer::Background);
        let (_, portrait) = insert(&mut movies, LoadMovieLayer::Left);
        movies.update();
        assert!(background.lock().unwrap().is_empty());
        assert_eq!(
            *portrait.lock().unwrap(),
            [("decompress", 0), ("render", 0), ("next", 0)]
        );
        assert_eq!(movies.frame(LoadMovieLayer::Left).unwrap().2.len(), 4);
        assert!(movies.frame(LoadMovieLayer::Right).is_none());
        movies.update();
        movies.update();
        portrait.lock().unwrap().clear();
        movies.update();
        assert!(portrait.lock().unwrap().is_empty(), "a finished portrait holds its last frame");
        movies.reset();
        assert!(LoadMovieLayer::ALL.iter().all(|layer| movies.frame(*layer).is_none()));
    }

    #[test]
    fn a_campaign_movie_waits_then_skips_without_decoding_after_focus_loss() {
        let mut movies = LoadMovies::default();
        let (ready, trace) = insert(&mut movies, LoadMovieLayer::Background);
        ready.store(false, Ordering::SeqCst);
        assert_eq!(movies.advance_background(LoadMovieAction::Skip), LoadMovieStep::Waiting);
        assert!(trace.lock().unwrap().is_empty());
        ready.store(true, Ordering::SeqCst);
        assert_eq!(
            movies.advance_background(LoadMovieAction::Present),
            LoadMovieStep::Advanced { frame_index: 1, completed: false, presented: true }
        );
        trace.lock().unwrap().clear();
        assert_eq!(movies.advance_background(LoadMovieAction::Skip), LoadMovieStep::Skipped);
        assert!(trace.lock().unwrap().is_empty());
        movies.finish_background(true, false);
        assert_eq!(*trace.lock().unwrap(), [("close", 1)]);
    }

    #[test]
    fn a_hidden_challenge_movie_keeps_its_pace_and_its_last_frame() {
        let mut movies = LoadMovies::default();
        let (_, trace) = insert(&mut movies, LoadMovieLayer::Background);
        assert_eq!(
            movies.advance_background(LoadMovieAction::AdvanceHidden),
            LoadMovieStep::Advanced { frame_index: 1, completed: false, presented: false }
        );
        assert_eq!(*trace.lock().unwrap(), [("next", 0), ("decompress", 1)]);
        assert_eq!(
            movies.advance_background(LoadMovieAction::Present),
            LoadMovieStep::Advanced { frame_index: 2, completed: true, presented: true }
        );
        assert_eq!(
            movies.advance_background(LoadMovieAction::Present),
            LoadMovieStep::Complete
        );
        movies.finish_background(false, true);
        assert!(movies.frame(LoadMovieLayer::Background).is_some());
    }
}
