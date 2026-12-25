import { describe, expect, it } from 'vitest';
import { Vector3 } from 'three';
import { OfflineDemoProvider } from '../../protocol/OfflineDemoProvider.ts';
import type { WireWorldProp } from '../../protocol/types.ts';
import { DestructionHistory } from '../vfx/DestructionHistory.ts';

function tree(x: number, z = 0, y = 0): WireWorldProp {
  return { isTree: true, templateName: 'Pine', modelKey: 'PTPine', position: [x,y,z], scale: 1, orientation: 0 };
}
const frame = new OfflineDemoProvider().nextFrame();
const visible = () => true;

describe('secondary tree damage', () => {
  it('sweeps adjacent trunks in order, respecting cliff edges and rewind', () => {
    const h = new DestructionHistory();
    h.build([tree(8), tree(31), tree(52), tree(28,9), tree(19,0,18)]);
    h.blast({ id: 1, start: 30, radius: 10, kind: 'blast', position: new Vector3() });
    const at = (tick: number) => {
      h.sample(frame, tick, visible);
      return h.propDamage.map(p => p.index);
    };
    expect(at(38)).toEqual([0]);
    expect(at(62)).toEqual([0, 1]);
    expect(at(95)).toEqual([0, 1, 2]);
    expect(at(24)).toEqual([]);
    expect(at(95)).toEqual([0, 1, 2]);
    h.reset();
    expect(at(95)).toEqual([]);
  });

  it('spreads napalm downwind without propagating through the entire forest', () => {
    const h = new DestructionHistory();
    h.build([tree(3), tree(3,18), tree(3,-18), tree(3,36), tree(3,54), tree(3,72)]);
    h.observe({ ...frame, windXz: [0, 1] });
    h.blast({ id: 2, start: 0, radius: 5, kind: 'napalm', position: new Vector3() });
    h.sample(frame, 230, visible);
    expect(h.propDamage.filter(p => p.burning).map(p => p.index)).toEqual([0, 1, 3, 4]);
    h.sample(frame, 230, () => false);
    expect(h.propDamage).toHaveLength(0);
  });
});
