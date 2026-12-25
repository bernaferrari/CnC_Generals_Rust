import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { damageBase, damageModel } from '../assets/DamageModels.ts';
import { fieldLoad } from '../renderer/vfx/CombatScene.ts';
import { combatPreview, type PreviewKind } from './CombatPreview.ts';
import { OfflineDemoProvider } from './OfflineDemoProvider.ts';
import type { WireObject } from './types.ts';

const base = new OfflineDemoProvider().nextFrame();
function building(id: number, x: number, overrides: Partial<WireObject> = {}): WireObject {
  return {
    ...base.objects.find(o => o.templateName === 'AmericaBarracks')!,
    id, position: [x, 0, 0], healthCurrent: 2000, healthMax: 2000,
    selectionRadius: 0, maxHeightAbovePosition: 0, modelKey: 'UBBarracks', ...overrides,
  };
}

function simulate(kind: PreviewKind, objects: WireObject[]) {
  return combatPreview(kind, { ...base, objects }, new Vector3(), () => 0, ['UBBarracks_D', 'UBBarracks_E']);
}

describe('preview damage at 30 Hz', () => {
  it('advances one shell through the scene, topples trees and damages distant buildings only once', () => {
    const actors = [
      building(1, 60), building(2, 150), building(3, 210.01),
      building(4, -210, { isTree: true, isStructure: false, templateName: 'TreePalm' }),
      building(5, 140), building(6, 0, { position: [0, 240, 0] }),
    ];
    const frames = simulate('nuke', actors);
    expect(frames[47].objects[0].destroyed).toBe(false);
    expect(frames[48].destructions).toMatchObject([{ id: 1, frame: 48, direction: [1, 0] }]);
    expect(frames[59].objects[1].healthCurrent).toBe(2000);
    const survivor = frames[60].objects[1];
    expect(survivor.healthCurrent).toBeCloseTo(599.86, 2);
    expect(survivor.modelKey).toBe('UBBarracks_D');
    expect(frames[60].objects[4].modelKey).toBe('UBBarracks_E');
    expect(frames[72].objects[3].destroyed).toBe(false);
    expect(frames[73].destructions).toMatchObject([{ id: 4, isTree: true, direction: [-1, 0] }]);
    expect(frames[997].damageFields).toHaveLength(1);
    expect(frames[998].damageFields).toHaveLength(0);
    expect(frames[1050].objects[1]).toBe(survivor);
    expect(frames[1050].objects[2].healthCurrent).toBe(2000);
    expect(frames[1050].objects[5].healthCurrent).toBe(1700);
    expect(actors.every(o => !o.destroyed && o.healthCurrent === 2000 && o.modelKey === 'UBBarracks')).toBe(true);
    expect(frames.flatMap(f => f.destructions ?? [])).toHaveLength(2);
  });

  it('applies the shell, secondary band and armored radiation pulses separately', () => {
    const tank = building(1, 0, { templateName: 'AmericaTankCrusader', isUnit: true, isStructure: false,
      objectType: 'vehicle', healthCurrent: 1000, healthMax: 1000 });
    const f = simulate('radiation', [tank, building(2, 50), building(3, 60), building(4, 61)]);
    const hp = (tick: number) => f[tick].objects.map(o => o.healthCurrent);
    expect(hp(8)).toEqual([1000, 2000, 2000, 2000]);
    expect(hp(9)).toEqual([592.5, 1600, 1980, 2000]);
    expect(hp(31)).toEqual(hp(9));
    expect(hp(32)).toEqual([585, 1600, 1980, 2000]);
    expect(hp(960)).toEqual([300, 1600, 1980, 2000]);
    expect(f[909].damageFields).toHaveLength(0);
    expect(fieldLoad(f[32].damageFields![0], 32)).toBeCloseTo(15 / 80 * (1 + .994 ** 23));
    expect(fieldLoad(f[32].damageFields![0], 909)).toBe(0);
  });

  it('poisons ground units, spares aircraft and respects the building armor coefficient', () => {
    const ground = building(1, 0, { position: [-186, 0, 24], objectType: 'infantry',
      isUnit: true, isStructure: false, healthCurrent: 30, healthMax: 30 });
    const f = simulate('toxin', [ground, { ...ground, id: 2, objectType: 'aircraft' },
      building(3, -186, { position: ground.position })]);
    expect(f[19].objects.map(o => o.healthCurrent)).toEqual([15, 30, 1999.85]);
    expect(f[20].destructions).toMatchObject([{ id: 1, frame: 20 }]);
    expect(f[1450].objects[1].healthCurrent).toBe(30);
    expect(f[1450].objects[2].healthCurrent).toBeCloseTo(2000 - 90 * .15);
    expect(fieldLoad(f[20].damageFields![0], 20.5)).toBeCloseTo(15 / 80 * (1 + .98 ** 15) * .98 ** .5);
    expect(f[1401].damageFields).toHaveLength(0);
  });

  it('uses captured armor, airborne status and collision geometry ahead of template guesses', () => {
    const defense = { airborne: false, explosion: .25, radiation: 2, toxin: 0, flame: 1,
      centerHeight: 0, sphereRadius: 12 };
    const onGround = building(1, 61, { previewDefense: defense });
    const airborne = building(2, 61, { previewDefense: { ...defense, airborne: true } });
    const edge = building(3, 62, { previewDefense: defense });
    const f = simulate('radiation', [onGround, airborne, edge]);
    expect(f[9].objects.map(o => o.healthCurrent)).toEqual([1870, 1900, 1900]);
    expect(f[32].objects.map(o => o.healthCurrent)).toEqual([1840, 1900, 1900]);
  });

  it('matches civilian and faction weather suffixes, construction and incomplete packs', () => {
    expect(damageBase('buildings/UBBarracks_A4.W3D')).toBe('UBBarracks');
    expect(damageBase('CB_Long_Name')).toBe('CB_Long_Name');
    expect(damageModel('CBHouse_ESNG', 'R', ['CBHouse_R', 'CBHOUSE_RNS'])).toBe('CBHOUSE_RNS');
    expect(damageModel('UBPower_A6NS', 'D', ['UBPower_D', 'UBPower_DS'])).toBe('UBPower_DS');
    expect(damageModel('CBHouse_D', 'R', ['CBHouse_D'])).toBeUndefined();
  });
});
