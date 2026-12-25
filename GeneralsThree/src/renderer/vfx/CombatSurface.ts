import * as THREE from 'three';
import { decodeInt16, type WireWorld } from '../../protocol/types.ts';
import { GroundDecals, roadPoints } from '../terrain/RoadSurface.ts';
import type { CombatBlast } from './CombatScene.ts';

type Surface = CombatBlast['surface'];
type Position = [number, number, number];

function classify(name: string, snow: boolean): Surface {
  if (/concrete|pavement|asphalt|urban|tile|brick|runway|tarmac/i.test(name)) return 'concrete';
  if (/snow|glacier|ice/i.test(name)) return 'snow';
  if (/sand|desert|dune|beach/i.test(name)) return 'sand';
  return snow ? 'snow' : 'earth';
}

function section(a: Position, b: Position, width: number) {
  const dx = b[0] - a[0], dz = b[2] - a[2];
  const length = Math.hypot(dx, dz);
  return (x: number, z: number) => {
    if (length < 0.001) return -Infinity;
    x -= a[0];
    z -= a[2];
    const t = (x * dx + z * dz) / (length * length);
    if (t < 0 || t > 1 || Math.abs(x * dz - z * dx) > length * width * 0.5) return -Infinity;
    return a[1] + t * (b[1] - a[1]);
  };
}

// Use the same triangulation as WaterSurface. The water plane can slope down
// a river and is often considerably wider than the visible channel.
function waterPlane(a: Position, b: Position, c: Position) {
  const dx = b[0] - a[0], dz = b[2] - a[2];
  const ex = c[0] - a[0], ez = c[2] - a[2];
  const det = dx * ez - dz * ex;
  const level = (x: number, z: number) => {
    x -= a[0];
    z -= a[2];
    const u = (x * ez - z * ex) / det;
    const v = (z * dx - x * dz) / det;
    if (!(u >= 0 && v >= 0 && u + v <= 1)) return -Infinity;
    return a[1] + (b[1] - a[1]) * u + (c[1] - a[1]) * v;
  };
  const minX = Math.min(a[0], b[0], c[0]), maxX = Math.max(a[0], b[0], c[0]);
  const minZ = Math.min(a[2], b[2], c[2]), maxZ = Math.max(a[2], b[2], c[2]);
  return {
    level, points: [a, c, b],
    overlaps: (x: number, z: number, r: number) =>
      x + r >= minX && x - r <= maxX && z + r >= minZ && z - r <= maxZ,
  };
}

export class CombatSurface {
  private readonly bridges;
  private readonly water;
  private readonly roads;
  private readonly tiles;
  private readonly surfaces: Surface[] = [];
  private readonly scale: number;

  constructor(private readonly world: WireWorld, private readonly bed: (x: number, z: number) => number) {
    this.scale = Math.max(1, world.heightmap?.scale ?? 10);
    this.bridges = world.bridgeSegments.map(b => section(b.start, b.end, b.width));
    this.roads = world.roadSegments.map(road => {
      const [a, b] = roadPoints(road);
      return {
        test: section([a.x, 0, a.z], [b.x, 0, b.z], road.width * (road.widthInTexture || 1)),
        kind: classify(road.templateName, world.isSnow),
      };
    });
    this.water = world.waterAreas.flatMap(({ points }) => {
      const contour = points.map(([x, , z]) => new THREE.Vector2(x, z));
      if (contour.length < 3) return [];
      return THREE.ShapeUtils.triangulateShape(contour, []).map(([a, b, c]) => waterPlane(points[a], points[b], points[c]));
    });
    this.tiles = decodeInt16(world.heightmap?.tileNdxesB64 ?? '');
    const packing = /^(demo|trace):/.test(world.mapPath) ? 1 : 4;
    for (const c of world.textureClasses) {
      const kind = classify(c.name, world.isSnow);
      const begin = Math.max(0, c.firstTile * packing);
      const end = Math.min(32768, (c.firstTile + c.numTiles) * packing);
      for (let i = begin; i < end; ++i) this.surfaces[i] = kind;
    }
  }

  private waterLevel(x: number, z: number): number {
    let level = -Infinity;
    for (const triangle of this.water) {
      if (triangle.overlaps(x, z, 0)) level = Math.max(level, triangle.level(x, z));
    }
    return level;
  }

  height(x: number, z: number): number {
    for (const deck of this.bridges) {
      const y = deck(x, z);
      if (Number.isFinite(y)) return y + 0.25;
    }
    return Math.max(this.bed(x, z), this.waterLevel(x, z));
  }

  at(x: number, z: number): Surface {
    for (const deck of this.bridges) if (Number.isFinite(deck(x, z))) return 'concrete';
    if (this.waterLevel(x, z) > this.bed(x, z)) return 'water';
    for (const road of this.roads) if (Number.isFinite(road.test(x, z))) return road.kind;
    const hm = this.world.heightmap;
    if (hm) {
      const gx = Math.floor(x / this.scale + hm.borderSize);
      const gz = Math.floor(z / this.scale + hm.borderSize);
      if (gx >= 0 && gx < hm.width && gz >= 0 && gz < hm.height) {
        const surface = this.surfaces[this.tiles[gz * hm.width + gx]];
        if (surface) return surface;
      }
    }
    return this.world.isSnow ? 'snow' : 'earth';
  }

  // Keep the wake on the original river triangles. The opaque terrain and
  // bridges occlude it, so foam cannot travel up a bank or across the deck.
  ripples(x: number, z: number, radius: number): THREE.BufferGeometry {
    const positions: number[] = [];
    const uvs: number[] = [];
    for (const triangle of this.water) {
      if (!triangle.overlaps(x, z, radius)) continue;
      for (const [px, py, pz] of triangle.points) {
        positions.push(px, py + .08, pz);
        uvs.push(.5 + (px - x) / (2 * radius), .5 - (pz - z) / (2 * radius));
      }
    }
    const geo = new THREE.BufferGeometry();
    geo.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
    geo.setAttribute('uv', new THREE.Float32BufferAttribute(uvs, 2));
    return geo;
  }

  patch(x: number, z: number, radius: number): THREE.BufferGeometry {
    const decals = new GroundDecals(this.scale, (px, pz) => this.height(px, pz));
    decals.add([
      { x: x - radius, z: z + radius, u: 0, v: 0 }, { x: x + radius, z: z + radius, u: 1, v: 0 },
      { x: x + radius, z: z - radius, u: 1, v: 1 }, { x: x - radius, z: z - radius, u: 0, v: 1 },
    ]);
    return decals.geometry();
  }
}
