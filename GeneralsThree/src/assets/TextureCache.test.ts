import * as THREE from 'three';
import { expect, it, vi } from 'vitest';
import { TextureCache } from './TextureCache.ts';

const parse = vi.hoisted(() => vi.fn());
const compressed = vi.hoisted(() => vi.fn());
vi.mock('./CompressedTextures.ts', () => ({ compressedLoader: () => ({ loadAsync: compressed, parse, dispose() {} }) }));

it('shares transcoding, preserves raw pixel access and falls back to PNG for missing sidecars', async () => {
  const cache = new TextureCache(n => n + '.png', 4, { renderer: {} as THREE.WebGLRenderer, url: n => n + '.ktx2' });
  const png = vi.spyOn(THREE.TextureLoader.prototype, 'loadAsync').mockImplementation(async () => new THREE.Texture());
  const ktx = new THREE.CompressedTexture();
  compressed.mockResolvedValueOnce(ktx).mockRejectedValueOnce(new Error('missing'));
  expect(await Promise.all([cache.load('brick'), cache.load('brick')])).toEqual([ktx, ktx]);
  expect(compressed).toHaveBeenCalledTimes(1);
  expect(await cache.load('brick', { pixels: true })).not.toBe(ktx);
  expect(await cache.load('ZHCAmain')).toBeTruthy();
  expect(compressed).toHaveBeenCalledTimes(1);
  expect(await cache.load('tile')).toBeTruthy();
  expect(png.mock.calls.map(([url]) => url)).toEqual(['brick.png', 'zhcamain.png', 'tile.png']);
  cache.dispose();
  png.mockRestore();
});

it('decodes live PNG and KTX2 responses once and keeps pixel reads on the original URL', async () => {
  const cache = new TextureCache(n => n + '.png', 4, { renderer: {} as THREE.WebGLRenderer, url: n => n + '?gpu=1' });
  const request = vi.fn().mockResolvedValueOnce(new Response('cold', { headers: { 'Content-Type': 'image/png' } }))
    .mockResolvedValueOnce(new Response('warm', { headers: { 'Content-Type': 'image/ktx2' } }));
  vi.stubGlobal('fetch', request);
  const png = vi.spyOn(THREE.TextureLoader.prototype, 'loadAsync').mockImplementation(async () => new THREE.Texture());
  const revoke = vi.fn();
  vi.stubGlobal('URL', class extends URL {
    static createObjectURL() { return 'blob:roof'; }
    static revokeObjectURL = revoke;
  });
  const ktx = new THREE.CompressedTexture();
  parse.mockImplementationOnce((_data, resolve) => resolve(ktx));
  try {
    expect(await cache.load('roof')).toBeTruthy();
    expect(png).toHaveBeenCalledWith('blob:roof');
    expect(revoke).toHaveBeenCalledWith('blob:roof');
    expect(await cache.load('brick')).toBe(ktx);
    expect(new TextDecoder().decode(parse.mock.calls[0][0])).toBe('warm');
    await cache.load('brick', { pixels: true });
    expect(png).toHaveBeenLastCalledWith('brick.png');
    expect(request).toHaveBeenCalledTimes(2);
  } finally {
    cache.dispose();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  }
});
