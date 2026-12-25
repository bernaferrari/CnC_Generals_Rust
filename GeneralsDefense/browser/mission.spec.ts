import { expect, test } from '@playwright/test'
import type { Start, Update } from '../web/operation'

// A reproducible six-wave playthrough via the same orders as the HUD. Advance
// at most one second per request, without bypassing skirmish updates or kills.
test('Copper Bend can be won on a restored retail skirmish', async ({ request }) => {
  const open = async (save = ''): Promise<Start> => {
    const response = await request.post('/api/open', { data: { mission: 0, mode: 0, save } })
    if (!response.ok()) throw Error(await response.text())
    const start = await response.json()
    await response.dispose()
    return start
  }
  let current: Update = (await open()).update
  // The renderer adds this light to the W3D material, so ordinary objects
  // need a zero contribution even on bright desert terrain.
  for (const actor of current.frame.objects) expect(actor.statusTint).toEqual([0, 0, 0])
  async function turn(cmd = '', a = 0, b = 0) {
    const order = cmd ? [cmd, a, b, 0, 0] : undefined
    const response = await request.post('/api/turn', {
      data: {
        revision: current.frame.worldRevision,
        steps: order ? 0 : 30,
        order,
      },
    })
    if (!response.ok()) throw Error(await response.text())
    const next: Update = await response.json()
    await response.dispose()
    expect(next.accepted).toBe(true)
    expect(next.frame.frame - current.frame.frame).toBe(next.state.ticks - current.state.ticks)
    current = next
  }

  await turn('build', 2, 0)
  await turn('build', 3, 3)
  let shots = 0
  for (let wave = 0; wave < 6; wave++) {
    expect(current.state.wave).toBe(wave)
    await turn('start')
    for (let second = 0; second < 75 && current.state.phase === 'Active'; second++) {
      await turn()
      shots += current.frame.events.filter((event) => event.kind === 'weaponDischarged').length
    }
    expect(current.state.units).toHaveLength(0)
    expect(current.state.life).toBe(20)
    if (wave === 0) await turn('upgrade', 2)
    if (wave === 1) await turn('upgrade', 2, 1)
    if (wave === 2) {
      expect(current.state.phase).toBe('Draft')
      const staleRevision = current.frame.worldRevision
      const saved = current.save
      current = (await open(saved)).update
      expect(current.save).toEqual(saved)
      const stale = await request.post('/api/turn', { data: { revision: staleRevision, steps: 1 } })
      expect(stale.status()).toBe(400)
      await turn('pick', current.state.choices[0])
    }
    if (wave === 3) await turn('upgrade', 3)
    if (wave === 4) await turn('build', 5, 0)
  }
  expect(shots).toBeGreaterThan(20)
  expect(current.state).toMatchObject({ phase: 'Won', kills: 83, leaks: 0 })
  expect(current.rating).toBe(3)
})
