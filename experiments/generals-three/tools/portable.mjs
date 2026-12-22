// Vite produces a single JS entry and a stylesheet for this viewer.
// Fail explicitly if splitting the app would leave the offline copy incomplete.
import { readFile, readdir, writeFile } from 'node:fs/promises'
const files = await readdir('dist/assets')
if (files.length !== 2) throw Error('Expected two viewer assets')
let html = await readFile('dist/index.html', 'utf8')
const license = await readFile('node_modules/three/LICENSE', 'utf8')
for (const name of files) {
  const text = await readFile('dist/assets/' + name, 'utf8')
  const script = name.endsWith('.js')
  const pattern = script ? /<script [^>]*src="[^"]+"><\/script>/ : /<link rel="stylesheet"[^>]*>/
  if (!html.match(pattern)?.[0].includes('/assets/' + name)) throw Error('Missing entry ' + name)
  html = html.replace(pattern, () =>
    script
      ? '<script type="module">\n/*\n' + license + '\n*/\n' + text + '\n</script>'
      : '<style>' + text + '</style>',
  )
}
await writeFile('dist/field-view.html', html)
