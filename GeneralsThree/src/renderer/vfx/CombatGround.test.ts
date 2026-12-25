import * as THREE from 'three';
import { describe, expect, it, vi } from 'vitest';
import { OfflineDemoProvider } from '../../protocol/OfflineDemoProvider.ts';
import { encodeInt16, type WireWorld } from '../../protocol/types.ts';
import { FowSystem } from '../fow/FowSystem.ts';
import { CombatGround, FIELD_COLORS } from './CombatGround.ts';
import type { CombatBlast, CombatField } from './CombatScene.ts';

const demo = new OfflineDemoProvider();
const world: WireWorld = {
  ...demo.world,
  mapPath: 'maps/a.map',
  heightmap: {
    ...demo.world.heightmap!, scale: 10, width: 3, height: 1, borderSize: 0,
    tileNdxesB64: encodeInt16(new Int16Array([0, 6, 9])),
  },
  textureClasses: ['Sand', 'Ice', 'Brick'].map((name, firstTile) =>
    ({ name, firstTile, numTiles: 1, width: 1, resolvedTexture: null })),
  waterAreas: [{ points: [[0, 7, 0], [40, 7, 0], [40, 3, 40], [0, 3, 40]], isRiver: true, riverStart: 0 }],
  bridgeSegments: [{ start: [0, 15, 20], end: [40, 19, 20], width: 6, templateName: 'Deck' }],
  roadSegments: [{ ...demo.world.roadSegments[0], from: [0, 0, 50], to: [40, 0, 50],
    templateName: 'AsphaltRoad', width: 8, widthInTexture: .5 }],
};
const height = (_x: number, z: number) => z < 10 ? 9 : 1;
const blast: CombatBlast = {
  id: 48, position: new THREE.Vector3(20, 9, 2), age: .23, surface: 'concrete', radius: 33, nuclear: false,
};
const field: CombatField = { id: 48, kind: 'gamma', position: blast.position, age: 2, radius: 55, strength: .8 };
type Mark = THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial>;

describe('combat ground', () => {
  it('finds exposed materials on packed tiles, sloped rivers, decks and road shoulders', () => {
    const fow = new FowSystem();
    const ground = new CombatGround();
    ground.build(world, height, fow, false);
    expect([5, 15, 25].map(x => ground.surfaceAt(x, 5))).toEqual(['sand', 'snow', 'concrete']);
    expect(ground.surfaceAt(20, 12)).toBe('water');
    expect(ground.heightAt(20, 12)).toBeCloseTo(5.8);
    expect(ground.surfaceAt(20, 20)).toBe('concrete');
    expect(ground.heightAt(20, 20)).toBeCloseTo(17.25);
    expect(ground.surfaceAt(20, 51)).toBe('concrete');
    expect(ground.surfaceAt(20, 53)).toBe('earth');
    const splash = { ...blast, surface: 'water' as const, position: new THREE.Vector3(20, 4, 30) };
    ground.update([splash], [], .23);
    const wet = ground.group.getObjectByName('impact-ripples') as Mark;
    const vertices = wet.geometry.getAttribute('position');
    expect(vertices.count).toBe(6);
    for (let i = 0; i < vertices.count; i++) {
      expect(vertices.getY(i)).toBeCloseTo(7.08 - .1 * vertices.getZ(i));
    }
    ground.update([{ ...splash, age: 3 }], [], 3);
    expect(wet.parent).toBeNull();
    ground.dispose();
    fow.dispose();
  });

  it('replays debris exactly when seeking and releases expired or hidden effects', () => {
    const fow = new FowSystem();
    const ground = new CombatGround();
    ground.build(world, height, fow, false);
    ground.update([blast], [field], 2);
    const crater = ground.group.getObjectByName('impact-crater') as Mark;
    const stain = ground.group.getObjectByName('field-gamma') as Mark;
    const fragments = ground.group.getObjectByName('blast-fragments') as THREE.InstancedMesh;
    const motes = ground.group.getObjectByName('field-motes') as THREE.InstancedMesh;
    expect(stain.material.uniforms.uTint.value).toBe(FIELD_COLORS.gamma);
    expect(stain.material.uniforms.uFallout.value).toBe(false);
    expect(stain.material.uniforms.uShroudTex).toBe(fow.uniforms.uShroudTex);
    expect(motes.count).toBeGreaterThan(0);
    expect(fragments.count).toBeGreaterThan(0);
    const snapshot = () => fragments.instanceMatrix.array.slice(0, fragments.count * 16);
    const launch = snapshot();
    ground.update([{ ...blast, age: .8 }], [], 3);
    expect(stain.parent).toBeNull();
    expect(snapshot()).not.toEqual(launch);
    ground.update([blast], [], 2);
    expect(ground.group.getObjectByName('impact-crater')).toBe(crater);
    expect(snapshot()).toEqual(launch);
    const release = vi.spyOn(crater.geometry, 'dispose');
    ground.update([{ ...blast, age: 12 }], [], 14);
    expect(release).toHaveBeenCalledOnce();
    vi.spyOn(fow, 'visibleAt').mockReturnValue(false);
    ground.update([blast], [field], 2);
    expect(ground.group.children.some(c => c.visible)).toBe(false);
    ground.dispose();
    expect(ground.group.children).toHaveLength(0);
    fow.dispose();
  });

  it('separates radioactive fallout from liquid toxins and replays a drifting shower of embers', () => {
    const fow = new FowSystem();
    const ground = new CombatGround();
    ground.build(world, height, fow, false);
    const radiation = { ...field, kind: 'radiation' as const };
    ground.update([], [radiation], 2);
    const film = ground.group.getObjectByName('field-radiation') as Mark;
    expect(film.material.uniforms.uFallout.value).toBe(true);
    const motes = ground.group.getObjectByName('field-motes') as THREE.InstancedMesh;
    const snapshot = () => motes.instanceMatrix.array.slice(0, motes.count * 16);
    const shower = snapshot();
    expect(motes.count).toBeGreaterThan(0);
    ground.update([], [{ ...radiation, age: 2.5 }], 2.5);
    expect(snapshot()).not.toEqual(shower);
    ground.update([], [radiation], 2);
    expect(snapshot()).toEqual(shower);
    ground.dispose();
    fow.dispose();
  });

  it('follows the bridge pressure front beyond the damage radius and can switch to WebGPU', () => {
    const fow = new FowSystem();
    const releaseFow = vi.spyOn(fow.uniforms.uShroudTex.value, 'dispose');
    const ground = new CombatGround();
    ground.build(world, height, fow, false);
    const burst = { ...blast, radius: 180, nuclear: true, frontRadius: 235, frontStrength: .68 };
    ground.update([burst], [], 1);
    const mark = ground.group.getObjectByName('impact-crater') as Mark;
    mark.geometry.computeBoundingBox();
    expect(mark.geometry.boundingBox!.max.x).toBeGreaterThan(burst.position.x + 235);
    expect(mark.material.uniforms.uFront.value).toBeCloseTo(235 / 180);
    expect(mark.material.uniforms.uPressure.value).toBe(.68);
    ground.update([{ ...burst, age: 25 }], [], 25);
    expect(mark.parent).toBeNull();
    ground.build(world, height, fow, true);
    ground.update([blast], [field], 2);
    const fallback = ground.group.getObjectByName('field-gamma') as THREE.Mesh<THREE.BufferGeometry, THREE.MeshBasicMaterial>;
    expect(fallback.material.isMeshBasicMaterial).toBe(true);
    const release = vi.spyOn(fallback.material.map!, 'dispose');
    ground.dispose();
    expect(release).toHaveBeenCalledOnce();
    expect(releaseFow).not.toHaveBeenCalled();
    fow.dispose();
  });
});
