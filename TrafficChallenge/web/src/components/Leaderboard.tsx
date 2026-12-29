import { useState } from "react"
import {
  ArrowUpRight,
  CircleCheck,
  CircleAlert,
  Route,
  Layers,
  Waves,
  MoveUpRight,
  FileJson,
  ChevronDown,
} from "lucide-react"
import { Tabs, TabsList, TabsTrigger, TabsContent } from "./ui/tabs"
import { cn } from "@/lib/utils"
import type { Release, Workload, Ranking } from "@/model"
const suites = { reference: "Standard", orders: "Tactics", scaling: "Scaling" }
const planners = {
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
}

function PlannerRow({ row, scaling }: { row: Ranking; scaling: boolean }) {
  const { title, icon: Icon, color, strategy } = planners[row.planner]
  const [open, setOpen] = useState(false)
  const unitCount = row.scaling.at(-1)?.units
  const Result = row.within_budget ? CircleCheck : CircleAlert
  const metric = scaling ? row.worst_p95_ms : row.score
  const bar = scaling ? Math.min(metric / 33.333, 1) * 100 : metric
  return (
    <tbody className="border-t text-sm">
      <tr className="h-[69px] bg-[#12151a] transition-colors hover:bg-[#191d23]">
        {!scaling && (
          <td className="text-muted-foreground w-14 text-center font-mono text-[13px] sm:w-20">
            {row.rank ?? "—"}
          </td>
        )}
        <th scope="row" className={cn("relative pr-2 text-left", scaling && "pl-4 sm:pl-8")}>
          <button
            className="flex min-h-11 items-center gap-2.5 font-semibold sm:text-[15px]"
            aria-expanded={open}
            onClick={() => setOpen(!open)}
          >
            <span
              style={{ backgroundColor: color + "18", color }}
              className="grid size-8 place-items-center rounded-lg max-[440px]:hidden"
            >
              <Icon className="size-[18px]" />
            </span>
            {title}
            <ChevronDown
              className={cn(
                "text-muted-foreground size-4 transition-transform",
                open && "rotate-180",
              )}
            />
          </button>
        </th>
        <td className="pr-4">
          <div className="flex items-center gap-4">
            <span className="text-foreground inline-block min-w-12 font-mono text-sm whitespace-nowrap">
              {metric.toFixed(2)}
              {scaling && " ms"}
            </span>
            <div className="h-1.5 w-[10vw] max-w-36 overflow-hidden rounded-full bg-white/10 max-lg:hidden">
              <div
                style={{ width: bar + "%", backgroundColor: color }}
                className="h-full rounded-full"
              />
            </div>
          </div>
        </td>
        <td className="text-right font-mono text-[#d3d7df] max-sm:hidden">
          {scaling
            ? unitCount?.toLocaleString("en-US")
            : ((100 * row.settled) / row.ordered).toFixed(1) + "%"}
        </td>
        <td className="text-right font-mono text-[#d3d7df] max-md:hidden">
          {(scaling ? row.worst_peak_ms : row.worst_p95_ms).toFixed(2)} ms
        </td>
        <td className="pr-3 text-right sm:pr-7">
          <span
            className={cn(
              "inline-flex items-center gap-1.5 text-[13px] font-medium",
              row.within_budget ? "text-[#68d6a0]" : "text-[#ffae69]",
            )}
          >
            <Result className="size-4" />
            {row.within_budget ? "Pass" : "Over"}
          </span>
        </td>
      </tr>
      {open && (
        <tr className="bg-[#181b21]">
          <td
            colSpan={scaling ? 5 : 6}
            className="text-muted-foreground p-5 text-sm leading-relaxed sm:px-8"
          >
            <p className="text-foreground mb-2">{strategy}</p>
            <p>
              {row.settled.toLocaleString("en-US")} of {row.ordered.toLocaleString("en-US")} orders
              settled · {row.starved_cases} cases with a stranded group · Worst p95{" "}
              {row.worst_p95_ms.toFixed(2)} ms · Peak {row.worst_peak_ms.toFixed(2)} ms
            </p>
            {scaling && (
              <ul className="mt-3 flex flex-wrap gap-x-6 gap-y-2 font-mono text-xs">
                {row.scaling.map((t) => (
                  <li key={t.units}>
                    {t.units.toLocaleString("en-US")} units · {t.p95_ms.toFixed(3)} ms
                  </li>
                ))}
              </ul>
            )}
          </td>
        </tr>
      )}
    </tbody>
  )
}

export function Leaderboard({ suites: results }: { suites: Release["suites"] }) {
  return (
    <section id="leaderboard" className="py-12 lg:py-16" aria-labelledby="ranking-title">
      <Tabs defaultValue="reference" className="gap-0">
        <div className="mb-6 flex flex-wrap items-center justify-between gap-5">
          <h2 id="ranking-title" className="section-title">
            Leaderboard
          </h2>
          <TabsList
            aria-label="Benchmark suite"
            className="h-11 rounded-[9px] border bg-[#15181d] p-1 group-data-[orientation=horizontal]/tabs:h-11 max-sm:w-full"
          >
            {(Object.keys(suites) as Workload[]).map((key) => (
              <TabsTrigger
                key={key}
                value={key}
                className="px-4 text-[13px] font-medium text-[#a6afbc] data-[state=active]:border-white/10 data-[state=active]:bg-[#2d333b] data-[state=active]:text-white sm:px-5"
              >
                {suites[key]}
              </TabsTrigger>
            ))}
          </TabsList>
        </div>
        {(Object.entries(results) as [Workload, Release["suites"][Workload]][]).map(
          ([key, suite]) => {
            const scaling = key === "scaling"
            return (
              <TabsContent value={key} className="mt-0" key={key}>
                <div className="overflow-hidden rounded-xl border">
                  <table className="w-full">
                    <caption className="sr-only">
                      {suites[key]} reference results. Select a planner for details.
                    </caption>
                    <thead className="text-muted-foreground bg-[#191c22] text-left font-mono text-[11px] tracking-[.08em] uppercase [&_th]:h-11 [&_th]:font-medium">
                      <tr>
                        {!scaling && <th className="text-center">Rank</th>}
                        <th className={scaling ? "pl-4 sm:pl-8" : undefined}>Planner</th>
                        <th>{scaling ? "Tick p95" : "Score"}</th>
                        <th className="text-right max-sm:hidden">
                          {scaling ? "Max units" : "Arrivals"}
                        </th>
                        <th className="text-right max-md:hidden">
                          {scaling ? "Peak tick" : "Tick p95"}
                        </th>
                        <th className="pr-3 text-right sm:pr-7">Budget</th>
                      </tr>
                    </thead>
                    {(scaling
                      ? [...suite.rows].sort((a, b) => a.worst_p95_ms - b.worst_p95_ms)
                      : suite.rows
                    ).map((row) => (
                      <PlannerRow key={row.planner} row={row} scaling={scaling} />
                    ))}
                  </table>
                </div>
                <div className="text-muted-foreground mt-4 flex flex-wrap items-center justify-between gap-4 text-[13px]">
                  <p>
                    {suite.cases} cases per planner ·{" "}
                    {scaling ? "Lower tick time is better" : "Score out of 100"} · 33.33 ms p95
                    limit
                  </p>
                  <div className="flex gap-6">
                    <a
                      className="inline-flex items-center gap-2 hover:text-white"
                      href={key + ".json"}
                      download
                    >
                      <FileJson className="size-4" />
                      Raw JSON
                    </a>
                    <a
                      className="text-primary inline-flex items-center gap-1 font-semibold hover:underline"
                      href={key + ".html"}
                    >
                      Full report
                      <ArrowUpRight className="size-4" />
                    </a>
                  </div>
                </div>
              </TabsContent>
            )
          },
        )}
      </Tabs>
    </section>
  )
}
