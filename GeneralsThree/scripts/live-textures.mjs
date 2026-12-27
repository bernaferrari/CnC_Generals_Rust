import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdir, mkdtemp, readFile, rename, rm, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { promisify } from 'node:util';
import { eligible, encoderArgs, encoderPath } from './texture-encoder.mjs';

const execute = promisify(execFile);

// A bridge can change archives without changing any texture names. Recheck
// the source bytes before reusing an encoded asset, even after a restart.
export function liveTextures(port) {
  return {
    name: 'generals-live-textures',
    configureServer(server) {
      const dir = join(server.config.root, '.local', 'texture-cache-v1');
      const pending = new Set();
      let queuedBytes = 0;
      let queue = Promise.resolve();
      let encoder;
      try { encoder = encoderPath(); } catch { return; }

      async function encode(png, target) {
        await mkdir(dir, { recursive: true });
        const work = await mkdtemp(join(dir, 'job-'));
        try {
          const input = join(work, 'image.png'), output = join(work, 'image.ktx2');
          await writeFile(input, png);
          await execute(encoder, encoderArgs(input, output), { timeout: 30000 });
          await rename(output, target);
        } finally {
          await rm(work, { recursive: true, force: true });
        }
      }

      server.middlewares.use(async (req, res, next) => {
        const match = /^\/api\/texture\/([^/?]+)\?gpu=1$/.exec(req.url ?? '');
        if (!match || req.method !== 'GET') return next();
        try {
          const name = decodeURIComponent(match[1]);
          if (/^zhc/i.test(name) || name === '.' || name === '..') return next();
          const source = await fetch(`http://127.0.0.1:${port}/api/texture/${encodeURIComponent(name)}`);
          if (!source.ok) { res.statusCode = source.status; res.end(); return; }
          const png = Buffer.from(await source.arrayBuffer());
          res.setHeader('Cache-Control', 'no-store');
          if (eligible(png)) {
            const target = join(dir, createHash('sha256').update(png).digest('hex') + '.ktx2');
            const cached = await readFile(target).catch(() => null);
            if (cached) {
              res.setHeader('Content-Type', 'image/ktx2');
              res.end(cached);
              return;
            }
            // Never make a first draw wait for Basis. Bound the backlog
            // and run one background encoder across all tabs.
            if (pending.size < 128 && queuedBytes + png.length <= 48 * 1024 * 1024 && !pending.has(target)) {
              pending.add(target);
              queuedBytes += png.length;
              queue = queue.then(() => encode(png, target))
                .catch(error => server.config.logger.warn(String(error)))
                .finally(() => {
                  pending.delete(target);
                  queuedBytes -= png.length;
                });
            }
          }
          res.setHeader('Content-Type', 'image/png');
          res.end(png);
        } catch { next(); }
      });
    },
  };
}
