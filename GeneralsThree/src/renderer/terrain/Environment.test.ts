import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import { OfflineDemoProvider } from '../../protocol/OfflineDemoProvider.ts';
import type { WireBlendTileInfo, WireRoadSegment } from '../../protocol/types.ts';
import { FowSystem } from '../fow/FowSystem.ts';
import { CombatScene } from '../vfx/CombatScene.ts';
import { mirrorCamera } from '../water/WaterReflection.ts';
import { RoadAndBridgeRenderer } from './RoadAndBridgeRenderer.ts';
import { bakeGroundMap, StandardShroud } from './StandardGround.ts';
import { GroundWear } from './GroundWear.ts';
import { roadGeometry } from './RoadSurface.ts';
import { terrainChunks } from './TerrainChunks.ts';
import { blendFlip, triangleHeight } from './TerrainDiagonals.ts';

describe('terrain receivers', () => {
  const tile: WireBlendTileInfo = { blendNdx: 4, horiz: 0, vert: 0, leftDiagonal: 0, rightDiagonal: 0,
    inverted: 0, longDiagonal: 0, customBlendEdgeClass: -1 };

  it('chooses the split independently from blend inversion and ignores custom brushes', () => {
    expect(blendFlip({ ...tile, horiz: 1, inverted: 1 })).toBe(false);
    expect(blendFlip({ ...tile, horiz: 1, inverted: 2 })).toBe(true);
    expect(blendFlip({ ...tile, leftDiagonal: 1, inverted: 1 })).toBe(true);
    expect(blendFlip({ ...tile, rightDiagonal: 1 })).toBe(true);
    expect(blendFlip({ ...tile, rightDiagonal: 1, customBlendEdgeClass: 5 })).toBe(false);
  });

  it('matches triangle interpolation and upward winding on both sides of each split', () => {
    const pos = new Float32Array([0, 0, 0, 1, 3, 0, 0, 6, 1, 1, 2, 1]);
    for (const flip of [0, 1]) {
      const chunk = terrainChunks(pos, 2, 2, new Uint8Array([flip]))[0];
      const mesh = new THREE.Mesh(chunk, new THREE.MeshBasicMaterial());
      for (const [x, z] of [[0.25, 0.6], [0.82, 0.48]]) {
        const ray = new THREE.Raycaster(new THREE.Vector3(x, 10, z), new THREE.Vector3(0, -1, 0));
        const hit = ray.intersectObject(mesh)[0];
        expect(hit.point.y).toBeCloseTo(triangleHeight(0, 3, 6, 2, x, z, !!flip));
      }
      chunk.dispose();
      mesh.material.dispose();
    }
  });
});

describe('road joins', () => {
  const road = (x: number, z: number): WireRoadSegment => ({
    from: [0, 0, 0], to: [x, 0, z], width: 10, widthInTexture: .95, roadTypeId: 1,
    curveRadius: 1.5, endIsAngled: false, startIsAngled: false, startIsJoin: false, endIsJoin: false,
    templateName: 'DirtRoad', textureName: 'TRDirtRoad.tga',
  });

  it('rounds a bend and keeps the ribbon facing the camera at either turn direction', () => {
    for (const dir of [-1, 1]) {
      const shape = roadGeometry([road(50, 0), road(0, dir * 50)], 10, () => 0);
      const p = shape.getAttribute('position');
      const n = shape.getAttribute('normal');
      expect(p.count).toBeGreaterThan(32);
      for (let i = 0; i < n.count; i++) expect(n.getY(i)).toBeGreaterThanOrEqual(0);
      shape.dispose();
    }
  });

  it('uses the right-facing T and four-way atlas stamps without losing any approaches', () => {
    for (const fourWay of [true, false]) {
      const arms = [road(0, 65), road(0, -65), road(-65, 0)];
      if (fourWay) arms.push(road(65, 0));
      const shape = roadGeometry(arms, 10, () => 0);
      const uv = shape.getAttribute('uv');
      expect(uv.getX(0)).toBeGreaterThan(.64);
      expect(uv.getY(0)).toBeCloseTo((fourWay ? 425 : 255) / 512, 0);
      shape.computeBoundingBox();
      expect(shape.boundingBox?.min.x).toBe(-65);
      expect(shape.boundingBox?.max.z).toBe(65);
      shape.dispose();
    }
  });
});

describe('ground memory', () => {
  it('restores a fallen bridge deck when rewinding a frame', () => {
    const { world } = new OfflineDemoProvider();
    world.roadSegments = [];
    world.authoredScorches = [];
    const fow = new FowSystem();
    const roads = new RoadAndBridgeRenderer(null!, null!, fow);
    roads.build(world, () => 0);
    const deck = roads.group.children[0].children[0];
    expect(deck.visible).toBe(true);
    roads.updateBridges([{ index: 0, state: 'rubble' }]);
    expect(deck.visible).toBe(false);
    roads.updateBridges([]);
    expect(deck.visible).toBe(true);
    roads.dispose();
    fow.dispose();
  });

  it('leaves a dark bowl and raised rim after the flash clears, then releases them', () => {
    const frame = new OfflineDemoProvider().nextFrame();
    const fow = new FowSystem(), combat = new CombatScene();
    const wear = new GroundWear(0, 0, 100);
    frame.objects = [];
    frame.frame = 50;
    combat.history.strikes.push({ kind: 'blast', position: new THREE.Vector3(50, 0, 50), start: 42, radius: 34, id: 1 });
    wear.update(frame, combat, fow, () => 0);
    const data = wear.texture.image.data as Uint8Array;
    expect(data.some((v, i) => i % 4 === 0 && v > 200)).toBe(true);
    expect(data.some((v, i) => i % 4 === 1 && v > 160)).toBe(true);
    combat.history.strikes.length = 0;
    frame.frame = 700;
    wear.update(frame, combat, fow, () => 0);
    expect(data.some(v => v > 0)).toBe(true);
    frame.frame = 1900;
    wear.update(frame, combat, fow, () => 0);
    expect(data.some(v => v > 0)).toBe(false);
    wear.dispose();
    fow.dispose();
  });

  it('keeps paired tracks, excludes concealed vehicles and resets on a seek', () => {
    const demo = new OfflineDemoProvider();
    const frame = demo.nextFrame(), combat = new CombatScene(), fow = new FowSystem();
    const vehicle = frame.objects.find(o => o.objectType === 'vehicle')!;
    frame.objects = [vehicle];
    const wear = new GroundWear(0, 0, 100);
    const update = (tick: number, x: number) => {
      vehicle.position = [x, 4, 50];
      frame.frame = tick;
      wear.update(frame, combat, fow, () => 4);
    };
    update(0, 25);
    vehicle.effectivelyStealthed = true;
    update(4, 32);
    const pixels = wear.texture.image.data as Uint8Array;
    expect(pixels.some(v => v !== 0)).toBe(false);
    vehicle.effectivelyStealthed = false;
    update(8, 38);
    update(12, 55);
    const size = wear.texture.image.width;
    const coverage = (z: number) => pixels[(Math.floor(z * size) * size + Math.floor(.46 * size)) * 4 + 2];
    expect(coverage(.5)).toBe(0);
    expect(coverage(.45)).toBeGreaterThan(0);
    expect(coverage(.55)).toBeGreaterThan(0);
    update(0, 25);
    expect(pixels.some(v => v !== 0)).toBe(false);
    wear.dispose();
    fow.dispose();
  });
});

describe('water reflection', () => {
  it.each([THREE.WebGLCoordinateSystem, THREE.WebGPUCoordinateSystem] as const)(
    'clips submerged geometry at the reflection plane in coordinate system %i', system => {
    const camera = new THREE.PerspectiveCamera(45, 1.55, 1, 1700);
    camera.coordinateSystem = system;
    camera.updateProjectionMatrix();
    camera.position.set(11, 140, 300);
    camera.lookAt(0, 17, 0);
    camera.updateMatrixWorld();
    const mirror = new THREE.PerspectiveCamera();
    mirrorCamera(camera, 17, mirror);
    expect(mirror.position.y).toBe(-106);
    const above = new THREE.Vector3(0, 24, 0).project(mirror);
    const below = new THREE.Vector3(0, 12, 0).project(mirror);
    const near = system === THREE.WebGPUCoordinateSystem ? 0 : -1;
    expect(above.z).toBeGreaterThan(near);
    expect(below.z).toBeLessThan(near);
    expect(new THREE.Vector3(0, 17, 0).project(mirror).x).toBeCloseTo(0);
  });
});

describe('standard-material fallback', () => {
  it('bakes independent material colors and updates shroud without rebaking the map', () => {
    const world = new OfflineDemoProvider().world;
    world.heightmap = { ...world.heightmap!, width: 2, height: 2 };
    const corners = new Uint8Array([0, 0, 0, 2, 1, 1, 0, 2, 0, 0, 0, 2, 1, 1, 0, 2]);
    const layers = new THREE.DataArrayTexture(new Uint8Array([255, 0, 0, 128, 0, 255, 0, 128]), 1, 1, 2);
    const texture = bakeGroundMap(world, layers, corners);
    const data = texture.image.data as Uint8Array;
    expect(data[0]).toBeGreaterThan(230);
    expect(data[4 * (texture.image.width - 1) + 1]).toBeGreaterThan(230);
    const geom = new THREE.BufferGeometry();
    const shroud = new StandardShroud([geom], new Float32Array(12), 2, 2);
    const fow = new FowSystem();
    const { uniforms } = fow;
    uniforms.uShroudActive.value = 1;
    (uniforms.uShroudTex.value.image.data as Uint8Array)[0] = 0;
    shroud.update(uniforms);
    expect(geom.getAttribute('color').getX(0)).toBeLessThan(.1);
    uniforms.uShroudActive.value = 0;
    shroud.update(uniforms);
    expect(geom.getAttribute('color').getX(0)).toBe(1);
    fow.dispose();
    geom.dispose();
    texture.dispose();
    layers.dispose();
  });
});
