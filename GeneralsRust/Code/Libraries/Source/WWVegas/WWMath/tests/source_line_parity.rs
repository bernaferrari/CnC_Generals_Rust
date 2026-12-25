//! Production WWMath calls compared with executed original colmathline/tri bodies.
//!
//! Fixture source: original colmathline.cpp and tri.cpp/tri.h, portable non-MSVC
//! normalization branch, FE_TONEAREST, contraction disabled. This is a component
//! comparison, not a retail MSVC x86 normalization or whole-game claim.
use math_utilities::{
    Vector3,
    aabox::AABox,
    collision::{CastResult, CollisionMath},
    line_segment::LineSegment,
    triangle::Triangle,
};

fn vector(values: &[f32], i: usize) -> Vector3 {
    Vector3::new(values[i], values[i + 1], values[i + 2])
}

fn seed(values: &[f32], i: usize) -> CastResult {
    CastResult {
        fraction: values[i],
        normal: vector(values, i + 1),
        contact_point: vector(values, i + 4),
        start_bad: values[i + 7] != 0.,
        compute_contact_point: values[i + 8] != 0.,
        ..Default::default()
    }
}

fn bits(value: Vector3) -> [u32; 3] {
    value.to_array().map(f32::to_bits)
}

fn result_words(hit: bool, result: CastResult) -> Vec<u32> {
    let mut words = vec![
        u32::from(hit),
        u32::from(result.start_bad),
        result.fraction.to_bits(),
    ];
    words.extend(bits(result.contact_point));
    words.extend(bits(result.normal));
    words.extend([u32::from(result.compute_contact_point), result.surface_type]);
    words
}

