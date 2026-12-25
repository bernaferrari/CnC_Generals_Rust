import * as THREE from 'three';
import { describe, expect, it, vi } from 'vitest';
import type { TextureCache } from '../../assets/TextureCache.ts';
import type { W3DModelCache } from '../../assets/W3DModelCache.ts';
import { encodeFloat32, encodeUint8, type WireW3DMesh, type WireW3DModel, type WireWorldProp } from '../../protocol/types.ts';
import { PropAndTreeRenderer, type PropDamage } from './PropAndTreeRenderer.ts';

function prop(modelKey: string, x: number, isTree = true): WireWorldProp {
  return { templateName: modelKey, modelKey, position: [x, .25 * x, 17], orientation: .78, scale: 1, isTree };
}

function matrix(mesh: THREE.InstancedMesh, slot: number): THREE.Matrix4 {
  const m = new THREE.Matrix4();
  mesh.getMatrixAt(slot, m);
  return m;
}

function tint(mesh: THREE.InstancedMesh, slot: number): THREE.Color {
  const c = new THREE.Color();
  mesh.getColorAt(slot, c);
  return c;
}

function part(name: string, y: number): WireW3DMesh {
  const vertices = new Float32Array([0, 0, 0, 10, 0, 0, 0, 20, 4]);
  return {
    name, containerName: '', vertexCount: 3, indexCount: 3,
    positionsB64: encodeFloat32(vertices), normalsB64: encodeFloat32(vertices),
    indicesB64: encodeUint8(new Uint8Array(new Uint32Array([0, 1, 2]).buffer)),
    uvsB64: encodeFloat32(new Float32Array(6)), colorsB64: '',
    isSkin: false, isCameraAligned: false, isCameraOriented: false,
    isTwoSided: false, isHouseColorMesh: false, hasExplicitVertexColors: false,
    localTransform: new THREE.Matrix4().makeTranslation(0, y, 0).toArray(),
    material: {
      name, diffuse: [1, 1, 1], specular: [0, 0, 0], emissive: [0, 0, 0], shininess: 0, opacity: 1,
      blendMode: 'opaque', alphaTest: false, alphaRef: 0, textureName: null, usesZhcTexture: false,
      uPerSec: 0, vPerSec: 0, uScale: 1, vScale: 1,
    },
  };
}
const building: WireW3DModel = {
  name: 'Tower', resolvedFrom: '', boundsMin: [0, 0, 0], boundsMax: [10, 40, 4],
  meshes: [part('storey', 0), part('roof', 20)], hierarchy: null, hlodSubObjects: [], animations: [],
};

describe('prop destruction', () => {
  it('hinges the intended tree uphill after regrouping, settles, rewinds and restores all instance attributes', () => {
    const props = [prop('PTPine01', 5), prop('PTPine04', 21), prop('', 22), prop('PTBush12', 30), prop('PTPine01', 55)];
    const source = structuredClone(props);
    const renderer = new PropAndTreeRenderer({} as W3DModelCache, {} as TextureCache);
    renderer.build(props, false, x => x * .25);
    const [trees, shrubs] = renderer.group.children as THREE.InstancedMesh[];
    expect(trees.count).toBe(3);
    const upright = trees.instanceMatrix.array.slice(), shades = trees.instanceColor!.array.slice();
    const tree: PropDamage = { index: 4, kind: 'tree', age: .42, direction: [2, 0] };
    renderer.updateDestruction([tree]);
    const midway = matrix(trees, 1);
    expect(midway.elements[4]).toBeGreaterThan(.1);
    expect(midway.elements[5]).toBeGreaterThan(.55);
    expect(tint(trees, 1).g).toBeLessThan(.42);
    expect(matrix(trees, 0).toArray()).toEqual(Array.from(upright.slice(0, 16)));
    expect(matrix(trees, 2).toArray()).toEqual(Array.from(upright.slice(32, 48)));
    const bush: PropDamage = { index: 3, age: 3, kind: 'tree', direction: [0, -1] };
    renderer.updateDestruction([{ ...tree, age: 3 }, bush]);
    const fallen = matrix(trees, 1);
    expect(fallen.elements.slice(12, 15)).toEqual(props[4].position);
    const [dx, dy, dz] = fallen.elements.slice(4, 7);
    expect(dx).toBeGreaterThan(.8);
    expect(dy).toBeCloseTo(.25 * dx + .09 * Math.hypot(dx, dz));
    expect(fallen.determinant()).toBeGreaterThan(0);
    expect(matrix(shrubs, 0).elements[5]).toBeCloseTo(.23);
    const version = trees.instanceMatrix.version;
    renderer.updateDestruction([{ ...tree, age: 4 }, bush]);
    expect(trees.instanceMatrix.version).toBe(version);
    renderer.updateDestruction([tree]);
    expect(matrix(trees, 1)).toEqual(midway);
    expect(matrix(shrubs, 0).elements[5]).toBe(1);
    renderer.updateDestruction([]);
    expect(trees.instanceMatrix.array).toEqual(upright);
    expect(trees.instanceColor!.array).toEqual(shades);
    expect(props).toEqual(source);
    renderer.dispose();
  });

  it('applies pending damage to every part of a late W3D load and preserves the original bind offsets on rewind', async () => {
    const cache = { loadModelData: vi.fn().mockResolvedValue(building) } as unknown as W3DModelCache;
    const renderer = new PropAndTreeRenderer(cache, {} as TextureCache);
    const props = [prop('Tower', 4, false), prop('Tower', 92, false)];
    renderer.build(props, true);
    const hit: PropDamage = { index: 1, age: 5, kind: 'structure', direction: [0, 1] };
    renderer.updateDestruction([hit]);
    await Promise.resolve();
    const [storey, roof] = renderer.group.children as THREE.InstancedMesh[];
    expect(matrix(storey, 1).elements.slice(12, 15)).toEqual(props[1].position);
    expect(matrix(roof, 1).elements[13]).toBeCloseTo(23 + .09 * 20);
    expect(matrix(roof, 1).elements[14]).toBeCloseTo(17 + .14 * 20);
    expect(matrix(roof, 0).elements[13]).toBe(21);
    expect(tint(roof, 1).g).toBeLessThan(.25);
    expect(tint(roof, 0).g).toBeGreaterThan(.9);
    renderer.updateDestruction([]);
    expect(matrix(roof, 1).elements.slice(12, 15)).toEqual([92, 43, 17]);
    expect(tint(roof, 1).g).toBeGreaterThan(.9);
    renderer.dispose();
  });

  it('discards a previous world’s pending hits and stale model callbacks', async () => {
    const cache = { loadModelData: vi.fn().mockResolvedValue(building) } as unknown as W3DModelCache;
    const renderer = new PropAndTreeRenderer(cache, {} as TextureCache);
    renderer.build([prop('Tower', 4, false)], true);
    renderer.updateDestruction([{ index: 0, age: 5, kind: 'structure', direction: [0, 0] }]);
    renderer.build([prop('PTPine01', 50)], false);
    await Promise.resolve();
    expect(renderer.batchCount).toBe(1);
    expect(matrix(renderer.group.children[0] as THREE.InstancedMesh, 0).elements[5]).toBe(1);
    renderer.dispose();
  });
});
