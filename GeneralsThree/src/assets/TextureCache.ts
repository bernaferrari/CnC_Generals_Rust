// Unified texture cache with C++ `ZHC*` house-color texture remapping
// matching `GeneralsRust/Code/Main/src/graphics/render_item.rs:23-79`.

import * as THREE from 'three';

export const HOUSE_COLOR_SCALE: readonly number[] = [
  255, 239, 223, 211, 195, 174, 167, 151, 135, 123, 107, 91, 79, 63, 47, 35,
];

export function isHouseColorTextureName(name: string): boolean {
  const leaf = name.split(/[/\\]/).pop()?.trim() ?? name.trim();
  return leaf.length >= 3 && leaf.slice(0, 3).toUpperCase() === 'ZHC';
}

export class TextureCache {
  private readonly baseUrl: (name: string) => string;
  private readonly maxAnisotropy: number;
  private readonly loader = new THREE.TextureLoader();
  private readonly baseCache = new Map<string, Promise<THREE.Texture | null>>();
  private readonly imageCache = new Map<string, HTMLImageElement | null>();
  private readonly houseCache = new Map<string, THREE.Texture>();
  private readonly textureObjects = new Map<string, THREE.Texture>();
  private readonly fallbackTexture: THREE.DataTexture;

  constructor(baseUrl: (name: string) => string, maxAnisotropy = 4) {
    this.baseUrl = baseUrl;
    this.maxAnisotropy = maxAnisotropy;
    const white = new Uint8Array([255, 255, 255, 255]);
    this.fallbackTexture = new THREE.DataTexture(white, 1, 1, THREE.RGBAFormat);
    this.fallbackTexture.colorSpace = THREE.SRGBColorSpace;
    this.fallbackTexture.needsUpdate = true;
  }

  get whiteFallback(): THREE.Texture {
    return this.fallbackTexture;
  }

  async load(name: string, options?: { repeat?: boolean; srgb?: boolean }): Promise<THREE.Texture | null> {
    const trimmed = name.trim();
    if (!trimmed || trimmed.toLowerCase() === 'none') return null;
    const key = `${trimmed.toLowerCase()}|${options?.repeat ? 'r' : 'c'}|${options?.srgb === false ? 'l' : 's'}`;
    const existing = this.baseCache.get(key);
    if (existing) return existing;

    const promise = new Promise<THREE.Texture | null>((resolve) => {
      const url = this.baseUrl(trimmed);
      this.loader.load(
        url,
        (tex) => {
          tex.anisotropy = this.maxAnisotropy;
          tex.colorSpace = options?.srgb === false ? THREE.NoColorSpace : THREE.SRGBColorSpace;
          const wrap = options?.repeat === false ? THREE.ClampToEdgeWrapping : THREE.RepeatWrapping;
          tex.wrapS = wrap;
          tex.wrapT = wrap;
          tex.flipY = false; // W3D UVs use top-left origin matching decoded PNG rows.
          tex.needsUpdate = true;
          this.textureObjects.set(key, tex);
          if (tex.image instanceof HTMLImageElement) {
            this.imageCache.set(trimmed.toLowerCase(), tex.image);
          }
          resolve(tex);
        },
        undefined,
        () => {
          this.imageCache.set(trimmed.toLowerCase(), null);
          resolve(null);
        },
      );
    });

    this.baseCache.set(key, promise);
    return promise;
  }

  async loadImageData(name: string, targetSize = 256): Promise<Uint8Array | null> {
    const tex = await this.load(name, { repeat: true, srgb: true });
    if (!tex || !(tex.image instanceof HTMLImageElement || tex.image instanceof ImageBitmap || tex.image instanceof HTMLCanvasElement)) {
      return null;
    }
    const canvas = document.createElement('canvas');
    canvas.width = targetSize;
    canvas.height = targetSize;
    const ctx = canvas.getContext('2d', { willReadFrequently: true });
    if (!ctx) return null;
    ctx.drawImage(tex.image as CanvasImageSource, 0, 0, targetSize, targetSize);
    const data = ctx.getImageData(0, 0, targetSize, targetSize).data;
    return new Uint8Array(data.buffer.slice(0));
  }

  /**
   * Build a C++ `Recolor_Mesh` house-color remapped texture for `ZHC*` textures.
   * Uses the pixel's alpha/luminance to blend the faction color ramp (`HOUSE_COLOR_SCALE`).
   */
  async loadHouseColorVariant(
    name: string,
    teamColor: [number, number, number, number],
  ): Promise<THREE.Texture | null> {
    const trimmed = name.trim();
    const r8 = Math.round(Math.max(0, Math.min(1, teamColor[0])) * 255);
    const g8 = Math.round(Math.max(0, Math.min(1, teamColor[1])) * 255);
    const b8 = Math.round(Math.max(0, Math.min(1, teamColor[2])) * 255);
    const hex = `${r8.toString(16).padStart(2, '0')}${g8.toString(16).padStart(2, '0')}${b8.toString(16).padStart(2, '0')}`;
    const cacheKey = `${trimmed.toLowerCase()}#${hex}`;
    const cached = this.houseCache.get(cacheKey);
    if (cached) return cached;

    const base = await this.load(trimmed, { repeat: true, srgb: true });
    if (!base) return null;
    const img = base.image as HTMLImageElement | undefined;
    if (!img || !img.width || !img.height) return base;

    const canvas = document.createElement('canvas');
    canvas.width = img.width;
    canvas.height = img.height;
    const ctx = canvas.getContext('2d', { willReadFrequently: true });
    if (!ctx) return base;
    ctx.drawImage(img, 0, 0);
    const imgData = ctx.getImageData(0, 0, img.width, img.height);
    const d = imgData.data;

    // Remap neutral/alpha-marked texels with the faction house color ramp.
    for (let i = 0; i < d.length; i += 4) {
      const a = d[i + 3];
      const sr = d[i];
      const sg = d[i + 1];
      const sb = d[i + 2];
      // In Generals ZHC textures, alpha < 250 or saturated grayscale carries the mask.
      if (a < 250) {
        const lum = Math.max(sr, sg, sb) / 255;
        const idx = Math.min(15, Math.max(0, Math.round((1 - lum) * 15)));
        const scale = HOUSE_COLOR_SCALE[idx] / 255;
        const blend = 1 - a / 255;
        d[i] = Math.round(sr * (1 - blend) + r8 * scale * blend);
        d[i + 1] = Math.round(sg * (1 - blend) + g8 * scale * blend);
        d[i + 2] = Math.round(sb * (1 - blend) + b8 * scale * blend);
        d[i + 3] = 255;
      }
    }
    ctx.putImageData(imgData, 0, 0);

    const out = new THREE.CanvasTexture(canvas);
    out.anisotropy = this.maxAnisotropy;
    out.colorSpace = THREE.SRGBColorSpace;
    out.wrapS = THREE.RepeatWrapping;
    out.wrapT = THREE.RepeatWrapping;
    out.flipY = false;
    out.needsUpdate = true;
    this.houseCache.set(cacheKey, out);
    return out;
  }

  dispose(): void {
    for (const tex of this.textureObjects.values()) {
      tex.dispose();
    }
    for (const tex of this.houseCache.values()) {
      tex.dispose();
    }
    this.textureObjects.clear();
    this.houseCache.clear();
    this.baseCache.clear();
    this.fallbackTexture.dispose();
  }
}
