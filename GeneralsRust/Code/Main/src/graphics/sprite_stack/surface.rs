//! Reuse the strip's alpha byte on the GPU. Disk, web and pick data keep
//! their original alpha. Bits 0..5 encode exposed faces, 6 livery, 7 solid.
use super::slicer::{HOUSE_COLOR_ALPHA_TAG, SlicedSpriteStrip};

pub(super) fn pack(strip: &SlicedSpriteStrip) -> Vec<u8> {
    let w = strip.meta.slice_width as usize;
    let row = strip.meta.strip_width() as usize;
    let data = &strip.rgba;
    let mut out = data.clone();
    let empty = |i: usize| data[i * 4 + 3] < 128;
    for (i, pixel) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        if pixel[3] < 128 {
            pixel[3] = 0;
            continue;
        }
        let x = i % w;
        let column = i % row;
        let mut code = 128 | (u8::from(pixel[3] == HOUSE_COLOR_ALPHA_TAG) << 6);
        // Strip X advances across one slice, then to the next Y layer.
        code |= u8::from(x == 0 || empty(i - 1));
        code |= u8::from(x + 1 == w || empty(i + 1)) << 1;
        code |= u8::from(column < w || empty(i - w)) << 2;
        code |= u8::from(column + w >= row || empty(i + w)) << 3;
        code |= u8::from(i < row || empty(i - row)) << 4;
        code |= u8::from(i + row >= data.len() / 4 || empty(i + row)) << 5;
        pixel[3] = code;
    }
    out
}
