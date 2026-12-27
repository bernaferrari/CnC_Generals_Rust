// Fog-of-war / projected shroud GPU texture owner.
// Shared across Terrain, Water, and Road custom shaders.

import * as THREE from 'three';
import { decodeUint8, type WireFowGrid } from '../../protocol/types.ts';

export interface FowUniforms {
  uShroudTex: { value: THREE.DataTexture };
  uShroudOrigin: { value: THREE.Vector2 };
  uShroudSize: { value: THREE.Vector2 };
  uShroudActive: { value: number };
  uShroudTint: { value: THREE.Color };
}

export class FowSystem {
  readonly uniforms: FowUniforms;
  native?: ReturnType<typeof import('./NativeShroud.ts').nativeShroud>;
  private texture: THREE.DataTexture;
  private lastRevision = -1;
  enabled = true;
  private activeFromEngine = false;
  private visibleThreshold = 191;
  private shellBypass = false;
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
      uShroudTint: { value: new THREE.Color() },
    };
  }

  reset(): void {
    this.lastRevision = -1;
    this.activeFromEngine = false;
    this.uniforms.uShroudActive.value = 0;
    this.shroudCanvas = null;
    this.shroudGridBounds = null;
  }

  update(fowGrid: WireFowGrid | undefined, revision: number, shellBypass: boolean): void {
    this.shellBypass = shellBypass;
    if (revision !== this.lastRevision && !fowGrid && this.activeFromEngine) this.reset();
    if (fowGrid && revision !== this.lastRevision) {
      const r8 = decodeUint8(fowGrid.texelsB64);
      const w = fowGrid.textureWidth;
      const h = fowGrid.textureHeight;
      if (w > 0 && h > 0 && r8.length >= w * h) {
        this.lastRevision = revision;
        this.activeFromEngine = fowGrid.active;
        this.visibleThreshold = (fowGrid.clearAlpha + fowGrid.fogAlpha) * 0.5;
        const [r, g, b] = fowGrid.shroudColor;
        this.uniforms.uShroudTint.value.setRGB(r / 255, g / 255, b / 255);
        if (this.texture.image.width !== w || this.texture.image.height !== h || this.texture.format !== THREE.RedFormat) {
          this.texture.dispose();
          this.texture = new THREE.DataTexture(r8, w, h, THREE.RedFormat);
          this.texture.minFilter = this.texture.magFilter = THREE.LinearFilter;
          this.uniforms.uShroudTex.value = this.texture;
          this.native?.update();
        } else {
          this.texture.image.data = r8;
        }
        this.texture.needsUpdate = true;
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
    this.uniforms.uShroudActive.value = this.enabled && this.activeFromEngine && !shellBypass ? 1 : 0;
  }

  // Light and smoke can spill across cell boundaries. Cull the source first
  // so an out-of-sight launch cannot reveal an opponent's position.
  visibleAt(x: number, z: number): boolean {
    const u = this.uniforms;
    if (u.uShroudActive.value === 0) return true;
    const { data, width, height } = this.texture.image;
    const ix = Math.floor((x - u.uShroudOrigin.value.x) * width / u.uShroudSize.value.x);
    const iz = Math.floor((z - u.uShroudOrigin.value.y) * height / u.uShroudSize.value.y);
    return ix >= 0 && ix < width && iz >= 0 && iz < height &&
      (data as Uint8Array)[iz * width + ix] >= this.visibleThreshold;
  }

  setEnabled(enabled: boolean): void {
    this.enabled = enabled;
    this.uniforms.uShroudActive.value = this.enabled && this.activeFromEngine && !this.shellBypass ? 1 : 0;
  }

  dispose(): void {
    this.texture.dispose();
  }
}
