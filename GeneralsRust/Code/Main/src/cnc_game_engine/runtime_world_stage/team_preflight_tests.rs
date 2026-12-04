use super::*;

#[test]
fn native_team_preflight_accepts_semantically_empty_guard_receipts() {
    let receipts = [(0, 0), (0, 0)];
    assert_eq!(receipts.len(), 2);
    assert!(validate_native_team_effects(receipts).is_ok());
}

#[test]
fn native_team_preflight_rejects_create_payload_without_executing_it() {
    let receipts = vec![(1, 0)];
    let error = validate_native_team_effects(receipts).unwrap_err();
    assert!(error.contains("1 create, 0 generic"));
}

#[test]
fn native_team_preflight_rejects_foreign_generic_identity_without_evaluation() {
    let receipts = vec![(0, 1)];
    let error = validate_native_team_effects(receipts).unwrap_err();
    assert!(error.contains("0 create, 1 generic"));
}

#[test]
fn native_team_preflight_checks_all_receipts_and_both_payload_kinds() {
    let receipts = [(0, 0), (1, 1), (1, 0)];
    let error = validate_native_team_effects(receipts).unwrap_err();
    assert!(error.contains("2 create, 1 generic"));
}
