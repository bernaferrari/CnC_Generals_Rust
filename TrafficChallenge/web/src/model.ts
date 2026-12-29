export type Workload =
  | "armor"
  | "reference"
  | "orders"
  | "control"
  | "groups"
  | "dynamics"
  | "logistics"
  | "scale"
  | "endurance"
  | "scaling"
export type Planner = "hybrid" | "starter" | "flow" | "direct"
interface Control {
  score: number
  cases: number
  clean_finishes: number
  stuck_units: number
  worst_stall_s: number
  worst_no_progress_s: number
  p95_delay_s: number
  p99_delay_s: number
  response_s: number
  formation_recovery_s: number
  stop_starts: number
  heading_reversals: number
  route_reversals: number
  overshoots: number
  idle_drift: number
}

export interface Ranking {
  planner: Planner
  score: number
  peak_memory_bytes: number | null
  peak_tick_fuel: number | null
  jobs_per_minute: number | null
  score_ci95: [number, number] | null
  layout_count: number
  worst_score: number
  settled: number
  ordered: number
  control: Control | null
  worst_p50_ms: number
  worst_p95_ms: number
  worst_p99_ms: number
  worst_late_streak: number
  late_ticks: number
  ticks: number
  budget_failures: string[]
  worst_peak_ms: number
  within_budget: boolean
  rank: number | null
  starved_cases: number
  scaling: { units: number; p95_ms: number; qualified: boolean }[]
}
export interface Suite {
  repeats: number
  machine: string
  courses: number
  cases: number
  rows: Ranking[]
  failures: Partial<Record<Planner, string>>
}
export type ArmorCourse = "mixed-armor" | "passing" | "backout" | "regroup" | "right-of-way"
export interface Replay {
  course: string
  planner: Planner
  settled: number
  name:
    | `${ArmorCourse}-${Planner}`
    | "intersection"
    | "hybrid"
    | "starter"
    | "airdrop"
    | "crossfire"
    | "screen"
    | "scatter"
    | "artillery"
    | "transport"
  count: number
  seconds: number
  width: number
  height: number
  walls: string
  danger: string
  pickup: [number, number, number] | null
  facility: {
    entry: [number, number]
    exit: [number, number]
    radius: number
  } | null
  tracks: {
    kind: string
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
  suites: Record<Exclude<Workload, "armor">, Suite> & { armor?: Suite }
  replays: Replay[]
}
