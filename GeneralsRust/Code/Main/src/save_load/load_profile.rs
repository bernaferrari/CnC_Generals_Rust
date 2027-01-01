//! Native restore timings. Enable with RUST_LOG=quickload=debug.
//! Times are local to one synchronous operation. A disabled probe reads no clock.

use std::io::{self, Read};
use game_engine::common::clock::Instant;
use std::time::Duration;

pub(crate) fn enabled() -> bool {
    cfg!(not(target_arch = "wasm32")) && log::log_enabled!(target: "quickload", log::Level::Debug)
}

/// Each mark closes one phase. The next phase excludes time formatting the log.
pub(crate) struct LoadProfile(Option<Instant>);

impl LoadProfile {
    pub(crate) fn start() -> Self {
        Self(enabled().then(Instant::now))
    }

    pub(crate) fn mark(&mut self, phase: &'static str) {
        if let Some(start) = &mut self.0 {
            report(phase, start.elapsed());
            *start = Instant::now();
        }
    }
}

fn report(phase: &'static str, elapsed: Duration) {
    log::debug!(target: "quickload", "phase={phase} us={}", elapsed.as_micros());
}

/// Keep the codec's bounded streaming read and header checks. Time only calls
/// into the reader, so decompression and named deserialization stay separate
/// from the cost of fetching compressed bytes.
pub(super) fn decode_archive<T: serde::de::DeserializeOwned>(
    reader: impl Read,
) -> generals_save::SaveResult<T> {
    if !enabled() {
        return generals_save::decode_reader(reader);
    }
    decode_timed(reader)
}

fn decode_timed<T: serde::de::DeserializeOwned>(reader: impl Read) -> generals_save::SaveResult<T> {
    let mut input = TimedReader {
        reader,
        elapsed: Duration::ZERO,
    };
    let start = Instant::now();
    let result = generals_save::decode_reader(&mut input);
    let codec = start.elapsed().saturating_sub(input.elapsed);
    report("archive_read", input.elapsed);
    report("archive_decode", codec);
    result
}

struct TimedReader<R> {
    reader: R,
    elapsed: Duration,
}

impl<R: Read> Read for TimedReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let start = Instant::now();
        let result = self.reader.read(buf);
        self.elapsed += start.elapsed();
        result
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn timed_reader_keeps_archive_validation_and_payload() {
        let payload = vec![13_u32, 144, 29, 24];
        let bytes = generals_save::encode(&payload).unwrap();
        let decoded: Vec<u32> = decode_timed(bytes.as_slice()).unwrap();
        assert_eq!(decoded, payload);
        for len in [0, 4, bytes.len() - 1] {
            let truncated = &bytes[..len];
            let error = decode_timed::<Vec<u32>>(truncated).unwrap_err();
            let normal = generals_save::decode_reader::<Vec<u32>>(truncated).unwrap_err();
            assert_eq!(error.to_string(), normal.to_string());
        }
    }
}
