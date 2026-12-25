import type { WireEvent, WireFrame, WireObject } from '../../protocol/types.ts';
import { NEUTRON_REACH, neutronHitTick } from '../../protocol/StrikeRules.ts';
import type { Detonation } from '../vfx/CombatHistory.ts';
import type { Loss } from '../vfx/DestructionHistory.ts';

export type Shot = NonNullable<WireEvent['shot']>;
export interface Wound { tick: number; dx: number; dz: number; left: number }
export interface Kick { tick: number; dx: number; dz: number; power: number; vaporize?: boolean }

// Every input is a logic tick. Histories are rebuilt by the ordinary replay
// seek path, without integrating a second physics clock on each render.
export class ActorDamage {
  readonly shots = new Map<number, Shot[]>();
  readonly wounds = new Map<number, Wound[]>();
  private readonly strikes = new Set<Detonation>();
  private readonly contact = new Map<number, Kick[]>();
  tick = 0;

  reset(): void {
    this.shots.clear();
    this.wounds.clear();
    this.strikes.clear();
    this.contact.clear();
    this.tick = 0;
  }

  blast(b: Detonation): void {
    if (b.kind !== 'hit' && b.kind !== 'muzzle') this.strikes.add(b);
  }

  observe(frame: WireFrame, losses: ReadonlyMap<number, Loss>): void {
    const now = frame.frame;
    for (const b of this.strikes) if (now - b.start > 1150) this.strikes.delete(b);
    for (const [id, shots] of this.shots) {
      while (shots.length && now - shots[0].frame > 150) shots.shift();
      if (!shots.length) this.shots.delete(id);
    }
    for (const [id, wounds] of this.wounds) {
      if (now - wounds[wounds.length - 1].tick > 1100 && !losses.has(id)) this.wounds.delete(id);
    }
    for (const e of frame.events) {
      if (e.kind === 'weaponDischarged' && e.shot && e.objectId != null) {
        const shots = this.shots.get(e.objectId) ?? [];
        if (!shots.some(s => s.sequence === e.shot!.sequence)) shots.push(e.shot);
        this.shots.set(e.objectId, shots);
      }
      if (e.kind !== 'damageApplied' || e.targetId == null || !(Number(e.amount) > 0)) continue;
      const target = frame.objects.find(o => o.id === e.targetId);
      if (!target?.isStructure || !this.visible(frame, target)) continue;
      const from = frame.objects.find(o => o.id === e.objectId);
      // Use only visible contact data to localize missing wall sections.
      const pos = e.position ?? (from && this.visible(frame, from) ? from.position : null);
      if (!pos) continue;
      const dx = pos[0] - target.position[0], dz = pos[2] - target.position[2];
      const len = Math.hypot(dx, dz);
      if (len < .01) continue;
      const wounds = this.wounds.get(e.targetId) ?? [];
      wounds.push({ tick: now, dx: dx / len, dz: dz / len, left: target.healthFraction });
      if (wounds.length > 16) wounds.shift();
      this.wounds.set(e.targetId, wounds);
    }
    for (const id of this.contact.keys()) if (!losses.has(id)) this.contact.delete(id);
    if (!losses.size && !this.wounds.size) return;
    for (const o of frame.objects) {
      if (!this.visible(frame, o)) continue;
      if (o.isStructure && o.healthFraction >= .99) this.wounds.delete(o.id);
      if (!losses.size) continue;
      const rotor = o.objectType === 'aircraft' && /heli|comanche|helix|chinook/i.test(o.templateName);
      if (!rotor && (o.objectType !== 'vehicle' || !o.moving)) continue;
      for (const loss of losses.values()) {
        if (now - loss.frame < 20 || o.id === loss.id) continue;
        const kicks = this.contact.get(loss.id) ?? [];
        if (kicks.length >= 8 || now - (kicks.at(-1)?.tick ?? -100) < 30) continue;
        const dx = loss.position[0] - o.position[0], dz = loss.position[2] - o.position[2];
        const distance = Math.hypot(dx, dz);
        if (distance > (rotor ? 38 : o.selectionRadius + loss.radius) ||
            Math.abs(loss.position[1] - o.position[1]) > (rotor ? 40 : 9)) continue;
        if (rotor && loss.objectType === 'vehicle') continue;
        const scale = Math.max(1, distance);
        kicks.push({ tick: now, dx: dx / scale, dz: dz / scale, power: rotor ? 4 : 8 });
        this.contact.set(loss.id, kicks);
      }
    }
  }

  private visible(frame: WireFrame, o: WireObject): boolean {
    return !o.effectivelyStealthed && !o.disguised && o.presentationOpacity > 0 &&
      (frame.fowShellBypass || o.fowAlpha > .5);
  }

  kicks(loss: Loss): Kick[] {
    const out = this.contact.get(loss.id)?.slice() ?? [];
    for (const blast of this.strikes) {
      const nuclear = blast.kind === 'nuclear';
      const dx = loss.position[0] - blast.position.x, dz = loss.position[2] - blast.position.z;
      const distance = Math.hypot(dx, dz), reach = (nuclear ? NEUTRON_REACH : blast.radius * 1.3) + loss.radius;
      if (distance >= reach) continue;
      const arrival = blast.start + (nuclear ? neutronHitTick(Math.min(NEUTRON_REACH, distance)) : 0);
      if (arrival < loss.frame - 5 || this.tick < arrival) continue;
      const scale = Math.max(1, distance);
      out.push({ tick: Math.max(loss.frame, arrival), dx: dx / scale, dz: dz / scale,
        power: (nuclear ? 54 : Math.min(26, blast.radius * .45)) * (1 - distance / reach),
        vaporize: nuclear && distance < NEUTRON_REACH * .48 });
    }
    return out.sort((a, b) => a.tick - b.tick).slice(-12);
  }
}

// Piecewise ballistic arc and damped skid. Horizontal travel remains after the
// bounce so a vehicle, a second shell and a blast front can move a wreck again.
export function impulse(kick: Kick, tick: number, mobility = 1): [number, number] {
  const t = Math.max(0, (tick - kick.tick) / 30);
  const speed = kick.power * mobility;
  const throwTime = Math.min(1.7, speed * .046);
  const flight = Math.min(t, throwTime);
  const skid = Math.max(0, t - throwTime);
  const bounce = Math.min(skid, throwTime * .3);
  return [speed * (.64 * flight + .11 * (1 - Math.exp(-5 * skid))),
    32 * (flight * (throwTime - flight) + bounce * (.3 * throwTime - bounce))];
}
