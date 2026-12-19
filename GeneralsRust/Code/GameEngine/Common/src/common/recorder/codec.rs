use chrono::{Datelike, Local, TimeZone, Timelike};
use std::fs::File;
use std::io::{Read, Write};
use std::time::{SystemTime, UNIX_EPOCH};

use super::{REPLAY_SYSTEM_TIME_BYTES, Recorder};
use crate::common::message_stream::{
    Coord3D, GameMessage, GameMessageArgumentDataType, GameMessageArgumentType, GameMessageType,
    ICoord2D, MessageSerializer, is_network_command_message,
};

/// C++ `MSG_CLEAR_GAME_DATA` (MessageStream.h after refined mouse messages).
pub(super) const CPP_MSG_CLEAR_GAME_DATA: u32 = 27;
/// C++ `MSG_NEW_GAME`.
pub(super) const CPP_MSG_NEW_GAME: u32 = 28;
/// C++ `MSG_BEGIN_NETWORK_MESSAGES`.
#[allow(dead_code)]
const CPP_MSG_BEGIN_NETWORK: u32 = 1000;
/// C++ `MSG_CREATE_SELECTED_GROUP`.
const CPP_MSG_CREATE_SELECTED_GROUP: u32 = 1001;
pub(super) const CPP_MSG_CREATE_TEAM0: u32 = 1006;
const CPP_MSG_SELECT_TEAM0: u32 = 1016;
const CPP_MSG_ADD_TEAM0: u32 = 1026;
const CPP_MSG_DO_ATTACKSQUAD: u32 = 1036;
pub(super) const CPP_MSG_LOGIC_CRC: u32 = 1095;
/// Versioned Rust replay-only extension, outside both retail and dense IDs.
const REPLAY_PRODUCTION_V1: u32 = u32::from_le_bytes(*b"PRD1");

/// C++ `GameMessage::Type` stored in `.rep` files (MessageStream.h:447-570).
pub(super) fn replay_type_id(msg: &GameMessageType) -> Result<u32, std::io::Error> {
    use GameMessageType::*;
    let id = match msg {
        ReplayProductionV1 => REPLAY_PRODUCTION_V1,
        ClearGameData => CPP_MSG_CLEAR_GAME_DATA,
        NewGame => CPP_MSG_NEW_GAME,
        CreateSelectedGroup(..) => CPP_MSG_CREATE_SELECTED_GROUP,
        CreateSelectedGroupNoSound(..) => CPP_MSG_CREATE_SELECTED_GROUP + 1,
        DestroySelectedGroup(..) => CPP_MSG_CREATE_SELECTED_GROUP + 2,
        RemoveFromSelectedGroup(..) => CPP_MSG_CREATE_SELECTED_GROUP + 3,
        SelectedGroupCommand(..) => CPP_MSG_CREATE_SELECTED_GROUP + 4,
        CreateTeamSlot(slot) => CPP_MSG_CREATE_TEAM0 + u32::from(*slot),
        SelectTeamSlot(slot) => CPP_MSG_SELECT_TEAM0 + u32::from(*slot),
        AddTeamSlot(slot) => CPP_MSG_ADD_TEAM0 + u32::from(*slot),
        other => {
            let dense = MessageSerializer::get_message_type_id(other).map_err(|err| {
                std::io::Error::new(std::io::ErrorKind::InvalidData, format!("{:?}", err))
            })?;
            if (87..=148).contains(&dense) {
                CPP_MSG_DO_ATTACKSQUAD + u32::from(dense - 87)
            } else if dense == 25 {
                CPP_MSG_CLEAR_GAME_DATA
            } else if dense == 26 {
                CPP_MSG_NEW_GAME
            } else {
                u32::from(dense)
            }
        }
    };
    Ok(id)
}

pub(super) fn decode_replay_type_id(
    id: u32,
    args: &[GameMessageArgumentType],
) -> Result<(GameMessageType, usize), std::io::Error> {
    let (dense, team_slot) = match id {
        REPLAY_PRODUCTION_V1 => return Ok((GameMessageType::ReplayProductionV1, 0)),
        CPP_MSG_CLEAR_GAME_DATA => (25u16, None),
        CPP_MSG_NEW_GAME => (26u16, None),
        1001..=1005 => ((79 + (id - CPP_MSG_CREATE_SELECTED_GROUP)) as u16, None),
        1006..=1015 => (84, Some(((id - CPP_MSG_CREATE_TEAM0) as u8, 0u8))),
        1016..=1025 => (85, Some(((id - CPP_MSG_SELECT_TEAM0) as u8, 1u8))),
        1026..=1035 => (86, Some(((id - CPP_MSG_ADD_TEAM0) as u8, 2u8))),
        1036..=1097 => ((87 + (id - CPP_MSG_DO_ATTACKSQUAD)) as u16, None),
        0..=148 => (id as u16, None),
        _ => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("Replay message type out of range: {}", id),
            ));
        }
    };
    if let Some((slot, kind)) = team_slot {
        let ty = match kind {
            0 => GameMessageType::CreateTeamSlot(slot),
            1 => GameMessageType::SelectTeamSlot(slot),
            _ => GameMessageType::AddTeamSlot(slot),
        };
        return Ok((ty, 0));
    }
    if (79..=83).contains(&dense) {
        return decode_selected_group_type(dense, args);
    }
    if dense == 143 {
        return Ok(decode_set_replay_camera(args));
    }
    MessageSerializer::decode_message_type(dense, args)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, format!("{:?}", err)))
}

fn decode_selected_group_type(
    dense: u16,
    args: &[GameMessageArgumentType],
) -> Result<(GameMessageType, usize), std::io::Error> {
    let mut consumed = 0;
    match dense {
        79 | 80 => {
            let create_new = match args.first() {
                Some(GameMessageArgumentType::Boolean(v)) => {
                    consumed = 1;
                    *v
                }
                _ => true,
            };
            let mut ids = Vec::new();
            for arg in args.iter().skip(consumed) {
                match arg {
                    GameMessageArgumentType::ObjectID(id) => {
                        ids.push(*id);
                        consumed += 1;
                    }
                    _ => break,
                }
            }
            if dense == 79 {
                Ok((
                    GameMessageType::CreateSelectedGroup(create_new, ids),
                    consumed,
                ))
            } else {
                Ok((
                    GameMessageType::CreateSelectedGroupNoSound(create_new, ids),
                    consumed,
                ))
            }
        }
        81 => {
            let team = match args.first() {
                Some(GameMessageArgumentType::TeamID(v)) => {
                    consumed = 1;
                    *v
                }
                Some(GameMessageArgumentType::Integer(v)) => {
                    consumed = 1;
                    *v as u32
                }
                _ => 0,
            };
            Ok((GameMessageType::DestroySelectedGroup(team), consumed))
        }
        82 => {
            let mut ids = Vec::new();
            for arg in args {
                match arg {
                    GameMessageArgumentType::ObjectID(id) => {
                        ids.push(*id);
                        consumed += 1;
                    }
                    _ => break,
                }
            }
            Ok((GameMessageType::RemoveFromSelectedGroup(ids), consumed))
        }
        83 => {
            let team = match args.first() {
                Some(GameMessageArgumentType::TeamID(v)) => {
                    consumed = 1;
                    *v
                }
                Some(GameMessageArgumentType::Integer(v)) => {
                    consumed = 1;
                    *v as u32
                }
                _ => 0,
            };
            Ok((GameMessageType::SelectedGroupCommand(team), consumed))
        }
        _ => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("Unhandled selected-group replay type {}", dense),
        )),
    }
}

/// C++ `LookAtXlat.cpp:463-469` / `GameLogicDispatch.cpp:1810-1820`:
/// loc, angle, pitch, zoom, MouseCursor int, ICoord2D pixel.
fn decode_set_replay_camera(args: &[GameMessageArgumentType]) -> (GameMessageType, usize) {
    let loc = args
        .iter()
        .find_map(|arg| match arg {
            GameMessageArgumentType::Location(coord) => Some(coord.clone()),
            _ => None,
        })
        .unwrap_or(Coord3D {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        });
    let reals: Vec<f32> = args
        .iter()
        .filter_map(|arg| match arg {
            GameMessageArgumentType::Real(value) => Some(*value),
            _ => None,
        })
        .collect();
    let angle = reals.first().copied().unwrap_or(0.0);
    let zoom = reals
        .get(2)
        .copied()
        .or_else(|| reals.get(1).copied())
        .unwrap_or(0.0);
    // Consume 0 so loc/angle/pitch/zoom/cursor/pixel stay on the message.
    (GameMessageType::SetReplayCamera(loc, angle, zoom), 0)
}

pub(super) fn set_replay_camera_file_args(
    msg: &GameMessage,
    coord: &Coord3D,
    type_angle: f32,
    type_zoom: f32,
) -> Vec<GameMessageArgumentType> {
    let extras: Vec<GameMessageArgumentType> = msg
        .get_arguments()
        .iter()
        .map(|arg| arg.data.clone())
        .collect();
    let loc = extras
        .iter()
        .find_map(|arg| match arg {
            GameMessageArgumentType::Location(value) => Some(value.clone()),
            _ => None,
        })
        .unwrap_or_else(|| coord.clone());
    let reals: Vec<f32> = extras
        .iter()
        .filter_map(|arg| match arg {
            GameMessageArgumentType::Real(value) => Some(*value),
            _ => None,
        })
        .collect();
    let angle = reals.first().copied().unwrap_or(type_angle);
    let pitch = reals.get(1).copied().unwrap_or(0.0);
    let zoom = reals.get(2).copied().unwrap_or(type_zoom);
    let cursor = extras
        .iter()
        .find_map(|arg| match arg {
            GameMessageArgumentType::Integer(value) => Some(*value),
            _ => None,
        })
        .unwrap_or(0);
    let pixel = extras
        .iter()
        .find_map(|arg| match arg {
            GameMessageArgumentType::Pixel(value) => Some(value.clone()),
            _ => None,
        })
        .unwrap_or(ICoord2D { x: 0, y: 0 });
    vec![
        GameMessageArgumentType::Location(loc),
        GameMessageArgumentType::Real(angle),
        GameMessageArgumentType::Real(pitch),
        GameMessageArgumentType::Real(zoom),
        GameMessageArgumentType::Integer(cursor),
        GameMessageArgumentType::Pixel(pixel),
    ]
}

pub(super) fn keep_command_during_playback(msg: &GameMessage) -> bool {
    let ty = msg.get_type();
    !matches!(ty, GameMessageType::ReplayProductionV1)
        && !(is_network_command_message(ty) && !matches!(ty, GameMessageType::LogicCRC(_)))
}

pub(super) fn write_fixed_width_time_t(file: &mut File, value: u64) -> Result<(), std::io::Error> {
    file.write_all(&(value as u32).to_le_bytes())
}

pub(super) fn read_fixed_width_time_t<R: Read>(file: &mut R) -> Result<u64, std::io::Error> {
    let mut raw = [0u8; 4];
    file.read_exact(&mut raw)?;
    Ok(u32::from_le_bytes(raw) as u64)
}

fn encode_system_time_from_local(now: chrono::DateTime<Local>) -> [u8; REPLAY_SYSTEM_TIME_BYTES] {
    let fields = [
        now.year() as u16,
        now.month() as u16,
        now.weekday().num_days_from_sunday() as u16,
        now.day() as u16,
        now.hour() as u16,
        now.minute() as u16,
        now.second() as u16,
        now.timestamp_subsec_millis() as u16,
    ];

    let mut bytes = [0u8; REPLAY_SYSTEM_TIME_BYTES];
    for (index, field) in fields.iter().enumerate() {
        let offset = index * 2;
        bytes[offset..offset + 2].copy_from_slice(&field.to_le_bytes());
    }
    bytes
}

fn system_time_from_replay_bytes(bytes: [u8; REPLAY_SYSTEM_TIME_BYTES]) -> SystemTime {
    let year = u16::from_le_bytes([bytes[0], bytes[1]]) as i32;
    let month = u16::from_le_bytes([bytes[2], bytes[3]]) as u32;
    let day = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
    let hour = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
    let minute = u16::from_le_bytes([bytes[10], bytes[11]]) as u32;
    let second = u16::from_le_bytes([bytes[12], bytes[13]]) as u32;
    let milliseconds = u16::from_le_bytes([bytes[14], bytes[15]]) as u32;

    let Some(local_time) = Local
        .with_ymd_and_hms(year, month, day, hour, minute, second)
        .earliest()
    else {
        return UNIX_EPOCH;
    };

    let utc_time = (local_time + chrono::Duration::milliseconds(milliseconds as i64))
        .with_timezone(&chrono::Utc);
    let seconds = utc_time.timestamp();
    let nanos = utc_time.timestamp_subsec_nanos();

    if seconds >= 0 {
        UNIX_EPOCH + std::time::Duration::new(seconds as u64, nanos)
    } else {
        UNIX_EPOCH - std::time::Duration::new((-seconds) as u64, nanos)
    }
}

pub(super) fn read_system_time_from_file<R: Read>(
    file: &mut R,
) -> Result<SystemTime, std::io::Error> {
    let mut buf = [0u8; REPLAY_SYSTEM_TIME_BYTES];
    file.read_exact(&mut buf)?;
    Ok(system_time_from_replay_bytes(buf))
}

pub(super) fn write_system_time_to_file(
    file: &mut File,
    local_time: chrono::DateTime<Local>,
) -> Result<(), std::io::Error> {
    file.write_all(&encode_system_time_from_local(local_time))
}

impl Recorder {
    pub(super) fn write_argument<W: Write>(
        writer: &mut W,
        arg: &GameMessageArgumentType,
    ) -> Result<(), std::io::Error> {
        match arg {
            GameMessageArgumentType::Integer(v) => writer.write_all(&v.to_le_bytes())?,
            GameMessageArgumentType::Real(v) => writer.write_all(&v.to_le_bytes())?,
            GameMessageArgumentType::Boolean(v) => writer.write_all(&[*v as u8])?,
            GameMessageArgumentType::ObjectID(v) => writer.write_all(&v.to_le_bytes())?,
            GameMessageArgumentType::DrawableID(v) => writer.write_all(&v.to_le_bytes())?,
            GameMessageArgumentType::TeamID(v) => writer.write_all(&v.to_le_bytes())?,
            GameMessageArgumentType::SquadID(v) => writer.write_all(&v.to_le_bytes())?,
            GameMessageArgumentType::Location(v) => {
                writer.write_all(&v.x.to_le_bytes())?;
                writer.write_all(&v.y.to_le_bytes())?;
                writer.write_all(&v.z.to_le_bytes())?;
            }
            GameMessageArgumentType::Pixel(v) => {
                writer.write_all(&v.x.to_le_bytes())?;
                writer.write_all(&v.y.to_le_bytes())?;
            }
            GameMessageArgumentType::PixelRegion(v) => {
                // C++ IRegion2D is { ICoord2D lo, hi } (BaseType.h).
                let hi_x = v.x.saturating_add(v.width);
                let hi_y = v.y.saturating_add(v.height);
                writer.write_all(&v.x.to_le_bytes())?;
                writer.write_all(&v.y.to_le_bytes())?;
                writer.write_all(&hi_x.to_le_bytes())?;
                writer.write_all(&hi_y.to_le_bytes())?;
            }
            GameMessageArgumentType::Timestamp(v) => writer.write_all(&v.to_le_bytes())?,
            GameMessageArgumentType::WideChar(v) => {
                let raw = (*v as u32).min(u16::MAX as u32) as u16;
                writer.write_all(&raw.to_le_bytes())?;
            }
            GameMessageArgumentType::String(_) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "String arguments are not supported in replay stream",
                ));
            }
        }

        Ok(())
    }

    pub(super) fn read_argument<R: Read>(
        reader: &mut R,
        data_type: GameMessageArgumentDataType,
    ) -> Result<GameMessageArgumentType, std::io::Error> {
        let arg = match data_type {
            GameMessageArgumentDataType::Integer => {
                let mut buf = [0u8; 4];
                reader.read_exact(&mut buf)?;
                GameMessageArgumentType::Integer(i32::from_le_bytes(buf))
            }
            GameMessageArgumentDataType::Real => {
                let mut buf = [0u8; 4];
                reader.read_exact(&mut buf)?;
                GameMessageArgumentType::Real(f32::from_le_bytes(buf))
            }
            GameMessageArgumentDataType::Boolean => {
                let mut buf = [0u8; 1];
                reader.read_exact(&mut buf)?;
                GameMessageArgumentType::Boolean(buf[0] != 0)
            }
            GameMessageArgumentDataType::ObjectID => {
                let mut buf = [0u8; 4];
                reader.read_exact(&mut buf)?;
                GameMessageArgumentType::ObjectID(u32::from_le_bytes(buf))
            }
            GameMessageArgumentDataType::DrawableID => {
                let mut buf = [0u8; 4];
                reader.read_exact(&mut buf)?;
                GameMessageArgumentType::DrawableID(u32::from_le_bytes(buf))
            }
            GameMessageArgumentDataType::TeamID => {
                let mut buf = [0u8; 4];
                reader.read_exact(&mut buf)?;
                GameMessageArgumentType::TeamID(u32::from_le_bytes(buf))
            }
            GameMessageArgumentDataType::Location => {
                let mut bx = [0u8; 4];
                let mut by = [0u8; 4];
                let mut bz = [0u8; 4];
                reader.read_exact(&mut bx)?;
                reader.read_exact(&mut by)?;
                reader.read_exact(&mut bz)?;
                GameMessageArgumentType::Location(
                    crate::common::message_stream::game_message::Coord3D {
                        x: f32::from_le_bytes(bx),
                        y: f32::from_le_bytes(by),
                        z: f32::from_le_bytes(bz),
                    },
                )
            }
            GameMessageArgumentDataType::Pixel => {
                let mut bx = [0u8; 4];
                let mut by = [0u8; 4];
                reader.read_exact(&mut bx)?;
                reader.read_exact(&mut by)?;
                GameMessageArgumentType::Pixel(
                    crate::common::message_stream::game_message::ICoord2D {
                        x: i32::from_le_bytes(bx),
                        y: i32::from_le_bytes(by),
                    },
                )
            }
            GameMessageArgumentDataType::PixelRegion => {
                let mut b0 = [0u8; 4];
                let mut b1 = [0u8; 4];
                let mut b2 = [0u8; 4];
                let mut b3 = [0u8; 4];
                reader.read_exact(&mut b0)?;
                reader.read_exact(&mut b1)?;
                reader.read_exact(&mut b2)?;
                reader.read_exact(&mut b3)?;
                GameMessageArgumentType::PixelRegion(
                    crate::common::message_stream::game_message::IRegion2D {
                        x: i32::from_le_bytes(b0),
                        y: i32::from_le_bytes(b1),
                        width: i32::from_le_bytes(b2).saturating_sub(i32::from_le_bytes(b0)),
                        height: i32::from_le_bytes(b3).saturating_sub(i32::from_le_bytes(b1)),
                    },
                )
            }
            GameMessageArgumentDataType::Timestamp => {
                let mut buf = [0u8; 4];
                reader.read_exact(&mut buf)?;
                GameMessageArgumentType::Timestamp(u32::from_le_bytes(buf))
            }
            GameMessageArgumentDataType::WideChar => {
                let mut buf = [0u8; 2];
                reader.read_exact(&mut buf)?;
                let val = u16::from_le_bytes(buf) as u32;
                let ch = std::char::from_u32(val).unwrap_or('\u{FFFD}');
                GameMessageArgumentType::WideChar(ch)
            }
            GameMessageArgumentDataType::String | GameMessageArgumentDataType::Unknown => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "Invalid argument type in replay stream",
                ));
            }
        };

        Ok(arg)
    }

    pub(super) fn append_argument_to_message(
        &self,
        msg: &mut GameMessage,
        arg: GameMessageArgumentType,
    ) {
        match arg {
            GameMessageArgumentType::Integer(v) => msg.append_integer_argument(v),
            GameMessageArgumentType::Real(v) => msg.append_real_argument(v),
            GameMessageArgumentType::Boolean(v) => msg.append_boolean_argument(v),
            GameMessageArgumentType::ObjectID(v) => msg.append_object_id_argument(v),
            GameMessageArgumentType::DrawableID(v) => msg.append_drawable_id_argument(v),
            GameMessageArgumentType::TeamID(v) => msg.append_team_id_argument(v),
            GameMessageArgumentType::SquadID(v) => msg.append_team_id_argument(v),
            GameMessageArgumentType::Location(v) => msg.append_location_argument(v),
            GameMessageArgumentType::Pixel(v) => msg.append_pixel_argument(v),
            GameMessageArgumentType::PixelRegion(v) => msg.append_pixel_region_argument(v),
            GameMessageArgumentType::Timestamp(v) => msg.append_timestamp_argument(v),
            GameMessageArgumentType::WideChar(v) => msg.append_wide_char_argument(v),
            GameMessageArgumentType::String(v) => msg.append_string_argument(v),
        }
    }

    // Helper methods for string I/O
    pub(super) fn arg_data_type_to_u8(
        data_type: GameMessageArgumentDataType,
    ) -> Result<u8, std::io::Error> {
        let value = match data_type {
            GameMessageArgumentDataType::Integer => 0,
            GameMessageArgumentDataType::Real => 1,
            GameMessageArgumentDataType::Boolean => 2,
            GameMessageArgumentDataType::ObjectID => 3,
            GameMessageArgumentDataType::DrawableID => 4,
            GameMessageArgumentDataType::TeamID => 5,
            GameMessageArgumentDataType::Location => 6,
            GameMessageArgumentDataType::Pixel => 7,
            GameMessageArgumentDataType::PixelRegion => 8,
            GameMessageArgumentDataType::Timestamp => 9,
            GameMessageArgumentDataType::WideChar => 10,
            GameMessageArgumentDataType::String | GameMessageArgumentDataType::Unknown => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "Invalid argument type for replay stream",
                ));
            }
        };

        Ok(value)
    }

    pub(super) fn write_unicode_string<W: Write>(
        &self,
        writer: &mut W,
        s: &str,
    ) -> Result<(), std::io::Error> {
        // Write UTF-16 encoded string with null terminator
        for ch in s.encode_utf16().chain(std::iter::once(0)) {
            writer.write_all(&ch.to_le_bytes())?;
        }
        Ok(())
    }

    pub(super) fn write_ascii_string<W: Write>(
        &self,
        writer: &mut W,
        s: &str,
    ) -> Result<(), std::io::Error> {
        // C++ GameInfo.cpp:931 writes player names via WideCharStringToMultiByte
        // (Windows ANSI / CP1252) so replays round-trip with the retail binary.
        if s.is_ascii() {
            writer.write_all(s.as_bytes())?;
        } else if let Some(encoded) = encode_cp1252(s) {
            writer.write_all(&encoded)?;
        } else {
            writer.write_all(s.as_bytes())?;
        }
        writer.write_all(&[0])?; // null terminator
        Ok(())
    }

    pub(super) fn read_unicode_string<R: Read>(reader: &mut R) -> Result<String, std::io::Error> {
        let mut buf = [0u8; 2];
        let mut chars = Vec::new();

        loop {
            reader.read_exact(&mut buf)?;
            if buf == [0, 0] {
                break;
            }
            let ch = u16::from_le_bytes(buf);
            chars.push(ch);
        }

        String::from_utf16(&chars)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }

    pub(super) fn read_ascii_string<R: Read>(reader: &mut R) -> Result<String, std::io::Error> {
        // C++ Recorder.cpp:1171-1194: copies raw bytes until NUL with no UTF-8
        // validation (Windows ANSI code page). Accept valid UTF-8 directly and
        // decode non-UTF-8 legacy single-byte strings via Windows-1252.
        let mut bytes = Vec::new();
        let mut buf = [0u8; 1];

        loop {
            reader.read_exact(&mut buf)?;
            if buf[0] == 0 {
                break;
            }
            bytes.push(buf[0]);
        }

        Ok(match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(err) => decode_cp1252(&err.into_bytes()),
        })
    }
}

/// Windows-1252 mapping for bytes `0x80..=0x9F` (unmapped slots keep their byte value).
const CP1252_HIGH_CONTROL: [char; 32] = [
    '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}', '\u{017D}', '\u{008F}',
    '\u{0090}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
];

fn decode_cp1252(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if (0x80..=0x9F).contains(&b) {
            out.push(CP1252_HIGH_CONTROL[(b - 0x80) as usize]);
        } else {
            out.push(b as char);
        }
    }
    out
}

fn encode_cp1252(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len());
    for ch in text.chars() {
        let code = ch as u32;
        if code <= 0x7F || (0xA0..=0xFF).contains(&code) {
            out.push(code as u8);
        } else if let Some(offset) = CP1252_HIGH_CONTROL.iter().position(|&c| c == ch) {
            out.push(0x80 + offset as u8);
        } else {
            return None;
        }
    }
    Some(out)
}

pub(super) fn arg_data_type_from_u8(
    value: u8,
) -> Result<GameMessageArgumentDataType, std::io::Error> {
    match value {
        0 => Ok(GameMessageArgumentDataType::Integer),
        1 => Ok(GameMessageArgumentDataType::Real),
        2 => Ok(GameMessageArgumentDataType::Boolean),
        3 => Ok(GameMessageArgumentDataType::ObjectID),
        4 => Ok(GameMessageArgumentDataType::DrawableID),
        5 => Ok(GameMessageArgumentDataType::TeamID),
        6 => Ok(GameMessageArgumentDataType::Location),
        7 => Ok(GameMessageArgumentDataType::Pixel),
        8 => Ok(GameMessageArgumentDataType::PixelRegion),
        9 => Ok(GameMessageArgumentDataType::Timestamp),
        10 => Ok(GameMessageArgumentDataType::WideChar),
        _ => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Invalid argument type code",
        )),
    }
}
