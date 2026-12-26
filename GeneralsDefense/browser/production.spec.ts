import { expect, test, type Page } from '@playwright/test'

// Use the projected accessibility button as a coordinate reference, then click
// the actual 3D canvas. This exercises camera fit and terrain hit testing.
async function place(page: Page, n: number) {
  const site = page.getByRole('button', { name: 'Pad ' + n, exact: true })
  const box = await site.boundingBox()
  if (!box) throw Error('Missing build site ' + n)
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2)
}

// Sample only the WebGL surface, before the browser discards the drawing
// buffer. Neither the HUD nor the separate effects canvas can pass this check.
async function battlefieldColors(page: Page) {
  return page.locator('#game').evaluate((source: HTMLCanvasElement) => {
    return new Promise<number>((resolve) =>
      requestAnimationFrame(() => {
        const sample = document.createElement('canvas')
        sample.width = 96
        sample.height = 60
        const ctx = sample.getContext('2d')!
        ctx.drawImage(source, 0, 0, sample.width, sample.height)
        const pixels = ctx.getImageData(0, 0, sample.width, sample.height).data
        const colors = new Set<number>()
        for (let i = 0; i < pixels.length; i += 4) {
          if (pixels[i + 3] < 128) continue
          colors.add((pixels[i] >> 4) * 256 + (pixels[i + 1] >> 4) * 16 + (pixels[i + 2] >> 4))
        }
        resolve(colors.size)
      }),
    )
  })
}

test('retail battlefield supports deployment, live convoys and checkpoint recovery', async ({
  page,
}) => {
  const loaded = new Set<string>()
  const errors: string[] = []
  page.on('pageerror', (error) => errors.push(error.message))
  page.on('response', (response) => {
    if (response.ok()) loaded.add(new URL(response.url()).pathname.toLowerCase())
  })
  await page.goto('/', { waitUntil: 'domcontentloaded' })
  const cash = page.locator('#cash')
  const launch = page.locator('#launch')
  const dialog = page.getByRole('dialog')
  await expect(page.locator('#boot')).toBeHidden()
  await expect(cash).toHaveText('500')
  await expect(page.locator('.location')).toContainText('Copper Bend')
  await expect.poll(() => loaded.has('/api/model/abbtcmdhq')).toBe(true)
  await expect.poll(() => [...loaded].some((p) => p.startsWith('/api/texture/'))).toBe(true)
  await expect.poll(() => battlefieldColors(page)).toBeGreaterThan(20)
  await expect(page.locator('#gun0 img')).toHaveJSProperty('complete', true)
  expect(
    await page.locator('#gun0 img').evaluate((img: HTMLImageElement) => img.naturalWidth),
  ).toBeGreaterThan(0)

  await page.locator('#sound').click()
  await page.locator('#oil').click()
  await expect(page.locator('#oil')).toHaveText('+1 / kill')
  await page.locator('#oil').click()
  await expect(page.locator('#hint')).toContainText('Hold a road')
  await page.keyboard.press('Escape')
  await page.locator('#gun0').click()
  await place(page, 3)
  await expect(cash).toHaveText('400')
  await expect.poll(() => loaded.has('/api/model/nbgattling')).toBe(true)
  await place(page, 3)
  await page.getByText('Upgrade', { exact: true }).click()
  await expect(cash).toHaveText('300')
  await page.locator('[data-op=target]').click()
  await expect(page.locator('[data-op=target]')).toHaveText('Strong')
  await page.keyboard.press('Escape')

  // Observe the real host reply, without injecting state or issuing API orders.
  const deployed = page.waitForResponse(
    (res) => res.url().endsWith('/api/turn') && res.ok() && res.request().postDataJSON().steps > 0,
  )
  await launch.click()
  await expect(launch).toContainText('Wave intel')
  const { frame } = await (await deployed).json()
  expect(frame.objects).toEqual(
    expect.arrayContaining([
      expect.objectContaining({ tdRole: 'tower', tdIndex: 2, modelKey: 'NBGattling' }),
      expect.objectContaining({ tdRole: 'unit', modelKey: 'UVTechTrck' }),
    ]),
  )
  await page.keyboard.press('Space')
  await expect(dialog).toContainText('Resume')
  await dialog.getByText('Operations').click()
  await expect(page.locator('.operation:enabled')).toHaveCount(1)
  await page.keyboard.press('Escape')
  await dialog.getByText('Resume').click()
  await expect(dialog).toHaveCount(0)
  await expect(launch).toContainText('Wave intel')

  await page.reload({ waitUntil: 'domcontentloaded' })
  await expect(page.locator('#boot')).toBeHidden()
  await expect(cash).toHaveText('300')
  await expect(launch).toContainText('Start wave')
  await place(page, 3)
  await expect(page.locator('#toolbox')).toContainText('Level 2')
  await expect(page.locator('[data-op=target]')).toHaveText('Strong')
  await page.keyboard.press('Escape')
  await page.getByLabel('Wave intel').click()
  await expect(dialog).toContainText('Technical')
  await expect(dialog).toContainText('Rebel')
  await expect.poll(() => loaded.has('/api/portrait/14')).toBe(true)
  expect(errors).toEqual([])
})
