//! Compact, self-contained visualization. Pose sampling is outside tick timings.
use crate::{Agent, HZ, Scene, evaluation::Report};
use serde::Serialize;
use std::{io, path::Path};

const STRIDE: u32 = 3;

#[derive(Default, Serialize)]
pub struct Replay {
    // Each pose is (x * 10, y * 10, angle * 1000). The frame stores
    // time and contact count once, regardless of the number of actors.
    frames: Vec<Frame>,
}

#[derive(Serialize)]
struct Frame {
    tick: u32,
    overlaps: usize,
    poses: Vec<[i32; 3]>,
}

impl Replay {
    pub(crate) fn record(&mut self, tick: u32, agents: &[Agent], overlaps: usize, total: u32) {
        if !tick.is_multiple_of(STRIDE) && tick < total {
            return;
        }
        self.frames.push(Frame {
            tick,
            overlaps,
            poses: agents
                .iter()
                .map(|a| {
                    [
                        (a.pos.x * 10.).round() as i32,
                        (a.pos.y * 10.).round() as i32,
                        (a.heading * 1000.).round() as i32,
                    ]
                })
                .collect(),
        });
    }

    pub fn save(self, path: &Path, scene: &Scene, report: &Report) -> io::Result<()> {
        #[derive(Serialize)]
        struct Data<'a> {
            scene: &'a Scene,
            report: &'a Report,
            hz: u32,
            frames: Vec<Frame>,
            sizes: Vec<[f32; 2]>,
        }
        let sizes = scene
            .agents
            .iter()
            .map(|a| a.kind.half().to_array())
            .collect();
        let data = Data {
            scene,
            report,
            hz: HZ,
            frames: self.frames,
            sizes,
        };
        let mut out = io::BufWriter::new(std::fs::File::create(path)?);
        use std::io::Write;
        let (before, after) = include_str!("player.html").split_once("/*DATA*/").unwrap();
        out.write_all(before.as_bytes())?;
        serde_json::to_writer(&mut out, &data)?;
        out.write_all(after.as_bytes())?;
        out.flush()
    }
}
