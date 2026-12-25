import { profiles } from '../Quality.ts';
import * as THREE from 'three';
import type { WireFrame, WireWorld } from '../../protocol/types.ts';
import type { FowSystem } from '../fow/FowSystem.ts';
import { projectShroud } from '../fow/ProjectedShroud.ts';
import type { CombatScene } from '../vfx/CombatScene.ts';
import { roadPoints } from './RoadSurface.ts';
import type { GroundWear } from './GroundWear.ts';
import { VegetationWind } from './VegetationWind.ts';

function tuft(): THREE.BufferGeometry {
  const positions: number[] = [], colors: number[] = [], normals: number[] = [];
  for (let i = 0; i < 8; ++i) {
    const x = Math.cos(i * 2.4), z = Math.sin(i * 2.4);
    const h = 1.55 + 0.85 * Math.sin(i * 3.7) + i * 0.09;
    const blade = (t: number, side: number) => {
      const r = 0.38 + 0.45 * (i % 3) + 0.78 * t * t;
      const width = 0.24 * side * (1 - t);
      positions.push(x * r - z * width, h * t - 0.28, z * r + x * width);
      normals.push(0.56 * x, 0.83, 0.56 * z);
      colors.push(0.38 + t * 0.95, 0.50 + t * 0.68, 0.31 + t * 0.61);
    };
    blade(0, 1); blade(0, -1); blade(0.56, -1);
    blade(0, 1); blade(0.56, -1); blade(0.56, 1);
    blade(0.56, 1); blade(0.56, -1); blade(1, 0);
  }
  const geo = new THREE.BufferGeometry();
  geo.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
  geo.setAttribute('normal', new THREE.Float32BufferAttribute(normals, 3));
  geo.setAttribute('color', new THREE.Float32BufferAttribute(colors, 3));
  geo.computeBoundingBox();
  return geo;
}

function verge(world: WireWorld): Uint8Array {
  const { width, height, scale, borderSize } = world.heightmap!;
  const mask = new Uint8Array(width * height);
  // Stamp narrow corridors, so the work scales with road length even for
  // diagonal motorways. This is the maximum spread of a tuft plus shoulder.
  for (const road of world.roadSegments) {
    const [a, b] = roadPoints(road);
    const n = Math.ceil(Math.hypot(a.x - b.x, a.z - b.z) / scale);
    const radius = Math.ceil((road.width * 0.5 + 2) / scale);
    for (let i = 0; i <= n && n > 0; ++i) {
      const x = Math.floor((a.x + (b.x - a.x) * i / n) / scale) + borderSize;
      const z = Math.floor((a.z + (b.z - a.z) * i / n) / scale) + borderSize;
      for (let j = Math.max(0, z - radius); j <= Math.min(height - 1, z + radius); ++j) {
        for (let k = Math.max(0, x - radius); k <= Math.min(width - 1, x + radius); ++k) {
          if ((k - x) ** 2 + (j - z) ** 2 <= radius ** 2) mask[j * width + k] = 1;
        }
      }
    }
  }
  return mask;
}

export class Meadow {
  readonly group = new THREE.Group();
  private readonly geometry = tuft();
  private readonly material = new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 1, side: THREE.DoubleSide });
  private readonly wind = new VegetationWind();
  private readonly patches: THREE.InstancedMesh[] = [];

  constructor(world: WireWorld, corners: Uint8Array, wear: GroundWear, private readonly fow: FowSystem,
    heightAt: (x: number, z: number) => number, native?: VegetationWind['native']) {
    this.wind.native = native;
    this.group.name = 'meadow';
    const { width, height, scale, borderSize } = world.heightmap!;
    const roads = verge(world);
    const growth = world.textureClasses.map(({ name }) =>
      /grass|meadow|moss/i.test(name) ? { tint: 0x84964b, density: 8 } :
      /cliff|concrete|pavement|asphalt|urban|tile|brick|rocks/i.test(name) ? null :
      /snow|ice/i.test(name) ? { tint: 0xad9c72, density: 0.17 } :
      /sand|dune|desert/i.test(name) ? { tint: 0xb69751, density: 0.28 } :
      { tint: 0x968342, density: 1.2 });
    const patchSize = 24;
    const pose = new THREE.Object3D(), tint = new THREE.Color();
    const water = world.waterAreas.reduce((max, a) =>
      a.points.reduce((h, p) => Math.max(h, p[1]), max), -Infinity);
    projectShroud(this.material, fow);
    for (let j = 0; j < height - 1; j += patchSize) for (let k = 0; k < width - 1; k += patchSize) {
      const tufts: number[] = [];
      let seed = Math.imul(j * width + k + 137, 0x9e3779b1);
      const random = () => {
        seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
        return seed / 4294967296;
      };
      for (let z = j; z < Math.min(height - 1, j + patchSize); ++z) {
        for (let x = k; x < Math.min(width - 1, k + patchSize); ++x) {
          const i = z * width + x;
          const species = growth[corners[4 * i]];
          if (!species || roads[i] || corners[4 * i + 3] < 2) continue;
          // A low frequency moisture pattern produces islands of growth
          // with bare earth between them instead of a regular lattice.
          const density = 0.31 + 0.44 * Math.sin(x * 0.68 + z * 0.34) + 0.30 * Math.cos(z * 1.13 - x * 0.63);
          const count = Math.floor(random() + species.density * density);
          if (count <= 0) continue;
          for (let t = 0; t < count; ++t) {
            const px = (x + random() - borderSize) * scale, pz = (z + random() - borderSize) * scale;
            const py = heightAt(px, pz);
            if (py < water && world.waterAreas.some(a => inside(px, pz, a.points))) continue;
            if (Math.abs(heightAt(px + 1, pz + 1) - py) > 0.65) continue;
            tufts.push(px, py, pz, random() * 6.28, (0.48 + random() * 0.78) * (species.density < 1 ? 1.25 : 1),
              species.tint, 0.71 + random() * 0.48);
          }
        }
      }
      if (!tufts.length) continue;
      const mesh = new THREE.InstancedMesh(this.geometry, this.material, tufts.length / 7);
      for (let i = 0; i < tufts.length; i += 7) {
        pose.position.fromArray(tufts, i);
        pose.rotation.y = tufts[i + 3];
        pose.scale.setScalar(tufts[i + 4]);
        pose.updateMatrix();
        mesh.setMatrixAt(i / 7, pose.matrix);
        mesh.setColorAt(i / 7, tint.setHex(tufts[i + 5]).multiplyScalar(tufts[i + 6]));
      }
      mesh.receiveShadow = true;
      mesh.computeBoundingSphere();
      if (!this.patches.length) this.wind.attach(mesh, wear);
      this.patches.push(mesh);
      this.group.add(mesh);
    }
  }

  update(frame: WireFrame, combat: CombatScene, camera: THREE.Camera, detail = 2): void {
    this.wind.uniforms.grassRange.value = profiles[detail].grass;
    this.wind.update(frame, combat, this.fow);
    for (const mesh of this.patches) {
      const sphere = mesh.boundingSphere!;
      mesh.visible = sphere.center.distanceToSquared(camera.position) < (profiles[detail].grass + sphere.radius) ** 2;
    }
  }

  dispose(): void {
    for (const mesh of this.patches) mesh.dispose();
    this.geometry.dispose();
    this.material.dispose();
    this.group.removeFromParent();
    this.group.clear();
  }
}

function inside(x: number, z: number, points: [number, number, number][]): boolean {
  let hit = false;
  for (let i = 0, j = points.length - 1; i < points.length; j = i++) {
    const [ax, , az] = points[i], [bx, , bz] = points[j];
    if ((az > z) !== (bz > z) && x < (bx - ax) * (z - az) / (bz - az) + ax) hit = !hit;
  }
  return hit;
}
