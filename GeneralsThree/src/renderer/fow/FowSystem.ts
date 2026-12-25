// Fog-of-war / projected shroud GPU texture owner.
// Shared across Terrain, Water, and Road custom shaders.

import * as THREE from 'three';
import { decodeUint8, type WireFowGrid } from '../../protocol/types.ts';

export interface FowUniforms {
  uShroudTex: { value: THREE.DataTexture };
  uShroudOrigin: { value: THREE.Vector2 };
  uShroudSize: { value: THREE.Vector2 };
  uShroudActive: { value: number };
}

export class FowSystem {
  readonly uniforms: FowUniforms;
  private texture: THREE.DataTexture;
  private lastRevision = -1;
  enabled = true;
  private activeFromEngine = false;
  shroudCanvas: HTMLCanvasElement | null = null;
  shroudGridBounds: { minX: number; minZ: number; sizeX: number; sizeZ: number } | null = null;

  constructor() {
    const white = new Uint8Array([255, 255, 255, 255]);
    this.texture = new THREE.DataTexture(white, 1, 1, THREE.RGBAFormat);
    this.texture.minFilter = THREE.LinearFilter;
    this.texture.magFilter = THREE.LinearFilter;
    this.texture.wrapS = THREE.ClampToEdgeWrapping;
    this.texture.wrapT = THREE.ClampToEdgeWrapping;
    this.texture.needsUpdate = true;

    this.uniforms = {
      uShroudTex: { value: this.texture },
      uShroudOrigin: { value: new THREE.Vector2(0, 0) },
      uShroudSize: { value: new THREE.Vector2(1000, 1000) },
      uShroudActive: { value: 0 },
    };
  }

  update(fowGrid: WireFowGrid | undefined, revision: number, shellBypass: boolean): void {
    if (fowGrid && revision !== this.lastRevision) {
      this.lastRevision = revision;
      this.activeFromEngine = fowGrid.active && !shellBypass;
      const r8 = decodeUint8(fowGrid.texelsB64);
      const w = fowGrid.textureWidth;
      const h = fowGrid.textureHeight;
      if (w > 0 && h > 0 && r8.length >= w * h) {
        // Expand R8 to RGBA so WebGL2/WebGL1 filtering is always valid.
        const rgba = new Uint8Array(w * h * 4);
        for (let i = 0; i < w * h; i++) {
          const v = r8[i];
          rgba[i * 4] = v;
          rgba[i * 4 + 1] = v;
          rgba[i * 4 + 2] = v;
          rgba[i * 4 + 3] = 255;
        }
        const nextTex = new THREE.DataTexture(rgba, w, h, THREE.RGBAFormat);
        nextTex.minFilter = THREE.LinearFilter;
        nextTex.magFilter = THREE.LinearFilter;
        nextTex.wrapS = THREE.ClampToEdgeWrapping;
        nextTex.wrapT = THREE.ClampToEdgeWrapping;
        nextTex.flipY = false;
        nextTex.needsUpdate = true;

        this.texture.dispose();
        this.texture = nextTex;
        this.uniforms.uShroudTex.value = this.texture;
        this.uniforms.uShroudOrigin.value.set(fowGrid.originXz[0], fowGrid.originXz[1]);
        // `ProjectedShroudSnapshot` pads the logical grid into a power-of-two texture
        // (`textureWidth >= gridWidth`), so UV normalization must use texture dimensions.
        const sizeX = Math.max(1, fowGrid.textureWidth * fowGrid.cellSizeXz[0]);
        const sizeZ = Math.max(1, fowGrid.textureHeight * fowGrid.cellSizeXz[1]);
        this.uniforms.uShroudSize.value.set(sizeX, sizeZ);

        // Update 2D offscreen shroud overlay for the tactical radar minimap.
        const sc = this.shroudCanvas ?? document.createElement('canvas');
        sc.width = w;
        sc.height = h;
        const sctx = sc.getContext('2d');
        if (sctx) {
          const img = sctx.createImageData(w, h);
          const sd = img.data;
          for (let i = 0; i < w * h; i++) {
            const v = r8[i];
            sd[i * 4] = 8;
            sd[i * 4 + 1] = 14;
            sd[i * 4 + 2] = 22;
            // Clear (255) -> transparent; fog (~127) -> light tint; shroud (0) -> dark cover.
            sd[i * 4 + 3] = Math.max(0, Math.min(200, Math.round((1 - v / 255) * 195)));
          }
          sctx.putImageData(img, 0, 0);
          this.shroudCanvas = sc;
          this.shroudGridBounds = {
            minX: fowGrid.originXz[0],
            minZ: fowGrid.originXz[1],
            sizeX,
            sizeZ,
          };
        }
      }
    }
    this.uniforms.uShroudActive.value = this.enabled && this.activeFromEngine ? 1 : 0;
  }

  setEnabled(enabled: boolean): void {
    this.enabled = enabled;
    this.uniforms.uShroudActive.value = this.enabled && this.activeFromEngine ? 1 : 0;
  }

  dispose(): void {
    this.texture.dispose();
  }
}
