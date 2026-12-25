import * as THREE from 'three';
import { neutronFront } from '../../protocol/StrikeRules.ts';
import type { WireContaminationCell, WireDamageField, WireDynamicLight, WireFrame, WireProjectile, WireWorld } from '../../protocol/types.ts';
import type { FowSystem } from '../fow/FowSystem.ts';
import { Ruins } from './Ruins.ts';
import { CombatGround } from './CombatGround.ts';
import { CombatHistory, NUCLEAR_SCAR_SECONDS, coversCombatEffect, missileScale, particleLabel, type EventKind } from './CombatHistory.ts';
import { CombatPlumes } from './CombatPlumes.ts';
import { MAX_BODIES } from './CombatVolumes.ts';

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
  mass?: number;
}

export interface CombatField {
  id: number;
  position: THREE.Vector3;
  radius: number;
  age: number;
  strength: number;
  kind: 'radiation' | 'toxin' | 'anthrax' | 'gamma';
}

const { smoothstep, clamp } = THREE.MathUtils;

// Estimate the dose in the central cell from the host's pulse cadence.
// Main/game_logic/landscape.rs normalizes deposits by 80. Sim's ground
// film loses some load each step. Sum the decaying series analytically so
// pausing or skipping snapshots does not change the result.
export function fieldLoad(f: WireDamageField, tick: number): number {
  if (tick < f.spawnFrame || tick >= f.expiresFrame) return 0;
  const radiation = f.kind === 'radiation';
  const interval = Math.max(1, f.tickIntervalFrames ?? (radiation ? 23 : 15));
  const damage = f.damagePerTick ?? (radiation ? (f.radius <= 50 ? 15 : 25) : f.toxinTier ? 25 : 15);
  const amount = clamp(damage / 80, !radiation && f.radius >= 7 ? 0.12 : 0.05, 2);
  const elapsed = tick - f.spawnFrame;
  const scheduled = f.nextTickFrame === undefined ? -1 : f.nextTickFrame - interval - f.spawnFrame;
  const last = scheduled >= 0 && scheduled <= elapsed && elapsed - scheduled < interval
    ? scheduled : Math.floor(elapsed / interval) * interval;
  const pulses = Math.floor(last / interval) + 1;
  const decay = radiation ? 0.994 : 0.98;
  const retention = decay ** interval;
  return Math.min(4, amount * (1 - retention ** pulses) / (1 - retention)) * decay ** (elapsed - last);
}

const fire = new THREE.Color(1, 0.365, 0.081);
const flash = new THREE.Color(1, 0.82, 0.54);
const motor = new THREE.Color(1, 0.49, 0.15);

// Convert both generations of bridge frames into one description. This owns
// disposable presentation data only. No damage, movement, or visibility edits.
export class CombatScene {
  readonly ground = new CombatGround();
  readonly ruins = new Ruins();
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
  private readonly deposits: CombatField[] = [];
  private readonly cells: WireContaminationCell[] = [];
  private readonly materialAt = (x: number, z: number) => this.ground.surfaceAt(x, z);
  private readonly floorAt = (x: number, z: number) => this.ground.heightAt(x, z);
  private props: WireWorld['props'];
  private readonly cellCenter = new THREE.Vector3();
  private sampleHeight!: (x: number, z: number) => number;
  time = 0;

  build(world: WireWorld, sampleHeight: (x: number, z: number) => number, fow: FowSystem, standard: boolean): void {
    this.fow = fow;
    this.sampleHeight = sampleHeight;
    this.props = world.props;
    this.history.reset();
    this.history.destruction.build(world.props ?? [], sampleHeight);
    this.time = 0;
    this.ground.build(world, sampleHeight, fow, standard);
    this.plumes.begin(sampleHeight);
    this.clearFrame();
  }

  private clearFrame(): void {
    this.deposits.length = this.cells.length = 0;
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
    age: number, remaining: number, load = smoothstep(age, 0, 0.6)): void {
    if (age < 0 || remaining <= 0 || radius < 1 || !this.inView(center, radius)) return;
    const strength = 1 - Math.exp(-1.6 * load * smoothstep(remaining, 0, 0.5));
    if (strength < 0.01) return;
    // Several concentric retail emitters can describe a single pool.
    center.y = this.ground.heightAt(center.x, center.z);
    const existing = this.fields.find(f => f.kind === kind &&
      f.position.distanceToSquared(center) < (Math.max(f.radius, radius) * 0.45) ** 2);
    if (existing) {
      existing.strength = 1 - (1 - existing.strength) * (1 - strength);
      existing.radius = Math.max(existing.radius, radius);
      return;
    }
    this.fields.push({ id, kind, position: center, radius, age, strength });
  }

  update(frame: WireFrame, tick: number, camera: THREE.PerspectiveCamera): void {
    this.time = tick / 30;
    this.history.sample(frame);
    this.clearFrame();
    this.frustum.setFromProjectionMatrix(this.projection.multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse));
    this.plumes.begin(this.floorAt, frame.windXz, this.materialAt);
    const damage = this.history.destruction;
    damage.sample(frame, tick, this.visible);
    this.ruins.update(damage.ruins, this.sampleHeight, this.inFrustum, damage);
    for (const s of this.history.strikes) {
      const age = (tick - s.start) / 30;
      const nuclear = s.kind === 'nuclear';
      if (age < 0 || age > (nuclear ? NUCLEAR_SCAR_SECONDS : 12) || !this.inView(s.position, s.radius * 2.5)) continue;
      const position = s.position.clone();
      // Continue from the host's last completed tick along the same curve
      // as the simulation. Never restart a generic ring when telemetry ends.
      const front = nuclear ? neutronFront(tick - s.start) : undefined;
      const sample = nuclear ? frame.nuclearBursts?.find(b => b.id === s.id && frame.frame - b.elapsedTicks === s.start) : undefined;
      if (front && sample) {
        const anchor = neutronFront(sample.elapsedTicks);
        front.frontRadius = Math.max(0, sample.frontRadius + (front.frontRadius - anchor.frontRadius));
        front.frontStrength = clamp(sample.frontStrength + (front.frontStrength - anchor.frontStrength), 0, 1);
      }
      const y = this.ground.heightAt(position.x, position.z);
      position.y = Math.max(y, position.y);
      const b: CombatBlast = { ...s, position, age, nuclear, surface: this.ground.surfaceAt(position.x, position.z),
        frontRadius: front?.frontRadius, frontStrength: front?.frontStrength, mass: s.warheads?.length ?? 1 };
      this.blasts.push(b);
    }
    this.blasts.sort((a, b) => Number(b.nuclear) - Number(a.nuclear) || a.age - b.age);
    for (const b of this.blasts) {
      const { age, position, radius, kind } = b;
      if (b.nuclear || kind === 'atomic') {
        this.plumes.mushroom(b, this.blasts);
        const k = b.nuclear ? Math.cbrt(Math.min(4, b.mass ?? 1)) : 0.48;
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

    for (const fallen of damage.propDamage) {
      if (fallen.kind !== 'tree' || !fallen.burning || fallen.age >= 8) continue;
      const tree = this.props?.[fallen.index];
      if (!tree) continue;
      const brush = /brush|shrub|grass|bush/i.test(tree.templateName);
      const height = (brush ? 6 : 19) * tree.scale;
      this.burningTree(tree.position, fallen.direction, height, fallen.age, fallen.index);
    }
    for (const loss of damage.ruins) {
      if (loss.isTree && loss.age < 8 && (loss.actor?.ash || /burn|flame|fire|napalm/i.test(loss.deathType ?? ''))) {
        this.burningTree(loss.position, loss.direction ?? [1, 0], loss.height, loss.age, loss.id);
      }
      if (!loss.isStructure || loss.age > 13) continue;
      const p = new THREE.Vector3(...loss.position);
      if (!this.inFrustum(p, loss.radius + 70)) continue;
      const r = clamp(loss.radius * 0.55, 15, 50);
      p.y = this.ground.heightAt(p.x, p.z);
      this.plumes.burst({ id: loss.id, age: loss.age, position: p, radius: r,
        nuclear: false, kind: 'blast', surface: this.ground.surfaceAt(p.x, p.z) });
      const scale = (1 - smoothstep(loss.age, 7, 13)) * r / 24;
      this.plumes.fire(p, loss.id, loss.age, scale, loss.age > 5);
    }
    for (const field of frame.damageFields ?? []) {
      const pos = new THREE.Vector3(...field.center);
      const kind = field.toxinTier ?? field.kind;
      this.addField(field.id, kind, pos, field.radius, (tick - field.spawnFrame) / 30, (field.expiresFrame - tick) / 30, fieldLoad(field, tick));
    }
    if (!frame.damageFields) {
      for (const field of this.history.fields.values()) {
        this.addField(field.id, field.kind, field.position.clone(), field.radius, (tick - field.start) / 30, (field.end - tick) / 30);
      }
    }
    if (frame.contamination !== undefined) {
      // The simulation owns the moving hazard. A present, empty array means
      // clean ground, even if a source is still active or just expired.
      for (const cell of frame.contamination) {
        const [x, z, fallout, gas, dissolved] = cell;
        if (Math.max(fallout, gas, dissolved) < .001 || !this.visible(x, z)) continue;
        if (!this.inFrustum(this.cellCenter.set(x, this.floorAt(x, z), z), 70)) continue;
        this.cells.push(cell);
      }
      this.plumes.contamination(this.cells, this.fields);
    } else {
      for (const field of this.fields) this.plumes.field(field, this.time);
      if (frame.damageFields) this.residualFilm(tick);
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
    const allowance = Math.max(4, Math.ceil(MAX_BODIES / Math.max(1, order.length)));
    for (const [id, points] of order) {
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
      b.position.y - this.ground.heightAt(b.position.x, b.position.z) < 0.65 * b.radius), this.fields, this.time, this.plumes.wind,
      frame.contamination === undefined ? undefined : this.cells, frame.damageFields ? this.deposits : undefined);
  }

  private burningTree(base: [number, number, number], direction: [number, number], height: number, age: number, id: number): void {
    const lean = clamp(height * .46, 1, 18) * smoothstep(age, 0, .82);
    const x = base[0] + direction[0] * lean, z = base[2] + direction[1] * lean;
    const foot = new THREE.Vector3(x, this.floorAt(x, z), z);
    if (!this.inView(foot, 42) || this.materialAt(x, z) === 'water') return;
    const scale = clamp(height / 32, .32, .85) * (1 - smoothstep(age, 4.5, 8));
    this.plumes.fire(foot, id, age, scale, age > 5.5);
    if (age < 5.5) this.light(foot, 36 * scale, 1.6 * scale * (1 - smoothstep(age, 4, 5.5)), fire, 4);
  }

  private residualFilm(tick: number): void {
    for (const f of this.history.residues.values()) {
      const position = new THREE.Vector3(...f.center);
      const remaining = Math.max(0, tick - f.expiresFrame);
      if (f.radius < 1 || !this.inView(position, f.radius + 48)) continue;
      const dose = fieldLoad(f, Math.min(tick, f.expiresFrame - 1)) * (f.kind === 'radiation' ? .994 : .98) ** remaining;
      if (dose < .004) continue;
      const age = Math.max(0, tick - f.spawnFrame) / 30;
      const kind = f.toxinTier ?? f.kind;
      const strength = 1 - Math.exp(-1.6 * dose);
      this.deposits.push({ id: f.id, position, radius: f.radius, age, strength, kind });
    }
  }

  residualSystems: WireFrame['particleSystems'] = [];
  residualEvents: WireFrame['events'] = [];

  dispose(): void {
    this.ground.dispose();
    this.ruins.dispose();
    this.props = undefined;
    this.history.reset();
    this.plumes.bodies.length = 0;
    this.clearFrame();
  }
}
