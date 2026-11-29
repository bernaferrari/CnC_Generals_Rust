//! Index the tagged records between the structural lifecycle prefix and footer owners.

use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::de::DeserializeOwned;
use std::collections::HashMap;
use std::ops::Range;

#[derive(Clone, Copy)]
pub(super) struct LifecycleRecord<'a> {
    tag: [u8; 4],
    offset: usize,
    bytes: &'a [u8],
    footer_len: usize,
}

impl<'a> LifecycleRecord<'a> {
    pub(super) fn range(self) -> Range<usize> {
        self.offset..self.offset + self.bytes.len() + self.footer_len
    }

    /// The bytes following the tag, including the record's version and header.
    pub(super) fn body(self) -> &'a [u8] {
        &self.bytes[4..]
    }

    pub(super) fn version(self) -> u32 {
        u32::from_le_bytes(self.bytes[4..8].try_into().unwrap())
    }

    /// Payload of a regular length-prefixed record.
    pub(super) fn payload(self) -> &'a [u8] {
        &self.bytes[12..]
    }

    pub(super) fn decode<T: DeserializeOwned>(self, version: u32) -> SaveLoadResult<T> {
        if self.version() != version {
            return Err(SaveLoadError::Corrupted(format!(
                "unknown {} suffix version {}",
                String::from_utf8_lossy(&self.tag),
                self.version(),
            )));
        }
        self.decode_payload()
    }

    pub(super) fn decode_payload<T: DeserializeOwned>(self) -> SaveLoadResult<T> {
        use bincode_legacy::Options;
        bincode_legacy::DefaultOptions::new()
            .deserialize(self.payload())
            .map_err(|error| corrupted(self.tag, error))
    }
}

#[derive(Default)]
pub(super) struct LifecycleRecords<'a> {
    by_tag: HashMap<[u8; 4], LifecycleRecord<'a>>,
}

impl<'a> LifecycleRecords<'a> {
    pub(super) fn parse(bytes: &'a [u8]) -> SaveLoadResult<Self> {
        let (mut start, end) = if bytes.get(..4).is_some_and(is_tagged_record) {
            // Detached module encoders can start directly with a tagged record.
            (0, bytes.len())
        } else {
            (
                super::combat_projectile_persist::prefix_len(bytes)?,
                footer_region_start(bytes)?,
            )
        };
        let through_records = bytes.get(start..end).ok_or_else(|| {
            SaveLoadError::Corrupted("lifecycle record boundaries overlap".into())
        })?;
        let mut rest = through_records;
        let mut records = Self::default();
        while let Some(tag) = rest.get(..4).filter(|tag| is_tagged_record(tag)) {
            let tag: [u8; 4] = tag.try_into().unwrap();
            let (len, footer_len) = record_lengths(tag, rest)?;
            let (record, next) = rest.split_at(len + footer_len);
            let entry = LifecycleRecord {
                tag,
                offset: start,
                bytes: &record[..len],
                footer_len,
            };
            if records.by_tag.insert(tag, entry).is_some() {
                return Err(corrupted(tag, "duplicate lifecycle record"));
            }
            start += record.len();
            rest = next;
        }
        Ok(records)
    }

    pub(super) fn get(&self, tag: &[u8; 4]) -> Option<LifecycleRecord<'a>> {
        self.by_tag.get(tag).copied()
    }
}

fn record_lengths(tag: [u8; 4], rest: &[u8]) -> SaveLoadResult<(usize, usize)> {
    // SPCD has counted tables instead of the regular payload length.
    if &tag == b"SPCD" {
        let len = super::special_power_cooldown_persist::record_len(rest)?;
        return Ok((len, 0));
    }

    let header = rest
        .get(4..12)
        .ok_or_else(|| corrupted(tag, "truncated header"))?;
    let version = u32::from_le_bytes(header[..4].try_into().unwrap());
    let payload_len = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
    let len = 12usize
        .checked_add(payload_len)
        .filter(|len| *len <= rest.len())
        .ok_or_else(|| {
            SaveLoadError::Corrupted(format!(
                "lifecycle record payload truncated ({})",
                String::from_utf8_lossy(&tag),
            ))
        })?;
    if &tag != b"OXFR" || version < 9 {
        return Ok((len, 0));
    }

    // The OXFR locator belongs to the record and must be skipped by every reader.
    let footer = rest[len..]
        .get(..8)
        .ok_or_else(|| corrupted(tag, "truncated locator"))?;
    if footer[..4] != header[4..] || &footer[4..] != b"OXFE" {
        return Err(corrupted(tag, "invalid length or footer locator"));
    }
    Ok((len, footer.len()))
}

fn is_tagged_record(tag: &[u8]) -> bool {
    matches!(
        tag,
        b"CPRJ"
            | b"PCOI"
            | b"GMSH"
            | b"BDKD"
            | b"NLFC"
            | b"ODIS"
            | b"RDCK"
            | b"OLST"
            | b"OLYR"
            | b"NDIE"
            | b"SPCD"
            | b"PGNM"
            | b"BPPL"
            | b"SUBD"
            | b"HSQD"
            | b"BTRY"
            | b"CBPD"
            | b"PDRP"
            | b"DZRP"
            | b"RHBH"
            | b"WSFL"
            | b"SABL"
            | b"TMAI"
            | b"DCKQ"
            | b"MSRT"
            | b"DPLS"
            | b"OXFR"
            | b"ADPS"
            | b"OCLT"
            | b"JTAI"
            | b"CHNK"
            | b"HKIN"
            | b"WHCR"
            | b"FSGM"
            | b"MCRT"
            | b"GPSG"
            | b"DSCR"
            | b"AMOB"
            | b"PPRD"
            | b"CLHA"
            | b"PDLS"
            | b"PJST"
            | b"TXEB"
            | b"BRBH"
            | b"OXOB"
            | b"INFR"
            | b"FWAL"
            | b"NMSD"
            | b"TRAI"
            | b"STLG"
            | b"WLCH"
            | b"SCKP"
            | b"GFPT"
            | b"SDEN"
            | b"AITQ"
    )
}

fn corrupted(tag: [u8; 4], message: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!(
        "{} lifecycle record: {message}",
        String::from_utf8_lossy(&tag)
    ))
}

/// One end-anchored footer frame located by [`LifecycleFooters`].
#[derive(Clone, Copy)]
pub(super) struct LifecycleFooter<'a> {
    /// Start of the complete frame span `payload + trailer` in the source blob.
    pub(super) start: usize,
    /// End of the complete frame span in the source blob.
    pub(super) end: usize,
    /// `u32` version for 12-byte trailers; `0` for the versionless SINI/PTSC
    /// 8-byte trailers.
    pub(super) version: u32,
    pub(super) payload: &'a [u8],
}

/// Index the end-anchored footer frames so each owner reads its tag directly
/// instead of peeling every later footer positionally.
#[derive(Default)]
pub(super) struct LifecycleFooters<'a> {
    bytes: &'a [u8],
    by_tag: HashMap<[u8; 4], LifecycleFooter<'a>>,
}

impl<'a> LifecycleFooters<'a> {
    /// Peels the canonical footer sequence back-to-front for the boundary,
    /// then labels every frame by tag so readers skip the onion entirely.
    pub(super) fn parse(bytes: &'a [u8]) -> SaveLoadResult<Self> {
        let end = footer_region_start(bytes)?;
        let mut footers = Self {
            bytes,
            by_tag: HashMap::new(),
        };
        let mut pos = bytes.len();
        while pos > end {
            let tag: [u8; 4] = bytes
                .get(pos - 4..pos)
                .filter(|_| pos - 4 >= end)
                .map(|tag| tag.try_into().unwrap())
                .ok_or_else(|| {
                    SaveLoadError::Corrupted("lifecycle footer truncated tag".into())
                })?;
            if !is_footer_tag(&tag) {
                return Err(footer_corrupted(tag, "unknown lifecycle footer"));
            }
            // SINI/PTSC trailers are `u32 len + tag`; the rest carry a version.
            let trailer = if matches!(&tag, b"SINI" | b"PTSC") { 8 } else { 12 };
            let trailer_start = pos
                .checked_sub(trailer)
                .filter(|start| *start >= end)
                .ok_or_else(|| footer_corrupted(tag, "truncated footer trailer"))?;
            let version = if trailer == 12 {
                u32::from_le_bytes(
                    bytes[trailer_start..trailer_start + 4]
                        .try_into()
                        .unwrap(),
                )
            } else {
                0
            };
            let length = u32::from_le_bytes(
                bytes[pos - 8..pos - 4].try_into().unwrap(),
            ) as usize;
            let payload_start = trailer_start
                .checked_sub(length)
                .filter(|start| *start >= end)
                .ok_or_else(|| footer_corrupted(tag, "truncated footer payload"))?;
            let footer = LifecycleFooter {
                start: payload_start,
                end: pos,
                version,
                payload: &bytes[payload_start..trailer_start],
            };
            if footers.by_tag.insert(tag, footer).is_some() {
                return Err(footer_corrupted(tag, "duplicate lifecycle footer"));
            }
            pos = payload_start;
        }
        Ok(footers)
    }

    pub(super) fn get(&self, tag: &[u8; 4]) -> Option<LifecycleFooter<'a>> {
        self.by_tag.get(tag).copied()
    }

    /// Everything before `footer`'s frame — the slice an earlier peel layer
    /// would have forwarded.
    pub(super) fn prefix_before(&self, footer: LifecycleFooter<'a>) -> &'a [u8] {
        &self.bytes[..footer.start]
    }

    /// Start of the footer region — the first present frame's start, or the
    /// blob end when no footer is present.
    pub(super) fn region_start(&self) -> usize {
        self.by_tag
            .values()
            .map(|footer| footer.start)
            .min()
            .unwrap_or(self.bytes.len())
    }

    /// Start of the first present frame at or after `tag` in canonical wire
    /// order — the boundary the retired `<successor>::suffix_start` returned.
    pub(super) fn start_at_or_after(&self, tag: &[u8; 4]) -> usize {
        let order = FOOTER_ORDER
            .iter()
            .position(|known| *known == tag)
            .expect("start_at_or_after requires a footer tag");
        FOOTER_ORDER[order..]
            .iter()
            .filter_map(|known| self.by_tag.get(*known))
            .map(|footer| footer.start)
            .min()
            .unwrap_or(self.bytes.len())
    }
}

fn is_footer_tag(tag: &[u8; 4]) -> bool {
    matches!(
        tag,
        b"NMLF"
            | b"AIQF"
            | b"A10F"
            | b"BDRF"
            | b"GOTS"
            | b"APRO"
            | b"CPAD"
            | b"CPAT"
            | b"SLSR"
            | b"PTSC"
            | b"SINI"
    )
}

fn footer_corrupted(tag: [u8; 4], message: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!(
        "{} lifecycle footer: {message}",
        String::from_utf8_lossy(&tag)
    ))
}

/// Canonical footer order on the wire, innermost (records-adjacent) first.
/// Every layer is optional; the peel walks back-to-front so each tag is
/// checked exactly where the retired `suffix_start` chain checked it.
const FOOTER_ORDER: &[&[u8; 4]] = &[
    b"NMLF", b"AIQF", b"A10F", b"BDRF", b"GOTS", b"APRO", b"CPAT", b"CPAD",
    b"SLSR", b"PTSC", b"SINI",
];

/// Locate the footer region start by peeling each canonical tag in reverse
/// wire order, applying the same trailer rules the per-module chain applied.
fn footer_region_start(bytes: &[u8]) -> SaveLoadResult<usize> {
    let mut pos = bytes.len();
    for &tag in FOOTER_ORDER.iter().rev() {
        pos = peel_footer(tag, bytes, pos)?;
    }
    Ok(pos)
}

/// If `bytes[..pos]` ends with `tag`'s trailer, validate it per the owning
/// module's rules and return the frame start; otherwise leave `pos` untouched.
fn peel_footer(tag: &[u8; 4], bytes: &[u8], pos: usize) -> SaveLoadResult<usize> {
    let prefix = &bytes[..pos];
    if !prefix.ends_with(tag) {
        return Ok(pos);
    }
    let corrupted = |message: &str| SaveLoadError::Corrupted(message.to_owned());
    match tag {
        // 8-byte versionless trailer: `u32 size + tag`.
        b"SINI" => {
            let footer = pos
                .checked_sub(8)
                .ok_or_else(|| corrupted("truncated initial Skirmish admission footer"))?;
            let size = u32::from_le_bytes(
                prefix[footer..footer + 4].try_into().unwrap(),
            ) as usize;
            if size > 1024 * 1024 * 2 || size % 2 != 0 {
                return Err(corrupted("invalid initial Skirmish admission length"));
            }
            let start = footer
                .checked_sub(size)
                .ok_or_else(|| corrupted("truncated initial Skirmish admission"))?;
            let _ = super::initial_skirmish::decode_admission(&prefix[start..footer])?;
            Ok(start)
        }
        b"PTSC" => {
            if pos < 8 {
                return Err(corrupted("Players/teams footer truncated"));
            }
            let size = u32::from_le_bytes(
                prefix[pos - 8..pos - 4].try_into().unwrap(),
            ) as usize;
            pos.checked_sub(size.checked_add(8).ok_or_else(|| {
                corrupted("Players/teams footer length overflow")
            })?)
            .ok_or_else(|| corrupted("Players/teams payload truncated"))
        }
        // 12-byte trailer: `u32 version + u32 len + tag`.
        b"SLSR" => {
            let footer = pos
                .checked_sub(12)
                .ok_or_else(|| corrupted("side script continuation: truncated footer"))?;
            let version = u32::from_le_bytes(prefix[footer..footer + 4].try_into().unwrap());
            let length =
                u32::from_le_bytes(prefix[footer + 4..footer + 8].try_into().unwrap()) as usize;
            if version != 1 || length == 0 || length > 4 * 1024 * 1024 * 2 || length % 2 != 0 {
                return Err(corrupted(
                    "side script continuation: invalid version or payload length",
                ));
            }
            footer
                .checked_sub(length)
                .ok_or_else(|| corrupted("side script continuation: truncated payload"))
        }
        b"CPAD" => {
            if pos < 16 {
                return Err(corrupted("invalid CPAD footer"));
            }
            let footer = pos - 12;
            let length =
                u32::from_le_bytes(prefix[footer + 4..footer + 8].try_into().unwrap()) as usize;
            footer
                .checked_sub(length)
                .ok_or_else(|| corrupted("invalid CPAD length"))
        }
        b"CPAT" => {
            let invalid = || corrupted("invalid CPAT particle attachments");
            let footer = pos.checked_sub(12).ok_or_else(invalid)?;
            let version = u32::from_le_bytes(prefix[footer..footer + 4].try_into().unwrap());
            let length =
                u32::from_le_bytes(prefix[footer + 4..footer + 8].try_into().unwrap()) as usize;
            let start = footer.checked_sub(length).ok_or_else(invalid)?;
            if version != 1 || length < 4 || prefix[..start].ends_with(tag) {
                return Err(invalid());
            }
            Ok(start)
        }
        b"APRO" => {
            let invalid = || corrupted("invalid APRO Academy framing");
            let footer = pos.checked_sub(12).ok_or_else(invalid)?;
            let version = u32::from_le_bytes(prefix[footer..footer + 4].try_into().unwrap());
            let length =
                u32::from_le_bytes(prefix[footer + 4..footer + 8].try_into().unwrap()) as usize;
            let start = footer.checked_sub(length).ok_or_else(invalid)?;
            if version != 1 || length < 4 || prefix[..start].ends_with(tag) {
                return Err(invalid());
            }
            Ok(start)
        }
        b"GOTS" => {
            let invalid = || corrupted("invalid garrison team identity capsule");
            if pos < 12 {
                return Err(invalid());
            }
            let footer = pos - 12;
            let version = u32::from_le_bytes(prefix[footer..footer + 4].try_into().unwrap());
            let length =
                u32::from_le_bytes(prefix[footer + 4..footer + 8].try_into().unwrap()) as usize;
            let start = footer.checked_sub(length).ok_or_else(invalid)?;
            if version != 1 || length == 0 || prefix[..start].ends_with(tag) {
                return Err(invalid());
            }
            Ok(start)
        }
        b"BDRF" => {
            let footer = pos
                .checked_sub(12)
                .ok_or_else(|| corrupted("Body rules footer truncated"))?;
            let version = u32::from_le_bytes(prefix[footer..footer + 4].try_into().unwrap());
            let len = u32::from_le_bytes(prefix[footer + 4..footer + 8].try_into().unwrap())
                as usize;
            if version != 1 || len != 9 {
                return Err(corrupted("invalid Body rules version/length"));
            }
            let start = footer
                .checked_sub(len)
                .ok_or_else(|| corrupted("Body rules payload truncated"))?;
            if prefix[..start].ends_with(tag) {
                return Err(corrupted("duplicate Body rules frame"));
            }
            let _ = super::body_rules_persist::decode_policy(&prefix[start..footer])?;
            Ok(start)
        }
        b"A10F" => {
            let corrupted_a10 = |m: &str| SaveLoadError::Corrupted(m.to_owned());
            if pos < 12 {
                return Err(corrupted_a10("A10 capsule footer truncated"));
            }
            let footer = pos - 12;
            let version = u32::from_le_bytes(prefix[footer..footer + 4].try_into().unwrap());
            if version != 2 {
                return Err(corrupted_a10(&format!(
                    "unsupported A10 capsule version {version}"
                )));
            }
            let len = u32::from_le_bytes(prefix[footer + 4..footer + 8].try_into().unwrap())
                as usize;
            if len > 16 * 1024 * 1024 {
                return Err(corrupted_a10("A10 capsule exceeds size limit"));
            }
            let start = footer
                .checked_sub(len)
                .ok_or_else(|| corrupted_a10("A10 capsule length underflow"))?;
            if prefix[..start].ends_with(tag) {
                return Err(corrupted_a10("duplicate A10 registry capsule"));
            }
            super::a10_flight_persist::validate_capsule_payload(&prefix[start..footer])?;
            Ok(start)
        }
        b"AIQF" => {
            let invalid = || corrupted("invalid AIQF footer");
            if pos < 12 {
                return Err(invalid());
            }
            let footer = pos - 12;
            let version = u32::from_le_bytes(prefix[footer..footer + 4].try_into().unwrap());
            let length =
                u32::from_le_bytes(prefix[footer + 4..footer + 8].try_into().unwrap()) as usize;
            let start = footer.checked_sub(length).ok_or_else(invalid)?;
            if version != 1 {
                return Err(invalid());
            }
            Ok(start)
        }
        b"NMLF" => {
            let invalid = || corrupted("invalid named unit history framing");
            let footer = pos.checked_sub(12).ok_or_else(invalid)?;
            let version = u32::from_le_bytes(prefix[footer..footer + 4].try_into().unwrap());
            let length =
                u32::from_le_bytes(prefix[footer + 4..footer + 8].try_into().unwrap()) as usize;
            let start = footer.checked_sub(length).ok_or_else(invalid)?;
            if version != 1 || length < 4 || prefix[..start].ends_with(tag) {
                return Err(invalid());
            }
            Ok(start)
        }
        _ => unreachable!("peel order covers every footer tag"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn append(bytes: &mut Vec<u8>, tag: &[u8; 4], version: u32, payload: &[u8]) {
        bytes.extend_from_slice(tag);
        bytes.extend_from_slice(&version.to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(payload);
    }

    #[test]
    fn object_module_locator_preserves_the_following_record_boundary() {
        let mut bytes = Vec::new();
        append(&mut bytes, b"OXFR", 9, b"STLG");
        bytes.extend_from_slice(&4u32.to_le_bytes());
        bytes.extend_from_slice(b"OXFE");
        let score_offset = bytes.len();
        append(&mut bytes, b"SCKP", 1, b"PPRD");
        let records = LifecycleRecords::parse(&bytes).unwrap();
        let module = records.get(b"OXFR").unwrap();
        assert_eq!(module.payload(), b"STLG");
        assert_eq!(module.range(), 0..score_offset);
        assert_eq!(records.get(b"SCKP").unwrap().payload(), b"PPRD");
        assert!(records.get(b"STLG").is_none());
        assert!(records.get(b"PPRD").is_none());

        bytes[score_offset - 1] = b'!';
        assert!(LifecycleRecords::parse(&bytes).is_err());
    }
}
