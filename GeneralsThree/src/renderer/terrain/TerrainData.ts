import {
  decodeFloat32, decodeInt16,
  type WireBlendTileInfo, type WireHeightmap, type WireTerrainTextureClass,
} from '../../protocol/types.ts';

export const MAX_TERRAIN_LAYERS = 64;

export function worldHeights(hm: WireHeightmap, synthetic: boolean): Float32Array {
  const data = decodeFloat32(hm.heightsB64);
  // presentation_frame/world_env.rs scales normalized samples from zero.
  // minHeight describes the lowest point observed on this map. Using it as
  // an offset buries buildings on Tournament Desert but looks fine on snow.
  if (!synthetic) {
    // Recover the source byte before scaling, as camera_terrain.rs does.
    // This also keeps flat slabs coplanar at exact multiples of 0.625.
    const scale = hm.maxHeight / 255;
    for (let i = 0; i < data.length; i++) data[i] = Math.round(data[i] * 255) * scale;
  }
  return data;
}

// Corner order is NW, NE, SE, SW, matching terrain_visual/impl_gpu/terrain_helpers.rs.
// A set bit paints the secondary material at that corner. Bit 1 of inverted
// controls triangulation, independently of the inversion flag in bit 0.
export function blendMask(tile: WireBlendTileInfo): number {
  if (tile.customBlendEdgeClass >= 0) return 0;
  const inverted = (tile.inverted & 1) !== 0;
  let mask = 0;
  if (tile.horiz) mask |= inverted ? 0b1001 : 0b0110;
  if (tile.vert) mask |= inverted ? 0b0011 : 0b1100;
  if (tile.rightDiagonal) {
    mask |= inverted ? 0b0010 : 0b0100;
    if (tile.longDiagonal) mask |= inverted ? 0b0101 : 0b1010;
  }
  if (tile.leftDiagonal) {
    mask |= inverted ? 0b0001 : 0b1000;
    if (tile.longDiagonal) mask |= inverted ? 0b1010 : 0b0101;
  }
  return mask;
}

// Each cell paints four independent corner IDs. Adjacent cells then share
// one mixture at their common vertex, even along unblended terrain borders.
// This mirrors terrain_visual/quilt.rs without expanding the vertex buffer.
export function buildTerrainCorners(
  hm: WireHeightmap, classes: WireTerrainTextureClass[], synthetic: boolean, threeWay: boolean,
): Uint8Array {
  const { width: w, height: h } = hm;
  const base = decodeInt16(hm.tileNdxesB64);
  const secondary = decodeInt16(hm.blendTileNdxesB64);
  const extra = decodeInt16(hm.extraBlendTileNdxesB64);
  const lookup = new Uint8Array(8192); // nonnegative i16 tile index >> 2
  for (let i = 0; i < Math.min(classes.length, MAX_TERRAIN_LAYERS); i++) {
    const c = classes[i];
    if (c.firstTile >= 0 && c.numTiles > 0) lookup.fill(i, c.firstTile, c.firstTile + c.numTiles);
  }
  const layer = (raw: number): number => lookup[synthetic ? raw : raw >> 2] ?? 0;
  const cells = new Uint8Array(w * h * 4);
  const paint = (i: number, tile: WireBlendTileInfo | undefined): void => {
    if (!tile) return;
    const mask = blendMask(tile);
    const id = layer(tile.blendNdx);
    for (let k = 0; k < 4; k++) {
      if (mask & (1 << k)) cells[i * 4 + k] = id;
    }
  };
  for (let i = 0; i < w * h; i++) {
    cells.fill(layer(base[i]), i * 4, i * 4 + 4);
    // Index 0 is an actual sentinel in the serialized table. Both index
    // grids reference this same table in retail maps, including Lone Eagle.
    if (secondary[i] > 0) paint(i, hm.blendedTiles[secondary[i]]);
    if (threeWay && extra[i] > 0) paint(i, hm.extraBlendedTiles[extra[i]] ?? hm.blendedTiles[extra[i]]);
  }

  const paved = classes.map(c => /concrete|pavement|asphalt|urban|tile|brick/i.test(c.name));
  const data = new Uint8Array(w * h * 4);
  const counts = new Uint8Array(MAX_TERRAIN_LAYERS);
  const ids = new Uint8Array(4);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const p = (y * w + x) * 4;
      let n = 0;
      if (x > 0 && y > 0) ids[n++] = cells[p - 4 * (w + 1) + 2];
      if (x < w - 1 && y > 0) ids[n++] = cells[p - 4 * w + 3];
      if (x > 0 && y < h - 1) ids[n++] = cells[p - 4 + 1];
      if (x < w - 1 && y < h - 1) ids[n++] = cells[p];

      for (let i = 0; i < n; i++) counts[ids[i]]++;
      let first = 0, second = 0, a = 0, b = 0;
      let natural = true;
      for (let i = 0; i < n; i++) {
        const id = ids[i], weight = counts[id];
        if (weight === 0) continue;
        counts[id] = 0;
        if (paved[id]) natural = false;
        if (weight > a || (weight === a && id < first)) {
          second = first; b = a;
          first = id; a = weight;
        } else if (weight > b || (weight === b && id < second)) {
          second = id; b = weight;
        }
      }
      data[p] = first;
      data[p + 1] = b === 0 ? first : second;
      data[p + 2] = Math.round(255 * b / (a + b));
      data[p + 3] = natural ? 255 : 0;
    }
  }
  return data;
}

// Use the otherwise unused alpha channel for local grain height. The
// wrapped filter removes broad changes in brightness without seams at UV 0.
export function encodeGrain(pixels: Uint8Array, size: number): void {
  const lum = new Float32Array(size * size);
  for (let i = 0; i < lum.length; i++) {
    const p = i * 4;
    lum[i] = pixels[p] * 0.3 + pixels[p + 1] * 0.59 + pixels[p + 2] * 0.11;
  }
  let variance = 0;
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const i = y * size + x;
      const neighbor =
        lum[y * size + (x + size - 3) % size] + lum[y * size + (x + 3) % size] +
        lum[((y + size - 3) % size) * size + x] + lum[((y + 3) % size) * size + x];
      const delta = lum[i] - neighbor * 0.25;
      variance += delta * delta;
      pixels[i * 4 + 3] = Math.round(Math.max(0, Math.min(255, 128 + delta)));
    }
  }
  const gain = 44 / Math.max(3, Math.sqrt(variance / lum.length));
  for (let i = 3; i < pixels.length; i += 4) {
    pixels[i] = Math.round(Math.max(0, Math.min(255, 128 + (pixels[i] - 128) * gain)));
  }
}
