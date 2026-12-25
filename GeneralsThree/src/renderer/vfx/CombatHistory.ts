import * as THREE from 'three';
import type { WireDamageField, WireFrame, WireParticleSystem, WireProjectile } from '../../protocol/types.ts';
import { DestructionHistory } from './DestructionHistory.ts';
import type { CombatField } from './CombatScene.ts';

export type EventKind = 'nuclear' | 'atomic' | 'fuel' | 'blast' | 'napalm' | 'muzzle' | 'hit';
// Scorched earth remains after the radioactive field has dissipated.
export const NUCLEAR_SCAR_SECONDS = 45;
type Point = [number, number, number];
export interface Detonation {
  id: number;
  position: THREE.Vector3;
  radius: number;
  start: number;
  kind: EventKind;
  /** Distinct host warheads feeding this column on its first logic tick. */
  warheads?: number[];
}
export type TrailPoint = [number, number, number, number];
interface FieldSource {
  id: number;
  position: THREE.Vector3;
  radius: number;
  start: number;
  end: number;
  kind: CombatField['kind'];
}

export function missileScale(p: WireProjectile): number {
  const name = p.projectileObjectName + ' ' + p.modelKey;
  if (/neutron|baikonur|nukemissile|nuclearmissile|icbm/i.test(name)) return 3.5;
  if (/scud|tomahawk|cruise/i.test(name)) return 1.65;
  if (p.isHoming || /missile|rocket|stinger|patriot/i.test(name)) return 1;
  return p.exhaustName && !/^(none|null)$/i.test(p.exhaustName) ? 0.45 : 0;
}

export function taint(name: string): CombatField['kind'] | null {
  if (/cleanup|pooldie|fielddie|decontamin|exhaust|trail|spray|projectile/i.test(name)) return null;
  if (/radiat|nuke.*field/i.test(name)) return 'radiation';
  if (/gamma/i.test(name)) return 'gamma';
  if (/anthrax|(?:toxin|poison).*upgrad/i.test(name)) return 'anthrax';
  if (/toxi|poison|biobomb|chemic/i.test(name)) return 'toxin';
  return null;
}

// A single charge often starts separate flash, dust, flare and debris systems.
// Give it one expansion clock, and keep tactical shells distinct from ICBMs.
export function charge(name: string): [EventKind, number] | null {
  if (/^FX_(Baikonur)?Nuke$/i.test(name)) return ['nuclear', 180];
  if (/^WeaponFX_NukeCannon$/i.test(name)) return ['atomic', 58];
  if (/^FX_(ArtilleryBarrage|CarpetBomb|NukeGLA)$/i.test(name)) return ['blast', 44];
  if (/muzzle|backblast|gattling.*lenz/i.test(name)) return ['muzzle', 6];
  if (/nukecannon.*(mushroom|explosion|blast)/i.test(name)) return ['atomic', 58];
  if (/(?:nuke|neutron|nuclear)(?:gla|baikonur|missile)?(?:mushroom|shockwave|flare|ring|blast|explosion|detonation)/i.test(name)) return ['nuclear', 180];
  if (/exhaust|trail|launch|ignition|puddle|field|debris|smokecolumn|^emp/i.test(name)) return null;
  if (/moab|daisycut|fuelair|carpetbombwave/i.test(name)) return ['fuel', 92];
  if (/napalm.*(?:explosion|detonation)|blacknapalm|firestorm/i.test(name)) return ['napalm', 42];
  if (/struck|bulletimpact|shellhit|hitflash/i.test(name)) return ['hit', 8];
  if (!/explosion|explode|detonat|shockwave|mineflash|bombimpact|structurecollapse|carbomb|warheadimpact/i.test(name)) return null;
  if (/tiny|small|infantry|grenade|mineflash/i.test(name)) return ['blast', 18];
  if (/large|huge|structure|building|massive|bombtruck/i.test(name)) return ['blast', 64];
  return ['blast', 36];
}

// The registry's category is often more useful than its retail asset key.
// Fire FX on a Nuke Cannon are still an ordinary muzzle discharge.
export function particleLabel(s: WireParticleSystem): string {
  if (s.kind === 'WeaponMuzzleFlash') return 'MuzzleFlash';
  for (const name of [s.templateName, s.fxListName]) {
    if (name && (charge(name) || taint(name))) return name;
  }
  if (s.kind === 'WeaponImpact') return 'BulletImpact';
  if (s.kind === 'DeathExplosion') return 'MediumExplosion';
  return s.templateName || s.kind;
}

export function coversCombatEffect(name: string): boolean {
  return !!charge(name) || !!taint(name) || /exhaust|missiletrail|rockettrail|contrail/i.test(name);
}

// Keep time in logical frames. A stalled browser can skip over the entire
// flash packet. Ingest every delivered tick and sample it later for display.
export class CombatHistory {
  readonly destruction = new DestructionHistory();
  readonly strikes: Detonation[] = [];
  readonly fields = new Map<string, FieldSource>();
  readonly residues = new Map<string, WireDamageField>();
  readonly trails = new Map<number, TrailPoint[]>();
  readonly trailScales = new Map<number, number>();
  private previous = -1;
  private world = -1;
  private recording?: WireFrame[];
  private index = -1;

  reset(recording?: WireFrame[]): void {
    this.recording = recording;
    this.previous = this.world = this.index = -1;
    this.strikes.length = 0;
    this.fields.clear();
    this.residues.clear();
    this.trails.clear();
    this.trailScales.clear();
    this.destruction.reset();
  }

  // Rebuild from the start on a backward seek. Debris and toppled trees
  // outlive the particles that caused them. Forward playback is incremental.
  sample(frame: WireFrame): void {
    if (frame.frame === this.previous && frame.worldRevision === this.world) return;
    const frames = this.recording;
    if (!frames) {
      this.observe(frame);
      return;
    }
    if (frame.frame < this.previous || this.world !== frame.worldRevision) this.reset(frames);
    while (this.index + 1 < frames.length && frames[this.index + 1].frame <= frame.frame) {
      const next = frames[++this.index];
      this.observe(next);
    }
  }

  // Only interpolate between known visible samples. A projectile can vanish
  // on contact or while crossing the shroud, including during a replay seek.
  projectileAt(p: WireProjectile, tick: number): WireProjectile {
    const next = this.recording?.[this.index + 1];
    if (!next || tick <= this.previous || next.frame <= this.previous || next.frame - this.previous > 6) return p;
    const q = next.projectiles.find(other => other.id === p.id && !other.modelHidden);
    if (!q) return p;
    const t = THREE.MathUtils.clamp((tick - this.previous) / (next.frame - this.previous), 0, 1);
    const blend = (a: Point, b: Point): Point => [
      a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t,
    ];
    return { ...p, position: blend(p.position, q.position), velocity: blend(p.velocity, q.velocity) };
  }

  private strike(id: number, point: Point, start: number, kind: EventKind, radius: number, hostWarhead = false): void {
    if (!point.every(Number.isFinite) || !Number.isFinite(start) || !Number.isFinite(radius)) return;
    const position = new THREE.Vector3(...point);
    const strategic = kind === 'nuclear';
    // Pick identity before proximity. A member near the edge of the first
    // group can also be within reach of a second strike in later snapshots.
    if (hostWarhead && this.strikes.some(s => s.start === start && s.warheads?.includes(id))) return;
    for (let i = this.strikes.length - 1; i >= 0; i--) {
      const old = this.strikes[i];
      if (Math.abs(start - old.start) > (strategic ? 12 : 2)) continue;
      if (old.position.distanceToSquared(position) > (strategic ? 144 : 25)) continue;
      if (old.kind === 'nuclear' && strategic && hostWarhead) {
        if (!old.warheads) {
          // Replace an earlier inferred particle event with host telemetry.
          Object.assign(old, { id, start, position, radius, warheads: [id] });
        } else {
          // Nearby strategic strikes are independent. Only simultaneous
          // warheads landing within six units share one heavier updraft.
          if (old.start !== start || old.position.distanceToSquared(position) >= 36) continue;
          old.warheads.push(id);
        }
        return;
      }
      // The host can send a generic scorch explosion alongside the actual
      // detonation. Never bury the pressure front under a second fireball.
      if (old.kind === 'nuclear' && !strategic) return;
      if (strategic && old.kind !== 'nuclear') {
        this.strikes.splice(i, 1);
        continue;
      }
      if ((old.kind === 'muzzle') !== (kind === 'muzzle')) continue;
      if (radius > old.radius) {
        old.kind = kind;
        old.radius = radius;
        this.destruction.blast(old);
      }
      return;
    }
    const strike = { id, position, radius, start, kind, warheads: hostWarhead ? [id] : undefined };
    this.strikes.push(strike);
    this.destruction.blast(strike);
    if (this.strikes.length > 384) {
      const small = this.strikes.findIndex(s => s.kind !== 'nuclear');
      this.strikes.splice(Math.max(0, small), 1);
    }
  }

  private emitter(id: number, point: Point, start: number, label: string, frame: WireFrame): void {
    const tick = frame.frame;
    const event = charge(label);
    if (event && tick - start <= 750) this.strike(id, point, start, ...event);
    const kind = taint(label);
    if (!kind || frame.damageFields !== undefined) return;
    const radius = /large|bomb|storm/i.test(label) ? 80 : /small/i.test(label) ? 24 : 46;
    const key = kind + ':' + id;
    const old = this.fields.get(key);
    if (old && old.start === start) {
      old.end = Math.max(old.end, tick + 30);
      return;
    }
    this.fields.set(key, { id, kind, position: new THREE.Vector3(...point), start, radius,
      end: Math.max(start + (event ? 240 : 60), tick + 30) });
  }

  observe(frame: WireFrame): void {
    const tick = frame.frame;
    if (tick === this.previous && this.world === frame.worldRevision) return;
    if (this.previous > tick || (this.world >= 0 && this.world !== frame.worldRevision)) this.reset(this.recording);
    this.previous = tick;
    this.world = frame.worldRevision;
    this.destruction.observe(frame);
    for (let i = this.strikes.length - 1; i >= 0; i--) {
      const s = this.strikes[i];
      const life = s.kind === 'nuclear' ? 30 * NUCLEAR_SCAR_SECONDS : s.kind === 'muzzle' ? 17 : s.kind === 'hit' ? 35 : 360;
      if (tick - s.start >= life) this.strikes.splice(i, 1);
    }
    for (const [key, field] of this.fields) if (tick >= field.end) this.fields.delete(key);
    // Legacy packs have no cell snapshots. Keep their last known sources
    // long enough for deposited material to dissipate after weapon expiry.
    if (frame.contamination !== undefined) this.residues.clear();
    else {
      for (const [key, field] of this.residues) {
        if (tick - field.expiresFrame > 900) this.residues.delete(key);
      }
      for (const f of frame.damageFields ?? []) this.residues.set(f.kind + ':' + f.id + ':' + f.spawnFrame, f);
    }
    for (const b of frame.nuclearBursts ?? []) {
      this.strike(b.id, b.center, tick - b.elapsedTicks, 'nuclear', 180, true);
    }
    for (const b of frame.groundBlasts ?? []) {
      this.strike(b.id, b.center, b.spawnFrame, b.radius >= 80 ? 'fuel' : 'blast', THREE.MathUtils.clamp(b.radius, 8, 160));
    }
    const authored = new Set<number>();
    for (const s of frame.particleSystems) {
      if (!s.active) continue;
      authored.add(s.id);
      this.emitter(s.id, s.position, s.spawnedFrame, particleLabel(s), frame);
    }
    for (const e of frame.events) {
      if (e.kind === 'particleSpawned' && e.position) {
        if (!authored.has(e.objectId ?? -1)) this.emitter(e.objectId ?? tick, e.position, tick, e.templateName ?? '', frame);
      } else if (e.kind === 'weaponDischarged' || (e.kind === 'damageApplied' && !e.destroyed && (e.amount ?? 0) > 0)) {
        const firing = e.kind === 'weaponDischarged';
        if (firing && e.shot?.modules?.length) continue;
        const actor = frame.objects.find(o => o.id === (firing ? e.objectId : e.targetId));
        if (!actor || actor.effectivelyStealthed || actor.presentationOpacity <= 0) continue;
        const [x, y, z] = actor.position;
        const dir = actor.orientation - THREE.MathUtils.degToRad(actor.turretAngleDeg);
        const length = firing ? THREE.MathUtils.clamp(actor.selectionRadius, 2, 19) : 0;
        const h = actor.maxHeightAbovePosition * (firing ? 0.65 : 0.4);
        const point: Point = [x + length * Math.cos(dir), y + h, z - length * Math.sin(dir)];
        const center = new THREE.Vector3(...point);
        if (this.strikes.some(s => s.start === tick && s.position.distanceToSquared(center) < 20 ** 2)) continue;
        this.strike(actor.id, point, tick, firing ? 'muzzle' : 'hit', firing ? 6 : 8);
      } else if (e.kind === 'objectDestroyed' || (e.kind === 'damageApplied' && e.destroyed)) {
        const id = e.kind === 'objectDestroyed' ? e.objectId : e.targetId;
        const obj = frame.objects.find(o => o.id === id) ?? frame.destructions?.find(d => d.id === id);
        // A sale can also remove an object. New bridges report genuine
        // structure losses separately, including their last visible pose.
        if (obj?.isStructure && frame.destructions && !frame.destructions.some(d => d.id === id)) continue;
        if (obj && (obj.isStructure || /vehicle|aircraft/i.test(obj.objectType ?? ''))) {
          this.strike(obj.id, obj.position, tick, 'blast', obj.isStructure ? 62 : 32);
        }
      }
    }

    // The authoritative path can include history preceding connection. Older
    // packs only have instantaneous positions, including gaps during seeks.
    for (const [id, points] of this.trails) {
      while (points.length && points[0][3] < tick - 170) points.shift();
      if (points.length === 0) {
        this.trails.delete(id);
        this.trailScales.delete(id);
      }
    }
    for (const wake of frame.missileWakes ?? []) {
      if (!wake.points.length) continue;
      this.trails.set(wake.id, wake.points.slice(-171));
      if (wake.scale) this.trailScales.set(wake.id, wake.scale);
    }
    for (const p of frame.projectiles) {
      const scale = missileScale(p);
      if (p.modelHidden || !scale) continue;
      this.trailScales.set(p.id, scale);
      const points = this.trails.get(p.id) ?? [];
      const prev = points.at(-1);
      if (prev) {
        if (prev[3] >= tick) continue;
        const distance = Math.hypot(prev[0] - p.position[0], prev[1] - p.position[1], prev[2] - p.position[2]);
        if (distance > 140 || tick - prev[3] > 6) points.length = 0;
      }
      points.push([...p.position, tick]);
      this.trails.set(p.id, points);
    }
  }
}
