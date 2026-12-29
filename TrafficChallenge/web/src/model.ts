export type Workload = "reference" | "orders" | "scaling"
export type Planner = "hybrid" | "starter" | "flow" | "direct"
export interface Ranking {
  planner: Planner
  score: number
  settled: number
  ordered: number
  worst_p95_ms: number
  worst_peak_ms: number
  within_budget: boolean
  rank: number | null
  starved_cases: number
  scaling: { units: number; p95_ms: number; qualified: boolean }[]
}
export interface Suite {
  courses: number
  cases: number
  rows: Ranking[]
}
export interface Replay {
  name: "intersection" | "hybrid" | "starter" | "airdrop" | "crossfire" | "screen" | "scatter"
  count: number
  seconds: number
  width: number
  height: number
  walls: string
  danger: string
  pickup: [number, number, number] | null
  tracks: {
    group: number
    points: string
    x: number
    y: number
    angle: number
    width: number
    height: number
  }[]
}
export interface Release {
  version: string
  archive: string
  digest: string
  suites: Record<Workload, Suite>
  replays: Replay[]
}
