import { describe, expect, it } from 'vitest';
import { encodeFloat32, encodeInt16, type WireBlendTileInfo, type WireHeightmap, type WireRoadSegment } from '../../protocol/types.ts';
import { terrainChunks } from './TerrainChunks.ts';
import { blendMask, buildTerrainCorners, encodeGrain, worldHeights } from './TerrainData.ts';
import { parseBridgeTowerKeys } from './RoadAndBridgeRenderer.ts';
import { roadGeometry } from './RoadSurface.ts';

const sentinel: WireBlendTileInfo = {
  blendNdx: 0, horiz: 0, vert: 0, leftDiagonal: 0, rightDiagonal: 0,
  inverted: 0, longDiagonal: 0, customBlendEdgeClass: -1,
};
const classes = ['Grass', 'Sand', 'Cliff'].map((name, i) => ({
  firstTile: i, numTiles: 1, width: 1, name, resolvedTexture: null,
}));
function heightmap(): WireHeightmap {
  return {
    width: 2, height: 2, scale: 10, borderSize: 0, minHeight: 0, maxHeight: 159.375, heightRange: 159.375,
    drawOriginX: 0, drawOriginY: 0, drawWidth: 2, drawHeight: 2,
    heightsB64: encodeFloat32(new Float32Array([20 / 255, 0, 128 / 255, 1])),
    tileNdxesB64: encodeInt16(new Int16Array([3, 0, 0, 0])),
    blendTileNdxesB64: encodeInt16(new Int16Array([1, 0, 0, 0])),
    extraBlendTileNdxesB64: encodeInt16(new Int16Array([2, 0, 0, 0])),
    blendedTiles: [sentinel, { ...sentinel, blendNdx: 4, horiz: 1 }, { ...sentinel, blendNdx: 8, rightDiagonal: 1 }],
    extraBlendedTiles: [], cliffInfoNdxesB64: '', adjustCliffTextures: false,
  };
}

describe('retail terrain decoding', () => {
  it('restores world elevations independently of the map minimum and preserves synthetic coordinates', () => {
    const hm = heightmap();
    expect(Array.from(worldHeights(hm, false))).toEqual([12.5, 0, 80, 159.375]);
    const desert = { ...hm, minHeight: 1.875, heightRange: 157.5,
      heightsB64: encodeFloat32(new Float32Array([64 / 255])) };
    expect(worldHeights(desert, false)[0]).toBe(40);
    expect(worldHeights(hm, true)[0]).toBeCloseTo(20 / 255);
  });

  it('decodes packed subtiles and both paint passes using the shared index table', () => {
    const hm = heightmap();
    const layers = (threeWay: boolean) =>
      [...buildTerrainCorners(hm, classes, false, threeWay)].filter((_, i) => i % 4 === 0);
    expect(layers(false)).toEqual([0, 1, 0, 1]);
    expect(layers(true)).toEqual([0, 1, 0, 2]);
  });

  it('shares corner material weights across adjacent cells without averaging class IDs', () => {
    const hm = { ...heightmap(), width: 3, tileNdxesB64: encodeInt16(new Int16Array([0, 2, 0, 0, 0, 0])),
      blendTileNdxesB64: '', extraBlendTileNdxesB64: '' };
    const corners = buildTerrainCorners(hm, classes, true, false);
    expect([...corners.slice(4, 8)]).toEqual([0, 2, 128, 255]);
    expect([...corners.slice(8, 12)]).toEqual([2, 2, 0, 255]);
  });

  it('distinguishes inversion and diagonal flags and respects custom edges', () => {
    expect(blendMask({ ...sentinel, horiz: 1, inverted: 2 })).toBe(0b0110);
    expect(blendMask({ ...sentinel, horiz: 1, inverted: 3 })).toBe(0b1001);
    expect(blendMask({ ...sentinel, vert: 1 })).toBe(0b1100);
    expect(blendMask({ ...sentinel, leftDiagonal: 1, inverted: 1 })).toBe(0b0001);
    expect(blendMask({ ...sentinel, rightDiagonal: 1, longDiagonal: 1 })).toBe(0b1110);
    expect(blendMask({ ...sentinel, leftDiagonal: 1, customBlendEdgeClass: 0 })).toBe(0);
  });

  it('culls by local bounds while retaining shared normals and full grid coverage', () => {
    const width = 108, height = 52;
    const positions = new Float32Array(width * height * 3);
    for (let i = 0; i < width * height; i++) {
      positions.set([i % width, i % 9, Math.floor(i / width)], i * 3);
    }
    const chunks = terrainChunks(positions, width, height);
    expect(chunks.length).toBeGreaterThan(1);
    let count = 0;
    let invalid = 0;
    for (const patch of chunks) {
      expect(patch.getAttribute('normal')).toBe(chunks[0].getAttribute('normal'));
      const box = patch.boundingBox!;
      expect(box.max.x - box.min.x).toBeLessThan(width - 1);
      const indices = patch.index!.array;
      for (const i of indices) {
        const x = positions[3 * i], z = positions[3 * i + 2];
        if (x < box.min.x || x > box.max.x || z < box.min.z || z > box.max.z) invalid++;
      }
      count += indices.length;
      patch.dispose();
    }
    expect(count).toBe((width - 1) * (height - 1) * 6);
    expect(invalid).toBe(0);
  });

  it('bakes periodic relief without changing the color channels', () => {
    const rgba = new Uint8Array(8 * 8 * 4).fill(100);
    rgba.fill(200, 0, 3);
    encodeGrain(rgba, 8);
    expect([...rgba.slice(0, 3)]).toEqual([200, 200, 200]);
    expect(rgba[3]).toBeGreaterThan(128);
    expect(rgba[3 * 4 + 3]).toBeLessThan(128);
    expect(rgba[5 * 4 + 3]).toBe(rgba[3 * 4 + 3]);
  });
});

describe('road and bridge geometry', () => {
  const road: WireRoadSegment = {
    from: [0, 0, 5], to: [10, 0, 5], width: 20, widthInTexture: 0.5,
    templateName: 'DirtRoadSnow', textureName: 'TRDirtRoad5.tga', roadTypeId: 1,
    startIsAngled: false, endIsAngled: false, startIsJoin: false, endIsJoin: false, curveRadius: 1,
  };

  it('clips the road onto each terrain triangle and retains its atlas coordinates', () => {
    const height = (x: number, z: number) => Math.max(0, x + z - 10);
    const geo = roadGeometry([road], 10, height);
    const positions = geo.getAttribute('position');
    const uv = geo.getAttribute('uv');
    const indices = geo.index!.array;
    let area = 0;
    for (let i = 0; i < indices.length; i += 3) {
      const [a, b, c] = [indices[i], indices[i + 1], indices[i + 2]];
      const x = (positions.getX(a) + positions.getX(b) + positions.getX(c)) / 3;
      const y = (positions.getY(a) + positions.getY(b) + positions.getY(c)) / 3;
      const z = (positions.getZ(a) + positions.getZ(b) + positions.getZ(c)) / 3;
      expect(y).toBeCloseTo(height(x, z) + 0.08);
      expect(uv.getX(a)).toBeCloseTo(positions.getX(a) / 80);
      expect(uv.getY(a)).toBeCloseTo(85 / 512 - (positions.getZ(a) - 5) / 80);
      area += ((positions.getZ(b) - positions.getZ(a)) * (positions.getX(c) - positions.getX(a))
        - (positions.getX(b) - positions.getX(a)) * (positions.getZ(c) - positions.getZ(a))) / 2;
    }
    expect(area).toBeCloseTo(100);
    geo.dispose();
  });

  it('meets angled roads at their common miter instead of leaving a gap', () => {
    const first: WireRoadSegment = { ...road, from: [-30, 0, 0], to: [0, 0, 0] };
    const second: WireRoadSegment = { ...road, from: [0, 0, 0], to: [0, 0, 30], startIsAngled: true };
    const geo = roadGeometry([first, second], 10, () => 0);
    const positions = geo.getAttribute('position');
    const matching = Array.from({ length: positions.count }, (_, i) => i)
      .filter(i => positions.getX(i) === 5 && positions.getZ(i) === -5);
    expect(matching).toHaveLength(2);
    geo.dispose();
  });

  it('resolves retail tower templates and keeps direct asset names', () => {
    const name = ['AUTHBR', 'EuropeanBridgeWideSNOW', 'CBWBrdgeArc', '1',
      'EuropeanTowerBridge01', 'CUSTOM', '', '0'].join('\x1F');
    expect(parseBridgeTowerKeys(name, false)).toEqual(['CBBArcp01_s', 'CUSTOM', null, null]);
  });
});
