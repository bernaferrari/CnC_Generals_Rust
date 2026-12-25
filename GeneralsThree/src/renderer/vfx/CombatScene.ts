import * as THREE from 'three';
import type { WireDynamicLight, WireFrame, WireProjectile, WireWorld } from '../../protocol/types.ts';
import type { FowSystem } from '../fow/FowSystem.ts';
import { CombatGround, FIELD_COLORS } from './CombatGround.ts';
import { CombatHistory, coversCombatEffect, missileScale, particleLabel, type EventKind } from './CombatHistory.ts';
import { CombatPlumes } from './CombatPlumes.ts';

export interface CombatBlast {
  id: number;
  position: THREE.Vector3;
  radius: number;
  age: number;
  nuclear: boolean;
  kind?: EventKind;
  surface: 'earth' | 'sand' | 'snow' | 'water' | 'concrete';
  frontRadius?: number;
  frontStrength?: number;
}

export interface CombatField {
  id: number;
  position: THREE.Vector3;
  radius: number;
  age: number;
  strength: number;
  kind: 'radiation' | 'toxin' | 'anthrax' | 'gamma';
}

const { smoothstep } = THREE.MathUtils;
const fire = new THREE.Color(1, 0.365, 0.081);
const flash = new THREE.Color(1, 0.82, 0.54);
const motor = new THREE.Color(1, 0.49, 0.15);

// Convert both generations of bridge frames into one description. This owns
// disposable presentation data only. No damage, movement, or visibility edits.
export class CombatScene {
  readonly ground = new CombatGround();
  readonly history = new CombatHistory();
  readonly plumes = new CombatPlumes();
  readonly blasts: CombatBlast[] = [];
  readonly fields: CombatField[] = [];
  readonly lights: WireDynamicLight[] = [];
  readonly projectiles: WireProjectile[] = [];
  private fow!: FowSystem;
  private readonly sphere = new THREE.Sphere();
  private readonly projection = new THREE.Matrix4();
  private readonly frustum = new THREE.Frustum();
  private sampleHeight!: (x: number, z: number) => number;
  time = 0;

  build(world: WireWorld, sampleHeight: (x: number, z: number) => number, fow: FowSystem, standard: boolean): void {
    this.fow = fow;
    this.sampleHeight = sampleHeight;
    this.history.reset();
    this.time = 0;
    this.ground.build(world, sampleHeight, fow, standard);
    this.plumes.begin(sampleHeight);
    this.clearFrame();
  }

  private clearFrame(): void {
    this.blasts.length = this.fields.length = this.lights.length = this.projectiles.length = 0;
  }

  private readonly visible = (x: number, z: number) => this.fow.visibleAt(x, z);

  private readonly inFrustum = (p: THREE.Vector3, radius: number) =>
    this.frustum.intersectsSphere(this.sphere.set(p, radius));

  private inView(p: THREE.Vector3, radius: number): boolean {
    return this.visible(p.x, p.z) && this.inFrustum(p, radius);
  }

  private light(p: THREE.Vector3, r: number, intensity: number, color: THREE.Color, lift: number): void {
    if (intensity < 0.015) return;
    this.lights.push({ position: [p.x, p.y + lift, p.z], radius: r, intensity, color: [color.r, color.g, color.b] });
  }

  private addField(id: number, kind: CombatField['kind'], center: THREE.Vector3, radius: number,
    age: number, remaining: number): void {
    if (age < 0 || remaining <= 0 || radius < 1 || !this.inView(center, radius)) return;
    const strength = smoothstep(age, 0, 0.6) * smoothstep(remaining, 0, 1.25);
    if (strength < 0.01) return;
    // Several concentric retail emitters can describe a single pool.
    const existing = this.fields.find(f => f.kind === kind && f.position.distanceToSquared(center) < (radius * 0.22) ** 2);
    if (existing) {
      existing.strength = Math.max(existing.strength, strength);
      existing.radius = Math.max(existing.radius, radius);
      return;
    }
    center.y = this.ground.heightAt(center.x, center.z);
    this.fields.push({ id, kind, position: center, radius, age, strength });
  }

  update(frame: WireFrame, tick: number, camera: THREE.PerspectiveCamera): void {
    this.time = tick / 30;
    this.history.sample(frame);
    this.clearFrame();
    this.frustum.setFromProjectionMatrix(this.projection.multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse));
    this.plumes.begin(this.sampleHeight, frame.windXz);
    for (const s of this.history.strikes) {
      const age = (tick - s.start) / 30;
      const nuclear = s.kind === 'nuclear';
      if (age < 0 || age > (nuclear ? 25 : 12) || !this.inView(s.position, s.radius * 2.5)) continue;
      const position = s.position.clone();
      const front = nuclear ? frame.nuclearBursts?.find(b => b.id === s.id) : undefined;
      const y = this.ground.heightAt(position.x, position.z);
      position.y = Math.max(y, position.y);
      const b: CombatBlast = { ...s, position, age, nuclear, surface: this.ground.surfaceAt(position.x, position.z),
        frontRadius: front?.frontRadius, frontStrength: front?.frontStrength };
      this.blasts.push(b);
    }
    this.blasts.sort((a, b) => Number(b.nuclear) - Number(a.nuclear) || a.age - b.age);
    for (const b of this.blasts) {
      const { age, position, radius, kind } = b;
      if (b.nuclear || kind === 'atomic') {
        this.plumes.mushroom(b, this.blasts);
        const k = b.nuclear ? 1 : 0.48;
        this.light(position, k * 390, 22 * Math.exp(-age * 4) + 3.6 * Math.exp(-age * 0.89),
          age < 0.28 ? flash : fire, k * (18 + 36 * smoothstep(age, 0, 1.4)));
      } else if (kind === 'muzzle' || kind === 'hit') {
        this.light(position, 38, 3.4 * Math.exp(-age * 15), flash, 2);
      } else {
        this.plumes.burst(b);
        const afterburn = kind === 'napalm' ? 1.6 * (1 - smoothstep(age, 2, 9)) : 0;
        this.light(position, radius * 2.8, 6.4 * Math.exp(-age * 5) + afterburn, age < 0.095 ? flash : fire, radius * 0.36);
      }
    }

    for (const field of frame.damageFields ?? []) {
      const pos = new THREE.Vector3(...field.center);
      const kind = field.toxinTier ?? field.kind;
      this.addField(field.id, kind, pos, field.radius, (tick - field.spawnFrame) / 30, (field.expiresFrame - tick) / 30);
    }
    if (!frame.damageFields) {
      for (const field of this.history.fields.values()) {
        this.addField(field.id, field.kind, field.position.clone(), field.radius, (tick - field.start) / 30, (field.end - tick) / 30);
      }
    }
    for (const field of this.fields) {
      this.plumes.field(field);
      this.light(field.position, field.radius * 1.27, field.strength * 0.74, FIELD_COLORS[field.kind], field.radius * 0.17);
    }

    for (const raw of frame.projectiles) {
      const p = this.history.projectileAt(raw, tick);
      if (p.modelHidden || !this.visible(p.position[0], p.position[2])) continue;
      this.projectiles.push(p);
      const scale = missileScale(p);
      if (scale) this.light(new THREE.Vector3(...p.position), 23 * scale, 1.45, motor, 0);
    }
    // Let each visible salvo contribute its newest segments before another
    // off-camera path can consume the volume budget.
    const order = Array.from(this.history.trails).sort((a, b) => b[1].at(-1)![3] - a[1].at(-1)![3]);
    let remaining = order.length;
    for (const [id, points] of order) {
      const allowance = Math.ceil(this.plumes.remaining / remaining--);
      const p = this.projectiles.find(pr => pr.id === id);
      if (frame.projectiles.some(pr => pr.id === id) && !p) continue;
      const scale = this.history.trailScales.get(id) ?? 1;
      this.plumes.trail(points, id, tick, scale, this.visible, this.inFrustum, allowance);
      const last = points.at(-1)!;
      if (!p && last[3] === frame.frame && this.visible(last[0], last[2])) {
        this.light(new THREE.Vector3(last[0], last[1], last[2]), 23 * scale, 1.45, motor, 0);
      }
    }
    const emitters = frame.particleSystems.filter(s => {
      if (!s.active || !this.visible(s.position[0], s.position[2])) return false;
      const name = particleLabel(s);
      if (coversCombatEffect(name)) return false;
      if (!/fire|burn|flame|smoke|steam/i.test(name) || /dust|trail/i.test(name)) return true;
      const pos = new THREE.Vector3(...s.position);
      if (this.inView(pos, 72)) {
        const smoke = /smoke|steam/i.test(name);
        const age = Math.max(0, (tick - s.spawnedFrame) / 30);
        const scale = /small|tiny/i.test(name) ? 0.55 : /large|building/i.test(name) ? 1.55 : 1;
        this.plumes.fire(pos, s.id, age, scale, smoke);
        if (!smoke) this.light(pos, 48 * scale, 1.8 + 0.35 * Math.sin(age * 15), fire, 6);
      }
      return false;
    });
    this.residualSystems = emitters;
    this.residualEvents = frame.events.filter(e => e.kind === 'particleSpawned' && e.position &&
      this.visible(e.position[0], e.position[2]) && !coversCombatEffect(e.templateName ?? '') &&
      /dust|sand|dirt|debris|rubble|spark|smoke|steam/i.test(e.templateName ?? ''));
    for (const l of frame.dynamicLights) if (this.visible(l.position[0], l.position[2])) this.lights.push(l);
    if (this.lights.length > 12) {
      this.lights.sort((a, b) => b.radius * b.intensity - a.radius * a.intensity);
      this.lights.length = 12;
    }
    this.ground.update(this.blasts.filter(b => b.kind !== 'muzzle' && b.kind !== 'hit' &&
      b.position.y - this.ground.heightAt(b.position.x, b.position.z) < 0.65 * b.radius), this.fields, this.time);
  }

  residualSystems: WireFrame['particleSystems'] = [];
  residualEvents: WireFrame['events'] = [];

  dispose(): void {
    this.ground.dispose();
    this.history.reset();
    this.plumes.bodies.length = 0;
    this.clearFrame();
  }
}
