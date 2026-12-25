import { profiles } from '../Quality.ts';
// WebGL2 counterpart of GameClient/effects/gas_volume.rs. Bins describe
// conservative screen coverage, the fragment shader integrates the actual
// intersections in one shared medium. All coordinates are Three.js Y-up.
import * as THREE from 'three';
import { gasFragment, gasVertex } from './GasShaders.ts';
export { gasCompositeGLSL } from './GasShaders.ts';

export interface GasBody {
  center: THREE.Vector3;
  radii: THREE.Vector3;
  color: THREE.Color;
  emission: THREE.Color;
  /** Approximate optical depth across the core, independent of body size. */
  density: number;
  /** 0 is smooth haze, 1 is torn into wisps. */
  noise: number;
  /** Heavy chemical vapour is sampled as one bank of overlapping bodies. */
  vapour?: boolean;
  seed: number;
  /** For a torus: major radius around Y, and angle rolled around its tube. */
  ring?: number;
  roll?: number;
  /** For a trail: vector from the midpoint to one end. radii.x is the tube radius. */
  axis?: THREE.Vector3;
  /** Used only to bound the screen space occupied by the cast shadow. */
  groundY?: number;
}

export const MAX_BODIES = 256;
// A mushroom, ground radiation and the launch trail can occupy one tile.
// Share the budget between direct intersections and projected illumination.
const PER_TILE = 96;
const MAX_FIRES = 8;
const COLUMNS = 32;
const ROWS = 20;
const TILES = COLUMNS * ROWS;

interface Bounds {
  left: number;
  right: number;
  bottom: number;
  top: number;
}

interface ProjectedBody {
  body: GasBody;
  gas: Bounds | null;
  shade: Bounds | null;
  glow: Bounds | null;
  score: number;
}

// Optical mass = extinction coefficient times occupied volume. The radii
// and tint are independent of how many input puffs described the same bank.
function measure(r: THREE.Vector3): number {
  return r.x * r.y * r.z / Math.max(.05, Math.min(r.x, r.y, r.z));
}

function merge(a: GasBody, b: GasBody): GasBody {
  const ma = measure(a.radii) * a.density, mb = measure(b.radii) * b.density;
  const t = mb / Math.max(.00001, ma + mb);
  const d = a.center.clone().sub(b.center);
  const spread = .32 * Math.hypot(d.x, d.z);
  const radii = a.radii.clone().lerp(b.radii, t);
  radii.x += spread;
  radii.z += spread;
  radii.y += .32 * Math.abs(d.y);
  return {
    center: a.center.clone().lerp(b.center, t), radii, color: a.color.clone().lerp(b.color, t),
    emission: a.emission.clone().lerp(b.emission, t), density: (ma + mb) / measure(radii),
    noise: a.noise + (b.noise - a.noise) * t, seed: a.seed, vapour: a.vapour,
    groundY: Math.min(a.groundY ?? a.center.y, b.groundY ?? b.center.y),
  };
}

// Wake segments arrive newest first. In a crowded salvo, combine consecutive
// nearly straight lengths of the same wake before thinning unrelated clouds.
function joinWake(a: GasBody, b: GasBody): GasBody | undefined {
  if (!a.axis || !b.axis || a.seed !== b.seed) return;
  const la = a.axis.length(), lb = b.axis.length();
  if (la + lb > 60 || a.axis.dot(b.axis) < .95 * la * lb) return;
  const tail = a.center.clone().sub(a.axis);
  const head = b.center.clone().add(b.axis);
  if (tail.distanceToSquared(head) > .01) return;
  const from = b.center.clone().sub(b.axis), to = a.center.clone().add(a.axis);
  const axis = to.clone().sub(from).multiplyScalar(.5);
  if (axis.lengthSq() < .001) return;
  // Extinction times the capsule volume, with the common 4 pi / 3 removed.
  const mass = (r: number, length: number) => r * (r + 1.5 * length);
  const ma = a.density * mass(a.radii.x, la), mb = b.density * mass(b.radii.x, lb);
  const t = mb / (ma + mb);
  const radius = THREE.MathUtils.lerp(a.radii.x, b.radii.x, t);
  return { ...a, axis, center: from.add(axis), radii: new THREE.Vector3(radius, radius, radius),
    density: (ma + mb) / mass(radius, axis.length()), color: a.color.clone().lerp(b.color, t),
    emission: a.emission.clone().lerp(b.emission, t), noise: THREE.MathUtils.lerp(a.noise, b.noise, t),
    groundY: Math.min(a.groundY ?? a.center.y, b.groundY ?? b.center.y) };
}

// Join nearby, like-sized puffs after culling. Preserve rings, trails and
// chemical vapour as distinct media. No change to simulation or input order.
export function fitGasBodies(bodies: readonly GasBody[]): readonly GasBody[] {
  let result = bodies;
  for (let cell = 10; result.length > MAX_BODIES && cell < 400; cell *= 1.6) {
    const bins = new Map<string, number>();
    const joined: GasBody[] = [];
    for (let i = 0; i < result.length; i++) {
      const b = result[i];
      const { x, y, z } = b.center;
      if (b.axis && i + 1 < result.length) {
        const segment = joinWake(b, result[i + 1]);
        if (segment) {
          joined.push(segment);
          ++i;
          continue;
        }
      }
      if (b.ring || b.axis || Math.max(b.radii.x, b.radii.y, b.radii.z) > cell * 2.5) {
        joined.push(b);
        continue;
      }
      const key = [Math.floor(x / cell), Math.floor(y / cell), Math.floor(z / cell), b.vapour ? 1 : 0].join(':');
      const old = bins.get(key);
      const near = old === undefined ? undefined : joined[old];
      if (old === undefined || !near || near.center.distanceToSquared(b.center) > (near.radii.x + b.radii.x) ** 2) {
        bins.set(key, joined.length);
        joined.push(b);
      } else joined[old] = merge(near, b);
    }
    result = joined;
  }
  if (result.length <= MAX_BODIES) return result;
  const weight = (b: GasBody) => b.density * measure(b.radii) * (1 + (b.ring ?? 0) / b.radii.x);
  return result.slice().sort((a, b) => weight(b) - weight(a)).slice(0, MAX_BODIES);
}

// Periodic 3-D Worley noise. Splat each feature's squared distance into
// its neighbourhood, avoiding a 27-cell search at every voxel. The three
// scales occupy one filtered texture so a single fetch gives several octaves.
function billows(): THREE.Data3DTexture {
  const size = 64;
  const voxels = new Uint8Array(size ** 3 * 2);
  const nearest = new Float32Array(size ** 3);
  let seed = 27217;
  const rand = () => (seed = (Math.imul(1664525, seed) + 1013904223) >>> 0) / 4294967296;
  for (let channel = 0; channel < 3; ++channel) {
    const cells = 4 << channel;
    const step = size / cells;
    nearest.fill(step * step);
    for (let cell = 0; cell < cells ** 3; ++cell) {
      const cx = ((cell % cells) + rand()) * step;
      const cy = ((Math.floor(cell / cells) % cells) + rand()) * step;
      const cz = (Math.floor(cell / (cells * cells)) + rand()) * step;
      for (let z = Math.ceil(cz - step); z < cz + step; ++z) {
        for (let y = Math.ceil(cy - step); y < cy + step; ++y) {
          const base = ((z & (size - 1)) * size + (y & (size - 1))) * size;
          const dyz = (z - cz) ** 2 + (y - cy) ** 2;
          for (let x = Math.ceil(cx - step); x < cx + step; ++x) {
            const i = base + (x & (size - 1));
            nearest[i] = Math.min(nearest[i], dyz + (x - cx) ** 2);
          }
        }
      }
    }
    for (let i = 0; i < nearest.length; ++i) {
      // Both billow samples weight the two fine octaves about 70:30.
      // Premix them into G, leaving the broad envelope independent in R.
      const v = THREE.MathUtils.clamp((0.88 - Math.sqrt(nearest[i]) / step) * 336, 0, 255);
      if (channel < 2) voxels[i * 2 + channel] = v;
      else voxels[i * 2 + 1] = Math.round(.7 * voxels[i * 2 + 1] + .3 * v);
    }
  }
  const texture = new THREE.Data3DTexture(voxels, size, size, size);
  texture.format = THREE.RGFormat;
  texture.wrapS = texture.wrapT = texture.wrapR = THREE.RepeatWrapping;
  texture.magFilter = THREE.LinearFilter;
  texture.minFilter = THREE.LinearMipmapLinearFilter;
  texture.generateMipmaps = true;
  texture.needsUpdate = true;
  return texture;
}

// Three r175 generates mipmaps for 2D slices, not whole WebGPU volumes.
// Average all eight voxels for the coarser shadow and long-step samples.
export function volumeMip(source: THREE.Data3DTexture): THREE.Data3DTexture {
  const size = source.image.width;
  const half = size / 2;
  const src = source.image.data as Uint8Array;
  const dst = new Uint8Array(half ** 3 * 2);
  let i = 0;
  for (let z = 0; z < size; z += 2) for (let y = 0; y < size; y += 2) for (let x = 0; x < size; x += 2) {
    for (let channel = 0; channel < 2; channel++) {
      const at = ((z * size + y) * size + x) * 2 + channel;
      const plane = (j: number) => src[j] + src[j + 2] + src[j + size * 2] + src[j + size * 2 + 2];
      dst[i++] = Math.round((plane(at) + plane(at + size * size * 2)) / 8);
    }
  }
  const mip = new THREE.Data3DTexture(dst, half, half, half);
  mip.format = THREE.RGFormat;
  mip.wrapS = mip.wrapT = mip.wrapR = THREE.RepeatWrapping;
  mip.minFilter = mip.magFilter = THREE.LinearFilter;
  mip.needsUpdate = true;
  return mip;
}

export class CombatVolumes {
  detail = 2;
  private readonly target = new THREE.WebGLRenderTarget(1, 1, { type: THREE.HalfFloatType, depthBuffer: false });
  private readonly scene = new THREE.Scene();
  private readonly shape = new THREE.InstancedBufferGeometry();
  private readonly tiles = new THREE.InstancedBufferAttribute(new Float32Array(TILES * 2), 2);
  private readonly tileCounts = new Uint8Array(TILES);
  private readonly ids = new Uint8Array(PER_TILE * TILES * 2);
  private readonly bodyData = new Float32Array(5 * 4 * MAX_BODIES);
  private readonly candidates = new THREE.DataTexture(this.ids, PER_TILE, TILES, THREE.RGFormat);
  private readonly fields = new THREE.DataTexture(this.bodyData, 5, MAX_BODIES, THREE.RGBAFormat, THREE.FloatType);
  private readonly visible: ProjectedBody[] = [];
  private readonly fires = Array.from({ length: MAX_FIRES }, () => new THREE.Vector4());
  private readonly colors = Array.from({ length: MAX_FIRES }, () => new THREE.Vector4());
  private readonly sun = new THREE.Vector3();
  private readonly savedColor = new THREE.Color();
  private readonly shader: THREE.ShaderMaterial;
  private noise?: THREE.Data3DTexture;

  constructor() {
    this.tiles.setUsage(THREE.DynamicDrawUsage);
    this.shape.setAttribute('position', new THREE.Float32BufferAttribute([0, 0, 0, 1, 0, 0, 0, 1, 0, 1, 1, 0], 3));
    this.shape.setAttribute('tile', this.tiles);
    this.shape.setIndex([0, 1, 2, 2, 1, 3]);
    this.shader = new THREE.ShaderMaterial({
      glslVersion: THREE.GLSL3,
      defines: { TILE_COLUMNS: COLUMNS, TILE_ROWS: ROWS, MAX_FIRES },
      uniforms: {
        uBodies: { value: this.fields }, uCandidates: { value: this.candidates },
        uSceneDepth: { value: null }, uBillows: { value: null },
        uSteps: { value: 34 }, uNight: { value: 0 }, uFireCount: { value: 0 },
        uFirePositions: { value: this.fires }, uFireColors: { value: this.colors },
        uSun: { value: this.sun }, uTime: { value: 0 },
        uInvProjection: { value: null }, uCameraWorld: { value: null },
        uSize: { value: new THREE.Vector2() },
      },
      vertexShader: gasVertex,
      fragmentShader: gasFragment,
      depthTest: false, depthWrite: false, toneMapped: false, blending: THREE.NoBlending,
    });
    const mesh = new THREE.Mesh(this.shape, this.shader);
    mesh.frustumCulled = false;
    this.scene.add(mesh);
  }

  private project(b: GasBody, camera: THREE.PerspectiveCamera, width: number, height: number): void {
    const { radii: r, center: p, axis, ring = 0 } = b;
    if (!(b.density > 0.002 && r.x > 0 && r.y > 0 && r.z > 0)) return;
    const view = camera.matrixWorldInverse.elements;
    const projection = camera.projectionMatrix.elements;
    const ex = axis ? Math.abs(axis.x) + r.x : r.x + ring;
    const ey = axis ? Math.abs(axis.y) + r.x : r.y;
    const ez = axis ? Math.abs(axis.z) + r.x : ring > 0 ? r.x + ring : r.z;
    const centerX = view[0] * p.x + view[4] * p.y + view[8] * p.z + view[12];
    const centerY = view[1] * p.x + view[5] * p.y + view[9] * p.z + view[13];
    const centerZ = -(view[2] * p.x + view[6] * p.y + view[10] * p.z + view[14]);
    // Exact support in each camera axis: the trail endpoints plus a sphere,
    // the ring's major circle plus its tube, or an ordinary ellipsoid.
    const support = (i: number) => {
      const x = view[i], y = view[i + 4], z = view[i + 8];
      if (axis) return Math.abs(x * axis.x + y * axis.y + z * axis.z) + r.x;
      return Math.hypot(r.x * x, r.y * y, (ring ? r.x : r.z) * z) + ring * Math.hypot(x, z);
    };
    const bounds = (x: number, y: number, z: number, dx: number, dy: number, dz: number): Bounds | null => {
      const near = Math.max(camera.near, z - dz), far = z + dz;
      if (far < camera.near || near > camera.far) return null;
      const u = (v: number) => 0.5 + 0.5 * (v * projection[0] - projection[8]);
      const v = (v: number) => 0.5 + 0.5 * (v * projection[5] - projection[9]);
      const left = Math.max(0, u((x - dx) / (x - dx < 0 ? near : far)) - 1 / width);
      const right = Math.min(1, u((x + dx) / (x + dx > 0 ? near : far)) + 1 / width);
      const bottom = Math.max(0, v((y - dy) / (y - dy < 0 ? near : far)) - 1 / height);
      const top = Math.min(1, v((y + dy) / (y + dy > 0 ? near : far)) + 1 / height);
      if (!(left < right && bottom < top)) return null;
      return { left: Math.floor(left * COLUMNS), right: Math.ceil(right * COLUMNS),
        bottom: Math.floor(bottom * ROWS), top: Math.ceil(top * ROWS) };
    };
    const gas = bounds(centerX, centerY, centerZ, support(0), support(1), support(2));
    const peak = Math.max(b.emission.r, b.emission.g, b.emission.b);
    const lightRadius = Math.max(r.x, r.y, r.z) * 2.6;
    const glow = peak > 0.001 ? bounds(centerX, centerY, centerZ, lightRadius, lightRadius, lightRadius) : null;

    // Project the shadow onto the receiver plane with generous height padding
    // for uneven ground and roofs. Keep this separate from the visible gas:
    // a high plume needn't run a full ray march on the ground in between.
    const ground = b.groundY ?? Math.min(0, p.y - ey);
    const lift = Math.min(20, Math.max(5, ey));
    const drop = Math.max(0, p.y - ground);
    const sx = this.sun.x / Math.max(0.15, this.sun.y), sz = this.sun.z / Math.max(0.15, this.sun.y);
    const offset = (i: number) => drop * (view[i] * sx + view[i + 4] + view[i + 8] * sz);
    const penumbra = (i: number) => Math.abs(view[i]) * (ex + (ey + lift) * Math.abs(sx))
      + Math.abs(view[i + 4]) * lift + Math.abs(view[i + 8]) * (ez + (ey + lift) * Math.abs(sz));
    const shade = bounds(centerX - offset(0), centerY - offset(1), centerZ + offset(2),
      penumbra(0), penumbra(1), penumbra(2));
    if (!gas && !shade && !glow) return;
    this.visible.push({ body: b, gas, shade, glow, score: b.density * (1 + peak) * Math.min(r.x, r.y, r.z) });
  }

  private mark(bounds: Bounds | null, id: number, flags: number): void {
    if (!bounds) return;
    const { left, right, bottom, top } = bounds;
    for (let y = bottom; y < top; ++y) {
      for (let x = left; x < right; ++x) {
        const tile = y * COLUMNS + x;
        const offset = 2 * tile * PER_TILE;
        const n = this.tileCounts[tile];
        let slot = n;
        if (flags !== 1) {
          // A tile can hold both a view ray and the body's shadow or firelight.
          for (let i = 0; i < n; ++i) {
            if (this.ids[offset + 2 * i] === id) { slot = i; break; }
          }
        }
        if (slot >= PER_TILE) continue;
        const index = offset + 2 * slot;
        if (slot === n) {
          this.tileCounts[tile]++;
          this.ids[index] = id;
          this.ids[index + 1] = 0;
        }
        this.ids[index + 1] |= flags;
      }
    }
  }

  private upload(): void {
    this.tileCounts.fill(0);
    // If a battle overflows a tile, retain its strongest contributors. Put
    // all view rays first so distant cast shadows cannot evict actual smoke.
    this.visible.sort((a, b) => b.score - a.score);
    const count = Math.min(MAX_BODIES, this.visible.length);
    for (let i = 0; i < count; ++i) {
      const { body: b, gas } = this.visible[i];
      const { center, radii: r, color, emission, axis } = b;
      const offset = i * 20;
      const a = this.bodyData;
      center.toArray(a, offset);
      a[offset + 3] = b.ring ?? 0;
      r.toArray(a, offset + 4);
      a[offset + 7] = b.density / Math.max(0.05, axis ? r.x : Math.min(r.x, r.y, r.z));
      color.toArray(a, offset + 8);
      a[offset + 11] = b.vapour ? 2 : THREE.MathUtils.clamp(b.noise, 0, 1);
      emission.toArray(a, offset + 12);
      a[offset + 15] = b.seed % 4096;
      a[offset + 16] = axis?.x ?? 0;
      a[offset + 17] = axis?.y ?? 0;
      a[offset + 18] = axis?.z ?? 0;
      a[offset + 19] = b.roll ?? 0;
      this.mark(gas, i, 1);
    }
    for (let i = 0; i < count; ++i) {
      this.mark(this.visible[i].shade, i, 2);
      this.mark(this.visible[i].glow, i, 4);
    }
    let instances = 0;
    for (let i = 0; i < TILES; ++i) {
      if (this.tileCounts[i]) this.tiles.setXY(instances++, i, this.tileCounts[i]);
    }
    this.shape.instanceCount = instances;
    this.tiles.clearUpdateRanges();
    this.tiles.addUpdateRange(0, instances * 2);
    this.tiles.needsUpdate = this.candidates.needsUpdate = this.fields.needsUpdate = true;
  }

  // Gather adjacent burning gas into lights for the surrounding smoke.
  // Work in linear radiance. Area, heat and optical depth weight each light.
  private firelight(night: boolean): number {
    const groups: { center: THREE.Vector3; power: number; radiance: THREE.Color; radius: number }[] = [];
    for (const { body } of this.visible) {
      const { emission, center, radii, density } = body;
      const heat = Math.max(emission.r, emission.g, emission.b);
      if (heat < .1) continue;
      const radius = Math.max(radii.x, radii.y, radii.z) + (body.ring ?? 0);
      const power = heat * heat * radius * radius * Math.min(1, density);
      let nearest = -1, distance = Infinity;
      for (let i = 0; i < groups.length; i++) {
        const d = groups[i].center.distanceTo(center);
        if (d < distance) { distance = d; nearest = i; }
      }
      const g = groups[nearest];
      if (g && distance < 1.1 * (g.radius + radius)) {
        const t = power / (power + g.power);
        g.center.lerp(center, t);
        g.radiance.lerp(emission, t);
        g.power += power;
        g.radius = Math.max(g.radius, radius);
      } else if (groups.length < MAX_FIRES) {
        groups.push({ center: center.clone(), power, radius, radiance: emission.clone() });
      }
    }
    for (const [i, g] of groups.entries()) {
      const { r, g: green, b } = g.radiance;
      const peak = Math.max(r, green, b);
      const size = Math.min(g.radius * 2.5, Math.sqrt(g.power) / peak);
      const factor = (night ? .72 : .52) / (1 + peak * .20);
      this.fires[i].set(g.center.x, g.center.y, g.center.z, size * size);
      this.colors[i].set(r * factor, green * factor, b * factor, 1 / Math.max(.01, (size * (night ? 5.5 : 3.8)) ** 2));
    }
    return groups.length;
  }

  // Both graphics backends consume the same packed bodies, tile masks and fire lights.
  prepare(camera: THREE.PerspectiveCamera, width: number, height: number,
    bodies: readonly GasBody[], sunDir: THREE.Vector3, night: boolean, native = false) {
    this.visible.length = 0;
    if (bodies.length === 0) return null;

    const profile = profiles[this.detail];
    const pixels = native ? profile.gas : Math.min(360000, profile.gas);
    const scale = Math.min(native ? profile.scale : Math.min(.5, profile.scale), Math.sqrt(pixels / (width * height)));
    const w = Math.max(1, Math.round(width * scale)), h = Math.max(1, Math.round(height * scale));
    this.sun.copy(sunDir).normalize();
    for (const body of bodies) this.project(body, camera, w, h);
    if (this.visible.length > MAX_BODIES) {
      const joined = fitGasBodies(this.visible.map(p => p.body));
      this.visible.length = 0;
      for (const body of joined) this.project(body, camera, w, h);
    }
    if (!this.visible.length) return null;
    this.upload();

    this.noise ??= billows();
    return { w, h, steps: profile.steps, columns: COLUMNS, rows: ROWS, counts: this.tileCounts,
      noise: this.noise, fields: this.fields, candidates: this.candidates, sun: this.sun,
      fireCount: this.firelight(night), fires: this.fires, colors: this.colors };
  }

  /** Premultiplied linear HDR in a borrowed target, valid until the next render. */
  render(renderer: THREE.WebGLRenderer, camera: THREE.PerspectiveCamera, depth: THREE.DepthTexture,
    bodies: readonly GasBody[], timeSeconds: number, sunDir: THREE.Vector3, night = false): THREE.Texture | null {
    const prepared = this.prepare(camera, depth.image.width, depth.image.height, bodies, sunDir, night);
    if (!prepared) return null;
    const { w, h, fireCount } = prepared;
    this.target.setSize(w, h);
    const u = this.shader.uniforms;
    u.uSteps.value = Math.min(34, prepared.steps);
    u.uNight.value = night ? 1 : 0;
    u.uFireCount.value = fireCount;
    u.uSceneDepth.value = depth;
    u.uBillows.value = this.noise;
    u.uInvProjection.value = camera.projectionMatrixInverse;
    u.uCameraWorld.value = camera.matrixWorld;
    u.uTime.value = timeSeconds;
    u.uSize.value.set(w, h);

    const previous = renderer.getRenderTarget();
    const face = renderer.getActiveCubeFace(), mip = renderer.getActiveMipmapLevel();
    const autoClear = renderer.autoClear;
    const alpha = renderer.getClearAlpha();
    renderer.getClearColor(this.savedColor);
    try {
      renderer.autoClear = false;
      renderer.setRenderTarget(this.target);
      renderer.setClearColor(0, 0);
      renderer.clear(true, false, false);
      renderer.render(this.scene, camera);
      return this.target.texture;
    } finally {
      renderer.setRenderTarget(previous, face, mip);
      renderer.setClearColor(this.savedColor, alpha);
      renderer.autoClear = autoClear;
    }
  }

  dispose(): void {
    this.target.dispose();
    this.shape.dispose();
    this.shader.dispose();
    this.noise?.dispose();
    this.candidates.dispose();
    this.fields.dispose();
  }
}
