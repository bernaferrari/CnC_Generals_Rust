export type Point = [number, number]
export interface Battlefield {
  id: number
  biome: number
  roads: Point[][]
  pads: Point[]
}
export type Entry = [number, number, string, string, number, Point[][], Point[]]
export interface Wave {
  name: string
  spawns: { tick: number; kind: number; lane: number }[]
}
export interface Mission extends Battlefield {
  name: string
  brief: string
  waves: Wave[]
  cash: number
}
export interface Tower {
  kind: number
  level: number
  branch: number
  priority: number
  kills: number
  facing: number
  boost: number
  jammed: boolean
}
export interface Unit {
  id: number
  kind: number
  pos: Point
  facing: number
  hp: number
  max: number
  slow: number
  shield: boolean
  stun: number
  marked: number
}
export type Shot = [number, Point, Point, number]
export interface Frame {
  mission: number
  mode: number
  phase: 'Plan' | 'Active' | 'Draft' | 'Won' | 'Lost'
  wave: number
  cash: number
  life: number
  kills: number
  ticks: number
  towers: (Tower | null)[]
  mods: number[]
  choices: number[]
  swaps: number
  strikes: number
  leaks: number
  units: Unit[]
  elapsed: number
  cursor: number
  swap_cd: number
  strike_cd: number
  events: Shot[]
}
export interface Aim {
  pad: number
  preview: number
  radius: number
  strike: Point | null
  swap: number
}
