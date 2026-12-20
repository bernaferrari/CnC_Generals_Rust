// C++ ScriptEngine::init, in action enum ordinal order.
use super::{Definition, ParameterType};

mod camera_and_media;
mod player_and_skirmish;
mod scripting_map_and_ui;
mod team;
mod unit_and_combat;

const ACTION_COUNT: usize = super::ScriptActionType::NumItems as usize;

pub(super) const DEFINITIONS: [Definition; ACTION_COUNT] = {
    let groups: [&[(usize, Definition)]; 5] = [
        team::DEFINITIONS,
        unit_and_combat::DEFINITIONS,
        camera_and_media::DEFINITIONS,
        player_and_skirmish::DEFINITIONS,
        scripting_map_and_ui::DEFINITIONS,
    ];
    let mut definitions = [const { Definition::new("", &[], &[]) }; ACTION_COUNT];
    let mut filled = [false; ACTION_COUNT];

    let mut group_index = 0;
    while group_index < groups.len() {
        let group = groups[group_index];
        let mut entry_index = 0;
        while entry_index < group.len() {
            let entry = &group[entry_index];
            let ordinal = entry.0;
            let definition = &entry.1;
            assert!(ordinal < ACTION_COUNT, "action ordinal out of range");
            assert!(!filled[ordinal], "duplicate action ordinal");
            definitions[ordinal] = Definition::new(
                definition.ui_name,
                definition.parameters,
                definition.ui_strings,
            );
            filled[ordinal] = true;
            entry_index += 1;
        }
        group_index += 1;
    }

    let mut ordinal = 0;
    while ordinal < ACTION_COUNT {
        assert!(filled[ordinal], "missing action ordinal");
        ordinal += 1;
    }

    definitions
};
