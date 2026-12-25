import { expect, test, type Page } from '@playwright/test'
import { pathToFileURL } from 'node:url'
import { resolve } from 'node:path'

const url = pathToFileURL(resolve('dist/index.html')).href
async function pad(page: Page, i: number) {
  const box = await page.getByRole('button', { name: 'Pad ' + i, exact: true }).boundingBox()
  if (!box) throw Error('Build site not found')
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2)
}
test.beforeEach(async ({ page }) => {
  page.on('pageerror', (error) => {
    throw error
  })
  await page.context().setOffline(true)
  await page.goto(url)
  await expect(page.locator('#cash')).toHaveText('340')
})

test('standalone game supports build, upgrade, target, swap, strike, pause and rollback', async ({
  page,
}) => {
  const cash = page.locator('#cash')
  await page.locator('#gun0').click()
  await pad(page, 3)
  await expect(cash).toHaveText('240')
  await pad(page, 3)
  await page.getByText('Upgrade', { exact: true }).click()
  await expect(cash).toHaveText('140')
  await page.locator('[data-op=target]').click()
  await expect(page.locator('[data-op=target]')).toHaveText('Strong')
  await page.keyboard.press('Escape')
  await page.keyboard.press('3')
  await pad(page, 4)
  await expect(cash).toHaveText('20')
  await page.locator('#launch').click()
  await page.keyboard.press('q')
  await pad(page, 3)
  await pad(page, 4)
  await expect(page.locator('#swapcd')).toHaveText(/s$/)
  await page.keyboard.press('e')
  await pad(page, 1)
  await expect(page.locator('#strikecd')).toHaveText(/s$/)
  await page.keyboard.press('Space')
  await expect(page.getByRole('dialog')).toContainText('Resume')
  await page.reload()
  await expect(cash).toHaveText('20')
  await expect(page.locator('#launch')).toContainText('Start wave')
  await pad(page, 3)
  await expect(page.locator('#toolbox')).toContainText('Strong')
})

test('portrait map and operations work offline with independent campaign locks', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await page.locator('.location').click()
  await expect(page.locator('.operation')).toHaveCount(6)
  await expect(page.locator('.operation:enabled')).toHaveCount(1)
  await page.getByText('Rush hour', { exact: true }).click()
  await expect(page.locator('.operation:enabled')).toHaveCount(0)
  await page.keyboard.press('Escape')
  await pad(page, 4)
  await page.locator('#gun3').click()
  await expect(page.locator('#cash')).toHaveText('155')
  await page.getByLabel('Wave intel').click()
  await expect(page.getByRole('dialog')).toContainText('Dust trail')
})

test('pause stops rendering, survives nested dialogs and keeps the notices offline', async ({
  page,
}) => {
  await page.locator('#pause').click()
  await page.getByRole('dialog').getByText('Field manual').click()
  await page.getByText('Third-party notices').click()
  const notices = page.locator('.notices')
  for (const license of [
    'lucide',
    'three',
    '@fontsource/barlow-condensed',
    '@fontsource/ibm-plex-sans',
    'wasm-bindgen',
    'serde_json',
  ]) {
    await expect(notices).toContainText(license)
  }
  await page.keyboard.press('Escape')
  await expect(page.getByRole('dialog')).toHaveAccessibleName('Field manual')
  await page.keyboard.press('Escape')
  await expect(page.getByRole('dialog')).toContainText('Resume')
  const frames = await page.evaluate(async () => {
    const ctx = document.querySelector<HTMLCanvasElement>('#paint')!.getContext('2d')!
    const clear = ctx.clearRect.bind(ctx)
    let renders = 0
    ctx.clearRect = (...args) => {
      renders++
      clear(...args)
    }
    for (let i = 0; i < 5; i++) await new Promise(requestAnimationFrame)
    ctx.clearRect = clear
    return renders
  })
  expect(frames).toBe(0)
  await page.keyboard.press('Space')
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await page.keyboard.press('1')
  await pad(page, 1)
  await expect(page.locator('#cash')).toHaveText('240')
})

test('keyboard-only deployment and planning transfer keep the upgrade and full refund', async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: 'reduce' })
  const choose = async (i: number) => {
    await page.getByRole('button', { name: 'Pad ' + i, exact: true }).focus()
    await page.keyboard.press('Enter')
  }
  await page.keyboard.press('1')
  await choose(4)
  await choose(4)
  await page.locator('[data-op=upgrade]').press('Enter')
  await page.keyboard.press('q')
  await choose(7)
  await expect(page.locator('#swapcd')).toBeEmpty()
  await choose(7)
  await expect(page.locator('#toolbox')).toContainText('Level 2')
  await page.locator('[data-op=sell]').press('Enter')
  await expect(page.locator('#cash')).toHaveText('340')
})
