//! Per-frame render statistics (renderer plan step R0).
//!
//! GPU object counts come from wgpu's internal HAL counters (`counters`
//! feature), which track *live* objects. A frame samples them when it opens
//! (`begin_render`) and again right before its single `queue.submit`. Objects
//! created while recording stay alive at least until that submit (the command
//! buffer references them), so the difference is the number of objects the
//! frame created. Frees only happen during device maintenance, which runs at
//! submit, after the second sample.

use crate::Instant;
use std::fmt;
use std::time::Duration;

/// Live wgpu object counts at one instant.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GpuObjectCounts {
    pub buffers: i64,
    pub textures: i64,
    pub texture_views: i64,
    pub bind_groups: i64,
    pub bind_group_layouts: i64,
    pub render_pipelines: i64,
    pub samplers: i64,
    pub shader_modules: i64,
    pub command_encoders: i64,
    pub buffer_memory: i64,
    pub texture_memory: i64,
}

impl GpuObjectCounts {
    /// Sample the device's live object counters.
    pub fn sample(device: &wgpu::Device) -> Self {
        let hal = device.get_internal_counters().hal;
        macro_rules! read {
            ($field:ident) => {
                i64::try_from(hal.$field.read()).unwrap_or(i64::MAX)
            };
        }
        Self {
            buffers: read!(buffers),
            textures: read!(textures),
            texture_views: read!(texture_views),
            bind_groups: read!(bind_groups),
            bind_group_layouts: read!(bind_group_layouts),
            render_pipelines: read!(render_pipelines),
            samplers: read!(samplers),
            shader_modules: read!(shader_modules),
            command_encoders: read!(command_encoders),
            buffer_memory: read!(buffer_memory),
            texture_memory: read!(texture_memory),
        }
    }

    fn minus(self, earlier: Self) -> Self {
        Self {
            buffers: self.buffers - earlier.buffers,
            textures: self.textures - earlier.textures,
            texture_views: self.texture_views - earlier.texture_views,
            bind_groups: self.bind_groups - earlier.bind_groups,
            bind_group_layouts: self.bind_group_layouts - earlier.bind_group_layouts,
            render_pipelines: self.render_pipelines - earlier.render_pipelines,
            samplers: self.samplers - earlier.samplers,
            shader_modules: self.shader_modules - earlier.shader_modules,
            command_encoders: self.command_encoders - earlier.command_encoders,
            buffer_memory: self.buffer_memory - earlier.buffer_memory,
            texture_memory: self.texture_memory - earlier.texture_memory,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct FrameWaits {
    pub(crate) prior_submit: Duration,
    pub(crate) acquire: Duration,
}

/// CPU timings of a completed submission. An overlapped Metal submission
/// reports back at the next normal join, so it carries its own frame index.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FrameSubmissionTiming {
    pub frame_index: u64,
    /// Dispatch to worker pickup, absent for synchronous submissions.
    pub queued: Option<Duration>,
    pub encoder_finish: Duration,
    pub queue_submit: Duration,
    /// CPU call only. Headless and occluded frames have no surface present.
    pub surface_present: Option<Duration>,
}

/// Statistics for one completed engine frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RenderFrameStats {
    /// Engine frame index (`WW3D::FrameCount`).
    pub frame_index: u64,
    /// Objects created while the frame was recorded (see module docs).
    pub created: GpuObjectCounts,
    /// Live objects right before submit.
    pub live: GpuObjectCounts,
    /// Render passes the frame recorded through [`crate::RenderFrame::note_render_pass`].
    pub render_passes: u32,
    /// CPU time between `begin_render` and the submit.
    pub record_time: Duration,
    /// Time blocked joining the previous worker, including joins in update.
    pub prior_submit_wait: Duration,
    /// Time in surface acquisition, including an early drawable reservation.
    pub acquire: Duration,
    /// Frame recording after acquisition, before finishing the encoder.
    pub command_record: Duration,
    pub submission: Option<FrameSubmissionTiming>,
}

impl fmt::Display for RenderFrameStats {
    /// One `key=value` line, stable for smoke/golden parsers.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let c = &self.created;
        write!(
            f,
            "frame={} passes={} record_us={} created_buffers={} created_bind_groups={} \
             created_textures={} created_texture_views={} created_pipelines={} \
             created_samplers={} created_shader_modules={} created_encoders={} \
             created_buffer_bytes={} live_buffers={} live_bind_groups={} live_textures={} \
             live_pipelines={} buffer_bytes={} texture_bytes={} \
             prior_submit_wait_us={} acquire_us={} command_record_us={}",
            self.frame_index,
            self.render_passes,
            self.record_time.as_micros(),
            c.buffers,
            c.bind_groups,
            c.textures,
            c.texture_views,
            c.render_pipelines,
            c.samplers,
            c.shader_modules,
            c.command_encoders,
            c.buffer_memory,
            self.live.buffers,
            self.live.bind_groups,
            self.live.textures,
            self.live.render_pipelines,
            self.live.buffer_memory,
            self.live.texture_memory,
            self.prior_submit_wait.as_micros(),
            self.acquire.as_micros(),
            self.command_record.as_micros(),
        )?;
        if let Some(submit) = self.submission {
            write!(
                f,
                " submit_frame={} encoder_finish_us={} queue_submit_us={}",
                submit.frame_index,
                submit.encoder_finish.as_micros(),
                submit.queue_submit.as_micros()
            )?;
            if let Some(queued) = submit.queued {
                write!(f, " submit_queued_us={}", queued.as_micros())?;
            }
            if let Some(present) = submit.surface_present {
                write!(f, " surface_present_us={}", present.as_micros())?;
            }
        }
        Ok(())
    }
}

/// Counters a frame carries between `begin_render` and `end_render`.
#[derive(Debug)]
pub(crate) struct FrameStatsProbe {
    pub(crate) at_begin: GpuObjectCounts,
    pub(crate) render_passes: u32,
    pub(crate) waits: FrameWaits,
    pub(crate) record_started: Instant,
}

impl FrameStatsProbe {
    pub(crate) fn begin(device: &wgpu::Device, waits: FrameWaits) -> Self {
        Self {
            at_begin: GpuObjectCounts::sample(device),
            render_passes: 0,
            waits,
            record_started: Instant::now(),
        }
    }

    pub(crate) fn finish(
        self,
        device: &wgpu::Device,
        frame_index: u64,
        record_time: Duration,
        command_record: Duration,
        submission: Option<FrameSubmissionTiming>,
    ) -> RenderFrameStats {
        let live = GpuObjectCounts::sample(device);
        RenderFrameStats {
            frame_index,
            created: live.minus(self.at_begin),
            live,
            render_passes: self.render_passes,
            record_time,
            command_record,
            prior_submit_wait: self.waits.prior_submit,
            acquire: self.waits.acquire,
            submission,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_distinguish_a_delayed_worker_from_a_headless_submit() {
        let mut stats = RenderFrameStats {
            frame_index: 75,
            prior_submit_wait: Duration::from_micros(420),
            acquire: Duration::from_micros(818),
            command_record: Duration::from_micros(1250),
            ..Default::default()
        };
        assert!(!stats.to_string().contains("submit_frame="));
        stats.submission = Some(FrameSubmissionTiming {
            frame_index: 74,
            queued: Some(Duration::from_micros(50)),
            encoder_finish: Duration::from_micros(103),
            queue_submit: Duration::from_micros(235),
            surface_present: Some(Duration::from_micros(619)),
        });
        let line = stats.to_string();
        assert!(line.starts_with("frame=75 "));
        assert!(line.contains("prior_submit_wait_us=420 acquire_us=818 command_record_us=1250"));
        assert!(line.contains("submit_frame=74 encoder_finish_us=103 queue_submit_us=235"));
        assert!(line.contains("submit_queued_us=50 surface_present_us=619"));

        stats.submission = Some(FrameSubmissionTiming {
            frame_index: 75,
            ..Default::default()
        });
        let line = stats.to_string();
        assert!(line.contains("submit_frame=75"));
        assert!(!line.contains("submit_queued_us="));
        assert!(!line.contains("surface_present_us="));
    }
}
