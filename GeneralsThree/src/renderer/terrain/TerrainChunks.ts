import * as THREE from 'three';

// Compute normals once across all cells, then share the attributes between
// patches. Each draw and ray test only visits indices inside its own bounds.
export function terrainChunks(positions: Float32Array, width: number, height: number, flips?: Uint8Array): THREE.BufferGeometry[] {
  const size = 48;
  const indices = new Uint32Array((width - 1) * (height - 1) * 6);
  const position = new THREE.BufferAttribute(positions, 3);
  const chunks: THREE.BufferGeometry[] = [];
  const corner = new THREE.Vector3();
  let ptr = 0;
  for (let y = 0; y < height - 1; y += size) {
    for (let x = 0; x < width - 1; x += size) {
      const lastX = Math.min(x + size, width - 1);
      const lastY = Math.min(y + size, height - 1);
      const start = ptr;
      const bounds = new THREE.Box3();
      for (let gy = y; gy <= lastY; gy++) {
        for (let gx = x; gx <= lastX; gx++) {
          const a = gy * width + gx;
          bounds.expandByPoint(corner.fromBufferAttribute(position, a));
          if (gx === lastX || gy === lastY) continue;
          // Split on the same diagonal as sampleHeight, roads and water.
          indices[ptr++] = a;
          indices[ptr++] = a + width;
          if (flips?.[a] === 0) {
            indices[ptr++] = a + width + 1;
            indices[ptr++] = a;
            indices[ptr++] = a + width + 1;
            indices[ptr++] = a + 1;
          } else {
            indices[ptr++] = a + 1;
            indices[ptr++] = a + 1;
            indices[ptr++] = a + width;
            indices[ptr++] = a + width + 1;
          }
        }
      }
      const chunk = new THREE.BufferGeometry();
      chunk.setAttribute('position', position);
      chunk.setIndex(new THREE.BufferAttribute(indices.subarray(start, ptr), 1));
      chunk.boundingBox = bounds;
      chunk.boundingSphere = bounds.getBoundingSphere(new THREE.Sphere());
      chunks.push(chunk);
    }
  }
  const surface = new THREE.BufferGeometry();
  surface.setAttribute('position', position);
  surface.setIndex(new THREE.BufferAttribute(indices, 1));
  surface.computeVertexNormals();
  for (const chunk of chunks) chunk.setAttribute('normal', surface.getAttribute('normal'));
  return chunks;
}
