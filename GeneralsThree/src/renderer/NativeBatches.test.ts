import { BoxGeometry, InstancedMesh, MeshBasicMaterial, Scene } from 'three';
import { expect, it } from 'vitest';
import { NativeBatches } from './NativeBatches.ts';

it('keeps dynamic native effects within the uniform limit and restores counts after drawing', () => {
  const scene = new Scene();
  const native = new NativeBatches();
  const pool = new InstancedMesh(new BoxGeometry(), new MeshBasicMaterial(), 4096);
  pool.count = 0;
  scene.add(pool);
  native.render(scene, () => expect(pool.visible).toBe(false));
  expect(pool.visible).toBe(true);
  pool.count = 44;
  native.render(scene, () => {
    expect(pool.count).toBeGreaterThan(1000);
    expect(pool.instanceMatrix.array.slice(44 * 16, pool.count * 16).every(x => x === 0)).toBe(true);
  });
  expect(pool.count).toBe(44);
  pool.count = 12;
  expect(() => native.render(scene, () => { throw Error('device lost'); })).toThrow('device lost');
  expect(pool.count).toBe(12);
  expect(pool.instanceMatrix.array[12 * 16]).toBe(0);
  pool.geometry.dispose();
  pool.material.dispose();
  pool.dispose();
});
