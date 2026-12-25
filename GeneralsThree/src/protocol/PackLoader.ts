// Offline self-contained scene pack loader (`generals.scene_pack.v1`).
// Supports loading exported packs over HTTP (`?pack=/.local/packs/lone-eagle`)
// or directly from a local folder selected via `<input webkitdirectory>`.

import type { WireFrame, WireW3DModel, WireWorld } from './types.ts';

export interface ScenePackManifest {
  schema: 'generals.scene_pack.v1';
  mapName: string;
  mapPath: string;
  frameCount: number;
  firstFrame: number;
  finalFrame: number;
  models: string[];
  textures: string[];
  totalBytes: number;
  ktx2?: string[];
}

export interface LoadedScenePack {
  manifest: ScenePackManifest;
  world: WireWorld;
  frames: WireFrame[];
  getModel: (name: string) => Promise<WireW3DModel | null>;
  listModels: (query?: string, limit?: number) => string[];
  getTextureUrl: (name: string) => string;
  compressedUrl?: (name: string) => string;
  dispose: () => void;
}

function sanitizeFilename(name: string): string {
  const leaf = name.replace(/\\/g, '/').split('/').pop()?.trim().toLowerCase() ?? name.trim().toLowerCase();
  return leaf.replace(/[^a-z0-9._-]/g, '_');
}

function assertManifest(raw: unknown): ScenePackManifest {
  if (!raw || typeof raw !== 'object') throw new Error('Invalid scene pack manifest.');
  const m = raw as Record<string, unknown>;
  if (m.schema !== 'generals.scene_pack.v1') {
    throw new Error(`Unsupported scene pack schema: ${String(m.schema)}`);
  }
  return raw as ScenePackManifest;
}

export async function loadScenePackFromUrl(baseUrl: string): Promise<LoadedScenePack> {
  const root = baseUrl.replace(/\/+$/, '');
  const [manifestRaw, worldRaw, framesRaw] = await Promise.all([
    fetch(`${root}/manifest.json`, { cache: 'no-store' }).then((r) => {
      if (!r.ok) throw new Error(`Missing manifest.json (HTTP ${r.status})`);
      return r.json();
    }),
    fetch(`${root}/world.json`, { cache: 'no-store' }).then((r) => {
      if (!r.ok) throw new Error(`Missing world.json (HTTP ${r.status})`);
      return r.json();
    }),
    fetch(`${root}/frames.json`, { cache: 'no-store' }).then((r) => {
      if (!r.ok) throw new Error(`Missing frames.json (HTTP ${r.status})`);
      return r.json();
    }),
  ]);

  const manifest = assertManifest(manifestRaw);
  const world = worldRaw as WireWorld;
  const frames = framesRaw as WireFrame[];
  const modelCache = new Map<string, WireW3DModel | null>();

  // Build normalized lookup map so requested texture names resolve accurately.
  const compressed = new Set(manifest.ktx2);
  const textureFileSet = new Set(manifest.textures.map(sanitizeFilename));
  const modelFileSet = new Set(manifest.models.map(sanitizeFilename));

  return {
    manifest,
    world,
    frames,
    async getModel(name: string): Promise<WireW3DModel | null> {
      const key = sanitizeFilename(name);
      if (!modelFileSet.has(key)) return null;
      if (modelCache.has(key)) return modelCache.get(key) ?? null;
      try {
        const resp = await fetch(`${root}/models/${encodeURIComponent(key)}.json`, { cache: 'no-store' });
        if (!resp.ok) {
          modelCache.set(key, null);
          return null;
        }
        const data = (await resp.json()) as WireW3DModel;
        modelCache.set(key, data);
        return data;
      } catch {
        modelCache.set(key, null);
        return null;
      }
    },
    listModels(query = '', limit = 250): string[] {
      const q = query.trim().toLowerCase();
      return manifest.models.filter((m) => !q || m.toLowerCase().includes(q)).slice(0, limit);
    },
    compressedUrl(name) {
      const key = sanitizeFilename(name);
      return compressed.has(key) ? `${root}/textures/${encodeURIComponent(key)}.ktx2` : '';
    },
    getTextureUrl(name: string): string {
      const key = sanitizeFilename(name);
      if (!textureFileSet.has(key)) return '';
      return `${root}/textures/${encodeURIComponent(key)}.png`;
    },
    dispose() {
      modelCache.clear();
    },
  };
}

export async function loadScenePackFromFiles(fileList: FileList | File[]): Promise<LoadedScenePack> {
  const files = Array.from(fileList);
  const byRel = new Map<string, File>();
  for (const f of files) {
    const rel = ((f as File & { webkitRelativePath?: string }).webkitRelativePath || f.name)
      .replace(/\\/g, '/')
      .toLowerCase();
    // Strip leading folder name (e.g. `lone-eagle/manifest.json` -> `manifest.json`).
    const parts = rel.split('/');
    const stripped = parts.length > 1 ? parts.slice(1).join('/') : rel;
    byRel.set(stripped, f);
    byRel.set(f.name.toLowerCase(), f);
  }

  const readJson = async <T>(name: string): Promise<T> => {
    const file = byRel.get(name.toLowerCase());
    if (!file) throw new Error(`Scene pack is missing ${name}.`);
    return JSON.parse(await file.text()) as T;
  };

  const manifest = assertManifest(await readJson<unknown>('manifest.json'));
  const world = await readJson<WireWorld>('world.json');
  const frames = await readJson<WireFrame[]>('frames.json');
  const modelCache = new Map<string, WireW3DModel | null>();
  const objectUrls = new Map<string, string>();

  return {
    manifest,
    world,
    frames,
    async getModel(name: string): Promise<WireW3DModel | null> {
      const key = sanitizeFilename(name);
      if (modelCache.has(key)) return modelCache.get(key) ?? null;
      const file = byRel.get(`models/${key}.json`) ?? byRel.get(`${key}.json`);
      if (!file) {
        modelCache.set(key, null);
        return null;
      }
      const data = JSON.parse(await file.text()) as WireW3DModel;
      modelCache.set(key, data);
      return data;
    },
    listModels(query = '', limit = 250): string[] {
      const q = query.trim().toLowerCase();
      return manifest.models.filter((m) => !q || m.toLowerCase().includes(q)).slice(0, limit);
    },
    compressedUrl(name) {
      const key = sanitizeFilename(name);
      if (!manifest.ktx2?.includes(key)) return '';
      const path = `textures/${key}.ktx2`;
      const file = byRel.get(path);
      if (!file) return '';
      if (!objectUrls.has(path)) objectUrls.set(path, URL.createObjectURL(file));
      return objectUrls.get(path)!;
    },
    getTextureUrl(name: string): string {
      const key = sanitizeFilename(name);
      const cached = objectUrls.get(key);
      if (cached) return cached;
      const file = byRel.get(`textures/${key}.png`) ?? byRel.get(`${key}.png`);
      if (!file) return '';
      const url = URL.createObjectURL(file);
      objectUrls.set(key, url);
      return url;
    },
    dispose() {
      for (const url of objectUrls.values()) {
        URL.revokeObjectURL(url);
      }
      objectUrls.clear();
      modelCache.clear();
    },
  };
}
