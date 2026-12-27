import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
export function encoderPath() {
  const pkg = '@gpu-tex-enc/basis';
  const binary = require(pkg + '/package.json').bin[`basisu-${process.platform}-${process.arch}`];
  if (!binary) throw new Error('Basis encoder unavailable for this platform');
  return require.resolve(pkg + '/' + binary);
}

export function eligible(png) {
  if (png.length < 24 || png.readUInt32BE(0) !== 0x89504e47) return false;
  const w = png.readUInt32BE(16), h = png.readUInt32BE(20);
  return w * h >= 16384 && w <= 4096 && h <= 4096 && !(w % 4 || h % 4);
}

export function encoderArgs(input, output) {
  return ['-file', input, '-output_file', output, '-ktx2', '-uastc',
    '-uastc_level', '2', '-mipmap', '-max_threads', '2'];
}
