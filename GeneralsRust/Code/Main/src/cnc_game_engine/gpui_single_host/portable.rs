//! A single swapchain belongs to GPUI. Transfer only completed WW3D color
//! frames and never block the input thread waiting for a GPU submission.
//! No world or game services cross the mapping callback boundary.
use gpui_kit::{RenderImage, Window};
use std::collections::VecDeque;
use std::sync::{Arc, mpsc};

#[derive(Default)]
pub(super) struct Frames {
    current: Option<Arc<RenderImage>>,
    epoch: Option<u64>,
    pending: VecDeque<Readback>,
    spare: Vec<wgpu::Buffer>,
}

struct Readback {
    buffer: wgpu::Buffer,
    width: u32,
    height: u32,
    ready: mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
}

fn stride(width: u32) -> u32 {
    let alignment = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    (width * 4).div_ceil(alignment) * alignment
}

// The GPUI sprite atlas expects BGRA. Treat the scene as opaque, including
// pixels rendered by effects that overwrite the offscreen target's alpha.
fn unpack(bytes: &[u8], width: u32, height: u32) -> image::RgbaImage {
    let row = width as usize * 4;
    let mut pixels = Vec::with_capacity(row * height as usize);
    for src in bytes.chunks_exact(stride(width) as usize).take(height as usize) {
        // Fuse padding removal and alpha repair in one pass into the final
        // allocation. No zeroed frame or second write over the image.
        pixels.extend(src[..row].as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]));
    }
    image::RgbaImage::from_raw(width, height, pixels).expect("complete mapped GPUI frame")
}

impl Frames {
    pub(super) fn has_frame(&self) -> bool {
        self.current.is_some()
    }

    pub(super) fn image(&self) -> Option<Arc<RenderImage>> {
        self.current.clone()
    }

    pub(super) fn update(
        &mut self,
        window: &mut Window,
        epoch: u64,
        ww3d: &ww3d_engine::SharedEngine,
        presented: bool,
    ) -> Result<bool, String> {
        let mut changed = false;
        if self.epoch != Some(epoch) {
            self.epoch = Some(epoch);
            self.pending.clear();
            if let Some(old) = self.current.take() {
                let _ = window.drop_image(old);
                changed = true;
            }
        }
        if !presented && self.pending.is_empty() {
            return Ok(changed);
        }
        let (device, queue, texture) = {
            let engine = ww3d.lock();
            let texture = engine
                .headless_color_texture()
                .ok_or("GPUI needs a single-sample offscreen target")?;
            (engine.device(), engine.queue(), texture.clone())
        };
        if let Some(image) = self.receive(&device, texture.size())? {
            if let Some(old) = self
                .current
                .replace(Arc::new(RenderImage::new([image::Frame::new(image)])))
            {
                let _ = window.drop_image(old);
            }
            changed = true;
        }
        if presented {
            self.submit(&device, &queue, &texture)?;
        }
        Ok(changed)
    }

    fn submit(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: &wgpu::Texture,
    ) -> Result<(), String> {
        // A slow GPU can skip a frame. Never grow an unbounded map queue.
        if self.pending.len() >= 2 {
            return Ok(());
        }
        if texture.format() != wgpu::TextureFormat::Bgra8Unorm {
            return Err(format!(
                "Unexpected GPUI scene format {:?}",
                texture.format()
            ));
        }
        let (width, height) = (texture.width(), texture.height());
        let bytes = u64::from(stride(width)) * u64::from(height);
        let buffer = self
            .spare
            .pop()
            .filter(|b| b.size() == bytes)
            .unwrap_or_else(|| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("GPUI desktop frame"),
                    size: bytes,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                })
            });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("GPUI desktop transfer"),
        });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride(width)),
                    rows_per_image: Some(height),
                },
            },
            texture.size(),
        );
        queue.submit([encoder.finish()]);
        let (tx, ready) = mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
        self.pending.push_back(Readback {
            buffer,
            width,
            height,
            ready,
        });
        Ok(())
    }

    fn receive(
        &mut self,
        device: &wgpu::Device,
        extent: wgpu::Extent3d,
    ) -> Result<Option<image::RgbaImage>, String> {
        if self.pending.is_empty() {
            return Ok(None);
        }
        device
            .poll(wgpu::PollType::Poll)
            .map_err(|e| format!("GPUI poll: {e}"))?;
        let mut latest: Option<Readback> = None;
        while let Some(frame) = self.pending.front() {
            match frame.ready.try_recv() {
                Ok(Ok(())) => {}
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err("GPUI GPU mapping stopped".into());
                }
                Ok(Err(error)) => return Err(format!("GPUI GPU mapping: {error}")),
            }
            let Some(frame) = self.pending.pop_front() else {
                break;
            };
            if (frame.width, frame.height) != (extent.width, extent.height) {
                frame.buffer.unmap();
                continue;
            }
            if let Some(older) = latest.replace(frame) {
                older.buffer.unmap();
                self.spare.push(older.buffer);
            }
        }
        let Some(frame) = latest else { return Ok(None) };
        let pixels = {
            let bytes = frame
                .buffer
                .slice(..)
                .get_mapped_range()
                .map_err(|err| format!("GPUI pixels: {err}"))?;
            unpack(&bytes, frame.width, frame.height)
        };
        frame.buffer.unmap();
        self.spare.push(frame.buffer);
        Ok(Some(pixels))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_compositor_keeps_bgra_and_strips_row_padding() {
        let mut bytes = vec![11; 512];
        bytes[..4].copy_from_slice(&[17, 19, 23, 0]);
        bytes[256..260].copy_from_slice(&[31, 37, 41, 64]);
        assert_eq!(
            unpack(&bytes, 1, 2).as_raw(),
            &[17, 19, 23, 255, 31, 37, 41, 255]
        );
    }

    #[test]
    fn portable_compositor_transfers_real_ww3d_frames_and_rejects_pre_resize_pixels() {
        let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
            width: 65,
            height: 9,
            ..Default::default()
        })
        .unwrap();
        let engine = engine.lock();
        let device = engine.device();
        let queue = engine.queue();
        let texture = engine.headless_color_texture().unwrap();
        let mut frames = Frames::default();
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let view = texture.create_view(&Default::default());
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::RED),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
        }
        queue.submit([encoder.finish()]);
        for _ in 0..3 {
            frames.submit(&device, &queue, texture).unwrap();
        }
        assert_eq!(frames.pending.len(), 2);
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let pixels = frames.receive(&device, texture.size()).unwrap().unwrap();
        assert_eq!(pixels[(64, 8)].0, [0, 0, 255, 255]);
        assert_eq!(frames.spare.len(), 2);
        frames.submit(&device, &queue, texture).unwrap();
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        assert!(
            frames
                .receive(
                    &device,
                    wgpu::Extent3d {
                        width: 64,
                        ..texture.size()
                    }
                )
                .unwrap()
                .is_none()
        );
    }
}
