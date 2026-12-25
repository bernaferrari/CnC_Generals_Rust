import { defineConfig } from 'vite'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

export default defineConfig({
  plugins: [
    {
      name: 'dependency-notices',
      transformIndexHtml() {
        const notices = ['three', 'lucide', '@fontsource/barlow-condensed', '@fontsource/ibm-plex-sans']
          .map((pkg) => pkg + '\n\n' + readFileSync(resolve('node_modules', pkg, 'LICENSE'), 'utf8'))
          .join('\n\n')
          .replaceAll('&', '&amp;')
          .replaceAll('<', '&lt;')
        return [{ tag: 'template', attrs: { id: 'notices' }, children: notices, injectTo: 'body' }]
      },
    },
  ],
  resolve: { dedupe: ['three', 'lucide'] },
  server: {
    port: 4190,
    host: '127.0.0.1',
    strictPort: true,
    fs: {
      allow: [
        resolve('.'),
        resolve('../GeneralsThree/src'),
        resolve('../Switchback/web'),
        resolve('../Switchback/mark.svg'),
      ],
    },
    proxy: { '/api': 'http://127.0.0.1:4191' },
  },
  build: { target: 'es2022', chunkSizeWarningLimit: 1500 },
})
