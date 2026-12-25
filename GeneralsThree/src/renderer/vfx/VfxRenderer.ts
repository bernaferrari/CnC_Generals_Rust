// Real-time VFX subsystem: instanced billboard particles (fire, smoke, sparks,
// explosions), camera-aligned laser beams & tracers, projectile meshes, and
// procedural/authored sky dome.

import * as THREE from 'three';
import { CombatSprites, missileGeometry } from './CombatSprites.ts';
import { missileScale } from './CombatHistory.ts';
import type { CombatScene } from './CombatScene.ts';
import type { InstancedW3DHandle, W3DModelCache } from '../../assets/W3DModelCache.ts';
import type {
  WireEvent,
  WireLaserBeam,
  WireObject,
  WireParticleSystem,
  WireProjectile,
  WireProjectileStream,
  WireSceneLine,
  WireWorld,
} from '../../protocol/types.ts';

type ParticleKind = 'smoke' | 'dust' | 'debris' | 'flame' | 'flash' | 'spark';
type SpriteKind = 'smoke' | 'glow' | 'beam';
const MAX_PARTICLES = 600;

interface LiveParticle {
  x: number;
  y: number;
  z: number;
  vx: number;
  vy: number;
  vz: number;
  age: number;
  life: number;
  sizeStart: number;
  sizeEnd: number;
  kind: ParticleKind;
  rotation: number;
  depth: number;
}

// A soft-edged beam cross section, a hot core with a wide halo, and a
// billowing silhouette for alpha-blended dust. No canvas needed.
function spriteTexture(kind: SpriteKind): THREE.DataTexture {
  const n = 64;
  const width = kind === 'beam' ? 1 : n;
  const bytes = new Uint8Array(width * n * 4).fill(255);
  for (let y = 0; y < n; y++) {
    for (let x = 0; x < width; x++) {
      const u = (x + 0.5) * 2 / width - 1;
      const v = (y + 0.5) * 2 / n - 1;
      const r2 = u * u + v * v;
      const index = (y * width + x) * 4;
      let opacity: number;
      if (kind === 'smoke') {
        const curl = Math.sin(7 * u + 2 * Math.cos(v * 8)) * Math.cos(9 * v + u * 5)
          + 0.5 * Math.sin(u * 15 - v * 11) * Math.cos(v * 17 + u * 12);
        const fine = Math.sin(27 * u + 5 * curl) * Math.cos(31 * v - 3 * curl)
          + 0.43 * Math.cos(51 * v + u * 60 + 5 * curl);
        const shade = Math.max(0.25, Math.min(1, 0.69 + 0.22 * v + 0.18 * curl + 0.11 * fine));
        bytes.fill(Math.round(255 * shade), index, index + 3);
        opacity = (1 - THREE.MathUtils.smoothstep(r2 + 0.16 * curl + 0.045 * fine, 0.04, 0.94))
          * (0.74 + 0.14 * curl + 0.09 * fine);
      } else if (kind === 'glow') {
        opacity = (0.68 * Math.exp(-8 * r2) + 0.32 * Math.exp(-2 * r2)) * Math.max(0, 1 - r2);
      } else {
        opacity = Math.max(0, 1 - v * v) ** 2;
      }
      bytes[index + 3] = Math.round(255 * THREE.MathUtils.clamp(opacity, 0, 1));
    }
  }
  const tex = new THREE.DataTexture(bytes, width, n);
  tex.magFilter = THREE.LinearFilter;
  tex.minFilter = THREE.LinearMipmapLinearFilter;
  tex.generateMipmaps = true;
  tex.needsUpdate = true;
  return tex;
}

class SpriteBatch {
  readonly mesh: THREE.InstancedMesh<THREE.PlaneGeometry, THREE.MeshBasicMaterial>;
  private readonly colors: THREE.InstancedBufferAttribute;

  constructor(kind: SpriteKind, readonly capacity: number) {
    const geometry = new THREE.PlaneGeometry();
    // Instance RGBA (instead of Three's RGB instanceColor) lets smoke fade
    // without darkening its albedo or forcing it through additive blending.
    this.colors = new THREE.InstancedBufferAttribute(new Float32Array(capacity * 4), 4);
    this.colors.setUsage(THREE.DynamicDrawUsage);
    geometry.setAttribute('color', this.colors);
    const material = new THREE.MeshBasicMaterial({
      map: spriteTexture(kind),
      vertexColors: true,
      transparent: true,
      depthWrite: false,
      blending: kind === 'smoke' ? THREE.NormalBlending : THREE.AdditiveBlending,
      side: kind === 'beam' ? THREE.DoubleSide : THREE.FrontSide,
      forceSinglePass: true,
    });
    this.mesh = new THREE.InstancedMesh(geometry, material, capacity);
    this.mesh.name = 'vfx-' + kind;
    this.mesh.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
    this.mesh.frustumCulled = false;
    this.mesh.renderOrder = kind === 'beam' ? 5 : kind === 'glow' ? 4 : 3;
    this.mesh.count = 0;
    this.mesh.visible = false;
  }

  add(matrix: THREE.Matrix4, r: number, g: number, b: number, alpha: number): void {
    if (this.mesh.count >= this.capacity) return;
    const i = this.mesh.count++;
    this.mesh.setMatrixAt(i, matrix);
    this.colors.setXYZW(i, r, g, b, alpha);
  }

  flush(): void {
    this.mesh.visible = this.mesh.count > 0;
    if (!this.mesh.visible) return;
    for (const attr of [this.mesh.instanceMatrix, this.colors]) {
      attr.clearUpdateRanges();
      attr.addUpdateRange(0, attr.itemSize * this.mesh.count);
      attr.needsUpdate = true;
    }
  }

  dispose(): void {
    this.mesh.removeFromParent();
    this.mesh.dispose();
    this.mesh.geometry.dispose();
    this.mesh.material.map?.dispose();
    this.mesh.material.dispose();
  }
}

// Same basis as ProjectileRenderInput::flight_matrix. The authored W3D nose
// is +X, while our generated cone and missile have a +Z nose.
export function poseProjectile(root: THREE.Object3D, pr: WireProjectile, procedural = false): void {
  root.position.set(...pr.position);
  let [x, y, z] = pr.velocity;
  if (!(x * x + y * y + z * z > 1e-10)) {
    x = pr.targetPosition[0] - pr.position[0];
    y = pr.targetPosition[1] - pr.position[1];
    z = pr.targetPosition[2] - pr.position[2];
  }
  const horizontal = Math.hypot(x, z);
  root.rotation.set(0, horizontal > 1e-6 ? Math.atan2(-z, x) : 0,
    Math.atan2(y, horizontal) || 0, 'YXZ');
  if (procedural) root.rotateY(Math.PI / 2);
  const scale = pr.meshScale ?? 1;
  root.scale.setScalar(Number.isFinite(scale) && scale > 0 ? scale : 1);
}

export class VfxRenderer {
  readonly group = new THREE.Group();
  private skyMesh: THREE.Mesh | null = null;
  useStandardMaterials = false;
  private readonly particles: LiveParticle[] = [];
  private readonly smoke = new SpriteBatch('smoke', 2400);
  private readonly glow = new SpriteBatch('glow', 3200);
  private readonly combatSprites = new CombatSprites(this.glow, this.smoke);
  private beams = new SpriteBatch('beam', 64);
  private readonly translucent: LiveParticle[] = [];
  private readonly dummy = new THREE.Object3D();
  private readonly beamDir = new THREE.Vector3();
  private readonly beamSide = new THREE.Vector3();
  private readonly eye = new THREE.Vector3();
  private readonly mid = new THREE.Vector3();
  private readonly beamMatrix = new THREE.Matrix4();
  private readonly projectileGroup = new THREE.Group();
  private readonly missiles = new THREE.InstancedMesh(missileGeometry(),
    new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.48, metalness: 0.18 }), 256);
  private readonly activeProjIds = new Set<number>();
  private readonly actorIds = new Set<number>();
  private readonly projGeo = new THREE.ConeGeometry(1.1, 4.8, 6);
  private readonly projMat = new THREE.MeshBasicMaterial({ color: 0xffe08a });
  private readonly projHandles = new Map<number, { key: string; handle: InstancedW3DHandle }>();
  private readonly projReady = new Map<string, import('../../protocol/types.ts').WireW3DModel>();
  private readonly projLoading = new Set<string>();
  private readonly projFailed = new Set<string>();
  private emitterAccum = 0;

  constructor(private readonly modelCache?: W3DModelCache) {
    this.group.name = 'vfx-root';
    this.projGeo.rotateX(Math.PI / 2);

    this.missiles.name = 'vfx-missiles';
    this.missiles.frustumCulled = false;
    this.missiles.count = 0;
    this.missiles.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
    this.group.add(this.missiles, this.beams.mesh, this.projectileGroup, this.smoke.mesh, this.glow.mesh);
  }

  get particleCount(): number {
    return this.smoke.mesh.count + this.glow.mesh.count;
  }

  buildSky(world: WireWorld, sunDirection: THREE.Vector3): void {
    this.resetEffects();
    if (this.skyMesh) {
      this.group.remove(this.skyMesh);
      this.skyMesh.geometry.dispose();
      (this.skyMesh.material as THREE.Material).dispose();
      this.skyMesh = null;
    }

    if (this.useStandardMaterials) {
      return;
    }

    const topColor = world.isNight ? new THREE.Color(0x091326) : world.isSnow ? new THREE.Color(0x7d99b8) : new THREE.Color(0x28568c);
    const horizonColor = world.isNight ? new THREE.Color(0x1b2b44) : new THREE.Color(...world.fog.color);
    const geo = new THREE.SphereGeometry(2800, 24, 16);
    const mat = new THREE.ShaderMaterial({
      side: THREE.BackSide,
      depthWrite: false,
      uniforms: {
        uTop: { value: topColor },
        uHorizon: { value: horizonColor },
        uSunDir: { value: sunDirection },
        uSunColor: { value: new THREE.Vector3(...world.lighting.sunColor) },
      },
      vertexShader: /* glsl */ `
        varying vec3 vDir;
        void main() {
          vDir = normalize(position);
          gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
        }
      `,
      fragmentShader: /* glsl */ `
        precision highp float;
        uniform vec3 uTop;
        uniform vec3 uHorizon;
        uniform vec3 uSunDir;
        uniform vec3 uSunColor;
        varying vec3 vDir;
        void main() {
          float h = clamp(vDir.y, 0.0, 1.0);
          vec3 sky = mix(uHorizon, uTop, pow(h, 0.55));
          float sunDot = max(dot(normalize(vDir), normalize(uSunDir)), 0.0);
          sky += uSunColor * pow(sunDot, 160.0) * 0.85;
          sky += uSunColor * pow(sunDot, 14.0) * 0.16;
          gl_FragColor = vec4(sky, 1.0);
          #include <tonemapping_fragment>
          #include <colorspace_fragment>
        }
      `,
    });
    this.skyMesh = new THREE.Mesh(geo, mat);
    this.skyMesh.renderOrder = -10;
    this.group.add(this.skyMesh);
  }

  ingestEvents(events: WireEvent[], systems: WireParticleSystem[], dt: number): void {
    for (const ev of events) {
      if (ev.kind === 'particleSpawned' && ev.position) this.spawnBurst(...ev.position, 20, ev.templateName ?? '');
    }

    this.emitterAccum += dt;
    if (this.emitterAccum < 0.08) return;
    this.emitterAccum %= 0.08;
    for (const sys of systems) {
      if (!sys.active) continue;
      const label = sys.kind + ' ' + sys.templateName;
      const dust = /dust|sand|dirt/i.test(label);
      const fire = !dust && !/smoke/i.test(label) && /fire|burn|expl|flame/i.test(label);
      const [x, y, z] = sys.position;
      const jitter = () => (Math.random() - 0.5) * 6;
      if (fire) {
        this.spawnParticle('flame', x + jitter(), y + 2, z + jitter(), jitter(), 14 + Math.random() * 9, jitter(), 0.62, 13, 3);
        if (Math.random() < 0.35) this.spawnParticle('spark', x, y + 4, z, jitter() * 3, 28, jitter() * 3, 0.63, 1.6, 0.3);
        if (Math.random() > 0.45) continue;
      }
      this.spawnParticle(dust ? 'dust' : 'smoke', x + jitter(), y + (fire ? 10 : 2), z + jitter(),
        jitter() + 3, dust ? 3 : 11 + Math.random() * 7, jitter(), dust ? 0.7 : 1.9, 5, dust ? 13 : 24);
    }
  }

  spawnBurst(x: number, y: number, z: number, count: number, label = ''): void {
    const dust = /dust|sand|dirt/i.test(label);
    const smoke = /smoke|steam/i.test(label);
    const debris = /debris|rubble/i.test(label);
    const sparks = /spark/i.test(label);
    for (let i = 0; i < count; i++) {
      const theta = Math.random() * Math.PI * 2;
      const speed = 8 + Math.random() * 26;
      const vx = Math.cos(theta) * speed;
      const vz = Math.sin(theta) * speed;
      const vy = 8 + Math.random() * 25;
      if (dust || smoke || debris) {
        this.spawnParticle(dust ? 'dust' : debris ? 'debris' : 'smoke', x, y, z, vx * 0.62, dust ? vy * 0.35 : vy, vz * 0.62,
          0.65 + Math.random() * 0.75, debris ? 3 : 6, debris ? 1.5 : 21);
      } else if (sparks || i % 4 === 1) {
        this.spawnParticle('spark', x, y, z, vx * 2.4, vy * 1.6, vz * 2.4, 0.24 + Math.random() * 0.38, 2, 0.3);
      } else if (i === 0) {
        this.spawnParticle('flash', x, y, z, 0, 0, 0, 0.19, 18, 52);
      } else if (i % 3 === 0) {
        this.spawnParticle('smoke', x, y, z, vx * 0.55, vy * 0.7, vz * 0.55, 1.35 + Math.random() * 0.6, 7, 26);
      } else {
        this.spawnParticle('flame', x, y, z, vx, vy, vz, 0.40 + Math.random() * 0.45, 14, 22);
      }
    }
  }

  private spawnParticle(
    kind: ParticleKind, x: number, y: number, z: number, vx: number, vy: number, vz: number,
    life: number, sizeStart: number, sizeEnd: number,
  ): void {
    if (this.particles.length >= MAX_PARTICLES) this.particles.shift();
    this.particles.push({ kind, x, y, z, vx, vy, vz, age: 0, life, sizeStart, sizeEnd, rotation: Math.random() * 6.28, depth: 0 });
  }

  private updateParticles(dt: number, camera: THREE.Camera): void {
    this.glow.mesh.count = this.smoke.mesh.count = 0;
    this.translucent.length = 0;
    let live = 0;
    const view = camera.matrixWorldInverse.elements;
    for (const p of this.particles) {
      p.age += dt;
      if (p.age >= p.life) continue;
      this.particles[live++] = p;
      p.x += p.vx * dt;
      p.y += p.vy * dt;
      p.z += p.vz * dt;
      const t = p.age / p.life;
      const size = p.sizeStart + (p.sizeEnd - p.sizeStart) * t;
      if (p.kind === 'spark' || p.kind === 'debris') p.vy -= 65 * dt;
      if (p.kind === 'smoke' || p.kind === 'dust' || p.kind === 'debris') {
        p.depth = view[2] * p.x + view[6] * p.y + view[10] * p.z;
        this.translucent.push(p);
        continue;
      }

      this.dummy.position.set(p.x, p.y, p.z);
      this.dummy.quaternion.copy(camera.quaternion);
      if (p.kind === 'spark') {
        const dx = view[0] * p.vx + view[4] * p.vy + view[8] * p.vz;
        const dy = view[1] * p.vx + view[5] * p.vy + view[9] * p.vz;
        this.dummy.rotateZ(Math.atan2(dy, dx));
        this.dummy.scale.set(size + Math.min(8, Math.hypot(dx, dy) * 0.11), size, 1);
      } else {
        this.dummy.scale.set(size, size * (p.kind === 'flash' ? 1 : 1.25), 1);
      }
      this.dummy.updateMatrix();
      const hot = (1 - t) ** 2;
      if (p.kind === 'flash') this.glow.add(this.dummy.matrix, 6, 3.7, 1.7, hot);
      else this.glow.add(this.dummy.matrix, 2.1 + hot * 1.8, 0.09 + hot * 1.4, hot * 0.34, 1 - t);
    }
    this.particles.length = live;
    this.translucent.sort((a, b) => a.depth - b.depth);
    for (const p of this.translucent) {
      const t = p.age / p.life;
      const size = p.sizeStart + (p.sizeEnd - p.sizeStart) * t;
      const opacity = Math.min(1, t * 6) * (1 - t) ** 1.45;
      this.dummy.position.set(p.x, p.y, p.z);
      this.dummy.quaternion.copy(camera.quaternion);
      this.dummy.rotateZ(p.rotation + t * (p.kind === 'debris' ? 8 : 0.65));
      this.dummy.scale.set(size, size * (p.kind === 'debris' ? 0.48 : 1), 1);
      this.dummy.updateMatrix();
      if (p.kind === 'dust') this.smoke.add(this.dummy.matrix, 0.42, 0.30, 0.18, opacity * 0.48);
      else if (p.kind === 'debris') this.smoke.add(this.dummy.matrix, 0.075, 0.052, 0.04, opacity);
      else this.smoke.add(this.dummy.matrix, 0.085 + t * 0.15, 0.08 + t * 0.15, 0.085 + t * 0.15, opacity * 0.83);
    }

  }

  update(
    dt: number,
    camera: THREE.Camera,
    lasers: WireLaserBeam[],
    sceneLines: WireSceneLine[],
    streams: WireProjectileStream[],
    projectiles: WireProjectile[],
    combat?: CombatScene,
    spriteFallback = false,
    actors: readonly WireObject[] = [],
  ): void {
    this.skyMesh?.position.copy(camera.position);
    this.updateParticles(dt, camera);
    if (combat) this.combatSprites.update(camera, combat, spriteFallback);
    this.glow.flush();
    this.smoke.flush();
    let needed = sceneLines.length;
    for (const beam of lasers) needed += Math.max(1, beam.segments.length) * (beam.softEdge ? 2 : 1);
    for (const stream of streams) needed += Math.max(0, stream.points.length - 1);
    if (needed > this.beams.capacity) {
      this.beams.dispose();
      this.beams = new SpriteBatch('beam', THREE.MathUtils.ceilPowerOfTwo(needed));
      this.group.add(this.beams.mesh);
    }
    this.beams.mesh.count = 0;
    for (const beam of lasers) {
      const inner = beam.softEdge?.innerWidth ?? 1.8;
      if (beam.segments.length) {
        for (const s of beam.segments) {
          this.addBeam(camera, s.start, s.end, beam.innerColor, s.width || inner);
          if (beam.softEdge) this.addBeam(camera, s.start, s.end, beam.softEdge.outerColor, beam.softEdge.outerWidth);
        }
      } else {
        this.addBeam(camera, beam.from, beam.to, beam.innerColor, inner);
        if (beam.softEdge) this.addBeam(camera, beam.from, beam.to, beam.softEdge.outerColor, beam.softEdge.outerWidth);
      }
    }
    for (const line of sceneLines) this.addBeam(camera, line.start, line.end, line.color, line.width);
    for (const stream of streams) {
      for (let i = 0; i < stream.points.length - 1; i++) {
        this.addBeam(camera, stream.points[i], stream.points[i + 1], [1, 0.85, 0.55, 0.75], stream.width);
      }
    }
    this.beams.flush();

    this.missiles.count = 0;
    let fallbackCount = 0;
    const activeProjIds = this.activeProjIds;
    activeProjIds.clear();
    this.actorIds.clear();
    if (projectiles.length) for (const actor of actors) this.actorIds.add(actor.id);
    for (const pr of projectiles) {
      if (pr.modelHidden || this.actorIds.has(pr.id)) continue;

      const modelKey = pr.modelKey?.trim() ?? '';
      if (this.modelCache && modelKey) {
        const lowerKey = modelKey.toLowerCase();
        const existing = this.projHandles.get(pr.id);
        if (existing && existing.key !== lowerKey) {
          this.group.remove(existing.handle.root);
          existing.handle.dispose();
          this.projHandles.delete(pr.id);
        }
        activeProjIds.add(pr.id);
        if (existing && existing.key === lowerKey) {
          poseProjectile(existing.handle.root, pr);
          continue;
        }
        const proto = this.projReady.get(lowerKey);
        if (proto) {
          const handle = this.modelCache.buildHandleFromWire(proto, [0.95, 0.95, 0.95, 1], false);
          poseProjectile(handle.root, pr);
          this.projHandles.set(pr.id, { key: lowerKey, handle });
          this.group.add(handle.root);
          continue;
        }
        if (!this.projFailed.has(lowerKey) && !this.projLoading.has(lowerKey)) {
          this.projLoading.add(lowerKey);
          void this.modelCache.loadModelData(modelKey).then((data) => {
            this.projLoading.delete(lowerKey);
            if (data && data.meshes.length > 0) this.projReady.set(lowerKey, data);
            else this.projFailed.add(lowerKey);
          });
        }
      }
      const scale = missileScale(pr);
      if (scale > 0 && this.missiles.count < this.missiles.instanceMatrix.count) {
        poseProjectile(this.dummy, pr, true);
        this.dummy.scale.multiplyScalar(scale);
        this.dummy.updateMatrix();
        this.missiles.setMatrixAt(this.missiles.count++, this.dummy.matrix);
        continue;
      }
      let m = this.projectileGroup.children[fallbackCount++];
      if (!m) {
        m = new THREE.Mesh(this.projGeo, this.projMat);
        this.projectileGroup.add(m);
      }
      m.visible = true;
      poseProjectile(m, pr, true);
    }
    this.missiles.visible = this.missiles.count > 0;
    if (this.missiles.visible) {
      this.missiles.instanceMatrix.clearUpdateRanges();
      this.missiles.instanceMatrix.addUpdateRange(0, this.missiles.count * 16);
      this.missiles.instanceMatrix.needsUpdate = true;
    }
    for (let i = fallbackCount; i < this.projectileGroup.children.length; i++) {
      this.projectileGroup.children[i].visible = false;
    }
    for (const [id, entry] of this.projHandles) {
      if (!activeProjIds.has(id)) {
        this.group.remove(entry.handle.root);
        entry.handle.dispose();
        this.projHandles.delete(id);
      }
    }
  }

  private addBeam(
    camera: THREE.Camera,
    from: [number, number, number],
    to: [number, number, number],
    color: [number, number, number, number],
    width: number,
  ): void {
    if (color[3] <= 0 || width <= 0) return;
    const mid = this.mid.set(...from);
    const dir = this.beamDir.set(...to).sub(mid);
    if (dir.lengthSq() < 0.0001) return;
    mid.addScaledVector(dir, 0.5);
    const eye = this.eye.copy(camera.position).sub(mid).normalize();
    const side = this.beamSide.crossVectors(dir, eye);
    if (side.lengthSq() < 1e-8) side.setFromMatrixColumn(camera.matrixWorld, 0);
    side.normalize().multiplyScalar(width * 1.5);
    this.beamMatrix.makeBasis(dir, side, eye).setPosition(mid);
    this.beams.add(this.beamMatrix, ...color);
  }

  resetEffects(): void {
    this.particles.length = this.translucent.length = 0;
    this.emitterAccum = 0;
    for (const batch of [this.smoke, this.glow, this.beams]) {
      batch.mesh.count = 0;
      batch.flush();
    }
    this.missiles.count = 0;
    this.projectileGroup.clear();
    for (const entry of this.projHandles.values()) {
      this.group.remove(entry.handle.root);
      entry.handle.dispose();
    }
    this.projHandles.clear();
    this.activeProjIds.clear();
  }

  dispose(): void {
    this.resetEffects();
    this.missiles.geometry.dispose();
    this.missiles.material.dispose();
    this.missiles.dispose();
    this.projGeo.dispose();
    this.projMat.dispose();
    this.smoke.dispose();
    this.glow.dispose();
    this.beams.dispose();
    if (this.skyMesh) {
      this.skyMesh.geometry.dispose();
      (this.skyMesh.material as THREE.Material).dispose();
    }
  }
}
