import * as THREE from 'three';
import { expect, it, vi } from 'vitest';
import { TextureCache } from './TextureCache.ts';

const compressed = vi.hoisted(() => vi.fn());
vi.mock('./CompressedTextures.ts', () => ({ compressedLoader: () => ({ loadAsync: compressed, dispose() {} }) }));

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
