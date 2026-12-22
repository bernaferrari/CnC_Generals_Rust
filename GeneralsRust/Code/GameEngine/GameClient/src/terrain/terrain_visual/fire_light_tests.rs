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

#[test]
fn classic_terrain_never_evaluates_ground_light() {
    // Every terrain call sits behind the Enhanced surface bit (camera mode 4).
    let terrain = include_str!("../../shaders/terrain.wgsl");
    let calls: Vec<_> = terrain.match_indices("ground_light(").map(|(i, _)| i).collect();
    assert_eq!(calls.len(), 1);
    let guard = terrain[..calls[0]].rfind("if (local_effects && (mode & 4) != 0) {").expect("Enhanced guard");
    assert!(!terrain[guard..calls[0]].contains('}'), "call is inside the guard");
    // Roads reach it only through overlay_light, whose callers return early in Classic.
    let road = include_str!("../../shaders/road.wgsl");
    assert_eq!(road.matches("ground_light(").count(), 1);
    for (i, _) in road.match_indices("overlay_light(in.").chain(road.match_indices("overlay_light(world, color")) {
        let head = &road[..i];
        let entry = head.rfind("\nfn ").unwrap();
        assert!(head[entry..].contains("& 4u) == 0u)"), "guarded: {}", &road[entry..i]);
    }
    // Classic fragments never sample light_rolloff either.
    assert_eq!(terrain.matches("light_rolloff(").count(), 0);
}
