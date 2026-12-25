import { Group, InstancedMesh, Vector3 } from 'three';
import { describe, expect, it, vi } from 'vitest';
import type { W3DModelCache } from '../../assets/W3DModelCache.ts';
import { OfflineDemoProvider } from '../../protocol/OfflineDemoProvider.ts';
import { combatPreview } from '../../protocol/CombatPreview.ts';
import type { WireDestruction, WireEvent, WireWorldProp } from '../../protocol/types.ts';
import { CombatHistory } from './CombatHistory.ts';
import { DestructionHistory } from './DestructionHistory.ts';
import { Ruins } from './Ruins.ts';

const base = new OfflineDemoProvider().nextFrame();
const actor = base.objects.find(o => o.templateName === 'AmericaBarracks')!;
const loss: WireDestruction = {
  id: actor.id, frame: 12, isStructure: true, templateName: actor.templateName, modelKey: 'UBBarracks',
  position: actor.position, radius: actor.selectionRadius, height: actor.maxHeightAbovePosition,
};
const removal: WireEvent = { kind: 'objectDestroyed', objectId: actor.id, targetId: null,
  position: null, amount: null, templateName: null, destroyed: null };
const tree = (x: number): WireWorldProp => ({ modelKey: 'PTPine', templateName: 'Tree', orientation: 0,
  position: [x, 0, 0], scale: 1, isTree: true });
const visible = () => true;
const flat = () => 0;

describe('visible destruction', () => {
  it('follows the shock front, keeps trees down past the plume and restores them on a backward seek', () => {
    const h = new CombatHistory();
    const frames = combatPreview('nuke', { ...base, objects: [] }, new Vector3(), flat);
    h.destruction.build([tree(60), tree(-210), tree(211)]);
    h.reset(frames);
    const seek = (tick: number, canSee = visible) => {
      h.sample(frames[tick]);
      h.destruction.sample(frames[tick], tick, canSee);
      return h.destruction.propDamage.map(d => [d.index, ...d.direction]);
    };
    expect(seek(47)).toEqual([]);
    expect(seek(48)).toEqual([[0, 1, 0]]);
    expect(seek(72)).toHaveLength(1);
    expect(seek(73)).toEqual([[0, 1, 0], [1, -1, 0]]);
    expect(seek(1020, () => false)).toEqual([]);
    expect(seek(1020)).toHaveLength(2);
    expect(seek(44)).toEqual([]);
    expect(seek(1050)).toHaveLength(2);
  });

  it('ignores high explosions, muzzle flashes, missing objects and sales', () => {
    const history = new CombatHistory();
    const h = history.destruction;
    h.build([tree(5)], flat);
    h.blast({ kind: 'muzzle', id: 1, radius: 10, position: new Vector3(), start: 0 });
    h.blast({ kind: 'blast', id: 2, radius: 10, position: new Vector3(0, 35, 0), start: 0 });
    history.observe({ ...base, frame: 1, events: [], objects: [actor], particleSystems: [] });
    const hidden = { ...base, frame: 2, objects: [], events: [], particleSystems: [] };
    history.observe(hidden);
    h.sample(hidden, 10, visible);
    expect(h.propDamage).toHaveLength(0);
    expect(h.ruins).toHaveLength(0);
    history.observe({ ...hidden, frame: 11, objects: [actor] });
    history.observe({ ...hidden, frame: 12, objects: [{ ...actor, destroyed: true }],
      destructions: [], events: [removal] });
    h.sample(hidden, 15, visible);
    expect(h.ruins).toHaveLength(0);
    expect(history.strikes).toHaveLength(0);
  });

  it('retains the last pose across dropped frames, respects fog and expires with Rust wreckage', () => {
    const h = new DestructionHistory();
    const before = { ...base, frame: 11, objects: [actor], events: [], fowShellBypass: true };
    const after = { ...before, frame: 14, objects: [], destructions: [loss] };
    h.observe(before);
    h.observe(after);
    h.observe({ ...after, frame: 15 });
    h.sample(after, 15, () => false);
    expect(h.ruins).toHaveLength(0);
    h.sample(after, 15, visible);
    expect(h.ruins).toMatchObject([{ id: actor.id, age: .1, actor }]);
    expect(h.collapsing.get(actor.id)?.actor).toBe(actor);
    h.sample(before, 16, visible);
    expect(h.ruins).toHaveLength(0);
    h.observe({ ...after, frame: 1112, destructions: [] });
    h.sample(after, 1112, visible);
    expect(h.ruins).toHaveLength(0);
    h.reset();
    h.observe(before);
    h.observe({ ...after, destructions: undefined, events: [removal] });
    h.sample(after, 14, visible);
    expect(h.ruins).toMatchObject([{ id: actor.id, frame: 14 }]);
  });

  it('releases loaded and still-loading rubble on rewind, retaining debris for old packs', async () => {
    const ruins = new Ruins();
    const handle = { root: new Group(), dispose: vi.fn() };
    const cache = { loadRubble: vi.fn(async () => handle) };
    const records = [{ ...loss, age: 2, orientation: 1.2, meshScale: .8 }];
    const debris = ruins.group.children[0] as InstancedMesh;
    ruins.update(records, flat, visible);
    expect(debris.count).toBeGreaterThan(0);
    ruins.reset(cache as unknown as W3DModelCache);
    ruins.update(records, flat, visible);
    ruins.update([], flat, visible);
    await Promise.resolve();
    expect(handle.dispose).toHaveBeenCalledOnce();
    expect(handle.root.parent).toBeNull();
    ruins.update(records, flat, visible);
    await Promise.resolve();
    ruins.update(records, flat, visible);
    expect(handle.root.parent).toBe(ruins.group);
    expect(handle.root.rotation.y).toBe(1.2);
    expect(handle.root.scale.x).toBe(.8);
    expect(debris.count).toBe(0);
    ruins.update([], flat, visible);
    expect(handle.root.parent).toBeNull();
    expect(handle.dispose).toHaveBeenCalledTimes(2);
    ruins.dispose();
  });
});
