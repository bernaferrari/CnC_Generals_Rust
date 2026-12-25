// Real-time VFX subsystem: instanced billboard particles (fire, smoke, sparks,
// explosions), camera-aligned laser beams & tracers, projectile meshes, and
// procedural/authored sky dome.

import * as THREE from 'three';
import type { InstancedW3DHandle, W3DModelCache } from '../../assets/W3DModelCache.ts';
import type {
  WireEvent,
  WireLaserBeam,
  WireParticleSystem,
  WireProjectile,
  WireProjectileStream,
  WireSceneLine,
  WireWorld,
} from '../../protocol/types.ts';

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
  color: THREE.Color;
  additive: boolean;
}

const MAX_PARTICLES = 600;

export class VfxRenderer {
  readonly group = new THREE.Group();
  private skyMesh: THREE.Mesh | null = null;
  useStandardMaterials = false;
  private particles: LiveParticle[] = [];
  private readonly particleMesh: THREE.InstancedMesh;
  private readonly dummy = new THREE.Object3D();
  private readonly tempColor = new THREE.Color();
  private readonly laserGroup = new THREE.Group();
  private readonly projectileGroup = new THREE.Group();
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

    const spriteTex = this.createSoftSpriteTexture();
    const quad = new THREE.PlaneGeometry(1, 1);
    const mat = new THREE.MeshBasicMaterial({
      map: spriteTex,
      transparent: true,
      depthWrite: false,
      blending: THREE.AdditiveBlending,
      vertexColors: false,
    });
    this.particleMesh = new THREE.InstancedMesh(quad, mat, MAX_PARTICLES);
    this.particleMesh.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
    this.particleMesh.frustumCulled = false;
    this.particleMesh.renderOrder = 3;
    for (let i = 0; i < MAX_PARTICLES; i++) {
      this.particleMesh.setColorAt(i, new THREE.Color(0, 0, 0));
    }

    this.group.add(this.laserGroup, this.projectileGroup, this.particleMesh);
  }

  get particleCount(): number {
    return this.particles.length;
  }

  buildSky(world: WireWorld): void {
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
        uSunDir: { value: new THREE.Vector3(...world.lighting.sunDirection).normalize() },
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
          sky = pow(max(sky, vec3(0.0)), vec3(2.2));
          gl_FragColor = vec4(sky, 1.0);
        }
      `,
    });
    this.skyMesh = new THREE.Mesh(geo, mat);
    this.skyMesh.renderOrder = -10;
    this.group.add(this.skyMesh);
  }

  ingestEvents(events: WireEvent[], systems: WireParticleSystem[], dt: number): void {
    for (const ev of events) {
      if (ev.kind === 'particleSpawned' && ev.position) {
        this.spawnBurst(ev.position[0], ev.position[1], ev.position[2], 20, ev.templateName ?? '');
      }
    }

    this.emitterAccum += dt;
    if (this.emitterAccum >= 0.08) {
      this.emitterAccum = 0;
      for (const sys of systems) {
        if (!sys.active) continue;
        const lower = `${sys.kind} ${sys.templateName}`.toLowerCase();
        const isFire = lower.includes('fire') || lower.includes('burn') || lower.includes('expl');
        this.spawnParticle(
          sys.position[0] + (Math.random() - 0.5) * 6,
          sys.position[1] + Math.random() * 4,
          sys.position[2] + (Math.random() - 0.5) * 6,
          (Math.random() - 0.5) * 5,
          10 + Math.random() * 14,
          (Math.random() - 0.5) * 5,
          isFire ? 0.75 + Math.random() * 0.45 : 1.1 + Math.random() * 0.6,
          isFire ? 5 : 4,
          isFire ? 14 : 18,
          isFire ? new THREE.Color(1.0, 0.48, 0.12) : new THREE.Color(0.45, 0.46, 0.48),
          isFire,
        );
      }
    }
  }

  spawnBurst(x: number, y: number, z: number, count: number, label = ''): void {
    const isDust = label.toLowerCase().includes('dust');
    for (let i = 0; i < count; i++) {
      const theta = Math.random() * Math.PI * 2;
      const spd = 8 + Math.random() * 28;
      this.spawnParticle(
        x,
        y,
        z,
        Math.cos(theta) * spd,
        10 + Math.random() * 26,
        Math.sin(theta) * spd,
        0.55 + Math.random() * 0.6,
        isDust ? 4 : 6,
        isDust ? 18 : 22,
        isDust ? new THREE.Color(0.65, 0.58, 0.48) : new THREE.Color(1.0, 0.45 + Math.random() * 0.35, 0.12),
        !isDust,
      );
    }
  }

  private spawnParticle(
    x: number,
    y: number,
    z: number,
    vx: number,
    vy: number,
    vz: number,
    life: number,
    sizeStart: number,
    sizeEnd: number,
    color: THREE.Color,
    additive: boolean,
  ): void {
    if (this.particles.length >= MAX_PARTICLES) {
      this.particles.shift();
    }
    this.particles.push({ x, y, z, vx, vy, vz, age: 0, life, sizeStart, sizeEnd, color, additive });
  }

  update(
    dt: number,
    camera: THREE.Camera,
    lasers: WireLaserBeam[],
    sceneLines: WireSceneLine[],
    streams: WireProjectileStream[],
    projectiles: WireProjectile[],
  ): void {
    // Update particles
    for (let i = this.particles.length - 1; i >= 0; i--) {
      const p = this.particles[i];
      p.age += dt;
      if (p.age >= p.life) {
        this.particles.splice(i, 1);
        continue;
      }
      p.x += p.vx * dt;
      p.y += p.vy * dt;
      p.z += p.vz * dt;
      p.vy -= 4.5 * dt;
    }

    const q = camera.quaternion;
    for (let i = 0; i < MAX_PARTICLES; i++) {
      if (i < this.particles.length) {
        const p = this.particles[i];
        const t = p.age / p.life;
        const size = p.sizeStart + (p.sizeEnd - p.sizeStart) * t;
        const fade = Math.sin(t * Math.PI);
        this.dummy.position.set(p.x, p.y, p.z);
        this.dummy.quaternion.copy(q);
        this.dummy.scale.setScalar(size);
        this.dummy.updateMatrix();
        this.particleMesh.setMatrixAt(i, this.dummy.matrix);
        this.tempColor.copy(p.color).multiplyScalar(fade * (p.additive ? 1.15 : 0.75));
        this.particleMesh.setColorAt(i, this.tempColor);
      } else {
        this.dummy.position.set(0, -9999, 0);
        this.dummy.scale.setScalar(0.001);
        this.dummy.updateMatrix();
        this.particleMesh.setMatrixAt(i, this.dummy.matrix);
      }
    }
    this.particleMesh.instanceMatrix.needsUpdate = true;
    if (this.particleMesh.instanceColor) this.particleMesh.instanceColor.needsUpdate = true;

    // Rebuild transient beam/laser/stream/projectile geometry cleanly each frame.
    this.clearDynamicGroup(this.laserGroup);
    for (const beam of lasers) {
      this.addBeam(beam.from, beam.to, beam.innerColor, beam.softEdge?.innerWidth ?? 1.8);
      if (beam.softEdge) {
        this.addBeam(beam.from, beam.to, beam.softEdge.outerColor, beam.softEdge.outerWidth);
      }
    }
    for (const line of sceneLines) {
      this.addBeam(line.start, line.end, line.color, Math.max(0.8, line.width));
    }
    for (const stream of streams) {
      for (let i = 0; i < stream.points.length - 1; i++) {
        this.addBeam(stream.points[i], stream.points[i + 1], [1.0, 0.85, 0.55, 0.75], Math.max(0.8, stream.width));
      }
    }

    this.clearDynamicGroup(this.projectileGroup);
    const activeProjIds = new Set<number>();
    const lookTarget = new THREE.Vector3();
    for (const pr of projectiles) {
      if (pr.modelHidden) continue;
      activeProjIds.add(pr.id);
      const modelKey = pr.modelKey?.trim() ?? '';
      if (this.modelCache && modelKey) {
        const lowerKey = modelKey.toLowerCase();
        const existing = this.projHandles.get(pr.id);
        if (existing && existing.key === lowerKey) {
          existing.handle.root.position.set(pr.position[0], pr.position[1], pr.position[2]);
          lookTarget.set(
            pr.position[0] + pr.velocity[0],
            pr.position[1] + pr.velocity[1],
            pr.position[2] + pr.velocity[2],
          );
          if (Math.hypot(pr.velocity[0], pr.velocity[1], pr.velocity[2]) > 0.01) {
            existing.handle.root.lookAt(lookTarget);
          }
          continue;
        }
        const proto = this.projReady.get(lowerKey);
        if (proto) {
          const handle = this.modelCache.buildHandleFromWire(proto, [0.95, 0.95, 0.95, 1], false);
          handle.root.position.set(pr.position[0], pr.position[1], pr.position[2]);
          if (Math.hypot(pr.velocity[0], pr.velocity[1], pr.velocity[2]) > 0.01) {
            lookTarget.set(
              pr.position[0] + pr.velocity[0],
              pr.position[1] + pr.velocity[1],
              pr.position[2] + pr.velocity[2],
            );
            handle.root.lookAt(lookTarget);
          }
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
      const m = new THREE.Mesh(this.projGeo, this.projMat);
      m.position.set(pr.position[0], pr.position[1], pr.position[2]);
      m.lookAt(
        pr.position[0] + pr.velocity[0],
        pr.position[1] + pr.velocity[1],
        pr.position[2] + pr.velocity[2],
      );
      this.projectileGroup.add(m);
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
    from: [number, number, number],
    to: [number, number, number],
    color: [number, number, number, number],
    width: number,
  ): void {
    const a = new THREE.Vector3(...from);
    const b = new THREE.Vector3(...to);
    const len = a.distanceTo(b);
    if (len < 0.2) return;
    const geo = new THREE.CylinderGeometry(width * 0.45, width * 0.45, len, 6, 1, true);
    const mat = new THREE.MeshBasicMaterial({
      color: new THREE.Color(color[0], color[1], color[2]),
      transparent: true,
      opacity: Math.max(0.2, Math.min(1, color[3])),
      blending: THREE.AdditiveBlending,
      depthWrite: false,
      side: THREE.DoubleSide,
    });
    const mesh = new THREE.Mesh(geo, mat);
    mesh.position.copy(a).add(b).multiplyScalar(0.5);
    const dir = b.clone().sub(a).normalize();
    mesh.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), dir);
    mesh.renderOrder = 4;
    this.laserGroup.add(mesh);
  }

  private clearDynamicGroup(g: THREE.Group): void {
    while (g.children.length > 0) {
      const child = g.children.pop()!;
      if (child instanceof THREE.Mesh) {
        if (child.geometry !== this.projGeo) child.geometry.dispose();
        if (child.material !== this.projMat) (child.material as THREE.Material).dispose();
      }
    }
  }

  private createSoftSpriteTexture(): THREE.CanvasTexture {
    const size = 64;
    const canvas = document.createElement('canvas');
    canvas.width = size;
    canvas.height = size;
    const ctx = canvas.getContext('2d')!;
    const grad = ctx.createRadialGradient(size / 2, size / 2, 2, size / 2, size / 2, size / 2);
    grad.addColorStop(0, 'rgba(255,255,255,1)');
    grad.addColorStop(0.45, 'rgba(255,255,255,0.65)');
    grad.addColorStop(1, 'rgba(255,255,255,0)');
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, size, size);
    const tex = new THREE.CanvasTexture(canvas);
    tex.needsUpdate = true;
    return tex;
  }

  dispose(): void {
    this.clearDynamicGroup(this.laserGroup);
    this.clearDynamicGroup(this.projectileGroup);
    for (const entry of this.projHandles.values()) {
      this.group.remove(entry.handle.root);
      entry.handle.dispose();
    }
    this.projHandles.clear();
    this.projGeo.dispose();
    this.projMat.dispose();
    this.particleMesh.geometry.dispose();
    const pm = this.particleMesh.material as THREE.MeshBasicMaterial;
    pm.map?.dispose();
    pm.dispose();
    if (this.skyMesh) {
      this.skyMesh.geometry.dispose();
      (this.skyMesh.material as THREE.Material).dispose();
    }
  }
}
