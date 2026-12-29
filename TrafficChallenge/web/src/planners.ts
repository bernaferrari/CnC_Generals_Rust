import { Route, Layers, Waves, MoveUpRight } from "lucide-react"
import type { Planner } from "./model"
export const planners = {
  hybrid: {
    title: "Hybrid",
    icon: Layers,
    color: "#ff844e",
    strategy: "Combines reservations, flow fields, traffic phases, and parking maneuvers.",
  },
  starter: {
    title: "Starter",
    icon: Route,
    color: "#65b5ff",
    strategy: "Reserves lanes, schedules convoys, and steers around nearby traffic.",
  },
  flow: {
    title: "Flow",
    icon: Waves,
    color: "#ae95ff",
    strategy: "Builds a reverse breadth-first field for each formation.",
  },
  direct: {
    title: "Direct",
    icon: MoveUpRight,
    color: "#a5afbd",
    strategy: "Aims straight at the assigned post and brakes on approach.",
  },
} satisfies Record<Planner, { title: string; icon: typeof Route; color: string; strategy: string }>
