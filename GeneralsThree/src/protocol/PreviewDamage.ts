// The effects viewer has no simulation. Resolve hits only while constructing
// its synthetic recording. Live and captured matches supply their own results.
import { damageModel } from '../assets/DamageModels.ts';
import { neutronDamage, neutronHitTick } from './StrikeRules.ts';
import type { WireDestruction, WireFrame, WireObject } from './types.ts';

type Point = WireObject['position'];
type Damage = 'explosion' | 'flame' | 'radiation' | 'toxin';

export interface PreviewImpact {
  tick: number;
  center: Point;
  kind: 'explosion' | 'flame';
  damage: number;
  radius: number;
  secondary?: { radius: number; damage: number };
}

function tree(o: WireObject): boolean {
  return o.isTree ?? /^(tree|ptpalm|ptpine|pttree|bush)/i.test(o.templateName);
}

// The pack's final snapshot carries the armor resolved by Rust. Older packs
// and the procedural demonstration use stock coefficients by template.
function coefficient(o: WireObject, type: Damage): number {
  if (o.previewDefense) return o.previewDefense[type];
  if (tree(o)) return type === 'flame' ? 1 : 0;
  if (o.isStructure) {
    if (type === 'radiation') return 0;
    if (type === 'toxin') return 0.01;
    if (type === 'flame') return 0.5;
    return /commandcenter/i.test(o.templateName) ? 0.8 : 1;
  }
  if (type === 'explosion') return 1;
  if (o.objectType === 'infantry') return type === 'flame' ? 1.5 : 1;
  if (o.objectType === 'vehicle' && /tank|dozer/i.test(o.templateName)) return type === 'radiation' ? 0.5 : 0.25;
  return type === 'toxin' ? 0.5 : 1;
}

function destructionRecord(o: WireObject, center: Point, frame: number): WireDestruction {
  const [x, , z] = o.position;
  const dx = x - center[0], dz = z - center[2], d = Math.hypot(dx, dz);
  return {
    id: o.id, frame, position: o.position, templateName: o.templateName, modelKey: o.modelKey,
    orientation: o.orientation, meshScale: o.meshScale,
    radius: o.selectionRadius, height: o.maxHeightAbovePosition, isStructure: o.isStructure,
    isTree: tree(o), direction: d > 0 ? [dx / d, dz / d] : [1, 0],
  };
}

// Sim/special_power_strikes/registry_fields.rs uses distance to the edge
// of the 3D sphere. Fall back to selection bounds for older recordings.
function range(o: WireObject, center: Point): number {
  const [x, y, z] = o.position;
  const height = o.previewDefense?.centerHeight ?? o.maxHeightAbovePosition * 0.5;
  const radius = o.previewDefense?.sphereRadius ?? Math.hypot(o.selectionRadius, height);
  return Math.hypot(x - center[0], y + height - center[1], z - center[2]) - radius;
}

export function resolvePreviewDamage(frames: WireFrame[], impacts: PreviewImpact[], models?: readonly string[]): void {
  let objects = frames[0].objects;
  for (const frame of frames) {
    const tick = frame.frame;
    const hits = impacts.filter(impact => impact.tick === tick);
    const pulses = frame.damageFields?.filter(f => (tick - f.spawnFrame) % (f.tickIntervalFrames ?? 1) === 0) ?? [];
    const waves = frame.nuclearBursts?.filter(b => b.elapsedTicks >= 1 && b.elapsedTicks <= 28) ?? [];
    frame.objects = objects;
    if (!hits.length && !pulses.length && !waves.length) continue;
    // Unchanged actors and untouched ticks share their data with the previous
    // frame. Never mutate the source pack or a pose already recorded.
    for (let i = 0; i < objects.length; ++i) {
      const o = objects[i];
      if (o.destroyed || /^(GenericBridge|SupplyPile|SupplyDock|OilSupply)/i.test(o.templateName)) continue;
      let health = o.healthCurrent;
      let collapse: Point | undefined;
      const hit = (center: Point, amount: number, type: Damage) => {
        if (collapse || amount <= 0) return;
        const toppled = tree(o) && type === 'explosion';
        health = toppled ? 0 : Math.max(0, health - amount * coefficient(o, type));
        if (health === 0) collapse = center;
      };
      for (const b of waves) {
        const [x, y, z] = o.position;
        const planar = Math.hypot(x - b.center[0], z - b.center[2]);
        if (neutronHitTick(planar) === b.elapsedTicks) {
          hit(b.center, neutronDamage(Math.hypot(planar, y - b.center[1])), 'explosion');
        }
      }
      for (const h of hits) {
        const d = range(o, h.center);
        if (d <= h.radius) hit(h.center, h.damage, h.kind);
        else if (h.secondary && d <= h.secondary.radius) hit(h.center, h.secondary.damage, h.kind);
      }
      for (const f of pulses) {
        if (o.previewDefense?.airborne ?? (o.objectType === 'aircraft')) continue;
        if ((o.isUnit || o.isStructure) && range(o, f.center) < f.radius) hit(f.center, f.damagePerTick ?? 0, f.kind);
      }
      if (health === o.healthCurrent) continue;
      if (frame.objects === objects) frame.objects = objects.slice();
      const fraction = health / Math.max(1, o.healthMax);
      frame.objects[i] = { ...o, healthCurrent: health, healthFraction: fraction, destroyed: !!collapse,
        bodyDamageState: collapse ? 3 : fraction <= 0.25 ? 2 : fraction <= 0.5 ? 1 : 0 };
      if (collapse) {
        (frame.destructions ??= []).push(destructionRecord(o, collapse, tick));
      } else if (models && o.isStructure && fraction <= 0.5) {
        const variant = damageModel(o.modelKey, fraction <= 0.25 ? 'E' : 'D', models);
        if (variant) {
          const building = frame.objects[i];
          building.modelKey = variant;
          building.drawModels = o.drawModels.map((m, index) => index === 0 ? { ...m, modelKey: variant } : m);
        }
      }
    }
    objects = frame.objects;
  }
}
