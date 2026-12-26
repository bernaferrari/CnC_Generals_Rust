import type { WireFrame, WireWorld } from '../../GeneralsThree/src/protocol/types'
import type { Entry, Frame, Mission, Point } from '../../Switchback/web/types'
import { guns } from '../../Switchback/web/catalog'

const names = ['Gattling', 'Fire Base', 'EMP', 'Laser', 'Stinger', 'Patriot']
const descriptions = [
  'Close-range twin guns. Cuts through Technicals and bikes.',
  'Shells hit groups. Deploys three Rangers to hold the road.',
  'EMP pulses slow groups to 52% speed. Pair with artillery.',
  'Long-range laser. Bypasses armor and convoy shields.',
  'A volley hits up to three nearby targets in succession.',
  'Missiles deal 75% more damage to rocket buggies.',
]
export const towers = guns.map((row, i) => [names[i], descriptions[i], ...row.slice(2)])
towers[2].splice(
  2,
  4,
  'Paint target',
  'Mark targets for +45% damage',
  'Brownout',
  'Wider, longer slowdown',
)
towers[3][4] = 'Split beam'
towers[4][5] = 'Briefly stun each target'
export const units = [
  ['Technical', 'A light truck. Gattling guns can shred a column.'],
  ['Combat Bike', 'Very fast and fragile. EMP slows them down.'],
  ['Scorpion', 'Resists bullets. Use lasers or Sabot. Costs 3 integrity.'],
  ['Battle Bus', 'Projects a shield over nearby allies. Lasers bypass it.'],
  ['Ambulance', 'Repairs the column once per second. Use concentrated fire.'],
  ['Rocket Buggy', 'Immune to EMP slowing. Vulnerable to Patriots.'],
  ['Radar Van', 'Jams nearby towers. Swap a weapon out of its reach.'],
  ['Overlord', 'Resists crowd control. Costs 10 integrity. Set priority to Strong.'],
  ['Rebel', 'Infantry run along both shoulders. Fire Base shells and EMP punish dense ranks.'],
]
// The two briefings that identify the EMP-resistant scout use its retail name.
export function briefing(map: Mission) {
  if (map.name === 'Needle Ridge')
    return 'A distress flare over the ridge. Rocket Buggies race through EMP fields here. Cover the bends with Patriots.'
  return map.brief.replace('Drones ride the sea breeze', 'Rocket Buggies race')
}
export const pics = Array.from({ length: 15 }, (_, i) => '/api/portrait/' + i)
export interface Squad {
  source: number
  position: Point
  goal: Point
  strength: number
  regroup: number
  walking: boolean
  guarding: boolean
}
export type Site = [number, number, number]
export interface Update {
  pads: Point[]
  squads: Squad[]
  frame: WireFrame
  state: Frame
  save: string
  shop: [number, number, number][]
  rating: number
  accepted?: boolean
}
export interface Start {
  sites: Site[]
  landmarks: Point[]
  spacing: number
  income: number
  bonus: number
  map: Mission
  world: WireWorld
  origin: Point
  scale: number
  update: Update
}
export type Order = [string, number, number, number, number]
export type Catalog = [Entry[], number[], number[]]
export async function request<T>(endpoint: string, body?: object): Promise<T> {
  const res = await fetch(
    '/api/' + endpoint,
    body
      ? { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) }
      : {},
  )
  if (!res.ok) throw Error((await res.text()).slice(0, 260))
  return res.json()
}

// Every centerline has two additional vehicle tracks in the simulation.
export function approach(map: Mission, lane: number) {
  return map.id === 0 ? ['North', 'South'][lane] : 'Route ' + String.fromCharCode(65 + lane)
}
export function traffic(map: Mission, wave: number, from = 0) {
  const counts = map.roads.map(() => 0)
  const spawns = map.waves[wave]?.spawns ?? []
  for (let i = from; i < spawns.length; i++) counts[spawns[i].lane % counts.length]++
  return counts
}
