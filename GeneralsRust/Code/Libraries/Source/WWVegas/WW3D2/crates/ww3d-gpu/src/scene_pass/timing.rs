//! Sparse, asynchronous measurements of actual pass boundaries. Splitting a
//! scene just to time its draws would add a tile store/load on Metal.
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
            if result.is_err() {
                return;
            }
            use std::fmt::Write;
            let mut line = format!("GPU_TIMINGS frame={}", self.frame);
            let Ok(bytes) = read.slice(..).get_mapped_range() else {
                return;
            };
            let intervals = self
                .labels
                .iter()
                .zip(bytes.chunks_exact(16))
                .enumerate()
                .filter_map(|(i, (label, pair))| {
                    let (Ok(start_bytes), Ok(end_bytes)) = (pair[..8].try_into(), pair[8..].try_into()) else {
                        return None;
                    };
                    let start = u64::from_le_bytes(start_bytes);
                    let end = u64::from_le_bytes(end_bytes);
                    (start > 0 && end > start && end != u64::MAX).then_some((i, label, start, end))
                });
            let Some(first) = intervals.clone().map(|(_, _, start, _)| start).min() else {
                return;
            };
            let mut last = 0;
            // Stage-boundary counters can overlap on tile GPUs. Report
            // actual intervals and their envelope, never a sum of passes.
            for (i, label, start, end) in intervals {
                last = last.max(end);
                let _ = write!(
                    line,
                    " p{i}_{label}_ms={:.3}@{:.3}",
                    (end - start) as f64 * ms,
                    (start - first) as f64 * ms
                );
            }
            if self.dropped > 0 {
                let _ = write!(line, " dropped_passes={}", self.dropped);
            }
            eprintln!("{line} span_ms={:.3}", (last - first) as f64 * ms);
        });
    }
}
