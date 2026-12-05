//! Saved start metadata for the receiving session.
use super::WorldSnapshot;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use crate::skirmish_config::saved_admission::SavedSkirmishAdmission;
use game_engine::common::ini::ini_multiplayer::MultiplayerSettings;
use game_engine::common::rts::player_template::PlayerTemplateStore;
use game_engine::common::system::skirmish_game_info::SkirmishGameInfo;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum InitialAdmissionRecord {
    Native(SavedSkirmishAdmission),
    Original(SkirmishGameInfo),
}

impl InitialAdmissionRecord {
    pub(super) fn validate(&self) -> SaveLoadResult<()> {
        match self {
            Self::Native(value) => value.validate().map_err(SaveLoadError::Corrupted),
            Self::Original(value) => value.validate().map_err(SaveLoadError::Corrupted),
        }
    }
}

fn admission_record(world: &WorldSnapshot) -> SaveLoadResult<Option<&InitialAdmissionRecord>> {
    let record = world.lifecycle_footers.initial_skirmish.as_deref();
    if let Some(record) = record {
        record.validate()?;
    }
    Ok(record)
}

pub(crate) fn read(world: &WorldSnapshot) -> SaveLoadResult<Option<Box<SavedSkirmishAdmission>>> {
    Ok(match admission_record(world)? {
        Some(InitialAdmissionRecord::Native(value)) => Some(Box::new(value.clone())),
        _ => None,
    })
}

/// Resolves source metadata against the definitions of the receiving session.
pub(crate) fn read_for_restore(
    world: &WorldSnapshot,
    definitions: Option<&PlayerTemplateStore>,
) -> SaveLoadResult<Option<Box<SavedSkirmishAdmission>>> {
    read_for_restore_with_settings(world, definitions, None)
}

pub(crate) fn read_for_restore_with_settings(
    world: &WorldSnapshot,
    definitions: Option<&PlayerTemplateStore>,
    multiplayer: Option<&MultiplayerSettings>,
) -> SaveLoadResult<Option<Box<SavedSkirmishAdmission>>> {
    match admission_record(world)? {
        Some(InitialAdmissionRecord::Native(value)) => Ok(Some(Box::new(value.clone()))),
        Some(InitialAdmissionRecord::Original(source)) => {
            let source = source.clone();
            let admission = match definitions {
                Some(store) => {
                    SavedSkirmishAdmission::from_original_with_settings(source, store, multiplayer)
                }
                None => {
                    game_engine::common::ini::ensure_player_templates_loaded();
                    SavedSkirmishAdmission::from_original_with_settings(
                        source,
                        &game_engine::common::rts::player_template::get_player_template_store(),
                        multiplayer,
                    )
                }
            };
            admission
                .map(|value| Some(Box::new(value)))
                .map_err(SaveLoadError::Corrupted)
        }
        None => Ok(None),
    }
}

pub(crate) fn source(world: &WorldSnapshot) -> SaveLoadResult<Option<SkirmishGameInfo>> {
    Ok(match admission_record(world)? {
        Some(InitialAdmissionRecord::Native(value)) => value.source.clone(),
        Some(InitialAdmissionRecord::Original(value)) => Some(value.clone()),
        None => None,
    })
}

pub(crate) fn append_to_world(
    world: &mut WorldSnapshot,
    admission: &SavedSkirmishAdmission,
) -> SaveLoadResult<()> {
    set_admission(world, InitialAdmissionRecord::Native(admission.clone()))
}

pub(crate) fn append_original_to_world(
    world: &mut WorldSnapshot,
    source: SkirmishGameInfo,
) -> SaveLoadResult<()> {
    set_admission(world, InitialAdmissionRecord::Original(source))
}

fn set_admission(
    world: &mut WorldSnapshot,
    admission: InitialAdmissionRecord,
) -> SaveLoadResult<()> {
    admission.validate()?;
    world.lifecycle_footers.initial_skirmish = Some(Box::new(admission));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_initial_metadata_leaves_the_saved_admission_in_place() {
        let mut world = WorldSnapshot::default();
        let original = SkirmishGameInfo::default();
        append_original_to_world(&mut world, original.clone()).unwrap();
        let mut invalid = original.clone();
        invalid.map_name = "x".repeat(256);
        assert!(append_original_to_world(&mut world, invalid).is_err());
        let mut invalid = original.clone();
        invalid.slots[0].name = "😀".repeat(128);
        assert!(append_original_to_world(&mut world, invalid).is_err());

        let bytes = generals_save::encode(&world).unwrap();
        let decoded = generals_save::decode(&bytes).unwrap();
        assert_eq!(source(&decoded).unwrap(), Some(original));
        assert!(read(&decoded).unwrap().is_none());
    }
}
