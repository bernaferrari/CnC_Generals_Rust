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
const PER_TILE = 48;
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

// Periodic 3-D Worley noise. Splat each feature's squared distance into
// its neighbourhood, avoiding a 27-cell search at every voxel. The three
// scales occupy one filtered texture so a single fetch gives several octaves.
function billows(): THREE.Data3DTexture {
  const size = 64;
  const voxels = new Uint8Array(size ** 3 * 4);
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
      voxels[i * 4 + channel] = THREE.MathUtils.clamp((0.88 - Math.sqrt(nearest[i]) / step) * 336, 0, 255);
    }
  }
  const texture = new THREE.Data3DTexture(voxels, size, size, size);
  texture.wrapS = texture.wrapT = texture.wrapR = THREE.RepeatWrapping;
  texture.magFilter = THREE.LinearFilter;
  texture.minFilter = THREE.LinearMipmapLinearFilter;
  texture.generateMipmaps = true;
  texture.needsUpdate = true;
  return texture;
}

export class CombatVolumes {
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
      defines: { TILE_COLUMNS: COLUMNS, TILE_ROWS: ROWS },
      uniforms: {
        uBodies: { value: this.fields }, uCandidates: { value: this.candidates },
        uSceneDepth: { value: null }, uBillows: { value: null },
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

  /** Premultiplied linear HDR in a borrowed target, valid until the next render. */
  render(renderer: THREE.WebGLRenderer, camera: THREE.PerspectiveCamera, depth: THREE.DepthTexture,
    bodies: readonly GasBody[], timeSeconds: number, sunDir: THREE.Vector3): THREE.Texture | null {
    this.visible.length = 0;
    if (bodies.length === 0) return null;
    const { width, height } = depth.image;
    const scale = Math.min(0.5, Math.sqrt(360000 / (width * height)));
    const w = Math.max(1, Math.round(width * scale)), h = Math.max(1, Math.round(height * scale));
    this.sun.copy(sunDir).normalize();
    for (const body of bodies) this.project(body, camera, w, h);
    if (!this.visible.length) return null;
    this.upload();

    this.noise ??= billows();
    this.target.setSize(w, h);
    const u = this.shader.uniforms;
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
