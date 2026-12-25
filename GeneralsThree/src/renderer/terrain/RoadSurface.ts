import * as THREE from 'three';
import type { WireRoadSegment } from '../../protocol/types.ts';

type Point = { x: number; z: number };
type Vertex = Point & { u: number; v: number };
export type Diagonal = (x: number, z: number) => boolean;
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

  constructor(private readonly scale: number, private readonly height: Height, private readonly flipped?: Diagonal) {}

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
        // Combat decals can also be projected over a bridge or shoreline.
        // Detect their receiver's split from the center when none is supplied.
        const anti = this.flipped?.(x, z) ?? Math.abs(2 * this.height(x + s / 2, z + s / 2)
          - this.height(x + s, z) - this.height(x, z + s)) < 1e-4;
        const side = anti ? (p: Point) => x + z + s - p.x - p.z : (p: Point) => x - z - p.x + p.z;
        this.emit(clip(cell, side));
        this.emit(clip(cell, p => -side(p)));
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

type Approach = {
  point: Point;
  dir: Point;
  normal: Point;
  width: number;
  half: number;
  length: number;
  radius: number;
  angled: boolean;
  phase: number;
};
const dot = (a: Point, b: Point) => a.x * b.x + a.z * b.z;
const normal = (a: Point) => ({ x: -a.z, z: a.x });
const step = (p: Point, d: Point, t: number) => ({ x: p.x + t * d.x, z: p.z + t * d.z });
const reverse = (p: Point) => ({ x: -p.x, z: -p.z });

function section(point: Point, axis: Point, half: number, width: number, u: number): [Vertex, Vertex] {
  const edge = (v: number) => ({ ...step(point, axis, v), u, v: 85 / 512 - v / (width * 4) });
  return [edge(half), edge(-half)];
}

function corner(decals: GroundDecals, a: Approach, b: Approach): void {
  const cosine = THREE.MathUtils.clamp(-dot(a.dir, b.dir), -1, 1);
  const turn = Math.acos(cosine);
  const tangent = Math.tan(turn * 0.5);
  const available = Math.min(a.length, b.length) * 0.46;
  const radius = Math.min(available / tangent, a.width * Math.min(a.radius, b.radius));
  if (a.angled || b.angled || turn < 0.09 || radius <= a.half * 1.03) {
    if (tangent * a.half < available) {
      const m = step(a.normal, b.normal, -1);
      a.normal = { x: m.x / (1 + cosine), z: m.z / (1 + cosine) };
      b.normal = reverse(a.normal);
    }
    return;
  }

  // Circular fillet. Both edges are concentric, sharing the exact end
  // sections with their straight neighbors, even on a steep bank.
  const pivot = a.point;
  a.point = step(pivot, a.dir, radius * tangent);
  b.point = step(pivot, b.dir, radius * tangent);
  const sign = Math.sign(dot(a.normal, b.dir));
  const center = step(a.point, a.normal, sign * radius);
  const steps = Math.ceil(turn / (Math.PI / 18));
  let previous = section(a.point, reverse(a.normal), a.half, a.width, 0);
  for (let i = 1; i <= steps; ++i) {
    const angle = -sign * turn * i / steps;
    const n = Math.sin(angle), c = Math.cos(angle);
    const axis = { x: n * a.normal.z - c * a.normal.x, z: -n * a.normal.x - c * a.normal.z };
    b.phase = turn * radius * i / (steps * 4 * a.width);
    const next = section(step(center, axis, sign * radius), axis, a.half, a.width, b.phase);
    decals.add([previous[0], next[0], next[1], previous[1]]);
    previous = next;
  }
}

// The junction art in the W3D road atlas has its main lane running
// vertically, and the third exit facing right. Find the most nearly
// opposite pair, then orient the patch independently of segment order.
function intersection(decals: GroundDecals, arms: Approach[]): void {
  const width = arms[0].width;
  let a = arms[0], b = arms[1];
  for (const left of arms) for (const right of arms) {
    if (dot(left.dir, right.dir) < dot(a.dir, b.dir)) { a = left; b = right; }
  }
  const exits = arms.filter(p => p !== a && p !== b);
  const along = step(a.dir, b.dir, -1);
  const norm = Math.hypot(along.x, along.z);
  if (norm < 0.01) return;
  const v = { x: along.x / norm, z: along.z / norm };
  let u = normal(v);
  if (dot(u, exits[0].dir) < 0) u = reverse(u);
  const extent = 0.515 * width;
  const center = a.point;
  if (arms.some(arm => arm.length < extent * 2.25)) return;
  if (dot(a.dir, b.dir) > -0.78 || exits.some(exit => Math.abs(dot(exit.dir, u)) < 0.71)) {
    // Y forks and unusually acute side streets share the common center.
    // Carry the ends a little past it to close the gap between shoulders.
    for (const arm of arms) arm.point = step(center, arm.dir, -0.13 * width);
    return;
  }
  for (const arm of arms) {
    const axis = arm === a || arm === b ? v : u;
    const out = dot(axis, arm.dir) > 0 ? axis : reverse(axis);
    arm.point = step(center, out, extent);
    arm.normal = normal(out);
  }
  const vertex = (x: number, y: number): Vertex => ({
    ...step(step(center, u, x), v, y),
    u: 425 / 512 + x / (4 * width),
    v: (arms.length === 3 ? 255 : 425) / 512 + y / (4 * width),
  });
  const patch = [vertex(-extent, extent), vertex(extent, extent), vertex(extent, -extent), vertex(-extent, -extent)];
  decals.add(dot(normal(u), v) < 0 ? patch.reverse() : patch);
}

export function roadGeometry(roads: WireRoadSegment[], scale: number, height: Height, flipped?: Diagonal): THREE.BufferGeometry {
  const decals = new GroundDecals(scale, height, flipped);
  const joins = new Map<string, Approach[]>();
  const spans = [];
  for (const road of roads) {
    const [a, b] = roadPoints(road);
    const dx = b.x - a.x, dz = b.z - a.z;
    const length = Math.hypot(dx, dz);
    if (length < 1) continue;
    const width = Math.max(1, road.width);
    const half = width * (road.widthInTexture > 0 ? road.widthInTexture : 1) / 2;
    const approach = (point: Point, sign: number, angled: boolean): Approach => {
      const k = `${point.x.toFixed(2)},${point.z.toFixed(2)}`;
      const group = joins.get(k) ?? [];
      const dir = { x: sign * dx / length, z: sign * dz / length };
      const endpoint = { point, dir, normal: normal(dir), length, width, half, angled, radius: road.curveRadius, phase: 0 };
      group.push(endpoint);
      joins.set(k, group);
      return endpoint;
    };
    spans.push([approach(a, 1, road.startIsAngled), approach(b, -1, road.endIsAngled)]);
  }
  for (const arms of joins.values()) {
    if (arms.length === 2) corner(decals, arms[0], arms[1]);
    else if (arms.length === 3 || arms.length === 4) intersection(decals, arms);
  }
  for (const [a, b] of spans) {
    const length = Math.hypot(a.point.x - b.point.x, a.point.z - b.point.z);
    const [leftA, rightA] = section(a.point, a.normal, a.half, a.width, a.phase);
    const [leftB, rightB] = section(b.point, reverse(b.normal), b.half, b.width, a.phase + length / (4 * a.width));
    decals.add([leftA, leftB, rightB, rightA]);
  }
  return decals.geometry();
}
