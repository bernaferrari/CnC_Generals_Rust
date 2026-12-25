import * as THREE from 'three';
import type { WireWorld } from '../../protocol/types.ts';
import type { FowUniforms } from '../fow/FowSystem.ts';

// The standard-material backend cannot execute the GLSL array shader.
// Bake the authored terrain palette, both corner materials and repeat
// scales into a bounded texture, then update shroud separately per vertex.
export function bakeGroundMap(world: WireWorld, layers: THREE.DataArrayTexture, corners: Uint8Array): THREE.DataTexture {
  const { width: w, height: h, borderSize } = world.heightmap!;
  const size = layers.image.width;
  const source = layers.image.data as Uint8Array;
  const synthetic = /^(demo|trace):/.test(world.mapPath);
  const scale = world.textureClasses.map(c => size / (synthetic ? 4 : 2 * Math.max(c.width, 1)));
  const width = Math.min(1536, (w - 1) * 12), height = Math.min(1536, (h - 1) * 12);
  const pixels = new Uint8Array(width * height * 4);
  let r = 0, g = 0, b = 0;
  const sample = (id: number, x: number, z: number, weight: number) => {
    if (!weight) return;
    const repeat = scale[id] ?? size / 4;
    const u = Math.floor(x * repeat) & (size - 1);
    const v = Math.floor(-z * repeat) & (size - 1);
    const i = ((id * size + v) * size + u) * 4;
    r += source[i] * weight;
    g += source[i + 1] * weight;
    b += source[i + 2] * weight;
  };
  const paint = (corner: number, x: number, z: number, weight: number) => {
    const p = corner * 4;
    const blend = corners[p + 2] / 255;
    sample(corners[p], x, z, weight * (1 - blend));
    sample(corners[p + 1], x, z, weight * blend);
  };
  for (let row = 0; row < height; ++row) {
    const z = (row + 0.5) * (h - 1) / height;
    const dz = z - Math.floor(z);
    for (let col = 0; col < width; ++col) {
      const x = (col + 0.5) * (w - 1) / width;
      const dx = x - Math.floor(x);
      const vertex = Math.floor(z) * w + Math.floor(x);
      const far = corners[vertex * 4 + 3] & 1 ? Math.max(dx + dz - 1, 0) : Math.min(dx, dz);
      r = g = b = 0;
      paint(vertex, x - borderSize, z - borderSize, 1 - dx - dz + far);
      paint(vertex + 1, x - borderSize, z - borderSize, dx - far);
      paint(vertex + w, x - borderSize, z - borderSize, dz - far);
      paint(vertex + w + 1, x - borderSize, z - borderSize, far);
      const i = (row * width + col) * 4;
      pixels[i] = r;
      pixels[i + 1] = g;
      pixels[i + 2] = b;
      pixels[i + 3] = 255;
    }
  }
  const texture = new THREE.DataTexture(pixels, width, height);
  texture.colorSpace = THREE.SRGBColorSpace;
  texture.generateMipmaps = true;
  texture.minFilter = THREE.LinearMipmapLinearFilter;
  texture.magFilter = THREE.LinearFilter;
  texture.needsUpdate = true;
  return texture;
}

export class StandardShroud {
  private version = '';
  private readonly colors: THREE.BufferAttribute;

  constructor(chunks: THREE.BufferGeometry[], private readonly positions: Float32Array, width: number, height: number) {
    this.colors = new THREE.BufferAttribute(new Float32Array(positions.length).fill(1), 3);
    const uv = new THREE.BufferAttribute(new Float32Array(width * height * 2), 2);
    for (let i = 0; i < width * height; ++i) uv.setXY(i, (i % width) / (width - 1), Math.floor(i / width) / (height - 1));
    for (const chunk of chunks) {
      chunk.setAttribute('uv', uv);
      chunk.setAttribute('color', this.colors);
    }
  }

  update(u: FowUniforms): void {
    const tex = u.uShroudTex.value;
    const active = u.uShroudActive.value > 0;
    const revision = active ? tex.id + '/' + tex.version : 'clear';
    if (revision === this.version) return;
    this.version = revision;
    const { data, width, height } = tex.image;
    const origin = u.uShroudOrigin.value, size = u.uShroudSize.value;
    for (let i = 0; i < this.colors.count; ++i) {
      const x = Math.floor((this.positions[i * 3] - origin.x) / size.x * width);
      const z = Math.floor((this.positions[i * 3 + 2] - origin.y) / size.y * height);
      const level = !active ? 1 : x < 0 || z < 0 || x >= width || z >= height ? 0 : (data as Uint8Array)[z * width + x] / 255;
      const shade = level * level;
      this.colors.setXYZ(i, .04 + .96 * shade, .06 + .94 * shade, .09 + .91 * shade);
    }
    this.colors.needsUpdate = true;
  }
}
