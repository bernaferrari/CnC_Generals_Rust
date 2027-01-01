//! Video stream interface and implementation.

use game_engine::common::clock::Instant;
use std::time::Duration;

use crate::video_buffer::VideoBuffer;

type Bool = bool;
type Int = i32;

/// Playback state for a video stream.
///
/// Mirrors the C++ VideoPlayer lifecycle:
/// `Loading` → `Playing` ⇄ `Paused` → `Complete`
/// `Stopped` resets to frame 0 from any non-error state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    Loading,
    Playing,
    Paused,
    Stopped,
    Complete,
}

pub trait VideoStreamInterface: Send {
    fn next(&self) -> Option<&dyn VideoStreamInterface>;
    fn next_mut(&mut self) -> Option<&mut dyn VideoStreamInterface>;
    fn update(&mut self);
    fn close(self: Box<Self>);
    /// Release the picture after natural completion and let submitted audio drain.
    fn finish(self: Box<Self>) {
        self.close();
    }
    fn take_audio_tail(&mut self) -> Option<game_engine::common::audio::game_audio::MoviePcmVoice> {
        None
    }
    fn cancel_audio(&mut self) {}
    fn is_frame_ready(&self) -> Bool;
    fn has_decode_failed(&self) -> bool {
        false
    }
    fn frame_decompress(&mut self);
    fn frame_render(&mut self, buffer: &mut dyn VideoBuffer);
    fn frame_next(&mut self);
    fn frame_index(&self) -> Int;
    fn frame_count(&self) -> Int;
    fn frame_goto(&mut self, index: Int);
    fn height(&self) -> Int;
    fn width(&self) -> Int;

    fn play(&mut self) {}
    fn pause(&mut self) {}
    fn stop(&mut self) {}
    fn set_volume(&mut self, _volume: f32) {}
    fn playback_state(&self) -> PlaybackState {
        PlaybackState::Stopped
    }
}

pub struct VideoStream {
    next: Option<Box<VideoStream>>,
    current_frame: Int,
    total_frames: Int,
    width: Int,
    height: Int,
    frame_duration: Duration,
    last_update: Instant,
    paused: Bool,
    state: PlaybackState,
    volume: f32,
    decoded_rgba: Vec<u8>,
}

impl VideoStream {
    pub fn new() -> Self {
        VideoStream {
            next: None,
            current_frame: 0,
            total_frames: 1,
            width: 0,
            height: 0,
            frame_duration: Duration::from_millis(33),
            last_update: Instant::now(),
            paused: false,
            state: PlaybackState::Stopped,
            volume: 1.0,
            decoded_rgba: Vec::new(),
        }
    }

    pub fn get_next(&self) -> Option<&VideoStream> {
        self.next.as_deref()
    }

    pub fn get_next_mut(&mut self) -> Option<&mut VideoStream> {
        self.next.as_deref_mut()
    }

    pub fn set_next(&mut self, next: Option<Box<VideoStream>>) {
        self.next = next;
    }

    pub fn take_next(&mut self) -> Option<Box<VideoStream>> {
        self.next.take()
    }
}

impl Default for VideoStream {
    fn default() -> Self {
        Self::new()
    }
}

impl VideoStreamInterface for VideoStream {
    fn next(&self) -> Option<&dyn VideoStreamInterface> {
        self.next.as_deref().map(|s| s as &dyn VideoStreamInterface)
    }

    fn next_mut(&mut self) -> Option<&mut dyn VideoStreamInterface> {
        self.next
            .as_deref_mut()
            .map(|s| s as &mut dyn VideoStreamInterface)
    }

    fn update(&mut self) {
        if self.paused || self.total_frames <= 1 {
            self.last_update = Instant::now();
            return;
        }

        let now = Instant::now();
        let elapsed = now.saturating_duration_since(self.last_update);
        if elapsed < self.frame_duration {
            return;
        }

        let frames_to_advance = (elapsed.as_nanos() / self.frame_duration.as_nanos().max(1)) as i32;
        self.last_update = now;
        for _ in 0..frames_to_advance.max(1) {
            self.frame_next();
        }
    }

    fn close(self: Box<Self>) {
        drop(self);
    }

    fn is_frame_ready(&self) -> Bool {
        true
    }

    fn frame_decompress(&mut self) {
        let width = self.width.max(1) as usize;
        let height = self.height.max(1) as usize;
        self.decoded_rgba.resize(width * height * 4, 0);

        let phase = (self.current_frame.rem_euclid(255)) as u8;
        for y in 0..height {
            for x in 0..width {
                let idx = (y * width + x) * 4;
                self.decoded_rgba[idx] = phase;
                self.decoded_rgba[idx + 1] = ((x * 255) / width.max(1)) as u8;
                self.decoded_rgba[idx + 2] = ((y * 255) / height.max(1)) as u8;
                self.decoded_rgba[idx + 3] = 0xFF;
            }
        }
    }

    fn frame_render(&mut self, buffer: &mut dyn VideoBuffer) {
        if !buffer.valid() {
            return;
        }
        if self.decoded_rgba.is_empty() {
            self.frame_decompress();
        }

        let copy_width = self.width.max(0) as usize;
        let copy_height = self.height.max(0) as usize;
        let pitch = buffer.pitch() as usize;
        let bytes_per_pixel = match buffer.format() {
            crate::video_buffer::VideoBufferType::R8G8B8 => 3,
            crate::video_buffer::VideoBufferType::X8R8G8B8 => 4,
            crate::video_buffer::VideoBufferType::R5G6B5
            | crate::video_buffer::VideoBufferType::X1R5G5B5 => 2,
            crate::video_buffer::VideoBufferType::Unknown => 0,
        };
        if bytes_per_pixel == 0 {
            return;
        }

        let format = buffer.format();
        let max_width = copy_width.min(buffer.width() as usize);
        let max_height = copy_height.min(buffer.height() as usize);
        let Some(dst) = buffer.lock() else {
            return;
        };

        if pitch != 0 {
            let max_width = max_width.min(pitch / bytes_per_pixel);
            for (y, row) in dst.chunks_exact_mut(pitch).take(max_height).enumerate() {
                for (x, pixel) in row.chunks_exact_mut(bytes_per_pixel).take(max_width).enumerate() {
                    let src_index = (y * copy_width + x) * 4;
                    let rgba = &self.decoded_rgba[src_index..src_index + 4];
                    match format {
                        crate::video_buffer::VideoBufferType::R8G8B8 => {
                            pixel.copy_from_slice(&rgba[..3]);
                        }
                        crate::video_buffer::VideoBufferType::X8R8G8B8 => {
                            pixel.copy_from_slice(&[rgba[2], rgba[1], rgba[0], 0xFF]);
                        }
                        crate::video_buffer::VideoBufferType::R5G6B5 => {
                            let packed = (((rgba[0] as u16 >> 3) & 0x1F) << 11)
                                | (((rgba[1] as u16 >> 2) & 0x3F) << 5)
                                | ((rgba[2] as u16 >> 3) & 0x1F);
                            pixel.copy_from_slice(&packed.to_le_bytes());
                        }
                        crate::video_buffer::VideoBufferType::X1R5G5B5 => {
                            let packed = 0x8000
                                | (((rgba[0] as u16 >> 3) & 0x1F) << 10)
                                | (((rgba[1] as u16 >> 3) & 0x1F) << 5)
                                | ((rgba[2] as u16 >> 3) & 0x1F);
                            pixel.copy_from_slice(&packed.to_le_bytes());
                        }
                        crate::video_buffer::VideoBufferType::Unknown => {}
                    }
                }
            }
        }

        buffer.unlock();
    }

    fn frame_next(&mut self) {
        if self.total_frames <= 0 {
            self.current_frame = 0;
        } else {
            self.current_frame = (self.current_frame + 1).rem_euclid(self.total_frames.max(1));
        }
        self.frame_decompress();
    }

    fn frame_index(&self) -> Int {
        self.current_frame
    }

    fn frame_count(&self) -> Int {
        self.total_frames
    }

    fn frame_goto(&mut self, index: Int) {
        if self.total_frames <= 0 {
            self.current_frame = 0;
        } else {
            self.current_frame = index.clamp(0, self.total_frames - 1);
        }
        self.frame_decompress();
    }

    fn height(&self) -> Int {
        self.height
    }

    fn width(&self) -> Int {
        self.width
    }

    fn play(&mut self) {
        match self.state {
            PlaybackState::Playing => return,
            PlaybackState::Complete | PlaybackState::Stopped | PlaybackState::Loading => {
                self.current_frame = 0;
                self.paused = false;
            }
            PlaybackState::Paused => {
                self.paused = false;
            }
        }
        self.state = PlaybackState::Playing;
        self.last_update = Instant::now();
    }

    fn pause(&mut self) {
        if self.state == PlaybackState::Playing {
            self.state = PlaybackState::Paused;
            self.paused = true;
        }
    }

    fn stop(&mut self) {
        self.state = PlaybackState::Stopped;
        self.paused = true;
        self.current_frame = 0;
        self.decoded_rgba.clear();
    }

    fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
    }

    fn playback_state(&self) -> PlaybackState {
        self.state
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video_buffer::{SoftwareVideoBuffer, VideoBufferType};

    #[test]
    fn frame_render_converts_formats_without_touching_unused_columns() {
        let mut stream = VideoStream::new();
        stream.width = 2;
        stream.height = 2;
        stream.decoded_rgba = [255, 128, 0, 0].repeat(4);
        for (format, expected) in [
            (VideoBufferType::R8G8B8, &[255, 128, 0][..]),
            (VideoBufferType::X8R8G8B8, &[0, 128, 255, 255][..]),
            (VideoBufferType::R5G6B5, &[0x00, 0xfc][..]),
            (VideoBufferType::X1R5G5B5, &[0x00, 0xfe][..]),
        ] {
            let mut buffer = SoftwareVideoBuffer::new(format);
            assert!(buffer.allocate(3, 2));
            let pitch = buffer.pitch() as usize;
            buffer.lock().unwrap().fill(0x55);
            buffer.unlock();
            stream.frame_render(&mut buffer);
            let pixels = buffer.lock().unwrap();
            let bpp = expected.len();
            for row in pixels.chunks_exact(pitch).take(2) {
                assert_eq!(&row[..bpp], expected);
                assert_eq!(&row[bpp..2 * bpp], expected);
                assert!(row[2 * bpp..].iter().all(|&byte| byte == 0x55));
            }
            buffer.unlock();
        }
    }

    #[test]
    fn frame_render_clips_to_allocated_texture_width() {
        let mut stream = VideoStream::new();
        stream.width = 4097;
        stream.height = 1;
        stream.frame_decompress();
        let mut buffer = SoftwareVideoBuffer::new(VideoBufferType::R8G8B8);
        assert!(buffer.allocate(4097, 1));
        stream.frame_render(&mut buffer);
        let pixels = buffer.lock().unwrap();
        assert_eq!(&pixels[..3], &[0, 0, 0]);
        assert_eq!(&pixels[4095 * 3..4096 * 3], &[0, 254, 0]);
        buffer.unlock();
    }
}
