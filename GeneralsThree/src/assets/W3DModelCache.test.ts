import * as THREE from 'three';
import { describe, expect, it, vi } from 'vitest';
import { W3DModelCache } from './W3DModelCache.ts';
import { infantryPose } from './InfantryPose.ts';
import { recolorHousePixels, TextureCache } from './TextureCache.ts';
import { EngineClient, FrameInterpolator } from '../protocol/EngineClient.ts';
import { OfflineDemoProvider } from '../protocol/OfflineDemoProvider.ts';
import { encodeFloat32, encodeUint8, type WireW3DMesh, type WireW3DModel } from '../protocol/types.ts';
import { EntityRenderer } from '../renderer/entities/EntityRenderer.ts';
import { propElevation } from '../renderer/props/PropAndTreeRenderer.ts';

const floats = (...values: number[]) => encodeFloat32(new Float32Array(values));
const identity = new THREE.Matrix4().toArray();
const translated = new THREE.Matrix4().makeTranslation(0, 4, 0).toArray();
const mesh: WireW3DMesh = {
  name: 'Hull', containerName: 'Tank', vertexCount: 3, indexCount: 3,
  positionsB64: floats(0, 0, 0, 1, 0, 0, 0, 1, 0),
  normalsB64: floats(0, 0, 1, 0, 0, 1, 0, 0, 1), uvsB64: floats(0, 0, 1, 0, 0, 1),
  colorsB64: '', indicesB64: encodeUint8(new Uint8Array(new Uint32Array([0, 1, 2]).buffer)),
  isSkin: false, isCameraAligned: false, isCameraOriented: false, isTwoSided: false,
  isHouseColorMesh: false, hasExplicitVertexColors: false, localTransform: identity,
  material: {
    name: 'steel', diffuse: [1, 1, 1], specular: [0, 0, 0], emissive: [0.1, 0.2, 0.3],
    shininess: 0, opacity: 1, blendMode: 'opaque', alphaTest: false, alphaRef: 0.5,
    textureName: null, usesZhcTexture: false, uPerSec: 0, vPerSec: 0, uScale: 1, vScale: 1,
  },
};

function modelWith(...meshes: WireW3DMesh[]): WireW3DModel {
  return {
    name: 'Tank', resolvedFrom: 'Tank', boundsMin: [0, 0, 0], boundsMax: [1, 1, 1], meshes,
    hierarchy: { name: 'root', pivots: [
      { name: 'ROOTTRANSFORM', parentIndex: -1, bindGlobalMatrix: translated, localMatrix: translated },
    ] },
    hlodSubObjects: [{ meshName: 'Tank.Hull', boneIndex: 0, isAggregate: false, isDazzle: false, isEmitter: false }],
    animations: [{
      name: 'door', frameRate: 1, numFrames: 2, sampleFrames: [0, 1], pivotCount: 1,
      globalMatricesB64: floats(...identity, ...translated),
    }],
  };
}

function setup(model: WireW3DModel) {
  const client = new EngineClient({ onFrame: vi.fn(), onConnectionChange: vi.fn(), onWorldChanged: vi.fn() });
  const load = vi.spyOn(client, 'fetchModel').mockResolvedValue(model);
  const textures = new TextureCache(name => name);
  const cache = new W3DModelCache(client, textures);
  return { cache, load, textures };
}

describe('retail W3D rendering', () => {
  it('lowers outstretched hands and samples missing walk clips without pose drift', () => {
    const root = new THREE.Group();
    const pivots = new Map<string, THREE.Object3D>();
    for (const side of ['l', 'r']) {
      const upper = new THREE.Bone(), hand = new THREE.Bone(), thigh = new THREE.Bone();
      hand.position.z = side === 'l' ? 4 : -4;
      upper.add(hand);
      root.add(upper, thigh);
      pivots.set(`unit ${side} uppera`, upper);
      pivots.set(`unit ${side} hand`, hand);
      pivots.set(`unit ${side} thigh`, thigh);
    }
    const pose = infantryPose(pivots)!;
    const left = pivots.get('unit l thigh')!;
    expect(pivots.get('unit l hand')!.getWorldPosition(new THREE.Vector3()).y).toBeLessThan(-3);
    pose(1);
    expect(left.rotation.z).toBeCloseTo(-pivots.get('unit r thigh')!.rotation.z);
    pose(-1);
    pose(0);
    expect(left.rotation.z).toBeCloseTo(0);
    expect(infantryPose(pivots)).toBeNull();
  });

  it('keeps joint-local positions and shares the skin buffer across independent poses', () => {
    const model = modelWith({ ...mesh, isSkin: true, boneIndicesB64: encodeUint8(new Uint8Array(6)) });
    const { cache } = setup(model);
    const first = cache.buildHandleFromWire(model, [1, 0, 0, 1]);
    const second = cache.buildHandleFromWire(model, [0, 0, 1, 1]);
    first.applyAnimation(0, 0.25);
    second.applyAnimation(0, 1, false);
    first.root.position.y = 10;
    first.root.updateMatrixWorld();
    second.root.updateMatrixWorld();
    const a = first.meshesByName.get('hull')![0], b = second.meshesByName.get('hull')![0];
    expect(a.geometry).toBe(b.geometry);
    expect(a.getVertexPosition(0, new THREE.Vector3()).y).toBeCloseTo(1);
    expect(b.getVertexPosition(0, new THREE.Vector3()).y).toBeCloseTo(4);
    first.dispose();
    second.dispose();
    cache.dispose();
  });

  it('restores split parts and original opacity after state, flash and shroud changes', async () => {
    const model = modelWith(mesh, { ...mesh, material: { ...mesh.material, opacity: 0.35, blendMode: 'alpha' } });
    const { cache, load } = setup(model);
    const entities = new EntityRenderer(cache);
    const obj = new OfflineDemoProvider().nextFrame().objects[0];
    obj.drawModels = [{ modelKey: 'Tank', moduleIndex: 0, animationMode: 'Manual', animationName: 'tank.door',
      subObjectVisibility: [{ name: 'tank.hull', hidden: true }] }];
    obj.fowAlpha = obj.isExplored = 0;
    const step = () => entities.reconcile([obj], new FrameInterpolator(), 1, 2, 1 / 60, () => 0, true, true);
    step();
    expect(load).not.toHaveBeenCalled();
    obj.isExplored = 1;
    step();
    await vi.waitFor(() => expect(entities.group.getObjectByName('w3d:Tank')).toBeDefined());
    obj.selectionFlashRemaining = 12;
    obj.selectionFlashColor = [1, 0, 0];
    step();
    const parts = entities.group.getObjectsByProperty('name', 'Hull') as THREE.Mesh<THREE.BufferGeometry, THREE.MeshStandardMaterial>[];
    expect(parts).toHaveLength(2);
    expect(parts.every(p => !p.visible)).toBe(true);
    expect(parts[0].material.transparent).toBe(true);
    expect(parts[1].material.opacity).toBeCloseTo(0.35 * 0.55);
    obj.fowAlpha = 1;
    obj.selectionFlashRemaining = 0;
    obj.drawModels[0].subObjectVisibility = [];
    step();
    expect(parts.every(p => p.visible)).toBe(true);
    expect(parts[0].material.emissive.toArray()).toEqual([0.1, 0.2, 0.3]);
    expect(parts[0].material.transparent).toBe(false);
    expect(parts[1].material.opacity).toBeCloseTo(0.35);
    expect(parts[1].material.transparent).toBe(true);
    expect(parts[1].material.depthWrite).toBe(false);
    entities.dispose();
    cache.dispose();
  });

  it('preserves shading and alpha boundaries for masked and palette liveries', () => {
    const pixels = new Uint8ClampedArray([180, 30, 60, 120, 22, 32, 42, 255]);
    recolorHousePixels(pixels, 'Art/ZHCA_worker.tga', [0, 0, 0.8]);
    expect(Array.from(pixels)).toEqual([30, 30, 180, 255, 22, 32, 42, 255]);
    const palette = new Uint8ClampedArray(68);
    recolorHousePixels(palette, 'zhcd_House.tga', [0, 1, 0]);
    expect(palette[1]).toBe(255);
    expect(palette[61]).toBe(35);
    expect(palette[65]).toBe(0);
  });

  it('restores ground height without losing authored prop offsets', () => {
    const hm = { heightRange: 159.375, minHeight: 0 };
    expect(propElevation([0, 0.078431375, 0], () => 12.5, hm)).toBeCloseTo(12.5);
    expect(propElevation([0, 2.5, 0], () => 11, { minHeight: -1, heightRange: 24 })).toBe(13);
  });
});
