//! ThingTemplate.cpp:1349 selects a weapon row using SparseMatchFinder.
//! Exercise the public selector including its fixed, table and sparse paths.
use generals_sim::weapon::{BoundWeaponSets, WeaponRow, WeaponRowIdentity};
use std::io::Write;
use std::process::{Command, Stdio};

fn row(masks: &[u32]) -> WeaponRow {
    WeaponRow::new(
        [None, None, None],
        false,
        masks.to_vec(),
        None,
        [None, None, None],
    )
}

#[test]
#[ignore = "requires the original headers, Python and a C++17 compiler"]
fn weapon_row_identity_matches_original_for_all_seventeen_condition_bits() {
    const QUERIES: usize = 1 << 17;
    let catalogs: &[&[&[u32]]] = &[
        &[&[]],
        &[&[], &[8]],
        &[&[0], &[0]],
        &[&[1], &[2], &[2, 4], &[7], &[8], &[0]],
        &[&[1 << 9], &[1 << 15], &[3 << 9], &[1 << 12]],
        &[&[1 << 16], &[1], &[9, 10], &[1 << 8], &[1 << 16 | 8], &[0]],
    ];
    let mut child = Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../Main/scripts/run_cpp_weapon_rows.py"
        ))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for rows in catalogs {
        write!(input, "{}", rows.len()).unwrap();
        for alternatives in *rows {
            write!(input, " {}", alternatives.len()).unwrap();
            for mask in *alternatives {
                write!(input, " {mask}").unwrap();
            }
        }
        writeln!(input).unwrap();
    }
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout.len(), catalogs.len() * QUERIES);
    for (rows, expected) in catalogs.iter().zip(output.stdout.chunks_exact(QUERIES)) {
        let sets =
            BoundWeaponSets::receiving(row(&[]), None, rows.iter().map(|m| row(m)).collect());
        for (query, &index) in expected.iter().enumerate() {
            let identity = match index {
                0 => WeaponRowIdentity::Base,
                n => WeaponRowIdentity::Conditional(usize::from(n - 1)),
            };
            assert_eq!(
                sets.select(query as u32).0,
                identity,
                "rows={rows:?}, query={query:#x}"
            );
        }
    }
}
