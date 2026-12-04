// FILE: xfer_crc.rs ///////////////////////////////////////////////////////////
// CRC-enabled data transfer
///////////////////////////////////////////////////////////////////////////////

use super::snapshot::Snapshotable;
use super::xfer::{Xfer, XferBlockSize, XferMode, XferStatus};
use std::io;

use crate::common::crc::WordCrc;

fn utf16_le_bytes(data: &str) -> Vec<u8> {
    data.encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>()
}

/// CRC accumulator that tracks cumulative hash
pub struct XferCRC<X: Xfer> {
    #[allow(dead_code)] // C++ parity: inner Xfer is stored for potential future delegation
    inner: X,
    crc: WordCrc,
}

impl<X: Xfer> XferCRC<X> {
    pub fn new(inner: X) -> Self {
        Self { inner, crc: WordCrc::default() }
    }

    pub fn get_crc(&self) -> u32 {
        self.crc.digest()
    }

    pub fn reset_crc(&mut self) {
        self.crc.clear();
    }

    fn update_crc(&mut self, data: &[u8]) {
        self.crc.update(data);
    }
}

impl<X: Xfer> Xfer for XferCRC<X> {
    fn get_xfer_mode(&self) -> XferMode {
        XferMode::Crc
    }

    fn get_identifier(&self) -> &str {
        self.inner.get_identifier()
    }

    fn set_options(&mut self, options: u32) {
        self.inner.set_options(options)
    }

    fn clear_options(&mut self, options: u32) {
        self.inner.clear_options(options)
    }

    fn get_options(&self) -> u32 {
        self.inner.get_options()
    }

    fn open(&mut self, identifier: &str) -> Result<(), XferStatus> {
        self.inner.open(identifier)
    }

    fn close(&mut self) -> Result<(), XferStatus> {
        self.inner.close()
    }

    fn begin_block(&mut self) -> Result<XferBlockSize, XferStatus> {
        self.inner.begin_block()
    }

    fn end_block(&mut self) -> Result<(), XferStatus> {
        self.inner.end_block()
    }

    fn skip(&mut self, data_size: i32) -> Result<(), XferStatus> {
        self.inner.skip(data_size)
    }

    fn xfer_snapshot(&mut self, snapshot: &mut dyn Snapshotable) -> Result<(), XferStatus> {
        snapshot.crc(self).map_err(|_| XferStatus::InvalidData)
    }

    fn xfer_ascii_string(&mut self, ascii_string_data: &mut String) -> io::Result<()> {
        self.update_crc(ascii_string_data.as_bytes());
        Ok(())
    }

    fn xfer_unicode_string(&mut self, unicode_string_data: &mut String) -> io::Result<()> {
        self.update_crc(&utf16_le_bytes(unicode_string_data));
        Ok(())
    }

    fn xfer_implementation(&mut self, data: &mut [u8]) -> io::Result<()> {
        if !data.is_empty() {
            self.update_crc(data);
        }
        Ok(())
    }

    fn xfer_readonly(&mut self, data: &[u8]) -> io::Result<()> {
        if !data.is_empty() {
            self.update_crc(data);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::crc::{add_crc_word, fold_crc_bytes};
    use std::io::Cursor;

    #[test]
    #[cfg(target_endian = "little")]
    fn readonly_crc_folds_the_whole_payload_once() {
        let mut crc = XferCRC::new(super::super::xfer_load::XferLoad::new(
            Cursor::new(Vec::new()),
            1,
        ));
        crc.xfer_readonly(&[]).unwrap();
        crc.xfer_readonly(&[1, 2, 3, 4, 5]).unwrap();
        assert_eq!(crc.get_crc(), 0x0d06_0402);
    }


    #[test]
    fn test_basic_crc() {
        let mut xfer_crc = XferCRC::new(super::super::xfer_load::XferLoad::new(
            Cursor::new(Vec::new()),
            1,
        ));

        let value = 42u32;
        xfer_crc.update_crc(&value.to_le_bytes());

        let crc = xfer_crc.get_crc();
        assert_ne!(crc, 0, "CRC should be non-zero after updating");
    }

    /// C++ leftover 1–3 bytes: pack LE into a word, `htonl`, then `addCRC`
    /// (which `htonl`s again — leftover is byte-swapped twice).
    fn cpp_fold_crc_bytes(data: &[u8]) -> u32 {
        let mut crc = 0u32;
        let full_words = data.len() / 4;
        for chunk in data[..full_words * 4].chunks_exact(4) {
            let word = u32::from_ne_bytes(chunk.try_into().unwrap());
            crc = add_crc_word(crc, word);
        }
        let leftover = &data[full_words * 4..];
        if !leftover.is_empty() {
            let mut word = 0u32;
            for (index, byte) in leftover.iter().enumerate() {
                word = word.wrapping_add((*byte as u32) << (index * 8));
            }
            crc = add_crc_word(crc, word.to_be());
        }
        crc
    }

    #[test]
    fn fold_crc_bytes_leftover_1_2_3_matches_cpp_double_htonl() {
        let cases: &[&[u8]] = &[
            &[0xAB],
            &[0xAB, 0xCD],
            &[0xAB, 0xCD, 0xEF],
            &[0x11, 0x22, 0x33, 0x44, 0xAB],
            &[0x11, 0x22, 0x33, 0x44, 0xAB, 0xCD],
            &[0x11, 0x22, 0x33, 0x44, 0xAB, 0xCD, 0xEF],
            b"MARKER",
            b"OBJECT",
        ];
        for data in cases {
            let folded = fold_crc_bytes(0, data);
            assert_eq!(
                folded,
                cpp_fold_crc_bytes(data),
                "fold leftover len={} data={data:?}",
                data.len()
            );
        }
        // Leftover 1 byte is htonl'd twice; a single addCRC of the packed word differs.
        let leftover1 = &[0xABu8][..];
        assert_ne!(
            fold_crc_bytes(0, leftover1),
            add_crc_word(0, 0xAB),
            "leftover must double-swap via htonl then addCRC"
        );

        let mut xfer_crc = XferCRC::new(super::super::xfer_load::XferLoad::new(
            Cursor::new(Vec::new()),
            1,
        ));
        xfer_crc.update_crc(&[0x11, 0x22, 0x33, 0x44, 0xAB]);
        assert_eq!(
            xfer_crc.get_crc(),
            fold_crc_bytes(0, &[0x11, 0x22, 0x33, 0x44, 0xAB]).to_be()
        );
    }
}
