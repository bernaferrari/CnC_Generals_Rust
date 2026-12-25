import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { defineConfig } from 'vite'
import { viteSingleFile } from 'vite-plugin-singlefile'

// Collect notices from the same installed dependencies that produced our
// assets and WebAssembly. A missing license should fail the release build.
function notices() {
  const sections = ['three', 'lucide', '@fontsource/barlow-condensed', '@fontsource/ibm-plex-sans'].map(
    (pkg) => pkg + '\n\n' + readFileSync(join('node_modules', pkg, 'LICENSE'), 'utf8'),
  )
  const metadata = execFileSync(
    'cargo',
    [
      'metadata',
      '--format-version=1',
      '--locked',
      '--offline',
      '--filter-platform=wasm32-unknown-unknown',
    ],
    { encoding: 'utf8' },
  )
  const crates: { name: string; version: string; manifest_path: string; source: string | null }[] =
    JSON.parse(metadata).packages
  for (const crate of crates) {
    if (!crate.source) continue
    const read = (file: string) => readFileSync(join(dirname(crate.manifest_path), file), 'utf8')
    const unicode = crate.name === 'unicode-ident' ? '\n' + read('LICENSE-UNICODE') : ''
    sections.push(crate.name + ' ' + crate.version + '\n\n' + read('LICENSE-MIT') + unicode)
  }
  return sections.join('\n\n').replaceAll('&', '&amp;').replaceAll('<', '&lt;')
}

export default defineConfig({
  base: './',
  plugins: [
    {
      name: 'switchback-notices',
      transformIndexHtml() {
        return [{ tag: 'template', attrs: { id: 'notices' }, children: notices(), injectTo: 'body' }]
      },
    },
    viteSingleFile(),
  ],
  build: { target: 'es2022' },
})
