//! Sparse, asynchronous measurements of actual pass boundaries. Splitting a
//! scene just to time its draws would add a tile store/load on Metal.
#[cfg(target_vendor = "apple")]
use std::collections::VecDeque;
#[cfg(target_vendor = "apple")]
use std::sync::{Arc, OnceLock};

/// Per-renderer handoff from the GPU completion callback to a later frame.
/// A frame may be submitted on a different thread from the one recording it.
#[derive(Debug, Default)]
pub struct PendingTimings {
    #[cfg(target_vendor = "apple")]
    submitted: VecDeque<Arc<OnceLock<Timing>>>,
}

impl PendingTimings {
    pub(super) fn finish_frame(
        &mut self,
        sample: Option<Timing>,
        encoder: &mut wgpu::CommandEncoder,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        // Metal can resolve the last fragment timestamp as zero even after
        // a color copy. Wait for actual GPU completion without blocking the
        // host, splitting passes or submitting another command buffer.
        #[cfg(target_vendor = "apple")]
        while let Some(front) = self.submitted.front_mut() {
            let Some(slot) = Arc::get_mut(front) else { break };
            // An abandoned encoder drops its callback without publishing.
            if let Some(timing) = slot.take() {
                timing.resolve(encoder, device, queue);
            }
            self.submitted.pop_front();
        }
        let Some(timing) = sample else { return };
        // WebGPU query sets cannot cross the callback thread boundary.
        #[cfg(target_vendor = "apple")]
        {
            let slot = Arc::new(OnceLock::new());
            self.submitted.push_back(slot.clone());
            encoder.on_submitted_work_done(move || {
                let _ = slot.set(timing);
            });
        }
        #[cfg(not(target_vendor = "apple"))]
        timing.resolve(encoder, device, queue);
    }
}

#[derive(Debug)]
pub(super) struct Timing {
    frame: u64,
    queries: wgpu::QuerySet,
    labels: Vec<&'static str>,
    dropped: u32,
}

// Split profiling, shadows, volume particles, the scene resolve and the HUD
// can exceed 16 passes. Allocate only on sampled frames and read used pairs.
const CAPACITY: u32 = 128;

impl Timing {
    pub fn sample(device: &wgpu::Device, frame: u64) -> Option<Self> {
        if frame % 17 != 0
            || !device.features().contains(wgpu::Features::TIMESTAMP_QUERY)
            || std::env::var_os("GENERALS_GPU_TIMINGS").is_none()
        {
            return None;
        }
        Some(Self {
            frame,
            queries: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("Scene timings"),
                ty: wgpu::QueryType::Timestamp,
                count: CAPACITY,
            }),
            labels: Vec::new(),
            dropped: 0,
        })
    }

    pub fn writes(&mut self, label: &'static str) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
        let i = self.labels.len() as u32 * 2;
        if i >= CAPACITY {
            self.dropped += 1;
            return None;
        }
        self.labels.push(label);
        Some(wgpu::RenderPassTimestampWrites {
            query_set: &self.queries,
            beginning_of_pass_write_index: Some(i),
            end_of_pass_write_index: Some(i + 1),
        })
    }

    pub fn resolve(
        self,
        encoder: &mut wgpu::CommandEncoder,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        let count = 2 * self.labels.len() as u32;
        if count == 0 {
            return;
        }
        let size = u64::from(count) * 8;
        let buffer = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Scene timing readback"),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        use wgpu::BufferUsages as Usage;
        let resolved = buffer(Usage::QUERY_RESOLVE | Usage::COPY_SRC);
        let staging = buffer(Usage::COPY_DST | Usage::MAP_READ);
        encoder.resolve_query_set(&self.queries, 0..count, &resolved, 0);
        encoder.copy_buffer_to_buffer(&resolved, 0, &staging, 0, size);
        let ms = f64::from(queue.get_timestamp_period()) * 1e-6;
        let read = staging.clone();
        encoder.map_buffer_on_submit(&staging, wgpu::MapMode::Read, .., move |result| {
            let bytes = result
                .ok()
                .and_then(|_| read.slice(..).get_mapped_range().ok());
            let line = timing_report(
                self.frame,
                &self.labels,
                self.dropped,
                bytes.as_deref().unwrap_or_default(),
                ms,
            );
            eprintln!("{line}");
        });
    }
}

fn timing_report(frame: u64, labels: &[&str], dropped: u32, bytes: &[u8], ms: f64) -> String {
    use std::fmt::Write;
    let intervals = bytes
        .as_chunks::<16>()
        .0
        .iter()
        .zip(labels)
        .filter_map(|(pair, label)| {
            let [start, end] = bytemuck::pod_read_unaligned::<[u64; 2]>(pair).map(u64::from_le);
            if start == 0 || end <= start || end == u64::MAX {
                eprintln!("GPU_TIMESTAMP_ERROR frame={frame} pass={label} start={start} end={end}");
                return None;
            }
            Some((label, start, end))
        });

    // A missing first or last query can make an over-budget frame look fast.
    // Keep failed readbacks in the stream so the sampler rejects that window.
    let mut first = u64::MAX;
    let mut last = 0;
    let mut valid = 0;
    for (_, start, end) in intervals.clone() {
        first = first.min(start);
        last = last.max(end);
        valid += 1;
    }
    let missing = labels.len() - valid + dropped as usize;
    let mut line = format!("GPU_TIMINGS frame={frame}");
    if missing > 0 {
        return format!("{line} dropped_passes={missing} span_ms=invalid");
    }

    // Stage boundaries can overlap on tile GPUs. Use their envelope.
    for (i, (label, start, end)) in intervals.enumerate() {
        let _ = write!(
            line,
            " p{i}_{label}_ms={:.3}@{:.3}",
            (end - start) as f64 * ms,
            (start - first) as f64 * ms
        );
    }
    let _ = write!(line, " span_ms={:.3}", (last - first) as f64 * ms);
    line
}

#[cfg(test)]
mod tests {
    use super::timing_report;

    fn report(timestamps: &[u64], dropped: u32) -> String {
        let bytes: Vec<_> = timestamps.iter().flat_map(|t| t.to_le_bytes()).collect();
        timing_report(17, &["scene", "hud"], dropped, &bytes, 0.5)
    }

    #[test]
    fn overlapping_queries_use_the_envelope_in_submission_order() {
        assert_eq!(
            report(&[12, 20, 10, 14], 0),
            "GPU_TIMINGS frame=17 p0_scene_ms=4.000@1.000 p1_hud_ms=2.000@0.000 span_ms=5.000"
        );
    }

    #[test]
    fn missing_or_invalid_pass_rejects_the_entire_span() {
        for pair in [[0, 8], [8, 8], [9, 8], [9, u64::MAX]] {
            for times in [[1, 4, pair[0], pair[1]], [pair[0], pair[1], 1, 4]] {
                assert_eq!(
                    report(&times, 0),
                    "GPU_TIMINGS frame=17 dropped_passes=1 span_ms=invalid"
                );
            }
        }
        assert_eq!(
            report(&[], 0),
            "GPU_TIMINGS frame=17 dropped_passes=2 span_ms=invalid"
        );
        assert_eq!(
            report(&[1, 3, 4], 2),
            "GPU_TIMINGS frame=17 dropped_passes=3 span_ms=invalid"
        );
    }
}
