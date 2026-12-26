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
  const start = await open()
  const attackers = start.map.waves.reduce((n, w) => n + w.spawns.length, 0)
  expect(attackers).toBeGreaterThan(300)
  let peak = 0
  let current: Update = start.update
  // The renderer adds this light to the W3D material, so ordinary objects
  // need a zero contribution even on bright desert terrain.
  for (const actor of current.frame.objects) expect(actor.statusTint).toEqual([0, 0, 0])
  async function turn(cmd = '', a = 0, b = 0, x = 0, z = 0) {
    const order = cmd ? [cmd, a, b, x, z] : undefined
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
  await turn('build', 5, 1)
  let shots = 0
  for (let wave = 0; wave < 6; wave++) {
    expect(current.state.wave).toBe(wave)
    if (wave === 1) await turn('rally', 6, 0, 12, 9.5)
    await turn('start')
    for (let second = 0; second < 75 && current.state.phase === 'Active'; second++) {
      await turn()
      peak = Math.max(peak, current.state.units.length)
      if (second === 7) {
        const [x, z] = wave === 1 ? [11, 10.75] : current.state.units[4].pos
        await turn('strike', 0, 0, x, z)
      }
      shots += current.frame.events.filter((event) => event.kind === 'weaponDischarged').length
    }
    expect(current.state.units).toHaveLength(0)
    expect(current.state.life, `Integrity after wave ${wave + 1}`).toBe(20)
    if (wave === 0) await turn('build', 1, 1)
    if (wave === 1) await turn('upgrade', 2)
    if (wave === 2) {
      expect(current.state.phase).toBe('Draft')
      const staleRevision = current.frame.worldRevision
      const saved = current.save
      current = (await open(saved)).update
      expect(current.save).toEqual(saved)
      const stale = await request.post('/api/turn', { data: { revision: staleRevision, steps: 1 } })
      expect(stale.status()).toBe(400)
      await turn('pick', current.state.choices[0])
      await turn('upgrade', 2, 1)
    }
    if (wave === 3) {
      await turn('build', 8, 0)
      await turn('upgrade', 8)
    }
    if (wave === 4) await turn('upgrade', 8, 1)
  }
  expect(peak).toBeGreaterThan(45)
  expect(shots).toBeGreaterThan(20)
  expect(current.state).toMatchObject({ phase: 'Won', kills: attackers, leaks: 0 })
  expect(current.rating).toBe(3)
})

test('free construction, high ground and Ranger orders survive a planning checkpoint', async ({
  request,
}) => {
  async function open(save = ''): Promise<Start> {
    const response = await request.post('/api/open', { data: { mission: 0, mode: 0, save } })
    expect(response.ok()).toBeTruthy()
    const data = await response.json()
    await response.dispose()
    return data
  }
  const { map, sites, spacing, bonus, update, origin } = await open()
  let frame = update
  async function order(op: string, a: number, b: number, [x, z]: number[], accepted = true, steps = 0) {
    const res = await request.post('/api/turn', {
      data: { revision: frame.frame.worldRevision, order: op ? [op, a, b, x, z] : undefined, steps },
    })
    expect(res.ok()).toBeTruthy()
    frame = await res.json()
    await res.dispose()
    expect(frame.accepted).toBe(accepted)
  }
  const free = sites.filter(([x, z]) => !map.pads.some(([u, v]) => x === u && z === v))
  expect(free.length).toBeGreaterThan(100)
  const ridge = free.find((site) => site[2] > 0)!
  const flat = free.find(([x, z, h]) => !h && Math.hypot(x - ridge[0], z - ridge[1]) > spacing)!
  await order('deploy', 0, 1, map.roads[0][1], false)
  await order('deploy', 0, 1, ridge)
  const base = frame.state.towers.findIndex(Boolean)
  const high = frame.shop[base][2]
  expect(
    frame.frame.objects.filter((actor) => actor.templateName === 'AmericaInfantryRanger'),
  ).toHaveLength(8)
  expect(frame.frame.objects.some((o) => o.modelKey === 'UBUndTunn')).toBe(false)
  await order('deploy', 0, 0, ridge, false)
  await order('rally', base + 1, 0, [-10, -10], false)
  await order('rally', base + 1, 0, [17, 8])
  await order('transfer', base, 0, flat)
  const moved = frame.state.towers.findIndex(Boolean)
  expect(high - frame.shop[moved][2]).toBeCloseTo(bonus)
  expect(frame.pads[moved]).toEqual(flat.slice(0, 2))
  expect(frame.squads[1]).toMatchObject({ source: moved + 1, position: [17, 8] })
  await order('guard', 0, 0, [0, 0])
  await order('guard', moved + 1, 0, [0, 0], false)
  expect(frame.squads[0].guarding).toBe(true)
  // A previous layout could rally on the old bend and build inside
  // today's perimeter. Preserve both squads and re-site the Fire Base.
  const old = JSON.parse(frame.save)
  delete old.layout
  old.sites[moved] = [30, 7]
  old.rallies[moved + 1] = [30, 12]
  const migrated = await open(JSON.stringify(old))
  expect(migrated.update.pads[moved]).not.toEqual(old.sites[moved])
  expect(migrated.update.state.towers[moved]?.kind).toBe(1)
  expect(migrated.update.squads[0].guarding).toBe(true)
  expect(migrated.update.squads[1].position).toEqual(map.roads[0].at(-1))
  const saved = frame
  frame = (await open(frame.save)).update
  expect(frame.squads).toEqual(saved.squads)
  expect(frame.pads).toEqual(saved.pads)
  await order('start', 0, 0, [0, 0], true, 30)
  expect(frame.state.units).toHaveLength(0)
  const truck = frame.frame.objects.find((o) => o.templateName === 'GLAVehicleTechnical')!
  expect(truck.position[0]).toBeLessThan(origin[0])
  await order('', 0, 0, [0, 0], true, 30)
  await order('', 0, 0, [0, 0], true, 2)
  expect(frame.frame.objects.find((o) => o.id === truck.id)!.position[0]).toBeGreaterThan(origin[0])
  const [a, b] = frame.state.units
  expect(Math.abs(a.pos[1] - b.pos[1])).toBeGreaterThan(1.7)
  await order('rally', moved + 1, 0, [22, 8], true, 6)
  expect(frame.squads[1].walking).toBe(true)
  expect(frame.squads[1].position[0]).toBeCloseTo(17 + 6 * 0.16)
  const cash = frame.state.cash
  await order('strike', 0, 0, map.roads[0][0])
  expect(frame.state.cash).toBe(cash + 10)
  await order('sell', moved, 0, [0, 0])
  expect(frame.squads).toHaveLength(1)
})
