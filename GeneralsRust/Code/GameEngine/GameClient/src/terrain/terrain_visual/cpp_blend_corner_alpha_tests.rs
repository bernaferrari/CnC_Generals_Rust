use super::*;

use crate::terrain::textures::{BlendTileInfo, FLIPPED_MASK, INVERTED_MASK};

#[test]
fn horizontal_and_vertical_blends_cover_one_edge() {
    let mut b = BlendTileInfo::new();
    b.horiz = 1;
    assert_eq!(cpp_blend_corner_alpha(&b), ([0.0, 1.0, 1.0, 0.0], false));
    b.inverted = INVERTED_MASK | FLIPPED_MASK;
    assert_eq!(cpp_blend_corner_alpha(&b), ([1.0, 0.0, 0.0, 1.0], true));
    let mut v = BlendTileInfo::new();
    v.vert = 1;
    assert_eq!(cpp_blend_corner_alpha(&v), ([0.0, 0.0, 1.0, 1.0], false));
}

#[test]
fn diagonals_flip_the_cell_like_cpp() {
    let mut r = BlendTileInfo::new();
    r.right_diagonal = 1;
    assert_eq!(cpp_blend_corner_alpha(&r), ([0.0, 0.0, 1.0, 0.0], true));
    r.long_diagonal = 1;
    assert_eq!(cpp_blend_corner_alpha(&r), ([0.0, 1.0, 1.0, 1.0], true));
    let mut l = BlendTileInfo::new();
    l.left_diagonal = 1;
    l.inverted = INVERTED_MASK;
    assert_eq!(cpp_blend_corner_alpha(&l), ([1.0, 0.0, 0.0, 0.0], true));
    l.custom_blend_edge_class = 2;
    assert_eq!(cpp_blend_corner_alpha(&l), ([0.0; 4], false));
    assert_eq!(cell_corner(1.0, 0.0), 1);
    assert_eq!(cell_corner(0.0, 1.0), 3);
}
