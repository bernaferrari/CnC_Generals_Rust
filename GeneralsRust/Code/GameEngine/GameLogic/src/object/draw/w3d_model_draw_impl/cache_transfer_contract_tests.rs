use super::*;

struct CacheContractWrites<'a> {
    cursor: std::io::Cursor<&'a mut Vec<u8>>,
    widths: &'a mut Vec<usize>,
}

impl std::io::Write for CacheContractWrites<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.widths.push(bytes.len());
        std::io::Write::write(&mut self.cursor, bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        std::io::Write::flush(&mut self.cursor)
    }
}

impl std::io::Seek for CacheContractWrites<'_> {
    fn seek(&mut self, position: std::io::SeekFrom) -> std::io::Result<u64> {
        std::io::Seek::seek(&mut self.cursor, position)
    }
}

// These CPU codec controls use an owned cache record. They never invoke
// ModuleFactory::xfer on shared Arcs or claim installed cache restoration.
fn cache_contract_matrix(first: f32) -> Matrix3D {
    Matrix3D::from_cols_array(&[
        first,
        first + 4.0,
        first + 8.0,
        0.0,
        first + 1.0,
        first + 5.0,
        first + 9.0,
        0.0,
        first + 2.0,
        first + 6.0,
        first + 10.0,
        0.0,
        first + 3.0,
        first + 7.0,
        first + 11.0,
        1.0,
    ])
}

fn cache_contract_definition() -> W3DModelDrawModuleData {
    assert_eq!(MAX_TURRETS, 2, "C++ W3DModelDraw.h MAX_TURRETS");
    assert_eq!(WEAPONSLOT_COUNT, 3, "C++ WeaponSlotType slot count");
    let mut data = W3DModelDrawModuleData::new();
    data.module_tag_name_key = 123;
    data.track_file = AsciiString::from("authored-track");
    let mut state = ModelConditionInfo::new();
    state.model_name = AsciiString::from("authored-model");
    state.valid_stuff = 0x0b;
    // Insert out of order: C++ std::map transfers ascending NameKey values.
    state.pristine_bones.insert(
        7,
        PristineBoneInfo {
            bone_index: 9,
            transform: cache_contract_matrix(21.0),
        },
    );
    state.pristine_bones.insert(
        3,
        PristineBoneInfo {
            bone_index: 5,
            transform: cache_contract_matrix(1.0),
        },
    );
    for (angle, pitch) in [(11, 12), (21, 22)] {
        let mut turret = TurretInfo::new();
        turret.turret_angle_bone = angle;
        turret.turret_pitch_bone = pitch;
        state.turrets.push(turret);
    }
    for first in [41.0, 61.0] {
        let mut barrel = WeaponBarrelInfo::new();
        barrel.projectile_offset_mtx = cache_contract_matrix(first);
        state.weapon_barrels[0].push(barrel);
    }
    let mut barrel = WeaponBarrelInfo::new();
    barrel.projectile_offset_mtx = cache_contract_matrix(81.0);
    state.weapon_barrels[2].push(barrel);
    data.condition_states.push(state);
    let mut transition = ModelConditionInfo::new();
    transition.model_name = AsciiString::from("authored-transition");
    transition.valid_stuff = 0x01;
    transition.pristine_bones.insert(
        99,
        PristineBoneInfo {
            bone_index: 711,
            transform: cache_contract_matrix(101.0),
        },
    );
    data.transition_states.push(transition);
    data
}

fn cache_contract_cpp_bytes() -> Vec<u8> {
    // W3DModelDraw.cpp4259-4296 retail payload: version, condition valid
    // byte, sorted pristine bone index + raw 3x4 matrix, two turret pairs,
    // then slot/barrel order matrices. No counts, tags, names or transitions.
    let mut bytes = vec![1, 0x0b];
    for (bone, first) in [(5_i32, 1_u32), (9_i32, 21_u32)] {
        bytes.extend_from_slice(&bone.to_le_bytes());
        for value in first..first + 12 {
            bytes.extend_from_slice(&(value as f32).to_le_bytes());
        }
    }
    for bone in [11_i32, 12, 21, 22] {
        bytes.extend_from_slice(&bone.to_le_bytes());
    }
    for first in [41_u32, 61, 81] {
        for value in first..first + 12 {
            bytes.extend_from_slice(&(value as f32).to_le_bytes());
        }
    }
    bytes
}



