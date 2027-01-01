//! Optional presentation companions for C++ GameState.cpp:545-597 saves.
//! Never add preview data to the archive or let a failed capture fail a save.

use crate::save_load::{SaveGameInfo, replace_save_file};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SavePreview {
    #[serde(skip)]
    pub image: Option<PathBuf>,
    pub faction: String,
    pub mode: String,
    pub elapsed_seconds: u32,
}

#[derive(Serialize, Deserialize)]
struct Companion {
    save_date: SystemTime,
    preview: SavePreview,
}

// The GPUI image cache keys by path. Reusing a slot must not reuse old pixels.
// Never take a path from serialized metadata.
pub(crate) fn image_path(path: &Path, date: SystemTime) -> PathBuf {
    let stamp = date
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    path.with_extension(format!("{stamp}.preview.png"))
}

fn companion(path: &Path) -> Option<Companion> {
    let path = path.with_extension("preview.json");
    if std::fs::metadata(&path).ok()?.len() > 4096 {
        return None;
    }
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

pub(crate) fn read(path: &Path, info: &SaveGameInfo) -> Option<SavePreview> {
    let Companion {
        save_date,
        mut preview,
    } = companion(path)?;
    if save_date != info.save_date {
        return None;
    }
    let image = image_path(path, save_date);
    preview.image = image.is_file().then_some(image);
    Some(preview)
}

pub(crate) fn remove(path: &Path) {
    if let Some(meta) = companion(path) {
        let _ = std::fs::remove_file(image_path(path, meta.save_date));
    }
    let _ = std::fs::remove_file(path.with_extension("preview.json"));
}

#[cfg(feature = "game_client")]
impl crate::cnc_game_engine::CnCGameEngine {
    pub(crate) fn current_save_preview(&self) -> SavePreview {
        let side = crate::gameplay_layout::control_bar_local_player_side(&self.game_logic);
        let faction = match side.to_ascii_lowercase().as_str() {
            name if name.starts_with("america") || name.starts_with("usa") => "USA",
            name if name.starts_with("china") => "China",
            name if name.starts_with("gla") => "GLA",
            _ => "",
        };
        let mode = match self.presentation_or_live_game_mode() {
            crate::game_logic::GameMode::Skirmish => "Skirmish",
            crate::game_logic::GameMode::SinglePlayer if self.game_logic.has_campaign_session() => "Campaign",
            crate::game_logic::GameMode::SinglePlayer => "Single Player",
            _ => "",
        };
        SavePreview {
            image: self.live_save_image("scene.png"),
            faction: faction.to_owned(),
            mode: mode.to_owned(),
            elapsed_seconds: self.presentation_or_boot_logic_frame()
                / generals_sim::time::LOGIC_HZ,
        }
    }

    pub(crate) fn save_preview_backdrop(&self) -> Option<PathBuf> {
        self.live_save_image("blur.png")
    }

    fn live_save_image(&self, name: &str) -> Option<PathBuf> {
        #[cfg(not(target_arch = "wasm32"))]
        return self.saves.save_capture.live(self.render.host_direct_visual_world_epoch, name);
        // Browser saves live in page storage and carry no picture files.
        #[cfg(target_arch = "wasm32")]
        {
            let _ = name;
            None
        }
    }
}

#[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
pub(super) use native::SaveCapture;

#[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
mod native {
    use super::*;
    use crate::cnc_game_engine::CnCGameEngine;
    use crate::game_logic::GameMode;
    use std::sync::Arc;
    use std::sync::mpsc::{self, Receiver, TryRecvError};
    use tempfile::TempDir;

    impl CnCGameEngine {
        /// Request the same next-frame image as a hotkey save. The archive
        /// and the GPU readback can finish in either order.
        pub(in crate::cnc_game_engine) fn capture_checkpoint_preview(
            &mut self,
            path: &Path,
            date: SystemTime,
        ) -> Option<Vec<u8>> {
            let meta = Companion {
                save_date: date,
                preview: self.current_save_preview(),
            };
            let bytes = serde_json::to_vec(&meta).ok()?;
            if !self.host.headless {
                self.saves.save_capture.checkpoint = Some((
                    PendingSlot {
                        path: path.to_owned(),
                        date,
                        epoch: self.render.host_direct_visual_world_epoch,
                    },
                    None,
                ));
            }
            Some(bytes)
        }

        pub(in crate::cnc_game_engine) fn publish_save_preview(
            &mut self,
            path: &Path,
            info: &SaveGameInfo,
        ) {
            let meta = Companion {
                save_date: info.save_date,
                preview: self.current_save_preview(),
            };
            let Ok(bytes) = serde_json::to_vec(&meta) else {
                return;
            };
            if let Err(error) = replace_save_file(&path.with_extension("preview.json"), &bytes) {
                log::warn!("Cannot publish save preview metadata: {error}");
                return;
            }
            if self.host.headless {
                return;
            }
            let slot = PendingSlot {
                path: path.to_owned(),
                date: info.save_date,
                epoch: self.render.host_direct_visual_world_epoch,
            };
            if self.pause.quit_menu_host_active
                && let Some(image) = meta.preview.image
            {
                slot.publish(&image);
            } else {
                // Hotkeys can save outside the pause menu. Capture the next
                // rendered world, dropping this request if that world changes.
                self.saves.save_capture.slots.push(slot);
            }
        }
    }

    struct PendingSlot {
        path: PathBuf,
        date: SystemTime,
        epoch: u64,
    }

    impl PendingSlot {
        fn publish(&self, image: &Path) {
            if !self.path.is_file()
                || !companion(&self.path).is_some_and(|meta| meta.save_date == self.date)
            {
                return;
            }
            if let Err(error) = std::fs::read(image)
                .and_then(|bytes| replace_save_file(&image_path(&self.path, self.date), &bytes))
            {
                log::warn!("Cannot publish save preview image: {error}");
            }
        }
    }

    #[derive(Default)]
    pub(in crate::cnc_game_engine) struct SaveCapture {
        epoch: u64,
        slots: Vec<PendingSlot>,
        pending: Option<Receiver<TempDir>>,
        ready: Option<Arc<TempDir>>,
        checkpoint: Option<(PendingSlot, Option<Arc<TempDir>>)>,
        attempted: bool,
    }

    impl SaveCapture {
        pub(in crate::cnc_game_engine) fn finish_checkpoint(&mut self, published: bool) {
            if let Some((slot, directory)) = self.checkpoint.take()
                && published
            {
                if let Some(directory) = directory {
                    slot.publish(&directory.path().join("scene.png"));
                } else {
                    self.slots.push(slot);
                }
            }
        }

        pub(super) fn live(&self, epoch: u64, name: &str) -> Option<PathBuf> {
            if self.epoch != epoch {
                return None;
            }
            Some(self.ready.as_ref()?.path().join(name))
        }

        pub(in crate::cnc_game_engine) fn prepare(
            &mut self,
            epoch: u64,
            in_match: bool,
            paused: bool,
        ) -> bool {
            if self.epoch != epoch || !in_match {
                self.slots.retain(|slot| in_match && slot.epoch == epoch);
                if self
                    .checkpoint
                    .as_ref()
                    .is_some_and(|(slot, _)| !in_match || slot.epoch != epoch)
                {
                    self.checkpoint = None;
                }
                self.pending = None;
                self.ready = None;
                self.attempted = false;
                self.epoch = epoch;
            }
            if !in_match {
                return false;
            }
            if let Some(rx) = &self.pending {
                match rx.try_recv() {
                    Ok(dir) => {
                        let image = dir.path().join("scene.png");
                        for slot in self.slots.drain(..) {
                            slot.publish(&image);
                        }
                        let dir = Arc::new(dir);
                        if let Some((_, captured)) = self.checkpoint.as_mut() {
                            captured.get_or_insert_with(|| Arc::clone(&dir));
                        }
                        self.ready = Some(dir);
                    }
                    Err(TryRecvError::Empty) => return false,
                    Err(TryRecvError::Disconnected) => self.slots.clear(),
                }
                self.pending = None;
            }
            if !paused {
                self.ready = None;
                self.attempted = false;
            }
            let needs_checkpoint = matches!(self.checkpoint, Some((_, None)));
            !self.attempted && (paused || !self.slots.is_empty() || needs_checkpoint)
        }

        // Called once per pause or requested hotkey save. Encode into the
        // existing scene command buffer, never submit or wait on the UI thread.
        pub(in crate::cnc_game_engine) fn record(
            &mut self,
            frame: &mut ww3d_engine::RenderFrame,
            rect: (f32, f32, f32, f32),
        ) {
            self.attempted = true;
            let device = frame.device_arc();
            let (texture, encoder) = frame.color_texture_and_encoder();
            let bgra = match texture.format() {
                wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => true,
                wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => false,
                _ => {
                    self.slots.clear();
                    return;
                }
            };
            let (x, y, w, h) = rect;
            let (x, y) = (x.round() as u32, y.round() as u32);
            let w = (w.round() as u32).min(texture.width().saturating_sub(x));
            let h = (h.round() as u32).min(texture.height().saturating_sub(y));
            let pitch = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
            let size = u64::from(pitch) * u64::from(h);
            if size == 0
                || size > device.limits().max_buffer_size
                || texture.sample_count() != 1
                || !texture.usage().contains(wgpu::TextureUsages::COPY_SRC)
            {
                self.slots.clear();
                return;
            }
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Save preview"),
                size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut source = texture.as_image_copy();
            source.origin = wgpu::Origin3d { x, y, z: 0 };
            encoder.copy_texture_to_buffer(
                source,
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(pitch),
                        rows_per_image: Some(h),
                    },
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            let mapped = buffer.clone();
            encoder.map_buffer_on_submit(&buffer, wgpu::MapMode::Read, .., move |result| {
                if result.is_err() {
                    return;
                }
                let _ = std::thread::Builder::new()
                    .name("save-preview".into())
                    .spawn(move || {
                        let Ok(data) = mapped.slice(..).get_mapped_range() else {
                            return;
                        };
                        let image = downsample(&data, w, h, pitch, bgra);
                        drop(data);
                        mapped.unmap();
                        let Ok(dir) = tempfile::tempdir() else { return };
                        if image.save(dir.path().join("scene.png")).is_err() {
                            return;
                        }
                        let backdrop = image::imageops::thumbnail(
                            &image,
                            (image.width() / 2).max(1),
                            (image.height() / 2).max(1),
                        );
                        if image::imageops::blur(&backdrop, 3.)
                            .save(dir.path().join("blur.png"))
                            .is_ok()
                        {
                            let _ = tx.send(dir);
                        }
                    });
            });
        }
    }

    fn downsample(data: &[u8], w: u32, h: u32, pitch: u32, bgra: bool) -> image::RgbImage {
        let width = w.min(640);
        let height = (h * width / w).max(1);
        let mut scene = image::RgbImage::new(width, height);
        for (x, y, pixel) in scene.enumerate_pixels_mut() {
            let mut rgb = [0u32; 3];
            let mut samples = 0;
            for row in y * h / height..(y + 1) * h / height {
                let line = &data[(row * pitch) as usize..];
                for column in x * w / width..(x + 1) * w / width {
                    let start = column as usize * 4;
                    for c in 0..3 {
                        rgb[c] += u32::from(line[start + c]);
                    }
                    samples += 1;
                }
            }
            if bgra {
                rgb.swap(0, 2);
            }
            *pixel = image::Rgb(rgb.map(|sum| (sum / samples) as u8));
        }
        scene
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn checkpoint_readback_and_archive_can_finish_in_either_order() {
            for image_first in [true, false] {
                let dir = tempfile::tempdir().unwrap();
                let path = dir.path().join("autosave_01.sav");
                let date = UNIX_EPOCH + std::time::Duration::from_secs(80);
                let slot = PendingSlot {
                    path: path.clone(),
                    date,
                    epoch: 7,
                };
                let mut capture = SaveCapture::default();
                capture.checkpoint = Some((slot, None));
                assert!(capture.prepare(7, true, false));
                let (tx, rx) = mpsc::channel();
                capture.pending = Some(rx);
                let image = tempfile::tempdir().unwrap();
                std::fs::write(image.path().join("scene.png"), b"first frame").unwrap();
                tx.send(image).unwrap();
                if image_first {
                    assert!(!capture.prepare(7, true, false));
                }
                assert!(!image_path(&path, date).exists());
                std::fs::write(&path, b"archive").unwrap();
                let meta = Companion {
                    save_date: date,
                    preview: SavePreview::default(),
                };
                std::fs::write(
                    path.with_extension("preview.json"),
                    serde_json::to_vec(&meta).unwrap(),
                )
                .unwrap();
                capture.finish_checkpoint(true);
                assert!(!capture.prepare(7, true, false));
                assert_eq!(
                    std::fs::read(image_path(&path, date)).unwrap(),
                    b"first frame"
                );
            }
        }

        #[test]
        fn pending_capture_cannot_attach_to_a_replaced_save_or_world() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("00000000.sav");
            std::fs::write(&path, b"archive").unwrap();
            let date = UNIX_EPOCH + std::time::Duration::from_secs(10);
            let meta = Companion {
                save_date: date,
                preview: SavePreview::default(),
            };
            replace_save_file(
                &path.with_extension("preview.json"),
                &serde_json::to_vec(&meta).unwrap(),
            )
            .unwrap();
            let slot = PendingSlot {
                path: path.clone(),
                date,
                epoch: 7,
            };
            let image = dir.path().join("scene.png");
            std::fs::write(&image, b"pixels").unwrap();
            slot.publish(&image);
            assert_eq!(std::fs::read(image_path(&path, date)).unwrap(), b"pixels");
            remove(&path);
            assert!(!image_path(&path, date).exists());
            assert!(path.is_file());

            let new_date = date + std::time::Duration::from_secs(1);
            let next = Companion {
                save_date: new_date,
                preview: SavePreview::default(),
            };
            replace_save_file(
                &path.with_extension("preview.json"),
                &serde_json::to_vec(&next).unwrap(),
            )
            .unwrap();
            slot.publish(&image);
            assert!(!image_path(&path, date).exists());
            assert!(!image_path(&path, new_date).exists());

            let mut capture = SaveCapture::default();
            capture.slots.push(slot);
            assert!(!capture.prepare(8, true, false));
            assert!(capture.slots.is_empty());
            assert!(capture.prepare(8, true, true));
        }

        #[test]
        fn capture_ignores_pitch_padding_and_converts_bgra() {
            let pixels = [1, 2, 3, 0, 0, 0, 0, 0, 4, 5, 6, 0, 0, 0, 0, 0];
            assert_eq!(
                downsample(&pixels, 1, 2, 8, true).as_raw(),
                &[3, 2, 1, 6, 5, 4]
            );
        }
    }
}
