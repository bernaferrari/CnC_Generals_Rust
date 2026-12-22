import assert from 'node:assert/strict'
import { chromium } from 'playwright'

import { readFile } from 'node:fs/promises'

const fixture = {
  schema: 'generals.frame_trace.v2',
  scenario: 'smoke_attack',
  final_frame: 6,
  frames: Array.from({ length: 6 }, (_, i) => ({
    frame: i + 1,
    objects: [0, 1].map((id) => ({
      id: id + 1,
      template: 'Car',
      team: String(id),
      position: [10 * id, 0, 0],
      orientation: 0,
    })),
  })),
}
const buffer = process.argv[2]
  ? await readFile(process.argv[2])
  : Buffer.from(JSON.stringify(fixture))

let browser
try {
  browser = await chromium.launch({
    args: process.env.TEST_GPU
      ? ['--enable-unsafe-webgpu', '--use-angle=metal']
      : ['--enable-unsafe-swiftshader', '--disable-webgpu'],
  })
  const page = await browser.newPage({ viewport: { width: 1000, height: 700 } })
  const errors = []
  page.on('pageerror', (e) => errors.push(e.message))
  page.on('console', (m) => {
    if (m.type() === 'error') errors.push(m.text())
  })
  await page.goto(new URL('../dist/field-view.html', import.meta.url).href)
  await page.getByText('Formation study').waitFor({ timeout: 10000 })
  if (process.env.DEMO_IMAGE) await page.screenshot({ path: process.env.DEMO_IMAGE })
  const open = (data) =>
    page.locator('input[type=file]').setInputFiles({
      name: 'trace.json',
      mimeType: 'application/json',
      buffer: data,
    })
  await open(buffer)
  await page.getByText('smoke_attack').waitFor()
  await page.getByText('2 objects · 30 Hz').waitFor()
  await page.getByText('1 / 6').waitFor()
  await page.locator('#next').click()
  await page.getByText('2 / 6').waitFor()
  await page.locator('#back').click()
  await page.getByText('1 / 6').waitFor()
  if (process.env.SMOKE_IMAGE) await page.screenshot({ path: process.env.SMOKE_IMAGE })
  await page.locator('#play').click()
  await page.getByText('6 / 6').waitFor()
  await open(Buffer.from('{}'))
  await page.getByRole('alert').waitFor()
  assert.equal(await page.locator('h1').textContent(), 'smoke_attack')
  await page.getByText('Load demo').click()
  await page.getByText('Formation study').waitFor()
  await page.setViewportSize({ width: 375, height: 700 })
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 375)
  if (process.env.TEST_GPU) assert.equal(await page.locator('#backend').textContent(), 'WebGPU')
  assert.deepEqual(errors, [])
  console.log('Browser passed on', await page.locator('#backend').textContent())
} finally {
  await browser?.close()
}
