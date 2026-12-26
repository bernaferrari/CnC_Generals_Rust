use super::*;

#[test]
fn actual_load_parser_passes_its_own_override_mode() {
    use crate::common::ini::INILoadType;
    let mut template = ThingTemplate::new_receiving();
    let fields =
        |name: &str| HashMap::from([("Locomotor".to_owned(), format!("SET_NORMAL {name}"))]);
    template
        .parse_object_fields_for_load(&fields("First"), INILoadType::Overwrite)
        .unwrap();
    template
        .parse_object_fields_for_load(&fields("Override"), INILoadType::CreateOverrides)
        .unwrap();
    assert!(
        template
            .parse_object_fields_for_load(&fields("Rejected"), INILoadType::Overwrite)
            .is_err()
    );
    assert_eq!(
        template.locomotor_set_names("SET_NORMAL").unwrap(),
        &["Override".to_owned()]
    );
}
