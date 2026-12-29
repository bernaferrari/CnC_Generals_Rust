//! Movie capture state, screenshot readback queue, and PNG encoding helpers.

use super::*;

/// Movie capture control state.
#[derive(Debug, Clone)]
pub(super) struct MovieCaptureState {
    pub(super) enabled: bool,
    pub(super) single_frame_pending: bool,
    _frame_rate: f32,
    output_dir: PathBuf,
    base_name: String,
    pub(super) frame_counter: u64,
}

impl Default for MovieCaptureState {
    fn default() -> Self {
        Self {
            enabled: false,
            single_frame_pending: false,
            _frame_rate: 30.0,
            output_dir: PathBuf::from("captures"),
            base_name: "ww3d_frame".to_string(),
            frame_counter: 0,
        }
    }
}

impl MovieCaptureState {
    fn next_capture_path(&mut self) -> PathBuf {
        let path = self
            .output_dir
            .join(format!("{}_{}.png", self.base_name, self.frame_counter));
        self.frame_counter = self.frame_counter.wrapping_add(1);
        path
    }

    pub(super) fn configure_output<P: AsRef<Path>>(
        &mut self,
        directory: P,
        base_name: impl Into<String>,
    ) {
        self.output_dir = directory.as_ref().to_path_buf();
        self.base_name = base_name.into();
        self.frame_counter = 0;
    }
}

#[derive(Debug, Clone)]
pub(super) struct ScreenshotRequest {
    pub(super) path: PathBuf,
}

impl ScreenshotRequest {
    fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

/// Gets a frame as tight RGBA rows, on a thread of its own.
pub type PictureSink = Box<dyn FnOnce(u32, u32, Vec<u8>) + Send>;

#[derive(Default)]
pub(super) struct PendingPicture(pub(super) Option<PictureSink>);

impl std::fmt::Debug for PendingPicture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PendingPicture({})", self.0.is_some())
    }
}

pub(super) struct ScreenshotReadback {
    pub(super) path: PathBuf,
    pub(super) buffer: wgpu::Buffer,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) format: wgpu::TextureFormat,
    pub(super) row_size: usize,
    pub(super) padded_row_size: usize,
    pub(super) completion: mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
    /// Takes the pixels in place of the file at `path`.
    pub(super) sink: Option<PictureSink>,
}

impl std::fmt::Debug for ScreenshotReadback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScreenshotReadback")
            .field("path", &self.path)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("format", &self.format)
            .finish()
    }
}

impl Engine {
    /// Schedule a screenshot captured on the next completed frame.
    pub fn make_screenshot<P: AsRef<Path>>(&mut self, path: P) {
        self.queue_screenshot(path.as_ref().to_path_buf());
    }

    /// Hands the next frame to `sink`. One at a time: a later call replaces
    /// a picture that was never drawn.
    pub fn hand_picture(&mut self, sink: PictureSink) { self.pending_picture.0 = Some(sink); }

    pub(super) fn queue_pending_picture(&mut self, texture: &wgpu::Texture, width: u32, height: u32, format: wgpu::TextureFormat) {
        let Some(sink) = self.pending_picture.0.take() else { return };
        match self.queue_texture_capture_readback(texture, width, height, format, Path::new("")) {
            Ok(()) => if let Some(last) = self.pending_screenshot_readbacks.last_mut() { last.sink = Some(sink); },
            Err(err) => eprintln!("WW3D picture queue failed: {err}"),
        }
    }

    fn queue_screenshot(&mut self, path: PathBuf) {
        if path.to_string_lossy().contains("generals_internal_frame") {
            eprintln!("DEBUG_SCREENSHOT: queued path={}", path.display());
        }
        self.settings
            .pending_screenshots
            .push_back(ScreenshotRequest::new(path));
    }

    pub(super) fn process_pending_screenshots(
        &mut self,
        surface_texture: Option<&wgpu::SurfaceTexture>,
    ) -> EngineResult<()> {
        // Not a submit: poll outstanding screenshot MAP_READ completions.
        let _ = self.device.poll(wgpu::PollType::Poll);
        self.flush_pending_screenshot_readbacks();

        let mut requests = Vec::new();
        while let Some(request) = self.settings.pending_screenshots.pop_front() {
            requests.push(request);
        }

        if self.pending_picture.0.is_some() {
            let target = match (&self.surface, surface_texture) {
                (SurfaceMode::Windowed(state), Some(frame)) =>
                    Some((frame.texture.clone(), state.config.width, state.config.height, state.config.format)),
                (SurfaceMode::Headless(target), _) => {
                    let (width, height) = target.size();
                    Some((target.texture().clone(), width, height, self.color_format))
                }
                _ => None,
            };
            if let Some((texture, width, height, format)) = target {
                self.queue_pending_picture(&texture, width, height, format);
            }
        }

        if self.settings.movie_capture.enabled || self.settings.movie_capture.single_frame_pending {
            let path = self.settings.movie_capture.next_capture_path();
            requests.push(ScreenshotRequest::new(path));
            self.settings.movie_capture.single_frame_pending = false;
        }

        if requests.is_empty() {
            return Ok(());
        }

        match &self.surface {
            SurfaceMode::Windowed(_) => {
                let Some(surface_texture) = surface_texture else {
                    for request in &requests {
                        if request
                            .path
                            .to_string_lossy()
                            .contains("generals_internal_frame")
                        {
                            eprintln!(
                                "DEBUG_SCREENSHOT: deferred_no_surface path={}",
                                request.path.display()
                            );
                        }
                    }
                    for request in requests.into_iter().rev() {
                        self.settings.pending_screenshots.push_front(request);
                    }
                    return Ok(());
                };

                let (width, height, format) = {
                    let SurfaceMode::Windowed(surface_state) = &self.surface else {
                        unreachable!()
                    };
                    (
                        surface_state.config.width,
                        surface_state.config.height,
                        surface_state.config.format,
                    )
                };
                let texture_ref = &surface_texture.texture;

                for request in requests {
                    if request
                        .path
                        .to_string_lossy()
                        .contains("generals_internal_frame")
                    {
                        eprintln!(
                            "DEBUG_SCREENSHOT: capturing path={} size={}x{} format={:?}",
                            request.path.display(),
                            width,
                            height,
                            format
                        );
                    }
                    if let Err(err) = self.queue_texture_capture_readback(
                        texture_ref,
                        width,
                        height,
                        format,
                        &request.path,
                    ) {
                        eprintln!(
                            "WW3D screenshot queue failed for {}: {}",
                            request.path.display(),
                            err
                        );
                    }
                }
            }
            SurfaceMode::Headless(_) => {
                let (width, height, format, texture) = {
                    let SurfaceMode::Headless(target) = &self.surface else {
                        unreachable!()
                    };
                    let (width, height) = target.size();
                    (width, height, self.color_format, target.texture().clone())
                };

                for request in requests {
                    if let Err(err) = self.queue_texture_capture_readback(
                        &texture,
                        width,
                        height,
                        format,
                        &request.path,
                    ) {
                        eprintln!(
                            "WW3D screenshot queue failed for {}: {}",
                            request.path.display(),
                            err
                        );
                    }
                }
            }
        }

        Ok(())
    }

    pub(super) fn queue_texture_capture_readback(
        &mut self,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        path: &Path,
    ) -> EngineResult<()> {
        let bytes_per_pixel = texture_bytes_per_pixel(format).ok_or_else(|| {
            EngineError::Screenshot(format!(
                "Unsupported texture format {:?} for screenshot",
                format
            ))
        })?;

        let row_size = bytes_per_pixel * width as usize;
        let padded_row_size = align_to(row_size, wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize);
        let buffer_size = padded_row_size * height as usize;

        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("WW3D Screenshot Buffer"),
            size: buffer_size as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self
            .gpu_device
            .create_command_encoder(Some("WW3D Screenshot Encoder"));

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row_size as u32),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );

        // Out-of-frame: copy must run after the frame encoder has already been submitted.
        self.frame_submit.lock().submit_out_of_frame(
            &self.queue,
            std::iter::once(encoder.finish()),
            frame_submit::OutOfFrameReason::ScreenshotReadback,
        );

        let buffer_slice = buffer.slice(..);
        let (sender, receiver) = mpsc::channel();
        buffer_slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });

        self.pending_screenshot_readbacks.push(ScreenshotReadback {
            path: path.to_path_buf(),
            buffer,
            width,
            height,
            format,
            row_size,
            padded_row_size,
            completion: receiver,
            sink: None,
        });

        Ok(())
    }

    fn flush_pending_screenshot_readbacks(&mut self) {
        // Hot-path only: never wait_indefinitely or PNG-encode on the present
        // thread. C++ W3D has no per-frame screenshot finalize in end_render;
        // the runtime-host capture bridge polls until the file appears.
        // Ready maps are converted and encoded on a worker so ForwardPass /
        // present_ms stay honest.
        let mut remaining = Vec::new();
        for pending in std::mem::take(&mut self.pending_screenshot_readbacks) {
            match pending.completion.try_recv() {
                Ok(Ok(())) => {
                    if let Err(err) = Self::finish_screenshot_readback_async(pending) {
                        eprintln!("WW3D screenshot finalize failed: {}", err);
                    }
                }
                Ok(Err(err)) => eprintln!("WW3D screenshot GPU map failed: {}", err),
                Err(std::sync::mpsc::TryRecvError::Empty) => remaining.push(pending),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    eprintln!("WW3D screenshot completion channel disconnected");
                }
            }
        }
        // Keep outstanding maps alive; next end_render / poll will retry.
        // A cheap non-blocking poll helps completions land without stalling.
        if !remaining.is_empty() {
            let _ = self.device.poll(wgpu::PollType::Poll);
            let mut still = Vec::new();
            for pending in remaining {
                match pending.completion.try_recv() {
                    Ok(Ok(())) => {
                        if let Err(err) = Self::finish_screenshot_readback_async(pending) {
                            eprintln!("WW3D screenshot finalize failed: {}", err);
                        }
                    }
                    Ok(Err(err)) => eprintln!("WW3D screenshot GPU map failed: {}", err),
                    Err(std::sync::mpsc::TryRecvError::Empty) => still.push(pending),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        eprintln!("WW3D screenshot completion channel disconnected");
                    }
                }
            }
            remaining = still;
        }
        self.pending_screenshot_readbacks = remaining;
    }

    /// Copy mapped pixels then encode/write on a worker. Unmaps on this thread
    /// so the GPU buffer is released before the present path continues.
    fn finish_screenshot_readback_async(pending: ScreenshotReadback) -> EngineResult<()> {
        let buffer_slice = pending.buffer.slice(..);
        let data = buffer_slice.get_mapped_range().map_err(|err| {
            EngineError::Screenshot(format!("Screenshot buffer unavailable: {err}"))
        })?;
        let mapped_bytes = data.to_vec();
        drop(data);
        pending.buffer.unmap();

        let path = pending.path;
        let width = pending.width;
        let height = pending.height;
        let format = pending.format;
        let row_size = pending.row_size;
        let padded_row_size = pending.padded_row_size;
        let sink = pending.sink;
        std::thread::Builder::new()
            .name("ww3d-screenshot".into())
            .spawn(move || {
                let mut image_data = vec![0u8; width as usize * height as usize * 4];
                for (row_index, dest_chunk) in
                    image_data.chunks_exact_mut(width as usize * 4).enumerate()
                {
                    let src_offset = row_index * padded_row_size;
                    let src_slice = &mapped_bytes[src_offset..src_offset + row_size];
                    if let Err(err) = convert_row_to_rgba(format, src_slice, dest_chunk) {
                        eprintln!(
                            "WW3D screenshot row conversion failed for {}: {err}",
                            path.display()
                        );
                        return;
                    }
                }
                if let Some(sink) = sink {
                    sink(width, height, image_data);
                } else if let Err(err) = write_screenshot_png(path.as_path(), width, height, &image_data) {
                    eprintln!(
                        "WW3D screenshot encode/write failed for {}: {err}",
                        path.display()
                    );
                }
            })
            .map_err(|err| {
                EngineError::Screenshot(format!("Failed to spawn screenshot worker: {err}"))
            })?;
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn finish_screenshot_readback(&self, pending: ScreenshotReadback) -> EngineResult<()> {
        let buffer_slice = pending.buffer.slice(..);
        let data = buffer_slice.get_mapped_range().map_err(|err| {
            EngineError::Screenshot(format!("Screenshot buffer unavailable: {err}"))
        })?;
        let mapped_bytes = data.to_vec();

        drop(data);
        pending.buffer.unmap();

        let path = pending.path;
        let width = pending.width;
        let height = pending.height;
        let format = pending.format;
        let row_size = pending.row_size;
        let padded_row_size = pending.padded_row_size;
        // Write synchronously so promote_capture_frame_if_ready can see the PNG
        // on this frame instead of racing a detached encoder thread against the
        // procedural fallback placeholder.
        let mut image_data = vec![0u8; width as usize * height as usize * 4];
        for (row_index, dest_chunk) in image_data.chunks_exact_mut(width as usize * 4).enumerate()
        {
            let src_offset = row_index * padded_row_size;
            let src_slice = &mapped_bytes[src_offset..src_offset + row_size];
            convert_row_to_rgba(format, src_slice, dest_chunk).map_err(|err| {
                EngineError::Screenshot(format!(
                    "Screenshot row conversion failed for {}: {err}",
                    path.display()
                ))
            })?;
        }
        write_screenshot_png(path.as_path(), width, height, &image_data).map_err(|err| {
            EngineError::Screenshot(format!(
                "Screenshot encode/write failed for {}: {err}",
                path.display()
            ))
        })?;
        Ok(())
    }

    #[allow(dead_code)] // C++ parity
    fn capture_texture_to_file(
        &self,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        path: &Path,
    ) -> EngineResult<()> {
        let bytes_per_pixel = texture_bytes_per_pixel(format).ok_or_else(|| {
            EngineError::Screenshot(format!(
                "Unsupported texture format {:?} for screenshot",
                format
            ))
        })?;

        let row_size = bytes_per_pixel * width as usize;
        let padded_row_size = align_to(row_size, wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize);
        let buffer_size = padded_row_size * height as usize;

        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("WW3D Screenshot Buffer"),
            size: buffer_size as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self
            .gpu_device
            .create_command_encoder(Some("WW3D Screenshot Encoder"));

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row_size as u32),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );

        // Out-of-frame: blocking debug capture, not the game present path.
        self.frame_submit.lock().submit_out_of_frame(
            &self.queue,
            std::iter::once(encoder.finish()),
            frame_submit::OutOfFrameReason::BlockingScreenshotCapture,
        );

        let buffer_slice = buffer.slice(..);
        let (sender, receiver) = mpsc::channel();
        buffer_slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        // Not a submit: wait for the debug readback map.
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|err| EngineError::Screenshot(format!("Screenshot GPU poll failed: {err}")))?;
        receiver
            .recv()
            .map_err(|_| EngineError::Screenshot("Screenshot readback channel closed".into()))?
            .map_err(|err| EngineError::Screenshot(format!("GPU buffer map failed: {err}")))?;

        let data = buffer_slice.get_mapped_range().map_err(|err| {
            EngineError::Screenshot(format!("Screenshot buffer unavailable: {err}"))
        })?;
        let mut image_data = vec![0u8; width as usize * height as usize * 4];

        for (row_index, dest_chunk) in image_data.chunks_exact_mut(width as usize * 4).enumerate() {
            let src_offset = row_index * padded_row_size;
            let src_slice = &data[src_offset..src_offset + row_size];
            convert_row_to_rgba(format, src_slice, dest_chunk)?;
        }

        drop(data);
        buffer.unmap();

        write_screenshot_png(path, width, height, &image_data)
    }
}

pub(super) fn write_screenshot_png(
    path: &Path,
    width: u32,
    height: u32,
    image_data: &[u8],
) -> EngineResult<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|err| {
                EngineError::Screenshot(format!(
                    "Failed to create screenshot directory {:?}: {}",
                    parent, err
                ))
            })?;
        }
    }

    let temp_path = unique_temp_path(path);

    let file = File::create(&temp_path).map_err(|err| {
        EngineError::Screenshot(format!(
            "Failed to create screenshot file {:?}: {}",
            temp_path, err
        ))
    })?;

    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    encoder.set_filter(png::Filter::NoFilter);

    let mut writer = encoder
        .write_header()
        .map_err(|err| EngineError::Screenshot(format!("PNG header error: {err}")))?
        .into_stream_writer()
        .map_err(|err| EngineError::Screenshot(format!("PNG stream writer error: {err}")))?;

    writer
        .write_all(image_data)
        .map_err(|err| EngineError::Screenshot(format!("PNG write error: {err}")))?;
    writer
        .finish()
        .map_err(|err| EngineError::Screenshot(format!("PNG finalise error: {err}")))?;

    // rename replaces an existing file. Removing it first creates a gap
    // where a live frame consumer sees no screenshot at all.
    fs::rename(&temp_path, path).map_err(|err| {
        EngineError::Screenshot(format!(
            "Failed to promote screenshot {:?} -> {:?}: {}",
            temp_path, path, err
        ))
    })?;

    let luma = compute_image_luma_u8(image_data);
    let meta_path = screenshot_meta_path(path);
    let meta_tmp_path = unique_temp_path(&meta_path);
    if fs::write(&meta_tmp_path, format!("luma={luma:.3}\n")).is_ok() {
        let _ = fs::rename(&meta_tmp_path, &meta_path);
    }

    if path.to_string_lossy().contains("generals_internal_frame") {
        eprintln!("DEBUG_SCREENSHOT: wrote path={}", path.display());
    }

    Ok(())
}

pub(super) fn unique_temp_path(path: &Path) -> PathBuf {
    // pid + nanos + a per-call nonce. Clock nanos alone collide between
    // threads (and coarse clocks); std's RandomState draws fresh keys per
    // call (seeded per thread, then incremented), so hashing a fixed value
    // with it yields a distinct nonce without a process counter.
    use std::hash::BuildHasher;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let nonce = std::collections::hash_map::RandomState::new().hash_one(stamp);
    let pid = std::process::id();
    let base_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("ww3d-screenshot");
    let temp_name = format!(".{base_name}.{pid}.{stamp}.{nonce:016x}.tmp");
    path.with_file_name(temp_name)
}

fn compute_image_luma_u8(image_data: &[u8]) -> f32 {
    if image_data.len() < 4 {
        return 0.0;
    }
    let mut accum = 0.0f32;
    let mut pixels = 0usize;
    for rgba in image_data.chunks_exact(4) {
        let luma = 0.2126 * rgba[0] as f32 + 0.7152 * rgba[1] as f32 + 0.0722 * rgba[2] as f32;
        accum += luma;
        pixels += 1;
    }
    if pixels == 0 {
        0.0
    } else {
        accum / pixels as f32
    }
}

pub(super) fn screenshot_meta_path(path: &Path) -> PathBuf {
    let is_capture_path = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("capture"))
        .unwrap_or(false);
    if is_capture_path {
        return path.with_extension("").with_extension("png.meta");
    }
    path.with_extension("png.meta")
}

fn align_to(value: usize, alignment: usize) -> usize {
    if alignment == 0 {
        value
    } else {
        value.div_ceil(alignment) * alignment
    }
}

fn texture_bytes_per_pixel(format: wgpu::TextureFormat) -> Option<usize> {
    match format {
        wgpu::TextureFormat::Rgba8Unorm
        | wgpu::TextureFormat::Rgba8UnormSrgb
        | wgpu::TextureFormat::Bgra8Unorm
        | wgpu::TextureFormat::Bgra8UnormSrgb => Some(4),
        _ => None,
    }
}

pub(super) fn convert_row_to_rgba(
    format: wgpu::TextureFormat,
    src: &[u8],
    dest: &mut [u8],
) -> EngineResult<()> {
    let (r, b) = match format {
        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => (0, 2),
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => (2, 0),
        other => {
            return Err(EngineError::Screenshot(format!(
                "Unsupported texture format {:?} for screenshot",
                other
            )));
        }
    };
    // The displayed backbuffer already contains composited RGB. Material passes
    // can leave masks in its alpha channel, which PNG viewers would blend again.
    for (pixel, out) in src.chunks_exact(4).zip(dest.chunks_exact_mut(4)) {
        out.copy_from_slice(&[pixel[r], pixel[1], pixel[b], 255]);
    }
    Ok(())
}
