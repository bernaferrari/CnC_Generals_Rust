// Local scenery for the procedural map when there is no asset bridge.
import * as THREE from 'three';
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js';
import type { WireWorldProp } from '../../protocol/types.ts';

function foliageGeometry(shrub: boolean): THREE.BufferGeometry {
  const parts: THREE.BufferGeometry[] = [];
  const add = (geo: THREE.BufferGeometry, tint: number) => {
    const g = geo.index ? geo.toNonIndexed() : geo;
    const pos = g.getAttribute('position');
    const colors = new THREE.BufferAttribute(new Float32Array(pos.count * 3), 3);
    const color = new THREE.Color(tint);
    for (let i = 0; i < pos.count; ++i) {
      const light = 0.66 + 0.52 * pos.getY(i) / (shrub ? 5 : 46);
      colors.setXYZ(i, color.r * light, color.g * light, color.b * light);
    }
    g.setAttribute('color', colors);
    parts.push(g);
  };
  if (shrub) {
    for (let i = 0; i < 5; ++i) {
      const angle = i * 2.4;
      add(new THREE.IcosahedronGeometry(2.5 + 0.3 * i)
        .translate(Math.cos(angle) * 3, i % 2, Math.sin(angle) * 3), i % 2 ? 0x749748 : 0x517b3c);
    }
  } else {
    add(new THREE.CylinderGeometry(0.65, 1.4, 18, 7).translate(0, 7, 0), 0x69442c);
    for (let i = 0; i < 5; ++i) {
      const tier = new THREE.ConeGeometry(12 - 1.65 * i, 19 - i, 9).rotateY(i * 0.65);
      add(tier.translate(0, 14 + 6 * i, 0), i < 2 ? 0x265537 : 0x427343);
    }
  }
  return mergeGeometries(parts);
}

export function buildDemoVegetation<P extends WireWorldProp>(
  props: P[],
  register?: (mesh: THREE.InstancedMesh, instances: P[]) => void,
): THREE.InstancedMesh<THREE.BufferGeometry, THREE.MeshStandardMaterial>[] {
  const batches: THREE.InstancedMesh<THREE.BufferGeometry, THREE.MeshStandardMaterial>[] = [];
  const pivot = new THREE.Object3D();
  for (const shrub of [false, true]) {
    const group = props.filter(p => p.isTree && /^PTBush/i.test(p.modelKey) === shrub);
    if (!group.length) continue;
    const material = new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.95, flatShading: true });
    const mesh = new THREE.InstancedMesh(foliageGeometry(shrub), material, group.length);
    mesh.castShadow = mesh.receiveShadow = true;
    group.forEach((prop, index) => {
      pivot.position.set(...prop.position);
      pivot.rotation.y = prop.orientation;
      pivot.scale.setScalar(prop.scale);
      pivot.updateMatrix();
      mesh.setMatrixAt(index, pivot.matrix);
      const tint = Math.sin(prop.orientation) * 0.14;
      mesh.setColorAt(index, new THREE.Color(1 + tint, 1 + tint * 0.45, 1 - tint));
    });
    register?.(mesh, group);
    batches.push(mesh);
  }
  return batches;
}
