import * as THREE from 'three';
import { expect, it, vi } from 'vitest';
import { BuildingSurfaces } from './BuildingSurfaces.ts';

it('shares building surface textures, preserves cutouts and releases each finish once', () => {
  const finishes = new BuildingSurfaces();
  const facade = new THREE.MeshStandardMaterial();
  const wall = new THREE.MeshStandardMaterial();
  const steel = new THREE.MeshStandardMaterial();
  const window = new THREE.MeshStandardMaterial({ alphaTest: .4 });
  finishes.apply(facade, 'CBOffice', 'facade');
  finishes.apply(wall, 'CBOffice_D', 'wall');
  finishes.apply(steel, 'ABPwrPlant', 'pipe');
  finishes.apply(window, 'CBOffice', 'glass');
  expect(window.normalMap).toBeNull();
  expect(facade.normalMap).toBeInstanceOf(THREE.DataTexture);
  expect(wall.normalMap).toBe(facade.normalMap);
  expect(wall.roughnessMap).toBe(facade.roughnessMap);
  expect(steel.normalMap).not.toBe(wall.normalMap);
  const release = vi.spyOn(wall.normalMap!, 'dispose');
  finishes.dispose();
  finishes.dispose();
  expect(release).toHaveBeenCalledOnce();
});
