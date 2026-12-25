// Add optional Basis Universal sidecars. Keep source pixels available for
// terrain arrays, team-color recoloring and devices without block compression.
import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync, renameSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { createRequire } from 'node:module';

if (!process.argv[2]) throw new Error('Usage: npm run compress -- <scene pack directory>');
const require = createRequire(import.meta.url);
const pkg = '@gpu-tex-enc/basis';
const binary = require(pkg + '/package.json').bin[`basisu-${process.platform}-${process.arch}`];
if (!binary) throw new Error('Basis encoder unavailable for this platform');
const encoder = require.resolve(pkg + '/' + binary);
const root = resolve(process.argv[2]);
const manifest = join(root, 'manifest.json');
const meta = JSON.parse(readFileSync(manifest, 'utf8'));
if (meta.schema !== 'generals.scene_pack.v1') throw new Error('Unknown pack format');
const folder = join(root, 'textures');
const compressed = [];
let pixels = 0, bytes = 0;
for (const file of readdirSync(folder).sort()) {
  if (!file.endsWith('.png') || /^zhc/i.test(file)) continue;
  const input = join(folder, file);
  const png = readFileSync(input);
  const w = png.readUInt32BE(16), h = png.readUInt32BE(20);
  if (w * h < 16384 || w % 4 || h % 4) continue;
  const key = file.slice(0, -4);
  const output = join(folder, key + '.ktx2');
  execFileSync(encoder, ['-file', input, '-output_file', output, '-ktx2', '-uastc',
    '-uastc_level', '2', '-mipmap', '-max_threads', '4'], { stdio: ['ignore', 'ignore', 'inherit'] });
  compressed.push(key);
  pixels += w * h;
  bytes += readFileSync(output).length;
}
meta.ktx2 = compressed;
writeFileSync(manifest + '.tmp', JSON.stringify(meta, null, 2) + '\n');
renameSync(manifest + '.tmp', manifest);
console.log({ textures: compressed.length, pixels, ktx2Bytes: bytes });
