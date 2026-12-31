import * as THREE from 'three';
import { describe, expect, it, vi } from 'vitest';
import { combatPreview, type PreviewKind } from '../../protocol/CombatPreview.ts';
import { OfflineDemoProvider } from '../../protocol/OfflineDemoProvider.ts';
import type { WireParticleSystem } from '../../protocol/types.ts';
import { FowSystem } from '../fow/FowSystem.ts';
import { charge, CombatHistory, particleLabel, taint } from './CombatHistory.ts';
import { CombatPlumes } from './CombatPlumes.ts';
import { CombatScene } from './CombatScene.ts';
import { VfxRenderer } from './VfxRenderer.ts';

const demo = new OfflineDemoProvider();
const center = new THREE.Vector3(360, 15, 505);
const height = () => center.y;
const camera = new THREE.PerspectiveCamera(48, 1.6, 1, 1400);
camera.position.set(360, 231, 870);
camera.lookAt(center);
camera.updateMatrixWorld();
function setup(kind: PreviewKind) {
  const scene = new CombatScene();
  const fow = new FowSystem();
  const frames = combatPreview(kind, demo.nextFrame(), center, height);
  scene.build(demo.world, height, fow, false);
  scene.history.reset(frames);
  const go = (tick: number) => scene.update(frames[Math.floor(tick)], tick, camera);
  return { frames, scene, fow, go, dispose: () => { scene.dispose(); fow.dispose(); } };
}

describe('combat effects', () => {
  it('distinguishes the strategic strike, tactical shells, launch systems and cleanup FX', () => {
    expect(charge('FX_BaikonurNuke')?.[0]).toBe('nuclear');
    expect(charge('FX_NukeGLA')?.[0]).toBe('blast');
    expect(charge('WeaponFX_NukeCannon')?.[0]).toBe('atomic');
    expect(charge('WeaponFX_NapalmMissileDetonation')?.[0]).toBe('napalm');
    expect(charge('NukeMissileLaunchSmoke')).toBeNull();
    expect(taint('PoisonFieldUpgradedLarge')).toBe('anthrax');
    expect(taint('WeaponFX_CleanupToxinDetonation')).toBeNull();
    expect(taint('FX_RadiationPoolDie')).toBeNull();
    const emitter: WireParticleSystem = {
      kind: 'WeaponMuzzleFlash', templateName: 'WeaponFX_NukeCannon',
      fxListName: '', position: [3, 4, 5], id: 44, spawnedFrame: 14, active: true,
    };
    expect(charge(particleLabel(emitter))?.[0]).toBe('muzzle');
    expect(charge(particleLabel({ ...emitter, kind: 'WeaponImpact' }))?.[0]).toBe('atomic');
    expect(charge(particleLabel({ ...emitter, kind: 'WeaponImpact', templateName: 'WeaponFX_GenericTankGun' }))?.[0]).toBe('hit');
  });

  it('folds overlapping scorch and detonation events together and retains smoke after the pressure wave', () => {
    const { frames, scene, go, dispose } = setup('nuke');
    frames[45].particleSystems.push({ id: 40, active: true, position: center.toArray(), kind: 'DeathExplosion',
      templateName: 'MediumExplosion', fxListName: '', spawnedFrame: 45 });
    go(60);
    expect(scene.blasts).toHaveLength(1);
    expect(scene.blasts[0]).toMatchObject({ nuclear: true, frontRadius: 150, age: 0.5 });
    const flash = scene.lights[0].intensity;
    go(188.75);
    expect(scene.blasts[0].age).toBeCloseTo(143.75 / 30);
    expect(scene.lights.every(l => l.intensity < flash)).toBe(true);
    expect(scene.fields[0].radius).toBe(200);
    expect(scene.plumes.bodies.some(b => b.ring && b.center.y > center.y + 100)).toBe(true);
    const sample = JSON.stringify(scene.plumes.bodies);
    go(188.75);
    expect(JSON.stringify(scene.plumes.bodies)).toBe(sample);
    go(22);
    expect(scene.blasts).toHaveLength(0);
    go(188.75);
    expect(JSON.stringify(scene.plumes.bodies)).toBe(sample);
    dispose();
  });

  it('uses host toxin upgrades and expiry, and reconstructs recorded fields from legacy particle names', () => {
    const { frames, scene, go, dispose } = setup('toxin');
    go(140);
    expect(scene.fields.map(f => f.kind)).toEqual(['toxin', 'anthrax', 'gamma']);
    go(1355);
    expect(scene.fields.map(f => f.kind)).toEqual(['anthrax', 'gamma']);
    // Weapon lifetime is separate from the decaying residue left on soil.
    const film = scene.ground.group.getObjectByName('field-toxin') as THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial>;
    expect(film.material.uniforms.uDose.value).toBeGreaterThan(0);
    const old = { ...frames[0], damageFields: undefined, particleSystems: [
      { id: 321, active: true, kind: 'Poison', templateName: 'PoisonFieldUpgradedLarge', fxListName: '',
        position: center.toArray(), spawnedFrame: 0 },
    ] };
    scene.history.reset();
    scene.update(old, 21, camera);
    expect(scene.fields[0]).toMatchObject({ kind: 'anthrax', radius: 80 });
    scene.update({ ...old, frame: 22, damageFields: [] }, 22, camera);
    expect(scene.fields).toHaveLength(0);
    dispose();
  });

  it('uses fractional pressure timing and never draws a second dust front when telemetry ends', () => {
    const { scene, go, dispose } = setup('nuke');
    go(47.5);
    expect(scene.blasts[0].frontRadius).toBeCloseTo(50);
    go(60);
    // Isolate the cloud from trees set alight by the same strike.
    const plumes = new CombatPlumes();
    const dustCount = () => {
      plumes.begin(height);
      plumes.mushroom(scene.blasts[0], scene.blasts);
      return plumes.bodies.filter(b =>
        !b.axis && Math.hypot(b.center.x - center.x, b.center.z - center.z) > 115 && b.center.y < center.y + 20).length;
    };
    expect(dustCount()).toBeGreaterThan(10);
    for (const tick of [97, 149, 150]) {
      go(tick);
      expect(scene.blasts[0].frontStrength).toBe(0);
      expect(dustCount()).toBe(0);
    }
    dispose();
  });

  it('keeps distinct strikes, accumulating simultaneous warheads only once per host ID', () => {
    const { scene, frames, go, dispose } = setup('nuke');
    for (const t of [45, 46, 47]) {
      const list = frames[t].nuclearBursts!;
      // #101 is near both simultaneous impacts. It must stay assigned to
      // one once the snapshot is repeated in a different order.
      list.push({ ...list[0], id: 101, center: [364, 15, 505] });
      list.push({ ...list[0], id: 103, center: [369, 15, 505] });
      if (t > 45) list.push({ ...list[0], id: 102, center: [366, 15, 506], elapsedTicks: t - 46 });
      if (t === 46) list.reverse();
    }
    go(47);
    expect(scene.blasts.map(b => b.mass)).toEqual([1, 2, 1]);
    go(44);
    go(47);
    expect(scene.blasts.map(b => b.mass)).toEqual([1, 2, 1]);
    dispose();
  });

  it('uses advected gas even after a weapon expires and clears it with an empty snapshot', () => {
    const { scene, frames, dispose } = setup('toxin');
    const f = frames[140];
    scene.update({ ...f, contamination: [] }, 140, camera);
    expect(scene.plumes.bodies.filter(b => b.vapour)).toHaveLength(0);
    expect((scene.ground.group.getObjectByName('field-motes') as THREE.InstancedMesh).count).toBe(0);
    scene.update({ ...f, damageFields: [], contamination: [[392, 504, 0, .9, 0, 0, 0]] }, 140, camera);
    expect(scene.plumes.bodies.find(b => b.vapour)?.center.x).toBe(392);
    expect(scene.ground.group.getObjectByName('contamination-tile')).toBeDefined();
    scene.update({ ...f, contamination: [] }, 140, camera);
    expect(scene.ground.group.getObjectByName('contamination-tile')).toBeUndefined();
    dispose();
  });

  it('interpolates rockets, preserves the wake after impact and expires it on the simulation clock', () => {
    const { frames, scene, go, dispose } = setup('missile');
    go(70.5);
    const [a, b] = [frames[70], frames[71]].map(f => f.projectiles[0].position[0]);
    expect(scene.projectiles[0].position[0]).toBeCloseTo((a + b) / 2);
    expect(scene.plumes.bodies.some(b => b.axis && b.axis.y > 0)).toBe(true);
    expect(scene.plumes.bodies.some(b => b.axis && b.axis.y < 0)).toBe(true);
    go(94);
    expect(scene.history.trailScales.get(200)).toBe(1.65);
    expect(scene.projectiles.some(p => p.id === 200)).toBe(false);
    go(360);
    expect(scene.history.trails.size).toBe(0);
    expect(scene.history.trailScales.size).toBe(0);
    dispose();
  });

  it('keeps a one-tick explosion across redraws, skipped draws and replay seeks', () => {
    const history = new CombatHistory();
    const [base] = combatPreview('explosion', demo.nextFrame(), center, height);
    const before = { ...base, frame: 30, events: [], particleSystems: [], groundBlasts: [] };
    const hit = { ...before, frame: 31, events: [{
      kind: 'particleSpawned', objectId: 17, targetId: null, position: center.toArray(),
      amount: null, templateName: 'MediumExplosion', destroyed: null,
    }] };
    const after = { ...before, frame: 32 };
    history.observe(before);
    history.observe(hit);
    const original = history.strikes[0];
    expect(original).toMatchObject({ id: 17, start: 31, kind: 'blast' });
    for (let i = 0; i < 4; i++) history.sample(structuredClone(hit));
    history.observe(structuredClone(hit));
    history.sample(after);
    expect(history.strikes).toHaveLength(1);
    expect(history.strikes[0]).toBe(original);

    history.reset([before, hit, after]);
    history.sample(after);
    expect(history.strikes).toEqual([original]);
    history.sample(before);
    expect(history.strikes).toHaveLength(0);
    history.sample(after);
    expect(history.strikes).toEqual([original]);
  });

  it('ingests missed live ticks, trims expired observations and resets when a new map starts', () => {
    const history = new CombatHistory();
    const [base] = combatPreview('explosion', demo.nextFrame(), center, height);
    history.observe({ ...base, frame: 21, nuclearBursts: [
      { id: 7, center: [20, 0, 10], elapsedTicks: 15, lifetimeTicks: 100, frontRadius: 55, frontStrength: 1 },
    ], missileWakes: [{ id: 8, scale: 3.5, points: [[1, 2, 3, 19], [2, 4, 6, 20]] }] });
    history.sample({ ...base, frame: 75 });
    expect(history.strikes[0].start).toBe(6);
    expect(history.trailScales.get(8)).toBe(3.5);
    history.sample({ ...base, frame: 1356 });
    expect(history.strikes).toHaveLength(0);
    history.observe({ ...base, frame: 1357, groundBlasts: [{ id: 7, center: [15, 5, 20], spawnFrame: 1357, radius: 8 }] });
    expect(history.strikes).toHaveLength(1);
    history.sample({ ...base, worldRevision: base.worldRevision + 1, frame: 1358 });
    expect(history.strikes).toHaveLength(0);
  });

  it('hides lights, rocket bodies, gas, scars and fallout under shroud', () => {
    const { scene, fow, go, dispose } = setup('nuke');
    vi.spyOn(fow, 'visibleAt').mockReturnValue(false);
    for (const tick of [30, 62, 102]) {
      go(tick);
      expect(scene.blasts.length + scene.projectiles.length + scene.lights.length +
        scene.plumes.bodies.length + scene.fields.length).toBe(0);
    }
    dispose();
  });

  it('keeps the direct-render fallback animated, and releases its missile instances on reset', () => {
    const { scene, go, dispose } = setup('missile');
    const vfx = new VfxRenderer();
    go(82);
    vfx.update(0, camera, [], [], [], scene.projectiles, scene, true);
    const missiles = vfx.group.getObjectByName('vfx-missiles') as THREE.InstancedMesh;
    expect(missiles.count).toBe(scene.projectiles.length);
    expect(vfx.particleCount).toBeGreaterThan(20);
    vfx.resetEffects();
    expect(missiles.count + vfx.particleCount).toBe(0);
    vfx.dispose();
    dispose();
  });
});
