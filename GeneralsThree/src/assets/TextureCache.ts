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

/** W3DAssetManager::Recolor_Texture_One_Time uses two separate livery formats. */
export function recolorHousePixels(
  pixels: Uint8ClampedArray,
  name: string,
  [r, g, b]: readonly number[],
): void {
  const prefix = name.split(/[/\\]/).pop()?.slice(0, 4).toUpperCase();
  if (prefix === 'ZHCD') {
    // These UVs address a strip of 16 palette entries in the first row.
    for (const [index, shade] of HOUSE_COLOR_SCALE.entries()) {
      pixels[index * 4] = r * shade;
      pixels[index * 4 + 1] = g * shade;
      pixels[index * 4 + 2] = b * shade;
      pixels[index * 4 + 3] = 255;
    }
  } else if (prefix === 'ZHCA') {
    // In the alpha-marked area the source stores shading in HSV value.
    // Preserve value and multiply saturations while replacing the hue.
    const peak = Math.max(r, g, b);
    if (peak <= 0) return;
    for (let i = 0; i < pixels.length; i += 4) {
      if (pixels[i + 3] === 255) continue;
      const lo = Math.min(pixels[i], pixels[i + 1], pixels[i + 2]);
      const chroma = (Math.max(pixels[i], pixels[i + 1], pixels[i + 2]) - lo) / peak;
      pixels[i] = lo + chroma * r;
      pixels[i + 1] = lo + chroma * g;
      pixels[i + 2] = lo + chroma * b;
      pixels[i + 3] = 255;
    }
  }
}

export class TextureCache {
  private readonly baseUrl: (name: string) => string;
  private readonly maxAnisotropy: number;
  private readonly loader = new THREE.TextureLoader();
  private readonly baseCache = new Map<string, Promise<THREE.Texture | null>>();
  private readonly houseCache = new Map<string, THREE.Texture>();
  private readonly textureObjects = new Map<string, THREE.Texture>();
  private readonly fallbackTexture: THREE.DataTexture;

  private ktx?: Promise<ReturnType<typeof import('./CompressedTextures.ts').compressedLoader>>;
  private disposed = false;

  constructor(baseUrl: (name: string) => string, maxAnisotropy = 4,
    private readonly compression?: { url(name: string): string; renderer: THREE.WebGLRenderer }) {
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

  private async optimized(url: string, renderer: THREE.WebGLRenderer): Promise<THREE.Texture> {
    let buffer: ArrayBuffer | undefined;
    if (url.endsWith('?gpu=1')) {
      const response = await fetch(url);
      if (!response.ok) throw new Error(`Texture HTTP ${response.status}`);
      if (response.headers.get('content-type') !== 'image/ktx2') {
        const src = URL.createObjectURL(await response.blob());
        try { return await this.loader.loadAsync(src); }
        finally { URL.revokeObjectURL(src); }
      }
      buffer = await response.arrayBuffer();
    }
    this.ktx ??= import('./CompressedTextures.ts').then(m => m.compressedLoader(renderer));
    const loader = await this.ktx;
    const data = buffer;
    return data ? new Promise((resolve, reject) => loader.parse(data, resolve, reject)) : loader.loadAsync(url);
  }

  async load(name: string, options?: { repeat?: boolean; srgb?: boolean; pixels?: boolean }): Promise<THREE.Texture | null> {
    const trimmed = name.trim();
    if (!trimmed || trimmed.toLowerCase() === 'none') return null;
    const url = this.baseUrl(trimmed.toLowerCase());
    if (!url) return null;
    const compressed = !options?.pixels && !isHouseColorTextureName(name) && this.compression?.url(name);
    const key = `${compressed || url}|${options?.repeat === false ? 'c' : 'r'}|${options?.srgb === false ? 'l' : 's'}`;
    const existing = this.baseCache.get(key);
    if (existing) return existing;

    const promise = (async () => {
      let tex: THREE.Texture | undefined;
      if (compressed && this.compression) {
        const { renderer } = this.compression;
        try {
          tex = await this.optimized(compressed, renderer);
        } catch {
          // A partial pack or a blocked transcoder still has its source PNG.
        }
      }
      if (!tex) tex = await this.loader.loadAsync(url).catch(() => undefined);
      if (!tex) return null;
      if (this.disposed) { tex.dispose(); return null; }
      tex.anisotropy = this.maxAnisotropy;
      tex.colorSpace = options?.srgb === false ? THREE.NoColorSpace : THREE.SRGBColorSpace;
      tex.wrapS = tex.wrapT = options?.repeat === false ? THREE.ClampToEdgeWrapping : THREE.RepeatWrapping;
      tex.flipY = false;
      tex.needsUpdate = true;
      this.textureObjects.set(key, tex);
      return tex;
    })();
    this.baseCache.set(key, promise);
    return promise;
  }

  async loadImageData(name: string, targetSize = 256): Promise<Uint8Array | null> {
    const tex = await this.load(name, { repeat: true, srgb: true, pixels: true });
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
    const cacheKey = `${this.baseUrl(trimmed.toLowerCase())}#${hex}`;
    const cached = this.houseCache.get(cacheKey);
    if (cached) return cached;

    const base = await this.load(trimmed, { repeat: true, srgb: true });
    if (!base) return null;
    // Several meshes can await the same image concurrently.
    const completed = this.houseCache.get(cacheKey);
    if (completed) return completed;
    if (!(r8 || g8 || b8)) return base;
    const img = base.image as HTMLImageElement | undefined;
    if (!img || !img.width || !img.height) return base;

    const canvas = document.createElement('canvas');
    canvas.width = img.width;
    canvas.height = img.height;
    const ctx = canvas.getContext('2d', { willReadFrequently: true });
    if (!ctx) return base;
    ctx.drawImage(img, 0, 0);
    const imgData = ctx.getImageData(0, 0, img.width, img.height);
    recolorHousePixels(imgData.data, trimmed, teamColor);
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
    this.disposed = true;
    void this.ktx?.then(loader => loader.dispose(), () => {});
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
