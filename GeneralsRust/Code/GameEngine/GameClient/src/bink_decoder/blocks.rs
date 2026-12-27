// ---------------------------------------------------------------------------
// Section 8: IDCT — inverse discrete cosine transform
// Ported from NihAV binkvid.rs lines 400-434 (constants+macro), 602-706 (functions)
// ---------------------------------------------------------------------------

const A1: i32 = 2896;
const A2: i32 = 2217;
const A3: i32 = 3784;
const A4: i32 = -5352;

macro_rules! idct {
    ($src:expr, $sstep:expr, $dst:expr, $dstep:expr, $off:expr, $bias:expr, $shift:expr) => {
        let a0 = $src[$off + 0 * $sstep] + $src[$off + 4 * $sstep];
        let a1 = $src[$off + 0 * $sstep] - $src[$off + 4 * $sstep];
        let a2 = $src[$off + 2 * $sstep] + $src[$off + 6 * $sstep];
        let a3 = A1.wrapping_mul($src[$off + 2 * $sstep] - $src[$off + 6 * $sstep]) >> 11;
        let a4 = $src[$off + 5 * $sstep] + $src[$off + 3 * $sstep];
        let a5 = $src[$off + 5 * $sstep] - $src[$off + 3 * $sstep];
        let a6 = $src[$off + 1 * $sstep] + $src[$off + 7 * $sstep];
        let a7 = $src[$off + 1 * $sstep] - $src[$off + 7 * $sstep];
        let b0 = a4 + a6;
        let b1 = A3.wrapping_mul(a5 + a7) >> 11;
        let b2 = (A4.wrapping_mul(a5) >> 11) - b0 + b1;
        let b3 = (A1.wrapping_mul(a6 - a4) >> 11) - b2;
        let b4 = (A2.wrapping_mul(a7) >> 11) + b3 - b1;
        let c0 = a0 + a2;
        let c1 = a0 - a2;
        let c2 = a1 + (a3 - a2);
        let c3 = a1 - (a3 - a2);
        $dst[$off + 0 * $dstep] = (c0 + b0 + $bias) >> $shift;
        $dst[$off + 1 * $dstep] = (c2 + b2 + $bias) >> $shift;
        $dst[$off + 2 * $dstep] = (c3 + b3 + $bias) >> $shift;
        $dst[$off + 3 * $dstep] = (c1 - b4 + $bias) >> $shift;
        $dst[$off + 4 * $dstep] = (c1 + b4 + $bias) >> $shift;
        $dst[$off + 5 * $dstep] = (c3 - b3 + $bias) >> $shift;
        $dst[$off + 6 * $dstep] = (c2 - b2 + $bias) >> $shift;
        $dst[$off + 7 * $dstep] = (c0 - b0 + $bias) >> $shift;
    };
}

#[allow(clippy::identity_op)]
pub(super) fn put_block(
    block: &[u8; 64],
    dst: &mut [u8],
    mut off: usize,
    stride: usize,
    scaled: bool,
) {
    if !scaled {
        for src in block.chunks_exact(8) {
            dst[off..off + 8].copy_from_slice(src);
            off += stride;
        }
    } else {
        for src in block.chunks_exact(8) {
            for i in 0..8 {
                dst[off + i * 2 + 0] = src[i];
                dst[off + i * 2 + 1] = src[i];
            }
            off += stride;
            for i in 0..8 {
                dst[off + i * 2 + 0] = src[i];
                dst[off + i * 2 + 1] = src[i];
            }
            off += stride;
        }
    }
}

pub(super) fn add_block(coeffs: &[i32; 64], dst: &mut [u8], mut off: usize, stride: usize) {
    for src in coeffs.chunks_exact(8) {
        for i in 0..8 {
            let v = (dst[off + i] as i32) + src[i];
            dst[off + i] = v as u8;
        }
        off += stride;
    }
}

pub(super) fn idct_put(coeffs: &[i32; 64], dst: &mut [u8], off: usize, stride: usize) {
    idct_block::<false>(coeffs, dst, off, stride);
}

pub(super) fn idct_add(coeffs: &[i32; 64], dst: &mut [u8], off: usize, stride: usize) {
    idct_block::<true>(coeffs, dst, off, stride);
}

// Intra blocks replace pixels. Inter blocks add the same transform to the
// predicted block. Specialize the store to keep the inner loop branch-free.
fn idct_block<const ADD: bool>(coeffs: &[i32; 64], dst: &mut [u8], mut off: usize, stride: usize) {
    let mut tmp: [i32; 64] = [0; 64];
    let mut row: [i32; 8] = [0; 8];
    for i in 0..8 {
        idct!(coeffs, 8, tmp, 8, i, 0, 0);
    }
    for srow in tmp.chunks_exact(8) {
        idct!(srow, 1, row, 1, 0, 0x7F, 8);
        for i in 0..8 {
            let value = if ADD {
                dst[off + i] as i32 + row[i]
            } else {
                row[i]
            };
            dst[off + i] = value as u8;
        }
        off += stride;
    }
}
