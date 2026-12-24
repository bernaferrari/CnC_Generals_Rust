//! Enhanced ground under fire and explosion light: the shipped terrain and
//! road shaders validate, light only reaches them on the Enhanced surface
//! path, and the per-channel bleach is replaced by the shared rolloff.

use super::*;

fn validate(label: &str, source: &str) {
    let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|e| panic!("{label}: {e}"));
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .unwrap_or_else(|e| panic!("{label}: {e:?}"));
}

#[test]
fn lit_ground_shaders_validate() {
    validate("terrain", TERRAIN_SHADER);
    validate("road", ROAD_SHADER);
}

#[test]
fn ground_light_rolls_off_instead_of_bleaching_each_channel() {
    let lighting = include_str!("../../shaders/ground_lighting.wgsl");
    assert!(lighting.contains("return light_rolloff(lit, lit + "), "{lighting}");
    assert!(!lighting.contains("(1. - saturate(lit))"), "old per-channel limit is gone");
}
