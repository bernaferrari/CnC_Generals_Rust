//! Locomotor.cpp:295–308,446–459. The original constructor and parseReal
//! callback outputs distinguish an omitted field from either signed zero.
use game_engine::common::common_services::CommonServices;
use game_engine::common::ini::ini::INI;
use game_engine::common::ini::ini_locomotor::{LocomotorStore, LocomotorTemplate};
use std::fmt::Write;
use std::sync::Arc;

const ORIGINAL: &str = include_str!("../fixtures/suspension_original.txt");
const FIELDS: [&str; 5] = [
    "PitchStiffness",
    "RollStiffness",
    "PitchDamping",
    "RollDamping",
    "UniformAxialDamping",
];

// The Common, GameLogic and visual records expose the same five fields but
// have different owners. Read the actual records without a shared conversion.
macro_rules! suspension_bits {
    ($record:expr) => {{
        let t = &$record;
        [
            t.pitch_stiffness,
            t.roll_stiffness,
            t.pitch_damping,
            t.roll_damping,
            t.uniform_axial_damping,
        ]
        .map(f32::to_bits)
    }};
}
pub(super) use suspension_bits;

/// Exercise the whole-file dispatcher and the per-session catalog loader on
/// identical source text. Keep the original catalog for subsequent lookups.
pub fn for_each_loaded(mut check: impl FnMut(&str, &LocomotorStore, &LocomotorTemplate, [u32; 5])) {
    let mut source = String::new();
    let mut cases = Vec::new();
    for row in ORIGINAL.lines() {
        let mut columns = row.split_whitespace();
        let name = columns.next().unwrap();
        writeln!(
            source,
            "Locomotor {name}\n  Surfaces = GROUND\n  Appearance = TREADS\n  Speed = 90"
        )
        .unwrap();
        for field in FIELDS {
            let token = columns.next().unwrap();
            if token != "omitted" {
                writeln!(source, "  {field} = {token}").unwrap();
            }
        }
        source.push_str("End\n");
        let expected =
            std::array::from_fn(|_| u32::from_str_radix(columns.next().unwrap(), 16).unwrap());
        assert_eq!(columns.next(), None, "extra suspension data in {row}");
        cases.push((name, expected));
    }
    assert_eq!(cases.len(), 15, "incomplete C++ suspension corpus");

    let common = Arc::new(CommonServices::new());
    INI::for_common(Arc::clone(&common))
        .with_inline_source(&source, INI::parse_current_file)
        .unwrap();
    let handle = common.ini.locomotor_handle();
    let definitions = handle.read();
    let mut owned = LocomotorStore::new_owned();
    assert_eq!(owned.apply_source(&source).unwrap(), cases.len());
    for (loader, store) in [("file", &*definitions), ("catalog", &owned)] {
        for &(name, expected) in &cases {
            let template = store
                .find_template(name)
                .unwrap_or_else(|| panic!("{loader} omitted {name}"));
            check(loader, store, template, expected);
        }
    }
}

#[test]
fn common_loaders_preserve_original_suspension_bits() {
    for_each_loaded(|loader, _, template, expected| {
        assert_eq!(
            self::suspension_bits!(template),
            expected,
            "{loader} {}",
            template.name
        );
    });
}
