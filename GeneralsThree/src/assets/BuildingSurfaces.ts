import * as THREE from 'three';

// The W3D diffuse maps contain painted windows and shadows. Deriving height
// directly from them would turn every painted shadow into a groove. Share
// small seamless finishes across opaque surfaces instead.
export function surfaceMaps(metal: boolean) {
  const size = 128;
  let seed = 13217;
  const random = () => (seed = Math.imul(1664525, seed) + 1013904223 >>> 0) / 4294967296;
  const heights = new Float32Array(size * size);
  const index = (x: number, y: number) => (y & (size - 1)) * size + (x & (size - 1));
  for (let y = 0; y < size; y++) {
    const brush = random() * .3;
    for (let x = 0; x < size; x++) {
      heights[index(x, y)] = metal ? brush + random() * .08 : random() * .6 + (random() < .035 ? -.42 : 0);
    }
  }
  const normals = new Uint8Array(size * size * 4);
  const rough = new Uint8Array(size * size * 2);
  for (let y = 0; y < size; y++) for (let x = 0; x < size; x++) {
    const i = index(x, y);
    const dx = heights[index(x - 1, y)] - heights[index(x + 1, y)];
    const dy = heights[index(x, y - 1)] - heights[index(x, y + 1)];
    const scale = 127 / Math.hypot(dx, dy, 1);
    normals.set([128 + dx * scale, 128 + dy * scale, 128 + scale, 255], i * 4);
    rough[i * 2 + 1] = Math.min(255, (metal ? 181 : 244) - heights[i] * 49);
  }
  const normalMap = new THREE.DataTexture(normals, size, size);
  const roughnessMap = new THREE.DataTexture(rough, size, size, THREE.RGFormat);
  for (const map of [normalMap, roughnessMap]) {
    map.repeat.setScalar(3);
    map.wrapS = map.wrapT = THREE.RepeatWrapping;
    map.generateMipmaps = true;
    map.minFilter = THREE.LinearMipmapLinearFilter;
    map.magFilter = THREE.LinearFilter;
    map.needsUpdate = true;
  }
  return { normalMap, roughnessMap };
}

export class BuildingSurfaces {
  private readonly finishes = new Map<boolean, ReturnType<typeof surfaceMaps>>();
  apply(material: THREE.MeshStandardMaterial, model: string, texture: string) {
    if (material.transparent || material.alphaTest || !/^(?:[acgenptu]b|[acgenptu]v?building)/i.test(model)) return;
    const metal = /metal|steel|tank|pipe|power|pwr|factory|hangar|radar/i.test(model + ' ' + texture);
    let maps = this.finishes.get(metal);
    if (!maps) this.finishes.set(metal, maps = surfaceMaps(metal));
    material.normalMap = maps.normalMap;
    material.normalScale.setScalar(metal ? .34 : .23);
    material.roughnessMap = maps.roughnessMap;
    if (metal) material.metalness = .22;
  }
  dispose() {
    for (const maps of this.finishes.values()) {
      maps.normalMap.dispose();
      maps.roughnessMap.dispose();
    }
    this.finishes.clear();
  }
}
