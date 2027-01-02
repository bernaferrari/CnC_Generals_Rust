//! FILE: ini_fx_list.rs
//! Author: Steven Johnson, December 2001 (Converted to Rust)
//! Desc: FX List parsing - audio/visual effect collections
//!
//! Matches C++ FXList.h and FXList.cpp

use crate::common::owned_lock::{OwnedReadGuard, OwnedWriteGuard};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock, RwLockReadGuard, RwLockWriteGuard};

use crate::common::ascii_string::AsciiString;
use crate::common::common_services::CommonServices;
use crate::common::ini::ini::{INI, INIError, INILoadType, INIResult};

pub use generals_fx::{
    CameraShakeType, Distribution, FXListError, FXListResult, FxCatalog,
    FxRandomVariable, ParticleSystemEffect, ScorchType,
};
pub type FXNugget = generals_fx::FXNugget<AsciiString>;

struct EngineFxValues;
impl generals_fx::FxValueParser for EngineFxValues {
    fn velocity(&self, value: &str) -> FXListResult<f32> {
        INI::parse_velocity_real(value)
            .map_err(|_| FXListError::ParseError("invalid velocity".into()))
    }
    fn percent(&self, value: &str) -> FXListResult<f32> {
        INI::parse_percent_to_real(value)
            .map_err(|_| FXListError::ParseError("invalid percent".into()))
    }
    fn duration(&self, value: &str) -> FXListResult<u32> {
        INI::parse_duration_unsigned_int(value)
            .map_err(|_| FXListError::ParseError("invalid duration".into()))
    }
}
fn ini_fx_list_cell() -> std::sync::Arc<parking_lot::RwLock<FXListStore>> {
    std::sync::Arc::clone(&crate::common::common_services::common_services().ini.fx_list)
}

pub fn get_fx_list_store() -> OwnedReadGuard<FXListStore> {
    let cell = ini_fx_list_cell();
    cell.read_arc()
}

pub fn get_fx_list_store_mut() -> OwnedWriteGuard<FXListStore> {
    let cell = ini_fx_list_cell();
    cell.write_arc()
}

/// One nugget, with the engine's unit conversions.
pub fn parse_fx_nugget_definition(
    kind: &str,
    properties: &HashMap<String, String>,
) -> FXListResult<FXNugget> {
    generals_fx::parse_fx_nugget_definition(&EngineFxValues, kind, properties)
}

/// FX List - collection of effects
/// Matches C++ FXList from FXList.h lines 99-162
#[derive(Debug, Clone)]
pub struct FXList {
    pub name: AsciiString,
    pub nuggets: Vec<FXNugget>,
}

impl FXList {
    pub fn new(name: AsciiString) -> Self {
        Self {
            name,
            nuggets: Vec::new(),
        }
    }

    pub fn add_nugget(&mut self, nugget: FXNugget) {
        self.nuggets.push(nugget);
    }
}

/// Every effect list a session knows, by exact name (C++ `FXListStore`).
#[derive(Clone, Default)]
pub struct FXListStore {
    fx_lists: FxCatalog<Arc<FXList>, AsciiString>,
}

impl FXListStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_fx_list(&mut self, fx_list: FXList) {
        self.fx_lists.insert(fx_list.name.clone(), Arc::new(fx_list));
    }

    /// The list is shared, so an effect may outlive the lock on its store.
    pub fn find_fx_list(&self, name: &str) -> Option<&Arc<FXList>> {
        self.fx_lists.find(name)
    }

    /// Sounds the list plays itself, in authored order.
    pub fn sound_names(&self, name: &str) -> Vec<String> {
        self.find_fx_list(name).map_or_else(Vec::new, |list| {
            list.nuggets
                .iter()
                .filter_map(|nugget| match nugget {
                    FXNugget::Sound { name } => Some(name.as_str().to_string()),
                    _ => None,
                })
                .collect()
        })
    }

    /// Add every `FXList` block of a mixed INI source, replacing lists of the same name.
    /// A parse failure leaves this store unchanged.
    pub fn apply_source(&mut self, source: &str) -> INIResult<usize> {
        let lists = INI::new().with_inline_source(source, |ini| {
            let mut lists = Vec::new();
            loop {
                ini.read_line()?;
                if ini.is_eof() {
                    return Ok(lists);
                }
                let tokens = ini.get_line_tokens();
                let starts_list = tokens
                    .first()
                    .is_some_and(|key| key.eq_ignore_ascii_case("FXList"))
                    && tokens.get(1) != Some(&"=");
                if starts_list {
                    lists.push(parse_fx_list(ini)?);
                } else if !tokens.is_empty() {
                    ini.skip_current_definition()?;
                }
            }
        })?;
        let count = lists.len();
        for list in lists {
            self.add_fx_list(list);
        }
        Ok(count)
    }
}

/// C++ `INI::parseFXListDefinition`: the block whose header line was just read.
fn parse_fx_list(ini: &mut INI) -> INIResult<FXList> {
    let name = ini
        .get_line_tokens()
        .into_iter()
        .skip(1)
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)?
        .into();
    let mut list = FXList::new(name);
    loop {
        ini.read_line()?;
        if ini.is_eof() {
            return Err(INIError::EndOfFile);
        }
        let Some(kind) = ini.get_line_tokens().first().map(|kind| kind.to_string()) else {
            continue;
        };
        if kind.eq_ignore_ascii_case("End") {
            return Ok(list);
        }
        let mut fields = HashMap::new();
        loop {
            let Some((key, values)) = ini.read_block_field()? else {
                continue;
            };
            if key.eq_ignore_ascii_case("End") {
                break;
            }
            // C++ applies repeated fields in input order: last value wins.
            fields.insert(key.to_ascii_uppercase(), values.join(" "));
        }
        list.add_nugget(parse_fx_nugget_definition(&kind, &fields).map_err(|error| {
            log::warn!(
                "FXList '{}' nugget '{kind}' failed near line {}: {error}",
                list.name,
                ini.get_line_num(),
            );
            INIError::InvalidData
        })?);
    }
}

/// Load the game's effect lists into the store of the current engine.
pub fn load_fx_lists() -> INIResult<()> {
    for path in ["Data/INI/Default/FXList.ini", "Data/INI/FXList.ini"] {
        INI::new().load(path, INILoadType::Overwrite)?;
    }
    Ok(())
}

/// `FXList` entry of the INI block table.
pub fn parse_fx_list_block(ini: &mut INI) -> INIResult<()> {
    let list = parse_fx_list(ini)?;
    get_fx_list_store_mut().add_fx_list(list);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fx_list_creation() {
        let fx_list = FXList::new(AsciiString::from("TestFX"));
        assert_eq!(fx_list.name.to_str(), "TestFX");
        assert_eq!(fx_list.nuggets.len(), 0);
    }

    #[test]
    fn test_fx_nugget_addition() {
        let mut fx_list = FXList::new(AsciiString::from("TestFX"));
        fx_list.add_nugget(FXNugget::Sound {
            name: AsciiString::from("explosion"),
        });
        assert_eq!(fx_list.nuggets.len(), 1);
    }

    #[test]
    fn test_parse_all_nugget_types() {
        let mut fx_list = FXList::new("AllTypesFX".into());
        for (kind, field, value) in [
            ("Sound", "Name", "BoomSound"),
            ("Tracer", "TracerName", "GenericTracer"),
            ("RayEffect", "Name", "RayTemplate"),
            ("LightPulse", "Radius", "0"),
            ("ViewShake", "Type", "STRONG"),
            ("TerrainScorch", "Type", "RANDOM"),
            ("ParticleSystem", "Name", "ExplosionPS"),
            ("FXListAtBonePos", "FX", "BoneFX"),
        ] {
            let properties = HashMap::from([(field.into(), value.into())]);
            fx_list.add_nugget(parse_fx_nugget_definition(kind, &properties).unwrap());
        }
        assert_eq!(fx_list.nuggets.len(), 8);

        assert!(
            matches!(&fx_list.nuggets[0], FXNugget::Sound { name } if name.to_str() == "BoomSound")
        );
        assert!(matches!(&fx_list.nuggets[1], FXNugget::Tracer { .. }));
        assert!(matches!(&fx_list.nuggets[2], FXNugget::RayEffect { .. }));
        assert!(matches!(&fx_list.nuggets[3], FXNugget::LightPulse { .. }));
        assert!(matches!(
            &fx_list.nuggets[4],
            FXNugget::ViewShake {
                shake_type: CameraShakeType::Strong
            }
        ));
        assert!(matches!(
            &fx_list.nuggets[5],
            FXNugget::TerrainScorch {
                scorch_type: ScorchType::Random,
                ..
            }
        ));
        assert!(matches!(
            &fx_list.nuggets[6],
            FXNugget::ParticleSystem(_)
        ));
        assert!(matches!(
            &fx_list.nuggets[7],
            FXNugget::FXListAtBonePos { .. }
        ));
    }

}
