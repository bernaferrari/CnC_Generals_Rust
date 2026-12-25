import * as THREE from 'three';
import { describe, expect, it, vi } from 'vitest';
import { CombatVolumes, type GasBody } from './CombatVolumes.ts';

function plume(x: number, y: number, z: number): GasBody {
  return {
    center: new THREE.Vector3(x, y, z),
    radii: new THREE.Vector3(4, 7, 4),
    color: new THREE.Color(0.2, 0.2, 0.2),
    emission: new THREE.Color(0, 0, 0),
    density: 1.6, noise: 0.5, seed: 1234, groundY: 0,
  };
}

function camera(): THREE.PerspectiveCamera {
  const c = new THREE.PerspectiveCamera(55, 1.5, 1, 600);
  c.position.z = 100;
  c.updateMatrixWorld();
  return c;
}

describe('combat volume pass', () => {
  it('does no GPU work for empty, invisible, expired or out-of-frustum gas', () => {
    const renderer = {} as THREE.WebGLRenderer;
    const depth = new THREE.DepthTexture(600, 400);
    const volumes = new CombatVolumes();
    const up = new THREE.Vector3(0, 1, 0);
    expect(volumes.render(renderer, camera(), depth, [], 0, up)).toBeNull();
    expect(volumes.render(renderer, camera(), depth, [
      plume(0, 0, 200), plume(800, 0, 0), plume(0, 0, -900),
      { ...plume(0, 0, 0), density: 0 },
    ], 0, up)).toBeNull();
    volumes.dispose();
    depth.dispose();
  });

  it('bins bounded candidates, preserves trails and rings, and restores renderer state on failure', () => {
    const depth = new THREE.DepthTexture(601, 401);
    const volumes = new CombatVolumes();
    const c = camera();
    const sun = new THREE.Vector3(0, 1, 0);
    const original = new THREE.WebGLRenderTarget(601, 401);
    const draw = vi.fn((scene: THREE.Scene) => scene.children[0] as THREE.Mesh<THREE.InstancedBufferGeometry, THREE.ShaderMaterial>);
    const renderer = {
      autoClear: true,
      getRenderTarget: () => original, getActiveCubeFace: () => 0, getActiveMipmapLevel: () => 0,
      getClearAlpha: () => 0.8, getClearColor: (out: THREE.Color) => out.set(0x152333),
      setClearColor: vi.fn(), setRenderTarget: vi.fn(), clear: vi.fn(), render: draw,
    };
    const pass = (bodies: GasBody[]) => volumes.render(renderer as unknown as THREE.WebGLRenderer, c, depth, bodies, 12, sun);
    const offscreen = plume(95, 0, 0);
    expect(pass([offscreen])).toBeNull();
    const output = pass([{ ...offscreen, axis: new THREE.Vector3(45, 0, 0) }]);
    expect(output?.image).toMatchObject({ width: 301, height: 201 });
    const mesh = draw.mock.results[0].value;
    expect(mesh.geometry.instanceCount).toBeGreaterThan(0);
    expect(mesh.geometry.instanceCount).toBeLessThan(640);
    expect(mesh.material.uniforms.uSceneDepth.value).toBe(depth);
    expect(pass([{ ...offscreen, ring: 38, roll: 0.7 }])).toBe(output);
    expect(mesh.material.uniforms.uBodies.value.image.data[3]).toBe(38);
    expect(mesh.material.uniforms.uBodies.value.image.data[19]).toBeCloseTo(0.7);
    pass(Array.from({ length: 300 }, () => plume(0, 0, 0)));
    expect(mesh.geometry.getAttribute('tile').getY(0)).toBe(mesh.material.uniforms.uCandidates.value.image.width);
    draw.mockImplementationOnce(() => { throw new Error('render failed'); });
    expect(() => pass([plume(0, 0, 0)])).toThrow('render failed');
    expect(renderer.autoClear).toBe(true);
    expect(renderer.setRenderTarget).toHaveBeenLastCalledWith(original, 0, 0);
    expect(renderer.setClearColor).toHaveBeenLastCalledWith(new THREE.Color(0x152333), 0.8);
    volumes.dispose();
    original.dispose();
    depth.dispose();
  });
});
