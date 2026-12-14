//! Short, locally synthesized cues. Never block simulation on an audio device.
use super::convoy::{Phase, Run};
use rodio::{DeviceSinkBuilder, MixerDeviceSink, buffer::SamplesBuffer};
use std::{
    f32::consts::TAU,
    num::{NonZeroU16, NonZeroU32},
};

pub struct Radio {
    output: Option<MixerDeviceSink>,
    tones: [SamplesBuffer; 4],
    last: f32,
}
impl Radio {
    pub fn open() -> Self {
        let output = if std::env::args().any(|arg| arg == "--silent") {
            None
        } else {
            DeviceSinkBuilder::open_default_sink().ok()
        };
        let tones = std::array::from_fn(|kind| {
            let rate = 24000;
            let length = [3000, 14200, 12000, 2700][kind];
            let mut low = 0.;
            let data = (0..length)
                .map(|i| {
                    let t = i as f32 / rate as f32;
                    let n = super::island::hash(i) as f32 / u32::MAX as f32 * 2. - 1.;
                    low += 0.10 * (n - low);
                    let tone = |hz: f32| (TAU * t * hz).sin();
                    let v = match kind {
                        0 => 0.044 * (tone(650.) + tone(975.) * 0.44) * (-34. * t).exp(),
                        1 => (0.43 * low + 0.095 * tone(92. - 60. * t)) * (-8. * t).exp(),
                        2 => {
                            0.052 * (tone(440.) + tone(660.) + tone(880.) * 0.35) * (-7. * t).exp()
                        }
                        _ => (0.18 * low + 0.05 * tone(155.)) * (-34. * t).exp(),
                    };
                    v * (t * 420.).min(1.) * ((length - i) as f32 / 200.).min(1.)
                })
                .collect::<Vec<_>>();
            SamplesBuffer::new(
                NonZeroU16::MIN,
                NonZeroU32::new(rate).unwrap_or(NonZeroU32::MIN),
                data,
            )
        });
        Self {
            output,
            tones,
            last: -1.,
        }
    }
    fn play(&self, i: usize) {
        if let Some(out) = &self.output {
            out.mixer().add(self.tones[i].clone());
        }
    }
    pub fn click(&self) {
        self.play(0)
    }
    pub fn update(&mut self, r: &Run, before: Phase, old_time: f32, funds: u8) {
        if old_time == r.time {
            return;
        }
        if r.phase != before || r.funds > funds {
            self.play(2)
        }
        let elapsed = r.time - old_time;
        let new = r.effects.iter().filter(|e| e.age < elapsed);
        if new.clone().any(|e| e.from.is_none()) {
            self.play(1);
            self.last = r.time
        } else if (r.time - self.last).abs() > 0.21 && new.count() > 0 {
            self.play(3);
            self.last = r.time
        }
    }
}
