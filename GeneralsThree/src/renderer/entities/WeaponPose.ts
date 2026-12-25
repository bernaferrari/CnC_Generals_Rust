import * as THREE from 'three';
import type { InstancedW3DHandle } from '../../assets/W3DModelCache.ts';
import type { WireDrawModel, WireObject, WireWeaponSlot } from '../../protocol/types.ts';
import type { ActorDamage, Shot } from './ActorDamage.ts';

type Gun = { slot: number; barrel: number; recoil?: THREE.Object3D; muzzle: THREE.Mesh[]; fire?: THREE.Object3D; sprite?: THREE.Sprite };

// C++ validateWeaponBarrelInfo counts the union of the four named bases.
// A numbered array starts at 01. Only the absence of 01 permits a bare name.
function barrels(handle: InstancedW3DHandle, slot: WireWeaponSlot): Gun[] {
  const bones = handle.pivotByName;
  const get = (base: string | undefined, suffix: string) => {
    const node = base && bones.get(base.toLowerCase() + suffix);
    return node && node !== handle.pivotNodes[0] ? node : undefined;
  };
  const guns: Gun[] = [];
  for (let i = 1; i <= 99; i++) {
    const resolve = (s: string) => {
      const recoil = get(slot.recoil, s), muzzle = get(slot.muzzle, s);
      const fire = get(slot.fire, s) ?? get(slot.launch, s);
      if (!recoil && !muzzle && !fire) return;
      const pieces = muzzle?.children.filter((p): p is THREE.Mesh => p instanceof THREE.Mesh) ?? [];
      return { recoil, muzzle: pieces, fire: fire ?? muzzle, barrel: i - 1, slot: slot.slot };
    };
    const numbered = resolve(String(i).padStart(2, '0'));
    if (!numbered) {
      const single = i === 1 && resolve('');
      if (single) guns.push(single);
      break;
    }
    guns.push(numbered);
  }
  return guns;
}

// Presentation::BarrelRecoil advances once per logic tick. Sample the bounded
// discharge history so render cadence, pause, and seeking do not change travel.
export function barrelShift(shotTicks: number[], tick: number, k: NonNullable<WireDrawModel['recoil']>): number {
  if (!shotTicks.length) return 0;
  const [initial, limit, damping, settle] = k;
  let shift = 0, speed = 0, returning = false, i = 0;
  for (let t = shotTicks[0]; t <= Math.floor(tick); t++) {
    while (shotTicks[i] <= t) { speed = initial; returning = false; i++; }
    if (returning) shift = Math.max(0, shift - settle);
    else {
      shift = Math.min(limit, shift + speed);
      speed *= damping;
      returning = shift >= limit || speed < .01;
    }
  }
  return shift;
}

function glow(): THREE.SpriteMaterial {
  const a = new Uint8Array(32 * 32 * 4);
  for (let p = 0; p < 1024; p++) {
    const r = Math.hypot((p % 32 - 15.5) / 16, (Math.floor(p / 32) - 15.5) / 16);
    a.set([255, 205, 99, 255 * Math.pow(Math.max(0, 1 - r), 2)], 4 * p);
  }
  const map = new THREE.DataTexture(a, 32, 32);
  map.needsUpdate = true;
  return new THREE.SpriteMaterial({ map, color: new THREE.Color(3.5, 2.1, 1.3),
    blending: THREE.AdditiveBlending, depthWrite: false, transparent: true });
}

export class WeaponPose {
  private readonly material = glow();
  private readonly bindings = new WeakMap<InstancedW3DHandle, { key: string; guns: Gun[] }>();

  apply(handle: InstancedW3DHandle, obj: WireObject, draw: WireDrawModel | undefined,
    pose: { turretAngleDeg: number; turretPitchDeg: number }, state?: ActorDamage, dead = false): void {
    if (draw?.turrets) {
      for (const t of draw.turrets) {
        const yaw = t.yaw && handle.pivotByName.get(t.yaw.toLowerCase());
        const pitch = t.pitch && handle.pivotByName.get(t.pitch.toLowerCase());
        if (yaw && yaw !== handle.pivotNodes[0]) yaw.rotateY(-THREE.MathUtils.degToRad(
          t.alternate ? obj.altTurretAngleDeg : pose.turretAngleDeg) - t.yawOffset);
        if (pitch && pitch !== handle.pivotNodes[0]) pitch.rotateZ(THREE.MathUtils.degToRad(
          t.alternate ? obj.altTurretPitchDeg : pose.turretPitchDeg) + t.pitchOffset);
      }
    } else {
      if (handle.turretPivot) handle.turretPivot.rotation.y = -THREE.MathUtils.degToRad(pose.turretAngleDeg);
      if (handle.altTurretPivot) handle.altTurretPivot.rotation.y = -THREE.MathUtils.degToRad(obj.altTurretAngleDeg);
      if (handle.turretPitchPivot) handle.turretPitchPivot.rotation.z = THREE.MathUtils.degToRad(pose.turretPitchDeg);
    }
    let binding = this.bindings.get(handle);
    if (!draw?.weapons && !binding) return;
    const key = JSON.stringify(draw?.weapons);
    if (binding?.key !== key) {
      for (const gun of binding?.guns ?? []) {
        gun.sprite?.removeFromParent();
        for (const mesh of gun.muzzle) mesh.visible = mesh.userData.defaultVisible;
      }
      binding = { key, guns: draw?.weapons?.flatMap(slot => barrels(handle, slot)) ?? [] };
      this.bindings.set(handle, binding);
    }
    if (!binding || !draw) return;
    const shots = dead ? undefined : state?.shots.get(obj.id);
    const tick = state?.tick ?? 0;
    for (const gun of binding.guns) {
      const matches = (s: Shot) => s.slot === gun.slot && s.barrel === gun.barrel &&
        (!s.modules || s.modules.includes(draw.moduleIndex)) && s.frame <= tick;
      const ticks = shots?.filter(matches).map(s => s.frame) ?? [];
      const flash = !!ticks.length && tick - ticks[ticks.length - 1] < 1.45;
      if (draw.recoil && gun.recoil && ticks.length) gun.recoil.translateX(-barrelShift(ticks, tick, draw.recoil));
      for (const mesh of gun.muzzle) mesh.visible = flash;
      if (flash && gun.fire && !gun.sprite && !gun.muzzle.length) {
        gun.sprite = new THREE.Sprite(this.material);
        gun.sprite.scale.setScalar(THREE.MathUtils.clamp(obj.selectionRadius * .75, 4, 14));
        gun.fire.add(gun.sprite);
      }
      if (gun.sprite) gun.sprite.visible = flash;
    }
  }

  dispose(): void { this.material.map?.dispose(); this.material.dispose(); }
}
