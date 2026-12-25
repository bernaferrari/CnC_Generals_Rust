import type { WireDestruction, WireFrame, WireObject, WireWorldProp } from '../../protocol/types.ts';
import { NEUTRON_REACH, neutronHitTick } from '../../protocol/StrikeRules.ts';
import { TreeFall, type FallenProp } from '../props/TreeFall.ts';
import type { PropDamage } from '../props/PropDestruction.ts';
import type { Detonation } from './CombatHistory.ts';
import { ActorDamage, type Kick } from '../entities/ActorDamage.ts';

// Main/game_logic/gunnery.rs retains a fallen building for this long.
const SMOULDER_TICKS = 1100;

export interface Loss extends WireDestruction { actor?: WireObject }
export interface Collapse extends Loss { age: number; kicks?: Kick[]; rubbleReady?: boolean }

function tree(o: WireObject): boolean {
  return o.isTree ?? /^(tree|bush|ptpalm|ptpine)/i.test(o.templateName);
}

// Static scenery isn't part of the headless simulation. Actors are separate:
// only a confirmed kill may replace an actor with debris. Missing from view,
// garrisoned or temporarily absent does not mean destroyed.
export class DestructionHistory {
  readonly actors = new ActorDamage();
  private props: readonly WireWorldProp[] = [];
  private treeFall?: TreeFall;
  private wind: readonly number[] = [0, 0];
  private readonly fallen = new Map<number, FallenProp>();
  private readonly losses = new Map<number, Loss>();
  private previous?: WireFrame;
  private height?: (x: number, z: number) => number;
  readonly propDamage: PropDamage[] = [];
  readonly ruins: Collapse[] = [];
  readonly collapsing = new Map<number, Collapse>();

  build(props: readonly WireWorldProp[], height?: (x: number, z: number) => number): void {
    this.height = height;
    this.props = props;
    this.treeFall = new TreeFall(props);
    this.reset();
  }

  reset(): void {
    this.actors.reset();
    this.fallen.clear();
    this.wind = [0, 0];
    this.losses.clear();
    this.previous = undefined;
    this.clearSample();
  }

  private clearSample(): void {
    this.propDamage.length = this.ruins.length = 0;
    this.collapsing.clear();
  }

  blast(s: Detonation): void {
    this.actors.blast(s);
    if (s.kind === 'muzzle' || s.kind === 'hit') return;
    const nuke = s.kind === 'nuclear';
    if (!nuke && this.height && s.position.y - this.height(s.position.x, s.position.z) >= 0.65 * s.radius) return;
    const radius = nuke ? NEUTRON_REACH : s.radius;
    const front: FallenProp[] = [];
    for (let index = 0; index < this.props.length; index++) {
      const p = this.props[index];
      const [x, , z] = p.position;
      const dx = x - s.position.x, dz = z - s.position.z;
      const d2 = dx * dx + dz * dz;
      if (d2 > radius * radius) continue;
      const building = !p.isTree && /^(CB|AB|GB|NB)/i.test(p.modelKey);
      if (!p.isTree && !(building && (nuke || s.kind === 'fuel'))) continue;
      const d = Math.sqrt(d2);
      const arrival = nuke ? neutronHitTick(d) : Math.round(8 * d / radius);
      const tick = s.start + arrival;
      const previous = this.fallen.get(index);
      if (previous && previous.tick <= tick) continue;
      const fall: FallenProp = { index, tick, direction: d > 0 ? [dx / d, dz / d] : [1, 0],
        burning: !building && (s.kind === 'napalm' || s.kind === 'fuel' || (nuke && d < radius * 0.85)),
        kind: building ? 'structure' : 'tree' };
      this.fallen.set(index, fall);
      if (!building) front.push(fall);
    }
    this.treeFall?.propagate(this.fallen, front, this.wind);
  }

  observe(frame: WireFrame): void {
    this.wind = frame.windXz ?? [0, 0];
    for (const [id, loss] of this.losses) {
      if (frame.frame - loss.frame >= SMOULDER_TICKS) this.losses.delete(id);
    }
    const actor = (id: number) => this.previous?.objects.find(o => o.id === id) ?? frame.objects.find(o => o.id === id);
    for (const death of frame.destructions ?? []) {
      if (frame.frame - death.frame >= SMOULDER_TICKS) continue;
      const old = this.losses.get(death.id);
      if (!old || old.frame < death.frame) this.losses.set(death.id, { ...death, actor: actor(death.id) });
    }
    // Old packs only have target IDs. Use the last visible pose, never
    // infer destruction by comparing this frame's object list with the last.
    for (const e of frame.destructions ? [] : frame.events) {
      const id = e.kind === 'objectDestroyed' ? e.objectId : e.kind === 'damageApplied' && e.destroyed ? e.targetId : null;
      if (id === null || this.losses.has(id)) continue;
      const o = actor(id);
      if (!o || (!o.isStructure && !o.isUnit && !tree(o)) || (!frame.fowShellBypass && o.fowAlpha < 0.5)
        || o.effectivelyStealthed || o.disguised || o.presentationOpacity <= 0) continue;
      this.losses.set(id, {
        id, frame: frame.frame, position: o.position, templateName: o.templateName, modelKey: o.modelKey,
        isStructure: o.isStructure, isTree: tree(o), radius: o.selectionRadius, height: o.maxHeightAbovePosition,
        objectType: o.objectType, teamColor: o.teamColor, orientation: o.orientation, meshScale: o.meshScale,
        actor: o,
      });
    }
    this.actors.observe(frame, this.losses);
    this.previous = frame;
  }

  sample(frame: WireFrame, tick: number, visible: (x: number, z: number) => boolean): void {
    this.actors.tick = tick;
    this.clearSample();
    for (const p of this.fallen.values()) {
      if (tick < p.tick) continue;
      const [x, , z] = this.props[p.index].position;
      if (!visible(x, z)) continue;
      this.propDamage.push({ ...p, age: (tick - p.tick) / 30 });
    }
    if (!this.losses.size) return;
    const alive = new Set(frame.objects.filter(o => !o.destroyed).map(o => o.id));
    for (const loss of this.losses.values()) {
      if (alive.has(loss.id) || tick < loss.frame || !visible(loss.position[0], loss.position[2])) continue;
      if (!loss.isStructure && !loss.isTree && !loss.actor?.isUnit &&
        !/^(infantry|vehicle|aircraft)$/.test(loss.objectType ?? '')) continue;
      const collapse = { ...loss, age: (tick - loss.frame) / 30, kicks: this.actors.kicks(loss) };
      this.ruins.push(collapse);
      if (loss.actor && (!loss.isTree || collapse.age < 1.5)) this.collapsing.set(loss.id, collapse);
    }
  }
}
