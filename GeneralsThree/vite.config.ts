import { liveTextures } from './scripts/live-textures.mjs';
import fs from 'node:fs';
import path from 'node:path';
import { defineConfig, type Plugin } from 'vite';

const bridgePort = Number(process.env.BRIDGE_PORT || 4177);

const MIME_BY_EXT: Record<string, string> = {
  '.json': 'application/json; charset=utf-8',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.webp': 'image/webp',
  '.txt': 'text/plain; charset=utf-8',
};

/**
 * Serve local offline scene packs from `<projectRoot>/.local/packs/*` during
 * dev mode with strict path-traversal rejection.
 */
function localPacksPlugin(): Plugin {
  return {
    name: 'generals-local-packs',
    configureServer(server) {
      const packsRoot = path.resolve(server.config.root, '.local', 'packs');
      server.middlewares.use('/.local/packs', (req, res, next) => {
        const rawUrl = (req.url ?? '/').split('?')[0];
        let rel: string;
        try {
          rel = decodeURIComponent(rawUrl).replace(/^\/+/, '');
        } catch {
          res.statusCode = 400;
          res.end('Bad URL encoding');
          return;
        }
        if (!rel || rel.includes('..') || rel.includes('\0')) {
          res.statusCode = 403;
          res.end('Forbidden');
          return;
        }
        const target = path.resolve(packsRoot, rel);
        if (!target.startsWith(packsRoot + path.sep)) {
          res.statusCode = 403;
          res.end('Forbidden');
          return;
        }
        if (!fs.existsSync(target) || !fs.statSync(target).isFile()) {
          next();
          return;
        }
        const ext = path.extname(target).toLowerCase();
        res.setHeader('Content-Type', MIME_BY_EXT[ext] ?? 'application/octet-stream');
        res.setHeader('Cache-Control', 'no-store');
        fs.createReadStream(target).pipe(res);
      });
    },
  };
}

export default defineConfig({
  plugins: [localPacksPlugin(), liveTextures(bridgePort)],
  server: {
    port: 5173,
    strictPort: false,
    proxy: {
      '/api': {
        target: `http://127.0.0.1:${bridgePort}`,
        changeOrigin: true,
      },
      '/ws': {
        target: `ws://127.0.0.1:${bridgePort}`,
        ws: true,
      },
    },
  },
  build: {
    target: 'es2022',
    sourcemap: true,
    chunkSizeWarningLimit: 1200,
  },
  test: {
    environment: 'jsdom',
    include: ['src/**/*.test.ts'],
  },
});
