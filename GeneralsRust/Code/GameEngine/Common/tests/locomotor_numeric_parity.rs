//! Public locomotor loader arithmetic, bounded to Common's nine converted fields.
//! Original callback outputs: fixtures/ini_numeric_original.txt. Field/type proof:
//! oracles/generate_locomotor_numeric.py. Raw fields and existing defaults are
//! compatibility controls, not claims of complete original locomotor parity.

use game_engine::common::ini::ini::INI;
use game_engine::common::ini::ini_locomotor::{LocomotorTemplate, parse_locomotor_template_definition};
use game_engine::common::common_services::CommonServices;
use std::sync::Arc;
use std::collections::HashMap;

const ORIGINAL: &str = include_str!("fixtures/ini_numeric_original.txt");
const FIELDS: [(&str, usize, fn(&LocomotorTemplate) -> f32); 9] = [
    ("Speed", 4, |t| t.max_speed),
    ("SpeedDamaged", 4, |t| t.max_speed_damaged),
    ("TurnRate", 3, |t| t.max_turn_rate),
    ("TurnRateDamaged", 3, |t| t.max_turn_rate_damaged),
    ("Acceleration", 5, |t| t.acceleration),
    ("AccelerationDamaged", 5, |t| t.acceleration_damaged),
    ("Lift", 5, |t| t.lift),
    ("LiftDamaged", 5, |t| t.lift_damaged),
    ("Braking", 5, |t| t.braking),
];

#[test]
fn conversion_changes_do_not_expand_the_existing_token_grammar() {
    for (field, _, _) in FIELDS {
        for token in ["", "x", "1f", "1%", "1s", "1ms", "1junk", " 1", "1 ", "1e"] {
            let properties = HashMap::from([(field.to_owned(), token.to_owned())]);
            assert!(
                parse_locomotor_template_definition("NumericInvalid", &properties).is_err(),
                "{field}={token}"
            );
        }
    }
    let properties = HashMap::from([("UnknownNumericField".to_owned(), "1".to_owned())]);
    assert!(parse_locomotor_template_definition("NumericUnknown", &properties).is_err());
}

#[test]
fn original_corpus_detects_division_and_reassociated_factor_mutants() {
    let mutants: [(usize, fn(f32) -> f32); 6] = [
        (4, |v| v / 30.0),
        (5, |v| v / 900.0),
        (5, |v| (v * (1.0_f32 / 30.0)) * (1.0_f32 / 30.0)),
        (3, |v| v * std::f32::consts::PI / (180.0 * 30.0)),
        (3, |v| v * (std::f32::consts::PI / 180.0) * (1.0_f32 / 30.0)),
        (3, |v| v * ((1.0_f32 / 30.0) * std::f32::consts::PI) / 180.0),
    ];
    for (index, (column, mutant)) in mutants.iter().enumerate() {
        let mismatches = ORIGINAL
            .lines()
            .filter(|row| !row.starts_with('#'))
            .filter(|row| {
                let row: Vec<_> = row.split_whitespace().collect();
                mutant(row[0].parse().unwrap()).to_bits()
                    != u32::from_str_radix(row[*column], 16).unwrap()
            })
            .count();
        assert!(
            mismatches > 0,
            "factor-order mutant {index} escaped the corpus"
        );
    }
}
