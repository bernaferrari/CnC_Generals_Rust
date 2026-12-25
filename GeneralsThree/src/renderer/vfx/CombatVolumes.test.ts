import * as THREE from 'three';
import { describe, expect, it, vi } from 'vitest';
import { CombatVolumes, volumeMip, fitGasBodies, MAX_BODIES, type GasBody } from './CombatVolumes.ts';
import { CombatPlumes } from './CombatPlumes.ts';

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
  it('packs billows into two channels and filters all three axes for the native mip', () => {
    const data = new Uint8Array([0, 80, 2, 78, 4, 76, 6, 74, 8, 72, 10, 70, 12, 68, 14, 66]);
    const volume = new THREE.Data3DTexture(data, 2, 2, 2);
    const mip = volumeMip(volume);
    expect(mip.format).toBe(THREE.RGFormat);
    expect(mip.image.data).toEqual(new Uint8Array([7, 73]));
    mip.dispose();
    volume.dispose();
  });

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
    expect(mesh.geometry.getAttribute('tile').getY(0)).toBe(1);
    expect(mesh.material.uniforms.uBodies.value.image.data[7]).toBeCloseTo(300 * 1.6 / 4);
    pass(Array.from({ length: 200 }, () => ({ ...plume(0, 0, 0), ring: 7 })));
    expect(mesh.geometry.getAttribute('tile').getY(0)).toBe(mesh.material.uniforms.uCandidates.value.image.width);
    const fire = { ...plume(0, 0, 0), emission: new THREE.Color(4, .5, .1) };
    volumes.render(renderer as unknown as THREE.WebGLRenderer, c, depth, [fire, fire], 12, sun, true);
    expect(mesh.material.uniforms.uNight.value).toBe(1);
    expect(mesh.material.uniforms.uFireCount.value).toBe(1);
    pass([plume(0, 0, 0)]);
    expect(mesh.material.uniforms.uNight.value).toBe(0);
    expect(mesh.material.uniforms.uFireCount.value).toBe(0);
    draw.mockImplementationOnce(() => { throw new Error('render failed'); });
    expect(() => pass([plume(0, 0, 0)])).toThrow('render failed');
    expect(renderer.autoClear).toBe(true);
    expect(renderer.setRenderTarget).toHaveBeenLastCalledWith(original, 0, 0);
    expect(renderer.setClearColor).toHaveBeenLastCalledWith(new THREE.Color(0x152333), 0.8);
    volumes.dispose();
    original.dispose();
    depth.dispose();
  });

  it('feeds native rays the same ring, gas, fire and shadow candidates across resizes', () => {
    const volumes = new CombatVolumes();
    const c = camera();
    const sun = new THREE.Vector3(1, 2, 0);
    const bodies = [
      { ...plume(0, 0, 0), ring: 20, roll: 0.8, emission: new THREE.Color(6, 1, 0) },
      { ...plume(4, 1, 0), vapour: true },
    ];
    const first = volumes.prepare(c, 1280, 800, bodies, sun, false, true)!;
    expect([first.w, first.h]).toEqual([800, 500]);
    expect(first.fireCount).toBe(1);
    expect((first.fields.image.data as Float32Array)[3]).toBe(20);
    expect((first.fields.image.data as Float32Array)[31]).toBe(2);
    const center = first.columns * first.rows / 2 + first.columns / 2;
    expect(first.counts[center]).toBe(2);
    expect((first.candidates.image.data as Uint8Array)[center * first.candidates.image.width * 2 + 1]).toBe(7);
    const next = volumes.prepare(c, 3840, 2160, bodies.slice(1), sun, true, true)!;
    expect(next.w * next.h).toBeLessThan(541000);
    expect(next.noise).toBe(first.noise);
    expect(next.counts[center]).toBe(1);
    expect(next.fireCount).toBe(0);
    expect(volumes.prepare(c, 3840, 2160, [], sun, false, true)).toBeNull();
    volumes.dispose();
  });

  it('simplifies long salvos without joining unrelated wakes or losing their endpoints', () => {
    const smoke = Array.from({ length: 150 }, (_, i) => plume(i * 20, 0, 0));
    const wakes = Array.from({ length: 120 }, (_, i) => ({
      ...plume(240 - (i % 60) * 4, 30, 10 * Math.floor(i / 60)),
      axis: new THREE.Vector3(2, 0, 0), seed: Math.floor(i / 60),
    }));
    const compact = fitGasBodies([...smoke, ...wakes]);
    expect(compact.filter(b => !b.axis)).toHaveLength(150);
    for (const seed of [0, 1]) {
      const wake = compact.filter(b => b.axis && b.seed === seed);
      expect(wake).toHaveLength(30);
      expect(wake[0].center.x + wake[0].axis!.x).toBe(242);
      expect(wake.at(-1)!.center.x - wake.at(-1)!.axis!.x).toBe(2);
    }
  });

  it('keeps the optical mass of every source when a battle exceeds the body budget', () => {
    const plumes = new CombatPlumes();
    plumes.begin(() => 0);
    const sites = Array.from({ length: 17 }, (_, i) => new THREE.Vector3(320 * (i % 5), 0, 320 * Math.floor(i / 5)));
    for (const [id, position] of sites.entries()) {
      plumes.field({ id, position, radius: 140, age: 3, strength: .7, kind: 'toxin' });
    }
    expect(plumes.bodies.length).toBe(17 * 17);
    const compact = fitGasBodies(plumes.bodies);
    expect(compact.length).toBeLessThanOrEqual(MAX_BODIES);
    const mass = (bodies: readonly GasBody[]) => bodies.reduce((total, b) => {
      const { x, y, z } = b.radii;
      return total + x * y * z * b.density / Math.min(x, y, z);
    }, 0);
    expect(mass(compact)).toBeCloseTo(mass(plumes.bodies));
    for (const p of sites) expect(compact.some(b => b.center.distanceTo(p) < 120)).toBe(true);
  });
});
