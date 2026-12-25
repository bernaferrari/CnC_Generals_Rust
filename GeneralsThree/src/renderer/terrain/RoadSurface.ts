import * as THREE from 'three';
import type { WireRoadSegment } from '../../protocol/types.ts';

type Point = { x: number; z: number };
type Vertex = Point & { u: number; v: number };
type Height = (x: number, z: number) => number;

export function roadPoints(road: WireRoadSegment): [Point, Point] {
  // Older packs kept the original Z-up endpoints.
  const { from, to } = road;
  const z = from[2] === 0 && to[2] === 0 && (Math.abs(from[1]) > 50 || Math.abs(to[1]) > 50) ? 1 : 2;
  return [{ x: from[0], z: from[z] }, { x: to[0], z: to[z] }];
}

function clip(poly: Vertex[], distance: (p: Point) => number): Vertex[] {
  const result: Vertex[] = [];
  let a = poly[poly.length - 1];
  let da = distance(a);
  for (const b of poly) {
    const db = distance(b);
    if (da * db < 0) {
      const t = da / (da - db);
      result.push({
        x: a.x + t * (b.x - a.x), z: a.z + t * (b.z - a.z),
        u: a.u + t * (b.u - a.u), v: a.v + t * (b.v - a.v),
      });
    }
    if (db >= 0) result.push(b);
    a = b;
    da = db;
  }
  return result;
}

// Match each heightmap triangle exactly, preserving the atlas UVs through
// every cut. A wide strip with heights sampled only at its edges cuts through
// ridges and floats above gullies even with many longitudinal subdivisions.
export class GroundDecals {
  private positions: number[] = [];
  private texcoords: number[] = [];
  private indices: number[] = [];

  constructor(private readonly scale: number, private readonly height: Height) {}

  private emit(poly: Vertex[]): void {
    if (poly.length < 3) return;
    const base = this.positions.length / 3;
    for (const p of poly) {
      this.positions.push(p.x, this.height(p.x, p.z) + 0.08, p.z);
      this.texcoords.push(p.u, p.v);
    }
    for (let i = 2; i < poly.length; i++) this.indices.push(base, base + i - 1, base + i);
  }

  add(poly: Vertex[]): void {
    const s = this.scale;
    const minZ = Math.floor(Math.min(...poly.map(p => p.z)) / s) * s;
    const maxZ = Math.max(...poly.map(p => p.z));
    for (let z = minZ; z < maxZ; z += s) {
      const row = clip(clip(poly, p => p.z - z), p => z + s - p.z);
      if (row.length < 3) continue;
      const minX = Math.floor(Math.min(...row.map(p => p.x)) / s) * s;
      const maxX = Math.max(...row.map(p => p.x));
      // Most of a road runs across level ground. Keep these rows compact.
      const h = this.height(minX, z);
      let flat = true;
      for (let x = minX; x < maxX + s; x += s) {
        if (this.height(x, z) !== h || this.height(x, z + s) !== h) {
          flat = false;
          break;
        }
      }
      if (flat) {
        this.emit(row);
        continue;
      }
      for (let x = minX; x < maxX; x += s) {
        const cell = clip(clip(row, p => p.x - x), p => x + s - p.x);
        if (cell.length < 3) continue;
        this.emit(clip(cell, p => x + z + s - p.x - p.z));
        this.emit(clip(cell, p => p.x + p.z - x - z - s));
      }
    }
  }

  geometry(): THREE.BufferGeometry {
    const geo = new THREE.BufferGeometry();
    geo.setAttribute('position', new THREE.Float32BufferAttribute(this.positions, 3));
    geo.setAttribute('uv', new THREE.Float32BufferAttribute(this.texcoords, 2));
    geo.setIndex(this.indices);
    geo.computeVertexNormals();
    return geo;
  }
}

// Two roads of the same material sharing an endpoint meet at one miter.
// The bisector's length is capped for hairpins and very short segments.
export function roadGeometry(roads: WireRoadSegment[], scale: number, height: Height): THREE.BufferGeometry {
  const decals = new GroundDecals(scale, height);
  const joins = new Map<string, Point[]>();
  const key = (p: Point) => `${p.x.toFixed(2)},${p.z.toFixed(2)}`;
  const spans = [];
  for (const road of roads) {
    const [a, b] = roadPoints(road);
    const dx = b.x - a.x, dz = b.z - a.z;
    const length = Math.hypot(dx, dz);
    if (length < 1) continue;
    const width = Math.max(1, road.width);
    const fraction = road.widthInTexture > 0 ? road.widthInTexture : 1;
    const half = width * fraction / 2;
    const start = { x: -dz / length, z: dx / length };
    const end = { x: -start.x, z: -start.z };
    for (const [point, normal] of [[a, start], [b, end]]) {
      const k = key(point);
      const group = joins.get(k) ?? [];
      group.push(normal);
      joins.set(k, group);
    }
    spans.push({ a, b, start, end, half, length, width });
  }
  for (const { a, b, start, end, half, length, width } of spans) {
    const crossSection = (point: Point, normal: Point, sign: number, u: number): [Vertex, Vertex] => {
      const group = joins.get(key(point))!;
      let nx = normal.x, nz = normal.z;
      if (group.length === 2) {
        const other = group[0] === normal ? group[1] : group[0];
        const denom = 1 - (normal.x * other.x + normal.z * other.z);
        if (denom > 0.4) {
          const mx = (nx - other.x) / denom, mz = (nz - other.z) / denom;
          if (Math.abs(nx * mz - nz * mx) * half < length * 0.48) {
            nx = mx; nz = mz;
          }
        }
      }
      // W3DRoadBuffer's straight strip is centered at 85/512. The atlas
      // contains turn and junction sprites in the rows below it.
      const edge = (v: number): Vertex => ({
        x: point.x + nx * sign * v,
        z: point.z + nz * sign * v,
        u, v: 85 / 512 - v / (width * 4),
      });
      return [edge(half), edge(-half)];
    };
    const [leftA, rightA] = crossSection(a, start, 1, 0);
    const [leftB, rightB] = crossSection(b, end, -1, length / (4 * width));
    decals.add([leftA, leftB, rightB, rightA]);
  }
  return decals.geometry();
}
