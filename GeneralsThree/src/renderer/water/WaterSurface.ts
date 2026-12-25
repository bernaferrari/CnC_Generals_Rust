import * as THREE from 'three';
import type { WireWaterArea } from '../../protocol/types.ts';

/** The riverStart edge is the upstream cross-section. As in Rust's bake_river_strip,
 * walk the two banks in opposite directions. Store the local current on both banks
 * so the shader can move wavelets around bends without stretching their scale. */
function riverCurrent(points: THREE.Vector2[], start: number): THREE.BufferAttribute {
  const n = points.length;
  const flow = new THREE.BufferAttribute(new Float32Array(n * 2), 2);
  if (start < 0 || start >= n || n < 4) return flow;

  const left = (i: number) => (start + n - i) % n;
  const right = (i: number) => (start + 1 + i) % n;
  const centers: THREE.Vector2[] = [];
  for (let i = 0; i < Math.ceil(n / 2); ++i) {
    centers.push(points[left(i)].clone().lerp(points[right(i)], 0.5));
  }
  const tangent = new THREE.Vector2();
  for (let i = 0; i < centers.length; ++i) {
    const prev = centers[Math.max(0, i - 1)];
    const next = centers[Math.min(centers.length - 1, i + 1)];
    tangent.subVectors(next, prev).normalize();
    flow.setXY(left(i), tangent.x, tangent.y);
    flow.setXY(right(i), tangent.x, tangent.y);
  }
  return flow;
}

export function waterGeometry(area: WireWaterArea): THREE.BufferGeometry | null {
  const contour = area.points.map(([x, , z]) => new THREE.Vector2(x, z));
  if (contour.length < 3) return null;
  // Earcut retains concave boundaries, including odd bank counts, and removes
  // a repeated closing point. Keep each vertex's authored elevation, even zero.
  const triangles = THREE.ShapeUtils.triangulateShape(contour, []);
  if (!triangles.length) return null;

  const geometry = new THREE.BufferGeometry();
  const positions = new THREE.BufferAttribute(new Float32Array(contour.length * 3), 3);
  for (let i = 0; i < contour.length; i++) positions.setXYZ(i, ...area.points[i]);
  geometry.setAttribute('position', positions);
  geometry.setAttribute('current', riverCurrent(contour, area.isRiver ? area.riverStart : -1));
  geometry.setIndex(triangles.flatMap(([a, b, c]) => [a, c, b]));
  geometry.computeVertexNormals();
  return geometry;
}

/** Bake a seamless, mipmapped wave field once instead of evaluating dozens of
 * sinusoids per fragment. Integer frequencies close exactly across the tile.
 * RG is surface slope, B the crest height, A an independent foam pattern. */
export function makeWaveField(): THREE.DataTexture {
  const size = 256;
  const samples = new Float32Array(size * size * 4);
  const sin = Float32Array.from({ length: size }, (_, i) => Math.sin(2 * Math.PI * i / size));
  for (let i = 0; i < 32; ++i) {
    const angle = i * 2.399963; // Golden angle scatters the wave headings.
    const frequency = 4 + (i * 13) % 37;
    const dx = Math.round(Math.cos(angle) * frequency);
    const dz = Math.round(Math.sin(angle) * frequency);
    for (let y = 0; y < size; ++y) {
      for (let x = 0; x < size; ++x) {
        const phase = (dx * x + dz * y + i * i * 31) & (size - 1);
        const slope = sin[(phase + size / 4) & (size - 1)] / frequency;
        const index = (y * size + x) * 4;
        samples[index] += dx * slope;
        samples[index + 1] += dz * slope;
        samples[index + 2] += sin[phase];
        samples[index + 3] += sin[(phase + i * 73) & (size - 1)];
      }
    }
  }
  const bytes = new Uint8ClampedArray(samples.length);
  for (let i = 0; i < samples.length; ++i) bytes[i] = 127.5 + samples[i] * 11;
  const texture = new THREE.DataTexture(new Uint8Array(bytes.buffer), size, size);
  texture.wrapS = texture.wrapT = THREE.RepeatWrapping;
  texture.minFilter = THREE.LinearMipmapLinearFilter;
  texture.magFilter = THREE.LinearFilter;
  texture.generateMipmaps = true;
  texture.needsUpdate = true;
  return texture;
}
