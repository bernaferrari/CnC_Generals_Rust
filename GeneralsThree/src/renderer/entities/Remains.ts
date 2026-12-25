import * as THREE from 'three';
import type { Collapse } from '../vfx/DestructionHistory.ts';
import { impulse } from './ActorDamage.ts';

// Keep the retired mesh in its own coordinate system. Its last pose is frozen
// by EntityRenderer before tipping, independently of camera and render rate.
export function poseRemains(container: THREE.Object3D, body: THREE.Object3D, loss: Collapse,
  ground: (x: number, z: number) => number): void {
  const infantry = (loss.objectType ?? loss.actor?.objectType) === 'infantry';
  const age = loss.age, tick = loss.frame + age * 30;
  const tip = Math.min(1, age / (infantry ? .46 : .72));
  let [x, y, z] = loss.position;
  let lift = 0, yaw = loss.orientation ?? loss.actor?.orientation ?? 0;
  let bank = (loss.id % 2 ? 1 : -1) * (infantry ? Math.PI * .5 : .16);
  for (const kick of loss.kicks ?? []) {
    if (kick.vaporize && infantry) { container.visible = false; return; }
    const [slide, height] = impulse(kick, tick, infantry ? 1 : .46);
    x += slide * kick.dx;
    z += slide * kick.dz;
    yaw += slide * .066;
    lift += height;
    if (!infantry && kick.power > 26) bank = Math.sign(bank) * Math.PI * .84;
  }
  const levels = ground(x, z);
  const sink = (infantry ? .75 : .13 * loss.height) * tip;
  const floor = levels + (infantry ? sink : -sink);
  const falling = Math.max(0, y - levels - 32 * age * age);
  container.position.set(x, floor + falling + lift, z);
  body.rotation.set(bank * tip * tip, yaw, .05 * tip + lift * .035, 'YXZ');
  // Rotate an overturned chassis around its center of mass.
  if (!infantry && Math.abs(bank) > 1) container.position.y += loss.height * tip * .87;
}
