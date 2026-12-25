import { decodeInt16, decodeUint8, type WireBlendTileInfo, type WireHeightmap } from '../../protocol/types.ts';

// See GameClient/terrain/terrain_visual/impl_gpu/terrain_helpers.rs.
// A flipped cell joins NE to SW. Inverting a diagonal blend changes which
// triangle carries its single painted corner.
export function blendFlip(blend: WireBlendTileInfo | undefined): boolean {
  if (!blend || blend.customBlendEdgeClass >= 0) return false;
  const inverse = (blend.inverted & 1) !== 0;
  return !!(((blend.horiz || blend.vert) && (blend.inverted & 2)) ||
    (blend.rightDiagonal && !inverse) || (blend.leftDiagonal && inverse));
}

// Older packs omit cliff UV metadata. Fall back to height_map/uv_and_cliff.rs
// stretch thresholds in source bytes before choosing the shallower split.
function stretched(a: number, b: number, c: number, d: number, scale: number): boolean {
  const min = Math.min(a, b, c, d);
  const range = Math.max(a, b, c, d) - min;
  const slope = range * scale;
  if (slope < 1.5) return false;
  const low = min + Math.floor((2 * range + 1) / 3);
  const high = min + Math.floor((range + 1) / 3);
  const below = +(a < low) + +(b < low) + +(c < low) + +(d < low);
  const above = +(a > high) + +(b > high) + +(c > high) + +(d > high);
  return above === 1 || below === 1 || (above === 2 && below === 2 && slope >= 2) || slope >= 2.4;
}

export function terrainDiagonals(hm: WireHeightmap & { flipStateB64?: string }, heights: Float32Array,
  synthetic: boolean): Uint8Array {
  const { width: w, height: h } = hm;
  if (hm.flipStateB64) {
    const data = decodeUint8(hm.flipStateB64);
    if (data.length === w * h) return data;
  }
  const result = new Uint8Array(w * h);
  if (synthetic) return result.fill(1);
  const indices = decodeInt16(hm.blendTileNdxesB64);
  const unit = hm.maxHeight / 255 || 0.625;
  const source = (i: number) => Math.round(heights[i] / unit);
  for (let y = 0; y < h - 1; ++y) {
    for (let i = y * w; i < (y + 1) * w - 1; ++i) {
      const a = source(i), b = source(i + 1), c = source(i + w), d = source(i + w + 1);
      if (hm.adjustCliffTextures && stretched(a, b, c, d, unit / hm.scale)) {
        result[i] = +(Math.abs(a - d) > Math.abs(b - c));
      } else if (indices[i] > 0) {
        result[i] = +blendFlip(hm.blendedTiles[indices[i]]);
      }
    }
  }
  return result;
}

export function triangleHeight(a: number, b: number, c: number, d: number, x: number, z: number, flipped: boolean): number {
  const far = flipped ? Math.max(x + z - 1, 0) : Math.min(x, z);
  return a + (b - a) * x + (c - a) * z + (a - b - c + d) * far;
}
