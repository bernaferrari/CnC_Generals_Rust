import type { Ranking } from "@/model"

const failures: Record<string, string> = {
  p95: "p95 above 33⅓ ms",
  p99: "p99 above 66⅔ ms",
  peak: "peak above 250 ms",
  streak: "more than three consecutive late ticks",
  terrain: "wall penetration",
}

function Metrics({ label, values }: { label: string; values: [string, string][] }) {
  return (
    <dl
      aria-label={label}
      className="mt-4 grid grid-cols-2 gap-x-4 gap-y-4 border-t border-white/10 pt-4 sm:grid-cols-3 lg:grid-cols-6"
    >
      {values.map(([key, value]) => (
        <div key={key}>
          <dt className="text-xs">{key}</dt>
          <dd className="text-foreground mt-1 font-mono text-[13px]">{value}</dd>
        </div>
      ))}
    </dl>
  )
}

const count = (n: number) => n.toLocaleString("en-US")
const ms = (n: number) => n.toFixed(3) + " ms"
const seconds = (n: number) => n.toFixed(2) + " s"

export function PlannerDetails({ row, strategy }: { row: Ranking; strategy: string }) {
  const quality = row.control
  return (
    <div className="text-muted-foreground p-4 text-sm leading-relaxed sm:px-8 sm:py-5">
      <p className="text-foreground">{strategy}</p>
      <p className="mt-1">
        {count(row.settled)} of {count(row.ordered)} orders settled · {count(row.starved_cases)}{" "}
        {row.starved_cases === 1 ? "case" : "cases"} with a stranded group
      </p>
      {quality && (
        <Metrics
          label="Movement quality"
          values={[
            ["Control score", quality.score.toFixed(2) + " / 100"],
            ["Units stuck", count(quality.stuck_units)],
            ["Clean finishes", count(quality.clean_finishes) + " / " + count(quality.cases)],
            ["Longest stall", seconds(quality.worst_stall_s)],
            ["Worst p99 delay", seconds(quality.p99_delay_s)],
            ["Mean response", seconds(quality.response_s)],
          ]}
        />
      )}
      <Metrics
        label="Tick timing"
        values={[
          ["Worst p50", ms(row.worst_p50_ms)],
          ["Worst p95", ms(row.worst_p95_ms)],
          ["Worst p99", ms(row.worst_p99_ms)],
          ["Peak tick", ms(row.worst_peak_ms)],
          ["Late ticks", count(row.late_ticks) + " / " + count(row.ticks)],
          ["Longest late streak", count(row.worst_late_streak)],
        ]}
      />
      {row.budget_failures.length > 0 && (
        <p className="mt-4 text-[#ffae69]">
          Outside budget · {row.budget_failures.map((key) => failures[key] ?? key).join(" · ")}
        </p>
      )}
      {row.scaling.length > 0 && (
        <ul
          aria-label="Tick p95 by population"
          className="mt-4 flex flex-wrap gap-x-6 gap-y-2 border-t border-white/10 pt-4 font-mono text-xs"
        >
          {row.scaling.map((t) => (
            <li key={t.units}>
              {count(t.units)} units · {ms(t.p95_ms)}
            </li>
          ))}
        </ul>
      )}
    </div>
  )
}
