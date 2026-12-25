import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import type { WireLaserBeam } from '../../protocol/types.ts';
import { VfxRenderer } from './VfxRenderer.ts';

function batch(vfx: VfxRenderer, name: string) {
  return vfx.group.getObjectByName('vfx-' + name) as THREE.InstancedMesh<THREE.PlaneGeometry, THREE.MeshBasicMaterial>;
}

describe('VfxRenderer', () => {
  it('uploads only live ranges, fades dust with per-instance alpha and leaves idle buffers alone', () => {
    const vfx = new VfxRenderer();
    const camera = new THREE.PerspectiveCamera();
    const smoke = batch(vfx, 'smoke');
    const glow = batch(vfx, 'glow');
    vfx.spawnBurst(1, 2, 3, 3, 'InfantryDustTrails');
    vfx.update(0.2, camera, [], [], [], []);
    expect(smoke.count).toBe(3);
    expect(smoke.material.blending).toBe(THREE.NormalBlending);
    expect(smoke.instanceMatrix.updateRanges).toEqual([{ start: 0, count: 48 }]);
    expect(glow.instanceMatrix.version).toBe(0);
    const rgba = smoke.geometry.getAttribute('color');
    expect(rgba.itemSize).toBe(4);
    expect(rgba.getW(0)).toBeGreaterThan(0);
    expect(rgba.getW(0)).toBeLessThan(1);
    const version = smoke.instanceMatrix.version;
    vfx.update(3, camera, [], [], [], []);
    expect(smoke.visible).toBe(false);
    expect(smoke.count).toBe(0);
    expect(smoke.instanceMatrix.version).toBe(version);
    vfx.spawnBurst(0, 0, 0, 20, 'ExplosionSmall');
    vfx.update(0.04, camera, [], [], [], []);
    expect(glow.material.blending).toBe(THREE.AdditiveBlending);
    expect(glow.count).toBeGreaterThan(0);
    expect(smoke.count).toBeGreaterThan(0);
    expect(glow.count + smoke.count).toBe(20);
    vfx.dispose();
  });

  it('preserves authored bends and soft edges without rebuilding a beam mesh per segment', () => {
    const vfx = new VfxRenderer();
    const camera = new THREE.PerspectiveCamera();
    camera.position.z = 80;
    const beam: WireLaserBeam = {
      from: [0, 0, 0], to: [20, 0, 0], beamIndex: 0, innerColor: [1, 0.5, 0.1, 1],
      scrollOffset: 0, textureName: '',
      softEdge: { numBeams: 2, innerWidth: 1, outerWidth: 3, outerColor: [1, 0.6, 0.2, 0.1], tilingScalar: 1, scrollRate: 0 },
      segments: [
        { start: [0, 0, 0], end: [10, 10, 0], width: 1, tileFactor: 1, scrollOffset: 0 },
        { start: [10, 10, 0], end: [20, 0, 0], width: 1, tileFactor: 1, scrollOffset: 0 },
      ],
    };
    vfx.update(0, camera, [beam], [], [], []);
    const mesh = batch(vfx, 'beam');
    expect(mesh.count).toBe(4);
    const m = new THREE.Matrix4();
    mesh.getMatrixAt(0, m);
    expect(new THREE.Vector3().setFromMatrixPosition(m).toArray()).toEqual([5, 5, 0]);
    mesh.getMatrixAt(2, m);
    expect(new THREE.Vector3().setFromMatrixPosition(m).toArray()).toEqual([15, 5, 0]);
    expect(mesh.geometry.getAttribute('color').getW(1)).toBeCloseTo(0.1);
    vfx.update(0, camera, [{ ...beam, segments: [] }], [], [], []);
    expect(batch(vfx, 'beam')).toBe(mesh);
    expect(mesh.count).toBe(2);
    vfx.update(0, camera, [], [], [], []);
    expect(mesh.visible).toBe(false);
    vfx.dispose();
  });
});
