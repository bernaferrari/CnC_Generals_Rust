import * as THREE from 'three';
import { describe, expect, it, vi } from 'vitest';
import { OfflineDemoProvider } from '../../protocol/OfflineDemoProvider.ts';
import type { WireWaterArea } from '../../protocol/types.ts';
import { FowSystem } from '../fow/FowSystem.ts';
import { buildDemoVegetation } from '../props/DemoVegetation.ts';
import { WaterRenderer } from './WaterRenderer.ts';
import { waterGeometry } from './WaterSurface.ts';

const river: WireWaterArea = {
  // A bend with the upstream edge at indices 1–2 and a repeated closing point.
  points: [[0, 3, 10], [0, 4, 0], [4, 4, 0], [4, 3, 6], [10, 0, 6], [10, 0, 10], [0, 3, 10]],
  riverStart: 1,
  isRiver: true,
};

describe('water geometry', () => {
  it('preserves the shoreline and authored elevation while turning the current around a bend', () => {
    const geometry = waterGeometry(river)!;
    expect(geometry.index?.count).toBe(12);
    const positions = geometry.getAttribute('position');
    expect(positions.count).toBe(6);
    expect(positions.getY(1)).toBe(4);
    expect(positions.getY(4)).toBe(0);
    const current = geometry.getAttribute('current');
    expect(current.getY(1)).toBeCloseTo(1);
    expect(current.getY(2)).toBeCloseTo(1);
    expect(current.getX(0)).toBeCloseTo(Math.SQRT1_2);
    expect(current.getX(3)).toBeCloseTo(Math.SQRT1_2);
    expect(current.getX(4)).toBeCloseTo(1);
    expect(current.getX(5)).toBeCloseTo(1);
    for (let i = 0; i < positions.count; i++) expect(geometry.getAttribute('normal').getY(i)).toBeGreaterThan(0);
    geometry.dispose();
  });

  it('supports an unpaired river tip and keeps standing water still', () => {
    const area: WireWaterArea = {
      points: [[0, 7, 0], [2, 7, 0], [2, 7, 4], [1, 7, 6], [0, 7, 4]],
      riverStart: 0,
      isRiver: true,
    };
    const channel = waterGeometry(area)!;
    expect(channel.getAttribute('current').getY(3)).toBe(1);
    const lake = waterGeometry({ ...area, isRiver: false })!;
    expect(lake.getAttribute('current').array.every(v => v === 0)).toBe(true);
    channel.dispose();
    lake.dispose();
  });
});

describe('water renderer', () => {
  it('places repeatable bank groves on dry land with two instanced batches offline', () => {
    const demo = new OfflineDemoProvider();
    const props = demo.world.props!;
    expect(props.length).toBeGreaterThan(0);
    expect(props).toEqual(new OfflineDemoProvider().world.props);
    expect(props.every(({ position: [x, , z] }) =>
      demo.sampleHeight(x, z) > demo.world.waterRules.waterHeight && Math.abs(z - 480) > 28)).toBe(true);
    const batches = buildDemoVegetation(props);
    expect(batches).toHaveLength(2);
    expect(batches.reduce((sum, mesh) => sum + mesh.count, 0)).toBe(props.length);
    for (const mesh of batches) {
      expect(mesh.geometry.hasAttribute('color')).toBe(true);
      mesh.dispose();
      mesh.geometry.dispose();
      mesh.material.dispose();
    }
  });

  it('keeps the demo river inside its banks and below both bridge abutments', () => {
    const demo = new OfflineDemoProvider();
    const { waterRules, waterAreas, bridgeSegments } = demo.world;
    const { points } = waterAreas[0];
    for (const [x, , z] of points) {
      expect(demo.sampleHeight(x, z)).toBeGreaterThan(waterRules.waterHeight);
    }
    for (let i = 0; i < points.length / 2; ++i) {
      const [east, , z] = points[i + 1];
      const [west] = points[(points.length - i) % points.length];
      expect(demo.sampleHeight((west + east) / 2, z)).toBeLessThan(waterRules.waterHeight);
    }
    const bridge = bridgeSegments[0];
    for (const [x, y, z] of [bridge.start, bridge.end]) expect(demo.sampleHeight(x, z)).toBeCloseTo(y);
    for (const unit of demo.nextFrame().objects) expect(unit.position[1]).toBeGreaterThan(waterRules.waterHeight);
  });

  it('shares waves, receives shadows, and releases only its own resources when changing worlds', () => {
    const fow = new FowSystem();
    const water = new WaterRenderer(fow);
    const demo = new OfflineDemoProvider();
    const world = demo.world;
    world.waterAreas.push(river);
    const bed = { texture: new THREE.DataTexture(), minX: -20, minZ: -20, sizeX: 300, sizeZ: 300 };
    const releaseTerrain = vi.spyOn(bed.texture, 'dispose');
    water.build(world, bed);
    const [a, b] = water.group.children as THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial>[];
    expect(a.material).toBe(b.material);
    expect(a.receiveShadow).toBe(true);
    const uniforms = a.material.uniforms;
    expect(uniforms.uHeightTex.value).toBe(bed.texture);
    expect(uniforms.uShroudTex).toBe(fow.uniforms.uShroudTex);
    const releaseWaves = vi.spyOn(uniforms.uWaves.value, 'dispose');
    const releaseMaterial = vi.spyOn(a.material, 'dispose');
    water.settings.waveSpeed = 0.5;
    water.update(8, new THREE.Vector3(0, 1, 0), new THREE.Color(1, 1, 1), 1.5);
    expect(uniforms.uTime.value).toBe(4);
    expect(uniforms.uSunColor.value.r).toBeCloseTo(1.5);
    const frame = demo.nextFrame();
    frame.dynamicLights = [{ position: [450, 28, 475], color: [1, 0.5, 0], radius: 40, intensity: 2 }];
    water.update(9, new THREE.Vector3(0, 1, 0), new THREE.Color(), 1, frame);
    expect(uniforms.uLightCount.value).toBe(1);
    expect(uniforms.uLightPos.value[0].toArray()).toEqual([450, 28, 475, 40]);
    expect(uniforms.uRotorCount.value).toBe(1);
    frame.objects.find(obj => obj.objectType === 'aircraft')!.fowAlpha = 0;
    frame.dynamicLights = [];
    water.update(10, new THREE.Vector3(0, 1, 0), new THREE.Color(), 1, frame);
    expect(uniforms.uRotorCount.value).toBe(0);
    expect(uniforms.uLightCount.value).toBe(0);
    water.build(world, { ...bed, texture: null });
    expect(releaseMaterial).toHaveBeenCalledOnce();
    expect(releaseWaves).not.toHaveBeenCalled();
    const next = water.group.children[0] as THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial>;
    expect(next.material.uniforms.uHasBed.value).toBe(false);
    water.dispose();
    expect(releaseWaves).toHaveBeenCalledOnce();
    expect(releaseTerrain).not.toHaveBeenCalled();
    bed.texture.dispose();
    fow.dispose();
  });
});
