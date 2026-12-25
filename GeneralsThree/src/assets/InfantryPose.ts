import * as THREE from 'three';

// Some retail infantry pack the skeleton and mesh together but keep animation
// clips in separate W3Ds. Fit a ready stance only to an unanimated T-pose.
// Joint names are capped at 15 characters in the legacy format.
export function infantryPose(pivots: Map<string, THREE.Object3D>): ((stride: number) => void) | null {
  const find = (suffix: string) => {
    for (const [name, bone] of pivots) if (name.endsWith(suffix)) return bone;
    return null;
  };
  const left = find(' l uppera'), right = find(' r uppera');
  const leftHand = find(' l hand'), rightHand = find(' r hand');
  if (!left || !right || !leftHand || !rightHand) return null;

  const at = (node: THREE.Object3D) => node.getWorldPosition(new THREE.Vector3());
  const direction = (a: THREE.Object3D, b: THREE.Object3D) => at(b).sub(at(a)).normalize();
  if (direction(left, leftHand).z < 0.8 || direction(right, rightHand).z > -0.8) return null;

  // The handle is still in model space. Store the model-space axis in each
  // joint's parent frame once. Restore the rest rotation on every sample.
  const joint = (bone: THREE.Object3D, axis: THREE.Vector3) => {
    const rest = bone.quaternion.clone();
    const parent = bone.parent!.getWorldQuaternion(new THREE.Quaternion());
    axis.applyQuaternion(parent.invert());
    return (angle: number) => bone.quaternion.setFromAxisAngle(axis, angle).multiply(rest);
  };
  const aim = (bone: THREE.Object3D, from: THREE.Vector3, to: THREE.Vector3) => {
    const axis = new THREE.Vector3().crossVectors(from, to);
    if (axis.lengthSq() > 1e-6) joint(bone, axis.normalize())(from.angleTo(to));
  };

  const gun = pivots.get('bone-gun');
  const muzzle = pivots.get('muzzle01');
  if (gun && muzzle) {
    aim(left, direction(left, leftHand), new THREE.Vector3(0.79, -0.36, -0.52));
    aim(right, direction(right, rightHand), new THREE.Vector3(0.7, -0.7, 0.1));
    const forward = direction(gun, muzzle);
    if (Math.abs(forward.z) > 0.8) {
      aim(gun, forward, new THREE.Vector3(1, 0, 0));
      gun.position.copy(gun.parent!.worldToLocal(at(rightHand).add(new THREE.Vector3(-1.3, 0.8, 0))));
    }
  } else {
    aim(left, direction(left, leftHand), new THREE.Vector3(0.12, -1, 0.1));
    aim(right, direction(right, rightHand), new THREE.Vector3(0.5, -1, -0.1));
    if (gun && pivots.has('bone_box')) {
      const tool = at(gun);
      const hand = at(rightHand);
      tool.x = hand.x;
      tool.z = hand.z;
      gun.position.copy(gun.parent!.worldToLocal(tool));
    }
  }

  const legs = [' l ', ' r '].map(side => {
    const thigh = find(side + 'thigh'), calf = find(side + 'calf');
    const bend = (bone: THREE.Object3D | null) => bone && joint(bone, new THREE.Vector3(0, 0, 1));
    return { hip: bend(thigh), knee: bend(calf) };
  });
  return stride => {
    for (let i = 0; i < legs.length; i++) {
      const swing = i ? -stride : stride;
      legs[i].hip?.(0.46 * swing);
      legs[i].knee?.(-0.44 * Math.max(0, swing));
    }
  };
}
