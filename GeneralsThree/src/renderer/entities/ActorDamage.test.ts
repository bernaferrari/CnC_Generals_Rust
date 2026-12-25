import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import { OfflineDemoProvider } from '../../protocol/OfflineDemoProvider.ts';
import type { WireObject, WireProjectile } from '../../protocol/types.ts';
import { poseProjectile, VfxRenderer } from '../vfx/VfxRenderer.ts';
import { DestructionHistory } from '../vfx/DestructionHistory.ts';
import { StructureBreakup } from './StructureBreakup.ts';
import { poseRemains } from './Remains.ts';
import { barrelShift } from './WeaponPose.ts';

const base = new OfflineDemoProvider().nextFrame();
const actor: WireObject = { ...base.objects[0], id: 99, objectType: 'vehicle', isUnit: true, isStructure: false,
  position: [10, 0, 0], orientation: 0, effectivelyStealthed: false, disguised: false,
  fowAlpha: 1, presentationOpacity: 1, healthFraction: .3 };
const missile: WireProjectile = { id: 99, position: [10, 5, 0], velocity: [0, 0, 0], targetPosition: [10, 20, 0],
  isHoming: true, modelKey: '', meshScale: 2, projectileObjectName: 'CruiseMissile', modelHidden: false, exhaustName: 'Rocket' };

describe('actor motion and retirement', () => {
  it('aligns real W3D +X, procedural +Z, vertical flight and a stationary nose with the target', () => {
    const root = new THREE.Group();
    for (const generated of [false, true]) {
      const nose = new THREE.Vector3(generated ? 0 : 1, 0, generated ? 1 : 0);
      for (const v of [[2, 7, -8], [0, 0, 0], [0, -5, 0]] as [number, number, number][]) {
        poseProjectile(root, { ...missile, velocity: v }, generated);
        const direction = v.some(Boolean) ? new THREE.Vector3(...v).normalize() : new THREE.Vector3(0, 1, 0);
        expect(nose.clone().applyQuaternion(root.quaternion).distanceTo(direction)).toBeLessThan(1e-6);
        expect(root.scale.x).toBe(2);
      }
    }
  });

  it('leaves the actor as the only mesh owner while a missile is still registered there', () => {
    const vfx = new VfxRenderer();
    const render = (actors: WireObject[]) => vfx.update(0, new THREE.PerspectiveCamera(), [], [], [], [missile],
      undefined, false, actors);
    const models = vfx.group.getObjectByName('vfx-missiles') as THREE.InstancedMesh;
    render([]);
    expect(models.count).toBe(1);
    render([actor]);
    expect(models.count).toBe(0);
    vfx.dispose();
  });

  it('integrates recoil and repeat fire in logic ticks without drawing intermediate frames', () => {
    const profile: [number, number, number, number] = [2, 3, .5, .25];
    expect(barrelShift([11], 11, profile)).toBe(2);
    expect(barrelShift([11], 12.75, profile)).toBe(3);
    expect(barrelShift([11], 13, profile)).toBe(2.75);
    expect(barrelShift([11, 14], 14, profile)).toBe(3);
    expect(barrelShift([11, 14], 26, profile)).toBe(0);
  });

  it('keeps a removed vehicle, lets a later blast throw it and rewinds without pose drift', () => {
    const damage = new DestructionHistory();
    damage.observe({ ...base, frame: 1, events: [], objects: [actor] });
    const after = { ...base, frame: 2, objects: [], events: [], destructions: [{
      id: actor.id, position: actor.position, objectType: 'vehicle', templateName: actor.templateName,
      modelKey: 'Taxi', isStructure: false, frame: 2, radius: 9, height: 7 }] };
    damage.observe(after);
    damage.blast({ kind: 'blast', id: 400, position: new THREE.Vector3(), radius: 38, start: 95 });
    const pose = new THREE.Group();
    const sample = (tick: number) => {
      damage.sample(after, tick, () => true);
      const loss = damage.collapsing.get(actor.id)!;
      expect(loss.actor).toBe(actor);
      poseRemains(pose, pose, loss, () => 0);
      return pose.position.clone();
    };
    expect(sample(94).x).toBe(10);
    expect(sample(99).y).toBeGreaterThan(sample(94).y);
    const final = sample(134);
    expect(final.x).toBeGreaterThan(10);
    expect(sample(94).x).toBe(10);
    expect(sample(134)).toEqual(final);
  });

  it('detaches panels on the impacted side without changing the original geometry or UVs', () => {
    const group = new THREE.Group();
    const geometry = new THREE.BoxGeometry(18, 20, 18, 4, 5, 4).translate(0, 10, 0);
    const model = new THREE.Mesh(geometry, new THREE.MeshStandardMaterial());
    group.add(model);
    const source = geometry.toNonIndexed();
    const fracture = new StructureBreakup(group);
    fracture.update(actor, 72, [{ dx: 1, dz: 0, tick: 3, left: .3 }]);
    const before = source.getAttribute('position'), after = model.geometry.getAttribute('position');
    let moved = 0;
    for (let v = 0; v < before.count; v++) {
      if (before.getX(v) < -7) expect(after.getY(v)).toBeCloseTo(before.getY(v));
      if (before.getX(v) > 7 && after.getY(v) < before.getY(v) - 1) moved++;
    }
    expect(moved).toBeGreaterThan(0);
    expect(model.geometry.attributes.uv.array).toEqual(source.attributes.uv.array);
    fracture.dispose();
    expect(model.geometry).toBe(geometry);
    source.dispose();
    geometry.dispose();
    model.material.dispose();
  });
});
