import * as THREE from 'three';
import { describe, expect, it, vi } from 'vitest';
import { OfflineDemoProvider } from '../../protocol/OfflineDemoProvider.ts';
import { encodeInt16, type WireWorld } from '../../protocol/types.ts';
import { FowSystem } from '../fow/FowSystem.ts';
import { CombatGround, FIELD_COLORS } from './CombatGround.ts';
import { CombatPlumes } from './CombatPlumes.ts';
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

  it('separates radioactive fallout from liquid toxins and replays the motes by simulation time', () => {
    const fow = new FowSystem();
    const ground = new CombatGround();
    ground.build(world, height, fow, false);
    const radiation = { ...field, kind: 'radiation' as const };
    ground.update([], [radiation], 2);
    const film = ground.group.getObjectByName('field-radiation') as Mark;
    expect(film.material.uniforms.uFallout.value).toBe(true);
    const grid = film.material.uniforms.uGrid.value as THREE.DataTexture;
    const released = vi.spyOn(grid, 'dispose');
    const motes = ground.group.getObjectByName('field-motes') as THREE.InstancedMesh;
    const snapshot = () => motes.instanceMatrix.array.slice(0, motes.count * 16);
    const shower = snapshot();
    expect(motes.count).toBeGreaterThan(0);
    expect(motes.count).toBeLessThanOrEqual(Math.floor(4 + .3 * field.radius));
    ground.update([], [{ ...radiation, age: 2.5 }], 2.5);
    expect(snapshot()).not.toEqual(shower);
    ground.update([], [radiation], 2);
    expect(snapshot()).toEqual(shower);
    expect(film.material.uniforms.uGrid.value).toBe(grid);
    ground.dispose();
    expect(released).toHaveBeenCalledOnce();
    fow.dispose();
  });

  it('casts more ionization tracks at high doses and none in safe or flooded cells', () => {
    const fow = new FowSystem();
    const ground = new CombatGround();
    ground.build(world, height, fow, false);
    const rays = ground.group.getObjectByName('fallout-tracks') as THREE.InstancedMesh;
    const ash = ground.group.getObjectByName('fallout-ash') as THREE.InstancedMesh;
    const counts = (dose: number) => {
      const radiation = { ...field, kind: 'radiation' as const, radius: 200, strength: 1 - Math.exp(-1.6 * dose) };
      ground.update([], [radiation], 3);
      return [rays.count, ash.count];
    };
    expect(counts(.09)).toEqual([0, 0]);
    const [few] = counts(.4);
    const [many, flakes] = counts(2);
    expect(few).toBeGreaterThan(0);
    expect(many).toBeGreaterThan(3 * few);
    expect(many).toBeLessThanOrEqual(1400);
    expect(flakes).toBeGreaterThan(0);
    // This 8-unit source lies wholly in the river, south of the bridge.
    ground.update([], [{ ...field, kind: 'radiation', radius: 8, position: new THREE.Vector3(8, 4, 25) }], 3);
    expect(rays.count).toBe(0);
    expect(ash.count).toBe(0);
    const film = ground.group.getObjectByName('field-radiation') as Mark;
    expect(film.material.uniforms.uGrid.value.image.data.some((v: number) => v !== 0)).toBe(false);
    ground.dispose();
    fow.dispose();
  });

  it('copies live doses across tile boundaries and separates wet toxin from dry ash', () => {
    const fow = new FowSystem();
    const ground = new CombatGround();
    ground.build(world, height, fow, false);
    ground.update([], [], 1, undefined, [
      [248, 88, 2, .5, 0, 0, 0],
      [264, 88, 2, 0, .75, 1, 0],
    ]);
    const tiles = ground.group.children.filter(c => c.name === 'contamination-tile') as Mark[];
    expect(tiles).toHaveLength(2);
    const disposals = tiles.map(tile => {
      const u = tile.material.uniforms;
      const grid = u.uGrid.value as THREE.DataTexture;
      const column = u.uGridCenter.value.x === 128 ? 17 : 1;
      const index = (7 * grid.image.width + column) * 4;
      const bytes = grid.image.data as Uint8Array;
      expect([...bytes.slice(index, index + 8)]).toEqual([255, 255, 0, 0, 0, 0, 128, 0]);
      return vi.spyOn(grid, 'dispose');
    });
    ground.update([], [], 2, undefined, []);
    for (const disposed of disposals) expect(disposed).toHaveBeenCalledOnce();
    expect(ground.group.getObjectByName('contamination-tile')).toBeUndefined();
    ground.dispose();
    fow.dispose();
  });

  it('admits trace gas without a step change in density or radius', () => {
    const plumes = new CombatPlumes();
    const bank = (carry: number) => {
      plumes.begin(height);
      plumes.contamination([[72, 72, 0, 1, 0, 0, 0], [88, 72, 0, carry, 0, 0, 0]], []);
      return plumes.bodies[0];
    };
    const clean = bank(0), trace = bank(.009), full = bank(1);
    expect(trace.radii.x / clean.radii.x).toBeCloseTo(1, 1);
    expect(trace.density / clean.density).toBeCloseTo(1, 1);
    expect(full.radii.x / clean.radii.x).toBeCloseTo(Math.SQRT2);
    expect(full.density).toBeCloseTo(clean.density);
    expect(full.center.x).toBe(80);
  });

  it('keeps fallout out of the vapour pass and anchors poison banks to the site across emitter changes', () => {
    const plumes = new CombatPlumes();
    plumes.begin(() => 15);
    plumes.field({ ...field, kind: 'radiation' }, 3);
    plumes.field({ ...field, strength: .02 }, 3);
    expect(plumes.bodies).toHaveLength(0);
    plumes.field(field, 3);
    expect(plumes.bodies).toHaveLength(Math.floor(5 + .13 * field.radius));
    const snapshot = [...plumes.bodies];
    for (const b of snapshot) {
      expect(b.vapour).toBe(true);
      expect(b.center.y).toBeCloseTo(15 + .55 * b.radii.y);
      expect(b.color.g).toBeGreaterThan(b.color.r);
      expect(b.color.b).toBeLessThan(.3);
      expect(b.emission.getHex()).toBe(0);
    }
    plumes.begin(() => 15);
    plumes.field({ ...field, id: 931, age: .03 }, 3);
    expect(plumes.bodies).toEqual(snapshot);
    plumes.begin(() => 15);
    plumes.field(field, 4);
    expect(plumes.bodies[0].center).not.toEqual(snapshot[0].center);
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
    ground.update([{ ...burst, age: 33 }], [], 33);
    expect(mark.material.uniforms.uStrength.value).toBeGreaterThan(.5);
    ground.update([{ ...burst, age: 45 }], [], 45);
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
